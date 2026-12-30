use std::path::Path;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{get_authenticated_user, user_root_dir};
use crate::db::{FileGrant, FileGrantWithUsers};
use crate::error::{AppError, AppResult};
use crate::security::access::SHARED_ROOT_SEGMENT;
use crate::security::path::{ensure_root_canon, parse_safe_segments, resolve_existing};
use crate::state::AppState;

fn grant_to_json(item: &FileGrantWithUsers) -> serde_json::Value {
    let name = Path::new(&item.grant.file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&item.grant.file_path)
        .to_string();
    json!({
        "id": item.grant.id,
        "ownerId": item.grant.owner_id,
        "ownerUsername": item.owner_username,
        "ownerDisplayName": item.owner_display_name,
        "granteeUserId": item.grant.grantee_user_id,
        "granteeUsername": item.grantee_username,
        "granteeDisplayName": item.grantee_display_name,
        "granteeEmail": item.grantee_email,
        "filePath": item.grant.file_path,
        "name": name,
        "isDir": item.grant.is_dir,
        "permission": item.grant.permission,
        "createdAt": item.grant.created_at,
    })
}

#[derive(Deserialize)]
pub struct DirectoryQuery {
    #[serde(default)]
    pub q: String,
}

/// Lists active users in the system (excluding self) so users can grant internal access.
pub async fn user_directory(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DirectoryQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let matches = state.db.search_users(&query.q, &user.id).await?;
    let users: Vec<serde_json::Value> = matches
        .into_iter()
        .map(|u| {
            json!({
                "id": u.id,
                "username": u.username,
                "displayName": u.display_name,
                "email": u.email,
                "authProvider": u.auth_provider,
            })
        })
        .collect();
    Ok(Json(json!({ "users": users })))
}

#[derive(Deserialize)]
pub struct ListGrantsQuery {
    pub path: Option<String>,
}

/// Lists internal access grants created by the current user (optionally filtered by file path).
pub async fn list_grants(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListGrantsQuery>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let filter = query.path.as_deref().filter(|s| !s.is_empty());
    let items = state.db.list_grants_by_owner(&user.id, filter).await?;
    let grants: Vec<serde_json::Value> = items.iter().map(grant_to_json).collect();
    Ok(Json(json!({ "grants": grants })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGrantPayload {
    pub path: String,
    pub grantee_user_id: String,
    pub permission: String, // "viewer" | "editor"
}

/// Creates or updates a user-to-user access grant on a file or folder inside the owner's Home.
pub async fn upsert_grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateGrantPayload>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;

    let segs = parse_safe_segments(&payload.path)?;
    if segs.first().map(|s| s.as_str()) == Some(SHARED_ROOT_SEGMENT) {
        return Err(AppError::forbidden(
            "Only the owner can share items from their own Home directory",
        ));
    }

    let root_canon = ensure_root_canon(
        &user_root_dir(&state.config, &user),
        state.config.puid,
        state.config.pgid,
    )?;
    let (target, virtual_path) = resolve_existing(&root_canon, &payload.path)?;
    if virtual_path == "/" {
        return Err(AppError::bad_request(
            "Cannot share your entire Home directory root",
        ));
    }

    if payload.grantee_user_id == user.id {
        return Err(AppError::bad_request("You already own this item"));
    }

    let grantee = state
        .db
        .find_user_by_id(&payload.grantee_user_id)
        .await?
        .ok_or_else(|| AppError::not_found("Target user not found"))?;
    if grantee.disabled {
        return Err(AppError::bad_request("Cannot share with a disabled user"));
    }

    let permission = match payload.permission.trim().to_lowercase().as_str() {
        "editor" => "editor".to_string(),
        "viewer" => "viewer".to_string(),
        _ => {
            return Err(AppError::bad_request(
                "Permission must be 'viewer' or 'editor'",
            ))
        }
    };

    let grant = state
        .db
        .upsert_file_grant(&FileGrant {
            id: Uuid::new_v4().to_string(),
            owner_id: user.id.clone(),
            grantee_user_id: grantee.id.clone(),
            file_path: virtual_path,
            is_dir: target.is_dir(),
            permission,
            created_at: Utc::now().to_rfc3339(),
        })
        .await?;

    state
        .record_audit(
            Some(&user),
            &user.username,
            "grant.upsert",
            &grant.file_path,
            &format!(
                "Granted {} access to '{}'",
                grant.permission, grantee.username
            ),
            &headers,
        )
        .await;

    let dto = FileGrantWithUsers {
        grant,
        owner_username: user.username,
        owner_display_name: user.display_name,
        grantee_username: grantee.username,
        grantee_display_name: grantee.display_name,
        grantee_email: grantee.email,
    };

    Ok(Json(grant_to_json(&dto)))
}

/// Revokes a grant (allowed by either the owner revoking access OR the grantee leaving the share).
pub async fn delete_grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> AppResult<impl IntoResponse> {
    let user = get_authenticated_user(&state, &headers).await?;
    let grant = state
        .db
        .get_file_grant(&id)
        .await?
        .ok_or_else(|| AppError::not_found("Access grant not found"))?;

    if grant.owner_id != user.id && grant.grantee_user_id != user.id {
        return Err(AppError::forbidden(
            "Not authorized to revoke this access grant",
        ));
    }

    state.db.delete_file_grant(&id).await?;
    let detail = if grant.owner_id == user.id {
        format!("Revoked {} access grant", grant.permission)
    } else {
        format!("Left shared item ({} grant)", grant.permission)
    };
    state
        .record_audit(
            Some(&user),
            &user.username,
            "grant.delete",
            &grant.file_path,
            &detail,
            &headers,
        )
        .await;
    Ok(Json(json!({ "ok": true })))
}
