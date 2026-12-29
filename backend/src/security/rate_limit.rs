use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use std::net::SocketAddr;

use crate::error::AppError;
use crate::state::AppState;

#[derive(Clone)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window_secs: u64) -> Self {
        Self {
            max_requests,
            window: Duration::from_secs(window_secs),
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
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
        map.retain(|_, deque| {
            while let Some(&front) = deque.front() {
                if now.duration_since(front) >= self.window {
                    deque.pop_front();
                } else {
                    break;
                }
            }
            !deque.is_empty()
        });
    }
}

pub fn extract_client_ip(headers: &HeaderMap, trust_proxy: bool) -> String {
    client_ip(headers, None, trust_proxy)
}

fn client_ip(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
    trust_proxy: bool,
) -> String {
    if trust_proxy {
        if let Some(cf) = headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok())
        {
            let ip = cf.trim();
            if !ip.is_empty() {
                return ip.to_string();
            }
        }
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = xff.split(',').next() {
                let ip = first.trim();
                if !ip.is_empty() {
                    return ip.to_string();
                }
            }
        }
    }
    connect_info
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub async fn rate_limit_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let connect_info = req.extensions().get::<ConnectInfo<SocketAddr>>();
    let ip = client_ip(req.headers(), connect_info, state.config.trust_proxy);
    let bucket_key = format!("{}:{}", ip, req.uri().path());
    if let Err(retry_after) = state.rate_limiter.check(&bucket_key) {
        return Err(AppError::TooManyRequests(retry_after));
    }
    Ok(next.run(req).await)
}
