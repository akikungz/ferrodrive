use std::net::SocketAddr;
use std::sync::Arc;

use chrono::Utc;
use tracing_subscriber::EnvFilter;

use ferrodrive::auth::oidc::OidcCache;
use ferrodrive::bootstrap_local_admin;
use ferrodrive::config::{Config, RuntimeSettings};
use ferrodrive::db::sqlite::SqliteRepository;
use ferrodrive::db::MetadataRepository;
use ferrodrive::routes;
use ferrodrive::routes::app_passwords::AppPasswordCache;
use ferrodrive::security::crypto::load_or_init_master_key;
use ferrodrive::security::quota::QuotaCache;
use ferrodrive::security::rate_limit::RateLimiter;
use ferrodrive::state::AppState;

#[tokio::main]
async fn main() {
    // Load .env if present (silently ignored in container where env vars are injected)
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("ferrodrive=info,tower_http=info")),
        )
        .init();

    let raw_config = Config::from_env();

    // Ensure runtime directories exist
    for dir in [&raw_config.data_dir, &raw_config.temp_dir] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            tracing::error!(dir = ?dir, error = %e, "Failed to create required directory");
            std::process::exit(1);
        }
    }

    let master_key = load_or_init_master_key(
        raw_config.env_session_secret.as_deref(),
        &raw_config.db_path,
    )
    .expect("Failed to initialize master key");
    let config = Arc::new(raw_config);

    let db_repo = SqliteRepository::connect(&config.db_path)
        .await
        .expect("Failed to initialize SQLite database");
    let db: Arc<dyn MetadataRepository> = Arc::new(db_repo);
    let schema_ver = db.current_schema_version().await.unwrap_or(0);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        schema_version = schema_ver,
        "SQLite database ready"
    );

    // Bootstrap local fallback admin if no admin exists yet
    let _ = bootstrap_local_admin(&config, &db)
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
        trash_retention_days: stored_settings
            .get("trash_retention_days")
            .and_then(|v| v.parse::<u32>().ok())
            .map(|d| d.clamp(1, 365))
            .unwrap_or(30),
        default_quota_bytes: stored_settings
            .get("default_quota_bytes")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&n| n > 0),
        webdav_delete_to_trash: stored_settings
            .get("webdav_delete_to_trash")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(true),
    }));

    let http_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("Ferrodrive/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("Failed to initialize HTTP client");

    let rate_limiter = RateLimiter::new(
        config.rate_limit_max_requests,
        config.rate_limit_window_secs,
    );

    let oidc_cache = OidcCache::new();
    let app_password_cache = AppPasswordCache::new();
    let quota_cache = QuotaCache::new();
    let state = AppState {
        config: config.clone(),
        master_key,
        runtime_settings,
        http_client,
        oidc_cache: oidc_cache.clone(),
        app_password_cache: app_password_cache.clone(),
        quota_cache: quota_cache.clone(),
        db: db.clone(),
        rate_limiter: rate_limiter.clone(),
    };

    // Spawn periodic cleanup task (expired sessions, OIDC states, abandoned chunk uploads, temp files, caches)
    let cleanup_config = config.clone();
    let cleanup_db = db.clone();
    let cleanup_oidc_cache = oidc_cache.clone();
    let cleanup_app_pw_cache = app_password_cache.clone();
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
            // Sweep any orphaned upload staging dirs on disk older than 24 hours
            let uploads_root = cleanup_config.temp_dir.join("uploads");
            if let Ok(mut rd) = tokio::fs::read_dir(&uploads_root).await {
                let cutoff = std::time::SystemTime::now()
                    .checked_sub(std::time::Duration::from_secs(24 * 60 * 60));
                if let Some(cutoff_time) = cutoff {
                    while let Ok(Some(entry)) = rd.next_entry().await {
                        if let Ok(meta) = entry.metadata().await {
                            if meta.is_dir() {
                                if let Ok(modified) = meta.modified() {
                                    if modified < cutoff_time {
                                        let _ = tokio::fs::remove_dir_all(entry.path()).await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Sweep orphaned SQLite backup snapshots older than 1 hour
            let backups_root = cleanup_config.temp_dir.join("backups");
            if let Ok(mut rd) = tokio::fs::read_dir(&backups_root).await {
                let cutoff = std::time::SystemTime::now()
                    .checked_sub(std::time::Duration::from_secs(60 * 60));
                if let Some(cutoff_time) = cutoff {
                    while let Ok(Some(entry)) = rd.next_entry().await {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if !name.starts_with("backup-") || !name.ends_with(".db") {
                            continue;
                        }
                        if let Ok(meta) = entry.metadata().await {
                            if meta.is_file() {
                                if let Ok(modified) = meta.modified() {
                                    if modified < cutoff_time {
                                        let _ = tokio::fs::remove_file(entry.path()).await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Sweep orphaned WebDAV temp files older than 24 hours
            if let Ok(mut rd) = tokio::fs::read_dir(&cleanup_config.temp_dir).await {
                let cutoff = std::time::SystemTime::now()
                    .checked_sub(std::time::Duration::from_secs(24 * 60 * 60));
                if let Some(cutoff_time) = cutoff {
                    while let Ok(Some(entry)) = rd.next_entry().await {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if !name.starts_with(".ferrodrive-dav-") {
                            continue;
                        }
                        if let Ok(meta) = entry.metadata().await {
                            if meta.is_file() {
                                if let Ok(modified) = meta.modified() {
                                    if modified < cutoff_time {
                                        let _ = tokio::fs::remove_file(entry.path()).await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Ok(expired_trash) = cleanup_db.list_expired_trash_items(&now_iso).await {
                for item in expired_trash {
                    if let Ok(Some(owner)) = cleanup_db.find_user_by_id(&item.user_id).await {
                        if let Ok(trash_uuid) = routes::trash::parse_trash_uuid(&item.id) {
                            if let Ok(trash_path) = routes::trash::safe_user_trash_entry_path(
                                &cleanup_config,
                                &owner,
                                trash_uuid,
                            ) {
                                if trash_path.exists()
                                    || std::fs::symlink_metadata(&trash_path).is_ok()
                                {
                                    let _ = routes::files::delete_no_follow(&trash_path).await;
                                }
                            }
                        }
                    }
                    let _ = cleanup_db.delete_trash_item(&item.id, &item.user_id).await;
                }
            }
            let audit_cutoff = (Utc::now() - chrono::Duration::days(90)).to_rfc3339();
            let _ = cleanup_db.prune_old_audit_logs(&audit_cutoff).await;
            routes::thumbnails::cleanup_stale_thumbnails(&cleanup_config.temp_dir, 30 * 24 * 3600)
                .await;
            cleanup_oidc_cache.cleanup().await;
            cleanup_app_pw_cache.cleanup();
            quota_cache.cleanup();
            rate_limiter.cleanup();
        }
    });

    let app = routes::build_router(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], config.app_port));
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        addr = %addr,
        base_url = %config.app_base_url,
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
    .with_graceful_shutdown(shutdown_signal())
    .await
    .expect("Server exited with error");

    db.close().await;
    tracing::info!("SQLite database pool closed cleanly");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received, stopping Ferrodrive gracefully");
}
