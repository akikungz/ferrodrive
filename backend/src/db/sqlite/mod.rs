mod auth_ops;
mod file_ops;
mod schema;

use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;

use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use super::{
    AppPasswordRecord, AuditLogEntry, FileGrant, FileGrantWithUsers, IdentityProviderRecord,
    MetadataRepository, OidcState, Session, SessionWithUser, Share, TrashItem, UploadSession, User,
};
use crate::error::AppResult;

pub struct SqliteRepository {
    pub(super) pool: SqlitePool,
}

impl SqliteRepository {
    pub async fn connect(db_path: &Path) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let db_url = format!("sqlite://{}", db_path.to_string_lossy());
        let opts = SqliteConnectOptions::from_str(&db_url)?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(std::time::Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await?;

        let repo = Self { pool };
        repo.migrate().await?;
        Ok(repo)
    }
}

#[async_trait]
impl MetadataRepository for SqliteRepository {
    async fn find_user_by_id(&self, id: &str) -> AppResult<Option<User>> {
        self.find_user_by_id_impl(id).await
    }
    async fn find_user_by_subject(&self, subject: &str) -> AppResult<Option<User>> {
        self.find_user_by_subject_impl(subject).await
    }
    async fn find_user_by_root_folder(&self, folder: &str) -> AppResult<Option<User>> {
        self.find_user_by_root_folder_impl(folder).await
    }
    async fn list_users(&self) -> AppResult<Vec<User>> {
        self.list_users_impl().await
    }
    async fn search_users(&self, query: &str, exclude_user_id: &str) -> AppResult<Vec<User>> {
        self.search_users_impl(query, exclude_user_id).await
    }
    async fn upsert_user(&self, user: &User) -> AppResult<()> {
        self.upsert_user_impl(user).await
    }
    async fn update_user_preferences(&self, user_id: &str, prefs_json: &str) -> AppResult<()> {
        self.update_user_preferences_impl(user_id, prefs_json).await
    }
    async fn update_user_admin_fields(
        &self,
        user_id: &str,
        role: &str,
        disabled: bool,
    ) -> AppResult<bool> {
        self.update_user_admin_fields_impl(user_id, role, disabled)
            .await
    }
    async fn update_user_password(&self, user_id: &str, password_hash: &str) -> AppResult<bool> {
        self.update_user_password_impl(user_id, password_hash).await
    }
    async fn update_user_quota(&self, user_id: &str, quota_bytes: Option<i64>) -> AppResult<bool> {
        self.update_user_quota_impl(user_id, quota_bytes).await
    }
    async fn delete_user(&self, user_id: &str) -> AppResult<bool> {
        self.delete_user_impl(user_id).await
    }
    async fn get_all_settings(&self) -> AppResult<HashMap<String, String>> {
        self.get_all_settings_impl().await
    }
    async fn set_setting(&self, key: &str, value: &str, updated_at: &str) -> AppResult<()> {
        self.set_setting_impl(key, value, updated_at).await
    }
    async fn list_identity_providers(
        &self,
        enabled_only: bool,
    ) -> AppResult<Vec<IdentityProviderRecord>> {
        self.list_identity_providers_impl(enabled_only).await
    }
    async fn get_identity_provider(&self, id: &str) -> AppResult<Option<IdentityProviderRecord>> {
        self.get_identity_provider_impl(id).await
    }
    async fn upsert_identity_provider(&self, rec: &IdentityProviderRecord) -> AppResult<()> {
        self.upsert_identity_provider_impl(rec).await
    }
    async fn delete_identity_provider(&self, id: &str) -> AppResult<bool> {
        self.delete_identity_provider_impl(id).await
    }
    async fn create_session(&self, session: &Session) -> AppResult<()> {
        self.create_session_impl(session).await
    }
    async fn get_session(&self, id: &str) -> AppResult<Option<Session>> {
        self.get_session_impl(id).await
    }
    async fn touch_session(&self, id: &str, last_seen_at: &str) -> AppResult<()> {
        self.touch_session_impl(id, last_seen_at).await
    }
    async fn list_active_sessions(&self, now_iso: &str) -> AppResult<Vec<SessionWithUser>> {
        self.list_active_sessions_impl(now_iso).await
    }
    async fn list_user_active_sessions(
        &self,
        user_id: &str,
        now_iso: &str,
    ) -> AppResult<Vec<Session>> {
        self.list_user_active_sessions_impl(user_id, now_iso).await
    }
    async fn delete_session(&self, id: &str) -> AppResult<()> {
        self.delete_session_impl(id).await
    }
    async fn delete_user_sessions(&self, user_id: &str) -> AppResult<u64> {
        self.delete_user_sessions_impl(user_id).await
    }
    async fn delete_other_user_sessions(
        &self,
        user_id: &str,
        keep_session_id: &str,
    ) -> AppResult<u64> {
        self.delete_other_user_sessions_impl(user_id, keep_session_id)
            .await
    }
    async fn delete_expired_sessions(&self, now_iso: &str) -> AppResult<u64> {
        self.delete_expired_sessions_impl(now_iso).await
    }
    async fn insert_audit_log(&self, entry: &AuditLogEntry) -> AppResult<()> {
        self.insert_audit_log_impl(entry).await
    }
    async fn list_audit_logs(
        &self,
        limit: usize,
        action_prefix: Option<&str>,
        query: Option<&str>,
    ) -> AppResult<Vec<AuditLogEntry>> {
        self.list_audit_logs_impl(limit, action_prefix, query).await
    }
    async fn prune_old_audit_logs(&self, cutoff_iso: &str) -> AppResult<u64> {
        self.prune_old_audit_logs_impl(cutoff_iso).await
    }
    async fn create_app_password(&self, rec: &AppPasswordRecord) -> AppResult<()> {
        self.create_app_password_impl(rec).await
    }
    async fn list_app_passwords(&self, user_id: &str) -> AppResult<Vec<AppPasswordRecord>> {
        self.list_app_passwords_impl(user_id).await
    }
    async fn find_app_password_by_prefix(
        &self,
        prefix: &str,
    ) -> AppResult<Option<(AppPasswordRecord, User)>> {
        self.find_app_password_by_prefix_impl(prefix).await
    }
    async fn touch_app_password(&self, id: &str, last_used_at: &str) -> AppResult<()> {
        self.touch_app_password_impl(id, last_used_at).await
    }
    async fn delete_app_password(&self, id: &str, user_id: &str) -> AppResult<bool> {
        self.delete_app_password_impl(id, user_id).await
    }
    async fn delete_all_user_app_passwords(&self, user_id: &str) -> AppResult<u64> {
        self.delete_all_user_app_passwords_impl(user_id).await
    }
    async fn create_oidc_state(&self, oidc_state: &OidcState) -> AppResult<()> {
        self.create_oidc_state_impl(oidc_state).await
    }
    async fn consume_oidc_state(&self, state: &str) -> AppResult<Option<OidcState>> {
        self.consume_oidc_state_impl(state).await
    }
    async fn delete_expired_oidc_states(&self, now_iso: &str) -> AppResult<u64> {
        self.delete_expired_oidc_states_impl(now_iso).await
    }
    async fn create_upload_session(&self, upload: &UploadSession) -> AppResult<()> {
        self.create_upload_session_impl(upload).await
    }
    async fn get_upload_session(&self, id: &str) -> AppResult<Option<UploadSession>> {
        self.get_upload_session_impl(id).await
    }
    async fn claim_upload_session(
        &self,
        id: &str,
        expected_user_id: Option<&str>,
        expected_target_dir: Option<&str>,
        exclude_filedrop: bool,
    ) -> AppResult<Option<UploadSession>> {
        self.claim_upload_session_impl(id, expected_user_id, expected_target_dir, exclude_filedrop)
            .await
    }
    async fn delete_upload_session(&self, id: &str) -> AppResult<()> {
        self.delete_upload_session_impl(id).await
    }
    async fn list_expired_uploads(&self, now_iso: &str) -> AppResult<Vec<String>> {
        self.list_expired_uploads_impl(now_iso).await
    }
    async fn create_share(&self, share: &Share) -> AppResult<()> {
        self.create_share_impl(share).await
    }
    async fn get_share_by_token(&self, token: &str) -> AppResult<Option<Share>> {
        self.get_share_by_token_impl(token).await
    }
    async fn list_shares_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<Share>> {
        self.list_shares_by_owner_impl(owner_id, file_path_filter)
            .await
    }
    async fn delete_share(&self, id: &str, owner_id: &str) -> AppResult<bool> {
        self.delete_share_impl(id, owner_id).await
    }
    async fn increment_share_downloads(
        &self,
        id: &str,
        max_downloads: Option<i64>,
    ) -> AppResult<bool> {
        self.increment_share_downloads_impl(id, max_downloads).await
    }
    async fn update_shares_path_prefix(
        &self,
        owner_id: &str,
        old_prefix: &str,
        new_prefix: &str,
    ) -> AppResult<()> {
        self.update_shares_path_prefix_impl(owner_id, old_prefix, new_prefix)
            .await
    }
    async fn delete_shares_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()> {
        self.delete_shares_under_path_impl(owner_id, target_path)
            .await
    }
    async fn upsert_file_grant(&self, grant: &FileGrant) -> AppResult<FileGrant> {
        self.upsert_file_grant_impl(grant).await
    }
    async fn get_file_grant(&self, id: &str) -> AppResult<Option<FileGrant>> {
        self.get_file_grant_impl(id).await
    }
    async fn list_grants_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<FileGrantWithUsers>> {
        self.list_grants_by_owner_impl(owner_id, file_path_filter)
            .await
    }
    async fn list_grants_for_grantee(
        &self,
        grantee_user_id: &str,
    ) -> AppResult<Vec<FileGrantWithUsers>> {
        self.list_grants_for_grantee_impl(grantee_user_id).await
    }
    async fn delete_file_grant(&self, id: &str) -> AppResult<bool> {
        self.delete_file_grant_impl(id).await
    }
    async fn update_grants_path_prefix(
        &self,
        owner_id: &str,
        old_prefix: &str,
        new_prefix: &str,
    ) -> AppResult<()> {
        self.update_grants_path_prefix_impl(owner_id, old_prefix, new_prefix)
            .await
    }
    async fn delete_grants_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()> {
        self.delete_grants_under_path_impl(owner_id, target_path)
            .await
    }
    async fn list_stars(&self, user_id: &str) -> AppResult<Vec<String>> {
        self.list_stars_impl(user_id).await
    }
    async fn add_star(&self, user_id: &str, file_path: &str, created_at: &str) -> AppResult<()> {
        self.add_star_impl(user_id, file_path, created_at).await
    }
    async fn remove_star(&self, user_id: &str, file_path: &str) -> AppResult<bool> {
        self.remove_star_impl(user_id, file_path).await
    }
    async fn update_stars_path_prefix(
        &self,
        user_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        self.update_stars_path_prefix_impl(user_id, old_path, new_path)
            .await
    }
    async fn delete_stars_under_path(&self, user_id: &str, target_path: &str) -> AppResult<()> {
        self.delete_stars_under_path_impl(user_id, target_path)
            .await
    }
    async fn create_trash_item(&self, item: &TrashItem) -> AppResult<()> {
        self.create_trash_item_impl(item).await
    }
    async fn list_trash_items(&self, user_id: &str) -> AppResult<Vec<TrashItem>> {
        self.list_trash_items_impl(user_id).await
    }
    async fn get_trash_item(&self, id: &str) -> AppResult<Option<TrashItem>> {
        self.get_trash_item_impl(id).await
    }
    async fn delete_trash_item(&self, id: &str, user_id: &str) -> AppResult<bool> {
        self.delete_trash_item_impl(id, user_id).await
    }
    async fn list_expired_trash_items(&self, now_iso: &str) -> AppResult<Vec<TrashItem>> {
        self.list_expired_trash_items_impl(now_iso).await
    }
    async fn current_schema_version(&self) -> AppResult<i64> {
        self.current_schema_version_impl().await
    }
    async fn backup_database(&self, dest_path: &std::path::Path) -> AppResult<()> {
        self.backup_database_impl(dest_path).await
    }
    async fn close(&self) {
        self.pool.close().await;
    }
}
