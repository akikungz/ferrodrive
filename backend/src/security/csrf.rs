use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use url::Url;

use crate::config::TrustProxyMode;
use crate::error::AppError;
use crate::state::AppState;

/// Extracts `(host_lower, optional_port)` from `X-Forwarded-Host` (only when `trust_proxy` is enabled) or `Host`.
pub fn request_host_and_port(
    headers: &HeaderMap,
    trust_proxy: TrustProxyMode,
) -> Option<(String, Option<u16>)> {
    let raw = if trust_proxy.is_enabled() {
        headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
    } else {
        headers.get(header::HOST)
    }
    .and_then(|v| v.to_str().ok())?;
    let first = raw.split(',').next()?.trim();
    if first.is_empty() {
        return None;
    }

    // Handle IPv6 `[::1]:8080` or `[::1]`
    if let Some(after_bracket) = first.strip_prefix('[') {
        let (addr, rest) = after_bracket.split_once(']')?;
        let port = rest
            .strip_prefix(':')
            .and_then(|p| p.trim().parse::<u16>().ok());
        return Some((format!("[{}]", addr.to_lowercase()), port));
    }

    if let Some((host, port_str)) = first.rsplit_once(':') {
        if let Ok(port) = port_str.trim().parse::<u16>() {
            return Some((host.to_lowercase(), Some(port)));
        }
    }
    Some((first.to_lowercase(), None))
}

/// Extracts host (without port) from `X-Forwarded-Host` (only when `trust_proxy` is enabled) or `Host`.
pub fn request_host(headers: &HeaderMap, trust_proxy: TrustProxyMode) -> Option<String> {
    request_host_and_port(headers, trust_proxy).map(|(h, _)| h)
}

/// Returns true if the request arrived over HTTPS (or behind a trusted HTTPS reverse proxy).
pub fn is_https_request(
    headers: &HeaderMap,
    trust_proxy: TrustProxyMode,
    base_is_https: bool,
) -> bool {
    if trust_proxy.is_enabled() {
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

fn origin_tuple(raw_url: &str) -> Option<(String, String, u16)> {
    let parsed = Url::parse(raw_url).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let host = parsed.host_str()?.to_lowercase();
    let port = parsed.port_or_known_default()?;
    Some((scheme, host, port))
}

fn default_port_for_scheme(scheme: &str) -> u16 {
    if scheme == "https" {
        443
    } else {
        80
    }
}

fn origin_matches(raw_url: &str, allowed_origins: &[(String, String, u16)]) -> bool {
    let Some(candidate) = origin_tuple(raw_url) else {
        return false;
    };
    allowed_origins.iter().any(|allowed| allowed == &candidate)
}

fn has_session_cookie(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|c| {
            c.split(';')
                .any(|part| part.trim().starts_with("ferrodrive_session="))
        })
}

/// CSRF protection middleware for mutating `/api/*` endpoints.
/// Validates `Origin` / `Referer` against full `(scheme, host, effective_port)` tuples.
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
    let mut allowed_origins: Vec<(String, String, u16)> = Vec::new();
    if !state.config.app_base_url.is_empty() {
        if let Some(t) = origin_tuple(&state.config.app_base_url) {
            allowed_origins.push(t);
        }
    }
    let runtime_url = state.runtime_settings.read().await.app_base_url.clone();
    if !runtime_url.is_empty() {
        if let Some(t) = origin_tuple(&runtime_url) {
            if !allowed_origins.contains(&t) {
                allowed_origins.push(t);
            }
        }
    }
    let req_is_https = state.is_https_request(headers).await;
    let req_scheme = if req_is_https { "https" } else { "http" };
    if let Some((req_host, req_port)) = request_host_and_port(headers, state.config.trust_proxy) {
        let port = req_port.unwrap_or_else(|| default_port_for_scheme(req_scheme));
        let tup = (req_scheme.to_string(), req_host, port);
        if !allowed_origins.contains(&tup) {
            allowed_origins.push(tup);
        }
    }

    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if !origin_matches(origin, &allowed_origins) {
            return Err(AppError::forbidden("CSRF check failed: untrusted Origin"));
        }
        return Ok(next.run(req).await);
    }

    if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        if !origin_matches(referer, &allowed_origins) {
            return Err(AppError::forbidden("CSRF check failed: untrusted Referer"));
        }
        return Ok(next.run(req).await);
    }

    // No Origin or Referer: if carrying a session cookie, require X-Requested-With: XMLHttpRequest
    if has_session_cookie(headers) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_origin_matches_requires_exact_scheme_host_and_port() {
        let allowed = vec![("https".to_string(), "drive.example.com".to_string(), 443)];
        assert!(origin_matches("https://drive.example.com", &allowed));
        assert!(origin_matches("https://drive.example.com:443", &allowed));
        assert!(!origin_matches("http://drive.example.com", &allowed));
        assert!(!origin_matches("https://drive.example.com:8443", &allowed));

        let local = vec![("http".to_string(), "127.0.0.1".to_string(), 8080)];
        assert!(origin_matches("http://127.0.0.1:8080", &local));
        assert!(!origin_matches("http://127.0.0.1:3000", &local));
    }

    #[test]
    fn test_has_session_cookie_across_multiple_headers() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, "theme=dark".parse().unwrap());
        headers.append(header::COOKIE, "ferrodrive_session=abc".parse().unwrap());
        assert!(has_session_cookie(&headers));
    }
}
