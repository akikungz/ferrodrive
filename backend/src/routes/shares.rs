use std::path::Path;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{
    build_cookie, extract_cookie, get_authenticated_user, hash_password, sign_share_access,
    user_root_dir, verify_password, verify_share_access,
};
use crate::db::Share;
use crate::error::{AppError, AppResult};
use crate::routes::files::{
    build_breadcrumbs, classify_file, format_system_time, read_directory_items,
    stream_file_with_range, stream_zip_response,
};
use crate::security::path::{ensure_root_canon, resolve_existing};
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

    let share = Share {
        id: Uuid::new_v4().to_string(),
        token: generate_share_token(),
        owner_id: user.id.clone(),
        file_path: virtual_path,
        is_dir: target.is_dir(),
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
                "Created public share link (password={}, expires={})",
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
            "requiresPassword": true,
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
