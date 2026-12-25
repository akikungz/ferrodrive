use std::path::Path;
use std::str::FromStr;

use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

use super::{MetadataRepository, OidcState, Session, Share, UploadSession, User};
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
                preferences_json TEXT NOT NULL DEFAULT '{\"theme\":\"system\",\"viewMode\":\"list\"}',
                created_at TEXT NOT NULL
            );",
            "CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_sessions_expires ON sessions(expires_at);",
            "CREATE TABLE IF NOT EXISTS oidc_states (
                state TEXT PRIMARY KEY,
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
                expires_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE TABLE IF NOT EXISTS shares (
                id TEXT PRIMARY KEY,
                token TEXT NOT NULL UNIQUE,
                owner_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                is_dir INTEGER NOT NULL DEFAULT 0,
                password_hash TEXT,
                expires_at TEXT,
                max_downloads INTEGER,
                download_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE CASCADE
            );",
            "CREATE INDEX IF NOT EXISTS idx_shares_owner ON shares(owner_id);",
            "CREATE INDEX IF NOT EXISTS idx_shares_token ON shares(token);",
        ];

        for stmt in statements {
            sqlx::query(stmt).execute(&self.pool).await?;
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
            preferences_json: row.get("preferences_json"),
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
            password_hash: row.get("password_hash"),
            expires_at: row.get("expires_at"),
            max_downloads: row.get("max_downloads"),
            download_count: row.get("download_count"),
            created_at: row.get("created_at"),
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

    async fn upsert_user(&self, user: &User) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO users (id, subject, username, email, display_name, auth_provider, password_hash, root_folder, preferences_json, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(subject) DO UPDATE SET
               username = excluded.username,
               email = excluded.email,
               display_name = excluded.display_name,
               auth_provider = excluded.auth_provider,
               password_hash = COALESCE(excluded.password_hash, users.password_hash),
               root_folder = excluded.root_folder",
        )
        .bind(&user.id)
        .bind(&user.subject)
        .bind(&user.username)
        .bind(&user.email)
        .bind(&user.display_name)
        .bind(&user.auth_provider)
        .bind(&user.password_hash)
        .bind(&user.root_folder)
        .bind(&user.preferences_json)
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

    async fn create_session(&self, session: &Session) -> AppResult<()> {
        sqlx::query("INSERT INTO sessions (id, user_id, expires_at) VALUES (?, ?, ?)")
            .bind(&session.id)
            .bind(&session.user_id)
            .bind(&session.expires_at)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn get_session(&self, id: &str) -> AppResult<Option<Session>> {
        let row = sqlx::query("SELECT id, user_id, expires_at FROM sessions WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| Session {
            id: r.get("id"),
            user_id: r.get("user_id"),
            expires_at: r.get("expires_at"),
        }))
    }

    async fn delete_session(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn delete_expired_sessions(&self, now_iso: &str) -> AppResult<u64> {
        let res = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now_iso)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn create_oidc_state(&self, oidc_state: &OidcState) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO oidc_states (state, code_verifier, nonce, expires_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&oidc_state.state)
        .bind(&oidc_state.code_verifier)
        .bind(&oidc_state.nonce)
        .bind(&oidc_state.expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn consume_oidc_state(&self, state: &str) -> AppResult<Option<OidcState>> {
        let row = sqlx::query(
            "SELECT state, code_verifier, nonce, expires_at FROM oidc_states WHERE state = ?",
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
            "INSERT INTO upload_sessions (id, user_id, target_dir, relative_path, filename, total_size, total_chunks, received_chunks_json, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&upload.id)
        .bind(&upload.user_id)
        .bind(&upload.target_dir)
        .bind(&upload.relative_path)
        .bind(&upload.filename)
        .bind(upload.total_size)
        .bind(upload.total_chunks)
        .bind(&upload.received_chunks_json)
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
            "INSERT INTO shares (id, token, owner_id, file_path, is_dir, password_hash, expires_at, max_downloads, download_count, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&share.id)
        .bind(&share.token)
        .bind(&share.owner_id)
        .bind(&share.file_path)
        .bind(if share.is_dir { 1i64 } else { 0i64 })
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

    async fn increment_share_downloads(&self, id: &str, max_downloads: Option<i64>) -> AppResult<bool> {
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
}
