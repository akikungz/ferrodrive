#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"

PORT="${E2E_PORT:-18180}"
if [ -x "$BACKEND_DIR/target/release/ferrodrive" ]; then
  BIN="$BACKEND_DIR/target/release/ferrodrive"
elif [ -x "$BACKEND_DIR/target/debug/ferrodrive" ]; then
  BIN="$BACKEND_DIR/target/debug/ferrodrive"
else
  (cd "$BACKEND_DIR" && cargo build)
  BIN="$BACKEND_DIR/target/debug/ferrodrive"
fi

TMPDIR="$(mktemp -d /tmp/ferrodrive-e2e-XXXXXX)"
cleanup() {
  rm -rf "$TMPDIR"
}
trap cleanup EXIT

PW_HASH="$("$BIN" hash-password 'E2eAdminPass!2026')"

APP_PORT="$PORT" \
APP_BASE_URL="http://127.0.0.1:${PORT}" \
SESSION_SECRET="e2e-test-session-secret-0123456789abcdef" \
DATA_DIR="$TMPDIR/data" \
DB_PATH="$TMPDIR/db/app.db" \
TEMP_DIR="$TMPDIR/temp" \
ADMIN_USERNAME="admin" \
ADMIN_PASSWORD_HASH="$PW_HASH" \
RATE_LIMIT_MAX_REQUESTS="200" \
RATE_LIMIT_WINDOW_SECS="60" \
"$BIN"
