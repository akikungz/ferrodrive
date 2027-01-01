use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path as AxumPath, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;
use uuid::Uuid;

use crate::auth::{get_authenticated_user, hash_password, verify_password};
use crate::db::{AppPasswordRecord, User};
use crate::error::{AppError, AppResult};
use crate::security::rate_limit::extract_client_ip;
use crate::state::AppState;

const CACHE_MAX_ENTRIES: usize = 512;
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const TOKEN_PREFIX_LEN: usize = 15; // "fdap_" (5) + 10 lower-hex chars

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
struct CachedAppAuth {
    user: User,
    app_password_id: String,
    cached_at: Instant,
}

#[derive(Clone, Default)]
pub struct AppPasswordCache {
    inner: Arc<Mutex<HashMap<Vec<u8>, CachedAppAuth>>>,
}

impl AppPasswordCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn key_for(master_key: &[u8; 32], raw_token: &str) -> Vec<u8> {
        let mut mac =
            HmacSha256::new_from_slice(master_key).expect("HMAC accepts arbitrary key length");
        mac.update(raw_token.as_bytes());
        mac.finalize().into_bytes().to_vec()
    }

    pub fn get(&self, master_key: &[u8; 32], raw_token: &str) -> Option<(User, String)> {
        let k = Self::key_for(master_key, raw_token);
        let now = Instant::now();
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get(&k) {
            if now.duration_since(entry.cached_at) < CACHE_TTL {
                return Some((entry.user.clone(), entry.app_password_id.clone()));
            }
            map.remove(&k);
        }
        None
    }

    pub fn insert(&self, master_key: &[u8; 32], raw_token: &str, user: User, app_pw_id: String) {
        let k = Self::key_for(master_key, raw_token);
        let now = Instant::now();
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= CACHE_MAX_ENTRIES {
            map.retain(|_, v| now.duration_since(v.cached_at) < CACHE_TTL);
            if map.len() >= CACHE_MAX_ENTRIES {
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, v)| v.cached_at)
                    .map(|(key, _)| key.clone())
                {
                    map.remove(&oldest);
                }
            }
        }
        map.insert(
            k,
            CachedAppAuth {
                user,
                app_password_id: app_pw_id,
                cached_at: now,
            },
        );
    }

    pub fn invalidate_id(&self, app_pw_id: &str) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| v.app_password_id != app_pw_id);
    }

    pub fn invalidate_user(&self, user_id: &str) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| v.user.id != user_id);
    }

    pub fn cleanup(&self) {
        let now = Instant::now();
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| now.duration_since(v.cached_at) < CACHE_TTL);
    }
}

fn generate_app_password() -> (String, String) {
    let mut prefix_bytes = [0u8; 5];
    rand::rngs::OsRng.fill_bytes(&mut prefix_bytes);
    let prefix_hex: String = prefix_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let token_prefix = format!("fdap_{prefix_hex}");

    use rand::distributions::Alphanumeric;
    use rand::Rng;
    let secret: String = rand::rngs::OsRng
        .sample_iter(&Alphanumeric)
        .take(26)
        .map(char::from)
        .collect();

    let full_token = format!("{token_prefix}_{secret}");
    (token_prefix, full_token)
}

#[derive(Deserialize)]
pub struct CreateAppPasswordPayload {
    pub label: String,
}

pub async fn list_app_passwords(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let rows = state.db.list_app_passwords(&user.id).await?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "label": r.label,
                "tokenPrefix": r.token_prefix,
                "lastUsedAt": r.last_used_at,
                "createdAt": r.created_at,
            })
        })
        .collect();
    Ok(Json(json!({ "appPasswords": items })))
}

pub async fn create_app_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateAppPasswordPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let label = payload.label.trim().to_string();
    if label.is_empty() || label.chars().count() > 80 {
        return Err(AppError::bad_request(
            "Label must be between 1 and 80 characters",
        ));
    }

    let (token_prefix, full_token) = generate_app_password();
    let hash_token = full_token.clone();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&hash_token))
        .await
        .map_err(|e| AppError::internal(format!("Hash task error: {e}")))??;

    let now = Utc::now().to_rfc3339();
    let rec = AppPasswordRecord {
        id: Uuid::new_v4().to_string(),
        user_id: user.id.clone(),
        label: label.clone(),
        token_prefix: token_prefix.clone(),
        password_hash,
        last_used_at: None,
        created_at: now.clone(),
    };
    state.db.create_app_password(&rec).await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.app_password_create",
            &token_prefix,
            &format!("Created WebDAV app password \"{label}\""),
            &headers,
        )
        .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": rec.id,
            "label": rec.label,
            "tokenPrefix": rec.token_prefix,
            "token": full_token,
            "createdAt": now,
        })),
    ))
}

pub async fn delete_app_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let deleted = state.db.delete_app_password(&id, &user.id).await?;
    if !deleted {
        return Err(AppError::not_found("App password not found"));
    }
    state.app_password_cache.invalidate_id(&id);
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.app_password_revoke",
            &id,
            "Revoked WebDAV app password",
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

pub enum WebDavAuthError {
    Unauthorized,
    TooManyRequests(u64),
}

fn charge_webdav_failure(state: &AppState, headers: &HeaderMap) -> WebDavAuthError {
    let ip = extract_client_ip(headers, state.config.trust_proxy);
    let key = format!("{ip}:webdav_auth_fail");
    match state.rate_limiter.check(&key) {
        Ok(()) => WebDavAuthError::Unauthorized,
        Err(retry_after) => WebDavAuthError::TooManyRequests(retry_after),
    }
}

/// Strictly authenticates HTTP Basic requests carrying a personal `fdap_...` App Password.
/// Regular account passwords are never accepted on WebDAV.
pub async fn authenticate_basic_app_password(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<User, WebDavAuthError> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(WebDavAuthError::Unauthorized)?;
    let encoded = auth_header
        .strip_prefix("Basic ")
        .or_else(|| auth_header.strip_prefix("basic "))
        .ok_or(WebDavAuthError::Unauthorized)?
        .trim();
    let decoded = STANDARD
        .decode(encoded.as_bytes())
        .map_err(|_| charge_webdav_failure(state, headers))?;
    let creds = String::from_utf8(decoded).map_err(|_| charge_webdav_failure(state, headers))?;
    let Some((username, raw_token)) = creds.split_once(':') else {
        return Err(charge_webdav_failure(state, headers));
    };

    if !raw_token.starts_with("fdap_") || raw_token.len() < TOKEN_PREFIX_LEN + 2 {
        return Err(charge_webdav_failure(state, headers));
    }

    if let Some((cached_user, _)) = state.app_password_cache.get(&state.master_key, raw_token) {
        if !cached_user.disabled && cached_user.username.eq_ignore_ascii_case(username.trim()) {
            return Ok(cached_user);
        }
        return Err(charge_webdav_failure(state, headers));
    }

    let prefix = &raw_token[..TOKEN_PREFIX_LEN];
    let Some((rec, user)) = state
        .db
        .find_app_password_by_prefix(prefix)
        .await
        .ok()
        .flatten()
    else {
        return Err(charge_webdav_failure(state, headers));
    };

    if user.disabled || !user.username.eq_ignore_ascii_case(username.trim()) {
        return Err(charge_webdav_failure(state, headers));
    }

    let token_owned = raw_token.to_string();
    let hash_owned = rec.password_hash.clone();
    let ok = tokio::task::spawn_blocking(move || verify_password(&token_owned, &hash_owned))
        .await
        .unwrap_or(false);
    if !ok {
        return Err(charge_webdav_failure(state, headers));
    }

    let now = Utc::now().to_rfc3339();
    let _ = state.db.touch_app_password(&rec.id, &now).await;
    state
        .app_password_cache
        .insert(&state.master_key, raw_token, user.clone(), rec.id);
    Ok(user)
}
