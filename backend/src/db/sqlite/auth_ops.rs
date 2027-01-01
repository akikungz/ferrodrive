use std::collections::HashMap;

use sqlx::Row;

use super::SqliteRepository;
use crate::db::{
    AppPasswordRecord, AuditLogEntry, IdentityProviderRecord, OidcState, Session, SessionWithUser,
    User,
};
use crate::error::AppResult;

impl SqliteRepository {
    pub(super) async fn find_user_by_id_impl(&self, id: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    pub(super) async fn find_user_by_subject_impl(&self, subject: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE subject = ?")
            .bind(subject)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    pub(super) async fn find_user_by_root_folder_impl(
        &self,
        folder: &str,
    ) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE root_folder = ? LIMIT 1")
            .bind(folder)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    pub(super) async fn list_users_impl(&self) -> AppResult<Vec<User>> {
        let rows = sqlx::query("SELECT * FROM users ORDER BY created_at ASC")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Self::row_to_user).collect())
    }

    pub(super) async fn search_users_impl(
        &self,
        query: &str,
        exclude_user_id: &str,
    ) -> AppResult<Vec<User>> {
        let pattern = format!("%{}%", query.trim().to_lowercase());
        let rows = sqlx::query(
            "SELECT * FROM users
             WHERE id != ?
               AND disabled = 0
               AND (lower(username) LIKE ? OR lower(display_name) LIKE ? OR lower(COALESCE(email, '')) LIKE ?)
             ORDER BY display_name ASC, username ASC
             LIMIT 25",
        )
        .bind(exclude_user_id)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Self::row_to_user).collect())
    }

    pub(super) async fn upsert_user_impl(&self, user: &User) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO users (id, subject, username, email, display_name, auth_provider, password_hash, root_folder, role, disabled, groups_json, idp_id, preferences_json, quota_bytes, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(subject) DO UPDATE SET
               username = excluded.username,
               email = excluded.email,
               display_name = excluded.display_name,
               auth_provider = excluded.auth_provider,
               password_hash = COALESCE(excluded.password_hash, users.password_hash),
               root_folder = excluded.root_folder,
               role = excluded.role,
               disabled = excluded.disabled,
               groups_json = excluded.groups_json,
               idp_id = excluded.idp_id",
        )
        .bind(&user.id)
        .bind(&user.subject)
        .bind(&user.username)
        .bind(&user.email)
        .bind(&user.display_name)
        .bind(&user.auth_provider)
        .bind(&user.password_hash)
        .bind(&user.root_folder)
        .bind(&user.role)
        .bind(if user.disabled { 1i64 } else { 0i64 })
        .bind(&user.groups_json)
        .bind(&user.idp_id)
        .bind(&user.preferences_json)
        .bind(user.quota_bytes)
        .bind(&user.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn update_user_preferences_impl(
        &self,
        user_id: &str,
        prefs_json: &str,
    ) -> AppResult<()> {
        sqlx::query("UPDATE users SET preferences_json = ? WHERE id = ?")
            .bind(prefs_json)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(super) async fn update_user_admin_fields_impl(
        &self,
        user_id: &str,
        role: &str,
        disabled: bool,
    ) -> AppResult<bool> {
        let res = sqlx::query("UPDATE users SET role = ?, disabled = ? WHERE id = ?")
            .bind(role)
            .bind(if disabled { 1i64 } else { 0i64 })
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn update_user_password_impl(
        &self,
        user_id: &str,
        password_hash: &str,
    ) -> AppResult<bool> {
        let res = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(password_hash)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn update_user_quota_impl(
        &self,
        user_id: &str,
        quota_bytes: Option<i64>,
    ) -> AppResult<bool> {
        let res = sqlx::query("UPDATE users SET quota_bytes = ? WHERE id = ?")
            .bind(quota_bytes)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn delete_user_impl(&self, user_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn get_all_settings_impl(&self) -> AppResult<HashMap<String, String>> {
        let rows = sqlx::query("SELECT key, value FROM app_settings")
            .fetch_all(&self.pool)
            .await?;
        let mut map = HashMap::new();
        for r in rows {
            map.insert(r.get("key"), r.get("value"));
        }
        Ok(map)
    }

    pub(super) async fn set_setting_impl(
        &self,
        key: &str,
        value: &str,
        updated_at: &str,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .bind(updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn list_identity_providers_impl(
        &self,
        enabled_only: bool,
    ) -> AppResult<Vec<IdentityProviderRecord>> {
        let rows = if enabled_only {
            sqlx::query(
                "SELECT * FROM identity_providers WHERE enabled = 1 ORDER BY priority ASC, name ASC",
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query("SELECT * FROM identity_providers ORDER BY priority ASC, name ASC")
                .fetch_all(&self.pool)
                .await?
        };
        Ok(rows.into_iter().map(Self::row_to_idp).collect())
    }

    pub(super) async fn get_identity_provider_impl(
        &self,
        id: &str,
    ) -> AppResult<Option<IdentityProviderRecord>> {
        let row = sqlx::query("SELECT * FROM identity_providers WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_idp))
    }

    pub(super) async fn upsert_identity_provider_impl(
        &self,
        rec: &IdentityProviderRecord,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO identity_providers (id, name, kind, enabled, priority, config_json, secret_enc, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               kind = excluded.kind,
               enabled = excluded.enabled,
               priority = excluded.priority,
               config_json = excluded.config_json,
               secret_enc = excluded.secret_enc,
               updated_at = excluded.updated_at",
        )
        .bind(&rec.id)
        .bind(&rec.name)
        .bind(&rec.kind)
        .bind(if rec.enabled { 1i64 } else { 0i64 })
        .bind(rec.priority)
        .bind(&rec.config_json)
        .bind(&rec.secret_enc)
        .bind(&rec.created_at)
        .bind(&rec.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn delete_identity_provider_impl(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM identity_providers WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn create_session_impl(&self, session: &Session) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO sessions (id, user_id, expires_at, user_agent, ip_address, created_at, last_seen_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&session.id)
        .bind(&session.user_id)
        .bind(&session.expires_at)
        .bind(&session.user_agent)
        .bind(&session.ip_address)
        .bind(&session.created_at)
        .bind(&session.last_seen_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn get_session_impl(&self, id: &str) -> AppResult<Option<Session>> {
        let row = sqlx::query(
            "SELECT id, user_id, expires_at, user_agent, ip_address, created_at, last_seen_at FROM sessions WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| Session {
            id: r.get("id"),
            user_id: r.get("user_id"),
            expires_at: r.get("expires_at"),
            user_agent: r.get("user_agent"),
            ip_address: r.get("ip_address"),
            created_at: r.get("created_at"),
            last_seen_at: r.get("last_seen_at"),
        }))
    }

    pub(super) async fn touch_session_impl(&self, id: &str, last_seen_at: &str) -> AppResult<()> {
        sqlx::query("UPDATE sessions SET last_seen_at = ? WHERE id = ?")
            .bind(last_seen_at)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(super) async fn list_active_sessions_impl(
        &self,
        now_iso: &str,
    ) -> AppResult<Vec<SessionWithUser>> {
        let rows = sqlx::query(
            "SELECT s.id, s.user_id, u.username, u.display_name, u.role,
                    s.ip_address, s.user_agent, s.created_at, s.last_seen_at, s.expires_at
             FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.expires_at > ?
             ORDER BY COALESCE(NULLIF(s.last_seen_at, ''), s.expires_at) DESC",
        )
        .bind(now_iso)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| SessionWithUser {
                id: r.get("id"),
                user_id: r.get("user_id"),
                username: r.get("username"),
                display_name: r.get("display_name"),
                role: r.get("role"),
                ip_address: r.get("ip_address"),
                user_agent: r.get("user_agent"),
                created_at: r.get("created_at"),
                last_seen_at: r.get("last_seen_at"),
                expires_at: r.get("expires_at"),
            })
            .collect())
    }

    pub(super) async fn list_user_active_sessions_impl(
        &self,
        user_id: &str,
        now_iso: &str,
    ) -> AppResult<Vec<Session>> {
        let rows = sqlx::query(
            "SELECT id, user_id, expires_at, user_agent, ip_address, created_at, last_seen_at
             FROM sessions
             WHERE user_id = ? AND expires_at > ?
             ORDER BY COALESCE(NULLIF(last_seen_at, ''), created_at, expires_at) DESC",
        )
        .bind(user_id)
        .bind(now_iso)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| Session {
                id: r.get("id"),
                user_id: r.get("user_id"),
                expires_at: r.get("expires_at"),
                user_agent: r.get("user_agent"),
                ip_address: r.get("ip_address"),
                created_at: r.get("created_at"),
                last_seen_at: r.get("last_seen_at"),
            })
            .collect())
    }

    pub(super) async fn delete_session_impl(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(super) async fn delete_user_sessions_impl(&self, user_id: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub(super) async fn delete_other_user_sessions_impl(
        &self,
        user_id: &str,
        keep_session_id: &str,
    ) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE user_id = ? AND id != ?")
            .bind(user_id)
            .bind(keep_session_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub(super) async fn delete_expired_sessions_impl(&self, now_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub(super) async fn insert_audit_log_impl(&self, entry: &AuditLogEntry) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO audit_logs (id, actor_user_id, actor_username, action, target, detail, ip_address, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&entry.id)
        .bind(&entry.actor_user_id)
        .bind(&entry.actor_username)
        .bind(&entry.action)
        .bind(&entry.target)
        .bind(&entry.detail)
        .bind(&entry.ip_address)
        .bind(&entry.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn list_audit_logs_impl(
        &self,
        limit: usize,
        action_filter: Option<&str>,
        query: Option<&str>,
    ) -> AppResult<Vec<AuditLogEntry>> {
        let safe_limit = limit.clamp(1, 500) as i64;
        let action_pat = action_filter
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty() && s != "all")
            .map(|s| format!("{s}%"));
        let q_pat = query
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

        let rows = sqlx::query(
            "SELECT id, actor_user_id, actor_username, action, target, detail, ip_address, created_at
             FROM audit_logs
             WHERE (? IS NULL OR lower(action) LIKE ?)
               AND (? IS NULL OR lower(actor_username) LIKE ? OR lower(action) LIKE ? OR lower(target) LIKE ? OR lower(detail) LIKE ?)
             ORDER BY created_at DESC
             LIMIT ?",
        )
        .bind(&action_pat)
        .bind(&action_pat)
        .bind(&q_pat)
        .bind(&q_pat)
        .bind(&q_pat)
        .bind(&q_pat)
        .bind(&q_pat)
        .bind(safe_limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| AuditLogEntry {
                id: r.get("id"),
                actor_user_id: r.get("actor_user_id"),
                actor_username: r.get("actor_username"),
                action: r.get("action"),
                target: r.get("target"),
                detail: r.get("detail"),
                ip_address: r.get("ip_address"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub(super) async fn prune_old_audit_logs_impl(&self, cutoff_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM audit_logs WHERE created_at < ?")
            .bind(cutoff_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub(super) async fn create_oidc_state_impl(&self, oidc_state: &OidcState) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO oidc_states (state, provider_id, code_verifier, nonce, expires_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&oidc_state.state)
        .bind(&oidc_state.provider_id)
        .bind(&oidc_state.code_verifier)
        .bind(&oidc_state.nonce)
        .bind(&oidc_state.expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn consume_oidc_state_impl(
        &self,
        state: &str,
    ) -> AppResult<Option<OidcState>> {
        let now_iso = chrono::Utc::now().to_rfc3339();
        let row = sqlx::query(
            "DELETE FROM oidc_states
             WHERE state = ? AND expires_at > ?
             RETURNING state, provider_id, code_verifier, nonce, expires_at",
        )
        .bind(state)
        .bind(&now_iso)
        .fetch_optional(&self.pool)
        .await?;

        if row.is_none() {
            // Opportunistically clean up an expired entry if present
            let _ = sqlx::query("DELETE FROM oidc_states WHERE state = ? AND expires_at <= ?")
                .bind(state)
                .bind(&now_iso)
                .execute(&self.pool)
                .await;
        }

        Ok(row.map(|r| OidcState {
            state: r.get("state"),
            provider_id: r.get("provider_id"),
            code_verifier: r.get("code_verifier"),
            nonce: r.get("nonce"),
            expires_at: r.get("expires_at"),
        }))
    }

    pub(super) async fn delete_expired_oidc_states_impl(&self, now_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM oidc_states WHERE expires_at <= ?")
            .bind(now_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub(super) async fn create_app_password_impl(&self, rec: &AppPasswordRecord) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO app_passwords (id, user_id, label, token_prefix, password_hash, last_used_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&rec.id)
        .bind(&rec.user_id)
        .bind(&rec.label)
        .bind(&rec.token_prefix)
        .bind(&rec.password_hash)
        .bind(&rec.last_used_at)
        .bind(&rec.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(super) async fn list_app_passwords_impl(
        &self,
        user_id: &str,
    ) -> AppResult<Vec<AppPasswordRecord>> {
        let rows = sqlx::query(
            "SELECT id, user_id, label, token_prefix, password_hash, last_used_at, created_at
             FROM app_passwords
             WHERE user_id = ?
             ORDER BY created_at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| AppPasswordRecord {
                id: r.get("id"),
                user_id: r.get("user_id"),
                label: r.get("label"),
                token_prefix: r.get("token_prefix"),
                password_hash: r.get("password_hash"),
                last_used_at: r.get("last_used_at"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub(super) async fn find_app_password_by_prefix_impl(
        &self,
        prefix: &str,
    ) -> AppResult<Option<(AppPasswordRecord, User)>> {
        let row = sqlx::query(
            "SELECT ap.id AS ap_id, ap.user_id AS ap_user_id, ap.label AS ap_label,
                    ap.token_prefix AS ap_token_prefix, ap.password_hash AS ap_password_hash,
                    ap.last_used_at AS ap_last_used_at, ap.created_at AS ap_created_at,
                    u.*
             FROM app_passwords ap
             JOIN users u ON u.id = ap.user_id
             WHERE ap.token_prefix = ?
             LIMIT 1",
        )
        .bind(prefix)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| {
            let rec = AppPasswordRecord {
                id: r.get("ap_id"),
                user_id: r.get("ap_user_id"),
                label: r.get("ap_label"),
                token_prefix: r.get("ap_token_prefix"),
                password_hash: r.get("ap_password_hash"),
                last_used_at: r.get("ap_last_used_at"),
                created_at: r.get("ap_created_at"),
            };
            let user = Self::row_to_user(r);
            (rec, user)
        }))
    }

    pub(super) async fn touch_app_password_impl(
        &self,
        id: &str,
        last_used_at: &str,
    ) -> AppResult<()> {
        sqlx::query("UPDATE app_passwords SET last_used_at = ? WHERE id = ?")
            .bind(last_used_at)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(super) async fn delete_app_password_impl(
        &self,
        id: &str,
        user_id: &str,
    ) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM app_passwords WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn delete_all_user_app_passwords_impl(&self, user_id: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM app_passwords WHERE user_id = ?")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }
}
