mod content_search;
mod details;
mod discovery;
mod mutations;
mod transfer;

pub use details::*;
pub use discovery::*;
pub use mutations::*;
pub use transfer::*;

use std::path::Path;
use std::time::SystemTime;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::{get_authenticated_user, user_root_dir};
use crate::error::{AppError, AppResult};
use crate::security::access::{resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT};
use crate::security::path::{
    ensure_root_canon, is_symlink_within_root, parse_safe_segments, resolve_existing,
    segments_to_virtual_path,
};
use crate::security::quota::storage_info_json;
use crate::state::AppState;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_line: Option<usize>,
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
            snippet: None,
            match_line: None,
        });
    }

    sort_file_entries(&mut items, sort, order);
    Ok(items)
}

pub(super) fn sort_file_entries(items: &mut [FileEntryDto], sort: &str, order: &str) {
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

pub(super) fn default_root_path() -> String {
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
                    snippet: None,
                    match_line: None,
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
