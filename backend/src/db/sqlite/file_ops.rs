use sqlx::Row;

use super::SqliteRepository;
use crate::db::{FileGrant, FileGrantWithUsers, Share, TrashItem, UploadSession};
use crate::error::AppResult;

impl SqliteRepository {
    pub(super) async fn create_upload_session_impl(&self, upload: &UploadSession) -> AppResult<()> {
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

    pub(super) async fn get_upload_session_impl(
        &self,
        id: &str,
    ) -> AppResult<Option<UploadSession>> {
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

    pub(super) async fn claim_upload_session_impl(
        &self,
        id: &str,
        expected_user_id: Option<&str>,
        expected_target_dir: Option<&str>,
        exclude_filedrop: bool,
    ) -> AppResult<Option<UploadSession>> {
        let row = sqlx::query(
            "DELETE FROM upload_sessions
             WHERE id = ?
               AND (? IS NULL OR user_id = ?)
               AND (? IS NULL OR target_dir = ?)
               AND (? = 0 OR target_dir NOT LIKE '@filedrop:%')
             RETURNING id, user_id, target_dir, relative_path, filename, total_size, total_chunks, received_chunks_json, conflict_policy, expires_at",
        )
        .bind(id)
        .bind(expected_user_id)
        .bind(expected_user_id)
        .bind(expected_target_dir)
        .bind(expected_target_dir)
        .bind(if exclude_filedrop { 1i64 } else { 0i64 })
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

    pub(super) async fn delete_upload_session_impl(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM upload_sessions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(super) async fn list_expired_uploads_impl(&self, now_iso: &str) -> AppResult<Vec<String>> {
        let rows = sqlx::query("SELECT id FROM upload_sessions WHERE expires_at <= ?")
            .bind(now_iso)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|r| r.get("id")).collect())
    }

    pub(super) async fn create_share_impl(&self, share: &Share) -> AppResult<()> {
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

    pub(super) async fn get_share_by_token_impl(&self, token: &str) -> AppResult<Option<Share>> {
        let row = sqlx::query("SELECT * FROM shares WHERE token = ?")
            .bind(token)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_share))
    }

    pub(super) async fn list_shares_by_owner_impl(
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

    pub(super) async fn delete_share_impl(&self, id: &str, owner_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM shares WHERE id = ? AND owner_id = ?")
            .bind(id)
            .bind(owner_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn increment_share_downloads_impl(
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

    pub(super) async fn update_shares_path_prefix_impl(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        let shares = self.list_shares_by_owner_impl(owner_id, None).await?;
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

    pub(super) async fn delete_shares_under_path_impl(
        &self,
        owner_id: &str,
        target_path: &str,
    ) -> AppResult<()> {
        let shares = self.list_shares_by_owner_impl(owner_id, None).await?;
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

    pub(super) async fn upsert_file_grant_impl(&self, grant: &FileGrant) -> AppResult<FileGrant> {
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

    pub(super) async fn get_file_grant_impl(&self, id: &str) -> AppResult<Option<FileGrant>> {
        let row = sqlx::query("SELECT * FROM file_grants WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_grant))
    }

    pub(super) async fn list_grants_by_owner_impl(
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

    pub(super) async fn list_grants_for_grantee_impl(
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

    pub(super) async fn delete_file_grant_impl(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM file_grants WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn update_grants_path_prefix_impl(
        &self,
        owner_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        let grants = self.list_grants_by_owner_impl(owner_id, None).await?;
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

    pub(super) async fn delete_grants_under_path_impl(
        &self,
        owner_id: &str,
        target_path: &str,
    ) -> AppResult<()> {
        let grants = self.list_grants_by_owner_impl(owner_id, None).await?;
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

    pub(super) async fn list_stars_impl(&self, user_id: &str) -> AppResult<Vec<String>> {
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

    pub(super) async fn add_star_impl(
        &self,
        user_id: &str,
        file_path: &str,
        created_at: &str,
    ) -> AppResult<()> {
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

    pub(super) async fn remove_star_impl(&self, user_id: &str, file_path: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM user_stars WHERE user_id = ? AND file_path = ?")
            .bind(user_id)
            .bind(file_path)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn update_stars_path_prefix_impl(
        &self,
        user_id: &str,
        old_path: &str,
        new_path: &str,
    ) -> AppResult<()> {
        let stars = self.list_stars_impl(user_id).await?;
        let old_trimmed = old_path.trim_end_matches('/');
        let new_trimmed = new_path.trim_end_matches('/');
        let old_prefix = format!("{old_trimmed}/");
        for fp in stars {
            let updated = if fp == old_path {
                Some(new_path.to_string())
            } else if fp.starts_with(&old_prefix) {
                let suffix = &fp[old_trimmed.len()..];
                Some(format!("{new_trimmed}{suffix}"))
            } else {
                None
            };
            if let Some(new_fp) = updated {
                if new_fp == fp {
                    continue;
                }
                let created_at = sqlx::query_scalar::<_, String>(
                    "SELECT created_at FROM user_stars WHERE user_id = ? AND file_path = ?",
                )
                .bind(user_id)
                .bind(&fp)
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
                sqlx::query(
                    "INSERT OR IGNORE INTO user_stars (user_id, file_path, created_at)
                     VALUES (?, ?, ?)",
                )
                .bind(user_id)
                .bind(&new_fp)
                .bind(&created_at)
                .execute(&self.pool)
                .await?;
                sqlx::query("DELETE FROM user_stars WHERE user_id = ? AND file_path = ?")
                    .bind(user_id)
                    .bind(&fp)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub(super) async fn delete_stars_under_path_impl(
        &self,
        user_id: &str,
        target_path: &str,
    ) -> AppResult<()> {
        let stars = self.list_stars_impl(user_id).await?;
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

    pub(super) async fn create_trash_item_impl(&self, item: &TrashItem) -> AppResult<()> {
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

    pub(super) async fn list_trash_items_impl(&self, user_id: &str) -> AppResult<Vec<TrashItem>> {
        let rows =
            sqlx::query("SELECT * FROM trash_items WHERE user_id = ? ORDER BY deleted_at DESC")
                .bind(user_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(Self::row_to_trash_item).collect())
    }

    pub(super) async fn get_trash_item_impl(&self, id: &str) -> AppResult<Option<TrashItem>> {
        let row = sqlx::query("SELECT * FROM trash_items WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Self::row_to_trash_item))
    }

    pub(super) async fn delete_trash_item_impl(&self, id: &str, user_id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM trash_items WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub(super) async fn list_expired_trash_items_impl(
        &self,
        now_iso: &str,
    ) -> AppResult<Vec<TrashItem>> {
        let rows = sqlx::query("SELECT * FROM trash_items WHERE expires_at <= ?")
            .bind(now_iso)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Self::row_to_trash_item).collect())
    }
}
