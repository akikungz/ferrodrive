# Ferrodrive

[![CI & Build](https://github.com/akikungz/ferrodrive/actions/workflows/ci.yml/badge.svg)](https://github.com/akikungz/ferrodrive/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Backend-Rust%20(Axum)-orange.svg)](backend/Cargo.toml)
[![React](https://img.shields.io/badge/Frontend-React%20%2B%20Tailwind-38bdf8.svg)](frontend/package.json)

**Ferrodrive** is a fast, lightweight, self-hosted Google Drive-like file manager written in **Rust (Axum + SQLx + `ldap3` rustls)** with an embedded **React + Vite + TypeScript + Tailwind CSS** web UI.

All files are stored as **raw, normal files and directories on disk** (`/data/users/<user>/`) with zero block storage or vendor lock-in—making it directly compatible with ZFS datasets, SMB, Syncthing, and SSH. SQLite stores only lightweight metadata (runtime settings, encrypted IdP configs, users, sessions, stars, share links, and internal access grants).

---

## Screenshots

![Ferrodrive Dark Mode with Slim Collapsible Sidebar](docs/screenshots/home-dark.png)

| Grid View & Collapsed Rail (`56px`) | In-Browser Markdown / Code Editor |
| :---: | :---: |
| ![Grid View with Collapsed Sidebar](docs/screenshots/home-light-grid.png) | ![In-Browser Text and Markdown Editor](docs/screenshots/editor-dark.png) |

| Zero-Restart Admin Settings (Multi-IdP) | Multi-IdP Login (OIDC + LDAP + Local) |
| :---: | :---: |
| ![Admin Settings Multi-IdP UI](docs/screenshots/admin-idp-dark.png) | ![Multi-IdP Login Screen](docs/screenshots/login.png) |

---

## Highlights

- **Single Binary & Multi-Arch Docker:** Frontend assets are embedded directly into the Rust binary via `rust-embed` (~41 MB Docker image, ~7–30 MiB idle RAM) with multi-arch GHCR images for both **`linux/amd64`** and **`linux/arm64`**.
- **Zero-Restart Admin UI & Minimal `.env`:** Configure multiple **OpenID Connect (OIDC)** and **LDAP / Active Directory** identity providers (with live **Test Connection**), manage users, roles, **active sessions (both admin console and self-service `Avatar Menu → Active Sessions`)**, **audit logs** (auth, admin, share, file/trash events with 90-day retention), and update system settings directly in `/@admin`. Secrets are encrypted at rest in SQLite with **AES-256-GCM** (auto-persisting `.master.key` next to `app.db` if `SESSION_SECRET` is omitted). Session tokens are SHA-256 hashed in SQLite so database backups cannot hijack active logins.
- **Multi-IdP Login:** Use multiple OIDC SSO providers (Authentik, Keycloak, Pocket ID, etc.), LDAP/AD (LDAPS & StartTLS), and local accounts side-by-side on the same login screen.
- **Linux-Style Home Isolation + User-to-User Sharing:**
  - Every user owns an isolated Home directory (`/data/users/<folder>/`) and cannot traverse into another user's Home.
  - Share any file or folder internally with other Ferrodrive users (`Viewer` read-only or `Editor` read/write), accessible cleanly under **Shared with me** (`/@shared`).
  - Create external **public share links** (`/s/{token}`) with optional expiration date, password protection, and max download count—plus **File Drop (Upload-Only)** links on folders so external contributors can upload files without viewing or downloading existing contents (enforces owner quota and `Keep Both` collision safety).
- **Clean Google Drive-Like UX (Slim Collapsible Sidebar & Fixed Viewport Shell):**
  - Fixed viewport-locked navigation rail (`204px` expanded / `56px` icon-only rail / mobile slide-over drawer) with **My Home**, **Shared with me**, **Starred**, **Recent**, **Trash**, **Storage**, **Share Links** (`/@shares`), and **Admin** (`/@admin` for admins).
  - **File Details Inspector Pane (`Alt+I` / `Details` button):** Right-side inspector showing thumbnail preview, friendly type & MIME badge, image pixel dimensions, recursive folder stats, clickable location chip, owner & sharing summary, timestamps, Unix permissions mode, and on-demand streaming **SHA-256** checksum.
  - **Full-Page Tabbed Admin Console (`/@admin`) & Share Links Manager (`/@shares`):** Spacious dedicated pages instead of cramped modals—managing Identity Providers, Users & Quotas, Sessions, Audit Logs, and System Backups at `/@admin`, and Public Links / File Drops / User-to-User Grants (with inline `Viewer`/`Editor` switching) at `/@shares`.
  - **Storage Analyzer (`/@storage`)** with an interactive zero-dependency **Squarified Treemap** (drill down into folders), **Category Breakdown** (images, videos, audio, documents, archives, code, other), **Top 20 Largest Files**, and **SHA-256 Duplicate File Finder** with reclaimable space summary.
  - **Trash / Recycle Bin (`/@trash`)** with soft delete, one-click restore (recreates missing parent folders safely), permanent delete, Empty Trash, and configurable automatic retention purge (1–365 days).
  - **Create New File** directly in the browser (`.md`, `.txt`, `.json`, `.yaml` quick pills) opening immediately in the inline editor.
  - **Conflict Resolution Dialog** on upload, move, and copy (*Keep Both*, *Replace Existing*, or *Skip Conflicting*).
  - **Per-User & Default Storage Quotas + Shared Storage Display:** Admin Settings includes an inline quota editor (`Default` / `Unlimited` / custom `MB`/`GB`) with HTTP `507 Insufficient Storage` enforcement (counting both Home and Trash). The sidebar footer always shows **both** personal usage/quota **and** shared host volume free/total capacity.
  - **Drag-to-Move Inside Web UI:** Drag files/folders (or multi-selections) directly onto folders or ancestor breadcrumbs to move them through the conflict-checked pipeline, without conflicting with OS drag-and-drop uploads.
  - **Server-Side WebP Image Thumbnail Cache** (`/api/files/thumbnail`) with `ETag` / `304 Not Modified` caching for fast Grid view photo browsing (30-day automatic stale cache pruning).
  - **Recursive search (`Ctrl+K` / `All` toggle) & Full-Text Content Search (`Text` toggle)** across subfolders (bounded streaming scan over text, markdown, and code files with matching line numbers and snippets), **List / Grid view** toggle (with lazy WebP thumbnails), Dark / Light / System theme, right-click context menu, keyboard shortcuts, and drag-and-drop for files & folders.
  - **Built-In RFC 4918 WebDAV Server (`/dav/`) & Personal App Passwords (`fdap_...`):** Mount your isolated Home directory natively in macOS Finder, Windows Explorer, Linux GNOME, or `rclone` using revocable per-user App Passwords (works for OIDC, LDAP, and Local accounts; regular account passwords are rejected on `/dav/`). Enforces per-user storage quotas (`507 Insufficient Storage`) and constant-memory streaming uploads.
  - **One-Click Online SQLite Metadata Backup:** Admins can download a consistent point-in-time `app.db` snapshot (`VACUUM INTO`) directly from **Admin Settings → System → Database Backup** without stopping the server.
  - **In-browser Text / Markdown / Code Editor** with raw/rendered Markdown toggle, `Tab` indentation, `Ctrl+S` / `Cmd+S` save shortcut, and atomic disk writes (respects Home ownership & shared `Editor` permissions).
  - **5 MB chunked / resumable uploads** (bypasses Cloudflare Tunnel / reverse proxy size limits; handles cross-dataset ZFS `EXDEV` moves atomically).
  - HTTP **`206 Partial Content`** (`Content-Range`) downloads & HTML5 video/audio seeking, constant-memory streaming **ZIP64** archives, Gzip API/SPA compression, and inline previews (Images with zoom, Video, Audio, PDF, Text/Code/Markdown).
- **Security Hardened:**
  - Canonical path & symlink escape prevention (`403 Forbidden`), including per-item symlink guard roots in multi-item ZIP streams and symlink-skipping safe copies.
  - Stored XSS hardening: inline scriptable files (`.html`, `.htm`, `.xhtml`, `.xml`, `.js`, `.mjs`) downgraded to `text/plain; charset=utf-8` plus `Content-Security-Policy: sandbox` on previews/downloads (and strict CSP + `Permissions-Policy` on the SPA).
  - Strict `(scheme, host, port)` CSRF validation, opt-in proxy header trust (`TRUST_PROXY=false|true|cloudflare`), per-IP / per-account / per-share-token rate limiting, async Argon2id password hashing and verification, SHA-256 hashed session tokens in SQLite, global public-share kill-switch, and RFC 4515 LDAP filter escaping.

---

## Quick Start (Docker Compose)

### Using Pre-Built Image from GitHub Packages (GHCR)
```bash
docker pull ghcr.io/akikungz/ferrodrive:latest
```

### Build & Run with Docker Compose
```bash
git clone https://github.com/akikungz/ferrodrive.git
cd ferrodrive
cp .env.example .env
mkdir -p /opt/ferrodrive/{config,db,temp,data}
docker compose up -d --build
docker compose logs ferrodrive
```

On first startup, Ferrodrive automatically generates a random initial password for `admin` and prints it in the container logs:
```bash
docker compose logs ferrodrive | grep -i password
```

After signing in at `http://<host>:8080`:
1. Open **Avatar Menu → Change Password** to set your preferred local admin password.
2. Open **Admin** in the sidebar (or **Avatar Menu → Admin Settings**) to add OIDC / LDAP providers, manage users, and configure your public URL—**no server restart required**. When deleting a user, Ferrodrive archives their Home directory to `/data/.archived-users/<folder>-<timestamp>` by default (or permanently removes it with confirmation).

### Proxmox VE Unprivileged LXC Storage Layout

```text
tank/app/ferrodrive  ->  /opt/ferrodrive
  ├── config/         (optional config)
  ├── db/app.db       (SQLite WAL database + auto-generated .master.key)
  └── temp/           (chunked upload staging)

tank/data           ->  /opt/ferrodrive/data  (mounted to /data inside container)
  └── users/<user>/   (raw Linux-style Home directories)
```

Set `PUID` / `PGID` in `.env` if you share `tank/data` with SMB or Syncthing inside your LXC.

---

## Identity Provider (IdP) Setup in Web UI

### OpenID Connect (Authentik / Keycloak / Pocket ID)
1. Go to **Admin Settings → Identity Providers → Add OIDC**, pick a slug ID (e.g. `authentik`), and copy the displayed **Callback URL**:
   ```text
   https://drive.example.com/api/auth/oidc/<provider-id>/callback
   ```
2. Enter **Issuer URL**, **Client ID**, **Client Secret**, optional **Groups Claim** (`groups`), **Allowed Group**, and **Admin Group**.
3. Click **Test Connection** to verify discovery & JWKS live, then **Save Provider**.

### LDAP / Active Directory (OpenLDAP / Authentik LDAP Outpost / Samba AD)
1. Go to **Admin Settings → Identity Providers → Add LDAP**.
2. Use the **OpenLDAP / Authentik** or **Active Directory** preset button for standard filters & attribute mappings.
3. Configure **Server URL** (`ldaps://ldap.example.com:636` or `ldap://...:389` with StartTLS), **Service Bind DN / Password** (or Direct Bind DN Template), **User Base DN**, and optional **Allowed Group** / **Admin Group** (matches full DN or `CN=...`).
4. Click **Test Connection** and **Save Provider**.

---

## Mounting via WebDAV

Every authenticated user (OIDC, LDAP, or Local) can mount their isolated Home folder directly via Ferrodrive's built-in RFC 4918 WebDAV server at `/dav/`:

1. Open **Avatar Menu → App Passwords (WebDAV)** and generate a revocable app password (`fdap_...`). Save it immediately—it is shown only once.
2. Connect using:
   - **URL:** `https://drive.example.com/dav/`
   - **Username:** your Ferrodrive username
   - **Password:** the generated `fdap_...` App Password *(regular login passwords are rejected on `/dav/`)*
3. Client quick references:
   - **macOS Finder:** `Go → Connect to Server` (`Cmd+K`) → `https://drive.example.com/dav/`
   - **Windows Explorer:** *Map network drive* → `https://drive.example.com/dav/`
   - **Linux / GNOME Files:** `davs://drive.example.com/dav/`
   - **rclone:** configure a `webdav` remote with `url = https://drive.example.com/dav/`, `vendor = other`, `user = <username>`, and `pass = <obscured-fdap-token>`.

> **Reverse proxy note:** WebDAV `PUT` streams directly to disk without hitting Ferrodrive's API body limit. If you upload large files through WebDAV behind Nginx, increase `client_max_body_size` (e.g. `client_max_body_size 0;`) on `location /dav/`.

> **Trash & OS metadata note:** By default (**Admin Settings → System → Move WebDAV deletes to Trash**), deleting files over WebDAV moves them to Trash just like the web UI, while OS junk/temp files (`.DS_Store`, `Thumbs.db`, `desktop.ini`, `._*`, `~$*`, `.~lock.*`, `.tmp`, `.swp`, `.part`) are deleted permanently so they do not clutter your Recycle Bin.

---

## Backup & Restore

Ferrodrive stores user files directly on disk (`/data/users/<folder>/`) and metadata in SQLite (`/opt/ferrodrive/db/app.db`).

### Backing Up
1. **Metadata (`app.db`):** Download a consistent online snapshot via **Admin Settings → System → Database Backup** (streams SQLite `VACUUM INTO` without stopping the server).
2. **Master Encryption Key (`.master.key`):** Also back up `/opt/ferrodrive/db/.master.key` (or record your `SESSION_SECRET` env var) so encrypted OIDC/LDAP client secrets remain decryptable.
3. **User Files:** Back up `/opt/ferrodrive/data` using ZFS snapshots, `restic`, `borg`, or `rsync`.

### Restoring
1. Stop the container (`docker compose stop ferrodrive`).
2. Replace `/opt/ferrodrive/db/app.db` with your backup snapshot (and remove stale `app.db-wal` / `app.db-shm` files if present).
3. Ensure `/opt/ferrodrive/db/.master.key` (or matching `SESSION_SECRET`) and `/opt/ferrodrive/data` are in place.
4. Start the container (`docker compose up -d`). Schema migrations run automatically on startup.

---

## Reverse Proxy Configuration

### Nginx
```nginx
server {
    listen 443 ssl http2;
    server_name drive.example.com;
    client_max_body_size 20M;

    location /dav/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        client_max_body_size 0;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Host $host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_buffering off;
        proxy_request_buffering off;
    }

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Host $host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_buffering off;
        proxy_request_buffering off;
    }
}
```

### Caddy
```caddyfile
drive.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

### Cloudflare Tunnel
Point your tunnel hostname to `http://127.0.0.1:8080`. Uploads are chunked at **5 MB** to bypass Cloudflare request size limits automatically.

> **Important:** Set `TRUST_PROXY=true` in `.env` **only** behind a trusted reverse proxy (Nginx, Caddy, Traefik) so the rightmost `X-Forwarded-For`, `X-Forwarded-Host`, and `X-Forwarded-Proto` headers are honored. Use `TRUST_PROXY=cloudflare` when running behind **Cloudflare Tunnel** to also trust `CF-Connecting-IP`.

---

## Minimal Environment Variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `APP_PORT` | `8080` | HTTP port exposed inside the container |
| `APP_BASE_URL` | *(auto)* | Optional static public URL (e.g. `https://drive.example.com`; editable live in `/@admin/system`) |
| `DATA_DIR` | `/data` | Root directory for per-user Home folders (`users/<user>/`) |
| `DB_PATH` | `/opt/ferrodrive/db/app.db` | SQLite database file path (WAL mode) |
| `TEMP_DIR` | `/opt/ferrodrive/temp` | Staging directory for chunked uploads, thumbnails, and backups (auto-cleaned) |
| `TRUST_PROXY` | `false` | `false` (direct), `true` (Nginx/Caddy/Traefik), or `cloudflare` (Cloudflare Tunnel + `CF-Connecting-IP`) |
| `PUID` / `PGID` | *(unset)* / `0` in Compose | Optional numeric UID/GID ownership (`chown`) for SMB/Syncthing compatibility |
| `SESSION_SECRET` | *(auto)* | Optional secret (≥ 16 chars) for master encryption key (`.master.key` auto-generated if empty) |
| `SESSION_TTL_HOURS` | `168` | Session lifetime in hours (default: 7 days) |
| `RATE_LIMIT_MAX_REQUESTS` | `15` | Maximum requests per rate-limit bucket window |
| `RATE_LIMIT_WINDOW_SECS` | `60` | Rate-limit sliding window duration in seconds |
| `ADMIN_USERNAME` | `admin` | Bootstrap local admin username (random password printed on first startup) |
| `RUST_LOG` | `ferrodrive=info,tower_http=info` | Tracing log filter |
| `TZ` | `UTC` | Container timezone |

---

## Local Development & Testing

```bash
# Frontend lint, unit tests (Vitest), and production build
cd frontend
npm ci
npm run lint
npm test
npm run build

# Backend format check, clippy, unit + HTTP API integration tests
cd ../backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build

# Headless Chromium browser E2E tests (Playwright)
cd ../frontend
npx playwright install --with-deps chromium
npm run test:e2e
```

---

## Versioning & Releases

Ferrodrive follows [Semantic Versioning 2.0.0](https://semver.org/):
- Pre-releases: `v0.1.0-alpha.1` → `v0.1.0-beta.1` → `v1.0.0-rc.1`
- Stable releases: `v0.1.0` → `v0.5.0` → `v1.0.0`

See [CHANGELOG.md](CHANGELOG.md) for release notes and upgrade guides, and [SECURITY.md](SECURITY.md) for vulnerability reporting.

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a Pull Request.

## License

Licensed under the [MIT License](LICENSE).
