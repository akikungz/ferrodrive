pub mod sqlite;

use std::collections::HashMap;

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
    pub role: String,
    pub disabled: bool,
    pub groups_json: String,
    pub idp_id: Option<String>,
    pub preferences_json: String,
    pub quota_bytes: Option<i64>,
    pub created_at: String,
}

impl User {
    pub fn preferences(&self) -> UserPreferences {
        serde_json::from_str(&self.preferences_json).unwrap_or_default()
    }

    pub fn is_admin(&self) -> bool {
        self.role.eq_ignore_ascii_case("admin")
    }

    pub fn groups(&self) -> Vec<String> {
        serde_json::from_str(&self.groups_json).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub user_id: String,
    pub expires_at: String,
    pub user_agent: String,
    pub ip_address: String,
    pub created_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone)]
pub struct SessionWithUser {
    pub id: String,
    pub user_id: String,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub ip_address: String,
    pub user_agent: String,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct AuditLogEntry {
    pub id: String,
    pub actor_user_id: Option<String>,
    pub actor_username: String,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub ip_address: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct AppPasswordRecord {
    pub id: String,
    pub user_id: String,
    pub label: String,
    pub token_prefix: String,
    pub password_hash: String,
    pub last_used_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct OidcState {
    pub state: String,
    pub provider_id: String,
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
    pub conflict_policy: String,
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
    pub share_mode: String, // "download" | "upload"
    pub password_hash: Option<String>,
    pub expires_at: Option<String>,
    pub max_downloads: Option<i64>,
    pub download_count: i64,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct IdentityProviderRecord {
    pub id: String,
    pub name: String,
    pub kind: String, // "oidc" | "ldap"
    pub enabled: bool,
    pub priority: i64,
    pub config_json: String,
    pub secret_enc: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct FileGrant {
    pub id: String,
    pub owner_id: String,
    pub grantee_user_id: String,
    pub file_path: String,
    pub is_dir: bool,
    pub permission: String, // "viewer" | "editor"
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct FileGrantWithUsers {
    pub grant: FileGrant,
    pub owner_username: String,
    pub owner_display_name: String,
    pub grantee_username: String,
    pub grantee_display_name: String,
    pub grantee_email: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TrashItem {
    pub id: String,
    pub user_id: String,
    pub original_path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    pub deleted_at: String,
    pub expires_at: String,
}

#[async_trait]
pub trait MetadataRepository: Send + Sync {
    // Users
    async fn find_user_by_id(&self, id: &str) -> AppResult<Option<User>>;
    async fn find_user_by_subject(&self, subject: &str) -> AppResult<Option<User>>;
    async fn find_user_by_root_folder(&self, folder: &str) -> AppResult<Option<User>>;
    async fn list_users(&self) -> AppResult<Vec<User>>;
    async fn search_users(&self, query: &str, exclude_user_id: &str) -> AppResult<Vec<User>>;
    async fn upsert_user(&self, user: &User) -> AppResult<()>;
    async fn update_user_preferences(&self, user_id: &str, prefs_json: &str) -> AppResult<()>;
    async fn update_user_admin_fields(
        &self,
        user_id: &str,
        role: &str,
        disabled: bool,
    ) -> AppResult<bool>;
    async fn update_user_password(&self, user_id: &str, password_hash: &str) -> AppResult<bool>;
    async fn update_user_quota(&self, user_id: &str, quota_bytes: Option<i64>) -> AppResult<bool>;
    async fn delete_user(&self, user_id: &str) -> AppResult<bool>;

    // Runtime app settings
    async fn get_all_settings(&self) -> AppResult<HashMap<String, String>>;
    async fn set_setting(&self, key: &str, value: &str, updated_at: &str) -> AppResult<()>;

    // Identity providers (OIDC / LDAP)
    async fn list_identity_providers(
        &self,
        enabled_only: bool,
    ) -> AppResult<Vec<IdentityProviderRecord>>;
    async fn get_identity_provider(&self, id: &str) -> AppResult<Option<IdentityProviderRecord>>;
    async fn upsert_identity_provider(&self, rec: &IdentityProviderRecord) -> AppResult<()>;
    async fn delete_identity_provider(&self, id: &str) -> AppResult<bool>;

    // Sessions
    async fn create_session(&self, session: &Session) -> AppResult<()>;
    async fn get_session(&self, id: &str) -> AppResult<Option<Session>>;
    async fn touch_session(&self, id: &str, last_seen_at: &str) -> AppResult<()>;
    async fn list_active_sessions(&self, now_iso: &str) -> AppResult<Vec<SessionWithUser>>;
    async fn list_user_active_sessions(
        &self,
        user_id: &str,
        now_iso: &str,
    ) -> AppResult<Vec<Session>>;
    async fn delete_session(&self, id: &str) -> AppResult<()>;
    async fn delete_user_sessions(&self, user_id: &str) -> AppResult<u64>;
    async fn delete_other_user_sessions(
        &self,
        user_id: &str,
        keep_session_id: &str,
    ) -> AppResult<u64>;
    async fn delete_expired_sessions(&self, now_iso: &str) -> AppResult<u64>;

    // Audit logs
    async fn insert_audit_log(&self, entry: &AuditLogEntry) -> AppResult<()>;
    async fn list_audit_logs(
        &self,
        limit: usize,
        action_filter: Option<&str>,
        query: Option<&str>,
    ) -> AppResult<Vec<AuditLogEntry>>;
    async fn prune_old_audit_logs(&self, cutoff_iso: &str) -> AppResult<u64>;

    // Personal App Passwords (WebDAV / API clients)
    async fn create_app_password(&self, rec: &AppPasswordRecord) -> AppResult<()>;
    async fn list_app_passwords(&self, user_id: &str) -> AppResult<Vec<AppPasswordRecord>>;
    async fn find_app_password_by_prefix(
        &self,
        prefix: &str,
    ) -> AppResult<Option<(AppPasswordRecord, User)>>;
    async fn touch_app_password(&self, id: &str, last_used_at: &str) -> AppResult<()>;
    async fn delete_app_password(&self, id: &str, user_id: &str) -> AppResult<bool>;
    async fn delete_all_user_app_passwords(&self, user_id: &str) -> AppResult<u64>;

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

    // Public shares
    async fn create_share(&self, share: &Share) -> AppResult<()>;
    async fn get_share_by_token(&self, token: &str) -> AppResult<Option<Share>>;
    async fn list_shares_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<Share>>;
    async fn delete_share(&self, id: &str, owner_id: &str) -> AppResult<bool>;
    async fn increment_share_downloads(
        &self,
        id: &str,
        max_downloads: Option<i64>,
    ) -> AppResult<bool>;
    async fn update_shares_path_prefix(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()>;
    async fn delete_shares_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()>;

    // Internal user-to-user file access grants
    async fn upsert_file_grant(&self, grant: &FileGrant) -> AppResult<FileGrant>;
    async fn get_file_grant(&self, id: &str) -> AppResult<Option<FileGrant>>;
    async fn list_grants_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<FileGrantWithUsers>>;
    async fn list_grants_for_grantee(
        &self,
        grantee_user_id: &str,
    ) -> AppResult<Vec<FileGrantWithUsers>>;
    async fn delete_file_grant(&self, id: &str) -> AppResult<bool>;
    async fn update_grants_path_prefix(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()>;
    async fn delete_grants_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()>;

    // User-scoped starred paths (Home directory bookmarks)
    async fn list_stars(&self, user_id: &str) -> AppResult<Vec<String>>;
    async fn add_star(&self, user_id: &str, file_path: &str, created_at: &str) -> AppResult<()>;
    async fn remove_star(&self, user_id: &str, file_path: &str) -> AppResult<bool>;
    async fn update_stars_path_prefix(
        &self,
        user_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()>;
    async fn delete_stars_under_path(&self, user_id: &str, target_path: &str) -> AppResult<()>;

    // Trash / Recycle Bin items
    async fn create_trash_item(&self, item: &TrashItem) -> AppResult<()>;
    async fn list_trash_items(&self, user_id: &str) -> AppResult<Vec<TrashItem>>;
    async fn get_trash_item(&self, id: &str) -> AppResult<Option<TrashItem>>;
    async fn delete_trash_item(&self, id: &str, user_id: &str) -> AppResult<bool>;
    async fn list_expired_trash_items(&self, now_iso: &str) -> AppResult<Vec<TrashItem>>;

    // Maintenance / Backups
    async fn current_schema_version(&self) -> AppResult<i64>;
    async fn backup_database(&self, dest_path: &std::path::Path) -> AppResult<()>;
}
