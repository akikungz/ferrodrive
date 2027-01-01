use std::net::SocketAddr;
use std::sync::Arc;

use reqwest::{header, Client, StatusCode};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::RwLock;

use ferrodrive::auth::hash_password;
use ferrodrive::auth::oidc::OidcCache;
use ferrodrive::bootstrap_local_admin;
use ferrodrive::config::{Config, RuntimeSettings, TrustProxyMode};
use ferrodrive::db::sqlite::SqliteRepository;
use ferrodrive::db::MetadataRepository;
use ferrodrive::routes;
use ferrodrive::routes::app_passwords::AppPasswordCache;
use ferrodrive::security::crypto::load_or_init_master_key;
use ferrodrive::security::quota::QuotaCache;
use ferrodrive::security::rate_limit::RateLimiter;
use ferrodrive::state::AppState;
use rand::distributions::Alphanumeric;
use rand::Rng;

fn random_test_secret() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(24)
        .map(char::from)
        .collect()
}

fn admin_pass() -> &'static str {
    static PASS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PASS.get_or_init(random_test_secret).as_str()
}

async fn spawn_test_server(rate_limit_max: usize) -> (String, TempDir) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data_dir = tmp.path().join("data");
    let temp_dir = tmp.path().join("temp");
    let db_path = tmp.path().join("db").join("app.db");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&temp_dir).unwrap();

    let master_key = load_or_init_master_key(None, &db_path).expect("master key");
    let admin_hash = hash_password(admin_pass()).expect("hash admin password");

    let config = Arc::new(Config {
        app_port: 0,
        app_base_url: String::new(),
        app_base_host: None,
        app_base_is_https: false,
        env_session_secret: None,
        data_dir,
        db_path: db_path.clone(),
        temp_dir,
        puid: None,
        pgid: None,
        admin_username: "admin".to_string(),
        session_ttl_hours: 24,
        rate_limit_max_requests: rate_limit_max,
        rate_limit_window_secs: 60,
        trust_proxy: TrustProxyMode::Disabled,
    });

    let repo = SqliteRepository::connect(&db_path).await.expect("sqlite");
    let db: Arc<dyn MetadataRepository> = Arc::new(repo);
    let generated = bootstrap_local_admin(&config, &db)
        .await
        .expect("bootstrap admin")
        .expect("expected generated bootstrap password on fresh DB");
    assert_eq!(generated.len(), 20);
    let admin_user = db
        .find_user_by_subject("local:admin")
        .await
        .expect("find admin")
        .expect("admin user exists");
    db.update_user_password(&admin_user.id, &admin_hash)
        .await
        .expect("set deterministic test password");

    let state = AppState {
        config: config.clone(),
        master_key,
        runtime_settings: Arc::new(RwLock::new(RuntimeSettings::default())),
        http_client: Client::new(),
        oidc_cache: OidcCache::new(),
        app_password_cache: AppPasswordCache::new(),
        quota_cache: QuotaCache::new(),
        db,
        rate_limiter: RateLimiter::new(rate_limit_max, 60),
    };

    let app = routes::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    (format!("http://{addr}"), tmp)
}

fn new_client() -> Client {
    Client::builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

async fn login(client: &Client, base: &str, username: &str, password: &str) -> Value {
    let res = client
        .post(format!("{base}/api/auth/password/login"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "providerId": "local",
            "username": username,
            "password": password,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK, "login request failed");
    res.json().await.unwrap()
}

#[tokio::test]
async fn test_health_and_spa_routes() {
    let (base, _tmp) = spawn_test_server(50).await;
    let client = new_client();

    let health = client
        .get(format!("{base}/api/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    let body: Value = health.json().await.unwrap();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));

    for spa_path in ["/", "/s/some-token"] {
        let resp = client
            .get(format!("{base}{spa_path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(ct.contains("text/html"));
    }

    let missing_api = client
        .get(format!("{base}/api/does-not-exist"))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_api.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_auth_csrf_password_change_and_rate_limit() {
    let (base, _tmp) = spawn_test_server(6).await;
    let client = new_client();

    let me = login(&client, &base, "admin", admin_pass()).await;
    assert_eq!(me["authenticated"], true);
    assert_eq!(me["user"]["role"], "admin");

    // Untrusted Origin -> 403 CSRF
    let csrf_origin = client
        .post(format!("{base}/api/files/mkdir"))
        .header(header::ORIGIN, "https://evil.example")
        .json(&json!({ "path": "/", "name": "evil" }))
        .send()
        .await
        .unwrap();
    assert_eq!(csrf_origin.status(), StatusCode::FORBIDDEN);

    // Cookie without Origin/Referer/X-Requested-With -> 403 CSRF
    let csrf_no_hdr = client
        .post(format!("{base}/api/files/mkdir"))
        .json(&json!({ "path": "/", "name": "evil2" }))
        .send()
        .await
        .unwrap();
    assert_eq!(csrf_no_hdr.status(), StatusCode::FORBIDDEN);

    // Self-service password change
    let new_pw = random_test_secret();
    let pw_res = client
        .post(format!("{base}/api/auth/local/password"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "currentPassword": admin_pass(), "newPassword": &new_pw }))
        .send()
        .await
        .unwrap();
    assert_eq!(pw_res.status(), StatusCode::OK);

    let client2 = new_client();
    let me2 = login(&client2, &base, "admin", &new_pw).await;
    assert_eq!(me2["authenticated"], true);

    // Rate limiting on repeated bad logins (limit=6/60s on /api/auth/password/login)
    let bad_pw = random_test_secret();
    let mut got_429 = false;
    for _ in 0..8 {
        let res = client
            .post(format!("{base}/api/auth/password/login"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "providerId": "local", "username": "admin", "password": &bad_pw }))
            .send()
            .await
            .unwrap();
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            got_429 = true;
            break;
        }
    }
    assert!(got_429, "Expected 429 Too Many Requests from rate limiter");
}

#[tokio::test]
async fn test_file_lifecycle_chunked_upload_range_and_zip() {
    let (base, tmp) = spawn_test_server(50).await;
    let client = new_client();
    login(&client, &base, "admin", admin_pass()).await;

    // mkdir
    let res = client
        .post(format!("{base}/api/files/mkdir"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/", "name": "Projects" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // 3-chunk upload
    let chunks: [&[u8]; 3] = [b"ChunkOne-", b"ChunkTwo-", b"ChunkThree!"];
    let total_size: usize = chunks.iter().map(|c| c.len()).sum();
    let init: Value = client
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/Projects",
            "filename": "notes.txt",
            "totalSize": total_size,
            "totalChunks": chunks.len(),
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let upload_id = init["uploadId"].as_str().unwrap();

    for (idx, bytes) in chunks.iter().enumerate() {
        let up = client
            .put(format!("{base}/api/uploads/{upload_id}/chunk/{idx}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .body(bytes.to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(up.status(), StatusCode::OK);
    }

    let done = client
        .post(format!("{base}/api/uploads/{upload_id}/complete"))
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .unwrap();
    assert_eq!(done.status(), StatusCode::OK);

    // Raw file stored cleanly on disk
    let raw_disk = std::fs::read_to_string(tmp.path().join("data/users/admin/Projects/notes.txt"))
        .expect("raw file on disk");
    assert_eq!(raw_disk, "ChunkOne-ChunkTwo-ChunkThree!");

    // HTTP 206 Partial Content
    let range_ok = client
        .get(format!(
            "{base}/api/files/download?path=/Projects/notes.txt"
        ))
        .header(header::RANGE, "bytes=0-4")
        .send()
        .await
        .unwrap();
    assert_eq!(range_ok.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(range_ok.text().await.unwrap(), "Chunk");

    // HTTP 416 Range Not Satisfiable
    let range_bad = client
        .get(format!(
            "{base}/api/files/download?path=/Projects/notes.txt"
        ))
        .header(header::RANGE, "bytes=9999-10000")
        .send()
        .await
        .unwrap();
    assert_eq!(range_bad.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    // Copy, Rename, Move + self-move guard
    assert_eq!(
        client
            .post(format!("{base}/api/files/copy"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "sources": ["/Projects/notes.txt"], "destination": "/Projects" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .post(format!("{base}/api/files/rename"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Projects/notes (1).txt", "newName": "moved.txt" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .post(format!("{base}/api/files/move"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "sources": ["/Projects"], "destination": "/Projects" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        client
            .post(format!("{base}/api/files/move"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "sources": ["/Projects/moved.txt"], "destination": "/" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Streaming ZIP response starts with PK\x03\x04 and ends with EOCD PK\x05\x06
    let zip_bytes = client
        .post(format!("{base}/api/files/zip"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "paths": ["/Projects", "/moved.txt"] }))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(&zip_bytes[0..4], &[0x50, 0x4b, 0x03, 0x04]);
    let eocd_pos = zip_bytes.len() - 22;
    assert_eq!(
        &zip_bytes[eocd_pos..eocd_pos + 4],
        &[0x50, 0x4b, 0x05, 0x06]
    );

    // Path traversal blocked
    let trav = client
        .get(format!("{base}/api/files?path=/../../etc"))
        .send()
        .await
        .unwrap();
    assert_eq!(trav.status(), StatusCode::FORBIDDEN);

    // Delete
    let del = client
        .delete(format!("{base}/api/files"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "paths": ["/moved.txt", "/Projects"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), StatusCode::OK);
    assert!(!tmp.path().join("data/users/admin/moved.txt").exists());
}

#[tokio::test]
async fn test_admin_multi_idp_zero_restart_and_lockout_protection() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    let admin_me = login(&admin, &base, "admin", admin_pass()).await;
    let admin_id = admin_me["user"]["id"].as_str().unwrap();

    // Cannot disable local auth while no IdP is enabled
    let lock_res = admin
        .put(format!("{base}/api/admin/settings"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "appName": "Ferrodrive",
            "appBaseUrl": "",
            "localAuthEnabled": false,
            "allowPublicShares": true,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(lock_res.status(), StatusCode::BAD_REQUEST);

    // Cannot delete or demote self
    assert_eq!(
        admin
            .delete(format!("{base}/api/admin/users/{admin_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        admin
            .put(format!("{base}/api/admin/users/{admin_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "role": "user" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Add OIDC + LDAP providers dynamically (secrets encrypted & never exposed)
    let oidc_res: Value = admin
        .post(format!("{base}/api/admin/idp"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "id": "authentik",
            "name": "Authentik SSO",
            "kind": "oidc",
            "enabled": true,
            "priority": 1,
            "config": { "issuerUrl": "https://auth.example.com/o/ferrodrive", "clientId": "cid" },
            "secret": "oidc-top-secret"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(oidc_res["hasSecret"], true);
    assert!(!oidc_res.to_string().contains("oidc-top-secret"));

    let ldap_res: Value = admin
        .post(format!("{base}/api/admin/idp"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "id": "corp-ldap",
            "name": "Corp LDAP",
            "kind": "ldap",
            "enabled": true,
            "priority": 2,
            "config": { "url": "ldaps://ldap.example.com:636", "userBaseDn": "ou=users,dc=example,dc=com" },
            "secret": "ldap-bind-secret"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ldap_res["hasSecret"], true);
    assert!(!ldap_res.to_string().contains("ldap-bind-secret"));

    // Public discovery reflects both immediately without restart
    let providers: Value = admin
        .get(format!("{base}/api/auth/providers"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(providers["ssoProviders"][0]["id"], "authentik");
    assert_eq!(providers["passwordProviders"][0]["id"], "corp-ldap");

    // Non-admin user is forbidden from /api/admin/*
    let regular_pw = random_test_secret();
    admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "regular",
            "password": &regular_pw,
            "role": "user"
        }))
        .send()
        .await
        .unwrap();
    let user_client = new_client();
    login(&user_client, &base, "regular", &regular_pw).await;
    assert_eq!(
        user_client
            .get(format!("{base}/api/admin/settings"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn test_home_isolation_user_grants_and_public_shares() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    let bob_pw = random_test_secret();
    let bob_user: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "bob",
            "displayName": "Bob Collaborator",
            "password": &bob_pw,
            "role": "user"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bob_id = bob_user["id"].as_str().unwrap();

    // Admin creates /ProjectX/doc.txt
    admin
        .post(format!("{base}/api/files/mkdir"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/", "name": "ProjectX" }))
        .send()
        .await
        .unwrap();
    let init: Value = admin
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/ProjectX",
            "filename": "doc.txt",
            "totalSize": 11,
            "totalChunks": 1
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let up_id = init["uploadId"].as_str().unwrap();
    admin
        .put(format!("{base}/api/uploads/{up_id}/chunk/0"))
        .header("X-Requested-With", "XMLHttpRequest")
        .body("hello world")
        .send()
        .await
        .unwrap();
    admin
        .post(format!("{base}/api/uploads/{up_id}/complete"))
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .unwrap();

    // Bob's Home is isolated and empty
    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;
    let bob_home: Value = bob
        .get(format!("{base}/api/files?path=/"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bob_home["items"].as_array().unwrap().len(), 0);

    // Grant viewer access to Bob on /ProjectX
    let grant: Value = admin
        .post(format!("{base}/api/grants"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/ProjectX",
            "granteeUserId": bob_id,
            "permission": "viewer"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let grant_id = grant["id"].as_str().unwrap();

    let shared_root: Value = bob
        .get(format!("{base}/api/files?path=/@shared"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(shared_root["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        bob.get(format!(
            "{base}/api/files/download?path=/@shared/{grant_id}/doc.txt"
        ))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap(),
        "hello world"
    );

    // Viewer cannot write or traverse out of granted folder
    assert_eq!(
        bob.post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": format!("/@shared/{grant_id}"), "name": "blocked" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bob.get(format!("{base}/api/files?path=/@shared/{grant_id}/../.."))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Upgrade Bob to Editor -> mkdir succeeds
    admin
        .post(format!("{base}/api/grants"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/ProjectX",
            "granteeUserId": bob_id,
            "permission": "editor"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        bob.post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": format!("/@shared/{grant_id}"), "name": "BobFolder" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Password-protected public share with maxDownloads = 1
    let share_pw = random_test_secret();
    let wrong_share_pw = random_test_secret();
    let share: Value = admin
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/ProjectX/doc.txt",
            "password": &share_pw,
            "maxDownloads": 1
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = share["token"].as_str().unwrap();

    let anon = new_client();
    let locked: Value = anon
        .get(format!("{base}/api/public/s/{token}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(locked["requiresPassword"], true);

    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/verify"))
            .json(&json!({ "password": &wrong_share_pw }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/verify"))
            .json(&json!({ "password": &share_pw }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let dl1 = anon
        .get(format!("{base}/api/public/s/{token}/download"))
        .send()
        .await
        .unwrap();
    assert_eq!(dl1.status(), StatusCode::OK);
    assert_eq!(dl1.text().await.unwrap(), "hello world");

    let dl2 = anon
        .get(format!("{base}/api/public/s/{token}/download"))
        .send()
        .await
        .unwrap();
    assert_eq!(dl2.status(), StatusCode::GONE);
}

#[tokio::test]
async fn test_security_hardening_regression() {
    let (base, tmp) = spawn_test_server(4).await;
    let client = new_client();
    login(&client, &base, "admin", admin_pass()).await;

    // Non-UUID upload IDs are rejected with 400 Bad Request
    assert_eq!(
        client
            .delete(format!("{base}/api/uploads/not-a-valid-uuid"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // 1. SPA root has CSP and Permissions-Policy headers
    let spa_resp = client.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(spa_resp.status(), StatusCode::OK);
    let spa_csp = spa_resp
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .expect("SPA CSP header missing")
        .to_str()
        .unwrap();
    assert!(spa_csp.contains("default-src 'self'"));
    assert!(spa_resp.headers().contains_key("permissions-policy"));

    // Helper to upload a single small file directly into admin Home
    let upload_file = |c: Client, b: String, name: &'static str, body: &'static [u8]| async move {
        let init: Value = c
            .post(format!("{b}/api/uploads/init"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "targetDir": "/",
                "filename": name,
                "totalSize": body.len(),
                "totalChunks": 1,
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let id = init["uploadId"].as_str().unwrap();
        assert_eq!(
            c.put(format!("{b}/api/uploads/{id}/chunk/0"))
                .header("X-Requested-With", "XMLHttpRequest")
                .body(body.to_vec())
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            c.post(format!("{b}/api/uploads/{id}/complete"))
                .header("X-Requested-With", "XMLHttpRequest")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
    };

    // 2. HTML preview downgraded to text/plain + CSP sandbox
    upload_file(
        client.clone(),
        base.clone(),
        "xss.html",
        b"<script>alert(1)</script>",
    )
    .await;
    let html_preview = client
        .get(format!("{base}/api/files/preview?path=/xss.html"))
        .send()
        .await
        .unwrap();
    assert_eq!(html_preview.status(), StatusCode::OK);
    assert_eq!(
        html_preview
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap(),
        "text/plain; charset=utf-8"
    );
    assert_eq!(
        html_preview
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap(),
        "sandbox"
    );

    // 3. SVG preview carries CSP sandbox
    upload_file(
        client.clone(),
        base.clone(),
        "icon.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#,
    )
    .await;
    let svg_preview = client
        .get(format!("{base}/api/files/preview?path=/icon.svg"))
        .send()
        .await
        .unwrap();
    assert_eq!(svg_preview.status(), StatusCode::OK);
    assert_eq!(
        svg_preview
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap(),
        "sandbox"
    );

    // 4. Multi-item ZIP excludes symlink pointing into another user's Home
    #[cfg(unix)]
    {
        let admin_dir = tmp.path().join("data/users/admin");
        let other_dir = tmp.path().join("data/users/victim");
        let folder = admin_dir.join("bundle");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&other_dir).unwrap();
        std::fs::write(folder.join("safe.txt"), b"safe").unwrap();
        let victim_secret = other_dir.join("victim-secret.txt");
        std::fs::write(&victim_secret, b"do-not-leak").unwrap();
        std::os::unix::fs::symlink(&victim_secret, folder.join("escape.txt")).unwrap();

        let zip_resp = client
            .post(format!("{base}/api/files/zip"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "paths": ["/bundle", "/xss.html"] }))
            .send()
            .await
            .unwrap();
        assert_eq!(zip_resp.status(), StatusCode::OK);
        let zip_bytes = zip_resp.bytes().await.unwrap();
        assert!(zip_bytes.windows(8).any(|w| w == b"safe.txt"));
        assert!(!zip_bytes.windows(10).any(|w| w == b"escape.txt"));
    }

    // 5. Spoofed CF-Connecting-IP / X-Forwarded-For cannot bypass rate limiter when trust_proxy=false
    let anon = new_client();
    let bad_guess = random_test_secret();
    let mut got_429 = false;
    for i in 0..8 {
        let spoof_ip = format!("203.0.113.{}", i + 1);
        let res = anon
            .post(format!("{base}/api/auth/password/login"))
            .header("CF-Connecting-IP", &spoof_ip)
            .header("X-Forwarded-For", &spoof_ip)
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "providerId": "local",
                "username": "nonexistent",
                "password": &bad_guess
            }))
            .send()
            .await
            .unwrap();
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            got_429 = true;
            break;
        }
    }
    assert!(
        got_429,
        "Expected 429 even with spoofed proxy headers when trust_proxy=false"
    );
}

#[tokio::test]
async fn test_search_stars_recent_and_content_editor() {
    let (base, tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create nested folder structure & files
    for (p, n) in [("/", "Work"), ("/Work", "Deep")] {
        assert_eq!(
            admin
                .post(format!("{base}/api/files/mkdir"))
                .header("X-Requested-With", "XMLHttpRequest")
                .json(&json!({ "path": p, "name": n }))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CREATED
        );
    }

    let upload = |c: Client, dir: &str, name: &str, body: &'static [u8]| {
        let base = base.clone();
        let dir = dir.to_string();
        let name = name.to_string();
        async move {
            let init: Value = c
                .post(format!("{base}/api/uploads/init"))
                .header("X-Requested-With", "XMLHttpRequest")
                .json(&json!({
                    "targetDir": dir,
                    "filename": name,
                    "totalSize": body.len(),
                    "totalChunks": 1,
                }))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let id = init["uploadId"].as_str().unwrap();
            assert_eq!(
                c.put(format!("{base}/api/uploads/{id}/chunk/0"))
                    .header("X-Requested-With", "XMLHttpRequest")
                    .body(body.to_vec())
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::OK
            );
            assert_eq!(
                c.post(format!("{base}/api/uploads/{id}/complete"))
                    .header("X-Requested-With", "XMLHttpRequest")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::OK
            );
        }
    };

    upload(admin.clone(), "/", "top.txt", b"top").await;
    upload(
        admin.clone(),
        "/Work/Deep",
        "needle-report.md",
        b"# Original",
    )
    .await;

    // Plant an escaping symlink whose name also contains "needle"
    #[cfg(unix)]
    {
        let other = tmp.path().join("data/users/other");
        std::fs::create_dir_all(&other).unwrap();
        let secret = other.join("needle-secret.txt");
        std::fs::write(&secret, b"secret").unwrap();
        std::os::unix::fs::symlink(
            &secret,
            tmp.path().join("data/users/admin/needle-escape.txt"),
        )
        .unwrap();
    }

    // 1. Recursive search finds nested match & excludes escaping symlink
    let sres: Value = admin
        .get(format!("{base}/api/files/search?q=NEEDLE&path=/"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let found = sres["items"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["path"], "/Work/Deep/needle-report.md");

    // 2. Star / list_starred / list_files flag / unstar
    assert_eq!(
        admin
            .post(format!("{base}/api/files/star"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Work/Deep/needle-report.md" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let starred: Value = admin
        .get(format!("{base}/api/files/starred"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(starred["items"].as_array().unwrap().len(), 1);
    assert_eq!(starred["items"][0]["starred"], true);

    assert_eq!(
        admin
            .delete(format!("{base}/api/files/star"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Work/Deep/needle-report.md" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let starred_after: Value = admin
        .get(format!("{base}/api/files/starred"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(starred_after["items"].as_array().unwrap().len(), 0);

    // 3. Recent files lists both regular files
    let recent: Value = admin
        .get(format!("{base}/api/files/recent?limit=10"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let recent_items = recent["items"].as_array().unwrap();
    assert_eq!(recent_items.len(), 2);

    // 4. Inline content editor: Owner OK, Shared Viewer 403, Shared Editor OK
    let save_ok = admin
        .put(format!("{base}/api/files/content"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/Work/Deep/needle-report.md",
            "content": "# Updated by Owner"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(save_ok.status(), StatusCode::OK);
    let preview: String = admin
        .get(format!(
            "{base}/api/files/preview?path=/Work/Deep/needle-report.md"
        ))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(preview, "# Updated by Owner");

    // Create bob and grant viewer -> 403, then editor -> 200
    let bob_pw = random_test_secret();
    let bob_user: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "bob",
            "password": &bob_pw,
            "displayName": "Bob",
            "role": "user"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bob_id = bob_user["id"].as_str().unwrap();

    let grant_v: Value = admin
        .post(format!("{base}/api/grants"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/Work/Deep/needle-report.md",
            "granteeUserId": bob_id,
            "permission": "viewer"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let gid = grant_v["id"].as_str().unwrap();

    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;

    assert_eq!(
        bob.put(format!("{base}/api/files/content"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "path": format!("/@shared/{gid}"),
                "content": "hacked"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Promote grant to editor
    assert_eq!(
        admin
            .post(format!("{base}/api/grants"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "path": "/Work/Deep/needle-report.md",
                "granteeUserId": bob_id,
                "permission": "editor"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        bob.put(format!("{base}/api/files/content"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "path": format!("/@shared/{gid}"),
                "content": "# Edited by Bob"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let preview2: String = admin
        .get(format!(
            "{base}/api/files/preview?path=/Work/Deep/needle-report.md"
        ))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(preview2, "# Edited by Bob");
}

#[tokio::test]
async fn test_trash_soft_delete_restore_and_permanent_purge() {
    let (base, tmp) = spawn_test_server(50).await;
    let client = new_client();
    login(&client, &base, "admin", admin_pass()).await;

    // Create /Docs and upload /Docs/note.txt
    assert_eq!(
        client
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "Docs" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let init: Value = client
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/Docs",
            "filename": "note.txt",
            "totalSize": 11,
            "totalChunks": 1,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = init["uploadId"].as_str().unwrap();
    assert_eq!(
        client
            .put(format!("{base}/api/uploads/{id}/chunk/0"))
            .header("X-Requested-With", "XMLHttpRequest")
            .body(b"hello trash".to_vec())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .post(format!("{base}/api/uploads/{id}/complete"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Star and create a public share link for /Docs/note.txt
    assert_eq!(
        client
            .post(format!("{base}/api/files/star"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs/note.txt" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let share: Value = client
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/Docs/note.txt" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let share_token = share["token"].as_str().unwrap();

    // Soft-delete /Docs/note.txt
    let del_res: Value = client
        .delete(format!("{base}/api/files"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "paths": ["/Docs/note.txt"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(del_res["trashed"], true);
    assert!(!tmp.path().join("data/users/admin/Docs/note.txt").exists());

    // Share link is revoked and star is removed
    let share_status = client
        .get(format!("{base}/api/public/s/{share_token}"))
        .send()
        .await
        .unwrap()
        .status();
    assert!(share_status == StatusCode::NOT_FOUND || share_status == StatusCode::GONE);
    let starred: Value = client
        .get(format!("{base}/api/files/starred"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(starred["items"].as_array().unwrap().len(), 0);

    // Trash lists note.txt
    let trash_res: Value = client
        .get(format!("{base}/api/trash"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trash_items = trash_res["items"].as_array().unwrap();
    assert_eq!(trash_items.len(), 1);
    assert_eq!(trash_items[0]["name"], "note.txt");
    let trash_id = trash_items[0]["id"].as_str().unwrap().to_string();

    // Also soft-delete /Docs so restore must recreate parent directory
    assert_eq!(
        client
            .delete(format!("{base}/api/files"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "paths": ["/Docs"] }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert!(!tmp.path().join("data/users/admin/Docs").exists());

    // Restore note.txt -> recreates /Docs and restores content
    let restore_res: Value = client
        .post(format!("{base}/api/trash/restore"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "ids": [&trash_id] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(restore_res["restored"], 1);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Docs/note.txt")).unwrap(),
        "hello trash"
    );

    // Conflict-safe restore: create newer note.txt, restore older Docs? Actually let's trash note.txt, recreate note.txt, restore -> note (1).txt
    assert_eq!(
        client
            .delete(format!("{base}/api/files"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "paths": ["/Docs/note.txt"] }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let trash_res2: Value = client
        .get(format!("{base}/api/trash"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let note_trash_id = trash_res2["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "note.txt")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(tmp.path().join("data/users/admin/Docs/note.txt"), b"newer").unwrap();
    let restore_res2: Value = client
        .post(format!("{base}/api/trash/restore"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "ids": [&note_trash_id] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        restore_res2["items"][0]["restoredPath"],
        "/Docs/note (1).txt"
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Docs/note.txt")).unwrap(),
        "newer"
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Docs/note (1).txt")).unwrap(),
        "hello trash"
    );

    // Empty trash clears remaining trashed Docs folder permanently
    let empty_res: Value = client
        .post(format!("{base}/api/trash/empty"))
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(empty_res["deleted"], 1);
    let trash_after: Value = client
        .get(format!("{base}/api/trash"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(trash_after["items"].as_array().unwrap().len(), 0);
    // Trash rejects invalid UUID with 400
    assert_eq!(
        client
            .post(format!("{base}/api/trash/restore"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "ids": ["not-a-uuid"] }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn test_create_new_file_endpoint_and_permissions() {
    let (base, tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create markdown file in Home root
    let res = admin
        .post(format!("{base}/api/files/create"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/", "name": "notes.md", "content": "# Hello" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created: Value = res.json().await.unwrap();
    assert_eq!(created["path"], "/notes.md");
    assert_eq!(created["category"], "text");
    assert_eq!(created["size"], 7);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/notes.md")).unwrap(),
        "# Hello"
    );

    // Duplicate -> 409 Conflict
    assert_eq!(
        admin
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "notes.md", "content": "dup" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );

    // Traversal name -> 403 Forbidden
    assert_eq!(
        admin
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "../escape.txt", "content": "no" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Shared folder permissions: viewer cannot create, editor can create
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "Team" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let bob_pw = random_test_secret();
    let bob_user: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "username": "bob", "password": &bob_pw, "role": "user" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bob_id = bob_user["id"].as_str().unwrap();

    let grant: Value = admin
        .post(format!("{base}/api/grants"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/Team", "granteeUserId": bob_id, "permission": "viewer" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let gid = grant["id"].as_str().unwrap();

    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;

    assert_eq!(
        bob.post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": format!("/@shared/{gid}"), "name": "a.txt", "content": "no" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Promote Bob to Editor
    assert_eq!(
        admin
            .post(format!("{base}/api/grants"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Team", "granteeUserId": bob_id, "permission": "editor" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        bob.post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(
                &json!({ "path": format!("/@shared/{gid}"), "name": "todo.txt", "content": "ok" })
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Team/todo.txt")).unwrap(),
        "ok"
    );
}

#[tokio::test]
async fn test_conflict_resolution_upload_move_copy() {
    let (base, tmp) = spawn_test_server(50).await;
    let client = new_client();
    login(&client, &base, "admin", admin_pass()).await;

    // Seed /a.txt and /Target/a.txt
    assert_eq!(
        client
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "Target" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        client
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "a.txt", "content": "root-v1" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        client
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Target", "name": "a.txt", "content": "target-v1" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // 1. check-conflicts detects a.txt and ignores missing.txt
    let chk: Value = client
        .post(format!("{base}/api/files/check-conflicts"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "destination": "/Target", "names": ["a.txt", "missing.txt"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chk["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(chk["conflicts"][0]["name"], "a.txt");

    // 2. Upload with conflict=fail rejects immediately at init
    assert_eq!(
        client
            .post(format!("{base}/api/uploads/init"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "targetDir": "/Target",
                "filename": "a.txt",
                "totalSize": 3,
                "totalChunks": 1,
                "conflict": "fail"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );

    // 3. Upload with conflict=keep_both saves as /Target/a (1).txt
    let init: Value = client
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/Target",
            "filename": "a.txt",
            "totalSize": 6,
            "totalChunks": 1,
            "conflict": "keep_both"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = init["uploadId"].as_str().unwrap();
    assert_eq!(
        client
            .put(format!("{base}/api/uploads/{id}/chunk/0"))
            .header("X-Requested-With", "XMLHttpRequest")
            .body(b"upload".to_vec())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let done: Value = client
        .post(format!("{base}/api/uploads/{id}/complete"))
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(done["path"], "/Target/a (1).txt");
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Target/a.txt")).unwrap(),
        "target-v1"
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Target/a (1).txt")).unwrap(),
        "upload"
    );

    // 4. Copy with skip & overwrite
    let copy_skip: Value = client
        .post(format!("{base}/api/files/copy"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "sources": ["/a.txt"], "destination": "/Target", "conflict": "skip" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(copy_skip["copied"], 0);
    assert_eq!(copy_skip["skipped"], 1);

    let copy_ow: Value = client
        .post(format!("{base}/api/files/copy"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "sources": ["/a.txt"], "destination": "/Target", "conflict": "overwrite" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(copy_ow["copied"], 1);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("data/users/admin/Target/a.txt")).unwrap(),
        "root-v1"
    );

    // 5. Move default fails with 409, move keep_both produces a (2).txt
    assert_eq!(
        client
            .post(format!("{base}/api/files/move"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "sources": ["/a.txt"], "destination": "/Target" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let mv_kb: Value = client
        .post(format!("{base}/api/files/move"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "sources": ["/a.txt"], "destination": "/Target", "conflict": "keep_both" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mv_kb["moved"], 1);
    assert!(tmp
        .path()
        .join("data/users/admin/Target/a (2).txt")
        .exists());
}

#[tokio::test]
async fn test_per_user_storage_quota_enforcement() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create bob with a strict 100-byte quota
    let bob_pw = random_test_secret();
    let bob_user: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "bob",
            "password": &bob_pw,
            "role": "user",
            "quotaBytes": 100
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bob_id = bob_user["id"].as_str().unwrap().to_string();
    assert_eq!(bob_user["effectiveQuotaBytes"], 100);

    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;

    // 60-byte file succeeds
    let content_60 = "a".repeat(60);
    assert_eq!(
        bob.post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "f1.txt", "content": content_60 }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Listing reports usedBytes == 60 and quotaBytes == 100
    let list: Value = bob
        .get(format!("{base}/api/files?path=/"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list["storage"]["usedBytes"], 60);
    assert_eq!(list["storage"]["quotaBytes"], 100);

    // 50-byte upload exceeds 100-byte quota -> 507 Insufficient Storage
    assert_eq!(
        bob.post(format!("{base}/api/uploads/init"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "targetDir": "/",
                "filename": "big.bin",
                "totalSize": 50,
                "totalChunks": 1
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );

    // create_file, save_file_content, and copy exceeding quota all return 507
    assert_eq!(
        bob.post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "f2.txt", "content": "b".repeat(50) }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(
        bob.put(format!("{base}/api/files/content"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/f1.txt", "content": "c".repeat(120) }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(
        bob.post(format!("{base}/api/files/copy"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "sources": ["/f1.txt"], "destination": "/" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );

    // Soft-delete f1.txt to Trash -> Trash STILL counts toward quota!
    assert_eq!(
        bob.delete(format!("{base}/api/files"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "paths": ["/f1.txt"] }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        bob.post(format!("{base}/api/uploads/init"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "targetDir": "/",
                "filename": "still_blocked.bin",
                "totalSize": 50,
                "totalChunks": 1
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );

    // Empty Trash -> frees quota -> 50-byte upload succeeds!
    assert_eq!(
        bob.post(format!("{base}/api/trash/empty"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        bob.post(format!("{base}/api/uploads/init"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "targetDir": "/",
                "filename": "ok.bin",
                "totalSize": 50,
                "totalChunks": 1
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Admin sets bob's quota to 0 (unlimited) -> 200-byte create succeeds
    let updated: Value = admin
        .put(format!("{base}/api/admin/users/{bob_id}"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "quotaBytes": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(updated["effectiveQuotaBytes"].is_null());
    assert_eq!(
        bob.post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "huge.txt", "content": "z".repeat(200) }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn test_image_thumbnail_webp_cache_and_etag() {
    let (base, tmp) = spawn_test_server(50).await;
    let client = new_client();
    login(&client, &base, "admin", admin_pass()).await;

    // Generate a real 800x600 PNG in memory
    let mut img = image::RgbImage::new(800, 600);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]);
    }
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    let photo_path = tmp.path().join("data/users/admin/photo.png");
    std::fs::write(&photo_path, &png_bytes).unwrap();

    // First request generates WebP thumbnail & caches it
    let resp1 = client
        .get(format!(
            "{base}/api/files/thumbnail?path=/photo.png&size=200"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    assert_eq!(
        resp1
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap(),
        "image/webp"
    );
    let etag = resp1
        .headers()
        .get(header::ETAG)
        .expect("ETag missing")
        .to_str()
        .unwrap()
        .to_string();
    let webp_bytes = resp1.bytes().await.unwrap();
    assert!(webp_bytes.len() > 12);
    assert_eq!(&webp_bytes[0..4], b"RIFF");
    assert_eq!(&webp_bytes[8..12], b"WEBP");

    // Second request with If-None-Match returns 304 Not Modified
    let resp2 = client
        .get(format!(
            "{base}/api/files/thumbnail?path=/photo.png&size=200"
        ))
        .header(header::IF_NONE_MATCH, &etag)
        .send()
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::NOT_MODIFIED);

    // Cached .webp file exists under temp/thumbnails
    let thumb_files: Vec<_> = std::fs::read_dir(tmp.path().join("temp/thumbnails"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(thumb_files.len(), 1);
    assert!(thumb_files[0]
        .file_name()
        .to_string_lossy()
        .ends_with(".webp"));

    // SVG is rejected with 400 Bad Request
    std::fs::write(
        tmp.path().join("data/users/admin/icon.svg"),
        b"<svg xmlns='http://www.w3.org/2000/svg'/>",
    )
    .unwrap();
    assert_eq!(
        client
            .get(format!("{base}/api/files/thumbnail?path=/icon.svg"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn test_admin_audit_logs_and_session_revocation() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create bob and sign bob in
    let bob_pw = random_test_secret();
    assert_eq!(
        admin
            .post(format!("{base}/api/admin/users"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "username": "bob", "password": &bob_pw, "role": "user" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;

    // Non-admin cannot access sessions or audit logs
    assert_eq!(
        bob.get(format!("{base}/api/admin/sessions"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bob.get(format!("{base}/api/admin/audit-logs"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Admin sees both active sessions
    let sess_res: Value = admin
        .get(format!("{base}/api/admin/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sessions = sess_res["sessions"].as_array().unwrap();
    assert!(sessions.len() >= 2);
    assert!(sessions.iter().any(|s| s["isCurrent"] == true));
    let bob_entry_id = sessions
        .iter()
        .find(|s| s["username"] == "bob")
        .expect("bob session missing")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Admin revokes bob's session -> bob's /api/auth/me becomes 401
    assert_eq!(
        admin
            .delete(format!("{base}/api/admin/sessions/{bob_entry_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        bob.get(format!("{base}/api/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Audit log contains auth.login, admin.user_create, and admin.session_revoke
    let log_res: Value = admin
        .get(format!("{base}/api/admin/audit-logs?limit=50"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let actions: Vec<&str> = log_res["logs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["action"].as_str())
        .collect();
    assert!(actions.contains(&"auth.login"));
    assert!(actions.contains(&"admin.user_create"));
    assert!(actions.contains(&"admin.session_revoke"));
}

#[tokio::test]
async fn test_storage_map_and_duplicates() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Reserved @storage folder name cannot be created at root
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "@storage" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Create folders & files: two duplicates, one unique, one moved to trash
    admin
        .post(format!("{base}/api/files/mkdir"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/", "name": "Projects" }))
        .send()
        .await
        .unwrap();

    let dup_payload = "ferrodrive-duplicate-payload-0123456789".repeat(20);
    let unique_payload = "unique-content-code-rs";
    let trashed_payload = "trashed-bytes-1234567890";

    for (path, name, content) in [
        ("/Projects", "copy-a.txt", dup_payload.as_str()),
        ("/", "copy-b.txt", dup_payload.as_str()),
        ("/Projects", "main.rs", unique_payload),
        ("/", "old.txt", trashed_payload),
    ] {
        assert_eq!(
            admin
                .post(format!("{base}/api/files/create"))
                .header("X-Requested-With", "XMLHttpRequest")
                .json(&json!({ "path": path, "name": name, "content": content }))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CREATED
        );
    }

    // Move /old.txt to trash so trashBytes > 0
    assert_eq!(
        admin
            .delete(format!("{base}/api/files"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "paths": ["/old.txt"], "permanent": false }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Check /api/files/storage-map
    let map_res: Value = admin
        .get(format!("{base}/api/files/storage-map?path=/&depth=3"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let expected_home = (dup_payload.len() * 2 + unique_payload.len()) as u64;
    assert_eq!(map_res["totalBytes"].as_u64().unwrap(), expected_home);
    assert_eq!(map_res["fileCount"].as_u64().unwrap(), 3);
    assert_eq!(
        map_res["quota"]["homeBytes"].as_u64().unwrap(),
        expected_home
    );
    assert_eq!(
        map_res["quota"]["trashBytes"].as_u64().unwrap(),
        trashed_payload.len() as u64
    );
    assert_eq!(
        map_res["quota"]["usedBytes"].as_u64().unwrap(),
        expected_home + trashed_payload.len() as u64
    );
    assert!(map_res["quota"]["totalBytes"].as_u64().unwrap() > 0);
    assert!(map_res["largestFiles"].as_array().unwrap().len() == 3);
    let cats = map_res["categories"].as_array().unwrap();
    let code_bytes = cats.iter().find(|c| c["id"] == "code").unwrap()["bytes"]
        .as_u64()
        .unwrap();
    assert_eq!(code_bytes, unique_payload.len() as u64);

    // Check /api/files/duplicates
    let dup_res: Value = admin
        .get(format!("{base}/api/files/duplicates"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let groups = dup_res["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(
        groups[0]["wastedBytes"].as_u64().unwrap(),
        dup_payload.len() as u64
    );
    assert_eq!(
        dup_res["totalWastedBytes"].as_u64().unwrap(),
        dup_payload.len() as u64
    );
    assert_eq!(groups[0]["files"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn test_public_file_drop_upload_only_share() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create a drop folder containing a private existing file
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "DropBox" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        admin
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(
                &json!({ "path": "/DropBox", "name": "existing.txt", "content": "secret-original" })
            )
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Reject mode="upload" on a file
    assert_eq!(
        admin
            .post(format!("{base}/api/shares"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/DropBox/existing.txt", "mode": "upload" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Create password-protected upload-only share link on /DropBox
    let share_pw = random_test_secret();
    let created: Value = admin
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/DropBox",
            "mode": "upload",
            "password": &share_pw
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(created["mode"], "upload");
    let token = created["token"].as_str().unwrap().to_string();

    let anon = new_client();
    // Unauthenticated metadata requires password
    let locked: Value = anon
        .get(format!("{base}/api/public/s/{token}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(locked["requiresPassword"], true);
    assert_eq!(locked["mode"], "upload");

    // Upload before unlock fails with 401
    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/uploads/init"))
            .json(&json!({ "filename": "a.txt", "totalSize": 3, "totalChunks": 1 }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Wrong password fails
    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/verify"))
            .json(&json!({ "password": "wrong-password" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Correct password unlocks
    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/verify"))
            .json(&json!({ "password": &share_pw }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Unlocked GET never leaks existing.txt
    let unlocked: Value = anon
        .get(format!("{base}/api/public/s/{token}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(unlocked["mode"], "upload");
    assert_eq!(unlocked["items"].as_array().unwrap().len(), 0);
    assert!(!unlocked.to_string().contains("existing.txt"));

    // Download endpoint is forbidden on upload-only links
    assert_eq!(
        anon.get(format!("{base}/api/public/s/{token}/download"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Upload a file with the SAME name ("existing.txt") -> KeepBoth preserves original!
    let dropped_bytes = b"anonymous-drop-content";
    let init_res: Value = anon
        .post(format!("{base}/api/public/s/{token}/uploads/init"))
        .json(&json!({
            "filename": "existing.txt",
            "totalSize": dropped_bytes.len(),
            "totalChunks": 1
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = init_res["uploadId"].as_str().unwrap().to_string();

    assert_eq!(
        anon.put(format!("{base}/api/public/s/{token}/uploads/{id}/chunk/0"))
            .body(dropped_bytes.to_vec())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let done_res: Value = anon
        .post(format!("{base}/api/public/s/{token}/uploads/{id}/complete"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(done_res["name"], "existing (1).txt");

    // Verify original file is untouched and dropped file is present
    let orig_text = admin
        .get(format!(
            "{base}/api/files/preview?path=/DropBox/existing.txt"
        ))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(orig_text, "secret-original");

    let dropped_text = admin
        .get(format!(
            "{base}/api/files/preview?path=/DropBox/existing%20(1).txt"
        ))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(dropped_text, "anonymous-drop-content");

    // Owner quota enforcement returns 507 on public file drop init
    admin
        .put(format!("{base}/api/admin/settings"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "appName": "Ferrodrive",
            "appBaseUrl": "",
            "localAuthEnabled": true,
            "allowPublicShares": true,
            "trashRetentionDays": 30,
            "defaultQuotaBytes": 50
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        anon.post(format!("{base}/api/public/s/{token}/uploads/init"))
            .json(&json!({
                "filename": "too-big.bin",
                "totalSize": 100,
                "totalChunks": 1
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );
}

#[tokio::test]
async fn test_proxy_header_spoofing_and_real_client_ip() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();

    // Login with spoofed proxy headers & internal verified IP header (TRUST_PROXY=false)
    let login_res = admin
        .post(format!("{base}/api/auth/password/login"))
        .header("X-Requested-With", "XMLHttpRequest")
        .header("X-Forwarded-For", "203.0.113.9")
        .header("X-Forwarded-Proto", "https")
        .header("X-Forwarded-Host", "evil.example.com")
        .header("X-Ferrodrive-Verified-Ip", "198.51.100.7")
        .json(&json!({ "providerId": "local", "username": "admin", "password": admin_pass() }))
        .send()
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    // Secure flag must NOT be set via spoofed X-Forwarded-Proto when TRUST_PROXY=false
    if let Some(sc) = login_res
        .headers()
        .get(reqwest::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
    {
        assert!(!sc.contains("; Secure"));
    }

    // Create file & share with spoofed X-Forwarded-Host -> URL must ignore evil.example.com
    assert_eq!(
        admin
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "host-check.txt", "content": "ok" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let share_res: Value = admin
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .header("X-Forwarded-Host", "evil.example.com")
        .header("X-Forwarded-Proto", "https")
        .json(&json!({ "path": "/host-check.txt" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let share_url = share_res["url"].as_str().unwrap();
    assert!(!share_url.contains("evil.example.com"));
    assert!(share_url.starts_with("http://127.0.0.1:"));

    // Active session and audit log must record real TCP peer IP (127.0.0.1), not spoofed headers
    let active_res: Value = admin
        .get(format!("{base}/api/admin/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let active_ip = active_res["sessions"][0]["ipAddress"].as_str().unwrap();
    assert_eq!(active_ip, "127.0.0.1");

    let log_res: Value = admin
        .get(format!("{base}/api/admin/audit-logs?action=auth.login"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let login_ip = log_res["logs"][0]["ipAddress"].as_str().unwrap();
    assert_eq!(login_ip, "127.0.0.1");
}

#[tokio::test]
async fn test_admin_sqlite_backup_download() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Non-admin receives 403
    let bob_pw = random_test_secret();
    assert_eq!(
        admin
            .post(format!("{base}/api/admin/users"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "username": "bob", "password": &bob_pw, "role": "user" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let bob = new_client();
    login(&bob, &base, "bob", &bob_pw).await;
    assert_eq!(
        bob.get(format!("{base}/api/admin/backup"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Admin downloads valid SQLite database snapshot
    let res = admin
        .get(format!("{base}/api/admin/backup"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/vnd.sqlite3")
    );
    let bytes = res.bytes().await.unwrap();
    assert!(bytes.len() > 4096);
    assert_eq!(&bytes[..16], b"SQLite format 3\0");

    // Audit log records admin.db_backup
    let log_res: Value = admin
        .get(format!(
            "{base}/api/admin/audit-logs?action=admin.db_backup"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!log_res["logs"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_full_text_content_search() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    admin
        .post(format!("{base}/api/files/mkdir"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/", "name": "Notes" }))
        .send()
        .await
        .unwrap();
    admin
        .post(format!("{base}/api/files/create"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/Notes",
            "name": "architecture.md",
            "content": "Line one\nSecret keyword: zephyrine-quantum-42\nLine three"
        }))
        .send()
        .await
        .unwrap();
    admin
        .post(format!("{base}/api/files/create"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "path": "/Notes",
            "name": "binary.txt",
            "content": "alpha\0zephyrine-quantum-42\0omega"
        }))
        .send()
        .await
        .unwrap();

    // Without content=true -> no match on filename
    let no_content: Value = admin
        .get(format!("{base}/api/files/search?q=zephyrine-quantum-42"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(no_content["items"].as_array().unwrap().len(), 0);

    // With content=true -> finds architecture.md line 2 and ignores binary.txt with NUL byte
    let with_content: Value = admin
        .get(format!(
            "{base}/api/files/search?q=zephyrine-quantum-42&content=true"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = with_content["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "architecture.md");
    assert_eq!(items[0]["matchLine"], 2);
    assert!(items[0]["snippet"]
        .as_str()
        .unwrap()
        .contains("zephyrine-quantum-42"));
}

#[tokio::test]
async fn test_app_passwords_and_webdav_lifecycle() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    let dav_client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let propfind = reqwest::Method::from_bytes(b"PROPFIND").unwrap();
    let mkcol = reqwest::Method::from_bytes(b"MKCOL").unwrap();
    let copy_m = reqwest::Method::from_bytes(b"COPY").unwrap();
    let move_m = reqwest::Method::from_bytes(b"MOVE").unwrap();
    let lock_m = reqwest::Method::from_bytes(b"LOCK").unwrap();
    let unlock_m = reqwest::Method::from_bytes(b"UNLOCK").unwrap();

    // 1. Unauthenticated PROPFIND -> 401 Basic realm challenge
    let unauth = dav_client
        .request(propfind.clone(), format!("{base}/dav/"))
        .header("Depth", "1")
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauth
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Basic realm=\"Ferrodrive WebDAV\"")
    );

    // 2. Regular account password must be rejected on WebDAV
    let bad_pw = dav_client
        .request(propfind.clone(), format!("{base}/dav/"))
        .basic_auth("admin", Some(admin_pass()))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_pw.status(), StatusCode::UNAUTHORIZED);

    // 3. Log into Web UI & generate an App Password
    login(&admin, &base, "admin", admin_pass()).await;
    let me_res: Value = admin
        .get(format!("{base}/api/auth/me"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let admin_id = me_res["user"]["id"].as_str().unwrap().to_string();

    let create_res = admin
        .post(format!("{base}/api/auth/app-passwords"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "label": "rclone-test" }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created: Value = create_res.json().await.unwrap();
    let ap_id = created["id"].as_str().unwrap().to_string();
    let ap_token = created["token"].as_str().unwrap().to_string();
    assert!(ap_token.starts_with("fdap_"));

    // 4. OPTIONS /dav/
    let opts = dav_client
        .request(reqwest::Method::OPTIONS, format!("{base}/dav/"))
        .basic_auth("admin", Some(&ap_token))
        .send()
        .await
        .unwrap();
    assert_eq!(opts.status(), StatusCode::OK);
    assert!(opts
        .headers()
        .get("dav")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .contains("1, 2"));

    // 5. MKCOL lifecycle
    assert_eq!(
        dav_client
            .request(mkcol.clone(), format!("{base}/dav/Notes"))
            .basic_auth("admin", Some(&ap_token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        dav_client
            .request(mkcol.clone(), format!("{base}/dav/Notes"))
            .basic_auth("admin", Some(&ap_token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        dav_client
            .request(mkcol.clone(), format!("{base}/dav/NoParent/Sub"))
            .basic_auth("admin", Some(&ap_token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );

    // 6. PUT create (201) and overwrite (204)
    let file_url = format!("{base}/dav/Notes/hello%20world.txt");
    assert_eq!(
        dav_client
            .put(&file_url)
            .basic_auth("admin", Some(&ap_token))
            .body("hello world")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        dav_client
            .put(&file_url)
            .basic_auth("admin", Some(&ap_token))
            .body("hello webdav!")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    // 7. PROPFIND Depth: 1
    let pf_res = dav_client
        .request(propfind.clone(), format!("{base}/dav/Notes"))
        .basic_auth("admin", Some(&ap_token))
        .header("Depth", "1")
        .send()
        .await
        .unwrap();
    assert_eq!(pf_res.status(), StatusCode::MULTI_STATUS);
    let pf_xml = pf_res.text().await.unwrap();
    assert!(pf_xml.contains("hello%20world.txt"));

    // 8. GET with Range -> 206 Partial Content
    let range_res = dav_client
        .get(&file_url)
        .basic_auth("admin", Some(&ap_token))
        .header(header::RANGE, "bytes=0-4")
        .send()
        .await
        .unwrap();
    assert_eq!(range_res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(range_res.text().await.unwrap(), "hello");

    // 9. COPY (201), COPY Overwrite: F (412), MOVE (201)
    let copy_url = format!("{base}/dav/Notes/copy.txt");
    let moved_url = format!("{base}/dav/Notes/moved.txt");
    assert_eq!(
        dav_client
            .request(copy_m.clone(), &file_url)
            .basic_auth("admin", Some(&ap_token))
            .header("Destination", &copy_url)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        dav_client
            .request(copy_m.clone(), &file_url)
            .basic_auth("admin", Some(&ap_token))
            .header("Destination", &copy_url)
            .header("Overwrite", "F")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::PRECONDITION_FAILED
    );
    assert_eq!(
        dav_client
            .request(move_m.clone(), &copy_url)
            .basic_auth("admin", Some(&ap_token))
            .header("Destination", &moved_url)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // 10. LOCK & UNLOCK
    let lock_res = dav_client
        .request(lock_m, &moved_url)
        .basic_auth("admin", Some(&ap_token))
        .send()
        .await
        .unwrap();
    assert_eq!(lock_res.status(), StatusCode::OK);
    let lock_hdr = lock_res
        .headers()
        .get("lock-token")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .to_string();
    assert!(lock_hdr.contains("opaquelocktoken:"));
    let lock_xml = lock_res.text().await.unwrap();
    assert!(lock_xml.contains("opaquelocktoken:"));
    assert_eq!(
        dav_client
            .request(unlock_m, &moved_url)
            .basic_auth("admin", Some(&ap_token))
            .header("Lock-Token", &lock_hdr)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    // 11. Quota enforcement on streaming PUT -> 507 Insufficient Storage
    assert_eq!(
        admin
            .put(format!("{base}/api/admin/users/{admin_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "quotaBytes": 1024 }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        dav_client
            .put(format!("{base}/dav/Notes/too-big.bin"))
            .basic_auth("admin", Some(&ap_token))
            .body(vec![b'x'; 4096])
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(
        admin
            .put(format!("{base}/api/admin/users/{admin_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "quotaBytes": 0 }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // 12. DELETE
    assert_eq!(
        dav_client
            .delete(&moved_url)
            .basic_auth("admin", Some(&ap_token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    // 13. Revoke invalidates HMAC cache immediately -> 401 right away
    assert_eq!(
        admin
            .delete(format!("{base}/api/auth/app-passwords/{ap_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        dav_client
            .request(propfind, format!("{base}/dav/"))
            .basic_auth("admin", Some(&ap_token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn test_file_details_metadata_dimensions_and_checksum() {
    use base64::Engine;
    use sha2::{Digest, Sha256};

    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create /Assets folder and upload a valid 1x1 PNG
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "Assets" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let png_bytes = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();
    let expected_sha: String = Sha256::digest(&png_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let init_res: Value = admin
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/Assets",
            "filename": "pixel.png",
            "totalSize": png_bytes.len(),
            "totalChunks": 1
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let up_id = init_res["uploadId"].as_str().unwrap();
    assert_eq!(
        admin
            .put(format!("{base}/api/uploads/{up_id}/chunk/0"))
            .header("X-Requested-With", "XMLHttpRequest")
            .body(png_bytes.clone())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        admin
            .post(format!("{base}/api/uploads/{up_id}/complete"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // 1. Metadata & image dimensions without checksum
    let det_res = admin
        .get(format!("{base}/api/files/details?path=/Assets/pixel.png"))
        .send()
        .await
        .unwrap();
    assert_eq!(det_res.status(), StatusCode::OK);
    let det: Value = det_res.json().await.unwrap();
    assert_eq!(det["name"], "pixel.png");
    assert_eq!(det["isDir"], false);
    assert_eq!(det["typeLabel"], "PNG Image");
    assert_eq!(det["imageWidth"], 1);
    assert_eq!(det["imageHeight"], 1);
    assert_eq!(det["locationLabel"], "Assets");
    assert_eq!(det["parentPath"], "/Assets");
    assert_eq!(det["owner"], "admin");
    assert!(det["modifiedAt"].as_str().unwrap().len() > 10);
    assert!(det["sha256"].is_null());

    // 2. With checksum=true returns exact SHA-256
    let det_hash: Value = admin
        .get(format!(
            "{base}/api/files/details?path=/Assets/pixel.png&checksum=true"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(det_hash["sha256"], expected_sha);

    // 3. Folder stats
    let folder_det: Value = admin
        .get(format!("{base}/api/files/details?path=/Assets"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(folder_det["isDir"], true);
    assert_eq!(folder_det["locationLabel"], "My Home");
    assert_eq!(folder_det["folderStats"]["files"], 1);
    assert_eq!(folder_det["folderStats"]["directItems"], 1);
    assert_eq!(folder_det["size"], png_bytes.len() as u64);

    // 4. Traversal rejected
    assert_eq!(
        admin
            .get(format!("{base}/api/files/details?path=/../etc/passwd"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn test_v1_rc_user_archive_and_collision_prevention() {
    let (base, tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create user charlie
    let pw1 = random_test_secret();
    let created: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "charlie",
            "password": pw1,
            "role": "user"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let charlie_id = created["id"].as_str().unwrap().to_string();
    let charlie_folder = created["rootFolder"].as_str().unwrap().to_string();

    // Charlie creates a secret file
    let charlie = new_client();
    login(&charlie, &base, "charlie", &pw1).await;
    assert_eq!(
        charlie
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "path": "/",
                "name": "secret.txt",
                "content": "old charlie secret"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Delete charlie with default archive mode
    assert_eq!(
        admin
            .delete(format!("{base}/api/admin/users/{charlie_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Original home moved into .archived-users/
    let orig_home = tmp.path().join("data").join("users").join(&charlie_folder);
    assert!(!orig_home.exists(), "Original home should be archived");
    let archived_dir = tmp.path().join("data").join(".archived-users");
    assert!(archived_dir.exists());
    let archived_entries: Vec<_> = std::fs::read_dir(&archived_dir)
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(archived_entries.len(), 1);
    assert!(archived_entries[0].path().join("secret.txt").exists());

    // Leave an orphan directory colliding with next user name "dana"
    let orphan_dana = tmp.path().join("data").join("users").join("dana");
    std::fs::create_dir_all(&orphan_dana).unwrap();
    std::fs::write(orphan_dana.join("orphan.txt"), b"must not leak").unwrap();

    let pw2 = random_test_secret();
    let dana: Value = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "dana",
            "password": pw2,
            "role": "user"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let dana_id = dana["id"].as_str().unwrap().to_string();
    let dana_folder = dana["rootFolder"].as_str().unwrap().to_string();
    assert_ne!(
        dana_folder, "dana",
        "New user must not inherit existing orphan folder on disk"
    );

    // Delete dana permanently (deleteFiles=true)
    assert_eq!(
        admin
            .delete(format!("{base}/api/admin/users/{dana_id}?deleteFiles=true"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert!(!tmp
        .path()
        .join("data")
        .join("users")
        .join(&dana_folder)
        .exists());
}

#[tokio::test]
async fn test_v1_rc_reserved_at_prefix_and_star_sync() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Top-level @* names must be forbidden
    for name in ["@admin", "@shares", "@home", "@anything"] {
        assert_eq!(
            admin
                .post(format!("{base}/api/files/mkdir"))
                .header("X-Requested-With", "XMLHttpRequest")
                .json(&json!({ "path": "/", "name": name }))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN,
            "Expected {name} to be reserved at Home root"
        );
    }

    // Subfolder @notes inside /Docs is allowed
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "Docs" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        admin
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs", "name": "@notes" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // Star a file inside /Docs, rename it, then move it — star must follow
    assert_eq!(
        admin
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs", "name": "a.txt", "content": "hi" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        admin
            .post(format!("{base}/api/files/star"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs/a.txt" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        admin
            .post(format!("{base}/api/files/rename"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs/a.txt", "newName": "b.txt" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let starred: Value = admin
        .get(format!("{base}/api/files/starred"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(starred["items"][0]["path"], "/Docs/b.txt");

    // Rename parent folder /Docs -> /DocsRenamed
    assert_eq!(
        admin
            .post(format!("{base}/api/files/rename"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/Docs", "newName": "DocsRenamed" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let starred2: Value = admin
        .get(format!("{base}/api/files/starred"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(starred2["items"][0]["path"], "/DocsRenamed/b.txt");
}

#[tokio::test]
async fn test_v1_rc_self_service_sessions_and_password_revocation() {
    let (base, _tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    let user_pw = random_test_secret();
    let new_pw = random_test_secret();
    assert_eq!(
        admin
            .post(format!("{base}/api/admin/users"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "username": "eve", "password": user_pw, "role": "user" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    let dev1 = new_client();
    let dev2 = new_client();
    login(&dev1, &base, "eve", &user_pw).await;
    login(&dev2, &base, "eve", &user_pw).await;

    // List self sessions from dev1
    let sess_res: Value = dev1
        .get(format!("{base}/api/auth/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sessions = sess_res["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    let current_id = sessions.iter().find(|s| s["isCurrent"] == true).unwrap()["id"]
        .as_str()
        .unwrap();
    let other_id = sessions.iter().find(|s| s["isCurrent"] == false).unwrap()["id"]
        .as_str()
        .unwrap();

    // Cannot revoke current session
    assert_eq!(
        dev1.delete(format!("{base}/api/auth/sessions/{current_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Revoke other device
    assert_eq!(
        dev1.delete(format!("{base}/api/auth/sessions/{other_id}"))
            .header("X-Requested-With", "XMLHttpRequest")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        dev2.get(format!("{base}/api/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Log dev2 back in, then change password on dev1 -> dev2 kicked, dev1 stays
    login(&dev2, &base, "eve", &user_pw).await;
    assert_eq!(
        dev1.post(format!("{base}/api/auth/local/password"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "currentPassword": user_pw, "newPassword": new_pw }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        dev1.get(format!("{base}/api/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        dev2.get(format!("{base}/api/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn test_v1_rc_webdav_trash_ephemeral_and_streaming_backup() {
    let (base, tmp) = spawn_test_server(50).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // Create App Password for WebDAV
    let ap_res: Value = admin
        .post(format!("{base}/api/auth/app-passwords"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "label": "rc-test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = ap_res["token"].as_str().unwrap();

    // PUT normal file & OS ephemeral file
    assert_eq!(
        admin
            .put(format!("{base}/dav/report.txt"))
            .basic_auth("admin", Some(token))
            .body("important")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        admin
            .put(format!("{base}/dav/.DS_Store"))
            .basic_auth("admin", Some(token))
            .body("junk")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    // DELETE normal file -> moves to Trash (default webdavDeleteToTrash = true)
    assert_eq!(
        admin
            .delete(format!("{base}/dav/report.txt"))
            .basic_auth("admin", Some(token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    // DELETE .DS_Store -> permanently deleted (not in Trash)
    assert_eq!(
        admin
            .delete(format!("{base}/dav/.DS_Store"))
            .basic_auth("admin", Some(token))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    let trash: Value = admin
        .get(format!("{base}/api/trash"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = trash["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "report.txt");

    // Audit log records IP (not empty) for webdav.trash / webdav.delete
    let logs: Value = admin
        .get(format!("{base}/api/admin/audit-logs?action=webdav."))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let log_arr = logs["logs"].as_array().unwrap();
    assert!(log_arr.iter().any(|l| l["action"] == "webdav.trash"));
    assert!(log_arr.iter().any(|l| l["action"] == "webdav.delete"));
    assert!(log_arr
        .iter()
        .all(|l| l["ipAddress"].as_str().unwrap_or("") != "unknown"));

    // Streaming backup includes Content-Length and schema_migrations table
    let backup_res = admin
        .get(format!("{base}/api/admin/backup"))
        .send()
        .await
        .unwrap();
    assert_eq!(backup_res.status(), StatusCode::OK);
    assert!(backup_res.headers().get(header::CONTENT_LENGTH).is_some());
    let backup_bytes = backup_res.bytes().await.unwrap();
    let restore_path = tmp.path().join("restored.db");
    std::fs::write(&restore_path, &backup_bytes).unwrap();
    let restored = SqliteRepository::connect(&restore_path).await.unwrap();
    assert!(restored.current_schema_version().await.unwrap() >= 2);
}

#[tokio::test]
async fn test_v1_security_and_contract_regressions() {
    let (base, tmp) = spawn_test_server(100).await;
    let admin = new_client();
    login(&admin, &base, "admin", admin_pass()).await;

    // 1. Admin settings exposes version & schemaVersion
    let settings: Value = admin
        .get(format!("{base}/api/admin/settings"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(settings["version"], env!("CARGO_PKG_VERSION"));
    assert!(settings["schemaVersion"].as_i64().unwrap() >= 2);

    // 2. Cross-port CSRF is rejected on mutating requests
    let csrf_res = admin
        .post(format!("{base}/api/files/mkdir"))
        .header("Origin", "http://127.0.0.1:3000")
        .json(&json!({ "path": "/", "name": "evil" }))
        .send()
        .await
        .unwrap();
    assert_eq!(csrf_res.status(), StatusCode::FORBIDDEN);

    // 3. Session token stored in DB is hashed (raw cookie != sessions.id)
    let login_resp = {
        let c = new_client();
        let r = c
            .post(format!("{base}/api/auth/password/login"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "providerId": "local", "username": "admin", "password": admin_pass() }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let cookie_val = r
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .strip_prefix("ferrodrive_session=")
            .unwrap()
            .to_string();
        let sess_json: Value = c
            .get(format!("{base}/api/auth/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let current_id = sess_json["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["isCurrent"] == true)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        (cookie_val, current_id)
    };
    assert_ne!(login_resp.0, login_resp.1);
    assert_eq!(login_resp.1.len(), 64);

    // 4. Chunked upload temp-disk DoS rejection
    let bad_init = admin
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/",
            "filename": "dos.bin",
            "totalSize": 1,
            "totalChunks": 100
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_init.status(), StatusCode::BAD_REQUEST);

    let ok_init = admin
        .post(format!("{base}/api/uploads/init"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "targetDir": "/",
            "filename": "small.bin",
            "totalSize": 5,
            "totalChunks": 1
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_init.status(), StatusCode::CREATED);
    let ok_init_json: Value = ok_init.json().await.unwrap();
    let up_id = ok_init_json["uploadId"].as_str().unwrap();
    let oversized_chunk = admin
        .put(format!("{base}/api/uploads/{up_id}/chunk/0"))
        .header("X-Requested-With", "XMLHttpRequest")
        .body(vec![b'A'; 64])
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_chunk.status(), StatusCode::BAD_REQUEST);

    // 5. Public share kill-switch, disabled owner, and max_downloads bypass protection
    let alice_pw = random_test_secret();
    let alice_res = admin
        .post(format!("{base}/api/admin/users"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "username": "alice_v1",
            "password": alice_pw,
            "role": "user",
            "quotaBytes": 100
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(alice_res.status(), StatusCode::CREATED);
    let alice_id = alice_res.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let alice = new_client();
    login(&alice, &base, "alice_v1", &alice_pw).await;
    assert_eq!(
        alice
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "secret.txt", "content": "0123456789" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let share_resp = alice
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/secret.txt", "maxDownloads": 1 }))
        .send()
        .await
        .unwrap();
    assert_eq!(share_resp.status(), StatusCode::CREATED);
    let token = share_resp.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    let anon = new_client();
    // ?inline=1 counts against max_downloads
    let dl1 = anon
        .get(format!("{base}/api/public/s/{token}/download?inline=1"))
        .header("Range", "bytes= 0-")
        .send()
        .await
        .unwrap();
    assert!(dl1.status().is_success());
    let dl2 = anon
        .get(format!("{base}/api/public/s/{token}/download"))
        .send()
        .await
        .unwrap();
    assert_eq!(dl2.status(), StatusCode::GONE);

    // Create another share without limit, verify allow_public_shares=false blocks it immediately
    let token2 = alice
        .post(format!("{base}/api/shares"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "path": "/secret.txt" }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    assert_eq!(
        admin
            .put(format!("{base}/api/admin/settings"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "appName": "Ferrodrive",
                "appBaseUrl": "",
                "localAuthEnabled": true,
                "allowPublicShares": false,
                "trashRetentionDays": 30,
                "defaultQuotaBytes": null,
                "webdavDeleteToTrash": true
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        anon.get(format!("{base}/api/public/s/{token2}"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // Re-enable public shares, then disable owner -> share must return 404
    admin
        .put(format!("{base}/api/admin/settings"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "appName": "Ferrodrive",
            "appBaseUrl": "",
            "localAuthEnabled": true,
            "allowPublicShares": true,
            "trashRetentionDays": 30,
            "defaultQuotaBytes": null,
            "webdavDeleteToTrash": true
        }))
        .send()
        .await
        .unwrap();
    admin
        .put(format!("{base}/api/admin/users/{alice_id}"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "disabled": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        anon.get(format!("{base}/api/public/s/{token2}"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );

    // 6. copy_items Overwrite preserves target on 507 + multi-item cumulative quota
    admin
        .put(format!("{base}/api/admin/users/{alice_id}"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({ "disabled": false, "quotaBytes": 100 }))
        .send()
        .await
        .unwrap();
    let alice2 = new_client();
    login(&alice2, &base, "alice_v1", &alice_pw).await;
    let big = "X".repeat(60);
    assert_eq!(
        alice2
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "big.txt", "content": big }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        alice2
            .post(format!("{base}/api/files/mkdir"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/", "name": "dest" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        alice2
            .post(format!("{base}/api/files/create"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({ "path": "/dest", "name": "big.txt", "content": "KEEP" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    // Current used: 10 (secret) + 60 (big) + 4 (dest/big) = 74 / 100.
    // Overwriting dest/big (4 bytes) with big (60 bytes) needs +56 -> 130 > 100 -> 507!
    let copy_res = alice2
        .post(format!("{base}/api/files/copy"))
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "sources": ["/big.txt"],
            "destination": "/dest",
            "conflict": "overwrite"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(copy_res.status(), StatusCode::INSUFFICIENT_STORAGE);
    // Original /dest/big.txt MUST still exist with "KEEP"
    let preserved = alice2
        .get(format!("{base}/api/files/preview?path=/dest/big.txt"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(preserved, "KEEP");

    // 7. Storage map & duplicates expose modifiedAt / mimeType
    let smap: Value = admin
        .get(format!("{base}/api/files/storage-map?path=/&depth=2"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(smap["largestFiles"].is_array());
    if let Some(first) = smap["largestFiles"].as_array().unwrap().first() {
        assert!(first.get("modifiedAt").is_some());
        assert!(first.get("mimeType").is_some());
        assert!(first.get("modified").is_none());
        assert!(first.get("mime").is_none());
    }

    // 8. Internal directory symlink loop does not crash/recurse in copy_items
    #[cfg(unix)]
    {
        let loop_dir = tmp
            .path()
            .join("data")
            .join("users")
            .join("admin")
            .join("loopsrc");
        std::fs::create_dir_all(&loop_dir).unwrap();
        std::fs::write(loop_dir.join("ok.txt"), b"hi").unwrap();
        std::os::unix::fs::symlink(&loop_dir, loop_dir.join("self_loop")).unwrap();
        let copy_loop = admin
            .post(format!("{base}/api/files/copy"))
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&json!({
                "sources": ["/loopsrc"],
                "destination": "/",
                "conflict": "keep_both"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(copy_loop.status(), StatusCode::OK);
    }

    // 9. Schema downgrade guard rejects newer schema version
    let future_db = tmp.path().join("future.db");
    {
        let repo = SqliteRepository::connect(&future_db).await.unwrap();
        let pool_url = format!("sqlite://{}", future_db.to_string_lossy());
        repo.close().await;
        let conn = sqlx::SqlitePool::connect(&pool_url).await.unwrap();
        sqlx::query(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (999, 'future', '2027-01-01T00:00:00Z')",
        )
        .execute(&conn)
        .await
        .unwrap();
        conn.close().await;
    }
    let err = SqliteRepository::connect(&future_db).await;
    assert!(err.is_err(), "Expected schema downgrade guard error");
}
