use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::ldap::{test_ldap_connection, LdapProviderConfig};
use crate::auth::oidc::{test_oidc_connection, OidcProviderConfig};
use crate::auth::{
    allocate_unique_root_folder, extract_cookie, hash_password_async, hash_session_token,
    require_admin_user, user_root_dir, SESSION_COOKIE_NAME,
};
use crate::config::RuntimeSettings;
use crate::db::{IdentityProviderRecord, User};
use crate::error::{AppError, AppResult};
use crate::security::crypto::{decrypt_secret, encrypt_secret};
use crate::security::path::ensure_root_canon;
use crate::security::quota::{effective_user_quota, get_or_compute_user_breakdown};
use crate::state::AppState;

fn sanitize_idp_id(raw: &str) -> AppResult<String> {
    let id: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = id.trim_matches('-').to_string();
    if trimmed.is_empty() || trimmed == "local" {
        return Err(AppError::bad_request(
            "Provider ID must be alphanumeric and cannot be 'local'",
        ));
    }
    if trimmed.len() > 48 {
        return Err(AppError::bad_request(
            "Provider ID must be 48 characters or less",
        ));
    }
    Ok(trimmed)
}

fn idp_to_json(rec: &IdentityProviderRecord) -> serde_json::Value {
    let config_val: serde_json::Value =
        serde_json::from_str(&rec.config_json).unwrap_or_else(|_| json!({}));
    json!({
        "id": rec.id,
        "name": rec.name,
        "kind": rec.kind,
        "enabled": rec.enabled,
        "priority": rec.priority,
        "config": config_val,
        "hasSecret": rec.secret_enc.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
        "createdAt": rec.created_at,
        "updatedAt": rec.updated_at,
    })
}

// =============================================================================
// System Runtime Settings (zero restart)
// =============================================================================

pub async fn get_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let settings = state.runtime_settings.read().await.clone();
    let schema_version = state.db.current_schema_version().await.unwrap_or(0);
    let mut val = serde_json::to_value(settings)
        .map_err(|e| AppError::internal(format!("Settings serialize error: {e}")))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("version".to_string(), json!(env!("CARGO_PKG_VERSION")));
        obj.insert("schemaVersion".to_string(), json!(schema_version));
    }
    Ok(Json(val))
}

pub async fn update_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RuntimeSettings>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;

    if !payload.local_auth_enabled {
        let enabled_idps = state.db.list_identity_providers(true).await?;
        if enabled_idps.is_empty() {
            return Err(AppError::bad_request(
                "Cannot disable local login while no OIDC or LDAP provider is enabled",
            ));
        }
    }

    let cleaned = RuntimeSettings {
        app_name: {
            let n = payload.app_name.trim();
            if n.is_empty() {
                "Ferrodrive".to_string()
            } else {
                n.to_string()
            }
        },
        app_base_url: payload
            .app_base_url
            .trim()
            .trim_end_matches('/')
            .to_string(),
        local_auth_enabled: payload.local_auth_enabled,
        allow_public_shares: payload.allow_public_shares,
        trash_retention_days: payload.trash_retention_days.clamp(1, 365),
        default_quota_bytes: payload.default_quota_bytes.filter(|&n| n > 0),
        webdav_delete_to_trash: payload.webdav_delete_to_trash,
    };

    let now = Utc::now().to_rfc3339();
    state
        .db
        .set_setting("app_name", &cleaned.app_name, &now)
        .await?;
    state
        .db
        .set_setting("app_base_url", &cleaned.app_base_url, &now)
        .await?;
    state
        .db
        .set_setting(
            "local_auth_enabled",
            if cleaned.local_auth_enabled {
                "true"
            } else {
                "false"
            },
            &now,
        )
        .await?;
    state
        .db
        .set_setting(
            "allow_public_shares",
            if cleaned.allow_public_shares {
                "true"
            } else {
                "false"
            },
            &now,
        )
        .await?;
    state
        .db
        .set_setting(
            "trash_retention_days",
            &cleaned.trash_retention_days.to_string(),
            &now,
        )
        .await?;
    state
        .db
        .set_setting(
            "default_quota_bytes",
            &cleaned
                .default_quota_bytes
                .map(|n| n.to_string())
                .unwrap_or_default(),
            &now,
        )
        .await?;
    state
        .db
        .set_setting(
            "webdav_delete_to_trash",
            if cleaned.webdav_delete_to_trash {
                "true"
            } else {
                "false"
            },
            &now,
        )
        .await?;

    *state.runtime_settings.write().await = cleaned.clone();
    state
        .record_audit(
            Some(&_admin),
            &_admin.username,
            "admin.settings_update",
            "system",
            &format!(
                "localAuth={}, publicShares={}, trashDays={}, webdavDeleteToTrash={}",
                cleaned.local_auth_enabled,
                cleaned.allow_public_shares,
                cleaned.trash_retention_days,
                cleaned.webdav_delete_to_trash
            ),
            &headers,
        )
        .await;
    Ok(Json(cleaned))
}

// =============================================================================
// Identity Providers (Multi-OIDC & Multi-LDAP)
// =============================================================================

pub async fn list_idps(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let list = state.db.list_identity_providers(false).await?;
    let providers: Vec<serde_json::Value> = list.iter().map(idp_to_json).collect();
    Ok(Json(json!({ "providers": providers })))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawIdpConfigFields {
    // OIDC fields
    #[serde(default)]
    pub issuer_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default = "default_oidc_scopes")]
    pub scopes: String,
    #[serde(default)]
    pub redirect_url: Option<String>,
    #[serde(default = "default_username_claim")]
    pub username_claim: String,
    #[serde(default = "default_groups_claim")]
    pub groups_claim: String,
    // LDAP fields
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub start_tls: bool,
    #[serde(default)]
    pub skip_tls_verify: bool,
    #[serde(default)]
    pub bind_dn: String,
    #[serde(default)]
    pub direct_bind_template: String,
    #[serde(default)]
    pub user_base_dn: String,
    #[serde(default = "default_ldap_user_filter")]
    pub user_filter: String,
    #[serde(default = "default_ldap_attr_username")]
    pub attr_username: String,
    #[serde(default = "default_ldap_attr_display_name")]
    pub attr_display_name: String,
    #[serde(default = "default_ldap_attr_email")]
    pub attr_email: String,
    #[serde(default = "default_ldap_attr_groups")]
    pub attr_groups: String,
    // Shared group mapping fields
    #[serde(default)]
    pub allowed_group: Option<String>,
    #[serde(default)]
    pub admin_group: Option<String>,
}

fn default_oidc_scopes() -> String {
    "openid profile email".to_string()
}
fn default_username_claim() -> String {
    "preferred_username".to_string()
}
fn default_groups_claim() -> String {
    "groups".to_string()
}
fn default_ldap_user_filter() -> String {
    "(&(objectClass=person)(|(uid={username})(mail={username})(sAMAccountName={username})))"
        .to_string()
}
fn default_ldap_attr_username() -> String {
    "uid".to_string()
}
fn default_ldap_attr_display_name() -> String {
    "cn".to_string()
}
fn default_ldap_attr_email() -> String {
    "mail".to_string()
}
fn default_ldap_attr_groups() -> String {
    "memberOf".to_string()
}

impl RawIdpConfigFields {
    fn to_oidc(&self) -> OidcProviderConfig {
        OidcProviderConfig {
            issuer_url: self.issuer_url.trim().trim_end_matches('/').to_string(),
            client_id: self.client_id.trim().to_string(),
            scopes: self.scopes.clone(),
            redirect_url: self.redirect_url.clone(),
            username_claim: self.username_claim.clone(),
            groups_claim: self.groups_claim.clone(),
            allowed_group: self.allowed_group.clone(),
            admin_group: self.admin_group.clone(),
        }
    }

    fn to_ldap(&self) -> LdapProviderConfig {
        LdapProviderConfig {
            url: self.url.trim().to_string(),
            start_tls: self.start_tls,
            skip_tls_verify: self.skip_tls_verify,
            bind_dn: self.bind_dn.clone(),
            direct_bind_template: self.direct_bind_template.clone(),
            user_base_dn: self.user_base_dn.clone(),
            user_filter: self.user_filter.clone(),
            attr_username: self.attr_username.clone(),
            attr_display_name: self.attr_display_name.clone(),
            attr_email: self.attr_email.clone(),
            attr_groups: self.attr_groups.clone(),
            allowed_group: self.allowed_group.clone(),
            admin_group: self.admin_group.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveIdpPayload {
    pub id: Option<String>,
    pub name: String,
    pub kind: String, // "oidc" | "ldap"
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub priority: i64,
    pub config: RawIdpConfigFields,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub clear_secret: bool,
}

fn default_true() -> bool {
    true
}

fn validate_idp_config(kind: &str, config: &RawIdpConfigFields) -> AppResult<String> {
    match kind {
        "oidc" => {
            let parsed = config.to_oidc();
            if parsed.issuer_url.is_empty() || parsed.client_id.is_empty() {
                return Err(AppError::bad_request(
                    "OIDC requires issuerUrl and clientId",
                ));
            }
            serde_json::to_string(&parsed)
                .map_err(|e| AppError::internal(format!("Serialize error: {e}")))
        }
        "ldap" => {
            let parsed = config.to_ldap();
            if parsed.url.is_empty() {
                return Err(AppError::bad_request(
                    "LDAP requires server URL (ldap:// or ldaps://)",
                ));
            }
            if parsed.direct_bind_template.trim().is_empty()
                && parsed.user_base_dn.trim().is_empty()
            {
                return Err(AppError::bad_request(
                    "LDAP requires either userBaseDn or directBindTemplate",
                ));
            }
            serde_json::to_string(&parsed)
                .map_err(|e| AppError::internal(format!("Serialize error: {e}")))
        }
        _ => Err(AppError::bad_request(
            "Provider kind must be 'oidc' or 'ldap'",
        )),
    }
}

pub async fn create_idp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SaveIdpPayload>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Provider name is required"));
    }
    let id = match payload.id.as_deref() {
        Some(raw) if !raw.trim().is_empty() => sanitize_idp_id(raw)?,
        _ => sanitize_idp_id(name)?,
    };

    if state.db.get_identity_provider(&id).await?.is_some() {
        return Err(AppError::conflict(format!(
            "Provider ID '{id}' already exists"
        )));
    }

    let kind = payload.kind.trim().to_lowercase();
    let config_json = validate_idp_config(&kind, &payload.config)?;
    let secret_enc = match payload.secret.as_deref() {
        Some(s) if !s.is_empty() => Some(encrypt_secret(&state.master_key, s)?),
        _ => None,
    };

    let now = Utc::now().to_rfc3339();
    let rec = IdentityProviderRecord {
        id,
        name: name.to_string(),
        kind,
        enabled: payload.enabled,
        priority: payload.priority,
        config_json,
        secret_enc,
        created_at: now.clone(),
        updated_at: now,
    };
    state.db.upsert_identity_provider(&rec).await?;
    state
        .record_audit(
            Some(&_admin),
            &_admin.username,
            "admin.idp_create",
            &rec.id,
            &format!("Created {} provider '{}'", rec.kind, rec.name),
            &headers,
        )
        .await;
    Ok((StatusCode::CREATED, Json(idp_to_json(&rec))))
}

pub async fn update_idp(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<SaveIdpPayload>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let existing = state
        .db
        .get_identity_provider(&id)
        .await?
        .ok_or_else(|| AppError::not_found("Identity provider not found"))?;

    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Provider name is required"));
    }

    let kind = payload.kind.trim().to_lowercase();
    let config_json = validate_idp_config(&kind, &payload.config)?;

    // Invalidate cached OIDC discovery if issuer changed
    if existing.kind == "oidc" {
        if let Ok(old_cfg) = serde_json::from_str::<OidcProviderConfig>(&existing.config_json) {
            state.oidc_cache.invalidate(&old_cfg.issuer_url).await;
        }
    }

    let secret_enc = if payload.clear_secret {
        None
    } else if let Some(ref s) = payload.secret {
        if !s.is_empty() {
            Some(encrypt_secret(&state.master_key, s)?)
        } else {
            existing.secret_enc.clone()
        }
    } else {
        existing.secret_enc.clone()
    };

    let rec = IdentityProviderRecord {
        id: existing.id,
        name: name.to_string(),
        kind,
        enabled: payload.enabled,
        priority: payload.priority,
        config_json,
        secret_enc,
        created_at: existing.created_at,
        updated_at: Utc::now().to_rfc3339(),
    };
    state.db.upsert_identity_provider(&rec).await?;
    state
        .record_audit(
            Some(&_admin),
            &_admin.username,
            "admin.idp_update",
            &rec.id,
            &format!(
                "Updated {} provider '{}' (enabled={})",
                rec.kind, rec.name, rec.enabled
            ),
            &headers,
        )
        .await;
    Ok((StatusCode::CREATED, Json(idp_to_json(&rec))))
}

pub async fn delete_idp(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let existing = state
        .db
        .get_identity_provider(&id)
        .await?
        .ok_or_else(|| AppError::not_found("Identity provider not found"))?;

    if !state.runtime_settings.read().await.local_auth_enabled {
        let enabled_others = state
            .db
            .list_identity_providers(true)
            .await?
            .into_iter()
            .filter(|p| p.id != id)
            .count();
        if enabled_others == 0 {
            return Err(AppError::bad_request(
                "Cannot delete the last enabled login provider while local login is disabled",
            ));
        }
    }

    if existing.kind == "oidc" {
        if let Ok(old_cfg) = serde_json::from_str::<OidcProviderConfig>(&existing.config_json) {
            state.oidc_cache.invalidate(&old_cfg.issuer_url).await;
        }
    }

    state.db.delete_identity_provider(&id).await?;
    state
        .record_audit(
            Some(&_admin),
            &_admin.username,
            "admin.idp_delete",
            &id,
            &format!("Deleted {} provider '{}'", existing.kind, existing.name),
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestIdpPayload {
    pub id: Option<String>,
    pub kind: String,
    pub config: RawIdpConfigFields,
    pub secret: Option<String>,
}

pub async fn test_idp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<TestIdpPayload>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;

    let mut effective_secret = payload.secret.filter(|s| !s.is_empty());
    if effective_secret.is_none() {
        if let Some(ref id) = payload.id {
            if let Some(rec) = state.db.get_identity_provider(id).await? {
                if let Some(enc) = rec.secret_enc.as_deref() {
                    if !enc.is_empty() {
                        effective_secret = Some(decrypt_secret(&state.master_key, enc)?);
                    }
                }
            }
        }
    }

    match payload.kind.trim().to_lowercase().as_str() {
        "oidc" => {
            let cfg = payload.config.to_oidc();
            if cfg.issuer_url.is_empty() || cfg.client_id.is_empty() {
                return Err(AppError::bad_request(
                    "OIDC requires issuerUrl and clientId",
                ));
            }
            let res = test_oidc_connection(&state.http_client, &cfg).await?;
            Ok(Json(res))
        }
        "ldap" => {
            let cfg = payload.config.to_ldap();
            if cfg.url.is_empty() {
                return Err(AppError::bad_request(
                    "LDAP requires server URL (ldap:// or ldaps://)",
                ));
            }
            let res = test_ldap_connection(&cfg, effective_secret.as_deref()).await?;
            Ok(Json(res))
        }
        _ => Err(AppError::bad_request(
            "Provider kind must be 'oidc' or 'ldap'",
        )),
    }
}

// =============================================================================
// User Management (Local + Provisioned OIDC/LDAP users)
// =============================================================================

fn admin_user_json(u: &User, used_bytes: u64, effective_quota: Option<u64>) -> serde_json::Value {
    json!({
        "id": u.id,
        "username": u.username,
        "displayName": u.display_name,
        "email": u.email,
        "authProvider": u.auth_provider,
        "idpId": u.idp_id,
        "rootFolder": u.root_folder,
        "role": u.role,
        "disabled": u.disabled,
        "groups": u.groups(),
        "quotaBytes": u.quota_bytes,
        "effectiveQuotaBytes": effective_quota,
        "usedBytes": used_bytes,
        "createdAt": u.created_at,
    })
}

pub async fn list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let users = state.db.list_users().await?;
    let settings = state.runtime_settings.read().await.clone();

    let sem = Arc::new(tokio::sync::Semaphore::new(4));
    let mut set = tokio::task::JoinSet::new();
    for (idx, u) in users.iter().cloned().enumerate() {
        let sem = sem.clone();
        let st = state.clone();
        set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let (home, trash) = get_or_compute_user_breakdown(&st, &u).await;
            (idx, home.saturating_add(trash))
        });
    }
    let mut used_by_idx = vec![0u64; users.len()];
    while let Some(res) = set.join_next().await {
        if let Ok((idx, used)) = res {
            used_by_idx[idx] = used;
        }
    }

    let dto: Vec<serde_json::Value> = users
        .iter()
        .enumerate()
        .map(|(idx, u)| {
            let eff = effective_user_quota(u, &settings);
            admin_user_json(u, used_by_idx[idx], eff)
        })
        .collect();
    Ok(Json(json!({ "users": dto })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLocalUserPayload {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role: Option<String>,
    #[serde(default)]
    pub quota_bytes: Option<i64>,
}

pub async fn create_local_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateLocalUserPayload>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let username = payload.username.trim();
    if username.is_empty() || username.contains('/') || username.contains('\\') {
        return Err(AppError::bad_request("Invalid username"));
    }
    if payload.password.len() < 8 {
        return Err(AppError::bad_request(
            "Password must be at least 8 characters long",
        ));
    }
    let subject = format!("local:{username}");
    if state.db.find_user_by_subject(&subject).await?.is_some() {
        return Err(AppError::conflict(format!(
            "User '{username}' already exists"
        )));
    }

    let root_folder =
        allocate_unique_root_folder(&state.config, &state.db, username, Some("local")).await?;

    let role = match payload.role.as_deref() {
        Some("admin") => "admin".to_string(),
        _ => "user".to_string(),
    };
    if let Some(q) = payload.quota_bytes {
        if q < 0 {
            return Err(AppError::bad_request("quotaBytes must be non-negative"));
        }
    }
    let password_hash = hash_password_async(payload.password.clone()).await?;
    let user = User {
        id: Uuid::new_v4().to_string(),
        subject,
        username: username.to_string(),
        email: payload.email.filter(|s| !s.trim().is_empty()),
        display_name: payload
            .display_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| username.to_string()),
        auth_provider: "local".to_string(),
        password_hash: Some(password_hash),
        root_folder,
        role,
        disabled: false,
        groups_json: "[]".to_string(),
        idp_id: Some("local".to_string()),
        preferences_json: r#"{"theme":"system","viewMode":"list"}"#.to_string(),
        quota_bytes: payload.quota_bytes,
        created_at: Utc::now().to_rfc3339(),
    };
    state.db.upsert_user(&user).await?;
    let root = user_root_dir(&state.config, &user);
    ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    let settings = state.runtime_settings.read().await.clone();
    let eff = effective_user_quota(&user, &settings);
    state
        .record_audit(
            Some(&_admin),
            &_admin.username,
            "admin.user_create",
            &user.username,
            &format!("Created local user (role={})", user.role),
            &headers,
        )
        .await;

    Ok((StatusCode::CREATED, Json(admin_user_json(&user, 0, eff))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserPayload {
    pub role: Option<String>,
    pub disabled: Option<bool>,
    pub new_password: Option<String>,
    #[serde(default)]
    pub revoke_app_passwords: bool,
    #[serde(default)]
    pub quota_bytes: Option<i64>,
    #[serde(default)]
    pub clear_quota: bool,
}

pub async fn update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<UpdateUserPayload>,
) -> AppResult<impl IntoResponse> {
    let admin = require_admin_user(&state, &headers).await?;
    let target = state
        .db
        .find_user_by_id(&id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found"))?;

    let new_role = match payload.role.as_deref() {
        Some("admin") => "admin".to_string(),
        Some("user") => "user".to_string(),
        _ => target.role.clone(),
    };
    let new_disabled = payload.disabled.unwrap_or(target.disabled);

    if target.id == admin.id && (new_disabled || new_role != "admin") {
        return Err(AppError::bad_request(
            "You cannot disable or demote your own admin account",
        ));
    }

    state
        .db
        .update_user_admin_fields(&id, &new_role, new_disabled)
        .await?;
    if new_disabled {
        let _ = state.db.delete_user_sessions(&id).await;
    }

    if let Some(ref pw) = payload.new_password {
        if !pw.is_empty() {
            if target.auth_provider != "local" {
                return Err(AppError::bad_request(
                    "Cannot reset password for external OIDC/LDAP users",
                ));
            }
            if pw.len() < 8 {
                return Err(AppError::bad_request(
                    "Password must be at least 8 characters",
                ));
            }
            let hash = hash_password_async(pw.clone()).await?;
            state.db.update_user_password(&id, &hash).await?;
            let _ = state.db.delete_user_sessions(&id).await;
            if payload.revoke_app_passwords {
                let _ = state.db.delete_all_user_app_passwords(&id).await;
                state.app_password_cache.invalidate_user(&id);
            }
        }
    }

    if payload.clear_quota {
        state.db.update_user_quota(&id, None).await?;
    } else if let Some(q) = payload.quota_bytes {
        if q < 0 {
            return Err(AppError::bad_request("quotaBytes must be non-negative"));
        }
        state.db.update_user_quota(&id, Some(q)).await?;
    }

    let updated = state
        .db
        .find_user_by_id(&id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found"))?;
    state.app_password_cache.invalidate_user(&id);
    let (home_bytes, trash_bytes) = get_or_compute_user_breakdown(&state, &updated).await;
    let used = home_bytes.saturating_add(trash_bytes);
    let settings = state.runtime_settings.read().await.clone();
    let eff = effective_user_quota(&updated, &settings);
    state
        .record_audit(
            Some(&admin),
            &admin.username,
            "admin.user_update",
            &updated.username,
            &format!("role={}, disabled={}", updated.role, updated.disabled),
            &headers,
        )
        .await;
    Ok(Json(admin_user_json(&updated, used, eff)))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeleteUserQuery {
    #[serde(default)]
    pub delete_files: bool,
}

pub async fn delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<DeleteUserQuery>,
) -> AppResult<impl IntoResponse> {
    let admin = require_admin_user(&state, &headers).await?;
    if id == admin.id {
        return Err(AppError::bad_request("You cannot delete your own account"));
    }
    let target = state
        .db
        .find_user_by_id(&id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found"))?;
    if target.is_admin() {
        let admin_count = state
            .db
            .list_users()
            .await?
            .into_iter()
            .filter(|u| u.is_admin() && !u.disabled)
            .count();
        if admin_count <= 1 {
            return Err(AppError::bad_request(
                "Cannot delete the last admin account",
            ));
        }
    }

    let home_dir = user_root_dir(&state.config, &target);
    let audit_detail = if tokio::fs::symlink_metadata(&home_dir).await.is_ok() {
        if query.delete_files {
            crate::routes::files::delete_no_follow(&home_dir).await?;
            "Deleted user account and permanently deleted Home folder".to_string()
        } else {
            let archive_root = state.config.data_dir.join(".archived-users");
            tokio::fs::create_dir_all(&archive_root).await?;
            let archive_canon =
                ensure_root_canon(&archive_root, state.config.puid, state.config.pgid)?;
            let stamp = Utc::now().format("%Y%m%d-%H%M%S");
            let mut archive_name = format!("{}-{stamp}", target.root_folder);
            while tokio::fs::symlink_metadata(archive_canon.join(&archive_name))
                .await
                .is_ok()
            {
                archive_name = format!(
                    "{}-{stamp}-{}",
                    target.root_folder,
                    &Uuid::new_v4().to_string()[..6]
                );
            }
            let dst = archive_canon.join(&archive_name);
            crate::routes::files::move_path_safe(
                &home_dir,
                &dst,
                &archive_canon,
                state.config.puid,
                state.config.pgid,
            )
            .await?;
            format!("Deleted user account (archived Home to .archived-users/{archive_name})")
        }
    } else {
        "Deleted user account (no Home folder on disk)".to_string()
    };

    state.db.delete_user(&id).await?;
    state.app_password_cache.invalidate_user(&id);
    state.quota_cache.invalidate_user(&id);
    let trash_dir = crate::routes::trash::user_trash_dir(&state.config, &target);
    if trash_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&trash_dir).await;
    }
    state
        .record_audit(
            Some(&admin),
            &admin.username,
            "admin.user_delete",
            &target.username,
            &audit_detail,
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

// =============================================================================
// Active Session Management & Audit Logs
// =============================================================================

pub async fn list_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let current_id_hash = extract_cookie(&headers, SESSION_COOKIE_NAME)
        .map(|raw| hash_session_token(&raw))
        .unwrap_or_default();
    let now_iso = Utc::now().to_rfc3339();
    let rows = state.db.list_active_sessions(&now_iso).await?;
    let sessions: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "userId": s.user_id,
                "username": s.username,
                "displayName": s.display_name,
                "role": s.role,
                "ipAddress": s.ip_address,
                "userAgent": s.user_agent,
                "createdAt": s.created_at,
                "lastSeenAt": s.last_seen_at,
                "expiresAt": s.expires_at,
                "isCurrent": !current_id_hash.is_empty() && s.id == current_id_hash,
            })
        })
        .collect();
    Ok(Json(json!({ "sessions": sessions })))
}

pub async fn revoke_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let admin = require_admin_user(&state, &headers).await?;
    let target_sess = state.db.get_session(&id).await?;
    state.db.delete_session(&id).await?;
    let target_label = if let Some(s) = target_sess {
        state
            .db
            .find_user_by_id(&s.user_id)
            .await
            .ok()
            .flatten()
            .map(|u| u.username)
            .unwrap_or(s.user_id)
    } else {
        "session".to_string()
    };
    state
        .record_audit(
            Some(&admin),
            &admin.username,
            "admin.session_revoke",
            &target_label,
            "Revoked active session",
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn revoke_user_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(user_id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let admin = require_admin_user(&state, &headers).await?;
    let target = state
        .db
        .find_user_by_id(&user_id)
        .await?
        .ok_or_else(|| AppError::not_found("User not found"))?;
    let revoked = state.db.delete_user_sessions(&user_id).await?;
    state
        .record_audit(
            Some(&admin),
            &admin.username,
            "admin.session_revoke_user",
            &target.username,
            &format!("Revoked {revoked} active session(s)"),
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true, "revoked": revoked })))
}

#[derive(Deserialize)]
pub struct AuditLogQuery {
    #[serde(default = "default_audit_limit")]
    pub limit: usize,
    pub action: Option<String>,
    pub q: Option<String>,
}

fn default_audit_limit() -> usize {
    100
}

pub async fn list_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<AuditLogQuery>,
) -> AppResult<impl IntoResponse> {
    let _admin = require_admin_user(&state, &headers).await?;
    let rows = state
        .db
        .list_audit_logs(query.limit, query.action.as_deref(), query.q.as_deref())
        .await?;
    let logs: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|l| {
            json!({
                "id": l.id,
                "actorUserId": l.actor_user_id,
                "actorUsername": l.actor_username,
                "action": l.action,
                "target": l.target,
                "detail": l.detail,
                "ipAddress": l.ip_address,
                "createdAt": l.created_at,
            })
        })
        .collect();
    Ok(Json(json!({ "logs": logs })))
}

struct TempFileReader {
    file: tokio::fs::File,
    cleanup_path: Option<std::path::PathBuf>,
}

impl tokio::io::AsyncRead for TempFileReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.file).poll_read(cx, buf)
    }
}

impl Drop for TempFileReader {
    fn drop(&mut self) {
        if let Some(path) = self.cleanup_path.take() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub async fn download_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<axum::response::Response> {
    use axum::body::Body;
    use axum::http::{header, HeaderValue, StatusCode};
    use tokio_util::io::ReaderStream;

    let admin = require_admin_user(&state, &headers).await?;
    let backups_root = state.config.temp_dir.join("backups");
    std::fs::create_dir_all(&backups_root)?;
    let backups_canon = std::fs::canonicalize(&backups_root)?;
    let clean_uuid = Uuid::from_u128(Uuid::new_v4().as_u128())
        .hyphenated()
        .to_string();
    let snapshot_path = backups_canon.join(format!("backup-{clean_uuid}.db"));
    if !snapshot_path.starts_with(&backups_canon) {
        return Err(AppError::forbidden("Invalid backup staging path"));
    }

    if let Err(e) = state.db.backup_database(&snapshot_path).await {
        let _ = tokio::fs::remove_file(&snapshot_path).await;
        return Err(e);
    }

    let file = match tokio::fs::File::open(&snapshot_path).await {
        Ok(f) => f,
        Err(e) => {
            let _ = tokio::fs::remove_file(&snapshot_path).await;
            return Err(AppError::from(e));
        }
    };
    let file_len = match file.metadata().await {
        Ok(m) => m.len(),
        Err(e) => {
            let _ = tokio::fs::remove_file(&snapshot_path).await;
            return Err(AppError::from(e));
        }
    };

    state
        .record_audit(
            Some(&admin),
            &admin.username,
            "admin.db_backup",
            "app.db",
            &format!("Downloaded SQLite metadata backup ({file_len} bytes)"),
            &headers,
        )
        .await;

    let reader = TempFileReader {
        file,
        cleanup_path: Some(snapshot_path),
    };
    let stream = ReaderStream::with_capacity(reader, 64 * 1024);
    let body = Body::from_stream(stream);

    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("ferrodrive-backup-{stamp}.db");
    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.sqlite3"),
    );
    if let Ok(cl) = HeaderValue::from_str(&file_len.to_string()) {
        resp.headers_mut().insert(header::CONTENT_LENGTH, cl);
    }
    if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, cd);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}
