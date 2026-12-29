use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::auth::user_root_dir;
use crate::config::{Config, RuntimeSettings};
use crate::db::User;
use crate::error::{AppError, AppResult};
use crate::routes::trash::user_trash_dir;
use crate::security::path::disk_space_info;
use crate::state::AppState;

/// Resolves the effective storage quota for a user in bytes:
/// - `Some(0)` -> explicitly unlimited (`None`)
/// - `Some(n > 0)` -> strict `n`-byte cap
/// - `None` (or negative) -> inherit `settings.default_quota_bytes` (`None` if unset or `0`)
pub fn effective_user_quota(user: &User, settings: &RuntimeSettings) -> Option<u64> {
    match user.quota_bytes {
        Some(0) => None,
        Some(n) if n > 0 => Some(n as u64),
        _ => settings.default_quota_bytes.filter(|&n| n > 0),
    }
}

/// Computes total logical bytes under `dir` without following symlinks or counting temp files.
pub fn compute_dir_bytes(dir: &Path) -> u64 {
    if !dir.exists() {
        return 0;
    }
    let mut total: u64 = 0;
    let mut visited: usize = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > 200_000 {
                return total;
            }
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(".ferrodrive-tmp-") {
                continue;
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                stack.push(p);
            }
        }
    }
    total
}

/// Computes `(home_bytes, trash_bytes)` separately for the user.
pub fn compute_user_storage_breakdown(config: &Config, user: &User) -> (u64, u64) {
    let home = user_root_dir(config, user);
    let trash = user_trash_dir(config, user);
    (compute_dir_bytes(&home), compute_dir_bytes(&trash))
}

/// Sums bytes in both the user's Home directory and their Recycle Bin.
pub fn compute_user_used_bytes(config: &Config, user: &User) -> u64 {
    let (home_bytes, trash_bytes) = compute_user_storage_breakdown(config, user);
    home_bytes.saturating_add(trash_bytes)
}

pub async fn compute_user_storage_breakdown_async(config: Arc<Config>, user: User) -> (u64, u64) {
    tokio::task::spawn_blocking(move || compute_user_storage_breakdown(&config, &user))
        .await
        .unwrap_or((0, 0))
}

pub async fn compute_user_used_bytes_async(config: Arc<Config>, user: User) -> u64 {
    let (home_bytes, trash_bytes) = compute_user_storage_breakdown_async(config, user).await;
    home_bytes.saturating_add(trash_bytes)
}

pub async fn storage_info_json(
    state: &AppState,
    user: &User,
    home_root: &Path,
) -> serde_json::Value {
    let (total_bytes, free_bytes) = disk_space_info(home_root);
    let (home_bytes, trash_bytes) =
        compute_user_storage_breakdown_async(state.config.clone(), user.clone()).await;
    let used_bytes = home_bytes.saturating_add(trash_bytes);
    let quota_bytes = {
        let settings = state.runtime_settings.read().await;
        effective_user_quota(user, &settings)
    };
    json!({
        "totalBytes": total_bytes,
        "freeBytes": free_bytes,
        "usedBytes": used_bytes,
        "homeBytes": home_bytes,
        "trashBytes": trash_bytes,
        "quotaBytes": quota_bytes,
    })
}

pub async fn enforce_user_quota(
    state: &AppState,
    owner: &User,
    additional_bytes: u64,
) -> AppResult<()> {
    let limit = {
        let settings = state.runtime_settings.read().await;
        effective_user_quota(owner, &settings)
    };
    let Some(limit) = limit else {
        return Ok(());
    };
    if additional_bytes == 0 {
        return Ok(());
    }
    let used = compute_user_used_bytes_async(state.config.clone(), owner.clone()).await;
    if used.saturating_add(additional_bytes) > limit {
        return Err(AppError::storage_full(format!(
            "Storage quota exceeded ({} used of {} limit)",
            format_human_bytes(used),
            format_human_bytes(limit)
        )));
    }
    Ok(())
}

fn format_human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_user(quota_bytes: Option<i64>) -> User {
        User {
            id: "u1".to_string(),
            subject: "local:u1".to_string(),
            username: "u1".to_string(),
            email: None,
            display_name: "U1".to_string(),
            auth_provider: "local".to_string(),
            password_hash: None,
            root_folder: "u1".to_string(),
            role: "user".to_string(),
            disabled: false,
            groups_json: "[]".to_string(),
            idp_id: None,
            preferences_json: "{}".to_string(),
            quota_bytes,
            created_at: String::new(),
        }
    }

    #[test]
    fn test_effective_user_quota_resolution() {
        let mut settings = RuntimeSettings::default();
        assert_eq!(effective_user_quota(&dummy_user(None), &settings), None);

        settings.default_quota_bytes = Some(1024);
        assert_eq!(
            effective_user_quota(&dummy_user(None), &settings),
            Some(1024)
        );
        assert_eq!(effective_user_quota(&dummy_user(Some(0)), &settings), None);
        assert_eq!(
            effective_user_quota(&dummy_user(Some(500)), &settings),
            Some(500)
        );
    }
}
