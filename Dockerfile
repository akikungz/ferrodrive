# ==============================================================================
# Stage 1: Build React + Vite + Tailwind frontend
# ==============================================================================
FROM --platform=$BUILDPLATFORM node:24-alpine AS frontend-builder

WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json* ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# ==============================================================================
# Stage 2: Build Rust backend with cached dependency layer
# ==============================================================================
FROM rust:1-bookworm AS backend-builder

WORKDIR /app/backend
COPY backend/Cargo.toml backend/Cargo.lock ./

# Pre-compile and cache external Cargo dependencies in a dedicated Docker layer.
# Only invalidated when Cargo.toml or Cargo.lock changes.
RUN mkdir -p src && \
    printf 'fn main() {}\n' > src/main.rs && \
    touch src/lib.rs && \
    cargo build --release --locked && \
    rm -rf src

# Copy built frontend into ../frontend/dist relative to backend/
COPY --from=frontend-builder /app/frontend/dist /app/frontend/dist
COPY backend/src /app/backend/src

# Touch entrypoints so Cargo recompiles the ferrodrive crate against cached deps
RUN touch src/main.rs src/lib.rs && \
    cargo build --release --locked

# ==============================================================================
# Stage 3: Minimal runtime image
# ==============================================================================
FROM debian:bookworm-slim AS runtime

LABEL org.opencontainers.image.title="Ferrodrive" \
      org.opencontainers.image.description="Lightweight self-hosted Google Drive-like file manager in Rust" \
      org.opencontainers.image.source="https://github.com/akikungz/ferrodrive" \
      org.opencontainers.image.licenses="MIT"

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    tzdata \
    curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=backend-builder /app/backend/target/release/ferrodrive /usr/local/bin/ferrodrive

RUN mkdir -p /data /opt/ferrodrive/config /opt/ferrodrive/db /opt/ferrodrive/temp

ENV APP_PORT=8080 \
    DATA_DIR=/data \
    DB_PATH=/opt/ferrodrive/db/app.db \
    TEMP_DIR=/opt/ferrodrive/temp

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:${APP_PORT}/api/health || exit 1

ENTRYPOINT ["/usr/local/bin/ferrodrive"]
