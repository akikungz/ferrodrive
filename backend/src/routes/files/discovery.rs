use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use super::content_search::{
    find_text_match_in_file, is_searchable_text_file, MAX_CONTENT_FILES_SCANNED,
    MAX_CONTENT_TOTAL_BYTES,
};
use super::{
    classify_file, default_root_path, format_system_time, sort_file_entries, FileEntryDto,
};
use crate::auth::{get_authenticated_user, user_root_dir};
use crate::error::{AppError, AppResult};
use crate::security::access::{resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT};
use crate::security::path::{
    apply_ownership, ensure_root_canon, is_symlink_within_root, parse_safe_segments,
    resolve_existing, segments_to_virtual_path,
};
use crate::security::quota::{enforce_user_quota, storage_info_json};
use crate::state::AppState;
use chrono::Utc;

const MAX_WALK_ENTRIES: usize = 5_000;
pub(super) const MAX_EDITABLE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Deserialize)]
pub struct SearchFilesQuery {
    pub q: String,
    #[serde(default = "default_root_path")]
    pub path: String,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
    #[serde(default)]
    pub content: bool,
}

fn default_search_limit() -> usize {
    100
}

pub async fn search_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchFilesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let q_trimmed = query.q.trim();
    if q_trimmed.is_empty() {
        return Err(AppError::bad_request("Search query cannot be empty"));
    }
    let q_lower = q_trimmed.to_lowercase();
    let limit = query.limit.clamp(1, 200);

    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &home_root).await;

    let (guard_root, start_dir, virtual_prefix, base_path, perm_opt, shared_by, grant_id, is_home) =
        match resolve_virtual_scope(&state, &user, &query.path).await? {
            ResolvedScope::Home { root_canon } => {
                let (dir_canon, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
                let effective = if dir_canon.is_dir() {
                    (dir_canon, virtual_dir)
                } else {
                    (root_canon.clone(), "/".to_string())
                };
                (
                    root_canon,
                    effective.0,
                    effective.1.clone(),
                    effective.1,
                    None,
                    None,
                    None,
                    true,
                )
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::bad_request(
                    "Select My Home or a specific shared folder to search recursively",
                ));
            }
            ResolvedScope::SharedGrant {
                grant,
                owner,
                grant_target_canon,
                subpath,
                permission,
            } => {
                if !grant_target_canon.is_dir() {
                    return Err(AppError::bad_request("Shared item is not a directory"));
                }
                let (dir_canon, clean_sub) = resolve_existing(&grant_target_canon, &subpath)?;
                if !dir_canon.is_dir() {
                    return Err(AppError::bad_request("Path is not a directory"));
                }
                let prefix = if clean_sub == "/" {
                    format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id)
                } else {
                    format!("/{SHARED_ROOT_SEGMENT}/{}{clean_sub}", grant.id)
                };
                (
                    grant_target_canon,
                    dir_canon,
                    prefix.clone(),
                    prefix,
                    Some(permission.as_str().to_string()),
                    Some(owner.display_name),
                    Some(grant.id),
                    false,
                )
            }
        };

    let stars: std::collections::HashSet<String> = if is_home {
        state
            .db
            .list_stars(&user.id)
            .await
            .unwrap_or_default()
            .into_iter()
            .collect()
    } else {
        std::collections::HashSet::new()
    };

    let search_content = query.content;
    let (items, truncated) = tokio::task::spawn_blocking(move || {
        let mut stack = vec![(start_dir, virtual_prefix)];
        let mut items = Vec::new();
        let mut visited = 0usize;
        let mut content_files_scanned = 0usize;
        let mut content_budget = MAX_CONTENT_TOTAL_BYTES;
        let mut truncated = false;

        'walk: while let Some((cur_dir, cur_virtual)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&cur_dir) else {
                continue;
            };
            for entry in rd.flatten() {
                visited += 1;
                if visited > MAX_WALK_ENTRIES {
                    truncated = true;
                    break 'walk;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(".ferrodrive-tmp-") {
                    continue;
                }
                let entry_path = entry.path();
                let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path) else {
                    continue;
                };
                let is_symlink = sym_meta.file_type().is_symlink();
                let meta = if is_symlink {
                    if !is_symlink_within_root(&guard_root, &entry_path) {
                        continue;
                    }
                    match std::fs::metadata(&entry_path) {
                        Ok(m) => m,
                        Err(_) => continue,
                    }
                } else {
                    sym_meta
                };
                let is_dir = meta.is_dir();
                let vpath = if cur_virtual == "/" {
                    format!("/{name}")
                } else {
                    format!("{cur_virtual}/{name}")
                };

                let name_matches = name.to_lowercase().contains(&q_lower);
                let mut content_match: Option<(usize, String)> = None;
                if search_content
                    && !is_dir
                    && !name_matches
                    && content_files_scanned < MAX_CONTENT_FILES_SCANNED
                    && content_budget > 0
                    && is_searchable_text_file(&name, meta.len())
                {
                    content_files_scanned += 1;
                    content_match = find_text_match_in_file(
                        &entry_path,
                        meta.len(),
                        &q_lower,
                        &mut content_budget,
                    );
                }

                if name_matches || content_match.is_some() {
                    let (mime_type, extension, category) = classify_file(&name, is_dir);
                    let (match_line, snippet) = match content_match {
                        Some((ln, snip)) => (Some(ln), Some(snip)),
                        None => (None, None),
                    };
                    items.push(FileEntryDto {
                        name,
                        starred: if is_home {
                            Some(stars.contains(&vpath))
                        } else {
                            None
                        },
                        path: vpath.clone(),
                        is_dir,
                        size: if is_dir { 0 } else { meta.len() },
                        modified_at: format_system_time(meta.modified()),
                        mime_type,
                        extension,
                        category,
                        permission: perm_opt.clone(),
                        shared_by: shared_by.clone(),
                        grant_id: grant_id.clone(),
                        snippet,
                        match_line,
                    });
                    if items.len() >= limit {
                        truncated = true;
                        break 'walk;
                    }
                }

                if is_dir && !is_symlink {
                    stack.push((entry_path, vpath));
                }
            }
        }

        sort_file_entries(&mut items, "name", "asc");
        (items, truncated)
    })
    .await
    .map_err(|e| AppError::internal(format!("Search task failed: {e}")))?;

    Ok(Json(json!({
        "query": q_trimmed,
        "basePath": base_path,
        "scope": "search",
        "items": items,
        "truncated": truncated,
        "storage": storage,
    })))
}

#[derive(Deserialize)]
pub struct RecentFilesQuery {
    #[serde(default = "default_recent_limit")]
    pub limit: usize,
}

fn default_recent_limit() -> usize {
    50
}

pub async fn list_recent_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RecentFilesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let limit = query.limit.clamp(1, 200);
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &root_canon).await;
    let stars: std::collections::HashSet<String> = state
        .db
        .list_stars(&user.id)
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();

    let root_for_walk = root_canon.clone();
    let items = tokio::task::spawn_blocking(move || {
        let mut stack = vec![(root_for_walk.clone(), "/".to_string())];
        let mut items = Vec::new();
        let mut visited = 0usize;

        'walk: while let Some((cur_dir, cur_virtual)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&cur_dir) else {
                continue;
            };
            for entry in rd.flatten() {
                visited += 1;
                if visited > MAX_WALK_ENTRIES {
                    break 'walk;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(".ferrodrive-tmp-") || name.starts_with(".ferrodrive-dav-") {
                    continue;
                }
                let entry_path = entry.path();
                let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path) else {
                    continue;
                };
                let is_symlink = sym_meta.file_type().is_symlink();
                let meta = if is_symlink {
                    if !is_symlink_within_root(&root_for_walk, &entry_path) {
                        continue;
                    }
                    match std::fs::metadata(&entry_path) {
                        Ok(m) => m,
                        Err(_) => continue,
                    }
                } else {
                    sym_meta
                };
                let is_dir = meta.is_dir();
                let vpath = if cur_virtual == "/" {
                    format!("/{name}")
                } else {
                    format!("{cur_virtual}/{name}")
                };

                if is_dir {
                    if !is_symlink {
                        stack.push((entry_path, vpath));
                    }
                } else {
                    let (mime_type, extension, category) = classify_file(&name, false);
                    items.push(FileEntryDto {
                        name,
                        starred: Some(stars.contains(&vpath)),
                        path: vpath,
                        is_dir: false,
                        size: meta.len(),
                        modified_at: format_system_time(meta.modified()),
                        mime_type,
                        extension,
                        category,
                        permission: None,
                        shared_by: None,
                        grant_id: None,
                        snippet: None,
                        match_line: None,
                    });
                }
            }
        }

        items.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
        items.truncate(limit);
        items
    })
    .await
    .map_err(|e| AppError::internal(format!("Recent files task failed: {e}")))?;

    Ok(Json(json!({
        "path": "/@recent",
        "scope": "recent",
        "permission": "owner",
        "breadcrumbs": [{ "name": "Recent", "path": "/@recent" }],
        "items": items,
        "storage": storage,
    })))
}

pub async fn list_starred_files(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &root_canon).await;
    let star_paths = state.db.list_stars(&user.id).await?;

    let mut items = Vec::new();
    for raw_path in star_paths {
        let Ok((target, virtual_path)) = resolve_existing(&root_canon, &raw_path) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&target) else {
            continue;
        };
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&virtual_path)
            .to_string();
        let is_dir = meta.is_dir();
        let (mime_type, extension, category) = classify_file(&name, is_dir);
        items.push(FileEntryDto {
            name,
            path: virtual_path,
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified_at: format_system_time(meta.modified()),
            mime_type,
            extension,
            category,
            permission: None,
            shared_by: None,
            grant_id: None,
            starred: Some(true),
            snippet: None,
            match_line: None,
        });
    }

    Ok(Json(json!({
        "path": "/@starred",
        "scope": "starred",
        "permission": "owner",
        "breadcrumbs": [{ "name": "Starred", "path": "/@starred" }],
        "items": items,
        "storage": storage,
    })))
}

#[derive(Deserialize)]
pub struct StarPayload {
    pub path: String,
}

pub async fn star_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<StarPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let (_, virtual_path) = resolve_existing(&root_canon, &payload.path)?;
    if virtual_path == "/" {
        return Err(AppError::bad_request("Cannot star the root directory"));
    }
    state
        .db
        .add_star(&user.id, &virtual_path, &Utc::now().to_rfc3339())
        .await?;
    Ok(Json(
        json!({ "ok": true, "path": virtual_path, "starred": true }),
    ))
}

pub async fn unstar_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<StarPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let segs = parse_safe_segments(&payload.path)?;
    let virtual_path = segments_to_virtual_path(&segs);
    state.db.remove_star(&user.id, &virtual_path).await?;
    Ok(Json(
        json!({ "ok": true, "path": virtual_path, "starred": false }),
    ))
}

#[derive(Deserialize)]
pub struct SaveContentPayload {
    pub path: String,
    pub content: String,
}

pub async fn save_file_content(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SaveContentPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if payload.content.len() > MAX_EDITABLE_BYTES {
        return Err(AppError::bad_request(
            "File content exceeds the 5 MB inline editor limit",
        ));
    }

    let (target, virtual_path, quota_owner) =
        match resolve_virtual_scope(&state, &user, &payload.path).await? {
            ResolvedScope::Home { root_canon } => {
                let (t, v) = resolve_existing(&root_canon, &payload.path)?;
                (t, v, user.clone())
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::forbidden("Cannot edit items at shared root"));
            }
            ResolvedScope::SharedGrant {
                owner,
                grant_target_canon,
                subpath,
                permission,
                ..
            } => {
                if !permission.can_write() {
                    return Err(AppError::forbidden("Read-only access to this shared file"));
                }
                let (t, _) = resolve_existing(&grant_target_canon, &subpath)?;
                (t, payload.path.clone(), (*owner).clone())
            }
        };

    let meta = tokio::fs::metadata(&target).await?;
    if !meta.is_file() {
        return Err(AppError::bad_request("Target path is not a regular file"));
    }

    let _quota_guard = state.quota_cache.lock_user(&quota_owner.id).await;
    let delta = (payload.content.len() as u64).saturating_sub(meta.len());
    enforce_user_quota(&state, &quota_owner, delta).await?;

    let parent = target
        .parent()
        .ok_or_else(|| AppError::bad_request("Invalid target file path"))?;
    let tmp_path = parent.join(format!(".ferrodrive-tmp-edit-{}", uuid::Uuid::new_v4()));

    let write_res = async {
        tokio::fs::write(&tmp_path, payload.content.as_bytes()).await?;
        apply_ownership(&tmp_path, state.config.puid, state.config.pgid);
        tokio::fs::rename(&tmp_path, &target).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;

    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(AppError::from(err));
    }
    state.quota_cache.invalidate_user(&quota_owner.id);

    let updated_meta = tokio::fs::metadata(&target).await?;
    Ok(Json(json!({
        "ok": true,
        "path": virtual_path,
        "size": updated_meta.len(),
        "modifiedAt": format_system_time(updated_meta.modified()),
    })))
}
