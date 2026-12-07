# Deployment, Operations & Backup Runbook

## Reproducible Build

- **Rust binary (locked dependencies):** `cargo build --release --locked`
- **Frontend assets (Vite+):** `npm ci && npm run build`
- **Domain boundary check (CI):** `bash scripts/check-domain-layout.sh`

## Runtime Topology

1. **Application Server**: Single Rust binary serving Inertia SSR/SPA responses, TUS uploads, HTTP Range previews/downloads, and `/api/v1/*` behind a reverse proxy (Caddy/Nginx with streaming request/response buffering disabled for `/tus*` and `/files/*/download`).
2. **PostgreSQL**: Primary system of record. Run `laravel migrate` before starting workers.
3. **Redis**: Used for session/cache/queue coordination and readiness checks (`GET /api/ready`).
4. **Spool Volume**: Dedicated local filesystem volume (`SpoolStorage`) with `0700` permissions matching `ROXIFILE_SPOOL_PATH`.
5. **Reverse Proxy & TLS**: Force HTTPS (`APP_URL=https://...`) so session cookies enforce `Secure`, `HttpOnly`, and `SameSite=Lax`.
6. **Broadcasting (`ROXI-26D`)**: Laravel Rust Reverb integration exists in `src/routes/channels.rs`; verify multi-process/multi-node WebSocket scale requirements before enabling multi-instance deployments, using `GET /transfers/status` snapshots as authoritative state fallback.

## Backup & Restore Verification

1. Take consistent PostgreSQL logical/physical backups (`pg_dump --format=custom`) covering all 60+ migrations (`users`, `storage_objects`, `upload_transfers`, `telegram_sessions`, `protection_devices`, `sharing_*`, `media_*`).
2. Encrypt offsite backups before leaving host storage; keep TLS keys and Telegram session snapshots out of Git.
3. Periodically restore into an isolated test PostgreSQL instance and run `laravel migrate:status` + read-only integrity audits (`storage:audit` / `admin_observability` checks).
