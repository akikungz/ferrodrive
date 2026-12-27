#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"

PORT="${E2E_PORT:-18180}"
if [ -n "${E2E_BIN:-}" ] && [ -x "$E2E_BIN" ]; then
  BIN="$E2E_BIN"
elif [ -x "$BACKEND_DIR/target/debug/ferrodrive" ] && [ -x "$BACKEND_DIR/target/release/ferrodrive" ]; then
  if [ "$BACKEND_DIR/target/debug/ferrodrive" -nt "$BACKEND_DIR/target/release/ferrodrive" ]; then
    BIN="$BACKEND_DIR/target/debug/ferrodrive"
  else
    BIN="$BACKEND_DIR/target/release/ferrodrive"
  fi
elif [ -x "$BACKEND_DIR/target/debug/ferrodrive" ]; then
  BIN="$BACKEND_DIR/target/debug/ferrodrive"
elif [ -x "$BACKEND_DIR/target/release/ferrodrive" ]; then
  BIN="$BACKEND_DIR/target/release/ferrodrive"
else
  (cd "$BACKEND_DIR" && cargo build)
  BIN="$BACKEND_DIR/target/debug/ferrodrive"
fi

LOG_FILE="${E2E_LOG_FILE:-/tmp/ferrodrive-e2e.log}"
: > "$LOG_FILE"

TMPDIR="$(mktemp -d /tmp/ferrodrive-e2e-XXXXXX)"
BIN_PID=""
cleanup() {
  if [ -n "$BIN_PID" ]; then
    kill "$BIN_PID" 2>/dev/null || true
    wait "$BIN_PID" 2>/dev/null || true
  fi
  rm -rf "$TMPDIR"
}
trap cleanup EXIT INT TERM

(
  cd "$TMPDIR"
  RUST_LOG="ferrodrive=info,tower_http=info" \
  APP_PORT="$PORT" \
  APP_BASE_URL="http://127.0.0.1:${PORT}" \
  SESSION_SECRET="e2e-test-session-secret-0123456789abcdef" \
  DATA_DIR="$TMPDIR/data" \
  DB_PATH="$TMPDIR/db/app.db" \
  TEMP_DIR="$TMPDIR/temp" \
  ADMIN_USERNAME="admin" \
  RATE_LIMIT_MAX_REQUESTS="200" \
  RATE_LIMIT_WINDOW_SECS="60" \
  exec "$BIN"
) >"$LOG_FILE" 2>&1 &
BIN_PID=$!
wait "$BIN_PID"
