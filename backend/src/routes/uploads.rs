use std::path::{Path, PathBuf};

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::auth::get_authenticated_user;
use crate::db::UploadSession;
use crate::error::{AppError, AppResult};
use crate::routes::files::{is_cross_device_error, unique_numbered_name, ConflictStrategy};
use crate::security::access::{
    ensure_not_reserved_home_name, resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT,
};
use crate::security::path::{
    apply_ownership, parse_safe_segments, resolve_existing, resolve_parent_and_new_name,
    segments_to_virtual_path, validate_entry_name,
};
use crate::security::quota::enforce_user_quota;
use crate::state::AppState;

const MAX_TOTAL_CHUNKS: i64 = 100_000;

pub fn parse_upload_uuid(raw: &str) -> AppResult<Uuid> {
    Uuid::parse_str(raw.trim()).map_err(|_| AppError::bad_request("Invalid upload session ID"))
}

pub fn validate_upload_dimensions(total_size: i64, total_chunks: i64) -> AppResult<()> {
    if total_size < 0 {
        return Err(AppError::bad_request("totalSize must be non-negative"));
    }
    if total_size == 0 {
        if total_chunks != 1 {
            return Err(AppError::bad_request(
                "totalChunks must be 1 for empty files",
            ));
        }
        return Ok(());
    }
    let max_allowed = total_size.min(MAX_TOTAL_CHUNKS);
    if total_chunks <= 0 || total_chunks > max_allowed {
        return Err(AppError::bad_request("totalChunks out of allowed range"));
    }
    Ok(())
}

pub fn is_upload_session_expired(session: &UploadSession) -> bool {
    DateTime::parse_from_rfc3339(&session.expires_at)
        .map(|dt| dt.with_timezone(&Utc) <= Utc::now())
        .unwrap_or(true)
}

pub fn safe_upload_temp_dir(temp_dir: &Path, upload_uuid: Uuid) -> AppResult<PathBuf> {
    let uploads_root = temp_dir.join("uploads");
    std::fs::create_dir_all(&uploads_root)?;
    let uploads_canon = std::fs::canonicalize(&uploads_root)?;
    // Reconstruct canonical hyphenated UUID string strictly from 128-bit integer value
    let clean_segment = Uuid::from_u128(upload_uuid.as_u128())
        .hyphenated()
        .to_string();
    let candidate = uploads_canon.join(clean_segment);
    if !candidate.starts_with(&uploads_canon) {
        return Err(AppError::forbidden("Invalid upload staging path"));
    }
    Ok(candidate)
}

fn default_upload_conflict() -> ConflictStrategy {
    ConflictStrategy::Overwrite
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitUploadPayload {
    pub target_dir: String,
    pub filename: String,
    pub relative_path: Option<String>,
    pub total_size: i64,
    pub total_chunks: i64,
    #[serde(default = "default_upload_conflict")]
    pub conflict: ConflictStrategy,
}

async fn resolve_writable_upload_target(
    state: &AppState,
    user: &crate::db::User,
    target_dir: &str,
) -> AppResult<(PathBuf, String, String, crate::db::User)> {
    match resolve_virtual_scope(state, user, target_dir).await? {
        ResolvedScope::Home { root_canon } => {
            let (_, virtual_dir) = resolve_existing(&root_canon, target_dir)?;
            Ok((root_canon, virtual_dir, String::new(), user.clone()))
        }
        ResolvedScope::SharedVirtualRoot => Err(AppError::forbidden(
            "Cannot upload directly into Shared with me",
        )),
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
                return Err(AppError::bad_request("Target is not a directory"));
            }
            Ok((
                grant_target_canon,
                subpath,
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id),
                (*owner).clone(),
            ))
        }
    }
}

pub async fn init_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<InitUploadPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (base_canon, rel_dir, virtual_prefix, quota_owner) =
        resolve_writable_upload_target(&state, &user, &payload.target_dir).await?;
    let _ = resolve_existing(&base_canon, &rel_dir)?;

    validate_upload_dimensions(payload.total_size, payload.total_chunks)?;

    let valid_name = validate_entry_name(&payload.filename)?.to_string();

    // Validate optional relative path (for folder uploads)
    let clean_rel = if let Some(ref rel) = payload.relative_path {
        let segs = parse_safe_segments(rel)?;
        if segs.is_empty() {
            None
        } else {
            if virtual_prefix.is_empty() && rel_dir == "/" {
                ensure_not_reserved_home_name("/", &segs[0])?;
            }
            Some(segs.join("/"))
        }
    } else {
        if virtual_prefix.is_empty() && rel_dir == "/" {
            ensure_not_reserved_home_name("/", &valid_name)?;
        }
        None
    };

    let mut check_path = base_canon.clone();
    for seg in parse_safe_segments(&rel_dir)? {
        check_path.push(seg);
    }
    if let Some(ref rel) = clean_rel {
        for seg in parse_safe_segments(rel)? {
            check_path.push(seg);
        }
    } else {
        check_path.push(&valid_name);
    }
    let existing_size = if check_path.starts_with(&base_canon) {
        std::fs::symlink_metadata(&check_path)
            .ok()
            .filter(|m| m.is_file() && !m.file_type().is_symlink())
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };

    if payload.conflict == ConflictStrategy::Fail
        && check_path.starts_with(&base_canon)
        && std::fs::symlink_metadata(&check_path).is_ok()
    {
        return Err(AppError::conflict(format!(
            "\"{valid_name}\" already exists"
        )));
    }

    let additional_bytes = if payload.conflict == ConflictStrategy::Overwrite {
        (payload.total_size.max(0) as u64).saturating_sub(existing_size)
    } else {
        payload.total_size.max(0) as u64
    };
    enforce_user_quota(&state, &quota_owner, additional_bytes).await?;

    let upload_uuid = Uuid::new_v4();
    let upload_id = upload_uuid.to_string();
    let dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
    tokio::fs::create_dir_all(&dir).await?;

    let stored_target_dir = if virtual_prefix.is_empty() {
        rel_dir
    } else if rel_dir == "/" {
        virtual_prefix
    } else {
        format!("{virtual_prefix}{rel_dir}")
    };

    let expires_at = (Utc::now() + Duration::hours(24)).to_rfc3339();
    state
        .db
        .create_upload_session(&UploadSession {
            id: upload_id.clone(),
            user_id: user.id,
            target_dir: stored_target_dir,
            relative_path: clean_rel,
            filename: valid_name,
            total_size: payload.total_size,
            total_chunks: payload.total_chunks,
            received_chunks_json: "[]".to_string(),
            conflict_policy: payload.conflict.as_str().to_string(),
            expires_at,
        })
        .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "uploadId": upload_id,
            "receivedChunks": Vec::<usize>::new(),
        })),
    ))
}

pub async fn write_verified_chunk(
    temp_root: &Path,
    upload_uuid: Uuid,
    total_chunks: i64,
    total_size: i64,
    index: usize,
    body: &[u8],
) -> AppResult<()> {
    if total_chunks <= 0 || index as i64 >= total_chunks {
        return Err(AppError::bad_request("Chunk index out of bounds"));
    }
    if total_size < 0 {
        return Err(AppError::bad_request("Invalid upload session size"));
    }
    let declared_total = total_size as u64;
    if (body.len() as u64) > declared_total {
        return Err(AppError::bad_request(
            "Uploaded chunk exceeds declared totalSize",
        ));
    }

    let safe_index = (0..(total_chunks as usize))
        .find(|&i| i == index)
        .ok_or_else(|| AppError::bad_request("Chunk index out of bounds"))?;
    let dir = safe_upload_temp_dir(temp_root, upload_uuid)?;
    tokio::fs::create_dir_all(&dir).await?;
    let uploads_canon = std::fs::canonicalize(temp_root.join("uploads"))?;
    let dir_canon = std::fs::canonicalize(&dir)?;
    if !dir_canon.starts_with(&uploads_canon) {
        return Err(AppError::forbidden("Invalid upload staging path"));
    }

    let target_name = format!("chunk_{safe_index}.part");
    let mut existing_other_bytes: u64 = 0;
    let mut rd = tokio::fs::read_dir(&dir_canon).await?;
    while let Some(entry) = rd.next_entry().await? {
        let name = entry.file_name();
        let Some(name_s) = name.to_str() else {
            continue;
        };
        if name_s == target_name {
            continue;
        }
        if name_s.starts_with("chunk_") && name_s.ends_with(".part") {
            if let Ok(meta) = entry.metadata().await {
                if meta.is_file() {
                    existing_other_bytes = existing_other_bytes.saturating_add(meta.len());
                }
            }
        }
    }

    if existing_other_bytes.saturating_add(body.len() as u64) > declared_total {
        return Err(AppError::bad_request(
            "Uploaded chunk data exceeds declared totalSize",
        ));
    }

    let chunk_path = dir_canon.join(&target_name);
    if chunk_path.parent() != Some(dir_canon.as_path()) {
        return Err(AppError::forbidden("Invalid chunk path"));
    }
    tokio::fs::write(&chunk_path, body).await?;
    Ok(())
}

pub async fn assemble_verified_chunks(
    temp_root: &Path,
    upload_uuid: Uuid,
    total_chunks: i64,
    expected_size: i64,
) -> AppResult<(PathBuf, PathBuf, i64)> {
    let temp_dir = safe_upload_temp_dir(temp_root, upload_uuid)?;
    let assembled_path = temp_dir.join("assembled.tmp");

    let mut out = tokio::fs::File::create(&assembled_path).await?;
    let mut written_total: i64 = 0;
    let mut buf = vec![0u8; 256 * 1024];

    for i in 0..(total_chunks as usize) {
        let chunk_path = temp_dir.join(format!("chunk_{i}.part"));
        if !chunk_path.exists() {
            let _ = tokio::fs::remove_file(&assembled_path).await;
            return Err(AppError::bad_request(format!("Missing chunk {i}")));
        }
        let mut chunk_file = tokio::fs::File::open(&chunk_path).await?;
        loop {
            let n = chunk_file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            written_total = written_total.saturating_add(n as i64);
            if written_total > expected_size {
                drop(out);
                let _ = tokio::fs::remove_file(&assembled_path).await;
                return Err(AppError::bad_request(
                    "Assembled upload exceeds declared totalSize",
                ));
            }
            out.write_all(&buf[..n]).await?;
        }
    }
    out.flush().await?;
    drop(out);

    if written_total != expected_size {
        let _ = tokio::fs::remove_file(&assembled_path).await;
        return Err(AppError::bad_request(format!(
            "Assembled size mismatch: expected {expected_size}, got {written_total}"
        )));
    }

    Ok((temp_dir, assembled_path, written_total))
}

async fn stage_into_parent_dir(
    assembled_path: &Path,
    parent_canon: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<PathBuf> {
    let staging_in_target = parent_canon.join(format!(".ferrodrive-tmp-{}", Uuid::new_v4()));
    let copy_res = async {
        let mut src = tokio::fs::File::open(assembled_path).await?;
        let mut dst = tokio::fs::File::create(&staging_in_target).await?;
        tokio::io::copy(&mut src, &mut dst).await?;
        dst.flush().await?;
        dst.sync_all().await?;
        drop(dst);
        apply_ownership(&staging_in_target, puid, pgid);
        Ok::<(), std::io::Error>(())
    }
    .await;

    if let Err(copy_err) = copy_res {
        let _ = tokio::fs::remove_file(&staging_in_target).await;
        return Err(AppError::from(copy_err));
    }
    Ok(staging_in_target)
}

pub async fn commit_assembled_file(
    assembled_path: &Path,
    parent_canon: &Path,
    final_target: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<()> {
    match tokio::fs::rename(assembled_path, final_target).await {
        Ok(()) => {
            apply_ownership(final_target, puid, pgid);
            Ok(())
        }
        Err(e) if is_cross_device_error(&e) => {
            let staging = stage_into_parent_dir(assembled_path, parent_canon, puid, pgid).await?;
            if let Err(ren_err) = tokio::fs::rename(&staging, final_target).await {
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(AppError::from(ren_err));
            }
            Ok(())
        }
        Err(e) => Err(AppError::from(e)),
    }
}

/// Atomically commits an assembled file without overwriting any existing entry (`KeepBoth`).
/// Uses `hard_link` + retry loop on `AlreadyExists` to eliminate TOCTOU races between concurrent uploads.
pub async fn commit_assembled_file_keep_both(
    assembled_path: &Path,
    parent_canon: &Path,
    desired_name: &str,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<(PathBuf, String)> {
    let staging = parent_canon.join(format!(".ferrodrive-tmp-{}", Uuid::new_v4()));
    let moved_direct = match tokio::fs::rename(assembled_path, &staging).await {
        Ok(()) => {
            apply_ownership(&staging, puid, pgid);
            true
        }
        Err(e) if is_cross_device_error(&e) => {
            let mut src = tokio::fs::File::open(assembled_path).await?;
            let mut dst = tokio::fs::File::create(&staging).await?;
            let copy_res = async {
                tokio::io::copy(&mut src, &mut dst).await?;
                dst.flush().await?;
                dst.sync_all().await?;
                Ok::<(), std::io::Error>(())
            }
            .await;
            drop(dst);
            if let Err(copy_err) = copy_res {
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(AppError::from(copy_err));
            }
            apply_ownership(&staging, puid, pgid);
            false
        }
        Err(e) => return Err(AppError::from(e)),
    };
    let _ = moved_direct;

    for _ in 0..32 {
        let candidate_name = unique_numbered_name(parent_canon, desired_name);
        let candidate_path = parent_canon.join(&candidate_name);
        if !candidate_path.starts_with(parent_canon) {
            let _ = tokio::fs::remove_file(&staging).await;
            return Err(AppError::forbidden("Invalid destination path"));
        }
        match tokio::fs::hard_link(&staging, &candidate_path).await {
            Ok(()) => {
                let _ = tokio::fs::remove_file(&staging).await;
                return Ok((candidate_path, candidate_name));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                #[cfg(unix)]
                let fallback_allowed = matches!(
                    e.raw_os_error(),
                    Some(libc::EPERM) | Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP)
                );
                #[cfg(not(unix))]
                let fallback_allowed = false;
                if fallback_allowed {
                    if let Err(ren_err) = tokio::fs::rename(&staging, &candidate_path).await {
                        let _ = tokio::fs::remove_file(&staging).await;
                        return Err(AppError::from(ren_err));
                    }
                    return Ok((candidate_path, candidate_name));
                }
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(AppError::from(e));
            }
        }
    }

    let _ = tokio::fs::remove_file(&staging).await;
    Err(AppError::conflict(
        "Could not allocate a unique filename due to concurrent uploads",
    ))
}

pub async fn upload_chunk(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((upload_id, index)): AxumPath<(String, usize)>,
    body: Bytes,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();
    let session = state
        .db
        .get_upload_session(&clean_id)
        .await?
        .ok_or_else(|| AppError::not_found("Upload session not found"))?;

    if session.user_id != user.id || session.target_dir.starts_with("@filedrop:") {
        return Err(AppError::forbidden(
            "Not authorized for this upload session",
        ));
    }
    if is_upload_session_expired(&session) {
        let _ = state.db.delete_upload_session(&clean_id).await;
        if let Ok(dir) = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid) {
            let _ = tokio::fs::remove_dir_all(&dir).await;
        }
        return Err(AppError::gone("Upload session expired"));
    }

    write_verified_chunk(
        &state.config.temp_dir,
        upload_uuid,
        session.total_chunks,
        session.total_size,
        index,
        &body,
    )
    .await?;

    Ok(Json(json!({
        "chunk": index,
        "size": body.len(),
    })))
}

pub async fn complete_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(upload_id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();

    // Atomically claim the upload session so concurrent /complete requests cannot race
    let Some(session) = state
        .db
        .claim_upload_session(&clean_id, Some(&user.id), None, true)
        .await?
    else {
        if let Some(existing) = state.db.get_upload_session(&clean_id).await? {
            if existing.user_id != user.id || existing.target_dir.starts_with("@filedrop:") {
                return Err(AppError::forbidden(
                    "Not authorized for this upload session",
                ));
            }
        }
        return Err(AppError::not_found("Upload session not found"));
    };

    let temp_dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
    if is_upload_session_expired(&session) {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(AppError::gone("Upload session expired"));
    }

    let (root_canon, rel_target_dir, virtual_prefix, quota_owner) =
        match resolve_writable_upload_target(&state, &user, &session.target_dir).await {
            Ok(res) => res,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                return Err(e);
            }
        };

    let (final_parent_virtual, final_name) = if let Some(ref rel) = session.relative_path {
        let mut base_segs = parse_safe_segments(&rel_target_dir)?;
        let rel_segs = parse_safe_segments(rel)?;
        if rel_segs.is_empty() {
            (rel_target_dir.clone(), session.filename.clone())
        } else {
            let file_seg = rel_segs[rel_segs.len() - 1].clone();
            base_segs.extend(rel_segs[..rel_segs.len() - 1].iter().cloned());
            let mut walk = root_canon.clone();
            for seg in &base_segs {
                walk.push(seg);
                if let Ok(meta) = std::fs::symlink_metadata(&walk) {
                    if meta.file_type().is_symlink() {
                        let canon = std::fs::canonicalize(&walk)
                            .map_err(|_| AppError::forbidden("Symlink escapes root"))?;
                        if !canon.starts_with(&root_canon) {
                            return Err(AppError::forbidden("Symlink escapes allowed root"));
                        }
                    }
                } else {
                    tokio::fs::create_dir(&walk).await?;
                    apply_ownership(&walk, state.config.puid, state.config.pgid);
                }
            }
            (segments_to_virtual_path(&base_segs), file_seg)
        }
    } else {
        (rel_target_dir.clone(), session.filename.clone())
    };

    let (parent_canon, final_target, mut final_rel_virtual) =
        match resolve_parent_and_new_name(&root_canon, &final_parent_virtual, &final_name) {
            Ok(res) => res,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                return Err(e);
            }
        };

    let conflict_strategy = ConflictStrategy::from_db(&session.conflict_policy);
    if std::fs::symlink_metadata(&final_target).is_ok() {
        match conflict_strategy {
            ConflictStrategy::Fail => {
                let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                return Err(AppError::conflict(format!(
                    "\"{final_name}\" already exists"
                )));
            }
            ConflictStrategy::Skip => {
                let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                let full_virtual = if virtual_prefix.is_empty() {
                    final_rel_virtual
                } else {
                    format!("{virtual_prefix}{final_rel_virtual}")
                };
                return Ok(Json(json!({
                    "path": full_virtual,
                    "size": 0,
                    "skipped": true,
                })));
            }
            ConflictStrategy::KeepBoth => {}
            ConflictStrategy::Overwrite => {
                if final_target.is_dir() {
                    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                    return Err(AppError::conflict(format!(
                        "Cannot overwrite folder \"{final_name}\" with a file"
                    )));
                }
            }
        }
    }

    let (temp_dir, assembled_path, written_total) = match assemble_verified_chunks(
        &state.config.temp_dir,
        upload_uuid,
        session.total_chunks,
        session.total_size,
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(e);
        }
    };

    // Serialize quota check + commit + cache invalidation per owner
    let _quota_guard = state.quota_cache.lock_user(&quota_owner.id).await;
    let replacing_size = if conflict_strategy == ConflictStrategy::Overwrite {
        std::fs::symlink_metadata(&final_target)
            .ok()
            .filter(|m| m.is_file() && !m.file_type().is_symlink())
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    let commit_delta = (written_total.max(0) as u64).saturating_sub(replacing_size);
    if let Err(quota_err) = enforce_user_quota(&state, &quota_owner, commit_delta).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(quota_err);
    }

    let commit_res = if conflict_strategy == ConflictStrategy::KeepBoth {
        commit_assembled_file_keep_both(
            &assembled_path,
            &parent_canon,
            &final_name,
            state.config.puid,
            state.config.pgid,
        )
        .await
        .map(|(_, actual_name)| {
            final_rel_virtual = if final_parent_virtual == "/" {
                format!("/{actual_name}")
            } else {
                format!("{final_parent_virtual}/{actual_name}")
            };
        })
    } else {
        commit_assembled_file(
            &assembled_path,
            &parent_canon,
            &final_target,
            state.config.puid,
            state.config.pgid,
        )
        .await
    };
    if let Err(e) = commit_res {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(e);
    }
    state.quota_cache.invalidate_user(&quota_owner.id);
    let _ = tokio::fs::remove_dir_all(&temp_dir).await;

    let full_virtual = if virtual_prefix.is_empty() {
        final_rel_virtual
    } else {
        format!("{virtual_prefix}{final_rel_virtual}")
    };

    Ok(Json(json!({
        "path": full_virtual,
        "size": written_total,
    })))
}

pub async fn cancel_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(upload_id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();
    if let Some(session) = state.db.get_upload_session(&clean_id).await? {
        if session.user_id != user.id {
            return Err(AppError::forbidden(
                "Not authorized for this upload session",
            ));
        }
        let _ = state.db.delete_upload_session(&clean_id).await;
        let temp_dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
        if temp_dir.exists() {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        }
    }
    Ok(Json(json!({ "ok": true })))
}
