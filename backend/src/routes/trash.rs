use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{get_authenticated_user, user_root_dir};
use crate::config::Config;
use crate::db::{TrashItem, User};
use crate::error::{AppError, AppResult};
use crate::routes::files::{classify_file, delete_no_follow, move_path_safe, unique_numbered_name};
use crate::security::access::ensure_not_reserved_home_name;
use crate::security::path::{
    apply_ownership, ensure_root_canon, parse_safe_segments, sanitize_dir_segment,
};
use crate::security::quota::storage_info_json;
use crate::state::AppState;

pub fn parse_trash_uuid(raw: &str) -> AppResult<Uuid> {
    Uuid::parse_str(raw.trim()).map_err(|_| AppError::bad_request("Invalid trash item ID"))
}

pub fn user_trash_dir(config: &Config, user: &User) -> PathBuf {
    config
        .data_dir
        .join(".trash")
        .join(sanitize_dir_segment(&user.root_folder))
}

pub fn safe_user_trash_entry_path(
    config: &Config,
    user: &User,
    trash_uuid: Uuid,
) -> AppResult<PathBuf> {
    let trash_root = user_trash_dir(config, user);
    std::fs::create_dir_all(&trash_root)?;
    apply_ownership(&trash_root, config.puid, config.pgid);
    let trash_canon = std::fs::canonicalize(&trash_root)?;
    // Reconstruct canonical hyphenated UUID segment strictly from 128-bit integer value
    let clean_seg = Uuid::from_u128(trash_uuid.as_u128())
        .hyphenated()
        .to_string();
    let candidate = trash_canon.join(clean_seg);
    if !candidate.starts_with(&trash_canon) {
        return Err(AppError::forbidden("Invalid trash path"));
    }
    Ok(candidate)
}

/// Computes total logical file bytes on disk for a file or directory without following symlinks.
pub fn entry_disk_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total: u64 = 0;
    let mut visited: usize = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > 200_000 {
                return total;
            }
            let name = entry.file_name();
            let name_s = name.to_string_lossy();
            if name_s.starts_with(".ferrodrive-tmp-") || name_s.starts_with(".ferrodrive-dav-") {
                continue;
            }
            let p = entry.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_file() {
                total = total.saturating_add(m.len());
            } else if m.is_dir() {
                stack.push(p);
            }
        }
    }
    total
}

/// Moves a file or directory (or symlink itself without following) into the owner's Recycle Bin,
/// records metadata in SQLite, and revokes any shares, grants, or stars pointing under it.
pub async fn move_to_user_trash(
    state: &AppState,
    owner: &User,
    source_path: &Path,
    source_root_canon: &Path,
    original_virtual_path: &str,
) -> AppResult<TrashItem> {
    let sym_meta = tokio::fs::symlink_metadata(source_path).await?;
    let is_dir = sym_meta.is_dir() && !sym_meta.file_type().is_symlink();
    let src_for_size = source_path.to_path_buf();
    let size = tokio::task::spawn_blocking(move || entry_disk_size(&src_for_size))
        .await
        .unwrap_or(0) as i64;
    let name = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::bad_request("Invalid entry name"))?
        .to_string();

    let trash_uuid = Uuid::new_v4();
    let trash_dst = safe_user_trash_entry_path(&state.config, owner, trash_uuid)?;
    move_path_safe(
        source_path,
        &trash_dst,
        source_root_canon,
        state.config.puid,
        state.config.pgid,
    )
    .await?;

    let retention_days = state
        .runtime_settings
        .read()
        .await
        .trash_retention_days
        .clamp(1, 365) as i64;
    let now = Utc::now();
    let item = TrashItem {
        id: trash_uuid.to_string(),
        user_id: owner.id.clone(),
        original_path: original_virtual_path.to_string(),
        name,
        is_dir,
        size,
        deleted_at: now.to_rfc3339(),
        expires_at: (now + Duration::days(retention_days)).to_rfc3339(),
    };

    if let Err(err) = state.db.create_trash_item(&item).await {
        // Attempt rollback so files are never stranded without DB tracking
        let _ = move_path_safe(
            &trash_dst,
            source_path,
            source_root_canon,
            state.config.puid,
            state.config.pgid,
        )
        .await;
        return Err(err);
    }

    let _ = state
        .db
        .delete_shares_under_path(&owner.id, original_virtual_path)
        .await;
    let _ = state
        .db
        .delete_grants_under_path(&owner.id, original_virtual_path)
        .await;
    let _ = state
        .db
        .delete_stars_under_path(&owner.id, original_virtual_path)
        .await;

    Ok(item)
}

pub async fn list_trash(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &home_root).await;
    let retention_days = state
        .runtime_settings
        .read()
        .await
        .trash_retention_days
        .clamp(1, 365);

    let rows = state.db.list_trash_items(&user.id).await?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            let (mime_type, extension, category) = classify_file(&row.name, row.is_dir);
            json!({
                "id": row.id,
                "name": row.name,
                "originalPath": row.original_path,
                "isDir": row.is_dir,
                "size": row.size.max(0) as u64,
                "deletedAt": row.deleted_at,
                "expiresAt": row.expires_at,
                "mimeType": mime_type,
                "extension": extension,
                "category": category,
            })
        })
        .collect();

    Ok(Json(json!({
        "path": "/@trash",
        "scope": "trash",
        "permission": "owner",
        "breadcrumbs": [{ "name": "Trash", "path": "/@trash" }],
        "retentionDays": retention_days,
        "items": items,
        "storage": storage,
    })))
}

#[derive(Deserialize)]
pub struct TrashIdsPayload {
    pub ids: Vec<String>,
}

pub async fn restore_trash(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<TrashIdsPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;

    let mut restored_items = Vec::new();
    for raw_id in &payload.ids {
        let trash_uuid = parse_trash_uuid(raw_id)?;
        let clean_id = trash_uuid.to_string();
        let Some(item) = state.db.get_trash_item(&clean_id).await? else {
            return Err(AppError::not_found("Trash item not found"));
        };
        if item.user_id != user.id {
            return Err(AppError::forbidden("Not authorized for this trash item"));
        }

        let trash_path = safe_user_trash_entry_path(&state.config, &user, trash_uuid)?;
        if std::fs::symlink_metadata(&trash_path).is_err() {
            let _ = state.db.delete_trash_item(&clean_id, &user.id).await;
            return Err(AppError::not_found(format!(
                "\"{}\" is no longer available on disk",
                item.name
            )));
        }

        // Safely recreate missing parent directories inside user's Home
        let segs = parse_safe_segments(&item.original_path)?;
        if segs.is_empty() {
            return Err(AppError::bad_request("Invalid original path"));
        }
        let parent_segs = &segs[..segs.len() - 1];
        let mut parent_canon = home_root.clone();
        let mut parent_virtual = String::new();
        for seg in parent_segs {
            if parent_virtual.is_empty() {
                ensure_not_reserved_home_name("/", seg)?;
            }
            parent_canon.push(seg);
            match std::fs::symlink_metadata(&parent_canon) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        let resolved = std::fs::canonicalize(&parent_canon)
                            .map_err(|_| AppError::forbidden("Symlink escapes allowed root"))?;
                        if !resolved.starts_with(&home_root) {
                            return Err(AppError::forbidden("Symlink escapes allowed root"));
                        }
                        parent_canon = resolved;
                    } else if !meta.is_dir() {
                        return Err(AppError::conflict(format!(
                            "Cannot restore because \"{seg}\" is now a file"
                        )));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    tokio::fs::create_dir(&parent_canon).await?;
                    apply_ownership(&parent_canon, state.config.puid, state.config.pgid);
                }
                Err(e) => return Err(AppError::from(e)),
            }
            parent_virtual.push('/');
            parent_virtual.push_str(seg);
        }

        let parent_label = if parent_virtual.is_empty() {
            "/"
        } else {
            &parent_virtual
        };
        ensure_not_reserved_home_name(parent_label, &item.name)?;

        let final_name = unique_numbered_name(&parent_canon, &item.name);
        let dst_path = parent_canon.join(&final_name);
        if !dst_path.starts_with(&home_root) {
            return Err(AppError::forbidden("Restore target escapes Home directory"));
        }

        move_path_safe(
            &trash_path,
            &dst_path,
            &home_root,
            state.config.puid,
            state.config.pgid,
        )
        .await?;
        let _ = state.db.delete_trash_item(&clean_id, &user.id).await;

        let restored_path = if parent_virtual.is_empty() {
            format!("/{final_name}")
        } else {
            format!("{parent_virtual}/{final_name}")
        };
        restored_items.push(json!({
            "id": clean_id,
            "restoredPath": restored_path,
        }));
    }

    if !restored_items.is_empty() {
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(&user),
                &user.username,
                "trash.restore",
                &format!("{} item(s)", restored_items.len()),
                "Restored items from Trash",
                &headers,
            )
            .await;
    }

    Ok(Json(json!({
        "restored": restored_items.len(),
        "items": restored_items,
    })))
}

pub async fn delete_trash_permanently(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<TrashIdsPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let mut deleted = 0usize;

    for raw_id in &payload.ids {
        let trash_uuid = parse_trash_uuid(raw_id)?;
        let clean_id = trash_uuid.to_string();
        let Some(item) = state.db.get_trash_item(&clean_id).await? else {
            continue;
        };
        if item.user_id != user.id {
            return Err(AppError::forbidden("Not authorized for this trash item"));
        }
        let trash_path = safe_user_trash_entry_path(&state.config, &user, trash_uuid)?;
        if std::fs::symlink_metadata(&trash_path).is_ok() {
            delete_no_follow(&trash_path).await?;
        }
        state.db.delete_trash_item(&clean_id, &user.id).await?;
        deleted += 1;
    }

    if deleted > 0 {
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(&user),
                &user.username,
                "trash.delete_permanent",
                "/@trash",
                &format!("Permanently deleted {deleted} item(s)"),
                &headers,
            )
            .await;
    }

    Ok(Json(json!({ "deleted": deleted })))
}

pub async fn empty_trash(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let items = state.db.list_trash_items(&user.id).await?;
    let mut deleted = 0usize;

    for item in items {
        if let Ok(trash_uuid) = parse_trash_uuid(&item.id) {
            if let Ok(trash_path) = safe_user_trash_entry_path(&state.config, &user, trash_uuid) {
                if std::fs::symlink_metadata(&trash_path).is_ok() {
                    delete_no_follow(&trash_path).await?;
                }
            }
        }
        state.db.delete_trash_item(&item.id, &user.id).await?;
        deleted += 1;
    }

    if deleted > 0 {
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(&user),
                &user.username,
                "trash.empty",
                "/@trash",
                &format!("Permanently purged {deleted} item(s)"),
                &headers,
            )
            .await;
    }

    Ok(Json(json!({ "deleted": deleted })))
}
