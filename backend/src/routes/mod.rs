pub mod admin;
pub mod app_passwords;
pub mod auth;
pub mod files;
pub mod grants;
pub mod shares;
pub mod storage;
pub mod thumbnails;
pub mod trash;
pub mod uploads;
pub mod webdav;

use axum::extract::DefaultBodyLimit;
use axum::http::{header, StatusCode, Uri};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get, post, put};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde_json::json;
use tower_http::compression::predicate::{DefaultPredicate, Predicate};
use tower_http::compression::CompressionLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

#[derive(Clone, Default)]
struct ApiCompressionPredicate {
    inner: DefaultPredicate,
}

impl Predicate for ApiCompressionPredicate {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool
    where
        B: axum::body::HttpBody,
    {
        if response.status() == StatusCode::PARTIAL_CONTENT {
            return false;
        }
        let h = response.headers();
        if h.contains_key(header::ACCEPT_RANGES) || h.contains_key(header::CONTENT_DISPOSITION) {
            return false;
        }
        self.inner.should_compress(response)
    }
}

use crate::security::csrf::csrf_middleware;
use crate::security::rate_limit::{client_ip_middleware, rate_limit_middleware};
use crate::state::AppState;

#[derive(RustEmbed)]
#[folder = "../frontend/dist"]
struct Assets;

pub fn build_router(state: AppState) -> Router {
    let rate_limited = Router::new()
        .route(
            "/api/auth/oidc/{provider_id}/login",
            get(auth::oidc_login_by_id),
        )
        .route(
            "/api/auth/oidc/{provider_id}/callback",
            get(auth::oidc_callback_by_id),
        )
        .route("/api/auth/password/login", post(auth::password_login))
        .route(
            "/api/public/s/{token}/verify",
            post(shares::verify_public_share),
        )
        .route(
            "/api/public/s/{token}/uploads/init",
            post(shares::init_public_upload),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            rate_limit_middleware,
        ));

    let upload_routes = Router::new()
        .route("/api/uploads/init", post(uploads::init_upload))
        .route(
            "/api/uploads/{upload_id}/chunk/{index}",
            put(uploads::upload_chunk).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/api/uploads/{upload_id}/complete",
            post(uploads::complete_upload),
        )
        .route("/api/uploads/{upload_id}", delete(uploads::cancel_upload));

    let admin_routes = Router::new()
        .route(
            "/api/admin/settings",
            get(admin::get_settings).put(admin::update_settings),
        )
        .route(
            "/api/admin/idp",
            get(admin::list_idps).post(admin::create_idp),
        )
        .route(
            "/api/admin/idp/{id}",
            put(admin::update_idp).delete(admin::delete_idp),
        )
        .route("/api/admin/idp/test", post(admin::test_idp))
        .route(
            "/api/admin/users",
            get(admin::list_users).post(admin::create_local_user),
        )
        .route(
            "/api/admin/users/{id}",
            put(admin::update_user).delete(admin::delete_user),
        )
        .route(
            "/api/admin/users/{id}/sessions",
            delete(admin::revoke_user_sessions),
        )
        .route("/api/admin/sessions", get(admin::list_sessions))
        .route("/api/admin/sessions/{id}", delete(admin::revoke_session))
        .route("/api/admin/audit-logs", get(admin::list_audit_logs))
        .route("/api/admin/backup", get(admin::download_backup));

    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/providers", get(auth::list_providers))
        .merge(rate_limited)
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/preferences", put(auth::update_preferences))
        .route(
            "/api/auth/local/password",
            post(auth::change_local_password),
        )
        .route(
            "/api/auth/app-passwords",
            get(app_passwords::list_app_passwords).post(app_passwords::create_app_password),
        )
        .route(
            "/api/auth/app-passwords/{id}",
            delete(app_passwords::delete_app_password),
        )
        .route(
            "/api/auth/sessions",
            get(auth::list_my_sessions).delete(auth::revoke_other_my_sessions),
        )
        .route("/api/auth/sessions/{id}", delete(auth::revoke_my_session))
        .merge(admin_routes)
        .route(
            "/api/files",
            get(files::list_files).delete(files::delete_files),
        )
        .route("/api/files/search", get(files::search_files))
        .route("/api/files/details", get(files::get_file_details))
        .route("/api/files/recent", get(files::list_recent_files))
        .route("/api/files/starred", get(files::list_starred_files))
        .route(
            "/api/files/star",
            post(files::star_file).delete(files::unstar_file),
        )
        .route(
            "/api/files/content",
            put(files::save_file_content).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route("/api/files/folders", get(files::list_folders))
        .route("/api/files/mkdir", post(files::mkdir))
        .route(
            "/api/files/create",
            post(files::create_file).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route("/api/files/rename", post(files::rename))
        .route("/api/files/check-conflicts", post(files::check_conflicts))
        .route("/api/files/move", post(files::move_items))
        .route("/api/files/copy", post(files::copy_items))
        .route("/api/files/download", get(files::download_file))
        .route("/api/files/preview", get(files::preview_file))
        .route("/api/files/thumbnail", get(thumbnails::get_thumbnail))
        .route("/api/files/storage-map", get(storage::get_storage_map))
        .route("/api/files/duplicates", get(storage::get_duplicates))
        .route("/api/files/zip", post(files::download_zip))
        .route(
            "/api/trash",
            get(trash::list_trash).delete(trash::delete_trash_permanently),
        )
        .route("/api/trash/restore", post(trash::restore_trash))
        .route("/api/trash/empty", post(trash::empty_trash))
        .merge(upload_routes)
        .route(
            "/api/shares",
            get(shares::list_shares).post(shares::create_share),
        )
        .route("/api/shares/{id}", delete(shares::delete_share))
        .route("/api/users/directory", get(grants::user_directory))
        .route(
            "/api/grants",
            get(grants::list_grants).post(grants::upsert_grant),
        )
        .route("/api/grants/{id}", delete(grants::delete_grant))
        .route("/api/public/s/{token}", get(shares::get_public_share))
        .route(
            "/api/public/s/{token}/download",
            get(shares::download_public_share),
        )
        .route(
            "/api/public/s/{token}/uploads/{upload_id}/chunk/{index}",
            put(shares::upload_public_chunk).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/api/public/s/{token}/uploads/{upload_id}/complete",
            post(shares::complete_public_upload),
        )
        .route(
            "/api/public/s/{token}/uploads/{upload_id}",
            delete(shares::cancel_public_upload),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            csrf_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            client_ip_middleware,
        ))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024));

    let webdav_routes = Router::new()
        .route("/dav", any(webdav::handle_webdav))
        .route("/dav/", any(webdav::handle_webdav))
        .route("/dav/{*path}", any(webdav::handle_webdav))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            client_ip_middleware,
        ))
        .layer(DefaultBodyLimit::disable());

    Router::new()
        .merge(api.layer(CompressionLayer::new().compress_when(ApiCompressionPredicate::default())))
        .merge(webdav_routes)
        .fallback(
            axum::routing::get(static_handler)
                .layer(CompressionLayer::new().compress_when(ApiCompressionPredicate::default())),
        )
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            header::HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            header::HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            header::HeaderValue::from_static("SAMEORIGIN"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::HeaderName::from_static("permissions-policy"),
            header::HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn static_handler(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');

    if raw_path.starts_with("api/")
        || raw_path == "api"
        || raw_path.starts_with("dav/")
        || raw_path == "dav"
    {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "API endpoint not found" })),
        )
            .into_response();
    }

    if !raw_path.is_empty() {
        if let Some(file) = Assets::get(raw_path) {
            let mime = mime_guess::from_path(raw_path).first_or_octet_stream();
            let cache_ctl = if raw_path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime.as_ref().to_string()),
                    (header::CACHE_CONTROL, cache_ctl.to_string()),
                ],
                file.data.into_owned(),
            )
                .into_response();
        }
    }

    match Assets::get("index.html") {
        Some(index) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                (header::CACHE_CONTROL, "no-cache".to_string()),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self' data:; connect-src 'self'; frame-src 'self'; frame-ancestors 'self'; base-uri 'self'; form-action 'self'".to_string(),
                ),
            ],
            index.data.into_owned(),
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "Frontend assets not found. Run npm run build in frontend/.",
        )
            .into_response(),
    }
}
