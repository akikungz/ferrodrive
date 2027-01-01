# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `1.0.x` | :white_check_mark: Active security fixes |
| `< 1.0.0` | :x: Please upgrade to `1.0.0` |

## Reporting a Vulnerability

Please **do not** open public GitHub issues for security vulnerabilities.

Instead, report vulnerabilities privately using **GitHub Security Advisories**:
1. Open the repository's **Security** tab on GitHub (`https://github.com/akikungz/ferrodrive/security/advisories`).
2. Click **Report a vulnerability** and provide:
   - Affected version / commit SHA
   - Steps to reproduce or proof-of-concept
   - Impact assessment (e.g. path traversal, auth bypass, XSS, quota bypass)

You can expect an initial acknowledgment within 72 hours. Once verified, a fix will be prepared, released as a patch version (`1.0.x`), and credited in the release notes unless you prefer to remain anonymous.

## Security Architecture Highlights

- **Path & symlink isolation:** All filesystem access passes through canonical boundary checks (`backend/src/security/path.rs`) and `symlink_metadata` no-follow guards.
- **Session & secret protection:** Session tokens are stored as SHA-256 hashes in SQLite; IdP client secrets and bind passwords are encrypted at rest with AES-256-GCM (`.master.key` or `SESSION_SECRET`); passwords use Argon2id.
- **CSRF & proxy hardening:** Strict `(scheme, host, port)` `Origin`/`Referer` validation (plus `X-Requested-With` fallback) and opt-in `TRUST_PROXY` (`false` | `true` | `cloudflare`).
- **XSS & sandboxed previews:** Scriptable inline files (`.html`, `.htm`, `.xhtml`, `.xml`, `.js`, `.mjs`) are served as `text/plain` with `Content-Security-Policy: sandbox`, alongside a strict CSP on the SPA shell.
- **WebDAV isolation:** `/dav/` strictly requires revocable per-user App Passwords (`fdap_...`) and rejects regular account passwords.
