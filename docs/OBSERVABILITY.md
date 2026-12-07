# Observability & Operations Telemetry

## Structured Logging (`tracing`)

- Security lifecycle events (registration, password resets, email verification, local admin bootstrap/promotion, administrator account updates, suspension changes) emit structured `tracing::info!` records containing non-sensitive actor/target IDs and event names (`No secret, token, or password fields logged`).

## Health & Readiness

- `GET /up` — process liveness probe (`src/app.rs`).
- `GET /api/ready` — dependency readiness check probing PostgreSQL `SELECT 1`, queue Redis `PING`, and cache Redis `PING` within a 2-second timeout (`src/http/handlers/readiness.rs`), returning `503 Service Unavailable` if any dependency fails.

## Administrative Telemetry (`GET /admin/overview`, `GET /admin/audit-logs`)

- Restricted exclusively to verified `account_administrators` (`403` otherwise; `401` when unauthenticated).
- Exposes live PostgreSQL ping latency (`database_latency_ms`), user/verified/admin/suspended counts, Telegram session counts by state, upload/download queue counts, verified storage byte totals, proxy probe failure counts (`24h`), pending/failed jobs, active/failed workflow runs, and the latest durable entries from `account_security_audit_logs`.

## Open Telemetry Work (`ROXI-19B`)

- OpenTelemetry distributed trace export (`ROXI-19B.07`), per-part/HTTP latency histograms (`ROXI-19B.08`–`.12`), cache hit ratios (`ROXI-19B.20`), and host CPU/RSS/disk telemetry (`ROXI-19B.21`–`.23`) remain open for production deployment instrumentation.
