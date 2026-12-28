# Self-Hosting Guide

RoxiFile Rust can be self-hosted as a single compiled binary backed by PostgreSQL 16+, Redis/Valkey (cache/coordination only), and a private single-host spool directory.

## 1. Build Release Binary

```bash
npm ci
npm run build
cargo build --release --locked --bin roxifile-rust --features grammers-client
```

For environments that do not need MTProto Telegram runtime support, omit `--features grammers-client`.

## 2. Core Dependencies & Storage

- **PostgreSQL 16+** (with `pg_trgm`): owns all durable catalog, transfer, session, sharing, consent, and audit state.
- **Redis / Valkey** (TLS recommended): cache and queue coordination only; never the source of truth for file ownership or transfer completion.
- **Private Spool Directory** (e.g. `/var/lib/roxifile/spool`):
  - Owned by the dedicated service user (non-root) with mode `0700`.
  - Keep on a persistent filesystem (avoid ephemeral tmpfs for resumable uploads).
  - Run `roxifile-rust spool:audit-orphans` after migrations or recovery drills.

## 3. Environment Variables

Configure via a root-protected environment file (`0600`, never committed to Git):

- `APP_ENV=production`, `APP_DEBUG=false`, `APP_URL=https://files.example.com`
- `APP_KEY`: strong random 32-byte key (base64). **Back up securely** — rotating or losing `APP_KEY` invalidates server-side encrypted MTProto session snapshots (`telegram_sessions`) and signed cookies.
- `DATABASE_URL`: PostgreSQL connection string (`DB_CONNECTION=postgres`, `DB_TIME_PRECISION=6`).
- `REDIS_URL`: Redis/Valkey URL (enable TLS for remote hosts).
- `ROXIFILE_TRUSTED_PROXY_IPS`: comma-separated list of reverse proxy IP addresses allowed to set `X-Forwarded-Proto` / client IP headers. Leave empty if exposed directly.
- `ROXIFILE_LOCAL_STORAGE_ENABLED=false`: opt-in only after configuring and initializing a mounted volume with `.roxifile-volume.json`.
- `ROXIFILE_SPOOL_DIR`: absolute path to the private `0700` spool directory.

## 4. Database Migrations & Processes

```bash
/path/to/roxifile-rust migrate --force
/path/to/roxifile-rust spool:audit-orphans
```

Run supervised processes under your service manager (systemd / Supervisor / Docker):

- `web`: serves HTTP/Inertia/TUS endpoints behind a TLS reverse proxy (Caddy/Nginx).
- `worker`: runs queued jobs and transfer/outbox maintenance.
- `scheduler`: executes periodic maintenance and reconciliation tasks.
- `telegram-supervisor`: manages active MTProto sender leases (when `grammers-client` is enabled).

## 5. Backups & Verification

- Back up PostgreSQL regularly using [`scripts/backup-postgres.sh`](../scripts/backup-postgres.sh) alongside encrypted copies of your environment config (never store `APP_KEY` inside the database).
- Run [`scripts/qa-security-audit.sh`](../scripts/qa-security-audit.sh) against your staging deployment to verify `TrustHosts`, security headers, unauthenticated route gates, CSRF enforcement, and zero secret/debug leaks.
- Remember: `ROXIF001` Vault passwords and Recovery Kits (`roxifile-recovery-v1`) stay exclusively with users; even a self-host administrator cannot decrypt Protected files without them.
