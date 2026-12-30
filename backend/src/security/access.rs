use std::path::PathBuf;

use crate::auth::user_root_dir;
use crate::db::{FileGrant, User};
use crate::error::{AppError, AppResult};
use crate::security::path::{
    ensure_root_canon, parse_safe_segments, resolve_existing, segments_to_virtual_path,
};
use crate::state::AppState;

pub const SHARED_ROOT_SEGMENT: &str = "@shared";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessPermission {
    Viewer,
    Editor,
}

impl AccessPermission {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccessPermission::Viewer => "viewer",
            AccessPermission::Editor => "editor",
        }
    }

    pub fn can_write(&self) -> bool {
        matches!(self, AccessPermission::Editor)
    }

    pub fn from_db(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("editor") {
            AccessPermission::Editor
        } else {
            AccessPermission::Viewer
        }
    }
}

#[derive(Debug, Clone)]
pub enum ResolvedScope {
    /// User's own Linux-style Home directory (`/data/users/<root_folder>`).
    Home { root_canon: PathBuf },
    /// Virtual listing root (`/@shared`) displaying items shared with the user by other users.
    SharedVirtualRoot,
    /// A path inside a shared item granted to the current user (`/@shared/{grant_id}[/subpath]`).
    SharedGrant {
        grant: Box<FileGrant>,
        owner: Box<User>,
        /// Canonical path to the granted file or directory inside the owner's Home.
        /// Strictly confines the grantee so they can NEVER traverse into any sibling path of owner's Home.
        grant_target_canon: PathBuf,
        /// Relative path inside the granted directory (`"/"` for the root of the grant or a shared single file).
        subpath: String,
        permission: AccessPermission,
    },
}

/// Checks if a top-level entry name inside Home collides with reserved virtual `@*` namespaces.
pub fn ensure_not_reserved_home_name(parent_virtual: &str, name: &str) -> AppResult<()> {
    let trimmed = name.trim();
    if parent_virtual == "/" && trimmed.starts_with('@') {
        return Err(AppError::forbidden(
            "Top-level names starting with '@' are reserved",
        ));
    }
    Ok(())
}

/// Resolves any virtual client path (`/...` or `/@shared/{grant_id}/...`) into a strictly scoped boundary.
pub async fn resolve_virtual_scope(
    state: &AppState,
    user: &User,
    virtual_path: &str,
) -> AppResult<ResolvedScope> {
    let segs = parse_safe_segments(virtual_path)?;
    if segs.first().map(|s| s.as_str()) == Some(SHARED_ROOT_SEGMENT) {
        if segs.len() == 1 {
            return Ok(ResolvedScope::SharedVirtualRoot);
        }
        let grant_id = &segs[1];
        let grant = state
            .db
            .get_file_grant(grant_id)
            .await?
            .ok_or_else(|| AppError::not_found("Shared item not found"))?;
        if grant.grantee_user_id != user.id {
            return Err(AppError::forbidden(
                "You do not have access to this shared item",
            ));
        }

        let owner = state
            .db
            .find_user_by_id(&grant.owner_id)
            .await?
            .ok_or_else(|| AppError::not_found("Owner of shared item no longer exists"))?;
        if owner.disabled {
            return Err(AppError::not_found("Owner account is currently disabled"));
        }

        let owner_root_canon = ensure_root_canon(
            &user_root_dir(&state.config, &owner),
            state.config.puid,
            state.config.pgid,
        )?;
        let (grant_target_canon, _) = resolve_existing(&owner_root_canon, &grant.file_path)?;

        let subpath = if segs.len() <= 2 {
            "/".to_string()
        } else {
            if !grant_target_canon.is_dir() {
                return Err(AppError::forbidden("Shared item is a file, not a folder"));
            }
            segments_to_virtual_path(&segs[2..])
        };

        let permission = AccessPermission::from_db(&grant.permission);
        return Ok(ResolvedScope::SharedGrant {
            grant: Box::new(grant),
            owner: Box::new(owner),
            grant_target_canon,
            subpath,
            permission,
        });
    }

    let root = user_root_dir(&state.config, user);
    let root_canon = ensure_root_canon(&root, state.config.puid, state.config.pgid)?;
    Ok(ResolvedScope::Home { root_canon })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reserved_home_name() {
        assert!(ensure_not_reserved_home_name("/", "@shared").is_err());
        assert!(ensure_not_reserved_home_name("/", "@SHARED").is_err());
        assert!(ensure_not_reserved_home_name("/", "@trash").is_err());
        assert!(ensure_not_reserved_home_name("/", "@starred").is_err());
        assert!(ensure_not_reserved_home_name("/", "@recent").is_err());
        assert!(ensure_not_reserved_home_name("/", "@admin").is_err());
        assert!(ensure_not_reserved_home_name("/", "@shares").is_err());
        assert!(ensure_not_reserved_home_name("/", "@home").is_err());
        assert!(ensure_not_reserved_home_name("/", "@custom").is_err());
        assert!(ensure_not_reserved_home_name("/Docs", "@shared").is_ok());
        assert!(ensure_not_reserved_home_name("/Docs", "@trash").is_ok());
        assert!(ensure_not_reserved_home_name("/Docs", "@notes").is_ok());
        assert!(ensure_not_reserved_home_name("/", "Projects").is_ok());
    }

    #[test]
    fn test_access_permission_mapping() {
        assert_eq!(
            AccessPermission::from_db("editor"),
            AccessPermission::Editor
        );
        assert!(AccessPermission::Editor.can_write());
        assert_eq!(
            AccessPermission::from_db("viewer"),
            AccessPermission::Viewer
        );
        assert!(!AccessPermission::Viewer.can_write());
    }
}
