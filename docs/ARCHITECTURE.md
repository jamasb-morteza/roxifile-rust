# RoxiFile Rust — architecture baseline

Status: implemented domain boundaries; final regression and release evidence tracked separately in ROADMAP.md. Use the existing Laravel Rust starter, not a new Axum app.

## Ownership and process roles

- HTTP: Laravel routing, auth, policy, validation, Inertia; thin handlers. Transfer ingress streams into a private spool with durable offsets.
- General queue and workflow roles: native Laravel orchestration for setup, finalization, recovery, cleanup and copies. Transfer worker: supervised, bounded Tokio tasks; no job per Telegram part without measured justification.
- PostgreSQL owns metadata, grant consumption, quotas, committed ingress offsets, generations, fencing, part acknowledgements and verified publication. Redis is ephemeral coordination/cache/queue; never a source of durable transfer truth. Spool bytes survive worker restarts until verified retirement.
- Telegram transport: Grammers candidate behind a narrow storage provider boundary, provider-specific locators opaque to file management. The single-host Telegram supervisor holds one verified sender per owner and connection. It shares this sender across bounded playback, browsing, sync, transfer, inbox and notification operations. Local clients submit authenticated domain requests over a private Unix socket. PostgreSQL fencing, the spool lock and proxy constraints remain authoritative. See [Telegram session coordination](TELEGRAM-SESSIONS.md#interactive-music-and-supervised-transfers).
- React/Inertia: compact file and music UI; browser-native Web Crypto, OPFS, IndexedDB and TUS client. Preserve framework-independent TypeScript where possible. Authenticated snapshots recover WebSocket progress after reconnect.

## Domain-first modular monolith (ROXI-REF)

Decision (2026-12-06): use a small domain-first modular monolith, not full DDD, Clean Architecture, microservices or separate crates. The installed Laravel Rust 0.1.6 structure guide explicitly permits grouping a larger feature into a declared module; attribute-discovered commands/jobs/listeners work in any declared module. Keep native framework conventions and existing bootstrap.

### Domain ownership

| Domain path under `src/domains/` | Owns | Existing source / persistence boundary |
| --- | --- | --- |
| `identity` | Users, authentication, account settings, sessions, password proof, OAuth, account-level administration membership | account/google handlers, User model and policy, recent-password mechanism; users, sessions, account_google_identities, account_administrators |
| `catalog` | File and directory identity, hierarchy, visibility, metadata, versions, favorites, trash, bulk edits, catalog copies | src/domains/catalog (http, actions, dto, existing core/bulk/properties/versions/purge/copy_workflow, File and Directory models); catalog tables and their revisions |
| `storage` | Durable storage objects, quota/admission, placement, provider deletion requests, reconciliation/audit, verified storage migration | src/domains/storage/actions/{quota,reconciliation,audit_history,migration,deletion,repair}, dto, models/storage_object.rs and workflows/verified_cutover.rs, storage-object/deletion/quota tables; provider-neutral contracts only when needed |
| `transfers` | Upload/download use cases, TUS, protected ingress, preview/read admission, spool/cache, durable ledger, retry, finalization and recovery, transfer scheduling/QoS | src/domains/transfers (ingress, download, status/history/retry actions, DTOs, HTTP handlers, services/engine and services/worker); actions/maintenance and jobs/maintenance (explicit legacy queue name); upload/tus/spool/download-cache/checkpoint tables |
| `telegram` | Telegram identity/auth challenges, encrypted session persistence, MTProto transport, publication/read/delete operations and provider-specific errors | src/domains/telegram (registry, session, runtime, orchestration, provider, publication, rpc, flood, remote_audit, deletion); telegram session/locator/publication evidence; Grammers runtime and transport |
| `networking` | Proxy definitions/assignment, routes and diagnostics/probe scheduling, transport failover policy | src/domains/networking/{actions,services}; thin console/proxy adapter; proxy registry/probe tables. Telegram owns safe reconnect of its sessions |
| `discovery` | Search queries, saved definitions, smart folders and tag taxonomy | `src/domains/discovery` (`actions/{search,tags}`, `dto/{search,tags}`, `http/handlers/{search,tags}`, `queries/search.sql`); `saved_file_searches`, `discovery_tags`, `discovery_tag_aliases`, `discovery_tag_assignments`; catalog remains authoritative for file metadata |
| `protection` | Device key identity (`ROXI-14E`), verified SPKI fingerprints, proof-of-possession, trust pinning/rotation/revocation | `src/domains/protection` (`actions/devices`, `dto/devices`, `http/handlers/devices`); `protection_devices`, `protection_trusted_recipients`; private/master keys and encryption remain strictly client-side (`ROXIF001`); protected ingress stays in `transfers` |
| `sharing` | Share links (`ROXI-15A`), file requests (`ROXI-15C`), personal library saves (`ROXI-15D`), encrypted grants (`ROXI-15E`), and workspaces (`ROXI-15B/F`) | `src/domains/sharing` (`actions/{links,requests,encrypted_grants,workspaces}`, `dto/*`, `http/handlers/*`); `sharing_*` tables; uses `catalog`, `storage::quota::admit`, and `protection` active device checks |
| `media` | Music discovery/library, track & playlist tags, playlists, collaboration and listening statistics (`ROXI-16`) | `src/domains/media` (`actions/{library,playlists}`, `dto/{library,playlists}`, `http/handlers/{library,playlists}`); `media_*` tables; generic Range streaming and playback QoS stay in `transfers` |

Account-wide roles/membership, API tokens and webhook subscriptions belong to `identity`; resource-specific authorization belongs to the resource's policy, and workspace/share/playlist grants belong to `sharing`/`media`. No separate authorization framework/package is introduced. Administration composes owning-domain use cases, not a second owner of their data. Notifications are native mail/events/notifications within the owning module until an independent lifecycle justifies a domain. Browser OPFS, IndexedDB/File System Access, WebCrypto (`ROXIF001`), PWA service worker, and Web Audio playback belong to frontend modules; the backend owns only its server contracts.

### Mandatory folder-first module structure

Owner decision (2026-12-06): group by responsibility even for a single implementation. Rust modules supply namespace and visibility; each category directory declares its modules using `mod.rs`. Domain roots contain declarations and explicit compatibility exports, not use-case implementation.

```text
src/
  domains/
    mod.rs
    catalog/
      mod.rs
      actions/
        mod.rs
        entries.rs
        listing.rs
        properties.rs
      dto/
        mod.rs
        listing.rs
      models/
        mod.rs
        directory.rs
        file.rs
      http/
        mod.rs
        handlers/
          mod.rs
          files.rs
    identity/
    storage/
    transfers/
    telegram/
    networking/
    discovery/
    protection/
    sharing/
    media/
  app.rs
  lib.rs
  routes/              # central route registration/composition
  http/handlers/       # application-wide handlers only
  http/middleware/     # app-wide middleware
  config/
  console/
  jobs/ workflows/    # stable registered-type export facades
  events/ listeners/   # retained named event/listener entry points
  testing.rs
```

Add the relevant category folder when the first real implementation exists: actions, dto, models, http/handlers, http/middleware, services, queries, jobs, workflows, events, listeners, policies, rules, notifications, mail and console/commands. Never use flat category modules or implementation files at a domain root, even for one file. Do not create empty folders, artificial wrapper actions or one-file-per-function boilerplate. Native model policies/factories may remain together in the model file as recommended by Laravel Rust; standalone ones belong in their own category. Keep migrations, seeders, tests and frontend entry points in existing locations. Retain compatibility exports where required and preserve persisted queue/workflow/event identities. Transfer engine ownership and supervised coordination are now in transfers/services/engine and services/worker; storage audit/cutover/repair/reclamation and domain workflow/job ownership completed in REF-09. Folder moves alone do not complete product use cases. CI and local `bash scripts/check-domain-layout.sh` enforce the structural convention.

### Canonical imports and enforced boundaries

REF-10 retires the temporary `src/support` namespace and cross-domain aliases for catalog quota/audit/migration and Telegram proxy/reclamation. All in-repository application and integration test callers now import the owning `crate::domains::<owner>` or `app::domains::<owner>` API. The root `models`, `jobs`, `workflows` and established domain public APIs remain intentional facades for framework integration and stable typed entry points. Private HTTP adapters and DTO implementation details retain restricted visibility. Local QA SQL and shared fixture reservation/verification moved into `telegram/actions/qa.rs`; the local environment/database/role guard and operator confirmation remain mandatory. No direct SQL/transaction in HTTP, CLI, job or workflow adapters, except the infrastructure readiness endpoint's literal `SELECT 1` dependency probe.

The CI guard validates domain/category directories, module roots, absence of empty categories, retired namespace imports and direct adapter SQL. This is a lightweight source-level guard, not a Rust AST or proof of authorization. CI runs both default and Grammers feature configurations with locked dependencies, formatting, Clippy, tests and frontend typecheck/lint/unit/build.

Reviewed dependency directions (explicit imports, not a complete type-call graph):

| Owner | Dependencies / rationale |
| --- | --- |
| Identity | Native auth and shared models; sanitized session/account inventory, suspension/audit logs, API tokens & webhook subscriptions |
| Catalog | Identity actor, delta sync feeds, and storage quota display |
| Discovery | Owner-scoped read queries over catalog, search, and tag taxonomy tables |
| Networking | Telegram session/error types for atomic assignment |
| Storage | Catalog actor/visibility/version evidence, identity quota actor, Telegram locator/audit evidence, transfer spool audit |
| Telegram | Catalog content classification, Networking routes, Storage quota admission, Transfers durable geometry and execution |
| Transfers | Catalog materialization and access, Storage reclamation, Networking failover, Telegram provider binding/RPC |
| Protection | Identity actor, catalog owner lock (`lock_owner`), SPKI fingerprint & proof-of-possession state (`protection_devices`, `protection_trusted_recipients`) |
| Sharing | Identity actor, catalog visibility/locks, storage quota admission (`save_shared_file_to_library`), protection active verified devices (`encrypted_grants`, encrypted workspaces) |
| Media | Identity actor, catalog file/storage checks (`register_storage_track`), discovery tags (`'track'`/`'playlist'`), protection active verified devices (`is_encrypted` playlists) |

The existing reciprocal integrations remain explicit: they are documented coupling at durable evidence and transaction boundaries, not independent crates or an acyclic dependency graph. Do not break atomic operations just to remove an edge. Future domains should use existing owner APIs and add no unnecessary reciprocal coupling.

### Durable entry-point compatibility

REF-09 uses `catalog/workflows/copy_catalog_file.rs`, `storage/workflows/verified_cutover.rs` and `transfers/jobs/maintenance.rs`. Root jobs/workflows are compatibility reexports. The installed Laravel Rust 0.1.6 resolves queued jobs by name (default module path) and workflows by their explicit name. Pin the existing `app::jobs::TransferMaintenance` before moving its type; queue name/options and serialized fields are unchanged. Keep `roxifile.catalog.copy.v1` / `roxifile.storage.verified-cutover.v1`, recorded step names, input/output types and all I/O inside steps. Preserve event/listener registration and named worker metrics tick in place. Scheduling composition remains central. Maintenance calls the domain action for expiry, ingress/worker recovery, cache pruning, verified retirement and storage reclamation in the existing fenced sequence; fallback only applies to this replay-safe maintenance. Storage owns durable audit/cutover/repair/reclamation, catalog owns logical copy, transfers owns cache/spool and Telegram owns destructive provider RPCs. Existing reciprocal dependencies and atomic evidence checks are retained, not split merely for import direction.

### Dependency and transaction rules

- HTTP/CLI/job/workflow adapters call the owning domain's actions; actions accept a trusted actor/capability plus normalized DTO or direct typed arguments for simple operations. They return typed results, not HTTP Response or Inertia Page. Native session/auth capability dependencies are allowed in identity; no fabricated verification proof.
- Use direct async snake_case functions, native Laravel validation/models/policies, and the existing concrete domain services. Prefer private internals and explicit module APIs over generic interfaces. Do not add pass-through actions for engine primitives or static page handlers. Existing useful functions can become actions without wrappers.
- Catalog owns file/folder metadata; storage owns durable bytes/objects/quota/placement; transfer owns ingress and execution state. Discovery and sharing read authorized catalog data and do not write catalog tables independently. Identity account overview may compose sanitized Telegram summaries. Telegram consumes networking route policy; networking never owns Telegram authentication state.
- REF-05 separates networking and Telegram ownership. Networking retains the existing shared Telegram SessionError type and atomic session proxy assignment SQL; Telegram consumes the owning networking domain directly. This preserves existing error downcasts and transaction boundaries. REF-10 migrated callers and removed the support::telegram alias and legacy proxy module reexports; no separate runtime or provider implementation is introduced. CLI prompts, confirmation and command attributes remain at adapters; storage settlement and audit ownership completed in REF-09; transfer worker coordination now belongs to transfers/services/worker.
- REF-08 moves the complete concrete transfer engine into transfers/services/engine (preserving the internal durable module privacy hierarchy) and supervised transfer coordination into transfers/services/worker. REF-10 removed the obsolete support::transfers path after migrating all callers; the owning transfer domain exports the same engine types. Command validation, operator confirmation, admission guard lifetime and shutdown setup stay at the console adapter. REF-09 moves workflows with explicit stable names and pins the legacy maintenance queue name before relocation; event/listener identities remain unchanged. Status/history/retry adapters call domain actions; public byte and ID strings, null fields and retry/fence evidence remain stable.
- The current implementation has real reciprocal integration: transfers finalization calls catalog materialization and Telegram binding; Telegram provider/runtime uses transfer IDs, QoS, spool and pipeline; quota admission now belongs to storage (REF-03), still called inside the existing provider binding transaction. These are migration boundaries, not evidence that clean dependency directions already exist. Preserve existing transactions, owner locks, lease/fencing, atomic verified materialization and publication receipts. Separate ownership in small steps and use explicit coordination at the use-case boundary; never split an atomic cross-domain commit or introduce asynchronous events solely to remove an import. Document necessary temporary/internal dependencies; do not invent a universal service interface.
- Keep HTTP protocol parsing/status/headers, streaming and CSRF at adapters. Do not load file bytes into DTOs; retain bounded streams and byte units. Protect credentials, current-password verification, OAuth subject/state, owner-scoped queries before pagination/counts, revision checks, idempotency, feature flags, and provider fail-closed behavior.
- Every move must preserve routes, CLI names, wire formats, DB schema, existing public test APIs (or narrowly scoped reexports), durable job/workflow identity and behavior. No feature redesign, new migrations or engine rewrites merely to satisfy folder structure.

See [ACTION-INVENTORY.md](ACTION-INVENTORY.md) and the staged ROXI-REF roadmap. Architecture planning does not itself complete any product feature or release gate.

## Transfer invariants

Bounded channels, buffers and per-account/global concurrency. Explicit state machines, cancellation propagation, stable part identities and generation-aware acknowledgements. Never acknowledge ingress beyond durable spool bytes. Never publish until complete ingress, current generation, destination verification and authorization checks pass. Separate committed ingress from confirmed remote parts; retries may replay uncertain operations but cannot authorize stale publication. Keep plaintext user keys outside server boundaries. Define concrete contracts and error taxonomy during phases 03–08, not before feasibility.

## Initial risks and decisions

1. Existing starter points to the same `roxifile` PostgreSQL database as PHP. No migrations or DB tests until isolated development/test databases are configured; test roles need separate ownership.
2. Local Redis 7.2.4 is not target Redis 8; existing logical databases are in use. Isolate Rust cache and queues before exercising them; prefer a dedicated instance for production.
3. Native Reverb 0.1.5 is a development server according to its installed docs. Production broadcasting choice is unresolved; retain compatible publisher interface.
4. Verify Grammers before adopting its session backend and MTProto operations. Preserve HTTP CONNECT as well as SOCKS5 where required by legacy behavior.
5. Static legacy inventory includes a dirty working tree. Source paths and original claims are not independently validated behavior; do not mark feature parity complete.

See [capability matrix](LARAVEL-CAPABILITIES.md), [source inventory](LEGACY-SOURCE-INVENTORY.md), [feature parity](FEATURE-PARITY.md) and [roadmap](ROADMAP.md).

ROXI-REF-02 (2026-12-06): Identity now owns User, UserPolicy and UserFactory in src/domains/identity/models/user.rs; crate::models reexports are intentionally retained. Password mutation/revocation/confirmation use native validated requests with current-password proof and authenticated actor matching. Native reset-page validation and protected confirmation status remain thin HTTP adapters. No new persistence or generic authorization layer. See ACTION-INVENTORY and ROADMAP for evidence.

ROXI-REF-03 (2026-12-06): catalog contains its real HTTP adapter, normalized listing DTOs and extracted read actions, existing atomic core/bulk/purge/copy logic and File/Directory models. The eight coupled child modules moved byte-for-byte; metadata/version and storage audit/cutover ownership reviews remain staged REF-04/09. Storage owns quota admission and usage; identity owns owner conversion. Old support::catalog, catalog::quota and models paths are compatibility reexports, not second implementations. All original listing/core/quota SQL and transaction boundaries retained. No schema or durable registration changes. 19/19 targeted catalog/quota/simulator/concurrency tests passed; see ROADMAP.
