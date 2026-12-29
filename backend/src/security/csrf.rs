use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use url::Url;

use crate::error::AppError;
use crate::state::AppState;

/// Extracts host (without port) from `X-Forwarded-Host` (only when `trust_proxy` is true) or `Host`.
pub fn request_host(headers: &HeaderMap, trust_proxy: bool) -> Option<String> {
    let raw = if trust_proxy {
        headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
    } else {
        headers.get(header::HOST)
    }
    .and_then(|v| v.to_str().ok())?;
    let first = raw.split(',').next()?.trim();
    // Handle IPv6 `[::1]:8080` or regular `host:port`
    if first.starts_with('[') {
        first
            .split(']')
            .next()
            .map(|s| format!("{s}]").to_lowercase())
    } else {
        first.split(':').next().map(|s| s.to_lowercase())
    }
}

/// Returns true if the request arrived over HTTPS (or behind a trusted HTTPS reverse proxy).
pub fn is_https_request(headers: &HeaderMap, trust_proxy: bool, base_is_https: bool) -> bool {
    if trust_proxy {
        if let Some(proto) = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
        {
            if proto
                .split(',')
                .next()
                .map(|p| p.trim().eq_ignore_ascii_case("https"))
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    base_is_https
}

fn origin_matches(raw_url: &str, allowed_hosts: &[String]) -> bool {
    let Ok(parsed) = Url::parse(raw_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_lower = host.to_lowercase();
    allowed_hosts.iter().any(|allowed| allowed == &host_lower)
}

/// CSRF protection middleware for mutating `/api/*` endpoints.
pub async fn csrf_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let method = req.method();
    if matches!(
        *method,
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    ) {
        return Ok(next.run(req).await);
    }

    let headers = req.headers();
    let mut allowed_hosts = Vec::new();
    if let Some(ref base_host) = state.config.app_base_host {
        allowed_hosts.push(base_host.clone());
    }
    {
        let runtime_url = state.runtime_settings.read().await.app_base_url.clone();
        if !runtime_url.is_empty() {
            if let Ok(parsed) = Url::parse(&runtime_url) {
                if let Some(host) = parsed.host_str() {
                    let h = host.to_lowercase();
                    if !allowed_hosts.contains(&h) {
                        allowed_hosts.push(h);
                    }
                }
            }
        }
    }
    if let Some(req_host) = request_host(headers, state.config.trust_proxy) {
        if !allowed_hosts.contains(&req_host) {
            allowed_hosts.push(req_host);
        }
    }

    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if !origin_matches(origin, &allowed_hosts) {
            return Err(AppError::forbidden("CSRF check failed: untrusted Origin"));
        }
        return Ok(next.run(req).await);
    }

    if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        if !origin_matches(referer, &allowed_hosts) {
            return Err(AppError::forbidden("CSRF check failed: untrusted Referer"));
        }
        return Ok(next.run(req).await);
    }

    // No Origin or Referer: if carrying a session cookie, require X-Requested-With: XMLHttpRequest
    let has_session_cookie = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|c| c.contains("ferrodrive_session="))
        .unwrap_or(false);

    if has_session_cookie {
        let has_xhr = headers
            .get("x-requested-with")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.eq_ignore_ascii_case("XMLHttpRequest"))
            .unwrap_or(false);
        if !has_xhr {
            return Err(AppError::forbidden(
                "CSRF check failed: missing X-Requested-With header",
            ));
        }
    }

    Ok(next.run(req).await)
}
