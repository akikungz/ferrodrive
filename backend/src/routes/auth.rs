use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::auth::ldap::{authenticate_ldap, LdapProviderConfig};
use crate::auth::oidc::{
    build_authorization_url, effective_redirect_url, exchange_and_verify, generate_pkce_and_state,
    OidcExchangeParams, OidcProviderConfig,
};
use crate::auth::{
    build_cookie, dummy_verify_async, extract_cookie, generate_session_token,
    get_authenticated_user, hash_password_async, hash_session_token, provision_authenticated_user,
    user_root_dir, verify_password_async, ExternalIdentity, SESSION_COOKIE_NAME,
};
use crate::db::{OidcState, Session, User};
use crate::error::{AppError, AppResult};
use crate::security::crypto::decrypt_secret;
use crate::security::path::ensure_root_canon;
use crate::security::rate_limit::extract_client_ip;
use crate::state::AppState;

fn truncate_user_agent(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().chars().take(200).collect())
        .unwrap_or_default()
}

async fn mode_json(state: &AppState) -> serde_json::Value {
    let settings = state.runtime_settings.read().await;
    let oidc_count = state
        .db
        .list_identity_providers(true)
        .await
        .map(|list| list.iter().filter(|p| p.kind == "oidc").count())
        .unwrap_or(0);
    json!({
        "appName": settings.app_name,
        "oidcEnabled": oidc_count > 0,
        "localEnabled": settings.local_auth_enabled,
        "allowPublicShares": settings.allow_public_shares,
    })
}

pub fn user_json(user: &User) -> serde_json::Value {
    json!({
        "id": user.id,
        "username": user.username,
        "email": user.email,
        "displayName": user.display_name,
        "authProvider": user.auth_provider,
        "role": user.role,
        "rootFolder": user.root_folder,
        "groups": user.groups(),
        "preferences": user.preferences(),
    })
}

async fn create_session_response(
    state: &AppState,
    req_headers: &HeaderMap,
    user: &User,
    body: serde_json::Value,
) -> AppResult<Response> {
    let raw_token = generate_session_token();
    let session_hash = hash_session_token(&raw_token);
    let ttl_secs = state.config.session_ttl_hours * 3600;
    let now_iso = Utc::now().to_rfc3339();
    let expires_at = (Utc::now() + Duration::seconds(ttl_secs)).to_rfc3339();
    state
        .db
        .create_session(&Session {
            id: session_hash,
            user_id: user.id.clone(),
            expires_at,
            user_agent: truncate_user_agent(req_headers),
            ip_address: extract_client_ip(req_headers, state.config.trust_proxy),
            created_at: now_iso.clone(),
            last_seen_at: now_iso,
        })
        .await?;
    state
        .record_audit(
            Some(user),
            &user.username,
            "auth.login",
            &user.auth_provider,
            &format!("Signed in via {}", user.auth_provider),
            req_headers,
        )
        .await;

    let is_https = state.is_https_request(req_headers).await;
    let cookie = build_cookie(SESSION_COOKIE_NAME, &raw_token, ttl_secs, is_https);

    let mut resp = Json(body).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

/// Dynamic discovery endpoint for LoginView — always reads live SQLite config (zero restart).
pub async fn list_providers(State(state): State<AppState>) -> AppResult<impl IntoResponse> {
    let settings = state.runtime_settings.read().await.clone();
    let providers = state.db.list_identity_providers(true).await?;

    let mut sso_providers = Vec::new();
    let mut password_providers = Vec::new();

    for p in providers {
        if p.kind == "oidc" {
            sso_providers.push(json!({
                "id": p.id,
                "kind": "oidc",
                "label": p.name,
            }));
        } else if p.kind == "ldap" {
            password_providers.push(json!({
                "id": p.id,
                "kind": "ldap",
                "label": p.name,
            }));
        }
    }

    if settings.local_auth_enabled {
        password_providers.push(json!({
            "id": "local",
            "kind": "local",
            "label": "Local Account",
        }));
    }

    Ok(Json(json!({
        "appName": settings.app_name,
        "passwordProviders": password_providers,
        "ssoProviders": sso_providers,
        "allowPublicShares": settings.allow_public_shares,
    })))
}

pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mode = mode_json(&state).await;
    match get_authenticated_user(&state, &headers).await {
        Ok(user) => (
            StatusCode::OK,
            Json(json!({
                "authenticated": true,
                "user": user_json(&user),
                "mode": mode,
            })),
        )
            .into_response(),
        Err(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "authenticated": false,
                "mode": mode,
            })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordLoginPayload {
    pub provider_id: Option<String>,
    pub username: String,
    pub password: String,
}

pub async fn password_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<PasswordLoginPayload>,
) -> AppResult<Response> {
    let account_key = format!("account:{}", payload.username.trim().to_lowercase());
    if let Err(retry_after) = state.rate_limiter.check(&account_key) {
        return Err(AppError::TooManyRequests(retry_after));
    }

    let provider_id = payload
        .provider_id
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("local");

    if provider_id == "local" {
        let local_enabled = state.runtime_settings.read().await.local_auth_enabled;
        if !local_enabled {
            return Err(AppError::forbidden("Local password login is disabled"));
        }

        let subject = format!("local:{}", payload.username.trim());
        let Some(user) = state.db.find_user_by_subject(&subject).await? else {
            dummy_verify_async(payload.password.clone()).await;
            state
                .record_audit(
                    None,
                    payload.username.trim(),
                    "auth.login_failed",
                    "local",
                    "Invalid credentials",
                    &headers,
                )
                .await;
            return Err(AppError::unauthorized("Invalid username or password"));
        };

        let Some(stored_hash) = user.password_hash.clone() else {
            dummy_verify_async(payload.password.clone()).await;
            return Err(AppError::unauthorized("Invalid username or password"));
        };

        if !verify_password_async(payload.password.clone(), stored_hash).await {
            state
                .record_audit(
                    None,
                    payload.username.trim(),
                    "auth.login_failed",
                    "local",
                    "Invalid password",
                    &headers,
                )
                .await;
            return Err(AppError::unauthorized("Invalid username or password"));
        }

        if user.disabled {
            return Err(AppError::forbidden("This account has been disabled"));
        }

        let root = user_root_dir(&state.config, &user);
        ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

        let mode = mode_json(&state).await;
        return create_session_response(
            &state,
            &headers,
            &user,
            json!({
                "authenticated": true,
                "user": user_json(&user),
                "mode": mode,
            }),
        )
        .await;
    }

    // LDAP / Active Directory login
    let rec = state
        .db
        .get_identity_provider(provider_id)
        .await?
        .ok_or_else(|| AppError::not_found("Authentication provider not found"))?;
    if !rec.enabled || rec.kind != "ldap" {
        return Err(AppError::forbidden("LDAP provider is not enabled"));
    }

    let cfg: LdapProviderConfig = serde_json::from_str(&rec.config_json)
        .map_err(|e| AppError::internal(format!("Invalid LDAP config: {e}")))?;
    let bind_password = match rec.secret_enc.as_deref() {
        Some(enc) if !enc.is_empty() => Some(decrypt_secret(&state.master_key, enc)?),
        _ => None,
    };

    let identity: ExternalIdentity = authenticate_ldap(
        &rec.id,
        &cfg,
        bind_password.as_deref(),
        &payload.username,
        &payload.password,
    )
    .await?;

    let user = provision_authenticated_user(&state, identity).await?;
    let mode = mode_json(&state).await;
    create_session_response(
        &state,
        &headers,
        &user,
        json!({
            "authenticated": true,
            "user": user_json(&user),
            "mode": mode,
        }),
    )
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordPayload {
    pub current_password: String,
    pub new_password: String,
}

pub async fn change_local_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<ChangePasswordPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if user.auth_provider != "local" {
        return Err(AppError::bad_request(
            "Password can only be changed here for local accounts",
        ));
    }
    if payload.new_password.len() < 8 {
        return Err(AppError::bad_request(
            "New password must be at least 8 characters long",
        ));
    }
    let stored = user
        .password_hash
        .clone()
        .ok_or_else(|| AppError::bad_request("No local password configured"))?;
    if !verify_password_async(payload.current_password.clone(), stored).await {
        return Err(AppError::unauthorized("Current password is incorrect"));
    }
    let new_hash = hash_password_async(payload.new_password.clone()).await?;
    state.db.update_user_password(&user.id, &new_hash).await?;
    let current_sid_hash = extract_cookie(&headers, SESSION_COOKIE_NAME)
        .map(|raw| hash_session_token(&raw))
        .unwrap_or_default();
    state
        .db
        .delete_other_user_sessions(&user.id, &current_sid_hash)
        .await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.password_change",
            &user.username,
            "Updated local account password",
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

async fn start_oidc_flow(
    state: &AppState,
    headers: &HeaderMap,
    provider_id: &str,
) -> AppResult<Response> {
    let rec = state
        .db
        .get_identity_provider(provider_id)
        .await?
        .ok_or_else(|| AppError::not_found("OIDC provider not found"))?;
    if !rec.enabled || rec.kind != "oidc" {
        return Err(AppError::forbidden("OIDC provider is disabled"));
    }

    let cfg: OidcProviderConfig = serde_json::from_str(&rec.config_json)
        .map_err(|e| AppError::internal(format!("Invalid OIDC config: {e}")))?;

    let base_url = state.effective_base_url(headers).await;
    let redirect_url = effective_redirect_url(&rec.id, &cfg, &base_url);

    let (oauth_state, nonce, code_verifier, code_challenge) = generate_pkce_and_state();
    let expires_at = (Utc::now() + Duration::minutes(10)).to_rfc3339();
    state
        .db
        .create_oidc_state(&OidcState {
            state: oauth_state.clone(),
            provider_id: rec.id,
            code_verifier,
            nonce: nonce.clone(),
            expires_at,
        })
        .await?;

    let auth_url = build_authorization_url(
        &state.http_client,
        &state.oidc_cache,
        &cfg,
        &redirect_url,
        &oauth_state,
        &nonce,
        &code_challenge,
    )
    .await?;
    Ok(Redirect::temporary(&auth_url).into_response())
}

pub async fn oidc_login_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(provider_id): AxumPath<String>,
) -> AppResult<Response> {
    start_oidc_flow(&state, &headers, &provider_id).await
}

#[derive(Deserialize)]
pub struct OidcCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

async fn finish_oidc_flow(
    state: &AppState,
    headers: &HeaderMap,
    expected_pid: &str,
    query: OidcCallbackQuery,
) -> AppResult<Response> {
    if let Some(err) = query.error {
        let desc = query.error_description.unwrap_or(err);
        return Err(AppError::unauthorized(format!("OIDC login failed: {desc}")));
    }

    let code = query
        .code
        .as_deref()
        .ok_or_else(|| AppError::bad_request("Missing authorization code"))?;
    let oauth_state = query
        .state
        .as_deref()
        .ok_or_else(|| AppError::bad_request("Missing OAuth state"))?;

    let saved = state
        .db
        .consume_oidc_state(oauth_state)
        .await?
        .ok_or_else(|| AppError::unauthorized("Invalid or expired OIDC state"))?;

    if saved.provider_id != expected_pid {
        return Err(AppError::unauthorized("OIDC provider state mismatch"));
    }

    let rec = state
        .db
        .get_identity_provider(&saved.provider_id)
        .await?
        .ok_or_else(|| AppError::not_found("OIDC provider no longer exists"))?;
    if !rec.enabled || rec.kind != "oidc" {
        return Err(AppError::forbidden("OIDC provider is disabled"));
    }

    let cfg: OidcProviderConfig = serde_json::from_str(&rec.config_json)
        .map_err(|e| AppError::internal(format!("Invalid OIDC config: {e}")))?;
    let client_secret = match rec.secret_enc.as_deref() {
        Some(enc) if !enc.is_empty() => Some(decrypt_secret(&state.master_key, enc)?),
        _ => None,
    };

    let base_url = state.effective_base_url(headers).await;
    let redirect_url = effective_redirect_url(&rec.id, &cfg, &base_url);

    let identity = exchange_and_verify(
        &state.http_client,
        &state.oidc_cache,
        OidcExchangeParams {
            provider_id: &rec.id,
            cfg: &cfg,
            client_secret: client_secret.as_deref(),
            redirect_url: &redirect_url,
            code,
            code_verifier: &saved.code_verifier,
            expected_nonce: &saved.nonce,
        },
    )
    .await?;

    let user = provision_authenticated_user(state, identity).await?;

    let raw_token = generate_session_token();
    let session_hash = hash_session_token(&raw_token);
    let ttl_secs = state.config.session_ttl_hours * 3600;
    let now_iso = Utc::now().to_rfc3339();
    let expires_at = (Utc::now() + Duration::seconds(ttl_secs)).to_rfc3339();
    state
        .db
        .create_session(&Session {
            id: session_hash,
            user_id: user.id.clone(),
            expires_at,
            user_agent: truncate_user_agent(headers),
            ip_address: extract_client_ip(headers, state.config.trust_proxy),
            created_at: now_iso.clone(),
            last_seen_at: now_iso,
        })
        .await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.login",
            &rec.id,
            "Signed in via OIDC",
            headers,
        )
        .await;

    let is_https = state.is_https_request(headers).await;
    let cookie = build_cookie(SESSION_COOKIE_NAME, &raw_token, ttl_secs, is_https);

    let mut resp = Redirect::temporary("/").into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn oidc_callback_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(provider_id): AxumPath<String>,
    Query(query): Query<OidcCallbackQuery>,
) -> AppResult<Response> {
    finish_oidc_flow(&state, &headers, &provider_id, query).await
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(raw_token) = extract_cookie(&headers, SESSION_COOKIE_NAME) {
        let session_hash = hash_session_token(&raw_token);
        if let Ok(Some(sess)) = state.db.get_session(&session_hash).await {
            if let Ok(Some(u)) = state.db.find_user_by_id(&sess.user_id).await {
                state
                    .record_audit(
                        Some(&u),
                        &u.username,
                        "auth.logout",
                        "",
                        "Signed out",
                        &headers,
                    )
                    .await;
            }
        }
        let _ = state.db.delete_session(&session_hash).await;
    }
    let is_https = state.is_https_request(&headers).await;
    let cookie = build_cookie(SESSION_COOKIE_NAME, "", 0, is_https);
    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    resp
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePrefsPayload {
    pub theme: Option<String>,
    pub view_mode: Option<String>,
}

pub async fn update_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdatePrefsPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let mut prefs = user.preferences();
    if let Some(t) = payload.theme {
        if matches!(t.as_str(), "system" | "light" | "dark") {
            prefs.theme = t;
        }
    }
    if let Some(v) = payload.view_mode {
        if matches!(v.as_str(), "list" | "grid") {
            prefs.view_mode = v;
        }
    }
    let prefs_json = serde_json::to_string(&prefs)
        .map_err(|e| AppError::internal(format!("Prefs serialize error: {e}")))?;
    state
        .db
        .update_user_preferences(&user.id, &prefs_json)
        .await?;
    Ok(Json(json!({ "preferences": prefs })))
}

pub async fn list_my_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let current_sid_hash = extract_cookie(&headers, SESSION_COOKIE_NAME)
        .map(|raw| hash_session_token(&raw))
        .unwrap_or_default();
    let now_iso = Utc::now().to_rfc3339();
    let rows = state
        .db
        .list_user_active_sessions(&user.id, &now_iso)
        .await?;
    let sessions: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "ipAddress": s.ip_address,
                "userAgent": s.user_agent,
                "createdAt": s.created_at,
                "lastSeenAt": s.last_seen_at,
                "expiresAt": s.expires_at,
                "isCurrent": !current_sid_hash.is_empty() && s.id == current_sid_hash,
            })
        })
        .collect();
    Ok(Json(json!({ "sessions": sessions })))
}

pub async fn revoke_my_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(session_id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let current_sid_hash = extract_cookie(&headers, SESSION_COOKIE_NAME)
        .map(|raw| hash_session_token(&raw))
        .unwrap_or_default();
    let session = state
        .db
        .get_session(&session_id)
        .await?
        .ok_or_else(|| AppError::not_found("Session not found"))?;
    if session.user_id != user.id {
        return Err(AppError::forbidden("Cannot revoke another user's session"));
    }
    if !current_sid_hash.is_empty() && session.id == current_sid_hash {
        return Err(AppError::bad_request(
            "Cannot revoke your current session; use Logout instead",
        ));
    }
    state.db.delete_session(&session_id).await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.session_revoke",
            &session_id,
            "Revoked an active session",
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn revoke_other_my_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let current_sid_hash = extract_cookie(&headers, SESSION_COOKIE_NAME)
        .map(|raw| hash_session_token(&raw))
        .unwrap_or_default();
    let revoked = state
        .db
        .delete_other_user_sessions(&user.id, &current_sid_hash)
        .await?;
    state
        .record_audit(
            Some(&user),
            &user.username,
            "auth.session_revoke_others",
            &user.username,
            &format!("Revoked {revoked} other active session(s)"),
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true, "revoked": revoked })))
}
