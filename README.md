# RoxiFile Rust

**Your files. Your music. Your storage.**

RoxiFile is a self-hosted personal cloud drive and music platform, initially powered by Telegram storage. RoxiFile Rust is a complete architectural rewrite of the original Laravel PHP application using official Laravel for Rust. The goal is full feature parity with stronger type safety, bounded asynchronous execution, durable transfer recovery and lower resource overhead.

> Development status: discovery / foundation implementation. This is the existing Laravel Rust starter, not a feature-complete release. Features below are target scope, not claims of implementation.

## Target features

| Area | Planned capabilities |
| --- | --- |
| File manager | Virtual folders, upload/download, previews, bulk operations, copy/move, trash, restore, metadata and organization |
| Telegram storage | Personal/bot/shared/invite connections, session persistence, proxy routing and diagnostics, chat discovery |
| Transfer engine | Native TUS resumable uploads, simultaneous browser-to-server and server-to-Telegram streaming, bounded parallel/adaptive multipart transfers, durable part ledger, fencing, retries, recovery and destination verification |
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

## Health endpoints

- `GET /up`: native process liveness.
- `GET /api/ready`: PostgreSQL and both named Redis connections, checked concurrently with two-second timeouts. Returns HTTP 200 when ready and HTTP 503 otherwise. Only generic status is exposed. Compilation and dependency decision unit test passed; live service/outage validation requires isolated databases.

## Project tracking

- [Implementation roadmap](docs/ROADMAP.md) — phased work packages, granular checklists, dependencies, acceptance and release gates.
- [Feature parity register](docs/FEATURE-PARITY.md) — initial inventory of original requirements; detailed mapping and source audit are pending.
- [Architecture baseline](docs/ARCHITECTURE.md) — proposed domains, process roles and durability boundaries.
- [Laravel capability matrix](docs/LARAVEL-CAPABILITIES.md) — exact installed framework capabilities and risks.
- [Legacy source inventory](docs/LEGACY-SOURCE-INVENTORY.md) — static inventory, not yet full verified parity.
- [Complete rewrite specification](docs/REWRITE-PROMPT.md) — requirements and engineering principles.
- [Contributor and agent instructions](AGENTS.md) — repository rules and existing framework conventions.

## Git and safety rules

Work only in this repository on the existing branch and checkout. **Never create a new branch or Git worktree.** Treat the sibling `../roxifile` repository and its database as read-only. Preserve unrelated changes, do not commit secrets, do not push without explicit permission, and record actual evidence before marking tasks complete. Do not run heavy stress tests on resource-constrained gateway infrastructure.

## License

See [LICENSE.md](LICENSE.md) for the existing repository license text.
