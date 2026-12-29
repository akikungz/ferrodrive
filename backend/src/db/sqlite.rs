use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::str::FromStr;

use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

use super::{
    AuditLogEntry, FileGrant, FileGrantWithUsers, IdentityProviderRecord, MetadataRepository,
    OidcState, Session, SessionWithUser, Share, TrashItem, UploadSession, User,
};
use crate::error::AppResult;

pub struct SqliteRepository {
    pool: SqlitePool,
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

    async fn table_columns(&self, table: &str) -> AppResult<HashSet<String>> {
        let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect())
    }

    async fn migrate(&self) -> AppResult<()> {
        let statements = [
            "PRAGMA foreign_keys = ON;",
            "CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                subject TEXT NOT NULL UNIQUE,
                username TEXT NOT NULL,
                email TEXT,
                display_name TEXT NOT NULL,
                auth_provider TEXT NOT NULL,
                password_hash TEXT,
                root_folder TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'user',
                disabled INTEGER NOT NULL DEFAULT 0,
                groups_json TEXT NOT NULL DEFAULT '[]',
                idp_id TEXT,
                preferences_json TEXT NOT NULL DEFAULT '{\"theme\":\"system\",\"viewMode\":\"list\"}',
                quota_bytes INTEGER,
                created_at TEXT NOT NULL
            );",
            "CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                user_agent TEXT NOT NULL DEFAULT '',
                ip_address TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL DEFAULT '',
                last_seen_at TEXT NOT NULL DEFAULT '',
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_sessions_expires ON sessions(expires_at);",
            "CREATE TABLE IF NOT EXISTS audit_logs (
                id TEXT PRIMARY KEY,
                actor_user_id TEXT,
                actor_username TEXT NOT NULL,
                action TEXT NOT NULL,
                target TEXT NOT NULL DEFAULT '',
                detail TEXT NOT NULL DEFAULT '',
                ip_address TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );",
            "CREATE INDEX IF NOT EXISTS idx_audit_logs_created ON audit_logs(created_at DESC);",
            "CREATE INDEX IF NOT EXISTS idx_audit_logs_action ON audit_logs(action);",
            "CREATE TABLE IF NOT EXISTS oidc_states (
                state TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL DEFAULT 'default',
                code_verifier TEXT NOT NULL,
                nonce TEXT NOT NULL,
                expires_at TEXT NOT NULL
            );",
            "CREATE TABLE IF NOT EXISTS upload_sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                target_dir TEXT NOT NULL,
                relative_path TEXT,
                filename TEXT NOT NULL,
                total_size INTEGER NOT NULL,
                total_chunks INTEGER NOT NULL,
                received_chunks_json TEXT NOT NULL DEFAULT '[]',
                conflict_policy TEXT NOT NULL DEFAULT 'overwrite',
                expires_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE TABLE IF NOT EXISTS shares (
                id TEXT PRIMARY KEY,
                token TEXT NOT NULL UNIQUE,
                owner_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                is_dir INTEGER NOT NULL DEFAULT 0,
                share_mode TEXT NOT NULL DEFAULT 'download',
                password_hash TEXT,
                expires_at TEXT,
                max_downloads INTEGER,
                download_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_shares_owner ON shares(owner_id);",
            "CREATE INDEX IF NOT EXISTS idx_shares_token ON shares(token);",
            "CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
            "CREATE TABLE IF NOT EXISTS identity_providers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                priority INTEGER NOT NULL DEFAULT 0,
                config_json TEXT NOT NULL,
                secret_enc TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
            "CREATE TABLE IF NOT EXISTS file_grants (
                id TEXT PRIMARY KEY,
                owner_id TEXT NOT NULL,
                grantee_user_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                is_dir INTEGER NOT NULL DEFAULT 0,
                permission TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(owner_id, grantee_user_id, file_path),
                FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE CASCADE,
                FOREIGN KEY (grantee_user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_file_grants_owner ON file_grants(owner_id);",
            "CREATE INDEX IF NOT EXISTS idx_file_grants_grantee ON file_grants(grantee_user_id);",
            "CREATE TABLE IF NOT EXISTS user_stars (
                user_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (user_id, file_path),
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_user_stars_user ON user_stars(user_id);",
            "CREATE TABLE IF NOT EXISTS trash_items (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                original_path TEXT NOT NULL,
                name TEXT NOT NULL,
                is_dir INTEGER NOT NULL DEFAULT 0,
                size INTEGER NOT NULL DEFAULT 0,
                deleted_at TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_trash_user ON trash_items(user_id);",
            "CREATE INDEX IF NOT EXISTS idx_trash_expires ON trash_items(expires_at);",
        ];

        for stmt in statements {
            sqlx::query(stmt).execute(&self.pool).await?;
        }

        // Non-destructive column migrations for existing databases
        let user_cols = self.table_columns("users").await?;
        if !user_cols.contains("role") {
            sqlx::query("ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'user'")
                .execute(&self.pool)
                .await?;
        }
        if !user_cols.contains("disabled") {
            sqlx::query("ALTER TABLE users ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0")
                .execute(&self.pool)
                .await?;
        }
        if !user_cols.contains("groups_json") {
            sqlx::query("ALTER TABLE users ADD COLUMN groups_json TEXT NOT NULL DEFAULT '[]'")
                .execute(&self.pool)
                .await?;
        }
        if !user_cols.contains("idp_id") {
            sqlx::query("ALTER TABLE users ADD COLUMN idp_id TEXT")
                .execute(&self.pool)
                .await?;
        }
        if !user_cols.contains("quota_bytes") {
            sqlx::query("ALTER TABLE users ADD COLUMN quota_bytes INTEGER")
                .execute(&self.pool)
                .await?;
        }

        // Ensure existing bootstrap local admin keeps admin privileges after migration
        sqlx::query(
            "UPDATE users SET role = 'admin'
             WHERE auth_provider = 'local'
               AND NOT EXISTS (SELECT 1 FROM users WHERE role = 'admin')",
        )
        .execute(&self.pool)
        .await?;

        let oidc_cols = self.table_columns("oidc_states").await?;
        if !oidc_cols.contains("provider_id") {
            sqlx::query(
                "ALTER TABLE oidc_states ADD COLUMN provider_id TEXT NOT NULL DEFAULT 'default'",
            )
            .execute(&self.pool)
            .await?;
        }

        let upload_cols = self.table_columns("upload_sessions").await?;
        if !upload_cols.contains("conflict_policy") {
            sqlx::query(
                "ALTER TABLE upload_sessions ADD COLUMN conflict_policy TEXT NOT NULL DEFAULT 'overwrite'",
            )
            .execute(&self.pool)
            .await?;
        }

        let share_cols = self.table_columns("shares").await?;
        if !share_cols.contains("share_mode") {
            sqlx::query(
                "ALTER TABLE shares ADD COLUMN share_mode TEXT NOT NULL DEFAULT 'download'",
            )
            .execute(&self.pool)
            .await?;
        }

        let session_cols = self.table_columns("sessions").await?;
        for (col, ddl) in [
            (
                "user_agent",
                "ALTER TABLE sessions ADD COLUMN user_agent TEXT NOT NULL DEFAULT ''",
            ),
            (
                "ip_address",
                "ALTER TABLE sessions ADD COLUMN ip_address TEXT NOT NULL DEFAULT ''",
            ),
            (
                "created_at",
                "ALTER TABLE sessions ADD COLUMN created_at TEXT NOT NULL DEFAULT ''",
            ),
            (
                "last_seen_at",
                "ALTER TABLE sessions ADD COLUMN last_seen_at TEXT NOT NULL DEFAULT ''",
            ),
        ] {
            if !session_cols.contains(col) {
                sqlx::query(ddl).execute(&self.pool).await?;
            }
        }

        Ok(())
    }

    fn row_to_user(row: sqlx::sqlite::SqliteRow) -> User {
        User {
            id: row.get("id"),
            subject: row.get("subject"),
            username: row.get("username"),
            email: row.get("email"),
            display_name: row.get("display_name"),
            auth_provider: row.get("auth_provider"),
            password_hash: row.get("password_hash"),
            root_folder: row.get("root_folder"),
            role: row.get("role"),
            disabled: row.get::<i64, _>("disabled") != 0,
            groups_json: row.get("groups_json"),
            idp_id: row.get("idp_id"),
            preferences_json: row.get("preferences_json"),
            quota_bytes: row.get("quota_bytes"),
            created_at: row.get("created_at"),
        }
    }

    fn row_to_share(row: sqlx::sqlite::SqliteRow) -> Share {
        Share {
            id: row.get("id"),
            token: row.get("token"),
            owner_id: row.get("owner_id"),
            file_path: row.get("file_path"),
            is_dir: row.get::<i64, _>("is_dir") != 0,
            share_mode: row.get("share_mode"),
            password_hash: row.get("password_hash"),
            expires_at: row.get("expires_at"),
            max_downloads: row.get("max_downloads"),
            download_count: row.get("download_count"),
            created_at: row.get("created_at"),
        }
    }

    fn row_to_idp(row: sqlx::sqlite::SqliteRow) -> IdentityProviderRecord {
        IdentityProviderRecord {
            id: row.get("id"),
            name: row.get("name"),
            kind: row.get("kind"),
            enabled: row.get::<i64, _>("enabled") != 0,
            priority: row.get("priority"),
            config_json: row.get("config_json"),
            secret_enc: row.get("secret_enc"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        }
    }

    fn row_to_grant(row: sqlx::sqlite::SqliteRow) -> FileGrant {
        FileGrant {
            id: row.get("id"),
            owner_id: row.get("owner_id"),
            grantee_user_id: row.get("grantee_user_id"),
            file_path: row.get("file_path"),
            is_dir: row.get::<i64, _>("is_dir") != 0,
            permission: row.get("permission"),
            created_at: row.get("created_at"),
        }
    }

    fn row_to_grant_with_users(row: sqlx::sqlite::SqliteRow) -> FileGrantWithUsers {
        FileGrantWithUsers {
            grant: FileGrant {
                id: row.get("id"),
                owner_id: row.get("owner_id"),
                grantee_user_id: row.get("grantee_user_id"),
                file_path: row.get("file_path"),
                is_dir: row.get::<i64, _>("is_dir") != 0,
                permission: row.get("permission"),
                created_at: row.get("created_at"),
            },
            owner_username: row.get("owner_username"),
            owner_display_name: row.get("owner_display_name"),
            grantee_username: row.get("grantee_username"),
            grantee_display_name: row.get("grantee_display_name"),
            grantee_email: row.get("grantee_email"),
        }
    }

    fn row_to_trash_item(row: sqlx::sqlite::SqliteRow) -> TrashItem {
        TrashItem {
            id: row.get("id"),
            user_id: row.get("user_id"),
            original_path: row.get("original_path"),
            name: row.get("name"),
            is_dir: row.get::<i64, _>("is_dir") != 0,
            size: row.get("size"),
            deleted_at: row.get("deleted_at"),
            expires_at: row.get("expires_at"),
        }
    }
}

#[async_trait]
impl MetadataRepository for SqliteRepository {
    async fn find_user_by_id(&self, id: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    async fn find_user_by_subject(&self, subject: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE subject = ?")
            .bind(subject)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    async fn find_user_by_root_folder(&self, folder: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE root_folder = ? LIMIT 1")
            .bind(folder)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_user))
    }

    async fn list_users(&self) -> AppResult<Vec<User>> {
        let rows = sqlx::query("SELECT * FROM users ORDER BY created_at ASC")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Self::row_to_user).collect())
    }

    async fn search_users(&self, query: &str, exclude_user_id: &str) -> AppResult<Vec<User>> {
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

    async fn upsert_user(&self, user: &User) -> AppResult<()> {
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

    async fn update_user_preferences(&self, user_id: &str, prefs_json: &str) -> AppResult<()> {
        sqlx::query("UPDATE users SET preferences_json = ? WHERE id = ?")
            .bind(prefs_json)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn update_user_admin_fields(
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

    async fn update_user_password(&self, user_id: &str, password_hash: &str) -> AppResult<bool> {
        let res = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(password_hash)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn update_user_quota(&self, user_id: &str, quota_bytes: Option<i64>) -> AppResult<bool> {
        let res = sqlx::query("UPDATE users SET quota_bytes = ? WHERE id = ?")
            .bind(quota_bytes)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn delete_user(&self, user_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn get_all_settings(&self) -> AppResult<HashMap<String, String>> {
        let rows = sqlx::query("SELECT key, value FROM app_settings")
            .fetch_all(&self.pool)
            .await?;
        let mut map = HashMap::new();
        for r in rows {
            map.insert(r.get("key"), r.get("value"));
        }
        Ok(map)
    }

    async fn set_setting(&self, key: &str, value: &str, updated_at: &str) -> AppResult<()> {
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

    async fn list_identity_providers(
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

    async fn get_identity_provider(&self, id: &str) -> AppResult<Option<IdentityProviderRecord>> {
        let row = sqlx::query("SELECT * FROM identity_providers WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_idp))
    }

    async fn upsert_identity_provider(&self, rec: &IdentityProviderRecord) -> AppResult<()> {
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

    async fn delete_identity_provider(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM identity_providers WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn create_session(&self, session: &Session) -> AppResult<()> {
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

    async fn get_session(&self, id: &str) -> AppResult<Option<Session>> {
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

    async fn touch_session(&self, id: &str, last_seen_at: &str) -> AppResult<()> {
        sqlx::query("UPDATE sessions SET last_seen_at = ? WHERE id = ?")
            .bind(last_seen_at)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn list_active_sessions(&self, now_iso: &str) -> AppResult<Vec<SessionWithUser>> {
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

    async fn delete_session(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn delete_user_sessions(&self, user_id: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn delete_expired_sessions(&self, now_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn insert_audit_log(&self, entry: &AuditLogEntry) -> AppResult<()> {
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

    async fn list_audit_logs(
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

    async fn prune_old_audit_logs(&self, cutoff_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM audit_logs WHERE created_at < ?")
            .bind(cutoff_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn create_oidc_state(&self, oidc_state: &OidcState) -> AppResult<()> {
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

    async fn consume_oidc_state(&self, state: &str) -> AppResult<Option<OidcState>> {
        let row = sqlx::query(
            "SELECT state, provider_id, code_verifier, nonce, expires_at FROM oidc_states WHERE state = ?",
        )
        .bind(state)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(r) = row {
            sqlx::query("DELETE FROM oidc_states WHERE state = ?")
                .bind(state)
                .execute(&self.pool)
                .await?;
            Ok(Some(OidcState {
                state: r.get("state"),
                provider_id: r.get("provider_id"),
                code_verifier: r.get("code_verifier"),
                nonce: r.get("nonce"),
                expires_at: r.get("expires_at"),
            }))
        } else {
            Ok(None)
        }
    }

    async fn delete_expired_oidc_states(&self, now_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM oidc_states WHERE expires_at <= ?")
            .bind(now_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn create_upload_session(&self, upload: &UploadSession) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO upload_sessions (id, user_id, target_dir, relative_path, filename, total_size, total_chunks, received_chunks_json, conflict_policy, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&upload.id)
        .bind(&upload.user_id)
        .bind(&upload.target_dir)
        .bind(&upload.relative_path)
        .bind(&upload.filename)
        .bind(upload.total_size)
        .bind(upload.total_chunks)
        .bind(&upload.received_chunks_json)
        .bind(&upload.conflict_policy)
        .bind(&upload.expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_upload_session(&self, id: &str) -> AppResult<Option<UploadSession>> {
        let row = sqlx::query("SELECT * FROM upload_sessions WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| UploadSession {
            id: r.get("id"),
            user_id: r.get("user_id"),
            target_dir: r.get("target_dir"),
            relative_path: r.get("relative_path"),
            filename: r.get("filename"),
            total_size: r.get("total_size"),
            total_chunks: r.get("total_chunks"),
            received_chunks_json: r.get("received_chunks_json"),
            conflict_policy: r.get("conflict_policy"),
            expires_at: r.get("expires_at"),
        }))
    }

    async fn update_upload_chunks(&self, id: &str, received_chunks_json: &str) -> AppResult<()> {
        sqlx::query("UPDATE upload_sessions SET received_chunks_json = ? WHERE id = ?")
            .bind(received_chunks_json)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn delete_upload_session(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM upload_sessions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn list_expired_uploads(&self, now_iso: &str) -> AppResult<Vec<String>> {
        let rows = sqlx::query("SELECT id FROM upload_sessions WHERE expires_at <= ?")
            .bind(now_iso)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|r| r.get("id")).collect())
    }

    async fn create_share(&self, share: &Share) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO shares (id, token, owner_id, file_path, is_dir, share_mode, password_hash, expires_at, max_downloads, download_count, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&share.id)
        .bind(&share.token)
        .bind(&share.owner_id)
        .bind(&share.file_path)
        .bind(if share.is_dir { 1i64 } else { 0i64 })
        .bind(&share.share_mode)
        .bind(&share.password_hash)
        .bind(&share.expires_at)
        .bind(share.max_downloads)
        .bind(share.download_count)
        .bind(&share.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_share_by_token(&self, token: &str) -> AppResult<Option<Share>> {
        let row = sqlx::query("SELECT * FROM shares WHERE token = ?")
            .bind(token)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_share))
    }

    async fn list_shares_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<Share>> {
        let rows = match file_path_filter {
            Some(path) => {
                sqlx::query(
                    "SELECT * FROM shares WHERE owner_id = ? AND file_path = ? ORDER BY created_at DESC",
                )
                .bind(owner_id)
                .bind(path)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query("SELECT * FROM shares WHERE owner_id = ? ORDER BY created_at DESC")
                    .bind(owner_id)
                    .fetch_all(&self.pool)
                    .await?
            }
        };
        Ok(rows.into_iter().map(Self::row_to_share).collect())
    }

    async fn delete_share(&self, id: &str, owner_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM shares WHERE id = ? AND owner_id = ?")
            .bind(id)
            .bind(owner_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn increment_share_downloads(
        &self,
        id: &str,
        max_downloads: Option<i64>,
    ) -> AppResult<bool> {
        let res = match max_downloads {
            Some(max) => {
                sqlx::query(
                    "UPDATE shares SET download_count = download_count + 1 WHERE id = ? AND download_count < ?",
                )
                .bind(id)
                .bind(max)
                .execute(&self.pool)
                .await?
            }
            None => {
                sqlx::query("UPDATE shares SET download_count = download_count + 1 WHERE id = ?")
                    .bind(id)
                    .execute(&self.pool)
                    .await?
            }
        };
        Ok(res.rows_affected() > 0)
    }

    async fn update_shares_path_prefix(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        let shares = self.list_shares_by_owner(owner_id, None).await?;
        let old_prefix = format!("{}/", old_path.trim_end_matches('/'));
        for share in shares {
            let updated = if share.file_path == old_path {
                Some(new_path.to_string())
            } else if share.file_path.starts_with(&old_prefix) {
                let suffix = &share.file_path[old_path.trim_end_matches('/').len()..];
                Some(format!("{}{suffix}", new_path.trim_end_matches('/')))
            } else {
                None
            };
            if let Some(new_fp) = updated {
                sqlx::query("UPDATE shares SET file_path = ? WHERE id = ?")
                    .bind(new_fp)
                    .bind(&share.id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn delete_shares_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()> {
        let shares = self.list_shares_by_owner(owner_id, None).await?;
        let prefix = format!("{}/", target_path.trim_end_matches('/'));
        for share in shares {
            if share.file_path == target_path || share.file_path.starts_with(&prefix) {
                sqlx::query("DELETE FROM shares WHERE id = ?")
                    .bind(&share.id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn upsert_file_grant(&self, grant: &FileGrant) -> AppResult<FileGrant> {
        sqlx::query(
            "INSERT INTO file_grants (id, owner_id, grantee_user_id, file_path, is_dir, permission, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(owner_id, grantee_user_id, file_path) DO UPDATE SET
               is_dir = excluded.is_dir,
               permission = excluded.permission",
        )
        .bind(&grant.id)
        .bind(&grant.owner_id)
        .bind(&grant.grantee_user_id)
        .bind(&grant.file_path)
        .bind(if grant.is_dir { 1i64 } else { 0i64 })
        .bind(&grant.permission)
        .bind(&grant.created_at)
        .execute(&self.pool)
        .await?;

        let row = sqlx::query(
            "SELECT * FROM file_grants WHERE owner_id = ? AND grantee_user_id = ? AND file_path = ?",
        )
        .bind(&grant.owner_id)
        .bind(&grant.grantee_user_id)
        .bind(&grant.file_path)
        .fetch_one(&self.pool)
        .await?;
        Ok(Self::row_to_grant(row))
    }

    async fn get_file_grant(&self, id: &str) -> AppResult<Option<FileGrant>> {
        let row = sqlx::query("SELECT * FROM file_grants WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_grant))
    }

    async fn list_grants_by_owner(
        &self,
        owner_id: &str,
        file_path_filter: Option<&str>,
    ) -> AppResult<Vec<FileGrantWithUsers>> {
        let rows = match file_path_filter {
            Some(path) => {
                sqlx::query(
                    "SELECT g.*,
                            o.username AS owner_username, o.display_name AS owner_display_name,
                            u.username AS grantee_username, u.display_name AS grantee_display_name, u.email AS grantee_email
                     FROM file_grants g
                     JOIN users o ON o.id = g.owner_id
                     JOIN users u ON u.id = g.grantee_user_id
                     WHERE g.owner_id = ? AND g.file_path = ?
                     ORDER BY g.created_at DESC",
                )
                .bind(owner_id)
                .bind(path)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query(
                    "SELECT g.*,
                            o.username AS owner_username, o.display_name AS owner_display_name,
                            u.username AS grantee_username, u.display_name AS grantee_display_name, u.email AS grantee_email
                     FROM file_grants g
                     JOIN users o ON o.id = g.owner_id
                     JOIN users u ON u.id = g.grantee_user_id
                     WHERE g.owner_id = ?
                     ORDER BY g.created_at DESC",
                )
                .bind(owner_id)
                .fetch_all(&self.pool)
                .await?
            }
        };
        Ok(rows
            .into_iter()
            .map(Self::row_to_grant_with_users)
            .collect())
    }

    async fn list_grants_for_grantee(
        &self,
        grantee_user_id: &str,
    ) -> AppResult<Vec<FileGrantWithUsers>> {
        let rows = sqlx::query(
            "SELECT g.*,
                    o.username AS owner_username, o.display_name AS owner_display_name,
                    u.username AS grantee_username, u.display_name AS grantee_display_name, u.email AS grantee_email
             FROM file_grants g
             JOIN users o ON o.id = g.owner_id
             JOIN users u ON u.id = g.grantee_user_id
             WHERE g.grantee_user_id = ? AND o.disabled = 0
             ORDER BY g.created_at DESC",
        )
        .bind(grantee_user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(Self::row_to_grant_with_users)
            .collect())
    }

    async fn delete_file_grant(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM file_grants WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn update_grants_path_prefix(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        let grants = self.list_grants_by_owner(owner_id, None).await?;
        let old_prefix = format!("{}/", old_path.trim_end_matches('/'));
        for item in grants {
            let g = item.grant;
            let updated = if g.file_path == old_path {
                Some(new_path.to_string())
            } else if g.file_path.starts_with(&old_prefix) {
                let suffix = &g.file_path[old_path.trim_end_matches('/').len()..];
                Some(format!("{}{suffix}", new_path.trim_end_matches('/')))
            } else {
                None
            };
            if let Some(new_fp) = updated {
                sqlx::query("UPDATE file_grants SET file_path = ? WHERE id = ?")
                    .bind(new_fp)
                    .bind(&g.id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn delete_grants_under_path(&self, owner_id: &str, target_path: &str) -> AppResult<()> {
        let grants = self.list_grants_by_owner(owner_id, None).await?;
        let prefix = format!("{}/", target_path.trim_end_matches('/'));
        for item in grants {
            let g = item.grant;
            if g.file_path == target_path || g.file_path.starts_with(&prefix) {
                sqlx::query("DELETE FROM file_grants WHERE id = ?")
                    .bind(&g.id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn list_stars(&self, user_id: &str) -> AppResult<Vec<String>> {
        let rows = sqlx::query(
            "SELECT file_path FROM user_stars WHERE user_id = ? ORDER BY created_at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| r.get::<String, _>("file_path"))
            .collect())
    }

    async fn add_star(&self, user_id: &str, file_path: &str, created_at: &str) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO user_stars (user_id, file_path, created_at)
             VALUES (?, ?, ?)
             ON CONFLICT(user_id, file_path) DO NOTHING",
        )
        .bind(user_id)
        .bind(file_path)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn remove_star(&self, user_id: &str, file_path: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM user_stars WHERE user_id = ? AND file_path = ?")
            .bind(user_id)
            .bind(file_path)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn delete_stars_under_path(&self, user_id: &str, target_path: &str) -> AppResult<()> {
        let stars = self.list_stars(user_id).await?;
        let prefix = format!("{}/", target_path.trim_end_matches('/'));
        for fp in stars {
            if fp == target_path || fp.starts_with(&prefix) {
                sqlx::query("DELETE FROM user_stars WHERE user_id = ? AND file_path = ?")
                    .bind(user_id)
                    .bind(&fp)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn create_trash_item(&self, item: &TrashItem) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO trash_items (id, user_id, original_path, name, is_dir, size, deleted_at, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&item.id)
        .bind(&item.user_id)
        .bind(&item.original_path)
        .bind(&item.name)
        .bind(if item.is_dir { 1i64 } else { 0i64 })
        .bind(item.size)
        .bind(&item.deleted_at)
        .bind(&item.expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn list_trash_items(&self, user_id: &str) -> AppResult<Vec<TrashItem>> {
        let rows =
            sqlx::query("SELECT * FROM trash_items WHERE user_id = ? ORDER BY deleted_at DESC")
                .bind(user_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(Self::row_to_trash_item).collect())
    }

    async fn get_trash_item(&self, id: &str) -> AppResult<Option<TrashItem>> {
        let row = sqlx::query("SELECT * FROM trash_items WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_trash_item))
    }

    async fn delete_trash_item(&self, id: &str, user_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM trash_items WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_expired_trash_items(&self, now_iso: &str) -> AppResult<Vec<TrashItem>> {
        let rows = sqlx::query("SELECT * FROM trash_items WHERE expires_at <= ?")
            .bind(now_iso)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Self::row_to_trash_item).collect())
    }
}
