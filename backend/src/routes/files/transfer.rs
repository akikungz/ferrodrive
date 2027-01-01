use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use super::PathQuery;
use crate::auth::get_authenticated_user;
use crate::error::{AppError, AppResult};
use crate::security::access::{resolve_virtual_scope, ResolvedScope};
use crate::security::path::resolve_existing;
use crate::state::AppState;
use crate::zip_stream::{write_zip_stream, ZipSourceItem};

pub fn content_disposition_header(kind: &str, filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii() && c != '"' && c != '\\' && c != '\r' && c != '\n' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded = utf8_percent_encode(filename, NON_ALPHANUMERIC);
    format!("{kind}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}")
}

/// Streams a single file with full HTTP 206 `Range` / `Content-Range` support.
pub async fn stream_file_with_range(
    file_path: &Path,
    filename: &str,
    headers: &HeaderMap,
    inline: bool,
) -> AppResult<Response> {
    let meta = tokio::fs::metadata(file_path).await?;
    if !meta.is_file() {
        return Err(AppError::bad_request("Target path is not a regular file"));
    }
    let total_size = meta.len();
    let guessed_mime = mime_guess::from_path(filename)
        .first_or_octet_stream()
        .to_string();
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let is_scriptable_inline = inline
        && (matches!(
            guessed_mime.as_str(),
            "text/html"
                | "application/xhtml+xml"
                | "text/xml"
                | "application/xml"
                | "application/javascript"
                | "text/javascript"
        ) || matches!(
            ext.as_str(),
            "html" | "htm" | "xhtml" | "xml" | "js" | "mjs"
        ));

    let mime = if is_scriptable_inline {
        "text/plain; charset=utf-8".to_string()
    } else {
        guessed_mime
    };
    let csp_value = if mime == "application/pdf" {
        "default-src 'none'; frame-ancestors 'self'"
    } else {
        "sandbox"
    };
    let disp = content_disposition_header(if inline { "inline" } else { "attachment" }, filename);

    if let Some(range_raw) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_raw, total_size) {
            if start >= total_size || start > end {
                return Err(AppError::RangeNotSatisfiable(total_size));
            }
            let chunk_len = end - start + 1;
            let mut file = tokio::fs::File::open(file_path).await?;
            file.seek(SeekFrom::Start(start)).await?;
            let limited = file.take(chunk_len);
            let stream = ReaderStream::with_capacity(limited, 64 * 1024);

            let mut resp = Response::new(Body::from_stream(stream));
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_str(&mime)
                    .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
            );
            h.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disp)
                    .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
            );
            h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            h.insert(
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&chunk_len.to_string()).unwrap(),
            );
            h.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes {start}-{end}/{total_size}")).unwrap(),
            );
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(csp_value),
            );
            return Ok(resp);
        } else if total_size == 0 {
            return Err(AppError::RangeNotSatisfiable(0));
        }
    }

    let file = tokio::fs::File::open(file_path).await?;
    let stream = ReaderStream::with_capacity(file, 64 * 1024);
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disp).unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&total_size.to_string()).unwrap(),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(csp_value),
    );
    Ok(resp)
}

pub(crate) fn parse_byte_range(header_val: &str, total_size: u64) -> Option<(u64, u64)> {
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_str, end_str) = first.split_once('-')?;

    if total_size == 0 {
        return None;
    }

    if start_str.is_empty() {
        let suffix = end_str.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_size.saturating_sub(suffix);
        Some((start, total_size - 1))
    } else {
        let start = start_str.parse::<u64>().ok()?;
        let end = if end_str.is_empty() {
            total_size - 1
        } else {
            end_str.parse::<u64>().ok()?.min(total_size - 1)
        };
        Some((start, end))
    }
}

pub(crate) async fn resolve_readable_target(
    state: &AppState,
    user: &crate::db::User,
    path: &str,
) -> AppResult<(PathBuf, PathBuf)> {
    match resolve_virtual_scope(state, user, path).await? {
        ResolvedScope::Home { root_canon } => {
            let (target, _) = resolve_existing(&root_canon, path)?;
            Ok((root_canon, target))
        }
        ResolvedScope::SharedVirtualRoot => {
            Err(AppError::bad_request("Select a specific shared item"))
        }
        ResolvedScope::SharedGrant {
            grant_target_canon,
            subpath,
            ..
        } => {
            let (target, _) = resolve_existing(&grant_target_canon, &subpath)?;
            Ok((grant_target_canon, target))
        }
    }
}

pub async fn download_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PathQuery>,
) -> AppResult<Response> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (root_canon, target) = resolve_readable_target(&state, &user, &query.path).await?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download")
        .to_string();

    if target.is_dir() {
        return stream_zip_response(
            vec![ZipSourceItem {
                fs_path: target,
                guard_root: root_canon,
                zip_name: name.clone(),
                is_dir: true,
            }],
            format!("{name}.zip"),
        );
    }

    stream_file_with_range(&target, &name, &headers, false).await
}

pub async fn preview_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PathQuery>,
) -> AppResult<Response> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (_, target) = resolve_readable_target(&state, &user, &query.path).await?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("preview")
        .to_string();

    stream_file_with_range(&target, &name, &headers, true).await
}

#[derive(Deserialize)]
pub struct ZipPayload {
    pub paths: Vec<String>,
}

pub async fn download_zip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<ZipPayload>,
) -> AppResult<Response> {
    let user = get_authenticated_user(&state, &headers).await?;
    if payload.paths.is_empty() {
        return Err(AppError::bad_request("No paths selected for ZIP download"));
    }

    let mut sources = Vec::new();
    for rel in &payload.paths {
        let (root_canon, target) = resolve_readable_target(&state, &user, rel).await?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("archive")
            .to_string();
        sources.push(ZipSourceItem {
            is_dir: target.is_dir(),
            guard_root: root_canon,
            fs_path: target,
            zip_name: name,
        });
    }

    let archive_name = if sources.len() == 1 {
        format!("{}.zip", sources[0].zip_name)
    } else {
        "ferrodrive-download.zip".to_string()
    };

    stream_zip_response(sources, archive_name)
}

pub fn stream_zip_response(
    sources: Vec<ZipSourceItem>,
    archive_name: String,
) -> AppResult<Response> {
    let (mut writer, reader) = tokio::io::duplex(256 * 1024);

    tokio::spawn(async move {
        if let Err(err) = write_zip_stream(&mut writer, sources).await {
            tracing::warn!(error = %err, "ZIP stream terminated early");
        }
    });

    let stream = ReaderStream::with_capacity(reader, 64 * 1024);
    let disp = content_disposition_header("attachment", &archive_name);

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disp).unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    Ok(resp)
}
