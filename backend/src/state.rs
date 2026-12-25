use std::sync::Arc;

use axum::http::{header, HeaderMap};
use tokio::sync::RwLock;

use crate::auth::oidc::OidcClient;
use crate::config::{Config, RuntimeSettings};
use crate::db::MetadataRepository;
use crate::security::csrf::is_https_request;
use crate::security::rate_limit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub master_key: [u8; 32],
    pub runtime_settings: Arc<RwLock<RuntimeSettings>>,
    pub http_client: reqwest::Client,
    pub db: Arc<dyn MetadataRepository>,
    pub oidc: Option<Arc<OidcClient>>,
    pub rate_limiter: RateLimiter,
}

impl AppState {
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

        let scheme = if is_https_request(headers, self.config.app_base_is_https) {
            "https"
        } else {
            "http"
        };
        let host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.split(',').next())
            .map(|h| h.trim())
            .filter(|h| !h.is_empty());

        if let Some(h) = host {
            format!("{scheme}://{h}")
        } else {
            format!("http://localhost:{}", self.config.app_port)
        }
    }
}
