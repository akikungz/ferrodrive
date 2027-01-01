pub mod ldap;
pub mod oidc;

use std::sync::{Arc, OnceLock};

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use axum::http::{header, HeaderMap};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::config::Config;
use crate::db::{MetadataRepository, User};
use crate::error::{AppError, AppResult};
use crate::security::path::{ensure_root_canon, sanitize_dir_segment};
use crate::state::AppState;

pub const SESSION_COOKIE_NAME: &str = "ferrodrive_session";

/// Unified identity emitted by every authentication provider (Local, OIDC, LDAP/AD).
#[derive(Debug, Clone)]
pub struct ExternalIdentity {
    pub provider_id: String,
    pub provider_kind: String, // "local" | "oidc" | "ldap"
    pub subject: String,
    pub username: String,
    pub display_name: String,
    pub email: Option<String>,
    pub groups: Vec<String>,
    pub is_admin: bool,
}

/// Checks if any of the user's groups matches `required` (full DN/value OR extracted `CN=...` RDN).
pub fn group_matches(user_groups: &[String], required: &str) -> bool {
    let req = required.trim().to_lowercase();
    if req.is_empty() {
        return true;
    }
    for g in user_groups {
        let g_trimmed = g.trim();
        let g_lower = g_trimmed.to_lowercase();
        if g_lower == req {
            return true;
        }
        // Extract CN=... from DN like "CN=Ferrodrive-Admins,OU=Groups,DC=example,DC=com"
        for part in g_trimmed.split(',') {
            let p = part.trim();
            if p.get(..3)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cn="))
                && p.get(3..)
                    .is_some_and(|rest| rest.trim().eq_ignore_ascii_case(&req))
            {
                return true;
            }
        }
    }
    false
}

async fn is_root_folder_free(
    config: &Config,
    db: &Arc<dyn MetadataRepository>,
    candidate: &str,
) -> AppResult<bool> {
    if db.find_user_by_root_folder(candidate).await?.is_some() {
        return Ok(false);
    }
    let path = config.data_dir.join("users").join(candidate);
    Ok(std::fs::symlink_metadata(&path).is_err())
}

/// Allocates a root folder name that does not collide with either an existing DB user
/// or an orphaned directory/symlink on disk under `<data_dir>/users/`.
pub async fn allocate_unique_root_folder(
    config: &Config,
    db: &Arc<dyn MetadataRepository>,
    preferred_base: &str,
    prefix_hint: Option<&str>,
) -> AppResult<String> {
    let base = sanitize_dir_segment(preferred_base);
    if is_root_folder_free(config, db, &base).await? {
        return Ok(base);
    }

    if let Some(prefix) = prefix_hint {
        let p = prefix.trim();
        if !p.is_empty() {
            let hinted = sanitize_dir_segment(&format!("{p}_{preferred_base}"));
            if is_root_folder_free(config, db, &hinted).await? {
                return Ok(hinted);
            }
        }
    }

    for _ in 0..64 {
        let candidate =
            sanitize_dir_segment(&format!("{}_{}", base, &Uuid::new_v4().to_string()[..8]));
        if is_root_folder_free(config, db, &candidate).await? {
            return Ok(candidate);
        }
    }

    Err(AppError::internal(
        "Unable to allocate unique user root folder",
    ))
}

/// Provisions or updates an external user (JIT) and ensures their Linux-style Home directory exists.
pub async fn provision_authenticated_user(
    state: &AppState,
    identity: ExternalIdentity,
) -> AppResult<User> {
    let existing = state.db.find_user_by_subject(&identity.subject).await?;
    if let Some(ref u) = existing {
        if u.disabled {
            return Err(AppError::forbidden("This account has been disabled"));
        }
    }

    let root_folder = if let Some(ref u) = existing {
        u.root_folder.clone()
    } else {
        allocate_unique_root_folder(
            &state.config,
            &state.db,
            &identity.username,
            Some(&identity.provider_id),
        )
        .await?
    };

    // Preserve existing admin role if manually promoted in UI, or promote if IdP admin group matched
    let role = if identity.is_admin || existing.as_ref().map(|u| u.is_admin()).unwrap_or(false) {
        "admin".to_string()
    } else {
        "user".to_string()
    };

    let groups_json = serde_json::to_string(&identity.groups).unwrap_or_else(|_| "[]".to_string());

    let user = User {
        id: existing
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        subject: identity.subject,
        username: identity.username,
        email: identity.email,
        display_name: identity.display_name,
        auth_provider: identity.provider_kind,
        password_hash: existing.as_ref().and_then(|u| u.password_hash.clone()),
        root_folder,
        role,
        disabled: false,
        groups_json,
        idp_id: Some(identity.provider_id),
        preferences_json: existing
            .as_ref()
            .map(|u| u.preferences_json.clone())
            .unwrap_or_else(|| r#"{"theme":"system","viewMode":"list"}"#.to_string()),
        quota_bytes: existing.as_ref().and_then(|u| u.quota_bytes),
        created_at: existing
            .as_ref()
            .map(|u| u.created_at.clone())
            .unwrap_or_else(|| Utc::now().to_rfc3339()),
    };

    state.db.upsert_user(&user).await?;
    let root = user_root_dir(&state.config, &user);
    ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    Ok(user)
}

/// Hashes a password with Argon2id (PHC string format).
pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::internal(format!("Password hashing error: {e}")))?
        .to_string();
    Ok(hash)
}

/// Offloads Argon2id hashing onto Tokio's blocking thread pool.
pub async fn hash_password_async(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| AppError::internal(format!("Password hashing task failed: {e}")))?
}

/// Verifies a password against an Argon2id PHC hash (`$argon2...`).
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    if !stored_hash.starts_with("$argon2") {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Offloads Argon2id verification onto Tokio's blocking thread pool.
pub async fn verify_password_async(password: String, stored_hash: String) -> bool {
    tokio::task::spawn_blocking(move || verify_password(&password, &stored_hash))
        .await
        .unwrap_or(false)
}

fn dummy_argon2_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        let mut bytes = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let secret = URL_SAFE_NO_PAD.encode(bytes);
        hash_password(&secret).unwrap_or_default()
    })
}

/// Performs a dummy Argon2id verification to reduce timing differences on missing users.
pub async fn dummy_verify_async(password: String) {
    let dummy = dummy_argon2_hash().to_string();
    if !dummy.is_empty() {
        let _ = verify_password_async(password, dummy).await;
    }
}

/// Generates a cryptographically random opaque session token for the browser cookie.
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Computes the SHA-256 hex digest of a raw session token for storage in SQLite (`sessions.id`).
pub fn hash_session_token(raw_token: &str) -> String {
    let digest = Sha256::digest(raw_token.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Extracts a specific cookie value from all `Cookie` request headers (supports HTTP/2 split headers).
pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(raw) = val.to_str() else { continue };
        for part in raw.split(';') {
            let mut kv = part.trim().splitn(2, '=');
            let Some(k) = kv.next().map(str::trim) else {
                continue;
            };
            let Some(v) = kv.next().map(str::trim) else {
                continue;
            };
            if k == name {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Builds a `Set-Cookie` header string with `HttpOnly; SameSite=Lax` and optional `Secure`.
pub fn build_cookie(name: &str, value: &str, max_age_secs: i64, is_https: bool) -> String {
    let secure = if is_https { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}")
}

/// Computes the filesystem Home directory for a user (`/data/users/<root_folder>`).
pub fn user_root_dir(config: &Config, user: &User) -> std::path::PathBuf {
    config
        .data_dir
        .join("users")
        .join(sanitize_dir_segment(&user.root_folder))
}

/// Resolves the authenticated user from the `ferrodrive_session` cookie (hashed before DB lookup).
pub async fn get_authenticated_user(state: &AppState, headers: &HeaderMap) -> AppResult<User> {
    let raw_token = extract_cookie(headers, SESSION_COOKIE_NAME)
        .ok_or_else(|| AppError::unauthorized("Authentication required"))?;
    let session_hash = hash_session_token(&raw_token);

    let session = state
        .db
        .get_session(&session_hash)
        .await?
        .ok_or_else(|| AppError::unauthorized("Session expired or invalid"))?;

    let expires = DateTime::parse_from_rfc3339(&session.expires_at)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now() - chrono::Duration::seconds(1));
    if expires <= Utc::now() {
        let _ = state.db.delete_session(&session_hash).await;
        return Err(AppError::unauthorized("Session expired"));
    }

    let user = state
        .db
        .find_user_by_id(&session.user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("User not found"))?;

    if user.disabled {
        let _ = state.db.delete_session(&session_hash).await;
        return Err(AppError::forbidden("This account has been disabled"));
    }

    let now = Utc::now();
    let should_touch = if session.last_seen_at.is_empty() {
        true
    } else {
        DateTime::parse_from_rfc3339(&session.last_seen_at)
            .map(|dt| {
                now.signed_duration_since(dt.with_timezone(&Utc))
                    .num_seconds()
                    >= 60
            })
            .unwrap_or(true)
    };
    if should_touch {
        let _ = state
            .db
            .touch_session(&session_hash, &now.to_rfc3339())
            .await;
    }

    Ok(user)
}

/// Resolves the authenticated user and verifies they hold the `admin` role.
pub async fn require_admin_user(state: &AppState, headers: &HeaderMap) -> AppResult<User> {
    let user = get_authenticated_user(state, headers).await?;
    if !user.is_admin() {
        return Err(AppError::forbidden("Administrator privileges required"));
    }
    Ok(user)
}

/// Signs a share access grant token using HMAC-SHA256 for password-protected share cookies.
pub fn sign_share_access(secret: &[u8], share_token: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key size");
    mac.update(b"share-access:");
    mac.update(share_token.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Verifies a share access cookie value using constant-time comparison.
pub fn verify_share_access(secret: &[u8], share_token: &str, candidate: &str) -> bool {
    let Ok(sig_bytes) = URL_SAFE_NO_PAD.decode(candidate.as_bytes()) else {
        return false;
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key size");
    mac.update(b"share-access:");
    mac.update(share_token.as_bytes());
    mac.verify_slice(&sig_bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::distributions::Alphanumeric;
    use rand::Rng;

    fn random_secret() -> String {
        rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(24)
            .map(char::from)
            .collect()
    }

    #[test]
    fn test_argon2_verification() {
        let pw1 = random_secret();
        let wrong1 = random_secret();
        let argon_hash = hash_password(&pw1).unwrap();
        assert!(argon_hash.starts_with("$argon2"));
        assert!(verify_password(&pw1, &argon_hash));
        assert!(!verify_password(&wrong1, &argon_hash));
    }

    #[test]
    fn test_share_hmac_cookie() {
        let secret = random_secret();
        let wrong_secret = random_secret();
        let sig = sign_share_access(secret.as_bytes(), "tok_abc");
        assert!(verify_share_access(secret.as_bytes(), "tok_abc", &sig));
        assert!(!verify_share_access(secret.as_bytes(), "tok_other", &sig));
        assert!(!verify_share_access(
            wrong_secret.as_bytes(),
            "tok_abc",
            &sig
        ));
    }

    #[test]
    fn test_group_matches_dn_and_cn() {
        let groups = vec![
            "CN=Ferrodrive-Admins,OU=Groups,DC=example,DC=com".to_string(),
            "CN=กลุ่มแอดมิน,OU=Groups,DC=example,DC=com".to_string(),
            "äöü".to_string(),
            "แอดมิน".to_string(),
            "engineering".to_string(),
        ];
        assert!(group_matches(&groups, "Ferrodrive-Admins"));
        assert!(group_matches(
            &groups,
            "cn=ferrodrive-admins,ou=groups,dc=example,dc=com"
        ));
        assert!(group_matches(&groups, "กลุ่มแอดมิน"));
        assert!(group_matches(&groups, "äöü"));
        assert!(group_matches(&groups, "แอดมิน"));
        assert!(group_matches(&groups, "ENGINEERING"));
        assert!(!group_matches(&groups, "finance"));
    }

    #[test]
    fn test_session_token_hashing_and_cookie_extraction() {
        let raw = generate_session_token();
        let h1 = hash_session_token(&raw);
        let h2 = hash_session_token(&raw);
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, raw);

        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, "foo=bar".parse().unwrap());
        headers.append(
            header::COOKIE,
            "ferrodrive_session=tok123; other=1".parse().unwrap(),
        );
        assert_eq!(
            extract_cookie(&headers, SESSION_COOKIE_NAME).as_deref(),
            Some("tok123")
        );
    }
}
