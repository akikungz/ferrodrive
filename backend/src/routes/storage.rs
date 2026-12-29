use std::cmp::Reverse;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::{get_authenticated_user, user_root_dir};
use crate::error::{AppError, AppResult};
use crate::routes::files::{classify_file, format_system_time};
use crate::security::path::{disk_space_info, ensure_root_canon, resolve_existing};
use crate::security::quota::{compute_user_storage_breakdown_async, effective_user_quota};
use crate::state::AppState;

const MAX_SCAN_ENTRIES: usize = 20_000;
const MAX_LARGEST_FILES: usize = 20;
const MAX_DUPLICATE_HASH_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB cap

#[derive(Deserialize)]
pub struct StorageMapQuery {
    #[serde(default = "default_root_path")]
    pub path: String,
    #[serde(default = "default_depth")]
    pub depth: usize,
}

fn default_root_path() -> String {
    "/".to_string()
}

fn default_depth() -> usize {
    3
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageNode {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub file_count: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<StorageNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategory {
    pub id: &'static str,
    pub label: &'static str,
    pub bytes: u64,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LargestFileItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified: String,
    pub mime: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageQuotaSummary {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub home_bytes: u64,
    pub trash_bytes: u64,
    pub quota_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageMapResponse {
    pub root_path: String,
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub truncated: bool,
    pub tree: StorageNode,
    pub categories: Vec<StorageCategory>,
    pub largest_files: Vec<LargestFileItem>,
    pub quota: StorageQuotaSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFileItem {
    pub name: String,
    pub path: String,
    pub modified: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    pub wasted_bytes: u64,
    pub files: Vec<DuplicateFileItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatesResponse {
    pub groups: Vec<DuplicateGroup>,
    pub total_wasted_bytes: u64,
    pub scanned_files: u64,
    pub truncated: bool,
}

fn categorize_for_storage(name: &str) -> (&'static str, String) {
    let (mime, ext, cat) = classify_file(name, false);
    let ext_lower = ext.to_ascii_lowercase();
    let bucket = match cat {
        "image" => "images",
        "video" => "videos",
        "audio" => "audio",
        "archive" => "archives",
        "pdf" => "documents",
        "text" => {
            if matches!(
                ext_lower.as_str(),
                "rs" | "ts"
                    | "tsx"
                    | "js"
                    | "jsx"
                    | "mjs"
                    | "cjs"
                    | "py"
                    | "go"
                    | "java"
                    | "c"
                    | "h"
                    | "cpp"
                    | "hpp"
                    | "cs"
                    | "rb"
                    | "php"
                    | "swift"
                    | "kt"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "sql"
                    | "html"
                    | "css"
                    | "scss"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "toml"
                    | "xml"
                    | "ini"
                    | "conf"
                    | "dockerfile"
                    | "makefile"
            ) {
                "code"
            } else {
                "documents"
            }
        }
        _ => {
            if matches!(
                ext_lower.as_str(),
                "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf"
            ) {
                "documents"
            } else {
                "other"
            }
        }
    };
    (bucket, mime)
}

struct ScanState {
    visited: usize,
    file_count: u64,
    dir_count: u64,
    truncated: bool,
    cat_bytes: HashMap<&'static str, (u64, u64)>,
    largest_files: Vec<LargestFileItem>,
}

impl ScanState {
    fn new() -> Self {
        Self {
            visited: 0,
            file_count: 0,
            dir_count: 0,
            truncated: false,
            cat_bytes: HashMap::new(),
            largest_files: Vec::new(),
        }
    }

    fn record_file(&mut self, name: &str, vpath: String, size: u64, modified: String) {
        self.file_count += 1;
        let (bucket, mime) = categorize_for_storage(name);
        let entry = self.cat_bytes.entry(bucket).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(size);
        entry.1 += 1;

        self.largest_files.push(LargestFileItem {
            name: name.to_string(),
            path: vpath,
            size,
            modified,
            mime,
        });
        if self.largest_files.len() > MAX_LARGEST_FILES * 2 {
            self.largest_files.sort_by_key(|f| Reverse(f.size));
            self.largest_files.truncate(MAX_LARGEST_FILES);
        }
    }
}

fn join_virtual(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

fn scan_dir_node(
    dir: &Path,
    name: &str,
    vpath: &str,
    current_depth: usize,
    max_depth: usize,
    state: &mut ScanState,
) -> StorageNode {
    let mut size: u64 = 0;
    let mut file_count: u64 = 0;
    let mut children: Vec<StorageNode> = Vec::new();

    let Ok(rd) = std::fs::read_dir(dir) else {
        return StorageNode {
            name: name.to_string(),
            path: vpath.to_string(),
            kind: "dir",
            size: 0,
            file_count: 0,
            children: Vec::new(),
        };
    };

    for entry in rd.flatten() {
        if state.visited >= MAX_SCAN_ENTRIES {
            state.truncated = true;
            break;
        }
        let raw_name = entry.file_name();
        let entry_name = raw_name.to_string_lossy();
        if entry_name.starts_with(".ferrodrive-tmp-") {
            continue;
        }
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        state.visited += 1;
        let child_vpath = join_virtual(vpath, &entry_name);

        if meta.is_file() {
            let fsize = meta.len();
            let modified = format_system_time(meta.modified());
            size = size.saturating_add(fsize);
            file_count += 1;
            state.record_file(&entry_name, child_vpath.clone(), fsize, modified);
            if current_depth < max_depth {
                children.push(StorageNode {
                    name: entry_name.to_string(),
                    path: child_vpath,
                    kind: "file",
                    size: fsize,
                    file_count: 1,
                    children: Vec::new(),
                });
            }
        } else if meta.is_dir() {
            state.dir_count += 1;
            let child_node = scan_dir_node(
                &p,
                &entry_name,
                &child_vpath,
                current_depth + 1,
                max_depth,
                state,
            );
            size = size.saturating_add(child_node.size);
            file_count += child_node.file_count;
            if current_depth < max_depth {
                children.push(StorageNode {
                    name: child_node.name,
                    path: child_node.path,
                    kind: "dir",
                    size: child_node.size,
                    file_count: child_node.file_count,
                    children: child_node.children,
                });
            }
        }
    }

    children.sort_by_key(|c| Reverse(c.size));

    StorageNode {
        name: name.to_string(),
        path: vpath.to_string(),
        kind: "dir",
        size,
        file_count,
        children,
    }
}

pub async fn get_storage_map(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StorageMapQuery>,
) -> AppResult<Json<StorageMapResponse>> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    let (target_canon, virtual_path) = resolve_existing(&root_canon, &query.path)?;
    if !target_canon.is_dir() {
        return Err(AppError::bad_request("Storage map path must be a folder"));
    }

    let max_depth = query.depth.clamp(1, 5);
    let root_name = if virtual_path == "/" {
        "My Home".to_string()
    } else {
        target_canon
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Folder")
            .to_string()
    };

    let vpath_clone = virtual_path.clone();
    let (tree, scan) = tokio::task::spawn_blocking(move || {
        let mut s = ScanState::new();
        let node = scan_dir_node(
            &target_canon,
            &root_name,
            &vpath_clone,
            0,
            max_depth,
            &mut s,
        );
        s.largest_files.sort_by_key(|f| Reverse(f.size));
        s.largest_files.truncate(MAX_LARGEST_FILES);
        (node, s)
    })
    .await
    .map_err(|e| AppError::internal(format!("Storage scan task failed: {e}")))?;

    let category_defs = [
        ("images", "Images"),
        ("videos", "Videos"),
        ("audio", "Audio"),
        ("documents", "Documents"),
        ("archives", "Archives"),
        ("code", "Code"),
        ("other", "Other"),
    ];
    let categories = category_defs
        .into_iter()
        .map(|(id, label)| {
            let (bytes, count) = scan.cat_bytes.get(id).copied().unwrap_or((0, 0));
            StorageCategory {
                id,
                label,
                bytes,
                count,
            }
        })
        .collect();

    let (disk_total, disk_free) = disk_space_info(&root_canon);
    let (home_bytes, trash_bytes) =
        compute_user_storage_breakdown_async(state.config.clone(), user.clone()).await;
    let used_bytes = home_bytes.saturating_add(trash_bytes);
    let quota_bytes = {
        let settings = state.runtime_settings.read().await;
        effective_user_quota(&user, &settings)
    };

    Ok(Json(StorageMapResponse {
        root_path: virtual_path,
        total_bytes: tree.size,
        file_count: scan.file_count,
        dir_count: scan.dir_count,
        truncated: scan.truncated,
        tree,
        categories,
        largest_files: scan.largest_files,
        quota: StorageQuotaSummary {
            total_bytes: disk_total,
            free_bytes: disk_free,
            used_bytes,
            home_bytes,
            trash_bytes,
            quota_bytes,
        },
    }))
}

struct CandidateFile {
    full_path: std::path::PathBuf,
    name: String,
    vpath: String,
    size: u64,
    modified: String,
}

fn sha256_file_hex(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Some(
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    )
}

pub async fn get_duplicates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<DuplicatesResponse>> {
    let user = get_authenticated_user(&state, &headers).await?;
    let root = user_root_dir(&state.config, &user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;

    let res = tokio::task::spawn_blocking(move || {
        let mut by_size: HashMap<u64, Vec<CandidateFile>> = HashMap::new();
        let mut stack: Vec<(std::path::PathBuf, String)> = vec![(root_canon, "/".to_string())];
        let mut scanned_files: u64 = 0;
        let mut truncated = false;

        while let Some((cur_dir, cur_vpath)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&cur_dir) else {
                continue;
            };
            for entry in rd.flatten() {
                if scanned_files as usize >= MAX_SCAN_ENTRIES {
                    truncated = true;
                    break;
                }
                let raw_name = entry.file_name();
                let entry_name = raw_name.to_string_lossy();
                if entry_name.starts_with(".ferrodrive-tmp-") {
                    continue;
                }
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                let child_vpath = join_virtual(&cur_vpath, &entry_name);
                if meta.is_dir() {
                    stack.push((p, child_vpath));
                } else if meta.is_file() {
                    scanned_files += 1;
                    let size = meta.len();
                    if size == 0 {
                        continue;
                    }
                    by_size.entry(size).or_default().push(CandidateFile {
                        full_path: p,
                        name: entry_name.to_string(),
                        vpath: child_vpath,
                        size,
                        modified: format_system_time(meta.modified()),
                    });
                }
            }
            if truncated {
                break;
            }
        }

        // Only hash files whose size appears at least twice
        let mut by_hash: HashMap<(u64, String), Vec<DuplicateFileItem>> = HashMap::new();
        let mut hashed_bytes: u64 = 0;

        let mut size_groups: Vec<(u64, Vec<CandidateFile>)> = by_size
            .into_iter()
            .filter(|(_, files)| files.len() >= 2)
            .collect();
        // Prioritize larger files first so the most valuable duplicates are always found
        size_groups.sort_by_key(|(size, _)| Reverse(*size));

        for (size, files) in size_groups {
            if hashed_bytes >= MAX_DUPLICATE_HASH_BYTES {
                truncated = true;
                break;
            }
            for f in files {
                if hashed_bytes.saturating_add(f.size) > MAX_DUPLICATE_HASH_BYTES {
                    truncated = true;
                    break;
                }
                if let Some(hex) = sha256_file_hex(&f.full_path) {
                    hashed_bytes = hashed_bytes.saturating_add(f.size);
                    by_hash
                        .entry((size, hex))
                        .or_default()
                        .push(DuplicateFileItem {
                            name: f.name,
                            path: f.vpath,
                            modified: f.modified,
                        });
                }
            }
        }

        let mut groups: Vec<DuplicateGroup> = by_hash
            .into_iter()
            .filter(|(_, files)| files.len() >= 2)
            .map(|((size, hash), mut files)| {
                files.sort_by(|a, b| a.path.cmp(&b.path));
                let wasted_bytes = size.saturating_mul((files.len() - 1) as u64);
                DuplicateGroup {
                    hash,
                    size,
                    wasted_bytes,
                    files,
                }
            })
            .collect();
        groups.sort_by_key(|g| Reverse(g.wasted_bytes));
        let total_wasted_bytes = groups
            .iter()
            .fold(0u64, |acc, g| acc.saturating_add(g.wasted_bytes));

        DuplicatesResponse {
            groups,
            total_wasted_bytes,
            scanned_files,
            truncated,
        }
    })
    .await
    .map_err(|e| AppError::internal(format!("Duplicate scan task failed: {e}")))?;

    Ok(Json(res))
}
