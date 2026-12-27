# Etapa 1: compilación de producción del frontend (Vite + Svelte)
FROM node:24-bookworm-slim AS frontend-builder
WORKDIR /app/frontend

COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci

COPY frontend/ ./
RUN npm run build

# Etapa 2: compilación release del backend (Rust + SQLx)
FROM rust:1-bookworm AS backend-builder
WORKDIR /app

COPY backend/Cargo.toml backend/Cargo.lock ./backend/
COPY backend/.sqlx ./backend/.sqlx
COPY backend/migrations ./backend/migrations
COPY backend/assets ./backend/assets
COPY backend/src ./backend/src
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked --manifest-path backend/Cargo.toml

# Etapa 3: imagen final ligera (frontend estático + backend en un solo proceso)
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /app ordexa

WORKDIR /app
COPY --from=backend-builder /app/backend/target/release/backend /app/backend-server
COPY --from=frontend-builder /app/frontend/dist /app/frontend/dist

ENV SERVER_HOST=0.0.0.0 \
    FRONTEND_DIST_DIR=/app/frontend/dist \
    RUST_LOG=backend=info,tower_http=info

HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 CMD ["/app/backend-server", "--healthcheck"]

EXPOSE 8080
USER ordexa
ENTRYPOINT ["/app/backend-server"]
