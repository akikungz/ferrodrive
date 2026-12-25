use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::auth::{get_authenticated_user, user_root_dir};
use crate::error::{AppError, AppResult};
use crate::security::path::{
    apply_ownership, disk_space_info, ensure_root_canon, is_symlink_within_root,
    parse_safe_segments, resolve_existing, resolve_existing_no_follow, resolve_parent_and_new_name,
    segments_to_virtual_path,
};
use crate::state::AppState;
use crate::zip_stream::{write_zip_stream, ZipSourceItem};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreadcrumbItem {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntryDto {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_at: String,
    pub mime_type: String,
    pub extension: String,
    pub category: &'static str,
}

pub fn build_breadcrumbs(virtual_path: &str, root_label: &str) -> Vec<BreadcrumbItem> {
    let mut crumbs = vec![BreadcrumbItem {
        name: root_label.to_string(),
        path: "/".to_string(),
    }];
    let mut running = String::new();
    for seg in virtual_path.split('/').filter(|s| !s.is_empty()) {
        running.push('/');
        running.push_str(seg);
        crumbs.push(BreadcrumbItem {
            name: seg.to_string(),
            path: running.clone(),
        });
    }
    crumbs
}

pub fn classify_file(name: &str, is_dir: bool) -> (String, String, &'static str) {
    if is_dir {
        return ("inode/directory".to_string(), String::new(), "folder");
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let mime = mime_guess::from_path(name)
        .first_or_octet_stream()
        .to_string();

    let category = match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "svg" | "bmp" | "ico" | "avif" => "image",
        "mp4" | "webm" | "mov" | "mkv" | "ogv" | "m4v" => "video",
        "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" | "opus" => "audio",
        "pdf" => "pdf",
        "txt" | "md" | "markdown" | "json" | "yaml" | "yml" | "toml" | "log" | "csv" | "xml"
        | "html" | "htm" | "css" | "scss" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "rs" | "go"
        | "py" | "java" | "c" | "cpp" | "h" | "hpp" | "sh" | "bash" | "zsh" | "sql" | "ini"
        | "conf" | "cfg" | "env" | "gitignore" | "dockerfile" => "text",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => "archive",
        _ => {
            if mime.starts_with("image/") {
                "image"
            } else if mime.starts_with("video/") {
                "video"
            } else if mime.starts_with("audio/") {
                "audio"
            } else if mime.starts_with("text/") {
                "text"
            } else {
                "other"
            }
        }
    };

    (mime, ext, category)
}

pub fn format_system_time(time: std::io::Result<SystemTime>) -> String {
    time.ok()
        .map(|t| DateTime::<Utc>::from(t).to_rfc3339())
        .unwrap_or_default()
}

pub fn read_directory_items(
    root_canon: &Path,
    dir_canon: &Path,
    virtual_dir: &str,
    sort: &str,
    order: &str,
    search: Option<&str>,
) -> AppResult<Vec<FileEntryDto>> {
    let search_lower = search.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let mut items = Vec::new();

    for entry in std::fs::read_dir(dir_canon)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().to_string();

        // Hide internal atomic upload staging files
        if name.starts_with(".mydrive-tmp-") {
            continue;
        }

        if let Some(ref q) = search_lower {
            if !name.to_lowercase().contains(q) {
                continue;
            }
        }

        let entry_path = entry.path();
        let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path) else {
            continue;
        };

        let meta = if sym_meta.file_type().is_symlink() {
            if !is_symlink_within_root(root_canon, &entry_path) {
                continue;
            }
            match std::fs::metadata(&entry_path) {
                Ok(m) => m,
                Err(_) => continue,
            }
        } else {
            sym_meta
        };

        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let modified_at = format_system_time(meta.modified());
        let (mime_type, extension, category) = classify_file(&name, is_dir);
        let virtual_path = if virtual_dir == "/" {
            format!("/{name}")
        } else {
            format!("{virtual_dir}/{name}")
        };

        items.push(FileEntryDto {
            name,
            path: virtual_path,
            is_dir,
            size,
            modified_at,
            mime_type,
            extension,
            category,
        });
    }

    let desc = order.eq_ignore_ascii_case("desc");
    items.sort_by(|a, b| {
        // Always keep folders grouped before files
        match (a.is_dir, b.is_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        let cmp = match sort {
            "size" => a.size.cmp(&b.size).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            "modified" | "date" => a.modified_at.cmp(&b.modified_at),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if desc {
            cmp.reverse()
        } else {
            cmp
        }
    });

    Ok(items)
}

#[derive(Deserialize)]
pub struct ListFilesQuery {
    #[serde(default = "default_root_path")]
    pub path: String,
    #[serde(default = "default_sort")]
    pub sort: String,
    #[serde(default = "default_order")]
    pub order: String,
    pub search: Option<String>,
}

fn default_root_path() -> String {
    "/".to_string()
}
fn default_sort() -> String {
    "name".to_string()
}
fn default_order() -> String {
    "asc".to_string()
}

pub async fn list_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListFilesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (dir_canon, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
    if !dir_canon.is_dir() {
        return Err(AppError::bad_request("Path is not a directory"));
    }

    let items = read_directory_items(
        &root_canon,
        &dir_canon,
        &virtual_dir,
        &query.sort,
        &query.order,
        query.search.as_deref(),
    )?;
    let (total_bytes, free_bytes) = disk_space_info(&root_canon);

    Ok(Json(json!({
        "path": virtual_dir,
        "breadcrumbs": build_breadcrumbs(&virtual_dir, "Home"),
        "items": items,
        "storage": {
            "totalBytes": total_bytes,
            "freeBytes": free_bytes,
        },
    })))
}

#[derive(Deserialize)]
pub struct PathQuery {
    #[serde(default = "default_root_path")]
    pub path: String,
}

pub async fn list_folders(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PathQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (dir_canon, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
    if !dir_canon.is_dir() {
        return Err(AppError::bad_request("Path is not a directory"));
    }

    let items = read_directory_items(&root_canon, &dir_canon, &virtual_dir, "name", "asc", None)?;
    let folders: Vec<serde_json::Value> = items
        .into_iter()
        .filter(|i| i.is_dir)
        .map(|i| json!({ "name": i.name, "path": i.path }))
        .collect();

    let parent = if virtual_dir == "/" {
        None
    } else {
        let segs = parse_safe_segments(&virtual_dir)?;
        Some(segments_to_virtual_path(&segs[..segs.len() - 1]))
    };

    Ok(Json(json!({
        "path": virtual_dir,
        "parent": parent,
        "folders": folders,
    })))
}

#[derive(Deserialize)]
pub struct MkdirPayload {
    pub path: String,
    pub name: String,
}

pub async fn mkdir(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MkdirPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (_, target, virtual_path) =
        resolve_parent_and_new_name(&root_canon, &payload.path, &payload.name)?;
    if target.exists() {
        return Err(AppError::conflict("A file or folder with that name already exists"));
    }
    tokio::fs::create_dir(&target).await?;
    apply_ownership(&target, state.config.puid, state.config.pgid);

    Ok((StatusCode::CREATED, Json(json!({ "path": virtual_path }))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePayload {
    pub path: String,
    pub new_name: String,
}

pub async fn rename(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RenamePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, &payload.path)?;
    let segs = parse_safe_segments(&src_virtual)?;
    let parent_virtual = segments_to_virtual_path(&segs[..segs.len() - 1]);

    let (_, dst_path, dst_virtual) =
        resolve_parent_and_new_name(&root_canon, &parent_virtual, &payload.new_name)?;

    if src_path == dst_path {
        return Ok(Json(json!({ "path": dst_virtual })));
    }
    if dst_path.exists() {
        return Err(AppError::conflict("An item with the new name already exists"));
    }

    tokio::fs::rename(&src_path, &dst_path).await?;
    let _ = state
        .db
        .update_shares_path_prefix(&user.id, &src_virtual, &dst_virtual)
        .await;

    Ok(Json(json!({ "path": dst_virtual })))
}

#[derive(Deserialize)]
pub struct MultiTargetPayload {
    pub sources: Vec<String>,
    pub destination: String,
}

pub async fn move_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (dst_dir, dst_virtual_dir) = resolve_existing(&root_canon, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let mut moved = 0usize;
    for src_rel in &payload.sources {
        let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, src_rel)?;
        let file_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?
            .to_string();

        // Prevent moving a folder into itself or a descendant
        let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
        if dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix) {
            return Err(AppError::bad_request(
                "Cannot move a folder into itself or a subfolder",
            ));
        }

        let dst_path = dst_dir.join(&file_name);
        if src_path == dst_path {
            continue;
        }
        if dst_path.exists() {
            return Err(AppError::conflict(format!(
                "\"{file_name}\" already exists in destination"
            )));
        }

        move_path_safe(&src_path, &dst_path, &root_canon, state.config.puid, state.config.pgid).await?;
        let new_virtual = if dst_virtual_dir == "/" {
            format!("/{file_name}")
        } else {
            format!("{dst_virtual_dir}/{file_name}")
        };
        let _ = state
            .db
            .update_shares_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        moved += 1;
    }

    Ok(Json(json!({ "moved": moved })))
}

async fn move_path_safe(
    src: &Path,
    dst: &Path,
    root_canon: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<()> {
    match tokio::fs::rename(src, dst).await {
        Ok(()) => Ok(()),
        Err(e) if is_cross_device_error(&e) => {
            copy_recursive_safe(src, dst, root_canon, puid, pgid).await?;
            delete_no_follow(src).await?;
            Ok(())
        }
        Err(e) => Err(AppError::from(e)),
    }
}

pub fn is_cross_device_error(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        err.raw_os_error() == Some(libc::EXDEV)
    }
    #[cfg(not(unix))]
    {
        let _ = err;
        false
    }
}

fn unique_copy_name(dir: &Path, original: &str) -> String {
    let candidate = dir.join(original);
    if !candidate.exists() {
        return original.to_string();
    }
    let path = Path::new(original);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(original);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();

    for i in 1..=999 {
        let label = if i == 1 {
            format!("{stem} (copy){ext}")
        } else {
            format!("{stem} (copy {i}){ext}")
        };
        if !dir.join(&label).exists() {
            return label;
        }
    }
    format!("{stem}-{}{ext}", uuid::Uuid::new_v4())
}

pub async fn copy_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (dst_dir, dst_virtual_dir) = resolve_existing(&root_canon, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let mut copied = 0usize;
    for src_rel in &payload.sources {
        let (src_path, src_virtual) = resolve_existing(&root_canon, src_rel)?;
        let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
        if src_path.is_dir()
            && (dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix))
        {
            return Err(AppError::bad_request(
                "Cannot copy a folder into itself or a subfolder",
            ));
        }

        let orig_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?;
        let new_name = unique_copy_name(&dst_dir, orig_name);
        let dst_path = dst_dir.join(new_name);

        copy_recursive_safe(&src_path, &dst_path, &root_canon, state.config.puid, state.config.pgid).await?;
        copied += 1;
    }

    Ok(Json(json!({ "copied": copied })))
}

async fn copy_recursive_safe(
    src: &Path,
    dst: &Path,
    root_canon: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<()> {
    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((cur_src, cur_dst)) = stack.pop() {
        let sym_meta = tokio::fs::symlink_metadata(&cur_src).await?;
        let meta = if sym_meta.file_type().is_symlink() {
            if !is_symlink_within_root(root_canon, &cur_src) {
                continue;
            }
            tokio::fs::metadata(&cur_src).await?
        } else {
            sym_meta
        };

        if meta.is_dir() {
            tokio::fs::create_dir_all(&cur_dst).await?;
            apply_ownership(&cur_dst, puid, pgid);
            let mut rd = tokio::fs::read_dir(&cur_src).await?;
            while let Some(entry) = rd.next_entry().await? {
                let child_src = entry.path();
                let child_dst = cur_dst.join(entry.file_name());
                let is_symlink = entry.file_type().await.map(|t| t.is_symlink()).unwrap_or(false);
                if is_symlink && !is_symlink_within_root(root_canon, &child_src) {
                    continue;
                }
                stack.push((child_src, child_dst));
            }
        } else if meta.is_file() {
            tokio::fs::copy(&cur_src, &cur_dst).await?;
            apply_ownership(&cur_dst, puid, pgid);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct DeletePayload {
    pub paths: Vec<String>,
}

pub async fn delete_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<DeletePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let mut deleted = 0usize;
    for rel in &payload.paths {
        let (target, virtual_path) = resolve_existing_no_follow(&root_canon, rel)?;
        delete_no_follow(&target).await?;
        let _ = state
            .db
            .delete_shares_under_path(&user.id, &virtual_path)
            .await;
        deleted += 1;
    }

    Ok(Json(json!({ "deleted": deleted })))
}

async fn delete_no_follow(path: &Path) -> AppResult<()> {
    let meta = tokio::fs::symlink_metadata(path).await?;
    if meta.file_type().is_symlink() || meta.is_file() {
        tokio::fs::remove_file(path).await?;
    } else if meta.is_dir() {
        tokio::fs::remove_dir_all(path).await?;
    }
    Ok(())
}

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
    let mime = mime_guess::from_path(filename)
        .first_or_octet_stream()
        .to_string();
    let disp = content_disposition_header(if inline { "inline" } else { "attachment" }, filename);

    // Parse Range header (e.g. `bytes=0-1023`, `bytes=100-`, `bytes=-500`)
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
            h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")));
            h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&disp).unwrap_or_else(|_| HeaderValue::from_static("attachment")));
            h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            h.insert(header::CONTENT_LENGTH, HeaderValue::from_str(&chunk_len.to_string()).unwrap());
            h.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes {start}-{end}/{total_size}")).unwrap(),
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
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")));
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&disp).unwrap_or_else(|_| HeaderValue::from_static("attachment")));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from_str(&total_size.to_string()).unwrap());
    Ok(resp)
}

fn parse_byte_range(header_val: &str, total_size: u64) -> Option<(u64, u64)> {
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

pub async fn download_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PathQuery>,
) -> AppResult<Response> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (target, _) = resolve_existing(&root_canon, &query.path)?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download")
        .to_string();

    if target.is_dir() {
        return stream_zip_response(
            root_canon,
            vec![ZipSourceItem {
                fs_path: target,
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
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let (target, _) = resolve_existing(&root_canon, &query.path)?;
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
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    if payload.paths.is_empty() {
        return Err(AppError::bad_request("No paths selected for ZIP download"));
    }

    let mut sources = Vec::new();
    for rel in &payload.paths {
        let (target, _) = resolve_existing(&root_canon, rel)?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("archive")
            .to_string();
        sources.push(ZipSourceItem {
            is_dir: target.is_dir(),
            fs_path: target,
            zip_name: name,
        });
    }

    let archive_name = if sources.len() == 1 {
        format!("{}.zip", sources[0].zip_name)
    } else {
        "mydrive-download.zip".to_string()
    };

    stream_zip_response(root_canon, sources, archive_name)
}

pub fn stream_zip_response(
    root_canon: PathBuf,
    sources: Vec<ZipSourceItem>,
    archive_name: String,
) -> AppResult<Response> {
    let (mut writer, reader) = tokio::io::duplex(256 * 1024);

    tokio::spawn(async move {
        if let Err(err) = write_zip_stream(&mut writer, &root_canon, sources).await {
            tracing::warn!(error = %err, "ZIP stream terminated early");
        }
    });

    let stream = ReaderStream::with_capacity(reader, 64 * 1024);
    let disp = content_disposition_header("attachment", &archive_name);

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disp).unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    Ok(resp)
}
