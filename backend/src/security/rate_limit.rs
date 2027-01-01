use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;

use crate::config::TrustProxyMode;
use crate::error::AppError;
use crate::state::AppState;

const VERIFIED_IP_HEADER: &str = "x-ferrodrive-verified-ip";
const MAX_BUCKETS: usize = 10_000;

#[derive(Clone)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    max_buckets: usize,
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window_secs: u64) -> Self {
        Self::with_capacity(max_requests, window_secs, MAX_BUCKETS)
    }

    pub fn with_capacity(max_requests: usize, window_secs: u64, max_buckets: usize) -> Self {
        Self {
            max_requests,
            window: Duration::from_secs(window_secs),
            max_buckets: max_buckets.max(1),
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn evict_expired(map: &mut HashMap<String, VecDeque<Instant>>, now: Instant, window: Duration) {
        map.retain(|_, deque| {
            while let Some(&front) = deque.front() {
                if now.duration_since(front) >= window {
                    deque.pop_front();
                } else {
                    break;
                }
            }
            !deque.is_empty()
        });
    }

    pub fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());

        if !map.contains_key(key) && map.len() >= self.max_buckets {
            Self::evict_expired(&mut map, now, self.window);
            if map.len() >= self.max_buckets {
                if let Some(oldest_key) = map
                    .iter()
                    .min_by_key(|(_, deque)| deque.back().copied())
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest_key);
                }
            }
        }

        let deque = map.entry(key.to_string()).or_default();

        while let Some(&front) = deque.front() {
            if now.duration_since(front) >= self.window {
                deque.pop_front();
            } else {
                break;
            }
        }

        if deque.len() >= self.max_requests {
            let retry_after = deque
                .front()
                .map(|&f| {
                    self.window
                        .saturating_sub(now.duration_since(f))
                        .as_secs()
                        .max(1)
                })
                .unwrap_or(self.window.as_secs());
            return Err(retry_after);
        }

        deque.push_back(now);
        Ok(())
    }

    pub fn cleanup(&self) {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        Self::evict_expired(&mut map, now, self.window);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        let map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        map.len()
    }
}

/// Returns the client IP stamped by `client_ip_middleware` if present,
/// falling back to proxy headers only according to `trust_proxy`.
pub fn extract_client_ip(headers: &HeaderMap, trust_proxy: TrustProxyMode) -> String {
    if let Some(verified) = headers
        .get(VERIFIED_IP_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return verified.to_string();
    }
    client_ip(headers, None, trust_proxy)
}

fn client_ip(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
    trust_proxy: TrustProxyMode,
) -> String {
    if trust_proxy.trust_cloudflare() {
        if let Some(cf) = headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok())
        {
            let ip = cf.trim();
            if !ip.is_empty() {
                return ip.to_string();
            }
        }
    }
    if trust_proxy.is_enabled() {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            // Use the rightmost non-empty IP appended by our trusted reverse proxy
            if let Some(last) = xff.split(',').rev().map(str::trim).find(|s| !s.is_empty()) {
                return last.to_string();
            }
        }
    }
    connect_info
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Strips any client-supplied internal IP header and stamps the verified peer/proxy IP.
pub async fn client_ip_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    req.headers_mut().remove(VERIFIED_IP_HEADER);
    let ip = client_ip(
        req.headers(),
        req.extensions().get::<ConnectInfo<SocketAddr>>(),
        state.config.trust_proxy,
    );
    if let Ok(val) = HeaderValue::from_str(&ip) {
        req.headers_mut().insert(VERIFIED_IP_HEADER, val);
    }
    next.run(req).await
}

/// Collapses dynamic path parameters so one IP spraying random tokens shares a single bucket.
pub fn normalize_rate_limit_path(path: &str) -> Cow<'_, str> {
    if path.starts_with("/api/public/s/") {
        if path.ends_with("/verify") {
            return Cow::Borrowed("/api/public/s/*/verify");
        }
        if path.ends_with("/uploads/init") {
            return Cow::Borrowed("/api/public/s/*/uploads/init");
        }
    }
    if path.starts_with("/api/auth/oidc/") {
        if path.ends_with("/login") {
            return Cow::Borrowed("/api/auth/oidc/*/login");
        }
        if path.ends_with("/callback") {
            return Cow::Borrowed("/api/auth/oidc/*/callback");
        }
    }
    Cow::Borrowed(path)
}

pub async fn rate_limit_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let ip = extract_client_ip(req.headers(), state.config.trust_proxy);
    let norm_path = normalize_rate_limit_path(req.uri().path());
    let bucket_key = format!("{ip}:{norm_path}");
    if let Err(retry_after) = state.rate_limiter.check(&bucket_key) {
        return Err(AppError::TooManyRequests(retry_after));
    }
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_rate_limit_path_collapses_dynamic_segments() {
        assert_eq!(
            normalize_rate_limit_path("/api/public/s/abc123/verify"),
            "/api/public/s/*/verify"
        );
        assert_eq!(
            normalize_rate_limit_path("/api/public/s/xyz999/uploads/init"),
            "/api/public/s/*/uploads/init"
        );
        assert_eq!(
            normalize_rate_limit_path("/api/auth/oidc/authentik/login"),
            "/api/auth/oidc/*/login"
        );
        assert_eq!(
            normalize_rate_limit_path("/api/auth/oidc/pocket-id/callback"),
            "/api/auth/oidc/*/callback"
        );
        assert_eq!(
            normalize_rate_limit_path("/api/auth/password/login"),
            "/api/auth/password/login"
        );
    }

    #[test]
    fn test_rate_limiter_enforces_bucket_cap() {
        let limiter = RateLimiter::with_capacity(5, 60, 3);
        assert!(limiter.check("k1").is_ok());
        assert!(limiter.check("k2").is_ok());
        assert!(limiter.check("k3").is_ok());
        assert_eq!(limiter.len(), 3);
        assert!(limiter.check("k4").is_ok());
        assert_eq!(limiter.len(), 3);
    }

    #[test]
    fn test_client_ip_trust_proxy_modes() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", "203.0.113.5".parse().unwrap());
        headers.insert(
            "x-forwarded-for",
            "198.51.100.99, 198.51.100.2".parse().unwrap(),
        );
        let peer = ConnectInfo("127.0.0.1:12345".parse::<SocketAddr>().unwrap());

        assert_eq!(
            client_ip(&headers, Some(&peer), TrustProxyMode::Disabled),
            "127.0.0.1"
        );
        // Standard proxy mode ignores spoofed CF-Connecting-IP and takes rightmost XFF
        assert_eq!(
            client_ip(&headers, Some(&peer), TrustProxyMode::Standard),
            "198.51.100.2"
        );
        // Cloudflare mode trusts CF-Connecting-IP
        assert_eq!(
            client_ip(&headers, Some(&peer), TrustProxyMode::Cloudflare),
            "203.0.113.5"
        );
    }
}
