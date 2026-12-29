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
use crate::security::access::{
    ensure_not_reserved_home_name, resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT,
};
use crate::security::path::{
    apply_ownership, ensure_root_canon, is_symlink_within_root, parse_safe_segments,
    resolve_existing, resolve_existing_no_follow, resolve_parent_and_new_name,
    segments_to_virtual_path,
};
use crate::security::quota::{enforce_user_quota, storage_info_json};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starred: Option<bool>,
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

fn build_shared_breadcrumbs(
    grant_id: &str,
    grant_name: &str,
    subpath: &str,
) -> Vec<BreadcrumbItem> {
    let mut crumbs = vec![
        BreadcrumbItem {
            name: "Shared with me".to_string(),
            path: format!("/{SHARED_ROOT_SEGMENT}"),
        },
        BreadcrumbItem {
            name: grant_name.to_string(),
            path: format!("/{SHARED_ROOT_SEGMENT}/{grant_id}"),
        },
    ];
    let mut running = format!("/{SHARED_ROOT_SEGMENT}/{grant_id}");
    for seg in subpath.split('/').filter(|s| !s.is_empty()) {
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
    let search_lower = search
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let mut items = Vec::new();

    for entry in std::fs::read_dir(dir_canon)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().to_string();

        if name.starts_with(".ferrodrive-tmp-") {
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
            permission: None,
            shared_by: None,
            grant_id: None,
            starred: None,
        });
    }

    sort_file_entries(&mut items, sort, order);
    Ok(items)
}

fn sort_file_entries(items: &mut [FileEntryDto], sort: &str, order: &str) {
    let desc = order.eq_ignore_ascii_case("desc");
    items.sort_by(|a, b| {
        match (a.is_dir, b.is_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }
        let cmp = match sort {
            "size" => a
                .size
                .cmp(&b.size)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            "modified" | "date" => a.modified_at.cmp(&b.modified_at),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if desc {
            cmp.reverse()
        } else {
            cmp
        }
    });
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
    let scope = resolve_virtual_scope(&state, &user, &query.path).await?;
    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &home_root).await;

    match scope {
        ResolvedScope::Home { root_canon } => {
            let (dir_canon, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
            if !dir_canon.is_dir() {
                return Err(AppError::bad_request("Path is not a directory"));
            }
            let mut items = read_directory_items(
                &root_canon,
                &dir_canon,
                &virtual_dir,
                &query.sort,
                &query.order,
                query.search.as_deref(),
            )?;
            let stars: std::collections::HashSet<String> = state
                .db
                .list_stars(&user.id)
                .await
                .unwrap_or_default()
                .into_iter()
                .collect();
            for item in &mut items {
                item.starred = Some(stars.contains(&item.path));
            }
            Ok(Json(json!({
                "path": virtual_dir,
                "scope": "home",
                "permission": "owner",
                "breadcrumbs": build_breadcrumbs(&virtual_dir, "My Home"),
                "items": items,
                "storage": storage,
            })))
        }
        ResolvedScope::SharedVirtualRoot => {
            let grants = state.db.list_grants_for_grantee(&user.id).await?;
            let search_lower = query
                .search
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());

            let mut items = Vec::new();
            for item in grants {
                let g = item.grant;
                let Ok(Some(owner)) = state.db.find_user_by_id(&g.owner_id).await else {
                    continue;
                };
                if owner.disabled {
                    continue;
                }
                let Ok(owner_root) = ensure_root_canon(
                    &user_root_dir(&state.config, &owner),
                    state.config.puid,
                    state.config.pgid,
                ) else {
                    continue;
                };
                let Ok((target, _)) = resolve_existing(&owner_root, &g.file_path) else {
                    continue;
                };
                let Ok(meta) = std::fs::metadata(&target) else {
                    continue;
                };
                let name = target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Shared item")
                    .to_string();

                if let Some(ref q) = search_lower {
                    if !name.to_lowercase().contains(q) {
                        continue;
                    }
                }

                let is_dir = meta.is_dir();
                let (mime_type, extension, category) = classify_file(&name, is_dir);
                items.push(FileEntryDto {
                    name,
                    path: format!("/{SHARED_ROOT_SEGMENT}/{}", g.id),
                    is_dir,
                    size: if is_dir { 0 } else { meta.len() },
                    modified_at: format_system_time(meta.modified()),
                    mime_type,
                    extension,
                    category,
                    permission: Some(g.permission),
                    shared_by: Some(item.owner_display_name),
                    grant_id: Some(g.id),
                    starred: None,
                });
            }

            sort_file_entries(&mut items, &query.sort, &query.order);
            Ok(Json(json!({
                "path": format!("/{SHARED_ROOT_SEGMENT}"),
                "scope": "shared_root",
                "permission": "viewer",
                "breadcrumbs": [{ "name": "Shared with me", "path": format!("/{SHARED_ROOT_SEGMENT}") }],
                "items": items,
                "storage": storage,
            })))
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Shared item is not a directory"));
            }
            let (dir_canon, clean_sub) = resolve_existing(&grant_target_canon, &subpath)?;
            if !dir_canon.is_dir() {
                return Err(AppError::bad_request("Path is not a directory"));
            }
            let virtual_prefix = if clean_sub == "/" {
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id)
            } else {
                format!("/{SHARED_ROOT_SEGMENT}/{}{clean_sub}", grant.id)
            };
            let mut items = read_directory_items(
                &grant_target_canon,
                &dir_canon,
                &virtual_prefix,
                &query.sort,
                &query.order,
                query.search.as_deref(),
            )?;
            for item in &mut items {
                item.permission = Some(permission.as_str().to_string());
                item.shared_by = Some(owner.display_name.clone());
                item.grant_id = Some(grant.id.clone());
            }
            let grant_name = grant_target_canon
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Shared folder");

            Ok(Json(json!({
                "path": virtual_prefix,
                "scope": "shared_item",
                "permission": permission.as_str(),
                "sharedBy": owner.display_name,
                "breadcrumbs": build_shared_breadcrumbs(&grant.id, grant_name, &clean_sub),
                "items": items,
                "storage": storage,
            })))
        }
    }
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
#[serde(rename_all = "camelCase")]
pub struct CreateFilePayload {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub content: String,
}

pub async fn create_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateFilePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if payload.content.len() > MAX_EDITABLE_BYTES {
        return Err(AppError::bad_request(
            "File content exceeds the 5 MB inline editor limit",
        ));
    }

    let (
        base_canon,
        rel_parent,
        virtual_base_prefix,
        is_home,
        perm_opt,
        shared_by,
        grant_id,
        quota_owner,
    ) = match resolve_virtual_scope(&state, &user, &payload.path).await? {
        ResolvedScope::Home { root_canon } => {
            ensure_not_reserved_home_name(&payload.path, &payload.name)?;
            (
                root_canon,
                payload.path.clone(),
                String::new(),
                true,
                Some("owner".to_string()),
                None,
                None,
                user.clone(),
            )
        }
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot create files directly inside Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a folder"));
            }
            (
                grant_target_canon,
                subpath,
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id),
                false,
                Some(permission.as_str().to_string()),
                Some(owner.display_name.clone()),
                Some(grant.id),
                (*owner).clone(),
            )
        }
    };

    enforce_user_quota(&state, &quota_owner, payload.content.len() as u64).await?;

    let (_, target, rel_created) =
        resolve_parent_and_new_name(&base_canon, &rel_parent, &payload.name)?;

    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::conflict("A file or folder with that name already exists")
            } else {
                AppError::from(e)
            }
        })?;
    if let Err(err) = async {
        file.write_all(payload.content.as_bytes()).await?;
        file.flush().await?;
        Ok::<(), std::io::Error>(())
    }
    .await
    {
        let _ = tokio::fs::remove_file(&target).await;
        return Err(AppError::from(err));
    }
    drop(file);
    apply_ownership(&target, state.config.puid, state.config.pgid);

    let meta = tokio::fs::metadata(&target).await?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&payload.name)
        .to_string();
    let (mime_type, extension, category) = classify_file(&name, false);
    let full_virtual = if virtual_base_prefix.is_empty() {
        rel_created
    } else {
        format!("{virtual_base_prefix}{rel_created}")
    };

    let entry = FileEntryDto {
        name,
        path: full_virtual,
        is_dir: false,
        size: meta.len(),
        modified_at: format_system_time(meta.modified()),
        mime_type,
        extension,
        category,
        permission: perm_opt,
        shared_by,
        grant_id,
        starred: if is_home { Some(false) } else { None },
    };

    Ok((StatusCode::CREATED, Json(entry)))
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
    let scope = resolve_virtual_scope(&state, &user, &payload.path).await?;

    let (base_canon, rel_parent, virtual_base_prefix) = match scope {
        ResolvedScope::Home { root_canon } => {
            ensure_not_reserved_home_name(&payload.path, &payload.name)?;
            (root_canon, payload.path.clone(), String::new())
        }
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot create folders directly inside Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant,
            grant_target_canon,
            subpath,
            permission,
            ..
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a folder"));
            }
            (
                grant_target_canon,
                subpath,
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id),
            )
        }
    };

    let (_, target, rel_created) =
        resolve_parent_and_new_name(&base_canon, &rel_parent, &payload.name)?;
    if target.exists() {
        return Err(AppError::conflict(
            "A file or folder with that name already exists",
        ));
    }
    tokio::fs::create_dir(&target).await?;
    apply_ownership(&target, state.config.puid, state.config.pgid);

    let full_virtual = if virtual_base_prefix.is_empty() {
        rel_created
    } else {
        format!("{virtual_base_prefix}{rel_created}")
    };
    Ok((StatusCode::CREATED, Json(json!({ "path": full_virtual }))))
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
    let scope = resolve_virtual_scope(&state, &user, &payload.path).await?;

    match scope {
        ResolvedScope::Home { root_canon } => {
            let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, &payload.path)?;
            let segs = parse_safe_segments(&src_virtual)?;
            let parent_virtual = segments_to_virtual_path(&segs[..segs.len() - 1]);
            ensure_not_reserved_home_name(&parent_virtual, &payload.new_name)?;

            let (_, dst_path, dst_virtual) =
                resolve_parent_and_new_name(&root_canon, &parent_virtual, &payload.new_name)?;

            if src_path == dst_path {
                return Ok(Json(json!({ "path": dst_virtual })));
            }
            if dst_path.exists() {
                return Err(AppError::conflict(
                    "An item with the new name already exists",
                ));
            }

            tokio::fs::rename(&src_path, &dst_path).await?;
            let _ = state
                .db
                .update_shares_path_prefix(&user.id, &src_virtual, &dst_virtual)
                .await;
            let _ = state
                .db
                .update_grants_path_prefix(&user.id, &src_virtual, &dst_virtual)
                .await;

            Ok(Json(json!({ "path": dst_virtual })))
        }
        ResolvedScope::SharedVirtualRoot => {
            Err(AppError::forbidden("Cannot rename Shared with me"))
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden("Read-only access to this shared item"));
            }
            if subpath == "/" {
                return Err(AppError::forbidden(
                    "Only the owner can rename the shared root item",
                ));
            }
            let (src_path, src_rel) = resolve_existing_no_follow(&grant_target_canon, &subpath)?;
            let segs = parse_safe_segments(&src_rel)?;
            let parent_rel = segments_to_virtual_path(&segs[..segs.len() - 1]);
            let (_, dst_path, dst_rel) =
                resolve_parent_and_new_name(&grant_target_canon, &parent_rel, &payload.new_name)?;

            if src_path == dst_path {
                return Ok(Json(json!({
                    "path": format!("/{SHARED_ROOT_SEGMENT}/{}{dst_rel}", grant.id)
                })));
            }
            if dst_path.exists() {
                return Err(AppError::conflict(
                    "An item with the new name already exists",
                ));
            }

            tokio::fs::rename(&src_path, &dst_path).await?;

            // Keep owner's share/grant paths in sync if nested items were shared
            let owner_old = format!("{}{src_rel}", grant.file_path.trim_end_matches('/'));
            let owner_new = format!("{}{dst_rel}", grant.file_path.trim_end_matches('/'));
            let _ = state
                .db
                .update_shares_path_prefix(&owner.id, &owner_old, &owner_new)
                .await;
            let _ = state
                .db
                .update_grants_path_prefix(&owner.id, &owner_old, &owner_new)
                .await;

            Ok(Json(json!({
                "path": format!("/{SHARED_ROOT_SEGMENT}/{}{dst_rel}", grant.id)
            })))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictStrategy {
    Fail,
    Overwrite,
    KeepBoth,
    Skip,
}

impl ConflictStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            ConflictStrategy::Fail => "fail",
            ConflictStrategy::Overwrite => "overwrite",
            ConflictStrategy::KeepBoth => "keep_both",
            ConflictStrategy::Skip => "skip",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw.trim().to_lowercase().as_str() {
            "fail" => ConflictStrategy::Fail,
            "keep_both" => ConflictStrategy::KeepBoth,
            "skip" => ConflictStrategy::Skip,
            _ => ConflictStrategy::Overwrite,
        }
    }
}

#[derive(Deserialize)]
pub struct CheckConflictsPayload {
    pub destination: String,
    pub names: Vec<String>,
}

pub async fn check_conflicts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CheckConflictsPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (base_canon, rel_dir) = match resolve_virtual_scope(&state, &user, &payload.destination)
        .await?
    {
        ResolvedScope::Home { root_canon } => resolve_existing(&root_canon, &payload.destination)?,
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::forbidden(
                "Cannot write directly into Shared with me",
            ));
        }
        ResolvedScope::SharedGrant {
            grant_target_canon,
            subpath,
            permission,
            ..
        } => {
            if !permission.can_write() {
                return Err(AppError::forbidden(
                    "Read-only access to this shared folder",
                ));
            }
            if !grant_target_canon.is_dir() {
                return Err(AppError::bad_request("Target is not a directory"));
            }
            resolve_existing(&grant_target_canon, &subpath)?
        }
    };

    if !base_canon.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }
    let _ = rel_dir;

    let mut conflicts = Vec::new();
    for raw_name in payload.names.iter().take(1_000) {
        let Ok(segs) = parse_safe_segments(raw_name) else {
            continue;
        };
        if segs.is_empty() {
            continue;
        }
        let mut candidate = base_canon.clone();
        let mut escaped = false;
        for seg in &segs {
            candidate.push(seg);
            if !candidate.starts_with(&base_canon) {
                escaped = true;
                break;
            }
        }
        if escaped {
            continue;
        }
        if let Ok(sym_meta) = std::fs::symlink_metadata(&candidate) {
            let meta = if sym_meta.file_type().is_symlink() {
                std::fs::metadata(&candidate).unwrap_or(sym_meta)
            } else {
                sym_meta
            };
            let is_dir = meta.is_dir();
            conflicts.push(json!({
                "name": raw_name,
                "isDir": is_dir,
                "size": if is_dir { 0 } else { meta.len() },
                "modifiedAt": format_system_time(meta.modified()),
            }));
        }
    }

    Ok(Json(json!({ "conflicts": conflicts })))
}

#[derive(Deserialize)]
pub struct MultiTargetPayload {
    pub sources: Vec<String>,
    pub destination: String,
    #[serde(default)]
    pub conflict: Option<ConflictStrategy>,
}

pub async fn move_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    let strategy = payload.conflict.unwrap_or(ConflictStrategy::Fail);

    let dst_scope = resolve_virtual_scope(&state, &user, &payload.destination).await?;
    if !matches!(dst_scope, ResolvedScope::Home { .. }) {
        return Err(AppError::forbidden(
            "Moving items into or out of shared folders is not supported (use Copy instead)",
        ));
    }

    let (dst_dir, dst_virtual_dir) = resolve_existing(&root_canon, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let mut moved = 0usize;
    let mut skipped = 0usize;
    for src_rel in &payload.sources {
        let src_scope = resolve_virtual_scope(&state, &user, src_rel).await?;
        if !matches!(src_scope, ResolvedScope::Home { .. }) {
            return Err(AppError::forbidden(
                "Only items inside your own Home can be moved",
            ));
        }

        let (src_path, src_virtual) = resolve_existing_no_follow(&root_canon, src_rel)?;
        let file_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?
            .to_string();

        ensure_not_reserved_home_name(&dst_virtual_dir, &file_name)?;

        let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
        if dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix) {
            return Err(AppError::bad_request(
                "Cannot move a folder into itself or a subfolder",
            ));
        }

        let mut final_name = file_name.clone();
        let mut dst_path = dst_dir.join(&final_name);
        if src_path == dst_path {
            continue;
        }
        if std::fs::symlink_metadata(&dst_path).is_ok() {
            match strategy {
                ConflictStrategy::Fail => {
                    return Err(AppError::conflict(format!(
                        "\"{file_name}\" already exists in destination"
                    )));
                }
                ConflictStrategy::Skip => {
                    skipped += 1;
                    continue;
                }
                ConflictStrategy::KeepBoth => {
                    final_name = unique_numbered_name(&dst_dir, &file_name);
                    dst_path = dst_dir.join(&final_name);
                }
                ConflictStrategy::Overwrite => {
                    let src_is_dir = tokio::fs::symlink_metadata(&src_path)
                        .await
                        .map(|m| m.is_dir() && !m.file_type().is_symlink())
                        .unwrap_or(false);
                    let dst_is_dir = tokio::fs::symlink_metadata(&dst_path)
                        .await
                        .map(|m| m.is_dir() && !m.file_type().is_symlink())
                        .unwrap_or(false);
                    if src_is_dir != dst_is_dir {
                        return Err(AppError::conflict(format!(
                            "Cannot overwrite \"{file_name}\": type mismatch between file and folder"
                        )));
                    }
                    let existing_virtual = if dst_virtual_dir == "/" {
                        format!("/{final_name}")
                    } else {
                        format!("{dst_virtual_dir}/{final_name}")
                    };
                    delete_no_follow(&dst_path).await?;
                    let _ = state
                        .db
                        .delete_shares_under_path(&user.id, &existing_virtual)
                        .await;
                    let _ = state
                        .db
                        .delete_grants_under_path(&user.id, &existing_virtual)
                        .await;
                    let _ = state
                        .db
                        .delete_stars_under_path(&user.id, &existing_virtual)
                        .await;
                }
            }
        }

        move_path_safe(
            &src_path,
            &dst_path,
            &root_canon,
            state.config.puid,
            state.config.pgid,
        )
        .await?;
        let new_virtual = if dst_virtual_dir == "/" {
            format!("/{final_name}")
        } else {
            format!("{dst_virtual_dir}/{final_name}")
        };
        let _ = state
            .db
            .update_shares_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        let _ = state
            .db
            .update_grants_path_prefix(&user.id, &src_virtual, &new_virtual)
            .await;
        moved += 1;
    }

    Ok(Json(json!({ "moved": moved, "skipped": skipped })))
}

pub(crate) async fn move_path_safe(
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

pub fn unique_numbered_name(dir: &Path, original: &str) -> String {
    if std::fs::symlink_metadata(dir.join(original)).is_err() {
        return original.to_string();
    }
    let (stem, ext) = if let Some(dot_idx) = original.rfind('.') {
        if dot_idx == 0 {
            (original, "")
        } else {
            (&original[..dot_idx], &original[dot_idx..])
        }
    } else {
        (original, "")
    };

    for i in 1..=9999 {
        let label = format!("{stem} ({i}){ext}");
        if std::fs::symlink_metadata(dir.join(&label)).is_err() {
            return label;
        }
    }
    format!("{stem}-{}{ext}", uuid::Uuid::new_v4())
}

fn unique_copy_name(dir: &Path, original: &str) -> String {
    unique_numbered_name(dir, original)
}

pub async fn copy_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<MultiTargetPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let strategy = payload.conflict.unwrap_or(ConflictStrategy::KeepBoth);

    let dst_scope = resolve_virtual_scope(&state, &user, &payload.destination).await?;
    if !matches!(dst_scope, ResolvedScope::Home { .. }) {
        return Err(AppError::forbidden(
            "Destination must be inside your own Home directory",
        ));
    }

    let (dst_dir, dst_virtual_dir) = resolve_existing(&home_root, &payload.destination)?;
    if !dst_dir.is_dir() {
        return Err(AppError::bad_request("Destination is not a directory"));
    }

    let mut copied = 0usize;
    let mut skipped = 0usize;
    for src_rel in &payload.sources {
        // Copying FROM a shared item (even as Viewer) INTO your own Home IS allowed!
        let (src_root, src_path, is_same_home, src_virtual) =
            match resolve_virtual_scope(&state, &user, src_rel).await? {
                ResolvedScope::Home { root_canon } => {
                    let (p, v) = resolve_existing(&root_canon, src_rel)?;
                    (root_canon, p, true, v)
                }
                ResolvedScope::SharedVirtualRoot => {
                    return Err(AppError::bad_request("Cannot copy the virtual Shared root"));
                }
                ResolvedScope::SharedGrant {
                    grant_target_canon,
                    subpath,
                    ..
                } => {
                    let (p, _) = resolve_existing(&grant_target_canon, &subpath)?;
                    (grant_target_canon, p, false, String::new())
                }
            };

        if is_same_home && src_path.is_dir() {
            let src_prefix = format!("{}/", src_virtual.trim_end_matches('/'));
            if dst_virtual_dir == src_virtual || dst_virtual_dir.starts_with(&src_prefix) {
                return Err(AppError::bad_request(
                    "Cannot copy a folder into itself or a subfolder",
                ));
            }
        }

        let orig_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::bad_request("Invalid source name"))?;
        ensure_not_reserved_home_name(&dst_virtual_dir, orig_name)?;

        let direct_dst = dst_dir.join(orig_name);
        let new_name = if std::fs::symlink_metadata(&direct_dst).is_ok() {
            match strategy {
                ConflictStrategy::Fail => {
                    return Err(AppError::conflict(format!(
                        "\"{orig_name}\" already exists in destination"
                    )));
                }
                ConflictStrategy::Skip => {
                    skipped += 1;
                    continue;
                }
                ConflictStrategy::KeepBoth => unique_copy_name(&dst_dir, orig_name),
                ConflictStrategy::Overwrite => {
                    if src_path == direct_dst {
                        skipped += 1;
                        continue;
                    }
                    let src_is_dir = src_path.is_dir();
                    let dst_is_dir = direct_dst.is_dir();
                    if src_is_dir != dst_is_dir {
                        return Err(AppError::conflict(format!(
                            "Cannot overwrite \"{orig_name}\": type mismatch between file and folder"
                        )));
                    }
                    delete_no_follow(&direct_dst).await?;
                    orig_name.to_string()
                }
            }
        } else {
            orig_name.to_string()
        };
        let dst_path = dst_dir.join(new_name);
        let add_bytes = crate::routes::trash::entry_disk_size(&src_path);
        enforce_user_quota(&state, &user, add_bytes).await?;

        copy_recursive_safe(
            &src_path,
            &dst_path,
            &src_root,
            state.config.puid,
            state.config.pgid,
        )
        .await?;
        copied += 1;
    }

    Ok(Json(json!({ "copied": copied, "skipped": skipped })))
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
                let is_symlink = entry
                    .file_type()
                    .await
                    .map(|t| t.is_symlink())
                    .unwrap_or(false);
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
    #[serde(default)]
    pub permanent: bool,
}

pub async fn delete_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<DeletePayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;

    let mut deleted = 0usize;
    for rel in &payload.paths {
        match resolve_virtual_scope(&state, &user, rel).await? {
            ResolvedScope::Home { root_canon } => {
                let (target, virtual_path) = resolve_existing_no_follow(&root_canon, rel)?;
                if payload.permanent {
                    delete_no_follow(&target).await?;
                    let _ = state
                        .db
                        .delete_shares_under_path(&user.id, &virtual_path)
                        .await;
                    let _ = state
                        .db
                        .delete_grants_under_path(&user.id, &virtual_path)
                        .await;
                    let _ = state
                        .db
                        .delete_stars_under_path(&user.id, &virtual_path)
                        .await;
                } else {
                    crate::routes::trash::move_to_user_trash(
                        &state,
                        &user,
                        &target,
                        &root_canon,
                        &virtual_path,
                    )
                    .await?;
                }
                deleted += 1;
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::forbidden("Cannot delete Shared with me"));
            }
            ResolvedScope::SharedGrant {
                grant,
                owner,
                grant_target_canon,
                subpath,
                permission,
            } => {
                if subpath == "/" {
                    // Deleting the top-level shared item removes your grant ("leave share") without touching owner's file!
                    state.db.delete_file_grant(&grant.id).await?;
                    deleted += 1;
                } else {
                    if !permission.can_write() {
                        return Err(AppError::forbidden(
                            "Read-only access to this shared folder",
                        ));
                    }
                    let (target, rel_inside) =
                        resolve_existing_no_follow(&grant_target_canon, &subpath)?;
                    let owner_path =
                        format!("{}{rel_inside}", grant.file_path.trim_end_matches('/'));
                    if payload.permanent {
                        delete_no_follow(&target).await?;
                        let _ = state
                            .db
                            .delete_shares_under_path(&owner.id, &owner_path)
                            .await;
                        let _ = state
                            .db
                            .delete_grants_under_path(&owner.id, &owner_path)
                            .await;
                        let _ = state
                            .db
                            .delete_stars_under_path(&owner.id, &owner_path)
                            .await;
                    } else {
                        crate::routes::trash::move_to_user_trash(
                            &state,
                            &owner,
                            &target,
                            &grant_target_canon,
                            &owner_path,
                        )
                        .await?;
                    }
                    deleted += 1;
                }
            }
        }
    }

    if deleted > 0 {
        let action = if payload.permanent {
            "files.delete_permanent"
        } else {
            "files.trash"
        };
        let target_label = if payload.paths.len() == 1 {
            payload.paths[0].as_str()
        } else {
            "multiple"
        };
        state
            .record_audit(
                Some(&user),
                &user.username,
                action,
                target_label,
                &format!("{deleted} item(s)"),
                &headers,
            )
            .await;
    }

    Ok(Json(json!({
        "deleted": deleted,
        "trashed": !payload.permanent,
    })))
}

pub async fn delete_no_follow(path: &Path) -> AppResult<()> {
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

const MAX_WALK_ENTRIES: usize = 5_000;
const MAX_EDITABLE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Deserialize)]
pub struct SearchFilesQuery {
    pub q: String,
    #[serde(default = "default_root_path")]
    pub path: String,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

fn default_search_limit() -> usize {
    100
}

pub async fn search_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchFilesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let q_trimmed = query.q.trim();
    if q_trimmed.is_empty() {
        return Err(AppError::bad_request("Search query cannot be empty"));
    }
    let q_lower = q_trimmed.to_lowercase();
    let limit = query.limit.clamp(1, 200);

    let home_root = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &home_root).await;

    let (guard_root, start_dir, virtual_prefix, base_path, perm_opt, shared_by, grant_id, is_home) =
        match resolve_virtual_scope(&state, &user, &query.path).await? {
            ResolvedScope::Home { root_canon } => {
                let (dir_canon, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
                let effective = if dir_canon.is_dir() {
                    (dir_canon, virtual_dir)
                } else {
                    (root_canon.clone(), "/".to_string())
                };
                (
                    root_canon,
                    effective.0,
                    effective.1.clone(),
                    effective.1,
                    None,
                    None,
                    None,
                    true,
                )
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::bad_request(
                    "Select My Home or a specific shared folder to search recursively",
                ));
            }
            ResolvedScope::SharedGrant {
                grant,
                owner,
                grant_target_canon,
                subpath,
                permission,
            } => {
                if !grant_target_canon.is_dir() {
                    return Err(AppError::bad_request("Shared item is not a directory"));
                }
                let (dir_canon, clean_sub) = resolve_existing(&grant_target_canon, &subpath)?;
                if !dir_canon.is_dir() {
                    return Err(AppError::bad_request("Path is not a directory"));
                }
                let prefix = if clean_sub == "/" {
                    format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id)
                } else {
                    format!("/{SHARED_ROOT_SEGMENT}/{}{clean_sub}", grant.id)
                };
                (
                    grant_target_canon,
                    dir_canon,
                    prefix.clone(),
                    prefix,
                    Some(permission.as_str().to_string()),
                    Some(owner.display_name),
                    Some(grant.id),
                    false,
                )
            }
        };

    let stars: std::collections::HashSet<String> = if is_home {
        state
            .db
            .list_stars(&user.id)
            .await
            .unwrap_or_default()
            .into_iter()
            .collect()
    } else {
        std::collections::HashSet::new()
    };

    let mut stack = vec![(start_dir, virtual_prefix)];
    let mut items = Vec::new();
    let mut visited = 0usize;
    let mut truncated = false;

    'walk: while let Some((cur_dir, cur_virtual)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > MAX_WALK_ENTRIES {
                truncated = true;
                break 'walk;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".ferrodrive-tmp-") {
                continue;
            }
            let entry_path = entry.path();
            let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path) else {
                continue;
            };
            let is_symlink = sym_meta.file_type().is_symlink();
            let meta = if is_symlink {
                if !is_symlink_within_root(&guard_root, &entry_path) {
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
            let vpath = if cur_virtual == "/" {
                format!("/{name}")
            } else {
                format!("{cur_virtual}/{name}")
            };

            if name.to_lowercase().contains(&q_lower) {
                let (mime_type, extension, category) = classify_file(&name, is_dir);
                items.push(FileEntryDto {
                    name,
                    starred: if is_home {
                        Some(stars.contains(&vpath))
                    } else {
                        None
                    },
                    path: vpath.clone(),
                    is_dir,
                    size: if is_dir { 0 } else { meta.len() },
                    modified_at: format_system_time(meta.modified()),
                    mime_type,
                    extension,
                    category,
                    permission: perm_opt.clone(),
                    shared_by: shared_by.clone(),
                    grant_id: grant_id.clone(),
                });
                if items.len() >= limit {
                    truncated = true;
                    break 'walk;
                }
            }

            if is_dir && !is_symlink {
                stack.push((entry_path, vpath));
            }
        }
    }

    sort_file_entries(&mut items, "name", "asc");
    Ok(Json(json!({
        "query": q_trimmed,
        "basePath": base_path,
        "scope": "search",
        "items": items,
        "truncated": truncated,
        "storage": storage,
    })))
}

#[derive(Deserialize)]
pub struct RecentFilesQuery {
    #[serde(default = "default_recent_limit")]
    pub limit: usize,
}

fn default_recent_limit() -> usize {
    50
}

pub async fn list_recent_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<RecentFilesQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let limit = query.limit.clamp(1, 200);
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &root_canon).await;
    let stars: std::collections::HashSet<String> = state
        .db
        .list_stars(&user.id)
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut stack = vec![(root_canon.clone(), "/".to_string())];
    let mut items = Vec::new();
    let mut visited = 0usize;

    'walk: while let Some((cur_dir, cur_virtual)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > MAX_WALK_ENTRIES {
                break 'walk;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".ferrodrive-tmp-") {
                continue;
            }
            let entry_path = entry.path();
            let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path) else {
                continue;
            };
            let is_symlink = sym_meta.file_type().is_symlink();
            let meta = if is_symlink {
                if !is_symlink_within_root(&root_canon, &entry_path) {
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
            let vpath = if cur_virtual == "/" {
                format!("/{name}")
            } else {
                format!("{cur_virtual}/{name}")
            };

            if is_dir {
                if !is_symlink {
                    stack.push((entry_path, vpath));
                }
            } else {
                let (mime_type, extension, category) = classify_file(&name, false);
                items.push(FileEntryDto {
                    name,
                    starred: Some(stars.contains(&vpath)),
                    path: vpath,
                    is_dir: false,
                    size: meta.len(),
                    modified_at: format_system_time(meta.modified()),
                    mime_type,
                    extension,
                    category,
                    permission: None,
                    shared_by: None,
                    grant_id: None,
                });
            }
        }
    }

    items.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
    items.truncate(limit);

    Ok(Json(json!({
        "path": "/@recent",
        "scope": "recent",
        "permission": "owner",
        "breadcrumbs": [{ "name": "Recent", "path": "/@recent" }],
        "items": items,
        "storage": storage,
    })))
}

pub async fn list_starred_files(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let storage = storage_info_json(&state, &user, &root_canon).await;
    let star_paths = state.db.list_stars(&user.id).await?;

    let mut items = Vec::new();
    for raw_path in star_paths {
        let Ok((target, virtual_path)) = resolve_existing(&root_canon, &raw_path) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&target) else {
            continue;
        };
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&virtual_path)
            .to_string();
        let is_dir = meta.is_dir();
        let (mime_type, extension, category) = classify_file(&name, is_dir);
        items.push(FileEntryDto {
            name,
            path: virtual_path,
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified_at: format_system_time(meta.modified()),
            mime_type,
            extension,
            category,
            permission: None,
            shared_by: None,
            grant_id: None,
            starred: Some(true),
        });
    }

    Ok(Json(json!({
        "path": "/@starred",
        "scope": "starred",
        "permission": "owner",
        "breadcrumbs": [{ "name": "Starred", "path": "/@starred" }],
        "items": items,
        "storage": storage,
    })))
}

#[derive(Deserialize)]
pub struct StarPayload {
    pub path: String,
}

pub async fn star_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<StarPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let (_, virtual_path) = resolve_existing(&root_canon, &payload.path)?;
    if virtual_path == "/" {
        return Err(AppError::bad_request("Cannot star the root directory"));
    }
    state
        .db
        .add_star(&user.id, &virtual_path, &Utc::now().to_rfc3339())
        .await?;
    Ok(Json(
        json!({ "ok": true, "path": virtual_path, "starred": true }),
    ))
}

pub async fn unstar_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<StarPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let segs = parse_safe_segments(&payload.path)?;
    let virtual_path = segments_to_virtual_path(&segs);
    state.db.remove_star(&user.id, &virtual_path).await?;
    Ok(Json(
        json!({ "ok": true, "path": virtual_path, "starred": false }),
    ))
}

#[derive(Deserialize)]
pub struct SaveContentPayload {
    pub path: String,
    pub content: String,
}

pub async fn save_file_content(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SaveContentPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    if payload.content.len() > MAX_EDITABLE_BYTES {
        return Err(AppError::bad_request(
            "File content exceeds the 5 MB inline editor limit",
        ));
    }

    let (target, virtual_path, quota_owner) =
        match resolve_virtual_scope(&state, &user, &payload.path).await? {
            ResolvedScope::Home { root_canon } => {
                let (t, v) = resolve_existing(&root_canon, &payload.path)?;
                (t, v, user.clone())
            }
            ResolvedScope::SharedVirtualRoot => {
                return Err(AppError::forbidden("Cannot edit items at shared root"));
            }
            ResolvedScope::SharedGrant {
                owner,
                grant_target_canon,
                subpath,
                permission,
                ..
            } => {
                if !permission.can_write() {
                    return Err(AppError::forbidden("Read-only access to this shared file"));
                }
                let (t, _) = resolve_existing(&grant_target_canon, &subpath)?;
                (t, payload.path.clone(), (*owner).clone())
            }
        };

    let meta = tokio::fs::metadata(&target).await?;
    if !meta.is_file() {
        return Err(AppError::bad_request("Target path is not a regular file"));
    }

    let delta = (payload.content.len() as u64).saturating_sub(meta.len());
    enforce_user_quota(&state, &quota_owner, delta).await?;

    let parent = target
        .parent()
        .ok_or_else(|| AppError::bad_request("Invalid target file path"))?;
    let tmp_path = parent.join(format!(".ferrodrive-tmp-edit-{}", uuid::Uuid::new_v4()));

    let write_res = async {
        tokio::fs::write(&tmp_path, payload.content.as_bytes()).await?;
        apply_ownership(&tmp_path, state.config.puid, state.config.pgid);
        tokio::fs::rename(&tmp_path, &target).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;

    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(AppError::from(err));
    }

    let updated_meta = tokio::fs::metadata(&target).await?;
    Ok(Json(json!({
        "ok": true,
        "path": virtual_path,
        "size": updated_meta.len(),
        "modifiedAt": format_system_time(updated_meta.modified()),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unique_numbered_name() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();

        assert_eq!(unique_numbered_name(dir, "report.pdf"), "report.pdf");
        std::fs::write(dir.join("report.pdf"), b"1").unwrap();
        assert_eq!(unique_numbered_name(dir, "report.pdf"), "report (1).pdf");
        std::fs::write(dir.join("report (1).pdf"), b"2").unwrap();
        assert_eq!(unique_numbered_name(dir, "report.pdf"), "report (2).pdf");

        std::fs::write(dir.join(".env"), b"A=1").unwrap();
        assert_eq!(unique_numbered_name(dir, ".env"), ".env (1)");

        std::fs::create_dir(dir.join("Docs")).unwrap();
        assert_eq!(unique_numbered_name(dir, "Docs"), "Docs (1)");
    }
}
