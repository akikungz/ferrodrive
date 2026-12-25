# Project Specification: Lightweight Self-Hosted File Drive (Cloud Drive Web App)

## 1. Overview & Design Goals
Build a fast, lightweight, minimalist self-hosted web file manager ("Google Drive-like" raw file experience) designed to run inside a **Proxmox VE Unprivileged LXC** via Docker Compose.
- **No Vendor Lock-in / No Block Storage:** All uploaded files MUST be stored as raw, normal files and directories on the host filesystem (ZFS dataset), preserving original filenames and folder structures.
- **Clean, Spacious UI (No Heavy Sidebar):** Maximize horizontal screen space. Use a **slim Top Navigation Bar + Breadcrumb path + Main File View (List / Grid toggle)** instead of a wide permanent sidebar.
- **Centralized Auth Ready:** Delegate authentication to an external **OIDC (OpenID Connect)** Identity Provider (e.g., Authentik, Keycloak, Pocket ID) with optional local fallback admin/bootstrap mode for initial testing.
- **Lightweight Footprint:** Low RAM/CPU usage, clean container boundaries, easily configurable via `.env`.

---

## 2. Deployment Environment & Storage Layout
Target environment: **Proxmox VE Unprivileged LXC** running Docker + Docker Compose.
- **App/Config/DB Dataset:** `tank/app/mydrive` → mounted to `/opt/mydrive`
  - `/opt/mydrive/config` (app config, optional local state)
  - `/opt/mydrive/db` (PostgreSQL data or SQLite file)
  - `/opt/mydrive/temp` (temporary storage for chunked uploads / zipping)
- **Raw Data Dataset:** `tank/data` → mounted to `/opt/mydrive/data` (mapped to `/data` inside the app container)
  - Contains user directories and raw files directly on disk.
- **UID/GID & Permissions:** Respect container `PUID`/`PGID` (default `0:0` or configurable via `.env`) so files remain accessible to other LXC services (e.g., SMB, Syncthing).
- **Reverse Proxy Ready:** App runs behind HTTPS Reverse Proxy / Cloudflare Tunnel. Must support `X-Forwarded-Proto`, `X-Forwarded-Host`, and configurable `APP_BASE_URL` (e.g., `https://drive.akikungz.uk`) with proper CSRF/CORS handling.

---

## 3. Recommended Tech Stack
- **Backend:** Go (Fiber or Gin/Echo) — single static binary, minimal RAM, excellent streaming I/O and filesystem handling.
- **Database:** SQLite (default for simple setup, stored in `/opt/mydrive/db/app.db`) with clean repository abstraction allowing switch to PostgreSQL later if needed. *(Store metadata ONLY for share links, user preferences, and user-to-directory mapping—NEVER lock file contents inside the DB.)*
- **Frontend:** React + Vite + TypeScript + Tailwind CSS (or SvelteKit), served as static assets embedded into the Go binary (single container deployment) or via a lightweight Nginx stage.
- **Icons:** Lucide Icons.

---

## 4. Core Functional Requirements (MVP v1)

### 4.1 Authentication & Authorization (OIDC + Basic Local)
- Support **OpenID Connect (OIDC)** Authorization Code Flow with PKCE:
  - Configurable via `.env`: `OIDC_ENABLED`, `OIDC_ISSUER_URL`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, `OIDC_REDIRECT_URL`, `OIDC_SCOPES` (default: `openid profile email`).
  - Auto-provision user record on first login (Just-in-Time provisioning) mapped to a dedicated root directory: `/data/users/<sanitized_username_or_sub>/` (configurable: shared root vs. per-user isolated folder).
- Support secure HTTP-only, `Secure` (when HTTPS), `SameSite=Lax` session cookies.
- **Local Fallback Mode:** When `OIDC_ENABLED=false`, allow login with a single bootstrap admin account defined via `ADMIN_USERNAME` and `ADMIN_PASSWORD_HASH` (or auto-generated password logged on first run).

### 4.2 File Operations (Raw Filesystem Direct Access)
- **Browse:** List directories and files with metadata (name, size, modified time, MIME type/extension). Support sorting (name, size, date) and filtering by keyword within the current directory.
- **Create:** Create new folders.
- **Upload:**
  - Drag-and-drop & multi-file picker.
  - **Chunked / Resumable Upload** (e.g., 5–10 MB chunks, assembled in `/opt/mydrive/temp`, then atomically moved to target path) to reliably bypass Reverse Proxy / Cloudflare Tunnel upload size limits.
  - Upload progress bar (floating bottom-right card, dismissible).
- **Download:**
  - Direct streaming download with `Content-Range` (HTTP 206) support for resuming and media seeking.
  - Download multiple selected files/folders as an on-the-fly streamed `.zip` archive.
- **Manage:** Rename, Move (via simple modal folder picker), Copy, Delete (with confirmation modal).
- **Preview Modal (Overlay):**
  - Images (`jpg`, `png`, `webp`, `gif`, `svg`)
  - Video/Audio (`mp4`, `webm`, `mp3`, `wav`, `m4a`) via native HTML5 player
  - Text/Code/Markdown (`txt`, `md`, `json`, `yaml`, `log`, etc.)
  - PDF (inline iframe / browser viewer)

### 4.3 Share Links
- Generate public share links for a specific file or folder: `GET /s/{token}`
- Optional settings per share link:
  - **Expiration Date** (never, 1h, 1d, 7d, 30d, custom)
  - **Optional Password Protection** (hashed with bcrypt/argon2)
  - **Max Download Count** (optional)
- Clean public download/browse page for recipients (no login required, respects password & expiry).
- Management modal/popover to view and revoke active share links.

### 4.4 Security Requirements (Non-Negotiable)
- **Strict Path Traversal Prevention:** Every file path received from the client MUST be cleaned (`filepath.Clean`), resolved (`filepath.EvalSymlinks` where applicable), and strictly verified to remain inside the user's allowed root directory (`strings.HasPrefix`). Reject `..` escapes and symlink escapes outside the root with `403 Forbidden`.
- **CSRF & Origin Protection:** Validate `Origin`/`Referer` and handle `X-Forwarded-Proto: https` accurately when running behind reverse proxies.
- **Rate Limiting:** Basic rate limit on `/api/auth/*` and `/s/{token}` password verification endpoints.
- **Zero Secrets in Repo:** Provide `.env.example` only.

---

## 5. UI / UX Specification (Minimalist, No Sidebar)
- **Color Theme:** Clean modern neutral palette with automatic **Dark/Light Mode** toggle (default follows system preference).
- **Layout Structure:**
  1. **Top Bar (fixed, height ~56px):**
     - Left: App logo/name
     - Center: Search input (filters current folder / quick jump)
     - Right: Primary **"Upload"** button, **"New Folder"** button, View toggle (Grid / List), User avatar menu (Links, Theme toggle, Logout)
  2. **Sub-header / Breadcrumb Bar:**
     - Interactive breadcrumb trail: `Home / Projects / 2026 / ...`
     - Contextual action bar that appears when 1+ items are selected (Download ZIP, Move, Rename, Share, Delete, Clear Selection).
  3. **Main Content Area (100% viewport width minus small padding):**
     - **List View (default):** Compact table showing icon, name, size, modified date, and quick hover actions (Download, Share, More `...`).
     - **Grid View:** Responsive card grid with clean file type icons/image thumbnails.
     - Right-click context menu & keyboard shortcuts (`Ctrl/Cmd+A`, `Delete`, `Enter` to open/preview, `Esc` to close modal).
- **Mobile Responsive:** Works smoothly on phone browsers (tap to open, clean bottom/overflow action menu).

---

## 6. API Surface (REST)
```text
# Auth
GET    /api/auth/login          -> Redirect to OIDC provider (or local login state)
GET    /api/auth/callback       -> OIDC callback handler
POST   /api/auth/local/login    -> Local fallback login
POST   /api/auth/logout         -> Clear session
GET    /api/auth/me             -> Current user profile & mode

# Files
GET    /api/files?path=/...&sort=name&order=asc
POST   /api/files/mkdir         -> { path, name }
POST   /api/files/rename        -> { path, newName }
POST   /api/files/move          -> { sources: [], destination }
DELETE /api/files               -> { paths: [] }
GET    /api/files/download?path=/...
POST   /api/files/zip           -> { paths: [] } (stream zip)
GET    /api/files/preview?path=/...

# Chunked Uploads
POST   /api/uploads/init        -> { targetDir, filename, totalSize, totalChunks } -> { uploadId }
PUT    /api/uploads/{uploadId}/chunk/{index}
POST   /api/uploads/{uploadId}/complete
DELETE /api/uploads/{uploadId}  -> Cancel & cleanup temp chunks

# Shares
GET    /api/shares              -> List active shares created by current user
POST   /api/shares              -> { path, expiresAt?, password?, maxDownloads? }
DELETE /api/shares/{id}         -> Revoke share link
GET    /api/public/s/{token}    -> Public share metadata (or require password)
POST   /api/public/s/{token}/verify -> { password }
GET    /api/public/s/{token}/download

```

---

## 7. Deliverables Expected from Antigravity

1. Complete source code (`backend/` in Go + `frontend/` in React/Vite/Tailwind).
2. Multi-stage `Dockerfile` producing a minimal image with the compiled frontend embedded in the Go binary.
3. `docker-compose.yml` structured for `/opt/mydrive` (app/db/temp) and `/opt/mydrive/data` (raw files).
4. `.env.example` documenting all variables (`APP_PORT`, `APP_BASE_URL`, `SESSION_SECRET`, `TZ`, `OIDC_*`, `DATA_DIR`, `DB_PATH`, `TEMP_DIR`, `USER_ISOLATION_MODE`).
5. `README.md` with setup instructions for Proxmox Unprivileged LXC, Reverse Proxy headers, and OIDC configuration examples (Authentik / Keycloak / Pocket ID).
