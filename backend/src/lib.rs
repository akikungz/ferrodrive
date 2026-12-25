pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod routes;
pub mod security;
pub mod state;
pub mod zip_stream;

use std::sync::Arc;

use chrono::Utc;
use rand::distributions::Alphanumeric;
use rand::Rng;
use uuid::Uuid;

use crate::auth::{hash_password, user_root_dir};
use crate::config::Config;
use crate::db::{MetadataRepository, User};
use crate::security::path::{ensure_root_canon, sanitize_dir_segment};

/// Bootstraps the local admin account if no password hash is stored yet.
pub async fn bootstrap_local_admin(
    config: &Config,
    db: &Arc<dyn MetadataRepository>,
) -> error::AppResult<()> {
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
