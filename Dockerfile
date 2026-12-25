# ==============================================================================
# Stage 1: Build React + Vite + Tailwind frontend
# ==============================================================================
FROM node:22-alpine AS frontend-builder

WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json* ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# ==============================================================================
# Stage 2: Build Rust backend with embedded frontend assets
# ==============================================================================
FROM rust:1-bookworm AS backend-builder

WORKDIR /app
# Copy built frontend into ../frontend/dist relative to backend/
COPY --from=frontend-builder /app/frontend/dist /app/frontend/dist
COPY backend/ /app/backend/

WORKDIR /app/backend
RUN cargo build --release --locked 2>/dev/null || cargo build --release

# ==============================================================================
# Stage 3: Minimal runtime image
# ==============================================================================
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    tzdata \
    curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=backend-builder /app/backend/target/release/mydrive /usr/local/bin/mydrive

RUN mkdir -p /data /opt/mydrive/config /opt/mydrive/db /opt/mydrive/temp

ENV APP_PORT=8080 \
    DATA_DIR=/data \
    DB_PATH=/opt/mydrive/db/app.db \
    TEMP_DIR=/opt/mydrive/temp

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:${APP_PORT}/api/health || exit 1

ENTRYPOINT ["/usr/local/bin/mydrive"]
