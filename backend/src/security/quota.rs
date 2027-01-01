use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::auth::user_root_dir;
use crate::config::{Config, RuntimeSettings};
use crate::db::User;
use crate::error::{AppError, AppResult};
use crate::routes::trash::user_trash_dir;
use crate::security::path::disk_space_info;
use crate::state::AppState;

const QUOTA_CACHE_TTL: Duration = Duration::from_secs(60);
const QUOTA_CACHE_MAX_ENTRIES: usize = 2_048;

#[derive(Clone, Copy)]
struct CachedQuotaEntry {
    home_bytes: u64,
    trash_bytes: u64,
    cached_at: Instant,
}

#[derive(Default)]
struct QuotaCacheInner {
    entries: HashMap<String, CachedQuotaEntry>,
    generations: HashMap<String, u64>,
}

#[derive(Clone, Default)]
pub struct QuotaCache {
    inner: Arc<Mutex<QuotaCacheInner>>,
    user_locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

impl QuotaCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Acquires a per-user async mutex to serialize quota-checked mutations.
    pub async fn lock_user(&self, user_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let mutex = {
            let mut locks = self.user_locks.lock().unwrap_or_else(|e| e.into_inner());
            locks
                .entry(user_id.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone()
        };
        mutex.lock_owned().await
    }

    pub fn current_generation(&self, user_id: &str) -> u64 {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.generations.get(user_id).copied().unwrap_or(0)
    }

    pub fn get(&self, user_id: &str) -> Option<(u64, u64)> {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = inner.entries.get(user_id) {
            if now.duration_since(entry.cached_at) < QUOTA_CACHE_TTL {
                return Some((entry.home_bytes, entry.trash_bytes));
            }
            inner.entries.remove(user_id);
        }
        None
    }

    pub fn insert(&self, user_id: &str, home_bytes: u64, trash_bytes: u64) {
        let gen = self.current_generation(user_id);
        self.insert_if_gen(user_id, gen, home_bytes, trash_bytes);
    }

    pub fn insert_if_gen(
        &self,
        user_id: &str,
        expected_gen: u64,
        home_bytes: u64,
        trash_bytes: u64,
    ) {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let current_gen = inner.generations.get(user_id).copied().unwrap_or(0);
        if current_gen != expected_gen {
            return;
        }
        if inner.entries.len() >= QUOTA_CACHE_MAX_ENTRIES {
            inner
                .entries
                .retain(|_, v| now.duration_since(v.cached_at) < QUOTA_CACHE_TTL);
            if inner.entries.len() >= QUOTA_CACHE_MAX_ENTRIES {
                if let Some(oldest) = inner
                    .entries
                    .iter()
                    .min_by_key(|(_, v)| v.cached_at)
                    .map(|(k, _)| k.clone())
                {
                    inner.entries.remove(&oldest);
                }
            }
        }
        inner.entries.insert(
            user_id.to_string(),
            CachedQuotaEntry {
                home_bytes,
                trash_bytes,
                cached_at: now,
            },
        );
    }

    pub fn invalidate_user(&self, user_id: &str) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.entries.remove(user_id);
        let gen = inner.generations.entry(user_id.to_string()).or_insert(0);
        *gen = gen.wrapping_add(1);
    }

    pub fn cleanup(&self) {
        let now = Instant::now();
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner
                .entries
                .retain(|_, v| now.duration_since(v.cached_at) < QUOTA_CACHE_TTL);
            let live_keys: std::collections::HashSet<String> =
                inner.entries.keys().cloned().collect();
            if inner.generations.len() > QUOTA_CACHE_MAX_ENTRIES * 2 {
                inner.generations.retain(|k, _| live_keys.contains(k));
            }
        }
        let mut locks = self.user_locks.lock().unwrap_or_else(|e| e.into_inner());
        locks.retain(|_, v| Arc::strong_count(v) > 1);
    }
}

pub async fn get_or_compute_user_breakdown(state: &AppState, user: &User) -> (u64, u64) {
    if let Some(cached) = state.quota_cache.get(&user.id) {
        return cached;
    }
    let gen = state.quota_cache.current_generation(&user.id);
    let breakdown = compute_user_storage_breakdown_async(state.config.clone(), user.clone()).await;
    state
        .quota_cache
        .insert_if_gen(&user.id, gen, breakdown.0, breakdown.1);
    breakdown
}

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
            let name_s = name.to_string_lossy();
            if name_s.starts_with(".ferrodrive-tmp-") || name_s.starts_with(".ferrodrive-dav-") {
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

pub async fn compute_user_storage_breakdown_async(config: Arc<Config>, user: User) -> (u64, u64) {
    tokio::task::spawn_blocking(move || compute_user_storage_breakdown(&config, &user))
        .await
        .unwrap_or((0, 0))
}

pub async fn storage_info_json(
    state: &AppState,
    user: &User,
    home_root: &Path,
) -> serde_json::Value {
    let (total_bytes, free_bytes) = disk_space_info(home_root);
    let (home_bytes, trash_bytes) = get_or_compute_user_breakdown(state, user).await;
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
    let (home_bytes, trash_bytes) = get_or_compute_user_breakdown(state, owner).await;
    let used = home_bytes.saturating_add(trash_bytes);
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

    #[test]
    fn test_quota_cache_insert_get_invalidate() {
        let cache = QuotaCache::new();
        assert_eq!(cache.get("u1"), None);
        cache.insert("u1", 1024, 256);
        assert_eq!(cache.get("u1"), Some((1024, 256)));
        let stale_gen = cache.current_generation("u1");
        cache.invalidate_user("u1");
        assert_eq!(cache.get("u1"), None);
        // Stale fill must be ignored after invalidation
        cache.insert_if_gen("u1", stale_gen, 9999, 0);
        assert_eq!(cache.get("u1"), None);
    }
}
