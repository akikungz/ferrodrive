use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::RwLock;

use crate::config::Config;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoveryDocument {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwk {
    #[serde(default)]
    kid: Option<String>,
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
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub id_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdTokenClaims {
    pub sub: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub nonce: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserInfo {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    preferred_username: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

pub struct OidcClient {
    http: reqwest::Client,
    issuer_url: String,
    client_id: String,
    client_secret: String,
    redirect_url: String,
    scopes: String,
    discovery: Arc<RwLock<Option<DiscoveryDocument>>>,
    jwks: Arc<RwLock<Option<Jwks>>>,
}

impl OidcClient {
    pub fn from_config(config: &Config) -> Option<Self> {
        if !config.oidc_enabled {
            return None;
        }
        if config.oidc_issuer_url.is_empty() || config.oidc_client_id.is_empty() {
            tracing::warn!("OIDC_ENABLED=true but OIDC_ISSUER_URL or OIDC_CLIENT_ID is empty");
            return None;
        }
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .ok()?;

        Some(Self {
            http,
            issuer_url: config.oidc_issuer_url.clone(),
            client_id: config.oidc_client_id.clone(),
            client_secret: config.oidc_client_secret.clone(),
            redirect_url: config.oidc_redirect_url.clone(),
            scopes: config.oidc_scopes.clone(),
            discovery: Arc::new(RwLock::new(None)),
            jwks: Arc::new(RwLock::new(None)),
        })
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

    async fn get_discovery(&self) -> AppResult<DiscoveryDocument> {
        if let Some(doc) = self.discovery.read().await.clone() {
            return Ok(doc);
        }
        let url = format!(
            "{}/.well-known/openid-configuration",
            self.issuer_url.trim_end_matches('/')
        );
        let doc: DiscoveryDocument = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::internal(format!("OIDC discovery request failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::internal(format!("OIDC discovery returned error: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::internal(format!("OIDC discovery JSON parse error: {e}")))?;

        *self.discovery.write().await = Some(doc.clone());
        Ok(doc)
    }

    async fn fetch_jwks(&self, jwks_uri: &str, force_refresh: bool) -> AppResult<Jwks> {
        if !force_refresh {
            if let Some(cached) = self.jwks.read().await.clone() {
                return Ok(cached);
            }
        }
        let jwks: Jwks = self
            .http
            .get(jwks_uri)
            .send()
            .await
            .map_err(|e| AppError::internal(format!("OIDC JWKS fetch failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::internal(format!("OIDC JWKS error status: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::internal(format!("OIDC JWKS JSON parse error: {e}")))?;
        *self.jwks.write().await = Some(jwks.clone());
        Ok(jwks)
    }

    pub async fn build_authorization_url(
        &self,
        state: &str,
        nonce: &str,
        code_challenge: &str,
    ) -> AppResult<String> {
        let doc = self.get_discovery().await?;
        let mut url = url::Url::parse(&doc.authorization_endpoint)
            .map_err(|e| AppError::internal(format!("Invalid authorization_endpoint: {e}")))?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_url)
            .append_pair("scope", &self.scopes)
            .append_pair("state", state)
            .append_pair("nonce", nonce)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256");
        Ok(url.to_string())
    }

    pub async fn exchange_and_verify(
        &self,
        code: &str,
        code_verifier: &str,
        expected_nonce: &str,
    ) -> AppResult<IdTokenClaims> {
        let doc = self.get_discovery().await?;

        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.redirect_url.as_str()),
            ("client_id", self.client_id.as_str()),
            ("code_verifier", code_verifier),
        ];
        if !self.client_secret.is_empty() {
            form.push(("client_secret", self.client_secret.as_str()));
        }

        let token_res: TokenResponse = self
            .http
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

        let mut claims = if let Some(id_token) = token_res.id_token.as_deref() {
            self.verify_id_token(&doc.jwks_uri, id_token, expected_nonce)
                .await?
        } else {
            return Err(AppError::unauthorized("OIDC provider did not return an id_token"));
        };

        // Enrich claims from userinfo if email/preferred_username are missing
        if (claims.email.is_none() || claims.preferred_username.is_none())
            && doc.userinfo_endpoint.is_some()
        {
            if let Some(ui_url) = doc.userinfo_endpoint.as_deref() {
                if let Ok(resp) = self
                    .http
                    .get(ui_url)
                    .bearer_auth(&token_res.access_token)
                    .send()
                    .await
                {
                    if let Ok(ui) = resp.json::<UserInfo>().await {
                        if ui.sub == claims.sub {
                            if claims.email.is_none() {
                                claims.email = ui.email;
                            }
                            if claims.preferred_username.is_none() {
                                claims.preferred_username = ui.preferred_username;
                            }
                            if claims.name.is_none() {
                                claims.name = ui.name;
                            }
                        }
                    }
                }
            }
        }

        Ok(claims)
    }

    async fn verify_id_token(
        &self,
        jwks_uri: &str,
        id_token: &str,
        expected_nonce: &str,
    ) -> AppResult<IdTokenClaims> {
        let header = decode_header(id_token)
            .map_err(|e| AppError::unauthorized(format!("Invalid id_token header: {e}")))?;

        // Try cached JWKS first, then refresh once if kid not found
        let mut jwk_opt = None;
        for refresh in [false, true] {
            let jwks = self.fetch_jwks(jwks_uri, refresh).await?;
            jwk_opt = jwks.keys.into_iter().find(|k| match (&header.kid, &k.kid) {
                (Some(hk), Some(jk)) => hk == jk,
                (None, _) => true,
                _ => false,
            });
            if jwk_opt.is_some() {
                break;
            }
        }

        let jwk = jwk_opt
            .ok_or_else(|| AppError::unauthorized("Unable to find matching OIDC signing key"))?;

        let (decoding_key, alg) = match jwk.kty.as_str() {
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
                let alg = match header.alg {
                    Algorithm::RS384 => Algorithm::RS384,
                    Algorithm::RS512 => Algorithm::RS512,
                    _ => Algorithm::RS256,
                };
                (key, alg)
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
                let alg = match (jwk.crv.as_deref(), jwk.alg.as_deref(), header.alg) {
                    (Some("P-384"), _, _) | (_, Some("ES384"), _) | (_, _, Algorithm::ES384) => {
                        Algorithm::ES384
                    }
                    _ => Algorithm::ES256,
                };
                (key, alg)
            }
            other => {
                return Err(AppError::unauthorized(format!(
                    "Unsupported OIDC key type: {other}"
                )));
            }
        };

        let mut validation = Validation::new(alg);
        validation.set_audience(&[&self.client_id]);
        validation.set_issuer(&[&self.issuer_url]);

        let token_data = decode::<IdTokenClaims>(id_token, &decoding_key, &validation)
            .map_err(|e| AppError::unauthorized(format!("Invalid id_token signature/claims: {e}")))?;

        if let Some(ref nonce) = token_data.claims.nonce {
            if nonce != expected_nonce {
                return Err(AppError::unauthorized("OIDC nonce mismatch"));
            }
        }

        Ok(token_data.claims)
    }
}
