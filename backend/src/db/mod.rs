pub mod sqlite;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPreferences {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_view")]
    pub view_mode: String,
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_view() -> String {
    "list".to_string()
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            view_mode: default_view(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct User {
    pub id: String,
    pub subject: String,
    pub username: String,
    pub email: Option<String>,
    pub display_name: String,
    pub auth_provider: String,
    pub password_hash: Option<String>,
    pub root_folder: String,
    pub preferences_json: String,
    pub created_at: String,
}

impl User {
    pub fn preferences(&self) -> UserPreferences {
        serde_json::from_str(&self.preferences_json).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub user_id: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct OidcState {
    pub state: String,
    pub code_verifier: String,
    pub nonce: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct UploadSession {
    pub id: String,
    pub user_id: String,
    pub target_dir: String,
    pub relative_path: Option<String>,
    pub filename: String,
    pub total_size: i64,
    pub total_chunks: i64,
    pub received_chunks_json: String,
    pub expires_at: String,
}

impl UploadSession {
    pub fn received_chunks(&self) -> Vec<usize> {
        serde_json::from_str(&self.received_chunks_json).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct Share {
    pub id: String,
    pub token: String,
    pub owner_id: String,
    pub file_path: String,
    pub is_dir: bool,
    pub password_hash: Option<String>,
    pub expires_at: Option<String>,
    pub max_downloads: Option<i64>,
    pub download_count: i64,
    pub created_at: String,
}

#[async_trait]
pub trait MetadataRepository: Send + Sync {
    // Users
    async fn find_user_by_id(&self, id: &str) -> AppResult<Option<User>>;
    async fn find_user_by_subject(&self, subject: &str) -> AppResult<Option<User>>;
    async fn upsert_user(&self, user: &User) -> AppResult<()>;
    async fn update_user_preferences(&self, user_id: &str, prefs_json: &str) -> AppResult<()>;

    // Sessions
    async fn create_session(&self, session: &Session) -> AppResult<()>;
    async fn get_session(&self, id: &str) -> AppResult<Option<Session>>;
    async fn delete_session(&self, id: &str) -> AppResult<()>;
    async fn delete_expired_sessions(&self, now_iso: &str) -> AppResult<u64>;

    // OIDC states
    async fn create_oidc_state(&self, oidc_state: &OidcState) -> AppResult<()>;
    async fn consume_oidc_state(&self, state: &str) -> AppResult<Option<OidcState>>;
    async fn delete_expired_oidc_states(&self, now_iso: &str) -> AppResult<u64>;

    // Uploads
    async fn create_upload_session(&self, upload: &UploadSession) -> AppResult<()>;
    async fn get_upload_session(&self, id: &str) -> AppResult<Option<UploadSession>>;
    async fn update_upload_chunks(&self, id: &str, received_chunks_json: &str) -> AppResult<()>;
    async fn delete_upload_session(&self, id: &str) -> AppResult<()>;
    async fn list_expired_uploads(&self, now_iso: &str) -> AppResult<Vec<String>>;

    // Shares
    async fn create_share(&self, share: &Share) -> AppResult<()>;
    async fn get_share_by_token(&self, token: &str) -> AppResult<Option<Share>>;
    async fn list_shares_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<Share>>;
    async fn delete_share(&self, id: &str, owner_id: &str) -> AppResult<bool>;
    async fn increment_share_downloads(&self, id: &str, max_downloads: Option<i64>) -> AppResult<bool>;
    async fn update_shares_path_prefix(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()>;
    async fn delete_shares_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()>;
}
