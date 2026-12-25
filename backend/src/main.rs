mod auth;
mod config;
mod db;
mod error;
mod routes;
mod security;
mod state;
mod zip_stream;

use std::net::SocketAddr;
use std::sync::Arc;

use chrono::Utc;
use rand::distributions::Alphanumeric;
use rand::Rng;
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

use crate::auth::oidc::{OidcCache, OidcProviderConfig};
use crate::auth::{hash_password, user_root_dir};
use crate::config::{Config, RuntimeSettings};
use crate::db::sqlite::SqliteRepository;
use crate::db::{IdentityProviderRecord, MetadataRepository, User};
use crate::security::crypto::{encrypt_secret, load_or_init_master_key};
use crate::security::path::{ensure_root_canon, sanitize_dir_segment};
use crate::security::rate_limit::RateLimiter;
use crate::state::AppState;

#[tokio::main]
async fn main() {
    // Load .env if present (silently ignored in container where env vars are injected)
    let _ = dotenvy::dotenv();

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("hash-password") {
        let pw = args.get(2).cloned().unwrap_or_else(|| {
            eprintln!("Usage: ferrodrive hash-password <password>");
            std::process::exit(1);
        });
        match hash_password(&pw) {
            Ok(h) => {
                println!("{h}");
                return;
            }
            Err(e) => {
                eprintln!("Failed to hash password: {e:?}");
                std::process::exit(1);
            }
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("ferrodrive=info,tower_http=info")),
        )
        .init();

    let mut raw_config = Config::from_env();

    // Ensure runtime directories exist
    for dir in [&raw_config.data_dir, &raw_config.temp_dir] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            tracing::error!(dir = ?dir, error = %e, "Failed to create required directory");
            std::process::exit(1);
        }
    }

    let master_key = load_or_init_master_key(raw_config.env_session_secret.as_deref(), &raw_config.db_path)
        .expect("Failed to initialize master key");
    raw_config.session_secret = master_key.to_vec();
    let config = Arc::new(raw_config);

    let db_repo = SqliteRepository::connect(&config.db_path)
        .await
        .expect("Failed to initialize SQLite database");
    let db: Arc<dyn MetadataRepository> = Arc::new(db_repo);

    // Bootstrap local fallback admin if no admin exists yet
    bootstrap_local_admin(&config, &db)
        .await
        .expect("Failed to bootstrap local admin account");

    let stored_settings = db.get_all_settings().await.unwrap_or_default();
    let runtime_settings = Arc::new(tokio::sync::RwLock::new(RuntimeSettings {
        app_name: stored_settings
            .get("app_name")
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Ferrodrive".to_string()),
        app_base_url: stored_settings
            .get("app_base_url")
            .cloned()
            .unwrap_or_else(|| config.app_base_url.clone()),
        local_auth_enabled: stored_settings
            .get("local_auth_enabled")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(true),
        allow_public_shares: stored_settings
            .get("allow_public_shares")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(true),
    }));

    let http_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .expect("Failed to initialize HTTP client");

    // Optional one-time seed: if legacy OIDC env vars are set and DB has no IdPs yet
    if config.oidc_enabled && !config.oidc_issuer_url.is_empty() && !config.oidc_client_id.is_empty() {
        if db.list_identity_providers(false).await.unwrap_or_default().is_empty() {
            let oidc_cfg = OidcProviderConfig {
                issuer_url: config.oidc_issuer_url.clone(),
                client_id: config.oidc_client_id.clone(),
                scopes: config.oidc_scopes.clone(),
                redirect_url: if config.oidc_redirect_url.is_empty() {
                    None
                } else {
                    Some(config.oidc_redirect_url.clone())
                },
                username_claim: "preferred_username".to_string(),
                groups_claim: "groups".to_string(),
                allowed_group: None,
                admin_group: None,
            };
            let secret_enc = if config.oidc_client_secret.is_empty() {
                None
            } else {
                encrypt_secret(&master_key, &config.oidc_client_secret).ok()
            };
            let now = Utc::now().to_rfc3339();
            let _ = db
                .upsert_identity_provider(&IdentityProviderRecord {
                    id: "default-oidc".to_string(),
                    name: "SSO (OIDC)".to_string(),
                    kind: "oidc".to_string(),
                    enabled: true,
                    priority: 0,
                    config_json: serde_json::to_string(&oidc_cfg).unwrap_or_else(|_| "{}".to_string()),
                    secret_enc,
                    created_at: now.clone(),
                    updated_at: now,
                })
                .await;
            tracing::info!("Seeded OIDC provider from environment variables into SQLite");
        }
    }

    let rate_limiter = RateLimiter::new(
        config.rate_limit_max_requests,
        config.rate_limit_window_secs,
    );

    let state = AppState {
        config: config.clone(),
        master_key,
        runtime_settings,
        http_client,
        oidc_cache: OidcCache::new(),
        db: db.clone(),
        rate_limiter: rate_limiter.clone(),
    };

    // Spawn periodic cleanup task (expired sessions, OIDC states, abandoned chunk uploads)
    let cleanup_config = config.clone();
    let cleanup_db = db.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(15 * 60));
        loop {
            interval.tick().await;
            let now_iso = Utc::now().to_rfc3339();
            let _ = cleanup_db.delete_expired_sessions(&now_iso).await;
            let _ = cleanup_db.delete_expired_oidc_states(&now_iso).await;
            if let Ok(expired_uploads) = cleanup_db.list_expired_uploads(&now_iso).await {
                for id in expired_uploads {
                    let temp = cleanup_config.temp_dir.join("uploads").join(&id);
                    if temp.exists() {
                        let _ = tokio::fs::remove_dir_all(&temp).await;
                    }
                    let _ = cleanup_db.delete_upload_session(&id).await;
                }
            }
            rate_limiter.cleanup();
        }
    });

    let app = routes::build_router(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], config.app_port));
    tracing::info!(
        addr = %addr,
        base_url = %config.app_base_url,
        oidc_enabled = config.oidc_enabled,
        isolation = config.user_isolation_mode.as_str(),
        data_dir = ?config.data_dir,
        "Ferrodrive server listening"
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Server exited with error");
}

async fn bootstrap_local_admin(
    config: &Config,
    db: &Arc<dyn MetadataRepository>,
) -> crate::error::AppResult<()> {
    let username = config.admin_username.trim();
    let subject = format!("local:{username}");
    let existing = db.find_user_by_subject(&subject).await?;

    let password_hash = if let Some(ref env_hash) = config.admin_password_hash {
        Some(env_hash.clone())
    } else if existing
        .as_ref()
        .and_then(|u| u.password_hash.as_deref())
        .is_some()
    {
        None // preserve existing hash via COALESCE in upsert_user
    } else {
        let generated: String = rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(20)
            .map(char::from)
            .collect();
        tracing::warn!(
            username = username,
            password = %generated,
            "Generated bootstrap local admin password (set ADMIN_PASSWORD_HASH in .env to override)"
        );
        Some(hash_password(&generated)?)
    };

    let user = User {
        id: existing
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        subject,
        username: username.to_string(),
        email: None,
        display_name: username.to_string(),
        auth_provider: "local".to_string(),
        password_hash,
        root_folder: existing
            .as_ref()
            .map(|u| u.root_folder.clone())
            .unwrap_or_else(|| sanitize_dir_segment(username)),
        role: "admin".to_string(),
        disabled: false,
        groups_json: existing
            .as_ref()
            .map(|u| u.groups_json.clone())
            .unwrap_or_else(|| "[]".to_string()),
        idp_id: Some("local".to_string()),
        preferences_json: existing
            .as_ref()
            .map(|u| u.preferences_json.clone())
            .unwrap_or_else(|| r#"{"theme":"system","viewMode":"list"}"#.to_string()),
        created_at: existing
            .as_ref()
            .map(|u| u.created_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339()),
    };

    db.upsert_user(&user).await?;
    let root = user_root_dir(config, &user);
    ensure_root_canon(&root, config.puid, config.pgid)?;
    Ok(())
}
