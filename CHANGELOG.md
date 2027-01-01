# Changelog

All notable changes to **Ferrodrive** are documented in this file.
Ferrodrive follows [Semantic Versioning 2.0.0](https://semver.org/).

---

## [1.0.0] - 2027-01-01

First stable **v1.0.0** release of Ferrodrive — security-hardened, contract-cleaned, and production-ready.

### Breaking Changes & Upgrade Guide (`v0.5.0` → `v1.0.0`)

1. **One-time re-login required:** Session tokens are now hashed with **SHA-256** before being stored in SQLite (`sessions.id`), neutralizing session hijacking from downloaded database backups. Existing browser sessions from `v0.5.0` will be signed out once after upgrading.
2. **Cloudflare Tunnel proxy mode (`TRUST_PROXY`):** `TRUST_PROXY=true` now trusts **only** the rightmost `X-Forwarded-For` entry (plus `X-Forwarded-Host` and `X-Forwarded-Proto`) to prevent `CF-Connecting-IP` spoofing behind Nginx, Caddy, or Traefik. If you deploy behind **Cloudflare Tunnel**, set **`TRUST_PROXY=cloudflare`**.
3. **Public Share Kill-Switch:** Disabling **Allow Public Share Links** in `/@admin/system` now immediately blocks access to *existing* public share links and File Drops (previously it only blocked creating new links). Disabling a user account also immediately blocks their existing public download shares.
4. **WebDAV `DELETE` defaults to Trash:** Enabled by default via **Admin Settings → System → Move WebDAV deletes to Trash** (OS ephemeral files like `.DS_Store`, `Thumbs.db`, `._*`, `~$*`, `.tmp`, `.swp`, `.part` are permanently deleted). Because Trash counts toward per-user storage quota, automated sync clients (e.g. `rclone sync`) may retain deleted files against quota for `trashRetentionDays` (default 30) unless disabled.
5. **v1.0.0 API Contract Standardization:**
   - Removed legacy `userIsolationMode` field from `/api/auth/providers` and `/api/auth/me`.
   - Renamed `modified` → `modifiedAt` and `mime` → `mimeType` in `/api/files/storage-map` and `/api/files/duplicates`.
   - Creation endpoints now consistently return **`201 Created`**: `POST /api/admin/users`, `POST /api/admin/idp`, `POST /api/shares`, `POST /api/uploads/init`, and `POST /api/public/s/{token}/uploads/init`.
   - *(Upgrading from `v0.4.x`)*: Legacy `/api/auth/login`, `/api/auth/callback`, `/api/auth/local/login`, `OIDC_*` env seeding, `bcrypt` hashes, and non-`@` browser URLs (`/?path=...`, `/admin`, `/shares`) were removed prior to `v1.0.0`. Use `/api/auth/oidc/<provider-id>/callback`, `/api/auth/password/login`, and canonical `/@*` routes.

### Security
- **Session token hashing:** Raw bearer tokens are never persisted in SQLite; `sessions.id` stores SHA-256 hex digests.
- **Strict origin CSRF validation:** `Origin` and `Referer` checks now validate full `(scheme, host, effective_port)` tuples (prevents cross-port same-host CSRF) and inspect all HTTP/2 `Cookie` headers.
- **Chunked upload & File Drop DoS protection:** Enforced `totalChunks` bounds relative to `totalSize`, cumulative chunk byte caps, session expiry checks, atomic `DELETE ... RETURNING` claim on `/complete`, and atomic `hard_link` allocation for `KeepBoth` uploads.
- **Public share hardening:** Blocked `?inline=1` and spaced `Range: bytes= 0-` bypasses on `max_downloads`; enforced `max_downloads` atomically *before* committing File Drop uploads.
- **OIDC & LDAP hardening:** Added 1-hour TTL to `OidcCache`, atomic `DELETE ... RETURNING` expiry check on `oidc_states`, `use=sig` filtering and EC curve/RSA `alg` checks on JWKs, trailing-slash issuer compatibility, `User-Agent` header and disabled auto-redirects on outbound HTTP client, rejected ambiguous multi-user LDAP matches, and rejected empty bind passwords when `bind_dn` is set.
- **Auth timing & async safety:** Offloaded all Argon2id hashing/verification to `spawn_blocking` with dummy verification on unknown local usernames; fixed UTF-8 slicing panic in `group_matches` and char-index bug in LDAP `escape_dn_value`.
- **Symlink loop & quota bypass fixes:** `copy_recursive_safe` skips symlinks to prevent infinite recursion and quota multiplication; `copy_items` checks cumulative quota *before* deleting overwritten targets (`507` preserves existing files); added per-user async lock and generation counter to `QuotaCache`.
- **SQLite hardening:** Explicit `.foreign_keys(true)` on pooled connections, schema downgrade guard refusing to boot on newer database schemas, and clean `db.close()` on graceful shutdown.
- **Privacy fix in `ShareModal`:** Fixed stale `selectedUserId` when searching users in the Share dialog.

### Added
- **Version visibility:** `GET /api/health` now returns `{ "status": "ok", "version": "1.0.0" }`, `GET /api/admin/settings` includes `version` and `schemaVersion`, and `/@admin/system` displays a **System Information** card.
- **API & SPA Gzip compression** (`tower-http`) with predicate skipping range responses (`206`), downloads, ZIP streams, backups, and WebDAV.
- **Self-service Active Sessions (`Avatar Menu → Active Sessions`)** to inspect and revoke your own signed-in devices.
- **Streaming ZIP64 support** with 64 MiB pre-stream safety headroom so incompressible archives near 4 GiB stay spec-compliant.
- **Safe user deletion archiving:** Deleted users' Home directories are archived to `/data/.archived-users/<folder>-<timestamp>` by default (or permanently deleted with confirmation), plus optional app-password revocation on admin password reset.
- **`SECURITY.md`**, complete `.env.example`, and pre-configured `image: ghcr.io/akikungz/ferrodrive:latest` in `docker-compose.yml`.

### Fixed
- **WebDAV `PUT` atomicity & caching:** Stages directly inside the target directory for O(1) atomic rename across mounts (`EXDEV`), uses `QuotaCache` + per-user lock, validates `Destination` host (`502`), and emits nanosecond ETags.
- **Background cleanup:** Sweeps orphaned `temp_dir/backups/backup-*.db` and `.ferrodrive-dav-*.tmp` files alongside expired sessions, OIDC states, trash, thumbnails, and caches.
- **Frontend stability & UX:** Guarded `api.me()` against `429`/`500` crashes, guarded malformed `/s/<token>` URLs, added `AbortController`/sequence guards and rollback to `loadFiles`, prevented background uploads from navigating away from the active page, fixed `UploadTray` dismiss cancellation & status text, fixed mobile folder tapping in `FileListView` and checkbox multi-select in `FileGridView`, enforced `scope`/`canWrite` in `ContextMenu` and `FileListView`, added `Escape` / `role="dialog"` / error handling across modals, prevented unsaved edits loss in `PreviewModal`, fixed `DetailsPanel` SHA-256 race and duplicate DOM mount, fixed `Trash Retention` and fractional `Default Quota` inputs, and defined `@utility no-scrollbar`.
- **CI/CD deduplication:** Consolidated frontend (Node 24 LTS artifact) and Rust (`fmt` + `clippy` + `test` + E2E) jobs, extracted release binaries directly from smoke-tested Docker images, added tag-vs-version verification, moved GitHub Release creation to `merge-manifest`, fixed `--prerelease` detection, and switched GHCR `:latest` / `:1` tags to stable SemVer tags only.

### Removed
- Removed unused `UserIsolationMode` enum, duplicate `Config.session_secret`, write-only `update_upload_chunks` DB writes, dead frontend `joinPath` / `revokeUserSessions` / `ShareModal` null-item mode, and unused Cargo crates/features (`tower`, `serde_urlencoded`, `http-body-util`, `axum` `macros`/`multipart`, `tower-http` `cors`).

---

## [0.5.0] - 2026-12-29
- Built-in RFC 4918 WebDAV server (`/dav/`) and personal App Passwords (`fdap_...`).
- Full-text content search, online SQLite `VACUUM INTO` backups, File Details inspector (`Alt+I`), and full-page `/@admin` & `/@shares` consoles with canonical `/@*` routes.
