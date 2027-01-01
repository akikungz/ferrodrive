use std::io::Read;
use std::path::Path;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{classify_file, default_root_path, format_system_time};
use crate::auth::get_authenticated_user;
use crate::error::{AppError, AppResult};
use crate::security::access::{resolve_virtual_scope, ResolvedScope, SHARED_ROOT_SEGMENT};
use crate::security::path::{
    is_symlink_within_root, parse_safe_segments, resolve_existing, segments_to_virtual_path,
};
use crate::state::AppState;

const MAX_DIR_WALK_ENTRIES: usize = 50_000;
const MAX_CHECKSUM_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
pub struct DetailsQuery {
    #[serde(default = "default_root_path")]
    pub path: String,
    #[serde(default)]
    pub checksum: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderStatsDto {
    pub files: u64,
    pub folders: u64,
    pub direct_items: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedWithDto {
    pub display_name: String,
    pub username: String,
    pub permission: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDetailsDto {
    pub name: String,
    pub path: String,
    pub parent_path: Option<String>,
    pub location_label: String,
    pub is_dir: bool,
    pub size: u64,
    pub mime_type: String,
    pub extension: String,
    pub category: &'static str,
    pub type_label: String,
    pub owner: String,
    pub permission: String,
    pub modified_at: String,
    pub created_at: Option<String>,
    pub accessed_at: Option<String>,
    pub permissions_mode: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub folder_stats: Option<FolderStatsDto>,
    pub starred: Option<bool>,
    pub public_link_count: Option<usize>,
    pub shared_with: Vec<SharedWithDto>,
    pub sha256: Option<String>,
    pub checksum_too_large: bool,
}

fn friendly_type_label(is_dir: bool, ext: &str, category: &str) -> String {
    if is_dir {
        return "Folder".to_string();
    }
    match ext {
        "png" => "PNG Image".to_string(),
        "jpg" | "jpeg" => "JPEG Image".to_string(),
        "webp" => "WebP Image".to_string(),
        "gif" => "GIF Image".to_string(),
        "svg" => "SVG Image".to_string(),
        "bmp" => "BMP Image".to_string(),
        "ico" => "Icon Image".to_string(),
        "avif" => "AVIF Image".to_string(),
        "md" | "markdown" => "Markdown Document".to_string(),
        "txt" => "Plain Text".to_string(),
        "pdf" => "PDF Document".to_string(),
        "json" => "JSON File".to_string(),
        "yaml" | "yml" => "YAML File".to_string(),
        "toml" => "TOML File".to_string(),
        "xml" => "XML File".to_string(),
        "csv" => "CSV Spreadsheet".to_string(),
        "html" | "htm" => "HTML Document".to_string(),
        "css" | "scss" => "Stylesheet".to_string(),
        "js" | "mjs" | "jsx" => "JavaScript File".to_string(),
        "ts" | "tsx" => "TypeScript File".to_string(),
        "rs" => "Rust Source".to_string(),
        "py" => "Python Script".to_string(),
        "go" => "Go Source".to_string(),
        "sql" => "SQL File".to_string(),
        "sh" | "bash" | "zsh" => "Shell Script".to_string(),
        "zip" => "ZIP Archive".to_string(),
        "tar" => "TAR Archive".to_string(),
        "gz" | "tgz" => "Gzip Archive".to_string(),
        "7z" => "7-Zip Archive".to_string(),
        "rar" => "RAR Archive".to_string(),
        "mp4" | "m4v" => "MP4 Video".to_string(),
        "webm" => "WebM Video".to_string(),
        "mov" => "QuickTime Video".to_string(),
        "mkv" => "Matroska Video".to_string(),
        "mp3" => "MP3 Audio".to_string(),
        "wav" => "WAV Audio".to_string(),
        "flac" => "FLAC Audio".to_string(),
        "ogg" | "opus" => "Ogg Audio".to_string(),
        _ if !ext.is_empty() => format!("{} File", ext.to_ascii_uppercase()),
        _ => match category {
            "image" => "Image".to_string(),
            "video" => "Video".to_string(),
            "audio" => "Audio".to_string(),
            "pdf" => "PDF Document".to_string(),
            "text" => "Text File".to_string(),
            "archive" => "Archive".to_string(),
            _ => "File".to_string(),
        },
    }
}

fn compute_folder_stats(guard_root: &Path, dir_path: &Path) -> (u64, FolderStatsDto) {
    let mut total_bytes: u64 = 0;
    let mut files: u64 = 0;
    let mut folders: u64 = 0;
    let mut direct_items: u64 = 0;
    let mut visited: usize = 0;
    let mut truncated = false;
    let mut stack = vec![(dir_path.to_path_buf(), true)];

    while let Some((cur, is_top)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > MAX_DIR_WALK_ENTRIES {
                truncated = true;
                return (
                    total_bytes,
                    FolderStatsDto {
                        files,
                        folders,
                        direct_items,
                        truncated,
                    },
                );
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".ferrodrive-tmp-") || name.starts_with(".ferrodrive-dav-") {
                continue;
            }
            let p = entry.path();
            let Ok(sym_meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            let meta = if sym_meta.file_type().is_symlink() {
                if !is_symlink_within_root(guard_root, &p) {
                    continue;
                }
                match std::fs::metadata(&p) {
                    Ok(m) => m,
                    Err(_) => continue,
                }
            } else {
                sym_meta
            };
            if is_top {
                direct_items = direct_items.saturating_add(1);
            }
            if meta.is_dir() {
                folders = folders.saturating_add(1);
                stack.push((p, false));
            } else if meta.is_file() {
                files = files.saturating_add(1);
                total_bytes = total_bytes.saturating_add(meta.len());
            }
        }
    }

    (
        total_bytes,
        FolderStatsDto {
            files,
            folders,
            direct_items,
            truncated,
        },
    )
}

fn compute_sha256_hex(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn to_hex_mode(meta: &std::fs::Metadata) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(format!("{:04o}", meta.permissions().mode() & 0o7777))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

pub async fn get_file_details(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DetailsQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let (
        guard_root,
        target,
        virtual_path,
        parent_path,
        location_label,
        owner_name,
        permission,
        is_home,
        fallback_name,
    ) = match resolve_virtual_scope(&state, &user, &query.path).await? {
        ResolvedScope::Home { root_canon } => {
            let (target, virtual_dir) = resolve_existing(&root_canon, &query.path)?;
            let (parent_path, location_label) = if virtual_dir == "/" {
                (None, "My Home".to_string())
            } else {
                let segs = parse_safe_segments(&virtual_dir)?;
                let parent_segs = &segs[..segs.len() - 1];
                let parent_v = segments_to_virtual_path(parent_segs);
                let label = parent_segs
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "My Home".to_string());
                (Some(parent_v), label)
            };
            (
                root_canon,
                target,
                virtual_dir,
                parent_path,
                location_label,
                user.display_name.clone(),
                "owner".to_string(),
                true,
                "My Home".to_string(),
            )
        }
        ResolvedScope::SharedVirtualRoot => {
            return Err(AppError::bad_request("Select a specific file or folder"));
        }
        ResolvedScope::SharedGrant {
            grant,
            owner,
            grant_target_canon,
            subpath,
            permission,
        } => {
            let (target, clean_sub) = resolve_existing(&grant_target_canon, &subpath)?;
            let grant_root_name = grant_target_canon
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Shared item")
                .to_string();
            let virtual_path = if clean_sub == "/" {
                format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id)
            } else {
                format!("/{SHARED_ROOT_SEGMENT}/{}{clean_sub}", grant.id)
            };
            let (parent_path, location_label) = if clean_sub == "/" {
                (
                    Some(format!("/{SHARED_ROOT_SEGMENT}")),
                    "Shared with me".to_string(),
                )
            } else {
                let segs = parse_safe_segments(&clean_sub)?;
                let parent_segs = &segs[..segs.len() - 1];
                let parent_sub = segments_to_virtual_path(parent_segs);
                let parent_v = if parent_sub == "/" {
                    format!("/{SHARED_ROOT_SEGMENT}/{}", grant.id)
                } else {
                    format!("/{SHARED_ROOT_SEGMENT}/{}{parent_sub}", grant.id)
                };
                let label = parent_segs
                    .last()
                    .cloned()
                    .unwrap_or_else(|| grant_root_name.clone());
                (Some(parent_v), label)
            };
            (
                grant_target_canon,
                target,
                virtual_path,
                parent_path,
                location_label,
                owner.display_name,
                permission.as_str().to_string(),
                false,
                grant_root_name,
            )
        }
    };

    if !target.starts_with(&guard_root) {
        return Err(AppError::forbidden("Path escapes allowed root directory"));
    }

    let name = if virtual_path == "/" {
        fallback_name.clone()
    } else {
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&fallback_name)
            .to_string()
    };

    let want_checksum = query.checksum;
    let target_clone = target.clone();
    let guard_clone = guard_root.clone();
    let name_clone = name.clone();
    let computed = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let meta = std::fs::metadata(&target_clone)?;
        let is_dir = meta.is_dir();
        let (mime_type, extension, category) = classify_file(&name_clone, is_dir);
        let type_label = friendly_type_label(is_dir, &extension, category);
        let modified_at = format_system_time(meta.modified());
        let created_at = meta.created().ok().map(|t| format_system_time(Ok(t)));
        let accessed_at = meta.accessed().ok().map(|t| format_system_time(Ok(t)));
        let permissions_mode = to_hex_mode(&meta);

        let (size, folder_stats, image_width, image_height, sha256, checksum_too_large) = if is_dir
        {
            let (total, stats) = compute_folder_stats(&guard_clone, &target_clone);
            (total, Some(stats), None, None, None, false)
        } else {
            let file_size = meta.len();
            let (iw, ih) = if category == "image" && extension != "svg" {
                match image::image_dimensions(&target_clone) {
                    Ok((w, h)) => (Some(w), Some(h)),
                    Err(_) => (None, None),
                }
            } else {
                (None, None)
            };
            let (hash, too_large) = if want_checksum {
                if file_size > MAX_CHECKSUM_BYTES {
                    (None, true)
                } else {
                    (Some(compute_sha256_hex(&target_clone)?), false)
                }
            } else {
                (None, false)
            };
            (file_size, None, iw, ih, hash, too_large)
        };

        Ok((
            is_dir,
            size,
            mime_type,
            extension,
            category,
            type_label,
            modified_at,
            created_at,
            accessed_at,
            permissions_mode,
            image_width,
            image_height,
            folder_stats,
            sha256,
            checksum_too_large,
        ))
    })
    .await
    .map_err(|e| AppError::internal(format!("Details task error: {e}")))??;

    let (
        is_dir,
        size,
        mime_type,
        extension,
        category,
        type_label,
        modified_at,
        created_at,
        accessed_at,
        permissions_mode,
        image_width,
        image_height,
        folder_stats,
        sha256,
        checksum_too_large,
    ) = computed;

    let (starred, public_link_count, shared_with) = if is_home && virtual_path != "/" {
        let stars = state.db.list_stars(&user.id).await.unwrap_or_default();
        let is_starred = stars.iter().any(|s| s == &virtual_path);
        let shares = state
            .db
            .list_shares_by_owner(&user.id, Some(&virtual_path))
            .await
            .unwrap_or_default();
        let now_utc = chrono::Utc::now();
        let active_share_count = shares
            .iter()
            .filter(|s| {
                let expired = s
                    .expires_at
                    .as_deref()
                    .and_then(|exp| chrono::DateTime::parse_from_rfc3339(exp).ok())
                    .map(|dt| dt.with_timezone(&chrono::Utc) <= now_utc)
                    .unwrap_or(false);
                let exhausted = s
                    .max_downloads
                    .map(|max| s.download_count >= max)
                    .unwrap_or(false);
                !expired && !exhausted
            })
            .count();
        let grants = state
            .db
            .list_grants_by_owner(&user.id, Some(&virtual_path))
            .await
            .unwrap_or_default();
        let shared_list = grants
            .into_iter()
            .map(|g| SharedWithDto {
                display_name: g.grantee_display_name,
                username: g.grantee_username,
                permission: g.grant.permission,
            })
            .collect();
        (Some(is_starred), Some(active_share_count), shared_list)
    } else {
        (None, None, Vec::new())
    };

    let dto = FileDetailsDto {
        name,
        path: virtual_path,
        parent_path,
        location_label,
        is_dir,
        size,
        mime_type,
        extension,
        category,
        type_label,
        owner: owner_name,
        permission,
        modified_at,
        created_at,
        accessed_at,
        permissions_mode,
        image_width,
        image_height,
        folder_stats,
        starred,
        public_link_count,
        shared_with,
        sha256,
        checksum_too_large,
    };

    Ok(Json(json!(dto)))
}
