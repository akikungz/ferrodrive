use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use super::discovery::MAX_EDITABLE_BYTES;
use super::{classify_file, format_system_time, ConflictStrategy, FileEntryDto};
use crate::auth::{get_authenticated_user, user_root_dir};
use crate::error::{AppError, AppResult};
use crate::security::access::{
    ensure_not_reserved_home_name, resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT,
};
use crate::security::path::{
    apply_ownership, ensure_root_canon, parse_safe_segments, resolve_existing,
    resolve_existing_no_follow, resolve_parent_and_new_name, segments_to_virtual_path,
};
use crate::security::quota::enforce_user_quota;
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFilePayload {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub content: String,
}

pub async fn create_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateFilePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if payload.content.len() > MAX_EDITABLE_BYTES {
        return Err(AppError::bad_request(
            "File content exceeds the 5 MB inline editor limit",
        ));
    }

    let (
        base_canon,
        rel_parent,
        virtual_base_prefix,
        is_home,
        perm_opt,
        shared_by,
        grant_id,
        quota_owner,
    ) = match resolve_virtual_scope(&state, &user, &payload.path).await? {
        ResolvedScope::Home { root_canon } => {
            ensure_not_reserved_home_name(&payload.path, &payload.name)?;
            (
                root_canon,
                payload.path.clone(),
                String::new(),
                true,
                Some("owner".to_string()),
                None,
                None,
                user.clone(),
            )
        }
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot create files directly inside Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a folder"));
            }
            (
                grant_target_canon,
                subpath,
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id),
                false,
                Some(permission.as_str().to_string()),
                Some(owner.display_name.clone()),
                Some(grant.id),
                (*owner).clone(),
            )
        }
    };

    let _quota_guard = state.quota_cache.lock_user(&quota_owner.id).await;
    enforce_user_quota(&state, &quota_owner, payload.content.len() as u64).await?;

    let (_, target, rel_created) =
        resolve_parent_and_new_name(&base_canon, &rel_parent, &payload.name)?;

    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::conflict("A file or folder with that name already exists")
            } else {
                AppError::from(e)
            }
        })?;
    if let Err(err) = async {
        file.write_all(payload.content.as_bytes()).await?;
        file.flush().await?;
        Ok::<(), std::io::Error>(())
    }
    .await
    {
        let _ = tokio::fs::remove_file(&target).await;
        return Err(AppError::from(err));
    }
    drop(file);
    apply_ownership(&target, state.config.puid, state.config.pgid);
    state.quota_cache.invalidate_user(&quota_owner.id);

    let meta = tokio::fs::metadata(&target).await?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&payload.name)
        .to_string();
    let (mime_type, extension, category) = classify_file(&name, false);
    let full_virtual = if virtual_base_prefix.is_empty() {
        rel_created
    } else {
        format!("{virtual_base_prefix}{rel_created}")
    };

    let entry = FileEntryDto {
        name,
        path: full_virtual,
        is_dir: false,
        size: meta.len(),
        modified_at: format_system_time(meta.modified()),
        mime_type,
        extension,
        category,
        permission: perm_opt,
        shared_by,
        grant_id,
        starred: if is_home { Some(false) } else { None },
        snippet: None,
        match_line: None,
    };

    Ok((StatusCode::CREATED, Json(entry)))
}

#[derive(Deserialize)]
pub struct MkdirPayload {
    pub path: String,
    pub name: String,
}

pub async fn mkdir(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MkdirPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let scope = resolve_virtual_scope(&state, &user, &payload.path).await?;

    let (base_canon, rel_parent, virtual_base_prefix) = match scope {
        ResolvedScope::Home { root_canon } => {
            ensure_not_reserved_home_name(&payload.path, &payload.name)?;
            (root_canon, payload.path.clone(), String::new())
        }
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot create folders directly inside Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant,
            grant_target_canon,
            subpath,
            permission,
            ..
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a folder"));
            }
            (
                grant_target_canon,
                subpath,
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id),
            )
        }
    };

    let (_, target, rel_created) =
        resolve_parent_and_new_name(&base_canon, &rel_parent, &payload.name)?;
    if target.exists() {
        return Err(AppError::conflict(
            "A file or folder with that name already exists",
        ));
    }
    tokio::fs::create_dir(&target).await?;
    apply_ownership(&target, state.config.puid, state.config.pgid);

    let full_virtual = if virtual_base_prefix.is_empty() {
        rel_created
    } else {
        format!("{virtual_base_prefix}{rel_created}")
    };
    Ok((StatusCode::CREATED, Json(json!({ "path": full_virtual }))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePayload {
    pub path: String,
    pub new_name: String,
}

pub async fn rename(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RenamePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let scope = resolve_virtual_scope(&state, &user, &payload.path).await?;

    match scope {
        ResolvedScope::Home { root_canon } => {
            let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, &payload.path)?;
            let segs = parse_safe_segments(&src_virtual)?;
            let parent_virtual = segments_to_virtual_path(&segs[..segs.len() - 1]);
            ensure_not_reserved_home_name(&parent_virtual, &payload.new_name)?;

            let (_, dst_path, dst_virtual) =
                resolve_parent_and_new_name(&root_canon, &parent_virtual, &payload.new_name)?;

            if src_path == dst_path {
                return Ok(Json(json!({ "path": dst_virtual })));
            }
            if dst_path.exists() && !is_same_file_inode(&src_path, &dst_path) {
                return Err(AppError::conflict(
                    "An item with the new name already exists",
                ));
            }

            tokio::fs::rename(&src_path, &dst_path).await?;
            let _ = state
                .db
                .update_shares_path_prefix(&user.id, &src_virtual, &dst_virtual)
                .await;
            let _ = state
                .db
                .update_grants_path_prefix(&user.id, &src_virtual, &dst_virtual)
                .await;
            let _ = state
                .db
                .update_stars_path_prefix(&user.id, &src_virtual, &dst_virtual)
                .await;

            Ok(Json(json!({ "path": dst_virtual })))
        }
        ResolvedScope::SharedVirtualRoot => {
            Err(AppError::forbidden("Cannot rename Shared with me"))
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden("Read-only access to this shared item"));
            }
            if subpath == "/" {
                return Err(AppError::forbidden(
                    "Only the owner can rename the shared root item",
                ));
            }
            let (src_path, src_rel) = resolve_existing_no_follow(&grant_target_canon, &subpath)?;
            let segs = parse_safe_segments(&src_rel)?;
            let parent_rel = segments_to_virtual_path(&segs[..segs.len() - 1]);
            let (_, dst_path, dst_rel) =
                resolve_parent_and_new_name(&grant_target_canon, &parent_rel, &payload.new_name)?;

            if src_path == dst_path {
                return Ok(Json(json!({
                    "path": format!("/{SHARED_ROOT_SEGMENT}/{}{dst_rel}", grant.id)
                })));
            }
            if dst_path.exists() && !is_same_file_inode(&src_path, &dst_path) {
                return Err(AppError::conflict(
                    "An item with the new name already exists",
                ));
            }

            tokio::fs::rename(&src_path, &dst_path).await?;

            // Keep owner's share/grant paths in sync if nested items were shared
            let owner_old = format!("{}{src_rel}", grant.file_path.trim_end_matches('/'));
            let owner_new = format!("{}{dst_rel}", grant.file_path.trim_end_matches('/'));
            let _ = state
                .db
                .update_shares_path_prefix(&owner.id, &owner_old, &owner_new)
                .await;
            let _ = state
                .db
                .update_grants_path_prefix(&owner.id, &owner_old, &owner_new)
                .await;
            let _ = state
                .db
                .update_stars_path_prefix(&owner.id, &owner_old, &owner_new)
                .await;

            Ok(Json(json!({
                "path": format!("/{SHARED_ROOT_SEGMENT}/{}{dst_rel}", grant.id)
            })))
        }
    }
}

#[derive(Deserialize)]
pub struct CheckConflictsPayload {
    pub destination: String,
    pub names: Vec<String>,
}

pub async fn check_conflicts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CheckConflictsPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (base_canon, rel_dir) = match resolve_virtual_scope(&state, &user, &payload.destination)
        .await?
    {
        ResolvedScope::Home { root_canon } => resolve_existing(&root_canon, &payload.destination)?,
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot write directly into Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant_target_canon,
            subpath,
            permission,
            ..
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a directory"));
            }
            resolve_existing(&grant_target_canon, &subpath)?
        }
    };

    if !base_canon.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }
    let _ = rel_dir;

    let mut conflicts = Vec::new();
    for raw_name in payload.names.iter().take(1_000) {
        let Ok(segs) = parse_safe_segments(raw_name) else {
            continue;
        };
        if segs.is_empty() {
            continue;
        }
        let mut candidate = base_canon.clone();
        let mut escaped = false;
        for seg in &segs {
            candidate.push(seg);
            if !candidate.starts_with(&base_canon) {
                escaped = true;
                break;
            }
        }
        if escaped {
            continue;
        }
        if let Ok(sym_meta) = std::fs::symlink_metadata(&candidate) {
            let meta = if sym_meta.file_type().is_symlink() {
                std::fs::metadata(&candidate).unwrap_or(sym_meta)
            } else {
                sym_meta
            };
            let is_dir = meta.is_dir();
            conflicts.push(json!({
                "name": raw_name,
                "isDir": is_dir,
                "size": if is_dir { 0 } else { meta.len() },
                "modifiedAt": format_system_time(meta.modified()),
            }));
        }
    }

    Ok(Json(json!({ "conflicts": conflicts })))
}

#[derive(Deserialize)]
pub struct MultiTargetPayload {
    pub sources: Vec<String>,
    pub destination: String,
    #[serde(default)]
    pub conflict: Option<ConflictStrategy>,
}

pub async fn move_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    let strategy = payload.conflict.unwrap_or(ConflictStrategy::Fail);

    let dst_scope = resolve_virtual_scope(&state, &user, &payload.destination).await?;
    if !matches!(dst_scope, ResolvedScope::Home { .. }) {
        return Err(AppError::forbidden(
            "Moving items into or out of shared folders is not supported (use Copy instead)",
        ));
    }

    let (dst_dir, dst_virtual_dir) = resolve_existing(&root_canon, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let mut moved = 0usize;
    let mut skipped = 0usize;
    for src_rel in &payload.sources {
        let src_scope = resolve_virtual_scope(&state, &user, src_rel).await?;
        if !matches!(src_scope, ResolvedScope::Home { .. }) {
            return Err(AppError::forbidden(
                "Only items inside your own Home can be moved",
            ));
        }

        let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, src_rel)?;
        let file_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?
            .to_string();

        ensure_not_reserved_home_name(&dst_virtual_dir, &file_name)?;

        let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
        if dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix) {
            return Err(AppError::bad_request(
                "Cannot move a folder into itself or a subfolder",
            ));
        }

        let mut final_name = file_name.clone();
        let mut dst_path = dst_dir.join(&final_name);
        if src_path == dst_path {
            continue;
        }
        if std::fs::symlink_metadata(&dst_path).is_ok() {
            match strategy {
                ConflictStrategy::Fail => {
                    return Err(AppError::conflict(format!(
                        "\"{file_name}\" already exists in destination"
                    )));
                }
                ConflictStrategy::Skip => {
                    skipped += 1;
                    continue;
                }
                ConflictStrategy::KeepBoth => {
                    final_name = unique_numbered_name(&dst_dir, &file_name);
                    dst_path = dst_dir.join(&final_name);
                }
                ConflictStrategy::Overwrite => {
                    let src_is_dir = tokio::fs::symlink_metadata(&src_path)
                        .await
                        .map(|m| m.is_dir() && !m.file_type().is_symlink())
                        .unwrap_or(false);
                    let dst_is_dir = tokio::fs::symlink_metadata(&dst_path)
                        .await
                        .map(|m| m.is_dir() && !m.file_type().is_symlink())
                        .unwrap_or(false);
                    if src_is_dir != dst_is_dir {
                        return Err(AppError::conflict(format!(
                            "Cannot overwrite \"{file_name}\": type mismatch between file and folder"
                        )));
                    }
                    let existing_virtual = if dst_virtual_dir == "/" {
                        format!("/{final_name}")
                    } else {
                        format!("{dst_virtual_dir}/{final_name}")
                    };
                    delete_no_follow(&dst_path).await?;
                    state.quota_cache.invalidate_user(&user.id);
                    let _ = state
                        .db
                        .delete_shares_under_path(&user.id, &existing_virtual)
                        .await;
                    let _ = state
                        .db
                        .delete_grants_under_path(&user.id, &existing_virtual)
                        .await;
                    let _ = state
                        .db
                        .delete_stars_under_path(&user.id, &existing_virtual)
                        .await;
                }
            }
        }

        move_path_safe(
            &src_path,
            &dst_path,
            &root_canon,
            state.config.puid,
            state.config.pgid,
        )
        .await?;
        let new_virtual = if dst_virtual_dir == "/" {
            format!("/{final_name}")
        } else {
            format!("{dst_virtual_dir}/{final_name}")
        };
        let _ = state
            .db
            .update_shares_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        let _ = state
            .db
            .update_grants_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        let _ = state
            .db
            .update_stars_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        moved += 1;
    }

    Ok(Json(json!({ "moved": moved, "skipped": skipped })))
}

pub(crate) async fn move_path_safe(
    src: &Path,
    dst: &Path,
    root_canon: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<()> {
    match tokio::fs::rename(src, dst).await {
        Ok(()) => Ok(()),
        Err(e) if is_cross_device_error(&e) => {
            copy_recursive_safe(src, dst, root_canon, puid, pgid).await?;
            delete_no_follow(src).await?;
            Ok(())
        }
        Err(e) => Err(AppError::from(e)),
    }
}

pub fn is_cross_device_error(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        err.raw_os_error() == Some(libc::EXDEV)
    }
    #[cfg(not(unix))]
    {
        let _ = err;
        false
    }
}

pub fn unique_numbered_name(dir: &Path, original: &str) -> String {
    if std::fs::symlink_metadata(dir.join(original)).is_err() {
        return original.to_string();
    }
    let (stem, ext) = if let Some(dot_idx) = original.rfind('.') {
        if dot_idx == 0 {
            (original, "")
        } else {
            (&original[..dot_idx], &original[dot_idx..])
        }
    } else {
        (original, "")
    };

    for i in 1..=9999 {
        let label = format!("{stem} ({i}){ext}");
        if std::fs::symlink_metadata(dir.join(&label)).is_err() {
            return label;
        }
    }
    format!("{stem}-{}{ext}", uuid::Uuid::new_v4())
}

fn is_same_file_inode(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(ma), Ok(mb)) = (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
            return ma.dev() == mb.dev() && ma.ino() == mb.ino();
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

pub async fn copy_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let strategy = payload.conflict.unwrap_or(ConflictStrategy::KeepBoth);

    let dst_scope = resolve_virtual_scope(&state, &user, &payload.destination).await?;
    if !matches!(dst_scope, ResolvedScope::Home { .. }) {
        return Err(AppError::forbidden(
            "Destination must be inside your own Home directory",
        ));
    }

    let (dst_dir, dst_virtual_dir) = resolve_existing(&home_root, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let _quota_guard = state.quota_cache.lock_user(&user.id).await;
    let mut running_added: u64 = 0;
    let mut copied = 0usize;
    let mut skipped = 0usize;
    for src_rel in &payload.sources {
        // Copying FROM a shared item (even as Viewer) INTO your own Home IS allowed!
        let (src_root, src_path, is_same_home, src_virtual) =
            match resolve_virtual_scope(&state, &user, src_rel).await? {
                ResolvedScope::Home { root_canon } => {
                    let (p, v) = resolve_existing(&root_canon, src_rel)?;
                    (root_canon, p, true, v)
                }
                ResolvedScope::SharedVirtualRoot => {
                    return Err(AppError::bad_request("Cannot copy the virtual Shared root"));
                }
                ResolvedScope::SharedGrant {
                    grant_target_canon,
                    subpath,
                    ..
                } => {
                    let (p, _) = resolve_existing(&grant_target_canon, &subpath)?;
                    (grant_target_canon, p, false, String::new())
                }
            };

        if is_same_home && src_path.is_dir() {
            let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
            if dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix) {
                return Err(AppError::bad_request(
                    "Cannot copy a folder into itself or a subfolder",
                ));
            }
        }

        let orig_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?;
        ensure_not_reserved_home_name(&dst_virtual_dir, orig_name)?;

        let direct_dst = dst_dir.join(orig_name);
        let mut overwrite_existing = false;
        let new_name = if std::fs::symlink_metadata(&direct_dst).is_ok() {
            match strategy {
                ConflictStrategy::Fail => {
                    return Err(AppError::conflict(format!(
                        "\"{orig_name}\" already exists in destination"
                    )));
                }
                ConflictStrategy::Skip => {
                    skipped += 1;
                    continue;
                }
                ConflictStrategy::KeepBoth => unique_numbered_name(&dst_dir, orig_name),
                ConflictStrategy::Overwrite => {
                    if src_path == direct_dst {
                        skipped += 1;
                        continue;
                    }
                    let src_is_dir = src_path.is_dir();
                    let dst_is_dir = direct_dst.is_dir();
                    if src_is_dir != dst_is_dir {
                        return Err(AppError::conflict(format!(
                            "Cannot overwrite \"{orig_name}\": type mismatch between file and folder"
                        )));
                    }
                    overwrite_existing = true;
                    orig_name.to_string()
                }
            }
        } else {
            orig_name.to_string()
        };

        let src_for_size = src_path.clone();
        let add_bytes = tokio::task::spawn_blocking(move || {
            crate::routes::trash::entry_disk_size(&src_for_size)
        })
        .await
        .unwrap_or(0);
        let replacing_bytes = if overwrite_existing {
            let dst_for_size = direct_dst.clone();
            tokio::task::spawn_blocking(move || {
                crate::routes::trash::entry_disk_size(&dst_for_size)
            })
            .await
            .unwrap_or(0)
        } else {
            0
        };

        // Check cumulative quota BEFORE deleting any existing destination on Overwrite
        let net_delta = add_bytes.saturating_sub(replacing_bytes);
        if let Err(err) =
            enforce_user_quota(&state, &user, running_added.saturating_add(net_delta)).await
        {
            if copied > 0 {
                state.quota_cache.invalidate_user(&user.id);
            }
            return Err(err);
        }

        if overwrite_existing {
            delete_no_follow(&direct_dst).await?;
        }

        let dst_path = dst_dir.join(new_name);
        copy_recursive_safe(
            &src_path,
            &dst_path,
            &src_root,
            state.config.puid,
            state.config.pgid,
        )
        .await?;
        running_added = running_added.saturating_add(net_delta);
        copied += 1;
    }
    if copied > 0 {
        state.quota_cache.invalidate_user(&user.id);
    }

    Ok(Json(json!({ "copied": copied, "skipped": skipped })))
}

pub(crate) async fn copy_recursive_safe(
    src: &Path,
    dst: &Path,
    _root_canon: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<()> {
    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((cur_src, cur_dst)) = stack.pop() {
        let sym_meta = tokio::fs::symlink_metadata(&cur_src).await?;
        // Never follow symlinks when copying to prevent infinite directory loops and quota multiplication
        if sym_meta.file_type().is_symlink() {
            continue;
        }

        if sym_meta.is_dir() {
            tokio::fs::create_dir_all(&cur_dst).await?;
            apply_ownership(&cur_dst, puid, pgid);
            let mut rd = tokio::fs::read_dir(&cur_src).await?;
            while let Some(entry) = rd.next_entry().await? {
                let child_src = entry.path();
                let child_dst = cur_dst.join(entry.file_name());
                let is_symlink = entry
                    .file_type()
                    .await
                    .map(|t| t.is_symlink())
                    .unwrap_or(false);
                if is_symlink {
                    continue;
                }
                stack.push((child_src, child_dst));
            }
        } else if sym_meta.is_file() {
            tokio::fs::copy(&cur_src, &cur_dst).await?;
            apply_ownership(&cur_dst, puid, pgid);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct DeletePayload {
    pub paths: Vec<String>,
    #[serde(default)]
    pub permanent: bool,
}

pub async fn delete_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<DeletePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;

    let mut deleted = 0usize;
    for rel in &payload.paths {
        match resolve_virtual_scope(&state, &user, rel).await? {
            ResolvedScope::Home { root_canon } => {
                let (target, virtual_path) = resolve_existing_no_follow(&root_canon, rel)?;
                if payload.permanent {
                    delete_no_follow(&target).await?;
                    let _ = state
                        .db
                        .delete_shares_under_path(&user.id, &virtual_path)
                        .await;
                    let _ = state
                        .db
                        .delete_grants_under_path(&user.id, &virtual_path)
                        .await;
                    let _ = state
                        .db
                        .delete_stars_under_path(&user.id, &virtual_path)
                        .await;
                } else {
                    crate::routes::trash::move_to_user_trash(
                        &state,
                        &user,
                        &target,
                        &root_canon,
                        &virtual_path,
                    )
                    .await?;
                }
                deleted += 1;
                state.quota_cache.invalidate_user(&user.id);
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::forbidden("Cannot delete Shared with me"));
            }
            ResolvedScope::SharedGrant {
                grant,
                owner,
                grant_target_canon,
                subpath,
                permission,
            } => {
                if subpath == "/" {
                    // Deleting the top-level shared item removes your grant ("leave share") without touching owner's file!
                    state.db.delete_file_grant(&grant.id).await?;
                    deleted += 1;
                } else {
                    if !permission.can_write() {
                        return Err(AppError::forbidden(
                            "Read-only access to this shared folder",
                        ));
                    }
                    let (target, rel_inside) =
                        resolve_existing_no_follow(&grant_target_canon, &subpath)?;
                    let owner_path =
                        format!("{}{rel_inside}", grant.file_path.trim_end_matches('/'));
                    if payload.permanent {
                        delete_no_follow(&target).await?;
                        let _ = state
                            .db
                            .delete_shares_under_path(&owner.id, &owner_path)
                            .await;
                        let _ = state
                            .db
                            .delete_grants_under_path(&owner.id, &owner_path)
                            .await;
                        let _ = state
                            .db
                            .delete_stars_under_path(&owner.id, &owner_path)
                            .await;
                    } else {
                        crate::routes::trash::move_to_user_trash(
                            &state,
                            &owner,
                            &target,
                            &grant_target_canon,
                            &owner_path,
                        )
                        .await?;
                    }
                    deleted += 1;
                    state.quota_cache.invalidate_user(&owner.id);
                }
            }
        }
    }

    if deleted > 0 {
        let action = if payload.permanent {
            "files.delete_permanent"
        } else {
            "files.trash"
        };
        let target_label = if payload.paths.len() == 1 {
            payload.paths[0].as_str()
        } else {
            "multiple"
        };
        state
            .record_audit(
                Some(&user),
                &user.username,
                action,
                target_label,
                &format!("{deleted} item(s)"),
                &headers,
            )
            .await;
    }

    Ok(Json(json!({
        "deleted": deleted,
        "trashed": !payload.permanent,
    })))
}

pub async fn delete_no_follow(path: &Path) -> AppResult<()> {
    let meta = tokio::fs::symlink_metadata(path).await?;
    if meta.file_type().is_symlink() || meta.is_file() {
        tokio::fs::remove_file(path).await?;
    } else if meta.is_dir() {
        tokio::fs::remove_dir_all(path).await?;
    }
    Ok(())
}
