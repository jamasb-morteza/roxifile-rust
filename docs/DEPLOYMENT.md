# Deployment, Operations & Backup Runbook

## 1. Reproducible Build (`ROXI-26A`)

- **Rust binary (locked dependencies):**
  ```bash
  cargo build --release --locked --bin roxifile-rust --features grammers-client
  ```
- **Frontend assets (Vite+):**
  ```bash
  npm ci && npm run build
  ```
- **Multi-stage container image:** [Dockerfile](../Dockerfile) compiles the Vite+ bundle (`public/build`), builds the release binary with `--locked` (`CARGO_FEATURES=grammers-client` by default), and installs into a non-root Debian Bookworm Slim image (`roxifile`, UID `10001`) with a `0700` spool directory at `/var/lib/roxifile/spool`.
- **Architecture check:** `bash scripts/check-domain-layout.sh`

## 2. Database & Runtime Configuration Contracts

- **Dedicated PostgreSQL identity:** Non-testing environments (`APP_ENV=local` or `APP_ENV=production`) enforce PostgreSQL role `roxifile_rust` and database name `roxi_storage` with `DB_CONNECTION=postgres` and `DB_TIME_PRECISION=6` (`src/config/database.rs`).
- **Environment template:** Copy [deploy/env/roxifile.prod.env.example](../deploy/env/roxifile.prod.env.example) to `.env.production` (Docker Compose) or `/etc/roxifile/roxifile.env` (`systemd`) with `chmod 0600`.
- **Generate `APP_KEY`:** Run `roxifile-rust key:generate --show` (never reuse test keys in production or commit secrets).
- **Spool permissions:** Ensure `ROXIFILE_SPOOL_PATH` exists on persistent local storage, is owned exclusively by the service user, and has mode `0700`.
- **`TrustHosts` and internal healthchecks:** When `APP_ENV=production`, Laravel Rust rejects requests whose `Host` header does not match `APP_URL` (`400 Bad Request`). Container healthchecks and probe scripts targeting loopback `127.0.0.1:8000` must supply `-H "Host: <app-url-host>"` (already configured in [Dockerfile](../Dockerfile), [docker-compose.prod.yml](../docker-compose.prod.yml), and [scripts/qa-release-ops.sh](../scripts/qa-release-ops.sh)).

## 3. Container Stack (`docker-compose.prod.yml`) & Reverse Proxy (`deploy/Caddyfile`)

```bash
docker compose -f docker-compose.prod.yml up -d --build
# Enable Telegram workers alongside web/scheduler/queue workers:
docker compose -f docker-compose.prod.yml --profile telegram up -d --build
```

- **`migrate` service:** One-shot container executing `migrate --force` before `app`, `scheduler`, and `worker` start.
- **Reverse Proxy ([deploy/Caddyfile](../deploy/Caddyfile)):**
  - Enforces automatic TLS, `Strict-Transport-Security`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: SAMEORIGIN`, and strict `Referrer-Policy`.
  - Disables response/request buffering (`flush_interval -1`) with extended timeouts (`read_timeout 300s`, `write_timeout 300s`) for TUS chunked uploads (`/tus*`), HTTP Range downloads/previews (`/files/*/download*`, `/files/*/preview*`), live Telegram streaming (`/telegram/documents/*/stream*`), Storage Mesh routes (`/api/v1/mesh/*`), and WebSocket paths (`/app*`).
  - Passes `X-Forwarded-Proto` and `X-Forwarded-For` to upstream; configure `ROXIFILE_TRUSTED_PROXY_IPS` with the proxy's IP so HTTPS scheme and secure cookies derive accurately.

## 4. Native Linux Supervision (`deploy/systemd/`, `ROXI-26C`)

Hardened systemd units are maintained under `deploy/systemd/`:

- `roxifile-web.service` — runs `migrate --force` in `ExecStartPre` then `serve --host 127.0.0.1 --port 8000`
- `roxifile-scheduler.service` — runs `schedule:work`
- `roxifile-worker.service` — runs `queue:work --queue roxifile-maintenance,default --concurrency 2`
- `roxifile-telegram-supervisor.service` — runs `telegram:supervise --confirm --workers 2 --width 4 --download`
- `roxifile-mesh-agent.service` — unprivileged LAN/QUIC P2P storage agent
- `roxifile-backup.service` + `roxifile-backup.timer` — daily `03:15` PostgreSQL backup with integrity verification

All worker/server units configure `KillSignal=SIGTERM`, `TimeoutStopSec=30s` (`45s` for Telegram supervisor), `Restart=on-failure`, `NoNewPrivileges=yes`, `ProtectSystem=strict`, `PrivateTmp=yes`, and strict `ReadWritePaths`. Active TUS parts and durable spool leases recover safely across restarts via PostgreSQL checkpoints (`upload_transfers`, `upload_transfer_parts`) and flock guards.

## 5. Broadcasting & Reverb Readiness (`ROXI-26D`)

- `src/routes/channels.rs` preserves Laravel Rust broadcasting channel registration, while Laravel Rust's upstream WebSocket server targets single-node/development workflows rather than multi-node HA WebSocket fan-out.
- **Production recommendation:** Set `BROADCAST_CONNECTION=log` unless operating a qualified, isolated reverse-proxied WebSocket endpoint. Transfer Manager UI and client workflows reconcile authoritative transfer progress and state transitions automatically via HTTP polling snapshots (`GET /transfers/status`). Do not deploy an unverified multi-node Reverb topology silently.

## 6. Automated Backup & Restore Drill (`ROXI-26E`)

- **Scheduled backup script ([scripts/backup-postgres.sh](../scripts/backup-postgres.sh)):**
  - Creates a `umask 077` atomic custom-format archive via `pg_dump --format=custom --no-owner --no-privileges`, validates structure with `pg_restore --list`, publishes a `.sha256` manifest, and prunes backups older than `ROXIFILE_BACKUP_RETENTION_DAYS` (default `14`).
  - Encrypt offsite archives before transferring off-host; never store database dumps or Telegram session keys in Git.
- **Isolated release-ops & restore verification drill ([scripts/qa-release-ops.sh](../scripts/qa-release-ops.sh)):**
  - Spins up disposable private PostgreSQL + Valkey instances in `/tmp` (never touches `roxi_storage` or legacy databases).
  - Verifies all 100 migrations (`migrate --force` / `migrate:status`), HTTP liveness/version/readiness (`/up`, `/api/version`, `/api/ready`), `TrustHosts` enforcement (`400` on untrusted `Host`), Valkey outage detection (`503` -> `200` recovery), graceful `SIGTERM` exit across `serve`/`schedule:work`/`queue:work`, real `pg_dump` -> `sha256sum -c` -> clean-cluster `pg_restore` -> `catalog:audit-storage` -> restored `/api/ready` `200`, plus `docker compose -f docker-compose.prod.yml config --quiet` and `systemd-analyze verify`.
