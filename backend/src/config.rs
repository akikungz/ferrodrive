use std::env;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserIsolationMode {
    PerUser,
}

impl UserIsolationMode {
    pub fn as_str(&self) -> &'static str {
        "per_user"
    }
}

/// Live runtime settings stored in SQLite (`app_settings`) and editable from the Admin UI
/// without restarting the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSettings {
    #[serde(default = "default_app_name")]
    pub app_name: String,
    #[serde(default)]
    pub app_base_url: String,
    #[serde(default = "default_true")]
    pub local_auth_enabled: bool,
    #[serde(default = "default_true")]
    pub allow_public_shares: bool,
    #[serde(default = "default_trash_retention_days")]
    pub trash_retention_days: u32,
    #[serde(default)]
    pub default_quota_bytes: Option<u64>,
}

fn default_app_name() -> String {
    "Ferrodrive".to_string()
}

fn default_true() -> bool {
    true
}

fn default_trash_retention_days() -> u32 {
    30
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            app_name: default_app_name(),
            app_base_url: String::new(),
            local_auth_enabled: true,
            allow_public_shares: true,
            trash_retention_days: default_trash_retention_days(),
            default_quota_bytes: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub app_port: u16,
    pub app_base_url: String,
    pub app_base_host: Option<String>,
    pub app_base_is_https: bool,
    pub env_session_secret: Option<String>,
    pub session_secret: Vec<u8>,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub temp_dir: PathBuf,
    pub puid: Option<u32>,
    pub pgid: Option<u32>,
    pub user_isolation_mode: UserIsolationMode,
    // Optional legacy/seed env vars for initial SQLite bootstrap
    pub oidc_enabled: bool,
    pub oidc_issuer_url: String,
    pub oidc_client_id: String,
    pub oidc_client_secret: String,
    pub oidc_redirect_url: String,
    pub oidc_scopes: String,
    pub admin_username: String,
    pub session_ttl_hours: i64,
    pub rate_limit_max_requests: usize,
    pub rate_limit_window_secs: u64,
    pub trust_proxy: bool,
}

impl Config {
    pub fn from_env() -> Self {
        let app_port = env::var("APP_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8080);

        let app_base_url = env::var("APP_BASE_URL")
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/')
            .to_string();

        let parsed_base = if app_base_url.is_empty() {
            None
        } else {
            Url::parse(&app_base_url).ok()
        };
        let app_base_host = parsed_base
            .as_ref()
            .and_then(|u| u.host_str().map(|h| h.to_lowercase()));
        let app_base_is_https = parsed_base
            .as_ref()
            .map(|u| u.scheme().eq_ignore_ascii_case("https"))
            .unwrap_or(false);

        let env_session_secret = env::var("SESSION_SECRET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let data_dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "/data".to_string()));
        let db_path = PathBuf::from(
            env::var("DB_PATH").unwrap_or_else(|_| "/opt/ferrodrive/db/app.db".to_string()),
        );
        let temp_dir = PathBuf::from(
            env::var("TEMP_DIR").unwrap_or_else(|_| "/opt/ferrodrive/temp".to_string()),
        );

        let puid = env::var("PUID").ok().and_then(|v| {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<u32>().ok()
            }
        });
        let pgid = env::var("PGID").ok().and_then(|v| {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<u32>().ok()
            }
        });

        let user_isolation_mode = UserIsolationMode::PerUser;

        let oidc_enabled = parse_bool(&env::var("OIDC_ENABLED").unwrap_or_default());
        let oidc_issuer_url = env::var("OIDC_ISSUER_URL")
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_string();
        let oidc_client_id = env::var("OIDC_CLIENT_ID").unwrap_or_default();
        let oidc_client_secret = env::var("OIDC_CLIENT_SECRET").unwrap_or_default();
        let oidc_redirect_url = env::var("OIDC_REDIRECT_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
        let oidc_scopes = env::var("OIDC_SCOPES")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "openid profile email".to_string());

        let admin_username = env::var("ADMIN_USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "admin".to_string());

        let session_ttl_hours = env::var("SESSION_TTL_HOURS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(24 * 7);

        let rate_limit_max_requests = env::var("RATE_LIMIT_MAX_REQUESTS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(15);

        let rate_limit_window_secs = env::var("RATE_LIMIT_WINDOW_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(60);

        let trust_proxy = parse_bool(&env::var("TRUST_PROXY").unwrap_or_default());

        Self {
            app_port,
            app_base_url,
            app_base_host,
            app_base_is_https,
            env_session_secret,
            session_secret: Vec::new(),
            data_dir,
            db_path,
            temp_dir,
            puid,
            pgid,
            user_isolation_mode,
            oidc_enabled,
            oidc_issuer_url,
            oidc_client_id,
            oidc_client_secret,
            oidc_redirect_url,
            oidc_scopes,
            admin_username,
            session_ttl_hours,
            rate_limit_max_requests,
            rate_limit_window_secs,
            trust_proxy,
        }
    }
}

fn parse_bool(val: &str) -> bool {
    matches!(
        val.trim().to_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
