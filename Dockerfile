# syntax=docker/dockerfile:1

FROM node:22-bookworm-slim AS frontend
WORKDIR /app

COPY package.json package-lock.json vite.config.ts tsconfig.json components.json ./
RUN npm ci

COPY resources ./resources
COPY public ./public
RUN npm run build

FROM rust:bookworm AS builder
WORKDIR /app

ARG CARGO_FEATURES=grammers-client
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY database ./database
COPY crates ./crates

RUN if [ -n "${CARGO_FEATURES}" ]; then \
        cargo build --release --locked --bin roxifile-rust --features "${CARGO_FEATURES}"; \
    else \
        cargo build --release --locked --bin roxifile-rust; \
    fi && \
    install -Dm755 target/release/roxifile-rust /out/roxifile-rust

FROM debian:bookworm-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    postgresql-client \
    && rm -rf /var/lib/apt/lists/* && \
    groupadd --system --gid 10001 roxifile && \
    useradd --system --uid 10001 --gid roxifile --home-dir /var/lib/roxifile --create-home --shell /usr/sbin/nologin roxifile && \
    mkdir -p /var/lib/roxifile/spool /var/backups/roxifile && \
    chown -R roxifile:roxifile /app /var/lib/roxifile /var/backups/roxifile && \
    chmod 0700 /var/lib/roxifile/spool /var/backups/roxifile

COPY --from=builder --chown=roxifile:roxifile /out/roxifile-rust /usr/local/bin/roxifile-rust
COPY --chown=roxifile:roxifile public/favicon.ico public/manifest.webmanifest public/sw.js ./public/
COPY --from=frontend --chown=roxifile:roxifile /app/public/build ./public/build

ENV APP_ENV=production \
    APP_DEBUG=false \
    ROXIFILE_SPOOL_PATH=/var/lib/roxifile/spool \
    RUST_LOG=info

USER roxifile
EXPOSE 8000

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD ["sh", "-c", "h=\"${APP_URL:-localhost}\"; h=\"${h#*://}\"; h=\"${h%%/*}\"; curl --noproxy '*' -fsS -H \"Host: ${h}\" http://127.0.0.1:8000/up"]

ENTRYPOINT ["/usr/local/bin/roxifile-rust"]
CMD ["serve", "--host", "0.0.0.0", "--port", "8000"]
