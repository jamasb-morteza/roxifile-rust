# RoxiFile Rust

**Your files. Your music. Your storage.**

RoxiFile is a self-hosted personal cloud drive and music platform, initially powered by Telegram storage. RoxiFile Rust is a complete architectural rewrite of the original Laravel PHP application using official Laravel for Rust. The goal is full feature parity with stronger type safety, bounded asynchronous execution, durable transfer recovery and lower resource overhead.

> Development status: local implementation and automated verification complete across all 10 domains (`identity`, `catalog`, `storage`, `transfers`, `telegram`, `networking`, `discovery`, `protection`, `sharing`, `media`) — backed by 68 migrations, 26 Rust test binaries, 88 frontend unit tests, and headless Chromium E2E checks. **Not yet cleared for production release:** live Telegram MTProto multi-account stress tests, Passkeys/2FA, live OAuth/SMTP, multi-browser Firefox/Safari QA, 200 MiB+ paired benchmarks, and independent security auditing remain open in [known limitations](docs/KNOWN-LIMITATIONS.md).

## Target features

| Area | Planned capabilities |
| --- | --- |
| File manager | Virtual folders, upload/download, previews, bulk operations, copy/move, trash, restore, metadata and organization |
| Telegram storage | Initial personal/bot registry, encrypted PostgreSQL Session backend and interactive local auth CLI; shared/invite, live QA and routing pending |
| Transfer engine | Native TUS 1.0 HTTP endpoints with session auth/CSRF, creation, HEAD/PATCH/DELETE, expiry, SHA-256 checksums and a durable single-host spool; bounded overlapping forwarding tested with a simulated provider; optional Grammers adapter and opt-in single-host automatic supervisor candidate; native maintenance queue, database-backed copy and verified storage cutover, fenced session heartbeat and explicit same-host kernel-lock crash recovery; automatic byte migration, deployment and live supervisor validation pending |
| Transfer manager | Dual progress and speeds, ETA, queues, pause/resume/cancel/retry, realtime updates |
| Search & organization | Tags, hierarchies, smart folders, saved searches, PostgreSQL fuzzy/full-text search, later semantic search |
| Offline | OPFS, IndexedDB, local filesystem driver, selective sync, offline music, recovery and account isolation |
| Security | Native Laravel policies, client-side encryption compatible with ROXIF001, device identity, quotas, audit and security gates |
| Sharing | Revocable links, workspaces, public upload requests, independent library copies, recipient-specific encrypted grants |
| Music & media | Telegram music discovery, streaming and seeking, playlists, collaboration, visualizer, offline playback and listening statistics |
| Administration | User, storage, proxy, worker and transfer monitoring, structured logs, health and resource budgets |
| Future platform | REST API, webhooks, PWA, desktop sync, multi-storage, RoxiFile Storage Mesh (remote device drives and mobile storage, Rust agents, Iroh/QUIC evaluation and relay fallback), AI organization and product extraction |

## Architecture and stack

- Official Laravel for Rust; native framework infrastructure first, idiomatic Rust and Tokio for bounded asynchronous transfer operations.
- PostgreSQL 18 is the target durable authoritative store; Redis 8 is for cache, queue and coordination, not durable transfer truth.
- Grammers is the preferred Telegram client candidate, subject to live feasibility and performance gates; no claim of validated replacement yet.
- React, Inertia.js, TypeScript, Tailwind CSS and shadcn/ui; English/Persian, RTL/LTR; browser-native encryption and offline storage.
- Modular monolith, provider-independent storage interfaces, independently supervised process roles when needed. Caddy, systemd or Docker Compose for deployment.
- No separate Authority authorization package. Use native Laravel policies and authorization-aware queries.

## Development

The application declares Rust 1.99+ (edition 2024) and locks `laravel-rust 0.1.6` (`Cargo.lock`). Verify the installed framework's API and feature availability before making framework changes. Development PostgreSQL and Redis must be isolated from the original application. Never copy real session keys, credentials or user data.

Use the commands supported by the repository:

```bash
bash scripts/check-domain-layout.sh
cargo fmt --check
cargo check
cargo clippy --all-targets
cargo test
npm run types:check
npm run check
npm run test:frontend
npm run build
npm run test:browser
```

See [testing guide](docs/TESTING.md) and [deployment runbook](docs/DEPLOYMENT.md) for scoped integration commands and operational prerequisites.

## Local database isolation

Startup rejects PostgreSQL connections outside the dedicated Rust database/role contract. Local `roxi_storage` and isolated test databases (`roxi_storage_test` plus Laravel Rust numbered test DBs) apply all 68 migrations under `database/migrations/`, including `pg_trgm` trigram indexes and domain constraints. Run `cargo test --locked`; see [local setup](docs/LOCAL-DATABASE-SETUP.md). The original RoxiFile database is never a migration target.

## Health endpoints

- `GET /up`: native process liveness.
- `GET /api/ready`: PostgreSQL and both named Redis connections, checked concurrently with two-second timeouts. Returns HTTP 200 when ready and HTTP 503 otherwise. Only generic status is exposed. Compilation and dependency decision unit test passed; PostgreSQL integration tests now pass against isolated numbered databases. Live Redis service/outage validation remains pending.

## Project tracking

- [Implementation roadmap](docs/ROADMAP.md) — phased work packages, granular checklists, dependencies, acceptance and release gates.
- [Feature parity register](docs/FEATURE-PARITY.md) — initial inventory of original requirements; detailed mapping and source audit are pending.
- [PostgreSQL database contract](docs/DATABASE-CONTRACT.md) — pool budgeting, UTC instants and timestamp precision.
- [Transfer engine](docs/TRANSFER-ENGINE.md) — typed upload plan, PostgreSQL checkpoints, independent ingress/worker fences, private persistent spool and Telegram pipeline boundaries.
- [TUS protocol](docs/TUS-PROTOCOL.md) — implemented native TUS 1.0 endpoints, headers, extensions, security and known limitations.
- [Telegram sessions](docs/TELEGRAM-SESSIONS.md) — pinned Grammers audit, encrypted PostgreSQL backend, exclusive ownership, local operator commands and remaining live gates.
- [Telegram provider](docs/TELEGRAM-PROVIDER.md) — TUS-to-session binding, account-specific worker, DC routing and live integration gates.
- [Performance baseline](docs/PERFORMANCE-BASELINE.md) — real Grammers ABBA and overlap evidence; guarded PHP diagnostic and comparison limitations.
- [Local Telegram simulator](docs/TELEGRAM-SIMULATOR.md) — loopback RPC tests, fixed-width benchmark and fault injection without internet.
- [File catalog](docs/FILE-CATALOG.md) — PostgreSQL files/folders, atomic materialization and owner-scoped metadata operations.
- [Crash recovery](docs/CRASH-RECOVERY.md) — isolated worker SIGKILL, PostgreSQL immediate restart and fenced checkpoint recovery.
- [Architecture baseline](docs/ARCHITECTURE.md) — proposed domains, process roles and durability boundaries.
- [Laravel capability matrix](docs/LARAVEL-CAPABILITIES.md) — exact installed framework capabilities and risks.
- [Legacy source inventory](docs/LEGACY-SOURCE-INVENTORY.md) — static inventory, not yet full verified parity.
- [Complete rewrite specification](docs/REWRITE-PROMPT.md) — requirements and engineering principles.
- [Contributor and agent instructions](AGENTS.md) — repository rules and existing framework conventions.

## Git and safety rules

Work only in this repository on the existing branch and checkout. **Never create a new branch or Git worktree.** Treat the sibling `../roxifile` repository and its database as read-only. Preserve unrelated changes, do not commit secrets, do not push without explicit permission, and record actual evidence before marking tasks complete. Do not run heavy stress tests on resource-constrained gateway infrastructure.

## License

See [LICENSE.md](LICENSE.md) for the existing repository license text.

- [Remote download cache](docs/REMOTE-DOWNLOAD.md) — durable verified rehydration, parallel reads, resume, HTTP ranges, cooperative cancellation and crash-reconcilable cache removal.
- [Transfer QoS](docs/QUALITY-OF-SERVICE.md) — weighted account dispatch, bulk pacing and reserved HTTP Range capacity.
- [Controlled proxy switching](docs/PROXY-SWITCHING.md) — private route-file reload and joined same-session reconnect candidate.
- [Destination verification](docs/DESTINATION-VERIFICATION.md) — immutable document checks, bounded reference refresh and full SHA-256 before completion.
- [Spool retirement](docs/SPOOL-RETIREMENT.md) — scheduled safe cleanup, explicit verified-source retirement and read-only orphan inventory.
- [Proxy management](docs/PROXY-MANAGEMENT.md) — encrypted registry, assigned routes and bounded local diagnostics.
- [Probe evidence](docs/PROBE-EVIDENCE.md) — durable admission, recovery and observed reachability.
- [Bulk operations](docs/BULK-OPERATIONS.md) — atomic mixed catalog operations and bounded directory copy.
- [Permanent deletion](docs/PERMANENT-DELETION.md) — trash-only catalog purge and last-reference provider-deletion intents.
- [File Manager interaction](docs/FILE-MANAGER-INTERACTION.md) — selection, folder picker, context menu, drag/drop, keyboard and local browser QA.
- [File properties](docs/FILE-PROPERTIES.md) — verified metadata, storage connection and revision-fenced custom fields.
- [File preview](docs/FILE-PREVIEW.md) — verified Range media, bounded inert text, cache preparation and sandboxed PDF candidate.
- [File versioning](docs/FILE-VERSIONING.md), [File recovery](docs/FILE-RECOVERY.md) & [Global trash](docs/GLOBAL-TRASH.md) — immutable snapshots, missing/corrupt source repair and owner trash restoration.
- [File manager E2E](docs/FILE-MANAGER-E2E.md) — browser interaction, upload/download/purge and quota assertions.
- [Storage quota](docs/STORAGE-QUOTA.md) & [Storage reconciliation](docs/STORAGE-RECONCILIATION.md) — durable admission, usage accounting and remote audit history.
- [Protected uploads](docs/PROTECTED-UPLOADS.md) & [Encryption](docs/ENCRYPTION.md) — `ROXIF001` wire spec, WebCrypto key vault, `MetadataEnvelope` v1 and server zero-knowledge boundaries.
- [Sharing boundary](docs/SHARING-BOUNDARY.md) — public/verified links, file requests, personal saves, workspaces and recipient encrypted grants.
- [Offline storage](docs/OFFLINE-STORAGE.md) — OPFS, IndexedDB, File System Access drivers, reconciliation, recovery manifests and selective sync.
- [Product UX](docs/PRODUCT-UX.md) & [UX audit](docs/UX-AUDIT.md) — unified shadcn rust-react design system, EN/FA RTL/LTR parity and accessibility smoke coverage.
- [Action inventory](docs/ACTION-INVENTORY.md) — folder-first domain ownership map across all 10 domains and 46 action modules.
- [Data model](docs/DATA-MODEL.md) — PostgreSQL domain schema summary and legacy migration compatibility strategy.
- [API reference](docs/API.md) — versioned `/api/v1/*` routes, scoped personal Bearer tokens, HMAC-SHA256 webhooks and PWA shell.
- [Security](docs/SECURITY.md) & [Threat model](docs/THREAT-MODEL.md) — implemented security boundaries and per-domain mitigations.
- [Observability](docs/OBSERVABILITY.md), [Testing](docs/TESTING.md) & [Deployment](docs/DEPLOYMENT.md) — health/audit endpoints, test commands and production target topology.
- [Known limitations](docs/KNOWN-LIMITATIONS.md) — explicit open live, cross-browser, performance benchmark and external audit release gates.
