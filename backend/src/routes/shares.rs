use std::collections::BTreeSet;
use std::path::Path;

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::auth::{
    build_cookie, extract_cookie, get_authenticated_user, hash_password, sign_share_access,
    user_root_dir, verify_password, verify_share_access,
};
use crate::db::{Share, UploadSession};
use crate::error::{AppError, AppResult};
use crate::routes::files::{
    build_breadcrumbs, classify_file, format_system_time, is_cross_device_error,
    read_directory_items, stream_file_with_range, stream_zip_response, unique_numbered_name,
    ConflictStrategy,
};
use crate::routes::uploads::{parse_upload_uuid, safe_upload_temp_dir};
use crate::security::path::{
    apply_ownership, ensure_root_canon, resolve_existing, validate_entry_name,
};
use crate::security::quota::enforce_user_quota;
use crate::state::AppState;
use crate::zip_stream::ZipSourceItem;

fn generate_share_token() -> String {
    let mut bytes = [0u8; 18];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn share_cookie_name(token: &str) -> String {
    format!("ferrodrive_share_{token}")
}

fn share_is_expired(share: &Share) -> bool {
    if let Some(ref exp) = share.expires_at {
        if let Ok(dt) = DateTime::parse_from_rfc3339(exp) {
            if dt.with_timezone(&Utc) <= Utc::now() {
                return true;
            }
        }
    }
    false
}

fn share_reached_limit(share: &Share) -> bool {
    if let Some(max) = share.max_downloads {
        return share.download_count >= max;
    }
    false
}

fn share_to_json(share: &Share, base_url: &str) -> serde_json::Value {
    let name = Path::new(&share.file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&share.file_path)
        .to_string();
    json!({
        "id": share.id,
        "token": share.token,
        "url": format!("{}/s/{}", base_url.trim_end_matches('/'), share.token),
        "filePath": share.file_path,
        "name": name,
        "isDir": share.is_dir,
        "mode": share.share_mode,
        "hasPassword": share.password_hash.is_some(),
        "expiresAt": share.expires_at,
        "maxDownloads": share.max_downloads,
        "downloadCount": share.download_count,
        "createdAt": share.created_at,
    })
}

fn share_has_valid_access_cookie(state: &AppState, headers: &HeaderMap, share: &Share) -> bool {
    if share.password_hash.is_none() {
        return true;
    }
    let cname = share_cookie_name(&share.token);
    let Some(val) = extract_cookie(headers, &cname) else {
        return false;
    };
    verify_share_access(&state.config.session_secret, &share.token, &val)
}

#[derive(Deserialize)]
pub struct ListSharesQuery {
    pub path: Option<String>,
}

pub async fn list_shares(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListSharesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let base_url = state.effective_base_url(&headers).await;
    let filter = query.path.as_deref().filter(|p| !p.is_empty());
    let shares = state.db.list_shares_by_owner(&user.id, filter).await?;
    let list: Vec<serde_json::Value> = shares
        .iter()
        .filter(|s| !share_is_expired(s))
        .map(|s| share_to_json(s, &base_url))
        .collect();
    Ok(Json(json!({ "shares": list })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSharePayload {
    pub path: String,
    pub expires_at: Option<String>,
    pub password: Option<String>,
    pub max_downloads: Option<i64>,
    #[serde(default)]
    pub mode: Option<String>,
}

pub async fn create_share(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateSharePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if !state.runtime_settings.read().await.allow_public_shares {
        return Err(AppError::forbidden(
            "Public share links are currently disabled by the administrator",
        ));
    }
    let base_url = state.effective_base_url(&headers).await;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (target, virtual_path) = resolve_existing(&root_canon, &payload.path)?;
    if virtual_path == "/" {
        return Err(AppError::bad_request(
            "Sharing the entire root directory is not allowed",
        ));
    }

    let expires_at = if let Some(ref raw) = payload.expires_at {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            let parsed = DateTime::parse_from_rfc3339(trimmed)
                .map_err(|_| AppError::bad_request("Invalid expiresAt timestamp"))?;
            Some(parsed.with_timezone(&Utc).to_rfc3339())
        }
    } else {
        None
    };

    let password_hash = if let Some(ref pw) = payload.password {
        if !pw.is_empty() {
            Some(hash_password(pw)?)
        } else {
            None
        }
    } else {
        None
    };

    let max_downloads = payload.max_downloads.filter(|&m| m > 0);
    let share_mode = match payload.mode.as_deref().map(str::trim) {
        None | Some("") | Some("download") => "download".to_string(),
        Some("upload") => {
            if !target.is_dir() {
                return Err(AppError::bad_request(
                    "File drop links can only be created for folders",
                ));
            }
            "upload".to_string()
        }
        Some(_) => {
            return Err(AppError::bad_request(
                "Invalid share mode (expected 'download' or 'upload')",
            ))
        }
    };

    let share = Share {
        id: Uuid::new_v4().to_string(),
        token: generate_share_token(),
        owner_id: user.id.clone(),
        file_path: virtual_path,
        is_dir: target.is_dir(),
        share_mode,
        password_hash,
        expires_at,
        max_downloads,
        download_count: 0,
        created_at: Utc::now().to_rfc3339(),
    };

    state.db.create_share(&share).await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "share.create",
            &share.file_path,
            &format!(
                "Created public share link (mode={}, password={}, expires={})",
                share.share_mode,
                share.password_hash.is_some(),
                share.expires_at.as_deref().unwrap_or("never")
            ),
            &headers,
        )
        .await;
    Ok(Json(share_to_json(&share, &base_url)))
}

pub async fn delete_share(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let deleted = state.db.delete_share(&id, &user.id).await?;
    if !deleted {
        return Err(AppError::not_found("Share link not found"));
    }
    state
        .record_audit(
            Some(&user),
            &user.username,
            "share.delete",
            &id,
            "Deleted public share link",
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct PublicSubpathQuery {
    #[serde(default = "default_subpath")]
    pub subpath: String,
    pub inline: Option<String>,
}

fn default_subpath() -> String {
    "/".to_string()
}

pub async fn get_public_share(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<PublicSubpathQuery>,
) -> AppResult<impl IntoResponse> {
    let share = state
        .db
        .get_share_by_token(&token)
        .await?
        .ok_or_else(|| AppError::not_found("Share link not found"))?;

    if share_is_expired(&share) {
        return Err(AppError::gone("This share link has expired"));
    }
    if share_reached_limit(&share) {
        return Err(AppError::gone(
            "This share link has reached its download limit",
        ));
    }

    let name = Path::new(&share.file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Shared item")
        .to_string();

    if !share_has_valid_access_cookie(&state, &headers, &share) {
        return Ok(Json(json!({
            "token": share.token,
            "name": name,
            "isDir": share.is_dir,
            "mode": share.share_mode,
            "requiresPassword": true,
        })));
    }

    if share.share_mode == "upload" {
        return Ok(Json(json!({
            "token": share.token,
            "name": name,
            "isDir": true,
            "mode": "upload",
            "requiresPassword": false,
            "expiresAt": share.expires_at,
            "maxDownloads": share.max_downloads,
            "downloadCount": share.download_count,
            "subpath": "/",
            "items": [],
        })));
    }

    let owner = state
        .db
        .find_user_by_id(&share.owner_id)
        .await?
        .ok_or_else(|| AppError::not_found("Share owner no longer exists"))?;
    let owner_root = ensure_root_canon(
        &user_root_dir(&state.config, &owner),
        state.config.puid,
        state.config.pgid,
    )?;

    let (shared_target, _) = resolve_existing(&owner_root, &share.file_path)?;

    if share.is_dir && shared_target.is_dir() {
        let (sub_target, sub_virtual) = resolve_existing(&shared_target, &query.subpath)?;
        if !sub_target.is_dir() {
            return Err(AppError::bad_request("Subpath is not a directory"));
        }
        let items = read_directory_items(
            &shared_target,
            &sub_target,
            &sub_virtual,
            "name",
            "asc",
            None,
        )?;
        Ok(Json(json!({
            "token": share.token,
            "name": name,
            "isDir": true,
            "mode": share.share_mode,
            "requiresPassword": false,
            "expiresAt": share.expires_at,
            "maxDownloads": share.max_downloads,
            "downloadCount": share.download_count,
            "subpath": sub_virtual,
            "breadcrumbs": build_breadcrumbs(&sub_virtual, &name),
            "items": items,
        })))
    } else {
        let meta = tokio::fs::metadata(&shared_target).await?;
        let (mime_type, extension, category) = classify_file(&name, false);
        Ok(Json(json!({
            "token": share.token,
            "name": name,
            "isDir": false,
            "mode": share.share_mode,
            "requiresPassword": false,
            "mimeType": mime_type,
            "extension": extension,
            "category": category,
            "size": meta.len(),
            "modifiedAt": format_system_time(meta.modified()),
            "expiresAt": share.expires_at,
            "maxDownloads": share.max_downloads,
            "downloadCount": share.download_count,
            "subpath": "/",
        })))
    }
}

#[derive(Deserialize)]
pub struct VerifyPasswordPayload {
    pub password: String,
}

pub async fn verify_public_share(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Json(payload): Json<VerifyPasswordPayload>,
) -> AppResult<Response> {
    let token_key = format!("share_verify:{token}");
    if let Err(retry_after) = state.rate_limiter.check(&token_key) {
        return Err(AppError::TooManyRequests(retry_after));
    }

    let share = state
        .db
        .get_share_by_token(&token)
        .await?
        .ok_or_else(|| AppError::not_found("Share link not found"))?;

    if share_is_expired(&share) {
        return Err(AppError::gone("This share link has expired"));
    }
    if share_reached_limit(&share) {
        return Err(AppError::gone(
            "This share link has reached its download limit",
        ));
    }

    if let Some(ref hash) = share.password_hash {
        if !verify_password(&payload.password, hash) {
            return Err(AppError::unauthorized("Incorrect password"));
        }
    }

    let sig = sign_share_access(&state.config.session_secret, &share.token);
    let cookie = build_cookie(
        &share_cookie_name(&share.token),
        &sig,
        3600 * 12,
        &headers,
        state.config.trust_proxy,
        state.config.app_base_is_https,
    );

    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn download_public_share(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<PublicSubpathQuery>,
) -> AppResult<Response> {
    let share = state
        .db
        .get_share_by_token(&token)
        .await?
        .ok_or_else(|| AppError::not_found("Share link not found"))?;

    if share_is_expired(&share) {
        return Err(AppError::gone("This share link has expired"));
    }
    if share.share_mode == "upload" {
        return Err(AppError::forbidden(
            "Downloads are disabled on upload-only file drop links",
        ));
    }

    if !share_has_valid_access_cookie(&state, &headers, &share) {
        return Err(AppError::unauthorized("Password verification required"));
    }

    let inline = query.inline.as_deref() == Some("1") || query.inline.as_deref() == Some("true");

    // Count download only on non-inline requests (or initial range `bytes=0-` / no Range header)
    let is_subsequent_range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|r| !r.starts_with("bytes=0-"))
        .unwrap_or(false);

    if !inline && !is_subsequent_range {
        let allowed = state
            .db
            .increment_share_downloads(&share.id, share.max_downloads)
            .await?;
        if !allowed {
            return Err(AppError::gone(
                "This share link has reached its download limit",
            ));
        }
    } else if share_reached_limit(&share) {
        return Err(AppError::gone(
            "This share link has reached its download limit",
        ));
    }

    let owner = state
        .db
        .find_user_by_id(&share.owner_id)
        .await?
        .ok_or_else(|| AppError::not_found("Share owner no longer exists"))?;
    let owner_root = ensure_root_canon(
        &user_root_dir(&state.config, &owner),
        state.config.puid,
        state.config.pgid,
    )?;

    let (shared_target, _) = resolve_existing(&owner_root, &share.file_path)?;

    if share.is_dir && shared_target.is_dir() {
        let (sub_target, _) = resolve_existing(&shared_target, &query.subpath)?;
        let name = sub_target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("shared")
            .to_string();
        if sub_target.is_dir() {
            stream_zip_response(
                vec![ZipSourceItem {
                    fs_path: sub_target,
                    guard_root: shared_target,
                    zip_name: name.clone(),
                    is_dir: true,
                }],
                format!("{name}.zip"),
            )
        } else {
            stream_file_with_range(&sub_target, &name, &headers, inline).await
        }
    } else {
        let name = shared_target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
            .to_string();
        stream_file_with_range(&shared_target, &name, &headers, inline).await
    }
}

async fn resolve_valid_file_drop_share(
    state: &AppState,
    headers: &HeaderMap,
    token: &str,
) -> AppResult<(Share, crate::db::User, std::path::PathBuf)> {
    let share = state
        .db
        .get_share_by_token(token)
        .await?
        .ok_or_else(|| AppError::not_found("Share link not found"))?;
    if share_is_expired(&share) {
        return Err(AppError::gone("This share link has expired"));
    }
    if share.share_mode != "upload" || !share.is_dir {
        return Err(AppError::forbidden(
            "This share link does not accept uploads",
        ));
    }
    if !share_has_valid_access_cookie(state, headers, &share) {
        return Err(AppError::unauthorized("Password verification required"));
    }
    if share_reached_limit(&share) {
        return Err(AppError::gone("This file drop link has reached its limit"));
    }
    let owner = state
        .db
        .find_user_by_id(&share.owner_id)
        .await?
        .ok_or_else(|| AppError::not_found("Share owner no longer exists"))?;
    if owner.disabled {
        return Err(AppError::not_found("Share owner account is disabled"));
    }
    let owner_root = ensure_root_canon(
        &user_root_dir(&state.config, &owner),
        state.config.puid,
        state.config.pgid,
    )?;
    let (target_dir_canon, _) = resolve_existing(&owner_root, &share.file_path)?;
    if !target_dir_canon.is_dir() {
        return Err(AppError::bad_request("File drop target is not a folder"));
    }
    Ok((share, owner, target_dir_canon))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicInitUploadPayload {
    pub filename: String,
    pub total_size: i64,
    pub total_chunks: i64,
}

pub async fn init_public_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    Json(payload): Json<PublicInitUploadPayload>,
) -> AppResult<impl IntoResponse> {
    let (share, owner, _) = resolve_valid_file_drop_share(&state, &headers, &token).await?;

    if payload.total_size < 0 {
        return Err(AppError::bad_request("totalSize must be non-negative"));
    }
    if payload.total_chunks <= 0 || payload.total_chunks > 100_000 {
        return Err(AppError::bad_request("totalChunks out of allowed range"));
    }

    let valid_name = validate_entry_name(&payload.filename)?.to_string();
    enforce_user_quota(&state, &owner, payload.total_size.max(0) as u64).await?;

    let upload_uuid = Uuid::new_v4();
    let upload_id = upload_uuid.to_string();
    let dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
    tokio::fs::create_dir_all(&dir).await?;

    let expires_at = (Utc::now() + Duration::hours(24)).to_rfc3339();
    state
        .db
        .create_upload_session(&UploadSession {
            id: upload_id.clone(),
            user_id: owner.id,
            target_dir: format!("@filedrop:{}", share.id),
            relative_path: None,
            filename: valid_name,
            total_size: payload.total_size,
            total_chunks: payload.total_chunks,
            received_chunks_json: "[]".to_string(),
            conflict_policy: ConflictStrategy::KeepBoth.as_str().to_string(),
            expires_at,
        })
        .await?;

    Ok(Json(json!({
        "uploadId": upload_id,
        "receivedChunks": Vec::<usize>::new(),
    })))
}

pub async fn upload_public_chunk(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((token, upload_id, index)): AxumPath<(String, String, usize)>,
    body: Bytes,
) -> AppResult<impl IntoResponse> {
    let (share, _, _) = resolve_valid_file_drop_share(&state, &headers, &token).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();
    let session = state
        .db
        .get_upload_session(&clean_id)
        .await?
        .ok_or_else(|| AppError::not_found("Upload session not found"))?;

    let expected_tag = format!("@filedrop:{}", share.id);
    if session.target_dir != expected_tag {
        return Err(AppError::forbidden(
            "Not authorized for this upload session",
        ));
    }
    if index as i64 >= session.total_chunks {
        return Err(AppError::bad_request("Chunk index out of bounds"));
    }

    let safe_index = (0..(session.total_chunks as usize))
        .find(|&i| i == index)
        .ok_or_else(|| AppError::bad_request("Chunk index out of bounds"))?;
    let dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
    tokio::fs::create_dir_all(&dir).await?;
    let uploads_canon = std::fs::canonicalize(state.config.temp_dir.join("uploads"))?;
    let dir_canon = std::fs::canonicalize(&dir)?;
    if !dir_canon.starts_with(&uploads_canon) {
        return Err(AppError::forbidden("Invalid upload staging path"));
    }
    let chunk_path = dir_canon.join(format!("chunk_{safe_index}.part"));
    if chunk_path.parent() != Some(dir_canon.as_path()) {
        return Err(AppError::forbidden("Invalid chunk path"));
    }
    tokio::fs::write(&chunk_path, &body).await?;

    let mut received: BTreeSet<usize> = BTreeSet::new();
    let mut rd = tokio::fs::read_dir(&dir_canon).await?;
    while let Some(entry) = rd.next_entry().await? {
        if let Some(name) = entry.file_name().to_str() {
            if let Some(idx_str) = name
                .strip_prefix("chunk_")
                .and_then(|s| s.strip_suffix(".part"))
            {
                if let Ok(idx) = idx_str.parse::<usize>() {
                    received.insert(idx);
                }
            }
        }
    }
    let received_vec: Vec<usize> = received.into_iter().collect();
    let json_str = serde_json::to_string(&received_vec)
        .map_err(|e| AppError::internal(format!("Chunk tracking error: {e}")))?;
    state.db.update_upload_chunks(&clean_id, &json_str).await?;

    Ok(Json(json!({
        "chunk": index,
        "size": body.len(),
    })))
}

pub async fn complete_public_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((token, upload_id)): AxumPath<(String, String)>,
) -> AppResult<impl IntoResponse> {
    let (share, owner, target_dir_canon) =
        resolve_valid_file_drop_share(&state, &headers, &token).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();
    let session = state
        .db
        .get_upload_session(&clean_id)
        .await?
        .ok_or_else(|| AppError::not_found("Upload session not found"))?;

    let expected_tag = format!("@filedrop:{}", share.id);
    if session.target_dir != expected_tag {
        return Err(AppError::forbidden(
            "Not authorized for this upload session",
        ));
    }

    let valid_name = validate_entry_name(&session.filename)?.to_string();
    let temp_dir = safe_upload_temp_dir(&state.config.temp_dir, upload_uuid)?;
    let assembled_path = temp_dir.join("assembled.tmp");

    let mut out = tokio::fs::File::create(&assembled_path).await?;
    let mut written_total: i64 = 0;
    let mut buf = vec![0u8; 256 * 1024];

    for i in 0..(session.total_chunks as usize) {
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
            out.write_all(&buf[..n]).await?;
            written_total += n as i64;
        }
    }
    out.flush().await?;
    drop(out);

    if written_total != session.total_size {
        let _ = tokio::fs::remove_file(&assembled_path).await;
        return Err(AppError::bad_request(format!(
            "Assembled size mismatch: expected {}, got {written_total}",
            session.total_size
        )));
    }

    if let Err(quota_err) = enforce_user_quota(&state, &owner, written_total.max(0) as u64).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        let _ = state.db.delete_upload_session(&clean_id).await;
        return Err(quota_err);
    }

    // Always KeepBoth so anonymous uploaders can never overwrite or probe existing files
    let final_name = if std::fs::symlink_metadata(target_dir_canon.join(&valid_name)).is_ok() {
        unique_numbered_name(&target_dir_canon, &valid_name)
    } else {
        valid_name
    };
    let final_target = target_dir_canon.join(&final_name);
    if !final_target.starts_with(&target_dir_canon) {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        let _ = state.db.delete_upload_session(&clean_id).await;
        return Err(AppError::forbidden("Invalid destination path"));
    }

    match tokio::fs::rename(&assembled_path, &final_target).await {
        Ok(()) => {
            apply_ownership(&final_target, state.config.puid, state.config.pgid);
        }
        Err(e) if is_cross_device_error(&e) => {
            let staging_in_target =
                target_dir_canon.join(format!(".ferrodrive-tmp-{}", Uuid::new_v4()));
            let copy_res = async {
                let mut src = tokio::fs::File::open(&assembled_path).await?;
                let mut dst = tokio::fs::File::create(&staging_in_target).await?;
                tokio::io::copy(&mut src, &mut dst).await?;
                dst.flush().await?;
                dst.sync_all().await?;
                drop(dst);
                apply_ownership(&staging_in_target, state.config.puid, state.config.pgid);
                tokio::fs::rename(&staging_in_target, &final_target).await?;
                Ok::<(), std::io::Error>(())
            }
            .await;

            if let Err(copy_err) = copy_res {
                let _ = tokio::fs::remove_file(&staging_in_target).await;
                return Err(AppError::from(copy_err));
            }
        }
        Err(e) => return Err(AppError::from(e)),
    }

    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    let _ = state.db.delete_upload_session(&clean_id).await;
    let _ = state
        .db
        .increment_share_downloads(&share.id, share.max_downloads)
        .await;

    let audit_target = if share.file_path == "/" {
        format!("/{final_name}")
    } else {
        format!("{}/{final_name}", share.file_path)
    };
    state
        .record_audit(
            Some(&owner),
            "file-drop",
            "share.file_drop_upload",
            &audit_target,
            &format!("Public file drop upload ({written_total} bytes)"),
            &headers,
        )
        .await;

    Ok(Json(json!({
        "name": final_name,
        "size": written_total,
    })))
}

pub async fn cancel_public_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((token, upload_id)): AxumPath<(String, String)>,
) -> AppResult<impl IntoResponse> {
    let (share, _, _) = resolve_valid_file_drop_share(&state, &headers, &token).await?;
    let upload_uuid = parse_upload_uuid(&upload_id)?;
    let clean_id = upload_uuid.to_string();
    if let Some(session) = state.db.get_upload_session(&clean_id).await? {
        if session.target_dir != format!("@filedrop:{}", share.id) {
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
