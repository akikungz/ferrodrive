use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::RwLock;

use crate::auth::{group_matches, ExternalIdentity};
use crate::error::{AppError, AppResult};
use crate::security::path::sanitize_dir_segment;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcProviderConfig {
    pub issuer_url: String,
    pub client_id: String,
    #[serde(default = "default_scopes")]
    pub scopes: String,
    #[serde(default)]
    pub redirect_url: Option<String>,
    #[serde(default = "default_username_claim")]
    pub username_claim: String,
    #[serde(default = "default_groups_claim")]
    pub groups_claim: String,
    #[serde(default)]
    pub allowed_group: Option<String>,
    #[serde(default)]
    pub admin_group: Option<String>,
}

fn default_scopes() -> String {
    "openid profile email".to_string()
}
fn default_username_claim() -> String {
    "preferred_username".to_string()
}
fn default_groups_claim() -> String {
    "groups".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoveryDocument {
    #[serde(default)]
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Jwk {
    #[serde(default)]
    kid: Option<String>,
    #[serde(rename = "use", default)]
    key_use: Option<String>,
    kty: String,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
    #[serde(default)]
    x: Option<String>,
    #[serde(default)]
    y: Option<String>,
    #[serde(default)]
    crv: Option<String>,
    #[serde(default)]
    alg: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Jwks {
    pub keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    id_token: Option<String>,
}

const OIDC_CACHE_TTL: Duration = Duration::from_secs(3600);

#[derive(Clone, Default)]
pub struct OidcCache {
    discovery: Arc<RwLock<HashMap<String, (DiscoveryDocument, Instant)>>>,
    jwks: Arc<RwLock<HashMap<String, (Jwks, Instant)>>>,
}

impl OidcCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn invalidate(&self, issuer_url: &str) {
        let key = issuer_url.trim_end_matches('/').to_string();
        if let Some((doc, _)) = self.discovery.write().await.remove(&key) {
            self.jwks.write().await.remove(&doc.jwks_uri);
        }
    }

    pub async fn cleanup(&self) {
        let now = Instant::now();
        self.discovery
            .write()
            .await
            .retain(|_, (_, ts)| now.duration_since(*ts) < OIDC_CACHE_TTL);
        self.jwks
            .write()
            .await
            .retain(|_, (_, ts)| now.duration_since(*ts) < OIDC_CACHE_TTL);
    }

    pub async fn get_discovery(
        &self,
        http: &reqwest::Client,
        issuer_url: &str,
        force_refresh: bool,
    ) -> AppResult<DiscoveryDocument> {
        let key = issuer_url.trim_end_matches('/').to_string();
        if !force_refresh {
            if let Some((doc, ts)) = self.discovery.read().await.get(&key) {
                if ts.elapsed() < OIDC_CACHE_TTL {
                    return Ok(doc.clone());
                }
            }
        }
        let doc = fetch_discovery(http, &key).await?;
        self.discovery
            .write()
            .await
            .insert(key, (doc.clone(), Instant::now()));
        Ok(doc)
    }

    pub async fn get_jwks(
        &self,
        http: &reqwest::Client,
        jwks_uri: &str,
        force_refresh: bool,
    ) -> AppResult<Jwks> {
        if !force_refresh {
            if let Some((j, ts)) = self.jwks.read().await.get(jwks_uri) {
                if ts.elapsed() < OIDC_CACHE_TTL {
                    return Ok(j.clone());
                }
            }
        }
        let j = fetch_jwks(http, jwks_uri).await?;
        self.jwks
            .write()
            .await
            .insert(jwks_uri.to_string(), (j.clone(), Instant::now()));
        Ok(j)
    }
}

pub async fn fetch_discovery(
    http: &reqwest::Client,
    issuer_url: &str,
) -> AppResult<DiscoveryDocument> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        issuer_url.trim_end_matches('/')
    );
    let doc: DiscoveryDocument = http
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("OIDC discovery failed ({url}): {e}")))?
        .error_for_status()
        .map_err(|e| AppError::bad_request(format!("OIDC discovery error status: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::bad_request(format!("OIDC discovery invalid JSON: {e}")))?;
    Ok(doc)
}

pub async fn fetch_jwks(http: &reqwest::Client, jwks_uri: &str) -> AppResult<Jwks> {
    let jwks: Jwks = http
        .get(jwks_uri)
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("OIDC JWKS fetch failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::bad_request(format!("OIDC JWKS error status: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::bad_request(format!("OIDC JWKS invalid JSON: {e}")))?;
    Ok(jwks)
}

pub async fn test_oidc_connection(
    http: &reqwest::Client,
    cfg: &OidcProviderConfig,
) -> AppResult<serde_json::Value> {
    if cfg.issuer_url.trim().is_empty() {
        return Err(AppError::bad_request("Issuer URL is required"));
    }
    let doc = fetch_discovery(http, &cfg.issuer_url).await?;
    let jwks = fetch_jwks(http, &doc.jwks_uri).await?;
    Ok(serde_json::json!({
        "ok": true,
        "message": format!("Connected to OIDC issuer ({} signing key(s) found)", jwks.keys.len()),
        "issuer": doc.issuer,
        "authorizationEndpoint": doc.authorization_endpoint,
        "keysCount": jwks.keys.len(),
    }))
}

pub fn generate_pkce_and_state() -> (String, String, String, String) {
    let mut buf = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    let state = URL_SAFE_NO_PAD.encode(buf);

    rand::rngs::OsRng.fill_bytes(&mut buf);
    let nonce = URL_SAFE_NO_PAD.encode(buf);

    rand::rngs::OsRng.fill_bytes(&mut buf);
    let code_verifier = URL_SAFE_NO_PAD.encode(buf);

    let challenge_hash = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_hash);

    (state, nonce, code_verifier, code_challenge)
}

pub fn effective_redirect_url(
    provider_id: &str,
    cfg: &OidcProviderConfig,
    base_url: &str,
) -> String {
    if let Some(ref custom) = cfg.redirect_url {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!(
        "{}/api/auth/oidc/{}/callback",
        base_url.trim_end_matches('/'),
        provider_id
    )
}

pub async fn build_authorization_url(
    http: &reqwest::Client,
    cache: &OidcCache,
    cfg: &OidcProviderConfig,
    redirect_url: &str,
    state: &str,
    nonce: &str,
    code_challenge: &str,
) -> AppResult<String> {
    let doc = cache.get_discovery(http, &cfg.issuer_url, false).await?;
    let mut url = url::Url::parse(&doc.authorization_endpoint)
        .map_err(|e| AppError::internal(format!("Invalid authorization_endpoint: {e}")))?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", redirect_url)
        .append_pair("scope", &cfg.scopes)
        .append_pair("state", state)
        .append_pair("nonce", nonce)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

fn extract_claim_strings(obj: &serde_json::Value, claim_path: &str) -> Vec<String> {
    let mut cur = obj;
    for part in claim_path.split('.') {
        match cur.get(part) {
            Some(next) => cur = next,
            None => return Vec::new(),
        }
    }
    match cur {
        serde_json::Value::Array(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        serde_json::Value::String(s) => vec![s.clone()],
        _ => Vec::new(),
    }
}

pub struct OidcExchangeParams<'a> {
    pub provider_id: &'a str,
    pub cfg: &'a OidcProviderConfig,
    pub client_secret: Option<&'a str>,
    pub redirect_url: &'a str,
    pub code: &'a str,
    pub code_verifier: &'a str,
    pub expected_nonce: &'a str,
}

pub async fn exchange_and_verify(
    http: &reqwest::Client,
    cache: &OidcCache,
    params: OidcExchangeParams<'_>,
) -> AppResult<ExternalIdentity> {
    let OidcExchangeParams {
        provider_id,
        cfg,
        client_secret,
        redirect_url,
        code,
        code_verifier,
        expected_nonce,
    } = params;
    let doc = cache.get_discovery(http, &cfg.issuer_url, false).await?;
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_url),
        ("client_id", cfg.client_id.as_str()),
        ("code_verifier", code_verifier),
    ];
    if let Some(secret) = client_secret {
        if !secret.is_empty() {
            form.push(("client_secret", secret));
        }
    }

    let token_res: TokenResponse = http
        .post(&doc.token_endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("OIDC token exchange failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::unauthorized(format!("OIDC token exchange rejected: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::internal(format!("OIDC token JSON parse error: {e}")))?;

    let id_token = token_res
        .id_token
        .as_deref()
        .ok_or_else(|| AppError::unauthorized("OIDC provider did not return an id_token"))?;

    let claims_val =
        verify_id_token(http, cache, cfg, &doc.jwks_uri, id_token, expected_nonce).await?;

    let sub = claims_val
        .get("sub")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::unauthorized("id_token missing sub claim"))?
        .to_string();

    let mut email = claims_val
        .get("email")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mut username = claims_val
        .get(&cfg.username_claim)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mut display_name = claims_val
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mut groups = extract_claim_strings(&claims_val, &cfg.groups_claim);

    // Enrich missing fields from userinfo endpoint when available
    if (email.is_none() || username.is_none() || groups.is_empty())
        && doc.userinfo_endpoint.is_some()
    {
        if let Some(ui_url) = doc.userinfo_endpoint.as_deref() {
            if let Ok(resp) = http
                .get(ui_url)
                .bearer_auth(&token_res.access_token)
                .send()
                .await
            {
                if let Ok(ui_val) = resp.json::<serde_json::Value>().await {
                    if ui_val.get("sub").and_then(|v| v.as_str()) == Some(sub.as_str()) {
                        if email.is_none() {
                            email = ui_val
                                .get("email")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if username.is_none() {
                            username = ui_val
                                .get(&cfg.username_claim)
                                .or_else(|| ui_val.get("preferred_username"))
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if display_name.is_none() {
                            display_name = ui_val
                                .get("name")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                        }
                        if groups.is_empty() {
                            groups = extract_claim_strings(&ui_val, &cfg.groups_claim);
                        }
                    }
                }
            }
        }
    }

    if let Some(ref required) = cfg.allowed_group {
        if !required.trim().is_empty() && !group_matches(&groups, required) {
            return Err(AppError::forbidden(
                "You are not a member of an allowed group for this application",
            ));
        }
    }

    let is_admin = cfg
        .admin_group
        .as_deref()
        .map(|g| !g.trim().is_empty() && group_matches(&groups, g))
        .unwrap_or(false);

    let final_username = username
        .or_else(|| {
            email
                .as_deref()
                .and_then(|e| e.split('@').next())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| sanitize_dir_segment(&sub));
    let final_display = display_name.unwrap_or_else(|| final_username.clone());

    Ok(ExternalIdentity {
        provider_id: provider_id.to_string(),
        provider_kind: "oidc".to_string(),
        subject: format!("oidc:{provider_id}:{sub}"),
        username: final_username,
        display_name: final_display,
        email,
        groups,
        is_admin,
    })
}

async fn verify_id_token(
    http: &reqwest::Client,
    cache: &OidcCache,
    cfg: &OidcProviderConfig,
    jwks_uri: &str,
    id_token: &str,
    expected_nonce: &str,
) -> AppResult<serde_json::Value> {
    let header = decode_header(id_token)
        .map_err(|e| AppError::unauthorized(format!("Invalid id_token header: {e}")))?;

    let mut jwk_opt = None;
    for refresh in [false, true] {
        let jwks = cache.get_jwks(http, jwks_uri, refresh).await?;
        jwk_opt = jwks.keys.into_iter().find(|k| {
            let is_sig = k
                .key_use
                .as_deref()
                .map(|u| u.eq_ignore_ascii_case("sig"))
                .unwrap_or(true);
            match (&header.kid, &k.kid) {
                (Some(hk), Some(jk)) => is_sig && hk == jk,
                (None, _) => is_sig,
                _ => false,
            }
        });
        if jwk_opt.is_some() {
            break;
        }
    }

    let jwk = jwk_opt
        .ok_or_else(|| AppError::unauthorized("Unable to find matching OIDC signing key"))?;

    let (decoding_key, alg) = jwk_to_decoding_key(&jwk, header.alg)?;

    let mut validation = Validation::new(alg);
    validation.set_audience(&[&cfg.client_id]);
    let trimmed_issuer = cfg.issuer_url.trim_end_matches('/');
    let slash_issuer = format!("{trimmed_issuer}/");
    validation.set_issuer(&[trimmed_issuer, slash_issuer.as_str()]);

    let token_data = decode::<serde_json::Value>(id_token, &decoding_key, &validation)
        .map_err(|e| AppError::unauthorized(format!("Invalid id_token signature/claims: {e}")))?;

    verify_nonce_claim(&token_data.claims, expected_nonce)?;

    Ok(token_data.claims)
}

fn jwk_to_decoding_key(jwk: &Jwk, header_alg: Algorithm) -> AppResult<(DecodingKey, Algorithm)> {
    match jwk.kty.as_str() {
        "RSA" => {
            let n = jwk
                .n
                .as_deref()
                .ok_or_else(|| AppError::unauthorized("RSA JWK missing modulus"))?;
            let e = jwk
                .e
                .as_deref()
                .ok_or_else(|| AppError::unauthorized("RSA JWK missing exponent"))?;
            let key = DecodingKey::from_rsa_components(n, e)
                .map_err(|err| AppError::unauthorized(format!("Invalid RSA JWK: {err}")))?;
            let alg = match header_alg {
                Algorithm::RS384 => Algorithm::RS384,
                Algorithm::RS512 => Algorithm::RS512,
                Algorithm::RS256 => Algorithm::RS256,
                _ => {
                    return Err(AppError::unauthorized(
                        "Unsupported RSA signing algorithm in id_token",
                    ));
                }
            };
            if let Some(jwk_alg) = jwk.alg.as_deref() {
                let expected = match alg {
                    Algorithm::RS384 => "RS384",
                    Algorithm::RS512 => "RS512",
                    _ => "RS256",
                };
                if !jwk_alg.eq_ignore_ascii_case(expected) {
                    return Err(AppError::unauthorized("JWK algorithm mismatch"));
                }
            }
            Ok((key, alg))
        }
        "EC" => {
            let x = jwk
                .x
                .as_deref()
                .ok_or_else(|| AppError::unauthorized("EC JWK missing x"))?;
            let y = jwk
                .y
                .as_deref()
                .ok_or_else(|| AppError::unauthorized("EC JWK missing y"))?;
            let key = DecodingKey::from_ec_components(x, y)
                .map_err(|err| AppError::unauthorized(format!("Invalid EC JWK: {err}")))?;
            let alg = match (jwk.crv.as_deref(), header_alg) {
                (Some("P-256"), Algorithm::ES256) => Algorithm::ES256,
                (Some("P-384"), Algorithm::ES384) => Algorithm::ES384,
                (None, Algorithm::ES256) => Algorithm::ES256,
                (None, Algorithm::ES384) => Algorithm::ES384,
                _ => {
                    return Err(AppError::unauthorized(
                        "EC JWK curve does not match id_token algorithm",
                    ));
                }
            };
            Ok((key, alg))
        }
        "OKP" if jwk.crv.as_deref() == Some("Ed25519") => {
            let x = jwk
                .x
                .as_deref()
                .ok_or_else(|| AppError::unauthorized("Ed25519 JWK missing x"))?;
            let key = DecodingKey::from_ed_components(x)
                .map_err(|err| AppError::unauthorized(format!("Invalid Ed25519 JWK: {err}")))?;
            Ok((key, Algorithm::EdDSA))
        }
        other => Err(AppError::unauthorized(format!(
            "Unsupported OIDC key type: {other}"
        ))),
    }
}

fn verify_nonce_claim(claims: &serde_json::Value, expected_nonce: &str) -> AppResult<()> {
    match claims.get("nonce").and_then(|v| v.as_str()) {
        Some(n) if n == expected_nonce => Ok(()),
        _ => Err(AppError::unauthorized("Invalid or missing OIDC nonce")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_nonce_missing_rejected() {
        let claims = serde_json::json!({ "sub": "user-1" });
        let err = verify_nonce_claim(&claims, "expected-nonce").unwrap_err();
        assert!(matches!(err, AppError::Unauthorized(_)));
    }

    #[test]
    fn test_verify_nonce_mismatch_rejected() {
        let claims = serde_json::json!({ "sub": "user-1", "nonce": "wrong-nonce" });
        let err = verify_nonce_claim(&claims, "expected-nonce").unwrap_err();
        assert!(matches!(err, AppError::Unauthorized(_)));
    }

    #[test]
    fn test_verify_nonce_match_accepted() {
        let claims = serde_json::json!({ "sub": "user-1", "nonce": "expected-nonce" });
        verify_nonce_claim(&claims, "expected-nonce").unwrap();
    }

    #[test]
    fn test_jwk_okp_ed25519_decoding() {
        // RFC 8037 Appendix A.2 Ed25519 public key vector
        let jwk = Jwk {
            kid: Some("ed-1".to_string()),
            key_use: Some("sig".to_string()),
            kty: "OKP".to_string(),
            n: None,
            e: None,
            x: Some("11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo".to_string()),
            y: None,
            crv: Some("Ed25519".to_string()),
            alg: Some("EdDSA".to_string()),
        };
        let (_key, alg) = jwk_to_decoding_key(&jwk, Algorithm::EdDSA).unwrap();
        assert_eq!(alg, Algorithm::EdDSA);
    }

    #[test]
    fn test_jwk_okp_unsupported_curve_rejected() {
        let jwk = Jwk {
            kid: None,
            key_use: None,
            kty: "OKP".to_string(),
            n: None,
            e: None,
            x: Some("11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo".to_string()),
            y: None,
            crv: Some("X25519".to_string()),
            alg: None,
        };
        let err = jwk_to_decoding_key(&jwk, Algorithm::EdDSA).unwrap_err();
        assert!(matches!(err, AppError::Unauthorized(_)));
    }

    #[test]
    fn test_jwk_okp_missing_x_rejected() {
        let jwk = Jwk {
            kid: None,
            key_use: None,
            kty: "OKP".to_string(),
            n: None,
            e: None,
            x: None,
            y: None,
            crv: Some("Ed25519".to_string()),
            alg: None,
        };
        let err = jwk_to_decoding_key(&jwk, Algorithm::EdDSA).unwrap_err();
        assert!(matches!(err, AppError::Unauthorized(_)));
    }
}
