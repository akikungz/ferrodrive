use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::oidc::OidcClient;
use crate::auth::{
    build_cookie, extract_cookie, get_authenticated_user, user_root_dir, verify_password,
    SESSION_COOKIE_NAME,
};
use crate::db::{OidcState, Session, User};
use crate::error::{AppError, AppResult};
use crate::security::path::{ensure_root_canon, sanitize_dir_segment};
use crate::state::AppState;

fn mode_json(state: &AppState) -> serde_json::Value {
    let oidc_enabled = state.oidc.is_some();
    json!({
        "oidcEnabled": oidc_enabled,
        "localEnabled": !oidc_enabled,
        "userIsolationMode": state.config.user_isolation_mode.as_str(),
    })
}

fn user_json(user: &User) -> serde_json::Value {
    json!({
        "id": user.id,
        "username": user.username,
        "email": user.email,
        "displayName": user.display_name,
        "authProvider": user.auth_provider,
        "preferences": user.preferences(),
    })
}

async fn create_session_response(
    state: &AppState,
    req_headers: &HeaderMap,
    user: &User,
    body: serde_json::Value,
) -> AppResult<Response> {
    let session_id = Uuid::new_v4().to_string();
    let ttl_secs = state.config.session_ttl_hours * 3600;
    let expires_at = (Utc::now() + Duration::seconds(ttl_secs)).to_rfc3339();
    state
        .db
        .create_session(&Session {
            id: session_id.clone(),
            user_id: user.id.clone(),
            expires_at,
        })
        .await?;

    let cookie = build_cookie(
        SESSION_COOKIE_NAME,
        &session_id,
        ttl_secs,
        req_headers,
        state.config.app_base_is_https,
    );

    let mut resp = Json(body).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match get_authenticated_user(&state, &headers).await {
        Ok(user) => (
            StatusCode::OK,
            Json(json!({
                "authenticated": true,
                "user": user_json(&user),
                "mode": mode_json(&state),
            })),
        )
            .into_response(),
        Err(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "authenticated": false,
                "mode": mode_json(&state),
            })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct LocalLoginPayload {
    pub username: String,
    pub password: String,
}

pub async fn local_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LocalLoginPayload>,
) -> AppResult<Response> {
    if state.oidc.is_some() {
        return Err(AppError::forbidden(
            "Local login is disabled when OIDC SSO is enabled",
        ));
    }

    let subject = format!("local:{}", payload.username.trim());
    let user = state
        .db
        .find_user_by_subject(&subject)
        .await?
        .ok_or_else(|| AppError::unauthorized("Invalid username or password"))?;

    let stored_hash = user
        .password_hash
        .as_deref()
        .ok_or_else(|| AppError::unauthorized("Invalid username or password"))?;

    if !verify_password(&payload.password, stored_hash) {
        return Err(AppError::unauthorized("Invalid username or password"));
    }

    // Ensure user root folder exists
    let root = user_root_dir(&state.config, &user);
    ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    create_session_response(
        &state,
        &headers,
        &user,
        json!({
            "authenticated": true,
            "user": user_json(&user),
            "mode": mode_json(&state),
        }),
    )
    .await
}

pub async fn oidc_login(State(state): State<AppState>) -> AppResult<Response> {
    let Some(oidc) = state.oidc.as_ref() else {
        return Ok(Redirect::to("/?login=local").into_response());
    };

    let (oauth_state, nonce, code_verifier, code_challenge) = OidcClient::generate_pkce_and_state();
    let expires_at = (Utc::now() + Duration::minutes(10)).to_rfc3339();
    state
        .db
        .create_oidc_state(&OidcState {
            state: oauth_state.clone(),
            provider_id: "default".to_string(),
            code_verifier,
            nonce: nonce.clone(),
            expires_at,
        })
        .await?;

    let auth_url = oidc
        .build_authorization_url(&oauth_state, &nonce, &code_challenge)
        .await?;
    Ok(Redirect::temporary(&auth_url).into_response())
}

#[derive(Deserialize)]
pub struct OidcCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

pub async fn oidc_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OidcCallbackQuery>,
) -> AppResult<Response> {
    let Some(oidc) = state.oidc.as_ref() else {
        return Err(AppError::bad_request("OIDC is not enabled"));
    };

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

    let claims = oidc
        .exchange_and_verify(code, &saved.code_verifier, &saved.nonce)
        .await?;

    let subject = format!("oidc:{}", claims.sub);
    let username = claims
        .preferred_username
        .clone()
        .or_else(|| claims.email.as_deref().and_then(|e| e.split('@').next()).map(|s| s.to_string()))
        .unwrap_or_else(|| sanitize_dir_segment(&claims.sub));
    let display_name = claims
        .name
        .clone()
        .unwrap_or_else(|| username.clone());
    let root_folder = sanitize_dir_segment(&username);

    let existing = state.db.find_user_by_subject(&subject).await?;
    let user = User {
        id: existing
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        subject,
        username,
        email: claims.email,
        display_name,
        auth_provider: "oidc".to_string(),
        password_hash: None,
        root_folder: existing
            .as_ref()
            .map(|u| u.root_folder.clone())
            .unwrap_or(root_folder),
        role: existing
            .as_ref()
            .map(|u| u.role.clone())
            .unwrap_or_else(|| "user".to_string()),
        disabled: existing.as_ref().map(|u| u.disabled).unwrap_or(false),
        groups_json: existing
            .as_ref()
            .map(|u| u.groups_json.clone())
            .unwrap_or_else(|| "[]".to_string()),
        idp_id: existing
            .as_ref()
            .and_then(|u| u.idp_id.clone())
            .or_else(|| Some("default".to_string())),
        preferences_json: existing
            .as_ref()
            .map(|u| u.preferences_json.clone())
            .unwrap_or_else(|| r#"{"theme":"system","viewMode":"list"}"#.to_string()),
        created_at: existing
            .as_ref()
            .map(|u| u.created_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339()),
    };

    state.db.upsert_user(&user).await?;
    let root = user_root_dir(&state.config, &user);
    ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let session_id = Uuid::new_v4().to_string();
    let ttl_secs = state.config.session_ttl_hours * 3600;
    let expires_at = (Utc::now() + Duration::seconds(ttl_secs)).to_rfc3339();
    state
        .db
        .create_session(&Session {
            id: session_id.clone(),
            user_id: user.id.clone(),
            expires_at,
        })
        .await?;

    let cookie = build_cookie(
        SESSION_COOKIE_NAME,
        &session_id,
        ttl_secs,
        &headers,
        state.config.app_base_is_https,
    );

    let mut resp = Redirect::temporary("/").into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(session_id) = extract_cookie(&headers, SESSION_COOKIE_NAME) {
        let _ = state.db.delete_session(&session_id).await;
    }
    let cookie = build_cookie(
        SESSION_COOKIE_NAME,
        "",
        0,
        &headers,
        state.config.app_base_is_https,
    );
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
