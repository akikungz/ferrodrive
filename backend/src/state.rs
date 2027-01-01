use std::sync::Arc;

use axum::http::{header, HeaderMap};
use chrono::Utc;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::auth::oidc::OidcCache;
use crate::config::{Config, RuntimeSettings};
use crate::db::{AuditLogEntry, MetadataRepository, User};
use crate::routes::app_passwords::AppPasswordCache;
use crate::security::csrf::is_https_request;
use crate::security::quota::QuotaCache;
use crate::security::rate_limit::{extract_client_ip, RateLimiter};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub master_key: [u8; 32],
    pub runtime_settings: Arc<RwLock<RuntimeSettings>>,
    pub http_client: reqwest::Client,
    pub oidc_cache: OidcCache,
    pub app_password_cache: AppPasswordCache,
    pub quota_cache: QuotaCache,
    pub db: Arc<dyn MetadataRepository>,
    pub rate_limiter: RateLimiter,
}

impl AppState {
    /// Returns true if the request uses HTTPS (via trusted proxy header, live UI `app_base_url`,
    /// or static `APP_BASE_URL` env var).
    pub async fn is_https_request(&self, headers: &HeaderMap) -> bool {
        let runtime_is_https = self
            .runtime_settings
            .read()
            .await
            .app_base_url
            .trim()
            .to_ascii_lowercase()
            .starts_with("https://");
        is_https_request(
            headers,
            self.config.trust_proxy,
            self.config.app_base_is_https || runtime_is_https,
        )
    }

    /// Derives the effective external base URL: prefers `runtime_settings.app_base_url`
    /// if configured in UI/env, otherwise constructs it dynamically from reverse-proxy headers.
    pub async fn effective_base_url(&self, headers: &HeaderMap) -> String {
        let configured = self.runtime_settings.read().await.app_base_url.clone();
        let trimmed = configured.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        if !self.config.app_base_url.is_empty() {
            return self.config.app_base_url.clone();
        }

        let scheme = if self.is_https_request(headers).await {
            "https"
        } else {
            "http"
        };
        let raw_host = if self.config.trust_proxy.is_enabled() {
            headers
                .get("x-forwarded-host")
                .or_else(|| headers.get(header::HOST))
        } else {
            headers.get(header::HOST)
        };
        let host = raw_host
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.split(',').next())
            .map(|h| h.trim())
            .filter(|h| is_valid_host_header(h));

        if let Some(h) = host {
            format!("{scheme}://{h}")
        } else {
            format!("http://localhost:{}", self.config.app_port)
        }
    }

    /// Writes a non-blocking audit log entry without ever logging passwords, secrets, or tokens.
    pub async fn record_audit(
        &self,
        actor: Option<&User>,
        actor_fallback: &str,
        action: &str,
        target: &str,
        detail: &str,
        headers: &HeaderMap,
    ) {
        let entry = AuditLogEntry {
            id: Uuid::new_v4().to_string(),
            actor_user_id: actor.map(|u| u.id.clone()),
            actor_username: actor
                .map(|u| u.username.clone())
                .unwrap_or_else(|| actor_fallback.to_string()),
            action: action.to_string(),
            target: target.chars().take(240).collect(),
            detail: detail.chars().take(400).collect(),
            ip_address: extract_client_ip(headers, self.config.trust_proxy),
            created_at: Utc::now().to_rfc3339(),
        };
        if let Err(err) = self.db.insert_audit_log(&entry).await {
            tracing::warn!(error = ?err, action = action, "Failed to write audit log entry");
        }
    }
}

fn is_valid_host_header(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}
