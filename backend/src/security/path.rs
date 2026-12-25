use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::error::{AppError, AppResult};

/// Sanitizes a user identifier (subject / username) into a safe single directory name.
pub fn sanitize_dir_segment(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() {
        "user".to_string()
    } else if trimmed.len() > 64 {
        trimmed[..64].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Validates a single filename or folder name segment (no slashes, null bytes, `.` or `..`).
pub fn validate_entry_name(name: &str) -> AppResult<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(AppError::forbidden("Invalid file or directory name"));
    }
    Ok(trimmed)
}

/// Normalizes a client-supplied relative path into clean segments, rejecting `..`, `\`, and `\0`.
pub fn parse_safe_segments(rel_path: &str) -> AppResult<Vec<String>> {
    if rel_path.contains('\0') || rel_path.contains('\\') {
        return Err(AppError::forbidden("Invalid path characters"));
    }
    let mut segments = Vec::new();
    for comp in Path::new(rel_path).components() {
        match comp {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(s) => {
                let st = s
                    .to_str()
                    .ok_or_else(|| AppError::forbidden("Invalid UTF-8 path"))?;
                if st.is_empty() {
                    continue;
                }
                segments.push(st.to_string());
            }
            Component::ParentDir | Component::Prefix(_) => {
                return Err(AppError::forbidden("Path traversal is not allowed"));
            }
        }
    }
    Ok(segments)
}

/// Formats segments into a canonical virtual path starting with `/`.
pub fn segments_to_virtual_path(segments: &[String]) -> String {
    if segments.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", segments.join("/"))
    }
}

/// Ensures `user_root` exists on disk and returns its canonicalized path.
pub fn ensure_root_canon(
    user_root: &Path,
    puid: Option<u32>,
    pgid: Option<u32>,
) -> AppResult<PathBuf> {
    if !user_root.exists() {
        std::fs::create_dir_all(user_root)?;
        apply_ownership(user_root, puid, pgid);
    }
    let canon = std::fs::canonicalize(user_root)?;
    Ok(canon)
}

/// Strictly resolves an existing path inside `root_canon`.
/// Rejects `..`, backslashes, null bytes, and symlinks pointing outside `root_canon` with 403 Forbidden.
pub fn resolve_existing(root_canon: &Path, rel_path: &str) -> AppResult<(PathBuf, String)> {
    let segments = parse_safe_segments(rel_path)?;
    let mut candidate = root_canon.to_path_buf();
    for seg in &segments {
        candidate.push(seg);
    }

    // Check symlink metadata first so broken escaping symlinks are caught too
    match std::fs::symlink_metadata(&candidate) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                let target_canon = std::fs::canonicalize(&candidate).map_err(|_| {
                    AppError::forbidden("Symlink escapes root or target is inaccessible")
                })?;
                if !target_canon.starts_with(root_canon) {
                    return Err(AppError::forbidden(
                        "Symlink escapes allowed root directory",
                    ));
                }
                return Ok((target_canon, segments_to_virtual_path(&segments)));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::not_found("File or directory not found"));
        }
        Err(e) => return Err(AppError::from(e)),
    }

    let canon = std::fs::canonicalize(&candidate)?;
    if !canon.starts_with(root_canon) {
        return Err(AppError::forbidden("Path escapes allowed root directory"));
    }

    Ok((canon, segments_to_virtual_path(&segments)))
}

/// Resolves a parent directory and validates a new child entry name inside `root_canon`.
/// Rejects symlink escapes if the child already exists as a symlink pointing outside `root_canon`.
pub fn resolve_parent_and_new_name(
    root_canon: &Path,
    parent_rel: &str,
    name: &str,
) -> AppResult<(PathBuf, PathBuf, String)> {
    let valid_name = validate_entry_name(name)?;
    let (parent_canon, parent_virtual) = resolve_existing(root_canon, parent_rel)?;
    if !parent_canon.is_dir() {
        return Err(AppError::bad_request("Parent path is not a directory"));
    }
    let child_path = parent_canon.join(valid_name);

    if let Ok(meta) = std::fs::symlink_metadata(&child_path) {
        if meta.file_type().is_symlink() {
            let target = std::fs::canonicalize(&child_path)
                .map_err(|_| AppError::forbidden("Target symlink escapes root"))?;
            if !target.starts_with(root_canon) {
                return Err(AppError::forbidden("Target symlink escapes allowed root"));
            }
        }
    }

    let child_virtual = if parent_virtual == "/" {
        format!("/{valid_name}")
    } else {
        format!("{parent_virtual}/{valid_name}")
    };

    Ok((parent_canon, child_path, child_virtual))
}

/// Resolves an existing path without following a final symlink (used safely for deletion).
pub fn resolve_existing_no_follow(
    root_canon: &Path,
    rel_path: &str,
) -> AppResult<(PathBuf, String)> {
    let segments = parse_safe_segments(rel_path)?;
    if segments.is_empty() {
        return Err(AppError::forbidden(
            "Cannot operate directly on root directory",
        ));
    }
    let parent_segs = &segments[..segments.len() - 1];
    let leaf = &segments[segments.len() - 1];
    let parent_virtual = segments_to_virtual_path(parent_segs);
    let (parent_canon, _) = resolve_existing(root_canon, &parent_virtual)?;
    let candidate = parent_canon.join(leaf);

    if !candidate.starts_with(root_canon) {
        return Err(AppError::forbidden("Path escapes allowed root directory"));
    }

    match std::fs::symlink_metadata(&candidate) {
        Ok(_) => Ok((candidate, segments_to_virtual_path(&segments))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(AppError::not_found("File or directory not found"))
        }
        Err(e) => Err(AppError::from(e)),
    }
}

/// Checks whether a symlink entry resolves strictly within `root_canon`.
pub fn is_symlink_within_root(root_canon: &Path, entry_path: &Path) -> bool {
    match std::fs::canonicalize(entry_path) {
        Ok(canon) => canon.starts_with(root_canon),
        Err(_) => false,
    }
}

/// Applies UID/GID ownership on Unix if configured. Ignores EPERM gracefully when not running as root.
pub fn apply_ownership(path: &Path, puid: Option<u32>, pgid: Option<u32>) {
    if puid.is_none() && pgid.is_none() {
        return;
    }
    #[cfg(unix)]
    {
        if let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) {
            let uid = puid.map(|u| u as libc::uid_t).unwrap_or(u32::MAX);
            let gid = pgid.map(|g| g as libc::gid_t).unwrap_or(u32::MAX);
            unsafe {
                let _ = libc::chown(c_path.as_ptr(), uid, gid);
            }
        }
    }
}

/// Queries total and available bytes on the filesystem containing `path`.
pub fn disk_space_info(path: &Path) -> (u64, u64) {
    #[cfg(unix)]
    {
        if let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) {
            let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
            let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
            if rc == 0 {
                let frsize = stat.f_frsize as u64;
                let total = (stat.f_blocks as u64).saturating_mul(frsize);
                let free = (stat.f_bavail as u64).saturating_mul(frsize);
                return (total, free);
            }
        }
    }
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rejects_path_traversal_variants() {
        let tmp = tempfile::tempdir().unwrap();
        let root = ensure_root_canon(tmp.path(), None, None).unwrap();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/ok.txt"), b"ok").unwrap();

        assert!(resolve_existing(&root, "/a/b/ok.txt").is_ok());

        for bad in [
            "..",
            "../etc/passwd",
            "/../../etc/passwd",
            "a/../../outside",
            "a/b/../../../etc/hosts",
            "a\\b\\ok.txt",
            "a\0b",
        ] {
            let err = resolve_existing(&root, bad).unwrap_err();
            assert!(
                matches!(err, AppError::Forbidden(_)),
                "Expected Forbidden for {bad:?}, got {err:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_rejects_symlink_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, b"top-secret").unwrap();

        let root = ensure_root_canon(tmp.path(), None, None).unwrap();
        let escape_link = root.join("escape.txt");
        std::os::unix::fs::symlink(&secret, &escape_link).unwrap();

        let err = resolve_existing(&root, "/escape.txt").unwrap_err();
        assert!(matches!(err, AppError::Forbidden(_)));
        assert!(!is_symlink_within_root(&root, &escape_link));

        // Internal symlink stays allowed
        let inside_file = root.join("real.txt");
        std::fs::write(&inside_file, b"hello").unwrap();
        let ok_link = root.join("alias.txt");
        std::os::unix::fs::symlink(&inside_file, &ok_link).unwrap();
        assert!(resolve_existing(&root, "/alias.txt").is_ok());
        assert!(is_symlink_within_root(&root, &ok_link));
    }

    #[test]
    fn test_validate_entry_name() {
        assert!(validate_entry_name("report 2026.pdf").is_ok());
        assert!(validate_entry_name("..").is_err());
        assert!(validate_entry_name(".").is_err());
        assert!(validate_entry_name("a/b").is_err());
        assert!(validate_entry_name("").is_err());
        assert!(validate_entry_name("   ").is_err());
        assert!(validate_entry_name("a\\b").is_err());
    }
}
