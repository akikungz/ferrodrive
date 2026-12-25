# Ferrodrive (Rust + React)

A lightweight, minimalist, self-hosted Google Drive-like file manager built with a **Rust (Axum + SQLx + `ldap3` rustls)** backend and an embedded **React + Vite + TypeScript + Tailwind CSS** frontend.

All uploaded files are stored as **raw, normal files and folders** directly on disk (`/data/users/<user>/`) with no block storage or vendor lock-in. SQLite stores only metadata, runtime settings, encrypted IdP credentials, and access grants.

---

## Key Features

- **Minimal `.env` & Zero-Restart Admin UI:** Configure multiple **OpenID Connect (OIDC)** and **LDAP / Active Directory** identity providers, manage users & roles, set `Public Base URL`, toggle local login and public share links — all live in **Admin Settings** (persisted in SQLite with **AES-256-GCM** encrypted secrets; auto-persists `.master.key` next to `app.db` if `SESSION_SECRET` is omitted).
- **Multi-IdP Login:** Use **multiple OIDC SSO providers** (Authentik, Keycloak, Pocket ID, etc.) **+ LDAP/AD** (LDAPS / StartTLS) **+ Local fallback admin** simultaneously on the same login screen.
- **Linux-Style Home Isolation + User-to-User Sharing:**
  - Every user owns an isolated Home directory (`/data/users/<folder>/`) and cannot browse or escape into another user's Home.
  - Owners can share any file or folder with **other users** inside Ferrodrive (`Viewer` read-only or `Editor` read/write), accessible cleanly under **Shared with me** (`/@shared`).
  - Owners can also create **public share links** (`/s/{token}`) with optional expiry, password protection, and max download count.
- **Raw Filesystem Operations & Chunked Uploads:**
  - Browse, create folders, rename, move, copy (including copying shared items into your own Home), delete.
  - **5 MB chunked / resumable uploads** (works reliably behind Cloudflare Tunnel and reverse proxies; handles cross-dataset ZFS `EXDEV` moves atomically).
  - HTTP **`206 Partial Content`** (`Content-Range`) downloads & HTML5 media seeking, plus constant-memory streaming **`.zip`** downloads.
  - Inline preview modal for images (with zoom), video, audio, PDF, text, code, and Markdown.

---

## Quick Start (Docker Compose)

```bash
cp .env.example .env
mkdir -p /opt/mydrive/{config,db,temp,data}
docker compose up -d --build
docker compose logs ferrodrive
```

On first startup without `ADMIN_PASSWORD_HASH`, Ferrodrive generates a random bootstrap password for `admin` and prints it in `docker compose logs ferrodrive`. Sign in, then:
1. Open **Avatar Menu → Change Password** to set your preferred local admin password.
2. Open **Avatar Menu → Admin Settings (IdP / Users)** to add OIDC / LDAP providers, manage users, and configure your public URL — **no restart needed**.

---

## Identity Provider (IdP) Setup in Web UI

### OpenID Connect (Authentik / Keycloak / Pocket ID)
1. In **Admin Settings → Identity Providers → Add OIDC**, set a slug ID (e.g. `authentik`) and copy the displayed **Callback URL**:
   ```text
   https://drive.example.com/api/auth/oidc/<provider-id>/callback
   ```
2. Fill in **Issuer URL**, **Client ID**, **Client Secret** (encrypted at rest in SQLite), optional **Groups Claim** (`groups`), **Allowed Group**, and **Admin Group**.
3. Click **Test Connection** to verify discovery & JWKS immediately, then **Save Provider**.

### LDAP / Active Directory (OpenLDAP / Authentik LDAP Outpost / Samba AD)
1. In **Admin Settings → Identity Providers → Add LDAP**.
2. Click the **OpenLDAP / Authentik** or **Active Directory** quick preset button to populate standard filters & attribute mappings.
3. Configure **Server URL** (`ldaps://ldap.example.com:636` or `ldap://...:389` with StartTLS), **Service Bind DN / Password** (or Direct Bind DN Template), **User Base DN**, and optional **Allowed Group** / **Admin Group** (matches full DN or `CN=...`).
4. Click **Test Connection** and **Save Provider**.

---

## Reverse Proxy Configuration

### Nginx
```nginx
server {
    listen 443 ssl http2;
    server_name drive.example.com;
    client_max_body_size 20M;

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

### Cloudflare Tunnel
Point your tunnel hostname to `http://127.0.0.1:8080`. Uploads are chunked at **5 MB** to bypass Cloudflare request size limits automatically, and Ferrodrive honors `X-Forwarded-Proto`, `X-Forwarded-Host`, and `CF-Connecting-IP`.

---

## Local Development

```bash
# Build embedded frontend first
cd frontend && npm install && npm run build

# Run Rust unit tests (13 tests: path guard, symlink escape, crypto, LDAP escaping, ZIP, auth)
cd ../backend && cargo test

# Start locally with minimal env
DATA_DIR=/tmp/mydrive/data DB_PATH=/tmp/mydrive/db/app.db TEMP_DIR=/tmp/mydrive/temp cargo run
```
