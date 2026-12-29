use std::io::Cursor;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use image::ImageFormat;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::auth::get_authenticated_user;
use crate::error::{AppError, AppResult};
use crate::routes::files::resolve_readable_target;
use crate::state::AppState;

const MAX_THUMB_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const DEFAULT_THUMB_SIZE: u32 = 400;
const MIN_THUMB_SIZE: u32 = 64;
const MAX_THUMB_SIZE: u32 = 800;

fn default_thumb_size() -> u32 {
    DEFAULT_THUMB_SIZE
}

#[derive(Deserialize)]
pub struct ThumbnailQuery {
    pub path: String,
    #[serde(default = "default_thumb_size")]
    pub size: u32,
}

fn is_supported_raster_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "ico"
    )
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub async fn get_thumbnail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ThumbnailQuery>,
) -> AppResult<Response> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (_, target) = resolve_readable_target(&state, &user, &query.path).await?;
    let meta = tokio::fs::metadata(&target).await?;
    if !meta.is_file() {
        return Err(AppError::bad_request("Target path is not a regular file"));
    }
    if meta.len() > MAX_THUMB_SOURCE_BYTES {
        return Err(AppError::bad_request(
            "Image exceeds 32 MB thumbnail generation limit",
        ));
    }

    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    if !is_supported_raster_extension(ext) {
        return Err(AppError::bad_request(
            "Unsupported image format for thumbnail generation",
        ));
    }

    let size_px = query.size.clamp(MIN_THUMB_SIZE, MAX_THUMB_SIZE);
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut hasher = Sha256::new();
    hasher.update(target.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(meta.len().to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(mtime_nanos.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(size_px.to_string().as_bytes());
    let hex_key = hex_encode(&hasher.finalize());
    let etag = format!("\"{hex_key}\"");

    let thumb_dir = state.config.temp_dir.join("thumbnails");
    std::fs::create_dir_all(&thumb_dir)?;
    let cache_canon = std::fs::canonicalize(&thumb_dir)?;
    let cache_path = cache_canon.join(format!("{hex_key}.webp"));
    if !cache_path.starts_with(&cache_canon) {
        return Err(AppError::forbidden("Invalid thumbnail cache path"));
    }

    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if (inm.trim() == etag || inm.trim() == "*") && cache_path.exists() {
            let mut resp = StatusCode::NOT_MODIFIED.into_response();
            let h = resp.headers_mut();
            h.insert(header::ETAG, HeaderValue::from_str(&etag).unwrap());
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400, immutable"),
            );
            return Ok(resp);
        }
    }

    let webp_bytes = if cache_path.exists() {
        tokio::fs::read(&cache_path).await?
    } else {
        let src_path = target.clone();
        let dst_path = cache_path.clone();
        let tmp_path = cache_canon.join(format!(".ferrodrive-tmp-thumb-{}.webp", Uuid::new_v4()));
        tokio::task::spawn_blocking(move || -> AppResult<Vec<u8>> {
            let img = image::ImageReader::open(&src_path)
                .map_err(|e| AppError::internal(format!("Failed to open image: {e}")))?
                .with_guessed_format()
                .map_err(|e| AppError::internal(format!("Failed to detect image format: {e}")))?
                .decode()
                .map_err(|e| AppError::bad_request(format!("Failed to decode image: {e}")))?;
            let resized = img.thumbnail(size_px, size_px);
            let mut buf = Cursor::new(Vec::new());
            resized
                .write_to(&mut buf, ImageFormat::WebP)
                .map_err(|e| AppError::internal(format!("Failed to encode WebP thumbnail: {e}")))?;
            let data = buf.into_inner();
            if std::fs::write(&tmp_path, &data).is_ok() {
                let _ = std::fs::rename(&tmp_path, &dst_path);
            }
            let _ = std::fs::remove_file(&tmp_path);
            Ok(data)
        })
        .await
        .map_err(|e| AppError::internal(format!("Thumbnail worker failed: {e}")))??
    };

    let mut resp = (StatusCode::OK, webp_bytes).into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/webp"));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400, immutable"),
    );
    h.insert(header::ETAG, HeaderValue::from_str(&etag).unwrap());
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox"),
    );
    Ok(resp)
}

/// Removes cached WebP thumbnails older than `max_age_secs` from `temp_dir/thumbnails`.
pub async fn cleanup_stale_thumbnails(temp_dir: &Path, max_age_secs: u64) {
    let thumb_dir = temp_dir.join("thumbnails");
    let Ok(mut rd) = tokio::fs::read_dir(&thumb_dir).await else {
        return;
    };
    let Some(cutoff) = SystemTime::now().checked_sub(std::time::Duration::from_secs(max_age_secs))
    else {
        return;
    };
    while let Ok(Some(entry)) = rd.next_entry().await {
        if let Ok(meta) = entry.metadata().await {
            if meta.is_file() {
                if let Ok(modified) = meta.modified() {
                    if modified < cutoff {
                        let _ = tokio::fs::remove_file(entry.path()).await;
                    }
                }
            }
        }
    }
}
