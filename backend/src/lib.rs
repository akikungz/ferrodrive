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

/// Bootstraps the local admin account with a random password on first startup if none is stored yet.
/// Returns `Some(password)` when a new bootstrap password was generated, or `None` when preserved.
pub async fn bootstrap_local_admin(
    config: &Config,
    db: &Arc<dyn MetadataRepository>,
) -> error::AppResult<Option<String>> {
    let username = config.admin_username.trim();
    let subject = format!("local:{username}");
    let existing = db.find_user_by_subject(&subject).await?;

    let (password_hash, generated_password) = if existing
        .as_ref()
        .and_then(|u| u.password_hash.as_deref())
        .is_some()
    {
        (None, None) // preserve existing hash via COALESCE in upsert_user
    } else {
        let generated: String = rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(20)
            .map(char::from)
            .collect();
        tracing::warn!(
            username = username,
            password = %generated,
            "Generated initial admin password — sign in and change it via Avatar Menu -> Change Password"
        );
        (Some(hash_password(&generated)?), Some(generated))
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
        quota_bytes: existing.as_ref().and_then(|u| u.quota_bytes),
        created_at: existing
            .as_ref()
            .map(|u| u.created_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339()),
    };

    db.upsert_user(&user).await?;
    let root = user_root_dir(config, &user);
    ensure_root_canon(&root, config.puid, config.pgid)?;
    Ok(generated_password)
}
