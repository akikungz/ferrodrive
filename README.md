# MyDrive (Rust + React)

A lightweight, minimalist, self-hosted Google Drive-like file manager built with a **Rust (Axum + SQLx)** backend and an embedded **React + Vite + TypeScript + Tailwind CSS** frontend.

All uploaded files are stored as **raw, normal files and folders** directly on disk (no block storage or vendor lock-in). SQLite stores only metadata (users, sessions, chunk upload tracking, user preferences, and share links).

---

## Features

- **Single binary & minimal footprint:** React UI is compiled and embedded into the Rust binary using `rust-embed`.
- **Direct raw filesystem access:** Browse, create folders, rename, move, copy, and delete real files on your ZFS dataset—compatible with SMB, Syncthing, and SSH.
- **Chunked & resumable uploads:** Splits files into 5 MB chunks (assembled in `TEMP_DIR` and moved atomically to `DATA_DIR` with automatic cross-dataset `EXDEV` handling). Works reliably behind **Cloudflare Tunnel** and reverse proxies with upload size limits.
- **Streaming downloads & previews:**
  - Full HTTP `206 Partial Content` (`Content-Range`) support for resumable downloads and HTML5 video/audio seeking.
  - On-the-fly streaming `.zip` downloads for folders or multiple selected items (constant memory).
  - Inline preview modal for images (with zoom), video, audio, PDF, text, code, and Markdown.
- **Public share links (`/s/{token}`):** Optional expiration date, Argon2id password protection, and max download count with revoke management.
- **Authentication:** OpenID Connect (OIDC) Authorization Code Flow with **PKCE (`S256`)** or local bootstrap admin fallback when `OIDC_ENABLED=false`.
- **Security hardening:**
  - Strict path traversal & symlink escape prevention (`403 Forbidden`).
  - CSRF validation (`Origin`/`Referer` + `X-Requested-With`) aware of `X-Forwarded-Proto` and `X-Forwarded-Host`.
  - Per-IP rate limiting on authentication and share password endpoints.
  - `HttpOnly`, `SameSite=Lax`, and conditional `Secure` cookies.

---

## Directory Layout (Proxmox VE Unprivileged LXC)

Mount your ZFS datasets into the LXC container:

```text
tank/app/mydrive  ->  /opt/mydrive
  ├── config/         (optional app config/state)
  ├── db/app.db       (SQLite database in WAL mode)
  └── temp/           (chunked upload staging area)

tank/data         ->  /opt/mydrive/data  (mapped to /data inside container)
  └── users/<user>/   (when USER_ISOLATION_MODE=per_user)
```

Create the directories inside the LXC:

```bash
mkdir -p /opt/mydrive/{config,db,temp,data}
```

If you share `tank/data` with **SMB** or **Syncthing** inside an unprivileged LXC, keep `PUID`/`PGID` aligned with the dataset owner (e.g. `1000:1000` or `0:0` inside the LXC mapped to host `100000:100000`).

---

## Quick Start (Docker Compose)

1. Copy `.env.example` to `.env` and edit values:

```bash
cp .env.example .env
# Generate SESSION_SECRET
openssl rand -hex 32
```

2. (Optional, for local admin mode) Generate an Argon2id password hash:

```bash
docker compose build
docker compose run --rm mydrive hash-password 'YourStrongPassword'
```

Paste the printed `$argon2id$...` hash into `ADMIN_PASSWORD_HASH` in `.env`.
*(If left blank when `OIDC_ENABLED=false`, MyDrive generates a random password on first startup and prints it in `docker compose logs mydrive`.)*

3. Start the service:

```bash
docker compose up -d
docker compose logs -f mydrive
```

4. Open `http://<lxc-ip>:8080` (or your configured `APP_BASE_URL`).

---

## Reverse Proxy Configuration

### Nginx

```nginx
server {
    listen 443 ssl http2;
    server_name drive.example.com;

    # Chunked uploads use 5 MB chunks, so 20M is plenty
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

### Caddy

```caddyfile
drive.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

### Cloudflare Tunnel

Point your tunnel hostname (e.g. `drive.example.com`) to `http://127.0.0.1:8080`. Cloudflare automatically sends `X-Forwarded-Proto: https` and `CF-Connecting-IP`. Because uploads are chunked at **5 MB**, large files bypass Cloudflare's 100 MB request limit automatically.

---

## OIDC Provider Examples

Set `OIDC_ENABLED=true` and configure your provider with redirect URI:

```text
https://drive.example.com/api/auth/callback
```

### Authentik
- Create an **OAuth2/OIDC Provider** (`Confidential`, Authorization Code Flow, scopes: `openid`, `profile`, `email`).
- `.env`:
  ```env
  OIDC_ENABLED=true
  OIDC_ISSUER_URL=https://auth.example.com/application/o/mydrive/
  OIDC_CLIENT_ID=<client-id>
  OIDC_CLIENT_SECRET=<client-secret>
  OIDC_REDIRECT_URL=https://drive.example.com/api/auth/callback
  OIDC_SCOPES=openid profile email
  ```

### Keycloak
- Create a client with **Client authentication** enabled and **Standard flow** enabled.
- `.env`:
  ```env
  OIDC_ENABLED=true
  OIDC_ISSUER_URL=https://keycloak.example.com/realms/<realm>
  OIDC_CLIENT_ID=mydrive
  OIDC_CLIENT_SECRET=<client-secret>
  OIDC_REDIRECT_URL=https://drive.example.com/api/auth/callback
  OIDC_SCOPES=openid profile email
  ```

### Pocket ID
- Create an OIDC Client with callback URL `https://drive.example.com/api/auth/callback`.
- `.env`:
  ```env
  OIDC_ENABLED=true
  OIDC_ISSUER_URL=https://id.example.com
  OIDC_CLIENT_ID=<client-id>
  OIDC_CLIENT_SECRET=<client-secret>
  OIDC_REDIRECT_URL=https://drive.example.com/api/auth/callback
  OIDC_SCOPES=openid profile email
  ```

---

## Local Development

```bash
# Build frontend (required before compiling Rust because assets are embedded)
cd frontend
npm install
npm run build

# Run backend unit tests
cd ../backend
cargo test

# Run server locally
DATA_DIR=/tmp/mydrive/data \
DB_PATH=/tmp/mydrive/db/app.db \
TEMP_DIR=/tmp/mydrive/temp \
APP_PORT=8080 \
cargo run
```
