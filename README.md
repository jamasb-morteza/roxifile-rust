# RoxiFile Rust

**Your files. Your music. Your storage.**

RoxiFile is a self-hosted personal cloud drive and music platform, initially powered by Telegram storage. RoxiFile Rust is a complete architectural rewrite of the original Laravel PHP application using official Laravel for Rust. The goal is full feature parity with stronger type safety, bounded asynchronous execution, durable transfer recovery and lower resource overhead.

> Development status: discovery / foundation implementation. This is the existing Laravel Rust starter, not a feature-complete release. Features below are target scope, not claims of implementation.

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
| Future platform | REST API, webhooks, PWA, desktop sync, multi-storage, private device mesh, AI organization and product extraction |

## Architecture and stack

- Official Laravel for Rust; native framework infrastructure first, idiomatic Rust and Tokio for bounded asynchronous transfer operations.
- PostgreSQL 18 is the target durable authoritative store; Redis 8 is for cache, queue and coordination, not durable transfer truth.
- Grammers is the preferred Telegram client candidate, subject to live feasibility and performance gates; no claim of validated replacement yet.
- React, Inertia.js, TypeScript, Tailwind CSS and shadcn/ui; English/Persian, RTL/LTR; browser-native encryption and offline storage.
- Modular monolith, provider-independent storage interfaces, independently supervised process roles when needed. Caddy, systemd or Docker Compose for deployment.
- No separate Authority authorization package. Use native Laravel policies and authorization-aware queries.

## Development

The existing starter currently declares Rust 1.99+ (edition 2024) and locks laravel-rust 0.1.5. Verify the installed framework's API and feature availability before implementation. Development PostgreSQL and Redis must be isolated from the original application. Never copy real session keys, credentials or user data.

Use the commands supported by the installed starter:

```bash
cargo fmt --check
cargo check
cargo clippy --all-targets
cargo test
npm run types:check
npm run check
npm run build
```

These are development checks, not a verified installation/deployment procedure. Application configuration and operational setup are Phase 01/26 deliverables.

## Local database isolation

Startup rejects PostgreSQL connections outside the dedicated Rust database/role contract. Local `roxi_storage` is provisioned and its three starter migrations and pg_trgm migration are applied. Integration tests use the separate `roxi_storage_test` base and Laravel Rust numbered copies. Run `cargo test --locked`; see [local setup](docs/LOCAL-DATABASE-SETUP.md). The original RoxiFile database is never a migration target.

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
