use std::collections::HashSet;

use sqlx::Row;

use super::SqliteRepository;
use crate::db::{FileGrant, FileGrantWithUsers, IdentityProviderRecord, Share, TrashItem, User};
use crate::error::{AppError, AppResult};

pub const CURRENT_SCHEMA_VERSION: i64 = 2;

impl SqliteRepository {
    pub(super) async fn table_columns_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        table: &str,
    ) -> AppResult<HashSet<String>> {
        let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
            .fetch_all(&mut **tx)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect())
    }

    pub(super) async fn current_schema_version_impl(&self) -> AppResult<i64> {
        let version: Option<i64> = sqlx::query_scalar("SELECT MAX(version) FROM schema_migrations")
            .fetch_one(&self.pool)
            .await?;
        Ok(version.unwrap_or(0))
    }

    pub(super) async fn migrate(&self) -> AppResult<()> {
        sqlx::query("PRAGMA foreign_keys = ON;")
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL
            );",
        )
        .execute(&self.pool)
        .await?;

        let applied_rows = sqlx::query("SELECT version FROM schema_migrations")
            .fetch_all(&self.pool)
            .await?;
        let applied: HashSet<i64> = applied_rows
            .into_iter()
            .map(|r| r.get::<i64, _>("version"))
            .collect();

        if let Some(&max_applied) = applied.iter().max() {
            if max_applied > CURRENT_SCHEMA_VERSION {
                return Err(AppError::internal(format!(
                    "Database schema version {max_applied} is newer than supported version {CURRENT_SCHEMA_VERSION}. Upgrade Ferrodrive or restore a compatible backup."
                )));
            }
        }

        if !applied.contains(&1) {
            let mut tx = self.pool.begin().await?;
            Self::apply_migration_v1(&mut tx).await?;
            sqlx::query(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?, ?, ?)",
            )
            .bind(1i64)
            .bind("001_baseline_v0_5_schema")
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }

        if !applied.contains(&2) {
            let mut tx = self.pool.begin().await?;
            Self::apply_migration_v2(&mut tx).await?;
            sqlx::query(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?, ?, ?)",
            )
            .bind(2i64)
            .bind("002_v1_indexes")
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }

        Ok(())
    }

    async fn apply_migration_v1(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> AppResult<()> {
        let statements = [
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
            "CREATE TABLE IF NOT EXISTS app_passwords (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                label TEXT NOT NULL,
                token_prefix TEXT NOT NULL UNIQUE,
                password_hash TEXT NOT NULL,
                last_used_at TEXT,
                created_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_app_passwords_user ON app_passwords(user_id);",
        ];

        for stmt in statements {
            sqlx::query(stmt).execute(&mut **tx).await?;
        }

        // Non-destructive column migrations for existing v0.1-v0.5 databases
        let user_cols = Self::table_columns_tx(tx, "users").await?;
        if !user_cols.contains("role") {
            sqlx::query("ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'user'")
                .execute(&mut **tx)
                .await?;
        }
        if !user_cols.contains("disabled") {
            sqlx::query("ALTER TABLE users ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0")
                .execute(&mut **tx)
                .await?;
        }
        if !user_cols.contains("groups_json") {
            sqlx::query("ALTER TABLE users ADD COLUMN groups_json TEXT NOT NULL DEFAULT '[]'")
                .execute(&mut **tx)
                .await?;
        }
        if !user_cols.contains("idp_id") {
            sqlx::query("ALTER TABLE users ADD COLUMN idp_id TEXT")
                .execute(&mut **tx)
                .await?;
        }
        if !user_cols.contains("quota_bytes") {
            sqlx::query("ALTER TABLE users ADD COLUMN quota_bytes INTEGER")
                .execute(&mut **tx)
                .await?;
        }

        // Ensure existing bootstrap local admin keeps admin privileges after migration
        sqlx::query(
            "UPDATE users SET role = 'admin'
             WHERE auth_provider = 'local'
               AND NOT EXISTS (SELECT 1 FROM users WHERE role = 'admin')",
        )
        .execute(&mut **tx)
        .await?;

        let oidc_cols = Self::table_columns_tx(tx, "oidc_states").await?;
        if !oidc_cols.contains("provider_id") {
            sqlx::query(
                "ALTER TABLE oidc_states ADD COLUMN provider_id TEXT NOT NULL DEFAULT 'default'",
            )
            .execute(&mut **tx)
            .await?;
        }

        let upload_cols = Self::table_columns_tx(tx, "upload_sessions").await?;
        if !upload_cols.contains("conflict_policy") {
            sqlx::query(
                "ALTER TABLE upload_sessions ADD COLUMN conflict_policy TEXT NOT NULL DEFAULT 'overwrite'",
            )
            .execute(&mut **tx)
            .await?;
        }

        let share_cols = Self::table_columns_tx(tx, "shares").await?;
        if !share_cols.contains("share_mode") {
            sqlx::query(
                "ALTER TABLE shares ADD COLUMN share_mode TEXT NOT NULL DEFAULT 'download'",
            )
            .execute(&mut **tx)
            .await?;
        }

        let session_cols = Self::table_columns_tx(tx, "sessions").await?;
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
                sqlx::query(ddl).execute(&mut **tx).await?;
            }
        }

        Ok(())
    }

    async fn apply_migration_v2(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> AppResult<()> {
        let statements = [
            "CREATE INDEX IF NOT EXISTS idx_shares_owner_path ON shares(owner_id, file_path);",
            "CREATE INDEX IF NOT EXISTS idx_file_grants_owner_path ON file_grants(owner_id, file_path);",
            "CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);",
        ];
        for stmt in statements {
            sqlx::query(stmt).execute(&mut **tx).await?;
        }
        Ok(())
    }

    pub(super) fn row_to_user(row: sqlx::sqlite::SqliteRow) -> User {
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

    pub(super) fn row_to_share(row: sqlx::sqlite::SqliteRow) -> Share {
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

    pub(super) fn row_to_idp(row: sqlx::sqlite::SqliteRow) -> IdentityProviderRecord {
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

    pub(super) fn row_to_grant(row: sqlx::sqlite::SqliteRow) -> FileGrant {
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

    pub(super) fn row_to_grant_with_users(row: sqlx::sqlite::SqliteRow) -> FileGrantWithUsers {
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

    pub(super) fn row_to_trash_item(row: sqlx::sqlite::SqliteRow) -> TrashItem {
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

    pub(super) async fn backup_database_impl(&self, dest_path: &std::path::Path) -> AppResult<()> {
        let dest_str = dest_path.to_string_lossy().to_string();
        sqlx::query("VACUUM INTO ?")
            .bind(dest_str)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
