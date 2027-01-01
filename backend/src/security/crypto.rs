use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, OsRng as AeadOsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let trimmed = s.trim();
    if (trimmed.len() & 1) != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(trimmed.len() / 2);
    let bytes = trimmed.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).ok()?;
        let val = u8::from_str_radix(pair, 16).ok()?;
        out.push(val);
    }
    Some(out)
}

/// Loads a deterministic 32-byte master key from `SESSION_SECRET` (if >= 16 bytes),
/// or loads/creates a persistent `.master.key` next to `db_path` so secrets encrypted
/// in SQLite remain readable across container restarts even with minimal `.env` config.
pub fn load_or_init_master_key(env_secret: Option<&str>, db_path: &Path) -> AppResult<[u8; 32]> {
    if let Some(secret) = env_secret {
        let trimmed = secret.trim();
        if !trimmed.is_empty() {
            if trimmed.len() >= 16 {
                let digest = Sha256::digest(trimmed.as_bytes());
                return Ok(digest.into());
            }
            tracing::warn!(
                length = trimmed.len(),
                "SESSION_SECRET is shorter than 16 characters; ignoring it and falling back to .master.key"
            );
        }
    }

    let parent = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let key_path = parent.join(".master.key");

    if key_path.exists() {
        let raw = std::fs::read_to_string(&key_path)?;
        if let Some(bytes) = hex_decode(&raw) {
            if let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice()) {
                return Ok(key);
            }
        }
        return Err(AppError::internal(format!(
            "Invalid persistent master key at {}",
            key_path.display()
        )));
    }

    let key: [u8; 32] = Aes256Gcm::generate_key(AeadOsRng).into();
    let encoded = hex_encode(&key);
    std::fs::write(&key_path, format!("{encoded}\n"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
    }

    tracing::info!(
        path = %key_path.display(),
        "Initialized persistent master key next to SQLite database"
    );
    Ok(key)
}

/// Encrypts a secret string using AES-256-GCM with a random 12-byte nonce.
pub fn encrypt_secret(key: &[u8; 32], plaintext: &str) -> AppResult<String> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AppError::internal(format!("Cipher init error: {e}")))?;
    let nonce = Aes256Gcm::generate_nonce(&mut AeadOsRng);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|e| AppError::internal(format!("Secret encryption failed: {e}")))?;

    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(nonce.as_slice());
    combined.extend_from_slice(&ciphertext);
    Ok(URL_SAFE_NO_PAD.encode(combined))
}

/// Decrypts a secret string previously produced by `encrypt_secret`.
pub fn decrypt_secret(key: &[u8; 32], encoded: &str) -> AppResult<String> {
    let combined = URL_SAFE_NO_PAD
        .decode(encoded.as_bytes())
        .map_err(|e| AppError::internal(format!("Invalid encrypted secret encoding: {e}")))?;
    if combined.len() < 12 + 16 {
        return Err(AppError::internal("Encrypted secret payload is truncated"));
    }
    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| AppError::internal(format!("Cipher init error: {e}")))?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| {
            AppError::internal(
                "Failed to decrypt stored secret (check SESSION_SECRET or .master.key)",
            )
        })?;
    String::from_utf8(plaintext)
        .map_err(|e| AppError::internal(format!("Decrypted secret is not valid UTF-8: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt_roundtrip_and_wrong_key() {
        let key1: [u8; 32] = Aes256Gcm::generate_key(AeadOsRng).into();
        let key2: [u8; 32] = Aes256Gcm::generate_key(AeadOsRng).into();
        let secret = "super-oidc-client-secret-2026!ไทย";

        let enc1 = encrypt_secret(&key1, secret).unwrap();
        let enc2 = encrypt_secret(&key1, secret).unwrap();
        assert_ne!(enc1, enc2, "Random nonce must produce distinct ciphertexts");

        let dec = decrypt_secret(&key1, &enc1).unwrap();
        assert_eq!(dec, secret);
        assert!(decrypt_secret(&key2, &enc1).is_err());
    }

    #[test]
    fn test_load_or_init_master_key_persists() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("db").join("app.db");

        let k1 = load_or_init_master_key(None, &db_path).unwrap();
        let k2 = load_or_init_master_key(None, &db_path).unwrap();
        assert_eq!(k1, k2);

        let env_secret = hex_encode(&Aes256Gcm::generate_key(AeadOsRng));
        let env_k1 = load_or_init_master_key(Some(&env_secret), &db_path).unwrap();
        let env_k2 = load_or_init_master_key(Some(&env_secret), &db_path).unwrap();
        assert_eq!(env_k1, env_k2);
        assert_ne!(env_k1, k1);
    }
}
