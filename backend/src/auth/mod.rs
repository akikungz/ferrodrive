pub mod oidc;

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::http::{header, HeaderMap};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;

use crate::config::{Config, UserIsolationMode};
use crate::db::User;
use crate::error::{AppError, AppResult};
use crate::security::csrf::is_https_request;
use crate::security::path::sanitize_dir_segment;
use crate::state::AppState;

pub const SESSION_COOKIE_NAME: &str = "mydrive_session";

/// Hashes a password with Argon2id (PHC string format).
pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::internal(format!("Password hashing error: {e}")))?
        .to_string();
    Ok(hash)
}

/// Verifies a password against either an Argon2 PHC hash (`$argon2...`) or a Bcrypt hash (`$2...`).
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    if stored_hash.starts_with("$argon2") {
        let Ok(parsed) = PasswordHash::new(stored_hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    } else if stored_hash.starts_with("$2") {
        bcrypt::verify(password, stored_hash).unwrap_or(false)
    } else {
        false
    }
}

/// Extracts a specific cookie value from the `Cookie` request header.
pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let k = kv.next()?.trim();
        let v = kv.next()?.trim();
        if k == name {
            return Some(v.to_string());
        }
    }
    None
}

/// Builds a `Set-Cookie` header string honoring `X-Forwarded-Proto: https`.
pub fn build_cookie(
    name: &str,
    value: &str,
    max_age_secs: i64,
    headers: &HeaderMap,
    base_is_https: bool,
) -> String {
    let secure = if is_https_request(headers, base_is_https) {
        "; Secure"
    } else {
        ""
    };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}")
}

/// Computes the filesystem root directory for a user based on `USER_ISOLATION_MODE`.
pub fn user_root_dir(config: &Config, user: &User) -> std::path::PathBuf {
    match config.user_isolation_mode {
        UserIsolationMode::Shared => config.data_dir.clone(),
        UserIsolationMode::PerUser => config
            .data_dir
            .join("users")
            .join(sanitize_dir_segment(&user.root_folder)),
    }
}

/// Resolves the authenticated user from the `mydrive_session` cookie.
pub async fn get_authenticated_user(state: &AppState, headers: &HeaderMap) -> AppResult<User> {
    let session_id = extract_cookie(headers, SESSION_COOKIE_NAME)
        .ok_or_else(|| AppError::unauthorized("Authentication required"))?;

    let session = state
        .db
        .get_session(&session_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("Session expired or invalid"))?;

    let expires = DateTime::parse_from_rfc3339(&session.expires_at)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now() - chrono::Duration::seconds(1));
    if expires <= Utc::now() {
        let _ = state.db.delete_session(&session_id).await;
        return Err(AppError::unauthorized("Session expired"));
    }

    state
        .db
        .find_user_by_id(&session.user_id)
        .await?
        .ok_or_else(|| AppError::unauthorized("User not found"))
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

    #[test]
    fn test_argon2_and_bcrypt_verification() {
        let argon_hash = hash_password("StrongPass123!").unwrap();
        assert!(argon_hash.starts_with("$argon2"));
        assert!(verify_password("StrongPass123!", &argon_hash));
        assert!(!verify_password("WrongPass", &argon_hash));

        let bcrypt_hash = bcrypt::hash("LegacyPass456", 4).unwrap();
        assert!(verify_password("LegacyPass456", &bcrypt_hash));
        assert!(!verify_password("Nope", &bcrypt_hash));
    }

    #[test]
    fn test_share_hmac_cookie() {
        let secret = b"super-secret-session-key-123456";
        let sig = sign_share_access(secret, "tok_abc");
        assert!(verify_share_access(secret, "tok_abc", &sig));
        assert!(!verify_share_access(secret, "tok_other", &sig));
        assert!(!verify_share_access(b"wrong-key", "tok_abc", &sig));
    }
}
