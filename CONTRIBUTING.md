# Contributing to Ferrodrive

Thank you for your interest in contributing to **Ferrodrive**! We aim to keep Ferrodrive fast, minimal, secure, and vendor-lock-in free (raw files on disk + lightweight SQLite metadata).

---

## Development Setup

### Prerequisites
- **Rust** stable toolchain with `rustfmt` and `clippy` (`rustup component add rustfmt clippy`)
- **Node.js 22+** and `npm`
- **Chromium** (for Playwright browser E2E tests: `cd frontend && npx playwright install --with-deps chromium`)

### Building & Running Locally

Because the React frontend is embedded directly into the Rust binary via `rust-embed`, build the frontend at least once before compiling the backend:

```bash
# 1. Install and build frontend
cd frontend
npm ci
npm run build

# 2. Run backend locally with temporary directories
cd ../backend
DATA_DIR=/tmp/ferrodrive/data \
DB_PATH=/tmp/ferrodrive/db/app.db \
TEMP_DIR=/tmp/ferrodrive/temp \
APP_PORT=8080 \
cargo run
```

For hot-reloading frontend work, run `npm run dev` inside `frontend/` (Vite proxies `/api` to `http://localhost:8080`).

---

## Branching & Pull Request Workflow

- **`main`**: Production-ready branch. Protected by CI (`Frontend (Node 24 LTS)` and `Backend (Rust) & Playwright E2E`). Tagging `v*` triggers the full multi-arch release binary + Docker image build.
- **`dev`**: Integration branch for upcoming features. Pushes trigger CI + build verification.
- **`release` / `release/*`**: Release stabilization branches.
- **`feat/<topic>`**, **`fix/<topic>`**, **`docs/<topic>`**, **`chore/<topic>`**: Short-lived topic branches opened as Pull Requests into `main` or `dev`.

### Commit Convention
We follow [Conventional Commits](https://www.conventionalcommits.org/) and prefer small, focused per-feature commits:

- `feat(scope): ...` — new feature
- `fix(scope): ...` — bug fix
- `docs(scope): ...` — documentation only
- `test(scope): ...` — unit, integration, or E2E tests
- `ci(scope): ...` — GitHub Actions / workflow changes
- `chore(scope): ...` — maintenance, dependencies, formatting

---

## Versioning Convention (SemVer 2.0.0)

Ferrodrive uses [Semantic Versioning 2.0.0](https://semver.org/):

| Stage | Git Tag / Version | Description |
|---|---|---|
| Alpha | `v0.1.0-alpha.1`, `v0.1.0-alpha.2` | Early preview; breaking config/API changes possible |
| Beta | `v0.1.0-beta.1` | Feature-complete for milestone; stabilization & bug fixes |
| Release Candidate | `v0.1.0-rc.1` | Final verification before stable release |
| Stable | `v0.1.0` → `v1.0.0` | Stable release (`MAJOR.MINOR.PATCH`) |

Keep `backend/Cargo.toml`, `backend/Cargo.lock`, `frontend/package.json`, and `frontend/package-lock.json` versions synchronized with the Git tag (without the leading `v`). CI enforces this automatically on `v*` tags.

---

## Required Checks Before Opening a PR

All Pull Requests must pass our GitHub Actions CI (`Frontend (Node 24 LTS)` and `Backend (Rust) & Playwright E2E`). Run these locally before pushing:

```bash
# Frontend lint, type-check, unit tests, and build
cd frontend
npm run lint
npm test
npm run build

# Backend formatting, clippy, unit tests, and HTTP API integration tests
cd ../backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build

# Headless Chromium browser E2E tests
cd ../frontend
npm run test:e2e
```

### Security Guidelines
- Never bypass `backend/src/security/path.rs` canonical path & symlink boundary checks when accessing user files.
- Never commit `.env` files, real secrets, tokens, or test databases.
- Keep `reqwest`, `sqlx`, and `ldap3` on pure-Rust TLS (`rustls`) so container images remain small and free of OpenSSL system dependencies.
