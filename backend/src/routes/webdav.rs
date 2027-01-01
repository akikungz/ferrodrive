use std::path::Path;
use std::pin::Pin;
use std::time::SystemTime;

use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::auth::user_root_dir;
use crate::error::{AppError, AppResult};
use crate::routes::app_passwords::{authenticate_basic_app_password, WebDavAuthError};
use crate::routes::files::{
    copy_recursive_safe, delete_no_follow, move_path_safe, stream_file_with_range,
};
use crate::routes::trash::entry_disk_size;
use crate::security::access::ensure_not_reserved_home_name;
use crate::security::path::{
    apply_ownership, ensure_root_canon, is_symlink_within_root, resolve_existing,
    resolve_existing_no_follow, resolve_parent_and_new_name, segments_to_virtual_path,
    validate_entry_name,
};
use crate::security::quota::{
    effective_user_quota, enforce_user_quota, get_or_compute_user_breakdown,
};
use crate::state::AppState;

const DAV_ALLOW: &str =
    "OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, PROPPATCH, COPY, MOVE, LOCK, UNLOCK";

const DAV_PATH_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b'+')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

fn dav_header_insert(resp: &mut Response) {
    let h = resp.headers_mut();
    h.insert(
        header::HeaderName::from_static("dav"),
        HeaderValue::from_static("1, 2"),
    );
    h.insert(
        header::HeaderName::from_static("ms-author-via"),
        HeaderValue::from_static("DAV"),
    );
}

fn dav_status(status: StatusCode, msg: &str) -> Response {
    let mut resp = (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        msg.to_string(),
    )
        .into_response();
    dav_header_insert(&mut resp);
    resp
}

fn dav_empty(status: StatusCode) -> Response {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = status;
    dav_header_insert(&mut resp);
    resp
}

fn app_err_to_dav(err: AppError) -> Response {
    match err {
        AppError::NotFound(m) => dav_status(StatusCode::NOT_FOUND, &m),
        AppError::Forbidden(m) => dav_status(StatusCode::FORBIDDEN, &m),
        AppError::BadRequest(m) => dav_status(StatusCode::BAD_REQUEST, &m),
        AppError::Conflict(m) => dav_status(StatusCode::CONFLICT, &m),
        AppError::StorageFull(m) => dav_status(StatusCode::INSUFFICIENT_STORAGE, &m),
        AppError::Unauthorized(m) => dav_status(StatusCode::UNAUTHORIZED, &m),
        other => other.into_response(),
    }
}

fn map_parent_missing_to_conflict(err: AppError) -> Response {
    match err {
        AppError::NotFound(m) => dav_status(StatusCode::CONFLICT, &m),
        other => app_err_to_dav(other),
    }
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn dav_href(segments: &[String], is_dir: bool) -> String {
    if segments.is_empty() {
        return "/dav/".to_string();
    }
    let encoded: Vec<String> = segments
        .iter()
        .map(|s| utf8_percent_encode(s, DAV_PATH_ENCODE_SET).to_string())
        .collect();
    if is_dir {
        format!("/dav/{}/", encoded.join("/"))
    } else {
        format!("/dav/{}", encoded.join("/"))
    }
}

fn extract_dav_segments(uri_path: &str) -> AppResult<Vec<String>> {
    let rest = if uri_path == "/dav" || uri_path == "/dav/" {
        ""
    } else if let Some(stripped) = uri_path.strip_prefix("/dav/") {
        stripped
    } else {
        return Err(AppError::bad_request("Invalid WebDAV path"));
    };

    let mut segments = Vec::new();
    for raw_seg in rest.split('/') {
        if raw_seg.is_empty() {
            continue;
        }
        let decoded = percent_decode_str(raw_seg)
            .decode_utf8()
            .map_err(|_| AppError::bad_request("Invalid UTF-8 in WebDAV path"))?;
        let valid = validate_entry_name(&decoded)?;
        segments.push(valid.to_string());
    }
    Ok(segments)
}

fn split_parent_leaf(segments: &[String]) -> (String, String) {
    let parent = segments_to_virtual_path(&segments[..segments.len() - 1]);
    let leaf = segments[segments.len() - 1].clone();
    (parent, leaf)
}

fn format_http_date(t: std::io::Result<SystemTime>) -> String {
    t.ok()
        .map(|st| DateTime::<Utc>::from(st).to_rfc2822())
        .unwrap_or_default()
}

fn format_rfc3339(t: std::io::Result<SystemTime>) -> String {
    t.ok()
        .map(|st| DateTime::<Utc>::from(st).to_rfc3339())
        .unwrap_or_default()
}

fn make_etag(meta: &std::fs::Metadata) -> String {
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("\"{nanos:x}-{:x}\"", meta.len())
}

fn render_propfind_response(
    segments: &[String],
    display_name: &str,
    meta: &std::fs::Metadata,
) -> String {
    let is_dir = meta.is_dir();
    let href = xml_escape(&dav_href(segments, is_dir));
    let name_xml = xml_escape(display_name);
    let last_mod = xml_escape(&format_http_date(meta.modified()));
    let created = xml_escape(&format_rfc3339(meta.created().or_else(|_| meta.modified())));
    let etag = xml_escape(&make_etag(meta));

    let extra = if is_dir {
        "<D:resourcetype><D:collection/></D:resourcetype>".to_string()
    } else {
        let mime = mime_guess::from_path(display_name)
            .first_or_octet_stream()
            .to_string();
        format!(
            "<D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getcontenttype>{}</D:getcontenttype>",
            meta.len(),
            xml_escape(&mime)
        )
    };

    format!(
        "<D:response>\
<D:href>{href}</D:href>\
<D:propstat>\
<D:prop>\
<D:displayname>{name_xml}</D:displayname>\
{extra}\
<D:getlastmodified>{last_mod}</D:getlastmodified>\
<D:creationdate>{created}</D:creationdate>\
<D:getetag>{etag}</D:getetag>\
<D:supportedlock>\
<D:lockentry><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockentry>\
</D:supportedlock>\
<D:lockdiscovery/>\
</D:prop>\
<D:status>HTTP/1.1 200 OK</D:status>\
</D:propstat>\
</D:response>"
    )
}

fn parse_destination_segments(
    headers: &HeaderMap,
    trust_proxy: crate::config::TrustProxyMode,
) -> Result<Vec<String>, Response> {
    let raw = headers
        .get("destination")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| dav_status(StatusCode::BAD_REQUEST, "Missing Destination header"))?;
    let uri: Uri = raw
        .trim()
        .parse()
        .map_err(|_| dav_status(StatusCode::BAD_REQUEST, "Invalid Destination URI"))?;
    if let Some(dst_auth) = uri.authority() {
        let dst_host = dst_auth.host().to_ascii_lowercase();
        let req_host = crate::security::csrf::request_host(headers, trust_proxy).map(|h| {
            h.trim_matches(|c| c == '[' || c == ']')
                .to_ascii_lowercase()
        });
        if let Some(rh) = req_host {
            if dst_host != rh {
                return Err(dav_status(
                    StatusCode::BAD_GATEWAY,
                    "Destination host does not match request Host",
                ));
            }
        }
    }
    let path = uri.path();
    if path != "/dav" && !path.starts_with("/dav/") {
        return Err(dav_status(
            StatusCode::BAD_GATEWAY,
            "Destination must target /dav/",
        ));
    }
    extract_dav_segments(path).map_err(app_err_to_dav)
}

fn parse_overwrite(headers: &HeaderMap) -> bool {
    !matches!(
        headers.get("overwrite").and_then(|v| v.to_str().ok()),
        Some(v) if v.trim().eq_ignore_ascii_case("F")
    )
}

pub fn is_os_ephemeral_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(lower.as_str(), ".ds_store" | "thumbs.db" | "desktop.ini")
        || name.starts_with("._")
        || name.starts_with("~$")
        || name.starts_with(".~lock.")
        || name.starts_with(".ferrodrive-")
        || lower.ends_with(".tmp")
        || lower.ends_with(".swp")
        || lower.ends_with(".part")
}

pub async fn handle_webdav(State(state): State<AppState>, req: Request) -> Response {
    let user = match authenticate_basic_app_password(&state, req.headers()).await {
        Ok(u) => u,
        Err(WebDavAuthError::Unauthorized) => {
            let mut resp = dav_status(
                StatusCode::UNAUTHORIZED,
                "WebDAV requires a personal App Password (fdap_...). Regular login passwords are not accepted.",
            );
            resp.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"Ferrodrive WebDAV\""),
            );
            return resp;
        }
        Err(WebDavAuthError::TooManyRequests(retry_after)) => {
            let mut resp = dav_status(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many failed authentication attempts",
            );
            if let Ok(v) = HeaderValue::from_str(&retry_after.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
            return resp;
        }
    };

    let root_canon = match ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    ) {
        Ok(p) => p,
        Err(e) => return app_err_to_dav(e),
    };

    let method = req.method().as_str().to_ascii_uppercase();
    let segments = match extract_dav_segments(req.uri().path()) {
        Ok(s) => s,
        Err(e) => return app_err_to_dav(e),
    };
    let virtual_path = segments_to_virtual_path(&segments);

    match method.as_str() {
        "OPTIONS" => {
            let mut resp = dav_empty(StatusCode::OK);
            resp.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static(DAV_ALLOW));
            resp
        }
        "PROPFIND" => handle_propfind(&root_canon, &segments, &virtual_path, req.headers()).await,
        "PROPPATCH" => handle_proppatch(&root_canon, &segments, &virtual_path).await,
        "LOCK" => handle_lock(&root_canon, &segments, &virtual_path).await,
        "UNLOCK" => dav_empty(StatusCode::NO_CONTENT),
        "GET" | "HEAD" => {
            handle_get_head(
                &root_canon,
                &segments,
                &virtual_path,
                req.headers(),
                method == "HEAD",
            )
            .await
        }
        "PUT" => handle_put(&state, &user, &root_canon, &segments, req).await,
        "MKCOL" => handle_mkcol(&state, &user, &root_canon, &segments, req).await,
        "DELETE" => {
            handle_delete(
                &state,
                &user,
                &root_canon,
                &segments,
                &virtual_path,
                req.headers(),
            )
            .await
        }
        "COPY" | "MOVE" => {
            handle_copy_move(
                &state,
                &user,
                &root_canon,
                &segments,
                &virtual_path,
                req.headers(),
                method == "MOVE",
            )
            .await
        }
        _ => {
            let mut resp = dav_status(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
            resp.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static(DAV_ALLOW));
            resp
        }
    }
}

async fn handle_propfind(
    root_canon: &Path,
    segments: &[String],
    virtual_path: &str,
    headers: &HeaderMap,
) -> Response {
    let depth = match headers.get("depth").and_then(|v| v.to_str().ok()) {
        Some(v) if v.trim() == "0" => 0,
        _ => 1,
    };

    let (target, _) = match resolve_existing(root_canon, virtual_path) {
        Ok(res) => res,
        Err(e) => return app_err_to_dav(e),
    };
    let meta = match tokio::fs::metadata(&target).await {
        Ok(m) => m,
        Err(e) => return app_err_to_dav(AppError::from(e)),
    };

    let display_name = segments.last().map(|s| s.as_str()).unwrap_or("My Home");
    let mut responses = String::new();
    responses.push_str(&render_propfind_response(segments, display_name, &meta));

    if depth > 0 && meta.is_dir() {
        if let Ok(mut rd) = tokio::fs::read_dir(&target).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(".ferrodrive-tmp-") || name.starts_with(".ferrodrive-dav-") {
                    continue;
                }
                let entry_path = entry.path();
                let Ok(sym_meta) = tokio::fs::symlink_metadata(&entry_path).await else {
                    continue;
                };
                let child_meta = if sym_meta.file_type().is_symlink() {
                    if !is_symlink_within_root(root_canon, &entry_path) {
                        continue;
                    }
                    match tokio::fs::metadata(&entry_path).await {
                        Ok(m) => m,
                        Err(_) => continue,
                    }
                } else {
                    sym_meta
                };
                let mut child_segments = segments.to_vec();
                child_segments.push(name.clone());
                responses.push_str(&render_propfind_response(
                    &child_segments,
                    &name,
                    &child_meta,
                ));
            }
        }
    }

    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">{responses}</D:multistatus>"
    );
    let mut resp = (
        StatusCode::MULTI_STATUS,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response();
    dav_header_insert(&mut resp);
    resp
}

async fn handle_proppatch(root_canon: &Path, segments: &[String], virtual_path: &str) -> Response {
    let (target, _) = match resolve_existing(root_canon, virtual_path) {
        Ok(res) => res,
        Err(e) => return app_err_to_dav(e),
    };
    let is_dir = target.is_dir();
    let href = xml_escape(&dav_href(segments, is_dir));
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:multistatus xmlns:D=\"DAV:\"><D:response><D:href>{href}</D:href>\
<D:propstat><D:prop/><D:status>HTTP/1.1 200 OK</D:status></D:propstat>\
</D:response></D:multistatus>"
    );
    let mut resp = (
        StatusCode::MULTI_STATUS,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response();
    dav_header_insert(&mut resp);
    resp
}

async fn handle_lock(root_canon: &Path, segments: &[String], virtual_path: &str) -> Response {
    let is_dir = match resolve_existing(root_canon, virtual_path) {
        Ok((t, _)) => t.is_dir(),
        Err(AppError::NotFound(_)) => {
            if segments.is_empty() {
                true
            } else {
                let (parent_virtual, leaf_name) = split_parent_leaf(segments);
                if let Err(e) = resolve_parent_and_new_name(root_canon, &parent_virtual, &leaf_name)
                {
                    return map_parent_missing_to_conflict(e);
                }
                false
            }
        }
        Err(e) => return app_err_to_dav(e),
    };

    let token = Uuid::new_v4().to_string();
    let href = xml_escape(&dav_href(segments, is_dir));
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:prop xmlns:D=\"DAV:\"><D:lockdiscovery><D:activelock>\
<D:locktype><D:write/></D:locktype>\
<D:lockscope><D:exclusive/></D:lockscope>\
<D:depth>0</D:depth>\
<D:owner/>\
<D:timeout>Second-3600</D:timeout>\
<D:locktoken><D:href>opaquelocktoken:{token}</D:href></D:locktoken>\
<D:lockroot><D:href>{href}</D:href></D:lockroot>\
</D:activelock></D:lockdiscovery></D:prop>"
    );
    let mut resp = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response();
    if let Ok(v) = HeaderValue::from_str(&format!("<opaquelocktoken:{token}>")) {
        resp.headers_mut()
            .insert(header::HeaderName::from_static("lock-token"), v);
    }
    dav_header_insert(&mut resp);
    resp
}

async fn handle_get_head(
    root_canon: &Path,
    segments: &[String],
    virtual_path: &str,
    headers: &HeaderMap,
    is_head: bool,
) -> Response {
    let (target, _) = match resolve_existing(root_canon, virtual_path) {
        Ok(res) => res,
        Err(e) => return app_err_to_dav(e),
    };
    if target.is_dir() {
        let mut resp = dav_empty(StatusCode::OK);
        resp.headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
        return resp;
    }

    let filename = segments.last().map(|s| s.as_str()).unwrap_or("file");
    match stream_file_with_range(&target, filename, headers, false).await {
        Ok(mut resp) => {
            dav_header_insert(&mut resp);
            if is_head {
                let (parts, _) = resp.into_parts();
                Response::from_parts(parts, Body::empty())
            } else {
                resp
            }
        }
        Err(e) => app_err_to_dav(e),
    }
}

async fn handle_put(
    state: &AppState,
    user: &crate::db::User,
    root_canon: &Path,
    segments: &[String],
    req: Request,
) -> Response {
    if segments.is_empty() {
        return dav_status(
            StatusCode::METHOD_NOT_ALLOWED,
            "Cannot PUT to root directory",
        );
    }
    let (parent_virtual, leaf_name) = split_parent_leaf(segments);
    if let Err(e) = ensure_not_reserved_home_name(&parent_virtual, &leaf_name) {
        return app_err_to_dav(e);
    }

    let (parent_canon, dest_path, virtual_path) =
        match resolve_parent_and_new_name(root_canon, &parent_virtual, &leaf_name) {
            Ok(res) => res,
            Err(e) => return map_parent_missing_to_conflict(e),
        };
    if !parent_canon.starts_with(root_canon) || !dest_path.starts_with(root_canon) {
        return dav_status(StatusCode::FORBIDDEN, "Path escapes allowed root directory");
    }

    let (existed, old_size) = match tokio::fs::symlink_metadata(&dest_path).await {
        Ok(meta) => {
            if meta.is_dir() {
                return dav_status(
                    StatusCode::METHOD_NOT_ALLOWED,
                    "Cannot PUT over an existing directory",
                );
            }
            (true, meta.len())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (false, 0),
        Err(e) => return app_err_to_dav(AppError::from(e)),
    };

    let quota_limit = {
        let settings = state.runtime_settings.read().await;
        effective_user_quota(user, &settings)
    };
    let current_used = if quota_limit.is_some() {
        let (home_b, trash_b) = get_or_compute_user_breakdown(state, user).await;
        home_b.saturating_add(trash_b)
    } else {
        0
    };

    if let Some(limit) = quota_limit {
        if let Some(cl) = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
        {
            if current_used.saturating_sub(old_size).saturating_add(cl) > limit {
                return dav_status(StatusCode::INSUFFICIENT_STORAGE, "Storage quota exceeded");
            }
        }
    }

    // Stage directly inside parent_canon so the final commit is an O(1) atomic rename
    // even when TEMP_DIR and DATA_DIR reside on different filesystems.
    let tmp_path = parent_canon.join(format!(".ferrodrive-tmp-dav-{}.tmp", Uuid::new_v4()));

    let req_headers = req.headers().clone();
    let mut body = req.into_body();
    let mut file = match tokio::fs::File::create(&tmp_path).await {
        Ok(f) => f,
        Err(e) => return app_err_to_dav(AppError::from(e)),
    };

    let mut written_bytes: u64 = 0;
    loop {
        let next = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await;
        match next {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    let chunk = data.as_ref();
                    if chunk.is_empty() {
                        continue;
                    }
                    written_bytes = written_bytes.saturating_add(chunk.len() as u64);
                    if let Some(limit) = quota_limit {
                        if current_used
                            .saturating_sub(old_size)
                            .saturating_add(written_bytes)
                            > limit
                        {
                            drop(file);
                            let _ = tokio::fs::remove_file(&tmp_path).await;
                            return dav_status(
                                StatusCode::INSUFFICIENT_STORAGE,
                                "Storage quota exceeded",
                            );
                        }
                    }
                    if let Err(e) = file.write_all(chunk).await {
                        drop(file);
                        let _ = tokio::fs::remove_file(&tmp_path).await;
                        return app_err_to_dav(AppError::from(e));
                    }
                }
            }
            Some(Err(e)) => {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return dav_status(StatusCode::BAD_REQUEST, &format!("Request body error: {e}"));
            }
            None => break,
        }
    }

    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return app_err_to_dav(AppError::from(e));
    }
    if let Err(e) = file.sync_all().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return app_err_to_dav(AppError::from(e));
    }
    drop(file);

    let _quota_guard = state.quota_cache.lock_user(&user.id).await;
    if quota_limit.is_some() {
        let delta = written_bytes.saturating_sub(old_size);
        if let Err(e) = enforce_user_quota(state, user, delta).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return app_err_to_dav(e);
        }
    }

    apply_ownership(&tmp_path, state.config.puid, state.config.pgid);
    if let Err(e) = tokio::fs::rename(&tmp_path, &dest_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return app_err_to_dav(AppError::from(e));
    }
    state.quota_cache.invalidate_user(&user.id);

    state
        .record_audit(
            Some(user),
            &user.username,
            "webdav.put",
            &virtual_path,
            &format!("{written_bytes} bytes"),
            &req_headers,
        )
        .await;

    dav_empty(if existed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    })
}

async fn handle_mkcol(
    state: &AppState,
    user: &crate::db::User,
    root_canon: &Path,
    segments: &[String],
    req: Request,
) -> Response {
    if segments.is_empty() {
        return dav_status(StatusCode::METHOD_NOT_ALLOWED, "Root already exists");
    }

    let req_headers = req.headers().clone();
    if let Some(cl) = req_headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
    {
        if cl > 0 {
            return dav_status(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "MKCOL with request body is not supported",
            );
        }
    }

    let mut body = req.into_body();
    while let Some(frame_res) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await
    {
        match frame_res {
            Ok(frame) => {
                if let Ok(data) = frame.into_data() {
                    if !data.is_empty() {
                        return dav_status(
                            StatusCode::UNSUPPORTED_MEDIA_TYPE,
                            "MKCOL with request body is not supported",
                        );
                    }
                }
            }
            Err(_) => {
                return dav_status(StatusCode::BAD_REQUEST, "Invalid MKCOL body");
            }
        }
    }

    let (parent_virtual, leaf_name) = split_parent_leaf(segments);
    if let Err(e) = ensure_not_reserved_home_name(&parent_virtual, &leaf_name) {
        return app_err_to_dav(e);
    }

    let (_, dest_path, virtual_path) =
        match resolve_parent_and_new_name(root_canon, &parent_virtual, &leaf_name) {
            Ok(res) => res,
            Err(e) => return map_parent_missing_to_conflict(e),
        };
    if !dest_path.starts_with(root_canon) {
        return dav_status(StatusCode::FORBIDDEN, "Path escapes allowed root directory");
    }
    if tokio::fs::symlink_metadata(&dest_path).await.is_ok() {
        return dav_status(
            StatusCode::METHOD_NOT_ALLOWED,
            "Collection or resource already exists",
        );
    }

    if let Err(e) = tokio::fs::create_dir(&dest_path).await {
        return app_err_to_dav(AppError::from(e));
    }
    apply_ownership(&dest_path, state.config.puid, state.config.pgid);
    state
        .record_audit(
            Some(user),
            &user.username,
            "webdav.mkcol",
            &virtual_path,
            "Created directory via WebDAV",
            &req_headers,
        )
        .await;
    dav_empty(StatusCode::CREATED)
}

async fn handle_delete(
    state: &AppState,
    user: &crate::db::User,
    root_canon: &Path,
    segments: &[String],
    virtual_path: &str,
    headers: &HeaderMap,
) -> Response {
    if segments.is_empty() {
        return dav_status(StatusCode::FORBIDDEN, "Cannot delete root directory");
    }
    let (target, clean_virtual) = match resolve_existing_no_follow(root_canon, virtual_path) {
        Ok(res) => res,
        Err(e) => return app_err_to_dav(e),
    };
    let move_to_trash = state.runtime_settings.read().await.webdav_delete_to_trash;
    let leaf_name = segments.last().map(|s| s.as_str()).unwrap_or("");
    if move_to_trash && !is_os_ephemeral_name(leaf_name) {
        if let Err(e) = crate::routes::trash::move_to_user_trash(
            state,
            user,
            &target,
            root_canon,
            &clean_virtual,
        )
        .await
        {
            return app_err_to_dav(e);
        }
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(user),
                &user.username,
                "webdav.trash",
                &clean_virtual,
                "Moved to Trash via WebDAV",
                headers,
            )
            .await;
    } else {
        if let Err(e) = delete_no_follow(&target).await {
            return app_err_to_dav(e);
        }
        let _ = state
            .db
            .delete_shares_under_path(&user.id, &clean_virtual)
            .await;
        let _ = state
            .db
            .delete_grants_under_path(&user.id, &clean_virtual)
            .await;
        let _ = state
            .db
            .delete_stars_under_path(&user.id, &clean_virtual)
            .await;
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(user),
                &user.username,
                "webdav.delete",
                &clean_virtual,
                "Deleted via WebDAV",
                headers,
            )
            .await;
    }
    dav_empty(StatusCode::NO_CONTENT)
}

async fn handle_copy_move(
    state: &AppState,
    user: &crate::db::User,
    root_canon: &Path,
    segments: &[String],
    virtual_path: &str,
    headers: &HeaderMap,
    is_move: bool,
) -> Response {
    if segments.is_empty() {
        return dav_status(
            StatusCode::FORBIDDEN,
            "Cannot move or copy root directory directly",
        );
    }

    let dst_segments = match parse_destination_segments(headers, state.config.trust_proxy) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if dst_segments.is_empty() || dst_segments == segments || dst_segments.starts_with(segments) {
        return dav_status(StatusCode::FORBIDDEN, "Invalid destination path");
    }

    let (dst_parent_virtual, dst_leaf) = split_parent_leaf(&dst_segments);
    if let Err(e) = ensure_not_reserved_home_name(&dst_parent_virtual, &dst_leaf) {
        return app_err_to_dav(e);
    }

    let overwrite = parse_overwrite(headers);
    let (src_path, src_virtual) = if is_move {
        match resolve_existing_no_follow(root_canon, virtual_path) {
            Ok(res) => res,
            Err(e) => return app_err_to_dav(e),
        }
    } else {
        match resolve_existing(root_canon, virtual_path) {
            Ok(res) => res,
            Err(e) => return app_err_to_dav(e),
        }
    };

    let (_, dst_path, dst_virtual) =
        match resolve_parent_and_new_name(root_canon, &dst_parent_virtual, &dst_leaf) {
            Ok(res) => res,
            Err(e) => return map_parent_missing_to_conflict(e),
        };
    if !dst_path.starts_with(root_canon) {
        return dav_status(StatusCode::FORBIDDEN, "Destination escapes root directory");
    }

    let dst_existed = tokio::fs::symlink_metadata(&dst_path).await.is_ok();
    if dst_existed && !overwrite {
        return dav_status(
            StatusCode::PRECONDITION_FAILED,
            "Destination already exists and Overwrite is F",
        );
    }

    let _quota_guard = state.quota_cache.lock_user(&user.id).await;
    if !is_move {
        let src_for_size = src_path.clone();
        let add_bytes = tokio::task::spawn_blocking(move || entry_disk_size(&src_for_size))
            .await
            .unwrap_or(0);
        let old_dst_bytes = if dst_existed {
            let dst_for_size = dst_path.clone();
            tokio::task::spawn_blocking(move || entry_disk_size(&dst_for_size))
                .await
                .unwrap_or(0)
        } else {
            0
        };
        let net_add = add_bytes.saturating_sub(old_dst_bytes);
        if let Err(e) = enforce_user_quota(state, user, net_add).await {
            return app_err_to_dav(e);
        }
    }

    if dst_existed {
        if let Err(e) = delete_no_follow(&dst_path).await {
            return app_err_to_dav(e);
        }
        let _ = state
            .db
            .delete_shares_under_path(&user.id, &dst_virtual)
            .await;
        let _ = state
            .db
            .delete_grants_under_path(&user.id, &dst_virtual)
            .await;
        let _ = state
            .db
            .delete_stars_under_path(&user.id, &dst_virtual)
            .await;
    }

    if is_move {
        if let Err(e) = move_path_safe(
            &src_path,
            &dst_path,
            root_canon,
            state.config.puid,
            state.config.pgid,
        )
        .await
        {
            return app_err_to_dav(e);
        }
        let _ = state
            .db
            .update_shares_path_prefix(&user.id, &src_virtual, &dst_virtual)
            .await;
        let _ = state
            .db
            .update_grants_path_prefix(&user.id, &src_virtual, &dst_virtual)
            .await;
        let _ = state
            .db
            .update_stars_path_prefix(&user.id, &src_virtual, &dst_virtual)
            .await;
        if dst_existed {
            state.quota_cache.invalidate_user(&user.id);
        }
        state
            .record_audit(
                Some(user),
                &user.username,
                "webdav.move",
                &src_virtual,
                &format!("Moved to {dst_virtual}"),
                headers,
            )
            .await;
    } else {
        if let Err(e) = copy_recursive_safe(
            &src_path,
            &dst_path,
            root_canon,
            state.config.puid,
            state.config.pgid,
        )
        .await
        {
            return app_err_to_dav(e);
        }
        state.quota_cache.invalidate_user(&user.id);
        state
            .record_audit(
                Some(user),
                &user.username,
                "webdav.copy",
                &src_virtual,
                &format!("Copied to {dst_virtual}"),
                headers,
            )
            .await;
    }

    dav_empty(if dst_existed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    })
}

#[cfg(test)]
mod tests {
    use super::is_os_ephemeral_name;

    #[test]
    fn ephemeral_exact_names_case_insensitive() {
        assert!(is_os_ephemeral_name(".DS_Store"));
        assert!(is_os_ephemeral_name(".ds_store"));
        assert!(is_os_ephemeral_name("Thumbs.db"));
        assert!(is_os_ephemeral_name("THUMBS.DB"));
        assert!(is_os_ephemeral_name("desktop.ini"));
        assert!(is_os_ephemeral_name("Desktop.INI"));
    }

    #[test]
    fn ephemeral_prefixes() {
        assert!(is_os_ephemeral_name("._report.pdf"));
        assert!(is_os_ephemeral_name("~$budget.xlsx"));
        assert!(is_os_ephemeral_name(".~lock.document.odt#"));
        assert!(is_os_ephemeral_name(".ferrodrive-tmp-123"));
        assert!(is_os_ephemeral_name(".ferrodrive-dav-abc.tmp"));
    }

    #[test]
    fn ephemeral_suffixes_case_insensitive() {
        assert!(is_os_ephemeral_name("upload.tmp"));
        assert!(is_os_ephemeral_name("UPLOAD.TMP"));
        assert!(is_os_ephemeral_name("notes.swp"));
        assert!(is_os_ephemeral_name("NOTES.SWP"));
        assert!(is_os_ephemeral_name("archive.part"));
        assert!(is_os_ephemeral_name("archive.PART"));
    }

    #[test]
    fn normal_files_are_not_ephemeral() {
        assert!(!is_os_ephemeral_name("report.pdf"));
        assert!(!is_os_ephemeral_name("notes.txt"));
        assert!(!is_os_ephemeral_name("partial_list.csv"));
        assert!(!is_os_ephemeral_name("template.docx"));
        assert!(!is_os_ephemeral_name("ds_store.txt"));
    }
}
