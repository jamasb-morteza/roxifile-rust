# RoxiFile Rust — Complete Application Rewrite

## 1. Project Mission

Rewrite the entire existing RoxiFile application using the official Laravel Rust framework.

This is a complete architectural modernization, not a line-by-line PHP-to-Rust translation.

The new application must eventually provide full feature parity with the original RoxiFile application while improving:

- Performance.
- Memory efficiency.
- CPU efficiency.
- Asynchronous execution.
- Transfer throughput.
- Concurrency.
- Reliability.
- Fault tolerance.
- Security.
- Maintainability.
- Developer experience.
- Scalability.
- Deployment simplicity.
- Observability.

Preserve the product's identity, functionality, security guarantees, user experience, and valuable engineering knowledge accumulated during the development of the original application.

Take advantage of the native capabilities of both Laravel Rust and the Rust programming language.

---

## 2. Existing Environment

The following two directories exist alongside each other:

    Projects/
    ├── roxifile/
    └── roxifile-rust/

### Original application

`../roxifile`

The existing RoxiFile application is implemented using Laravel PHP, Inertia.js, Vue 3, TypeScript, PostgreSQL, Redis, MadelineProto, Reverb, and various browser-side technologies.

This repository contains:

- Existing application source code.
- Database migrations.
- Models and relationships.
- Domain services.
- Transfer engines.
- Telegram integration.
- Frontend components.
- Encryption protocols.
- Offline storage implementations.
- Automated tests.
- Live integration tests.
- Performance benchmarks.
- Security documentation.
- Architecture decisions.
- Roadmaps.
- Known limitations.
- Experimental and partially completed features.

Treat this repository as a read-only reference.

### New application

`./roxifile-rust`

This directory contains a fresh installation of the official Laravel Rust framework.

Use this existing installation as the foundation.

Do not replace it with a custom Axum project or another framework.

Do not reinstall the application unnecessarily.

Inspect the installed version, starter kit, configuration, Cargo dependencies, and available framework features before making architectural decisions.

All implementation work must take place inside `roxifile-rust`.

Do not modify the original `roxifile` repository.

Never create a new Git branch or Git worktree. Work on the existing branch and checkout only.

---

## 3. Fundamental Engineering Principles

### 3.1. Laravel Native First

At every implementation step, ask:

1. What does Laravel Rust already provide?
2. Can the requirement be implemented using Laravel's native infrastructure?
3. Can an existing Laravel abstraction be extended instead of replaced?
4. Is a third-party dependency actually necessary?
5. Does the proposed implementation follow official Laravel Rust conventions?
6. Will it remain maintainable as the framework evolves?

Prefer Laravel Rust's native capabilities whenever suitable:

- Authentication.
- Sessions.
- Authorization.
- Typed policies.
- Validation.
- Routing.
- HTTP handlers.
- Middleware.
- Models.
- Relationships.
- Query Builder.
- Database transactions.
- Migrations.
- Factories.
- Seeders.
- Service Container.
- Service Providers.
- Configuration.
- Queues.
- Workflows.
- Events.
- Broadcasting.
- Reverb.
- Notifications.
- Cache.
- Atomic Locks.
- Scheduler.
- Tasks.
- Ticks.
- Storage.
- Search.
- Encryption.
- Hashing.
- Mail.
- Rate Limiting.
- Console commands.
- Testing.
- Logging.
- Tracing.
- Observability.

Verify the actual availability and maturity of these capabilities against the installed framework version.

Do not assume that Laravel PHP APIs exist unchanged in Laravel Rust.

Do not invent Laravel Rust methods, macros, features, types, configuration options, or commands.

If Laravel Rust lacks a required capability:

1. Inspect the official documentation.
2. Inspect the framework source code.
3. Identify existing extension points.
4. Implement the smallest necessary adapter.
5. Keep the workaround isolated.
6. Document the limitation.
7. Consider whether the missing functionality could become an upstream contribution.

### 3.2. Rust Native First

The new application must be idiomatic Rust.

Do not reproduce PHP architecture mechanically.

At every implementation step, evaluate what Rust provides that can improve correctness, safety, and performance.

Prefer:

- Strongly typed domain models.
- Newtype patterns.
- Traits.
- Associated types.
- Generics.
- Enums.
- Exhaustive pattern matching.
- Ownership and borrowing.
- Immutable data structures where appropriate.
- Explicit error types.
- Result and Option.
- Typestate where useful.
- Compile-time validation.
- Async/await.
- Tokio tasks.
- Bounded channels.
- Semaphores.
- Cancellation tokens.
- Structured concurrency.
- Efficient byte buffers.
- Streaming interfaces.
- Explicit resource lifecycles.
- RAII and safe cleanup.
- Zero-copy operations where practical.
- Feature-gated dependencies.
- Composition over unnecessary abstraction.

Avoid:

- PHP-style service abstractions that add no value in Rust.
- Unnecessary dynamic dispatch.
- Global mutable application state.
- Unbounded concurrency.
- Unbounded queues.
- Excessive cloning.
- Excessive memory allocation.
- Blocking asynchronous executor threads.
- Panic-based application error handling.
- Unsafe Rust without a compelling, documented reason.
- Stringly typed domain logic.
- Premature optimization.
- Premature microservices.

### 3.3. Preserve Behavior, Improve Architecture

The old application defines the required behavior, but it does not dictate the new implementation architecture.

For every original feature:

- Understand its purpose.
- Understand its current behavior.
- Inspect its tests.
- Identify its known problems.
- Identify its security requirements.
- Determine whether Laravel Rust can simplify its implementation.
- Determine whether Rust can improve its implementation.
- Preserve relevant compatibility.
- Implement the feature using the best native architecture.

Do not blindly copy old architectural workarounds.

In particular, do not reproduce MadelineProto-specific IPC problems if a native Rust Telegram client makes those workarounds unnecessary.

---

## 4. Selected Technology Stack

### Backend

- Official Laravel Rust framework.
- Native Axum HTTP infrastructure.
- Native Tokio asynchronous runtime.
- Native Laravel Models and Query Builder.
- Native Laravel dependency injection.
- Native Laravel authentication.
- Native Laravel Policies.
- Native Laravel Queues.
- Native Laravel Workflows.
- Native Laravel Reverb and Broadcasting where suitable.
- Native Laravel Events.
- Native Laravel Cache and Atomic Locks.
- Native Laravel Scheduler and Ticks.
- Native Laravel Storage.
- Native Laravel Search.
- Native Laravel Notifications.
- Native Laravel testing infrastructure.

Do not implement or introduce a separate Authority authorization package.

Use native Laravel Rust authorization policies combined with application-specific domain services and authorization-aware database queries.

### Database

- PostgreSQL 18.
- Native Laravel Rust database integration.
- SQLx through Laravel's database infrastructure.
- Native connection pooling.
- JSONB.
- pg_trgm.
- PostgreSQL full-text search.
- pgvector for semantic search when that feature is implemented.
- PostgreSQL transactions.
- PostgreSQL row-level locking.
- PostgreSQL advisory locks where justified.
- Composite and partial indexes.

PostgreSQL must be the authoritative source of durable application state.

Do not introduce MariaDB, MySQL, MongoDB, or another primary database.

### Cache and coordination

- Redis 8.
- Native Laravel Cache.
- Native Laravel Atomic Locks.
- Native Laravel queue integration.
- Versioned cache keys.
- Bounded process-local caching where necessary.

Redis must not become the authoritative source of durable transfer state, encryption grants, file metadata, quotas, or confirmed Telegram upload parts.

### Telegram

- Grammers.
- grammers-client.
- grammers-session.
- grammers-mtproto when direct protocol-level integration is justified.
- grammers-mtsender where necessary.
- grammers-tl-types for raw Telegram API operations.
- Native Tokio concurrency.

Use Grammers as the preferred candidate for replacing MadelineProto, subject to mandatory feasibility, reliability, and performance testing.

Do not assume feature parity before validating it.

If a critical Telegram capability is unavailable, investigate:

- Lower-level Grammers APIs.
- Safe adapters.
- Upstream contributions.
- Alternative Rust Telegram client libraries.
- TDLib bindings as a fallback candidate.

Do not silently remove features because Grammers does not expose a convenient high-level method.

Telemt may be evaluated as optional MTProxy infrastructure.

Telemt is not a replacement for a Telegram client library.

### Frontend

- React.
- TypeScript with strict mode.
- Official Laravel Rust React starter conventions.
- Inertia.js.
- Tailwind CSS.
- shadcn/ui.
- Lucide icons.
- Zustand.
- TanStack Table.
- TanStack Virtual.
- TanStack Query when independent API server-state management is justified.
- dnd kit.
- React Hook Form for complex forms where appropriate.
- Zod for client-side schema validation where appropriate.
- Native Inertia form handling for ordinary Laravel forms.
- Laravel Echo.
- Native browser APIs.

Use versions compatible with the installed Laravel Rust starter kit.

Prefer existing starter dependencies over unnecessary dependency upgrades.

Do not introduce Next.js or a separate frontend application server.

### Browser infrastructure

- tus-js-client.
- OPFS.
- IndexedDB.
- File System Access API where supported.
- Web Crypto API.
- Web Workers.
- Web Locks API.
- BroadcastChannel where appropriate.
- HTMLAudioElement.
- HTMLVideoElement.
- Web Audio API.
- Streams API.
- AbortController.
- Service Workers where appropriate.

### Testing

- Native Laravel Rust tests.
- Rust unit tests.
- PostgreSQL integration tests.
- Redis integration tests.
- Property-based testing with proptest where useful.
- Compile-fail testing with trybuild where useful.
- Criterion benchmarks where useful.
- Vitest.
- React Testing Library.
- Playwright.
- Chromium and Firefox browser testing.
- Safari compatibility testing where relevant.
- Isolated live Telegram integration tests.

### Deployment

- Linux.
- Native compiled Rust application binaries.
- Caddy.
- systemd or Docker Compose.
- PostgreSQL.
- Redis.
- Persistent storage volumes.
- Native Laravel process roles.
- OpenTelemetry and structured tracing where supported.

Avoid Kubernetes, Kafka, RabbitMQ, NATS, Temporal, and gRPC unless a demonstrated requirement justifies their introduction.

---

## 5. Mandatory Discovery and Original Application Audit

Before substantial implementation, thoroughly audit `../roxifile`.

Do not rely only on the README.

Inspect:

- README.md.
- docs/ROADMAP.md.
- All architecture documentation.
- All security documentation.
- All transfer-engine documentation.
- All encryption documentation.
- All offline-storage documentation.
- Existing migrations.
- Models.
- Relationships.
- Routes.
- Controllers.
- Middleware.
- Policies.
- Services.
- Jobs.
- Events.
- Listeners.
- Notifications.
- Console commands.
- Configuration files.
- Environment variable definitions.
- Frontend pages.
- Vue components.
- TypeScript modules.
- Web Workers.
- Browser storage implementations.
- PHP tests.
- Frontend tests.
- Live integration tests.
- Benchmark scripts.
- Relevant Git history.

Never copy real credentials, Telegram sessions, user data, encryption secrets, or private environment values into source code or documentation.

Identify:

- Fully implemented features.
- Partially implemented features.
- Experimental features.
- Disabled feature flags.
- Planned features.
- Known bugs.
- Technical debt.
- Security limitations.
- Existing release gates.
- Performance bottlenecks.
- Behavioral compatibility requirements.

### Feature parity matrix

Create:

`docs/FEATURE-PARITY.md`

The matrix must include:

| Feature ID | Original feature | Original status | Source references | Rust implementation | Tests | Migration compatibility | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |

Every original feature must be accounted for.

No existing feature may be silently omitted.

A planned feature from the old roadmap must remain identified as planned until implemented and tested.

An experimental feature must not automatically become production-enabled in the new application.

### Laravel capability matrix

Create:

`docs/LARAVEL-CAPABILITIES.md`

Include:

| Requirement | Native Laravel capability | Rust capability | Selected implementation | Verified API | Limitations |
| --- | --- | --- | --- | --- | --- |

Maintain this document throughout development.

---

## 6. Required Project Documentation

Create and maintain:

- `README.md`
- `AGENTS.md`
- `docs/ROADMAP.md`
- `docs/FEATURE-PARITY.md`
- `docs/ARCHITECTURE.md`
- `docs/LARAVEL-CAPABILITIES.md`
- `docs/STACK.md`
- `docs/DATA-MODEL.md`
- `docs/TELEGRAM-ENGINE.md`
- `docs/SESSION-MANAGEMENT.md`
- `docs/TRANSFER-ENGINE.md`
- `docs/TUS-PROTOCOL.md`
- `docs/TRANSFER-RECOVERY.md`
- `docs/CONCURRENCY.md`
- `docs/CACHING.md`
- `docs/ENCRYPTION.md`
- `docs/THREAT-MODEL.md`
- `docs/SECURITY.md`
- `docs/OFFLINE-STORAGE.md`
- `docs/FRONTEND-ARCHITECTURE.md`
- `docs/API.md`
- `docs/DEPLOYMENT.md`
- `docs/OBSERVABILITY.md`
- `docs/TESTING.md`
- `docs/BENCHMARKS.md`
- `docs/MIGRATION.md`
- `docs/KNOWN-LIMITATIONS.md`
- `docs/adr/`

Use stable roadmap identifiers.

Track implementation completion separately from release validation.

Record benchmark results, test evidence, architectural decisions, and known limitations.

Do not mark features complete merely because files, structs, or scaffolding exist.

---

## 7. Target Architecture

Implement a modular monolith.

The application should remain one coherent Laravel Rust application with independently supervised process roles when needed.

Do not build separate microservices for ordinary domain modules.

Target architecture:

    Browser / PWA
        │
        ├── React + Inertia
        ├── Transfer Manager
        ├── Offline Storage
        ├── Web Crypto
        └── Media Player
        │
        ▼
    Caddy
        │
        ▼
    Laravel Rust Application
        │
        ├── Authentication
        ├── Policies
        ├── Models
        ├── Queries
        ├── Queues
        ├── Workflows
        ├── Reverb / Broadcasting
        ├── Cache / Locks
        ├── Scheduler / Ticks
        └── Domain Services
                │
                ├── File Management
                ├── Storage Management
                ├── Telegram Integration
                ├── Transfer Engine
                ├── Encryption Metadata
                ├── Sharing
                ├── Workspaces
                ├── Music
                └── Search
                        │
                        ▼
                Storage Provider Interface
                        │
                        ├── Telegram
                        ├── Local
                        ├── S3-compatible
                        └── Future Providers

PostgreSQL, Redis, and persistent spool volumes support the application.

### Process roles

Investigate native Laravel Rust process capabilities for:

- HTTP server.
- General queue worker.
- Transfer worker.
- Workflow worker.
- Scheduler.
- Real-time broadcasting server.
- Maintenance operations.

Prefer a single compiled application binary capable of supporting the required process roles where the framework allows this.

Process separation should provide failure isolation without requiring a network service for every module.

In-process memory must not be assumed to be shared between different process roles.

Do not introduce custom IPC unless a demonstrated requirement makes it necessary.

---

## 8. Repository Structure

Respect the actual directory conventions generated by Laravel Rust.

Do not reorganize the entire framework starter unnecessarily.

A possible domain-oriented extension is:

    roxifile-rust/
    ├── Cargo.toml
    ├── Cargo.lock
    ├── src/
    │   ├── config/
    │   ├── console/
    │   ├── models/
    │   ├── policies/
    │   ├── providers/
    │   ├── events/
    │   ├── jobs/
    │   ├── workflows/
    │   ├── http/
    │   └── services/
    │       ├── files/
    │       ├── folders/
    │       ├── storage/
    │       ├── telegram/
    │       ├── transfers/
    │       ├── sharing/
    │       ├── workspaces/
    │       ├── encryption/
    │       ├── music/
    │       ├── search/
    │       └── monitoring/
    ├── crates/
    │   ├── roxi-storage/
    │   ├── roxi-telegram/
    │   ├── roxi-transfer/
    │   └── roxi-tus/
    ├── resources/
    ├── database/
    ├── storage/
    ├── tests/
    ├── benchmarks/
    ├── deployment/
    └── docs/

This structure is illustrative.

Verify actual framework conventions before implementing it.

Extract reusable crates only when justified by clear domain boundaries.

### roxi-storage

- Storage provider contracts.
- Storage capabilities.
- File locators.
- Streaming abstractions.
- Provider errors.
- Provider-independent metadata.

### roxi-telegram

- Grammers integration.
- Telegram authentication.
- Session management.
- Telegram API operations.
- DC routing.
- Proxy configuration.
- File transport.
- Chat and media discovery.
- Telegram-specific errors.

### roxi-transfer

- Transfer state machines.
- Multipart transfer planning.
- Streaming.
- Backpressure.
- Bounded concurrency.
- Retry classification.
- Cancellation.
- Recovery.
- Integrity verification.
- Transfer monitoring.

### roxi-tus

- TUS protocol semantics.
- Offset handling.
- Request validation.
- Upload lifecycle.
- Protocol response generation.
- Checksum handling.

Keep application-specific authorization, quotas, business rules, and persistence integration in the Laravel application or appropriate adapters.

Do not prematurely publish these crates.

They should eventually be reusable by RoxiMedia, RoxiGallery, and RoxiChat.

---

# IMPLEMENTATION ROADMAP


## Phase 0 — Discovery, Planning and Architectural Validation

Priority: P0.

### ROXI-00A — Repository inspection

- Inspect both repositories.
- Confirm the original application is accessible.
- Inspect the fresh Laravel Rust installation.
- Verify current Git branch and working-tree status.
- Identify installed Rust toolchain.
- Identify framework version and features.
- Inspect available native Laravel components.

### ROXI-00B — Full feature inventory

- Build the feature parity matrix.
- Inventory every route.
- Inventory every database table.
- Inventory every background job.
- Inventory every console command.
- Inventory every application permission.
- Inventory frontend pages and major components.
- Inventory all existing tests.
- Inventory active and planned roadmap features.

### ROXI-00C — Architecture

- Define module boundaries.
- Define process roles.
- Define data ownership.
- Define storage provider contracts.
- Define error-handling conventions.
- Define concurrency and cancellation conventions.
- Define security boundaries.

### ROXI-00D — Technical feasibility

Validate:

- Laravel Rust + PostgreSQL.
- Laravel Rust + Redis.
- Native queues.
- Native workflows.
- Native authorization.
- Native caching.
- Native broadcasting.
- React + Inertia.
- Grammers integration.
- HTTP request streaming.
- HTTP response streaming.
- TUS feasibility.

### Acceptance criteria

- Architecture documentation exists.
- Feature parity matrix is comprehensive.
- Critical framework APIs are verified.
- Major risks are identified.
- Original repository remains unchanged.

---

## Phase 1 — Laravel Rust Application Foundation

Priority: P0.

### ROXI-01A — Framework setup

- Configure the existing Laravel Rust installation.
- Preserve native starter conventions.
- Enable required Cargo features.
- Configure development and production environments.
- Establish consistent error handling.
- Configure logging and tracing.
- Configure application health checks.

### ROXI-01B — PostgreSQL

- Configure PostgreSQL connection.
- Configure connection pooling.
- Create a dedicated development database.
- Use isolated test databases.
- Configure migrations.
- Enable required PostgreSQL extensions.
- Establish UTC timestamp conventions.
- Establish file-size and byte-offset conventions using appropriate integer types.

Do not connect destructive migrations to the original production or development database.

### ROXI-01C — Redis

- Configure cache.
- Configure queues.
- Configure distributed atomic locks.
- Configure cache namespaces.
- Configure environment isolation.
- Verify Redis failure behavior.

### ROXI-01D — Frontend

- Establish React + Inertia.
- Configure TypeScript strict mode.
- Configure Tailwind.
- Configure shadcn/ui.
- Configure Lucide icons.
- Establish Zustand stores where required.
- Configure frontend testing.
- Configure production asset builds.

### ROXI-01E — Native Laravel infrastructure

Validate:

- Service providers.
- Dependency injection.
- Models.
- Policies.
- Events.
- Queues.
- Workflows.
- Scheduler.
- Cache.
- Atomic locks.
- Reverb.
- Notifications.
- Mail.

### Acceptance criteria

- Application boots successfully.
- PostgreSQL and Redis integration works.
- Database migrations pass.
- React frontend builds.
- A native queue job executes.
- A native workflow executes and resumes correctly.
- Basic broadcasting works.
- Automated foundation tests pass.

---

## Phase 2 — Authentication, Identity and Application Security

Priority: P0.

Implement full parity with the original identity system.

### ROXI-02A — Authentication

- Registration.
- Login.
- Logout.
- Password reset.
- Remember-me behavior.
- Session management.
- Email verification.
- Password confirmation.
- Google social login.
- User profiles.
- Account settings.
- Account suspension where applicable.

### ROXI-02B — Authorization

Use native Laravel Rust policies.

Implement:

- Administrator permissions.
- Ordinary user permissions.
- Resource ownership.
- Storage connection ownership.
- File permissions.
- Folder permissions.
- Workspace permissions.
- Playlist permissions.
- Sharing permissions.
- Public grant permissions.
- Scoped administrative actions.

Use reusable authorization-aware queries to prevent unauthorized rows from appearing in listings.

Apply authorization before pagination, counts, search, exports, or other resource disclosure.

Do not introduce an external authorization framework or the Authority package.

### ROXI-02C — Account security

- CSRF protection.
- Rate limiting.
- Session security.
- Secure cookies.
- Session revocation.
- Sensitive-operation password confirmation.
- Secure redirects.
- Input validation.
- Administrative audit logging.
- Secure SMTP configuration and verification where supported.

### Acceptance criteria

- Authentication flow passes browser tests.
- Cross-user resource access is denied.
- Native policies protect all sensitive endpoints.
- Unauthorized records cannot appear in query results.
- Existing identity features are mapped and tested.

---

## Phase 3 — Native Rust Telegram Engine

Priority: P0. Critical feasibility gate.

This phase must establish whether Grammers can safely replace MadelineProto before implementing the full transfer architecture.

### ROXI-03A — Grammers audit

Inspect:

- Current library source.
- Supported Telegram API layer.
- Authentication.
- Session persistence.
- Async behavior.
- Connection management.
- Supported transport modes.
- SOCKS5 support.
- Data center routing.
- Upload and download APIs.
- Raw Telegram methods.
- Error handling.
- Flood-wait behavior.
- Parallel request behavior.
- Library maturity and compatibility.

Pin and document the evaluated dependency versions.

### ROXI-03B — Telegram authentication

Implement:

- Phone number login.
- OTP submission.
- Telegram two-factor authentication.
- Authorization status.
- Session restoration.
- Session logout.
- Bot authentication.
- Existing QR authentication if supported by the original application.
- Multiple Telegram accounts.

### ROXI-03C — Connection types

Preserve support for the original connection models:

- Personal Telegram connections.
- Bot connections.
- Shared Roxi storage connections.
- Invite-based storage connections.
- Multiple storage connections.
- Connection-specific quotas and limits.

### ROXI-03D — Session management

Implement:

- Persistent session storage.
- Encrypted session secrets where required.
- Session ownership.
- Session registry.
- Session lifecycle management.
- Controlled startup.
- Controlled shutdown.
- Automatic reconnect.
- Session invalidation.
- Session recovery.
- Session isolation between users.
- Prevention of concurrent unauthorized session ownership.

Investigate the most suitable Grammers session backend.

Do not assume local SQLite session files are suitable as the sole authoritative solution for the target deployment.

A PostgreSQL-backed session adapter may be implemented if supported by verified Grammers extension points and justified by testing.

If local session persistence is selected, define durable storage, locking, backup, permissions, and recovery contracts.

### ROXI-03E — Telegram networking

Implement:

- SOCKS5 proxies.
- Proxy authentication.
- Connection-specific proxy selection.
- Proxy health monitoring.
- Direct connection only when explicitly permitted.
- Data center routing.
- Authorized DC persistence.
- Media DC handling.
- Telegram migration error handling.
- Controlled reconnect.
- Network timeout classification.

Do not hardcode a Telegram DC in application logic.

Respect configured connection routing while handling legitimate Telegram DC migration requirements.

Preserve fail-closed behavior when a required proxy is unavailable.

Do not silently fall back to direct connections.

### ROXI-03F — Telegram operations

Implement and verify:

- Chat discovery.
- Channel discovery.
- User discovery where needed.
- Dialog pagination.
- Message retrieval.
- Message history.
- File discovery.
- Document upload.
- Document download.
- Media metadata.
- Message deletion.
- File reference refresh.
- Telegram error classification.
- Flood-wait handling.

### ROXI-03G — Session compatibility

Investigate migration from existing MadelineProto sessions.

Do not assume session formats are interchangeable.

Determine:

- Whether authorized session migration is technically possible.
- Whether cryptographic authorization keys can be safely imported.
- Whether reauthentication is necessary.
- Whether Telegram account identity and existing file references remain usable.

Never expose actual authorization keys in logs or test output.

### ROXI-03H — Telegram live feasibility tests

Use dedicated, explicitly authorized test connections.

Test:

- Small file upload/download.
- Large file upload/download.
- SHA-256 integrity.
- Parallel operations.
- Multiple accounts.
- Proxy failures.
- Connection recovery.
- DC routing.
- Worker termination.
- Session restart.
- Simultaneous media streaming and upload.

Do not use the owner's ordinary Telegram account for destructive or stress tests.

### Acceptance criteria

- Grammers authentication works.
- Persistent sessions survive restart.
- All required connection types have a verified implementation path.
- File upload and download preserve integrity.
- Concurrent Telegram operations work.
- Proxy isolation is preserved.
- Critical unsupported features are documented.
- Live test evidence exists.

Do not claim MadelineProto replacement is complete until this gate passes.

---

## Phase 4 — Storage Provider Architecture

Priority: P0.

Implement a provider-independent storage architecture.

Telegram must remain the initial primary provider, but it must no longer dictate the architecture of every file operation.

### ROXI-04A — Storage contracts

Define typed storage interfaces for:

- Upload.
- Download.
- Streaming.
- Metadata retrieval.
- Existence checks.
- Deletion.
- Copy.
- Move where supported.
- Verification.
- Capability discovery.
- Quota discovery where supported.

Use streaming interfaces rather than requiring complete files in memory.

### ROXI-04B — Provider capabilities

Providers should explicitly declare supported capabilities.

For example:

- Random access.
- Range reads.
- Multipart uploads.
- Resumable uploads.
- Server-side copy.
- Native folders.
- Native metadata.
- Remote deletion.
- Maximum object size.
- Integrity verification.

Do not pretend every provider has identical semantics.

### ROXI-04C — Telegram provider

Integrate Grammers through the storage provider contract.

Keep Telegram-specific message identifiers, file references, DC information, and locator metadata isolated from ordinary file management logic.

### ROXI-04D — Local and S3 storage

Use native Laravel Storage where suitable.

Support:

- Local filesystem storage.
- Persistent application volumes.
- S3-compatible storage.
- Future MinIO compatibility.

Retain a unified application storage-provider interface.

### ROXI-04E — Future providers

Create documented extension points for:

- WebDAV.
- SFTP.
- Remote devices.
- RoxiFile Mesh.
- Additional cloud storage.

Do not implement speculative providers before core Telegram storage is stable.

---

## Phase 5 — Advanced Transfer Engine

Priority: P0. Core application infrastructure.

Reimplement the original transfer engine with native Rust concurrency and Laravel-native orchestration.

Preserve all proven requirements from the original FILE-10, D-series, E-series, F-series, and G-series roadmap.

### ROXI-05A — Transfer domain

Define strongly typed:

- Transfer identifiers.
- Transfer generations.
- Transfer direction.
- Transfer state.
- Byte offsets.
- Part identifiers.
- Checksums.
- Retry classifications.
- Cancellation state.
- Transfer ownership.
- Storage destinations.
- Session ownership.

Use explicit state machines and exhaustive matching.

Prevent invalid transfer state transitions.

### ROXI-05B — Durable transfer state

Store authoritative state in PostgreSQL.

Track:

- Total expected bytes.
- Committed ingress bytes.
- Telegram-confirmed bytes.
- Confirmed multipart ranges.
- Transfer generation.
- File identifier.
- Part checksums.
- Ownership leases.
- Fencing tokens.
- Retry state.
- Cancellation state.
- Finalization state.
- Destination verification.
- Spool lifecycle.

Use Redis only for caching, wake-ups, and coordination.

### ROXI-05C — Native asynchronous pipeline

Use Tokio and appropriate streaming abstractions.

Required capabilities:

- Bounded memory.
- Bounded channels.
- Bounded task concurrency.
- Async file reads and writes.
- Streaming byte processing.
- Backpressure.
- Cancellation propagation.
- Controlled shutdown.
- Resource cleanup.
- Fair scheduling.

Never load a multi-gigabyte file entirely into RAM.

### ROXI-05D — Native Laravel orchestration

Investigate and use:

- Laravel Queues.
- Laravel Workflows.
- Laravel Atomic Locks.
- Laravel Events.
- Laravel Ticks.
- Laravel Scheduler.

Use durable workflows for suitable logical operations, such as:

- Transfer initialization.
- Transfer completion.
- Destination verification.
- Recovery orchestration.
- File copying.
- Storage migration.
- Cleanup.

Do not create a separate queue job or durable workflow step for every small Telegram part unless benchmarks justify it.

Keep high-frequency data transfer inside an efficient bounded asynchronous engine.

Persist the required checkpoints independently.

### ROXI-05E — Ownership and fencing

Implement:

- Session ownership.
- Transfer ownership.
- Renewable leases.
- Fencing generations.
- Worker heartbeats.
- Stale ownership detection.
- Controlled ownership handoff.
- Graceful shutdown.
- Crash recovery.

Use native Laravel Atomic Locks where suitable.

Do not assume an expired distributed lock proves that an old worker or remote Telegram request has stopped.

Use durable fencing for critical state changes.

Prevent stale workers from publishing files or modifying current transfer state.

### ROXI-05F — Retry and failure handling

Classify:

- Network interruptions.
- Proxy failures.
- Temporary Telegram failures.
- Flood waits.
- Authentication failures.
- Invalid sessions.
- Invalid file references.
- DC migrations.
- Expired multipart data.
- Disk failures.
- Database failures.
- Redis failures.
- Cancellation.

Implement:

- Bounded retry budgets.
- Exponential backoff.
- Jitter.
- Flood-wait-aware scheduling.
- Retry countdowns.
- Controlled reconnect.
- Safe manual retry.
- Durable recovery.

Avoid uncontrolled retry loops.

---

## Phase 6 — Native TUS Resumable Upload

Priority: P0.

Implement TUS inside the Laravel Rust application.

Do not introduce a separate tusd service unless native integration proves unsuitable.

Use native Laravel routing, middleware, authentication, validation, and streaming facilities.

### ROXI-06A — TUS protocol

Support required TUS 1.0 operations:

- OPTIONS.
- POST.
- HEAD.
- PATCH.
- DELETE.

Implement applicable protocol extensions:

- Creation.
- Expiration.
- Termination.
- Checksums.

Support only extensions that are fully implemented and tested.

Advertise accurate TUS capabilities.

### ROXI-06B — Persistent spool

Implement:

- Private spool storage.
- Quota reservation.
- Per-user limits.
- Global spool limits.
- Disk-space checks.
- Exclusive writer coordination.
- Committed byte offsets.
- Partial-write recovery.
- Uncommitted-tail recovery.
- Durable writes.
- Safe cleanup.
- Crash-safe retirement.

The confirmed TUS offset must never exceed durably committed bytes.

Define a recovery protocol for consistency between PostgreSQL state and filesystem contents.

### ROXI-06C — Simultaneous browser and Telegram upload

This is a mandatory primary feature.

The transfer engine must begin uploading available complete parts to Telegram while the browser is still uploading the rest of the file.

Required pipeline:

    Browser
        ↓
    TUS PATCH
        ↓
    Laravel Rust Streaming Handler
        ↓
    Persistent Spool
        ↓
    Committed Byte Ranges
        ↓
    Bounded Tokio Upload Tasks
        ↓
    Grammers
        ↓
    Telegram

Do not wait for the full file to arrive before starting Telegram upload when the transfer mode permits overlapping execution.

Maintain independent progress for:

- Browser to RoxiFile.
- RoxiFile to Telegram.

Apply backpressure when Telegram is slower than ingress.

### ROXI-06D — Protected uploads

Preserve the original encrypted upload contract.

Support:

- Exact ciphertext registration.
- Existing encrypted headers.
- Expected ciphertext size.
- Whole-file ciphertext checksum.
- Per-request checksums.
- Resume with identical ciphertext.
- Opaque protected metadata.
- Secure spool storage.

Do not persist plaintext user encryption keys.

Do not decrypt end-to-end encrypted uploads on the server.

### ROXI-06E — TUS recovery

Test:

- Browser disconnect.
- Browser restart.
- Network interruption.
- Partial PATCH failure.
- Duplicate PATCH.
- Concurrent PATCH.
- Offset conflict.
- Application restart.
- Database outage.
- Disk exhaustion.
- Expired upload.
- Cancelled upload.
- Corrupted spool.

---

## Phase 7 — Parallel and Adaptive Telegram Transfers

Priority: P0.

### ROXI-07A — Low-level multipart upload

Investigate and implement safe low-level Telegram multipart operations through Grammers.

Preserve:

- Stable file identifiers.
- Stable part numbering.
- Per-part checksums.
- Durable acknowledgements.
- Transfer generations.
- Explicit finalization.

Use Telegram's supported part sizes and file limits.

Verify these against the current Telegram API instead of relying on outdated constants.

### ROXI-07B — Parallel part upload

Support configurable concurrency at:

- Global level.
- Account level.
- Storage connection level.
- Transfer level.
- Data center level where useful.

Investigate fixed concurrency widths such as 1, 2, 4, and 8.

Treat these as benchmark candidates, not assumed optimal settings.

Avoid unbounded task creation.

Maintain bounded memory regardless of file size.

### ROXI-07C — Durable part ledger

Support:

- Out-of-order acknowledgements.
- Contiguous acknowledged progress.
- Missing part detection.
- Uncertain part replay.
- Generation changes.
- Part expiration recovery.
- Duplicate prevention.

Preserve the spool until safe finalization.

Do not assume Telegram permanently retains uploaded temporary parts.

If acknowledged parts expire, safely replay or restart the Telegram upload from retained source data.

### ROXI-07D — Adaptive concurrency

After fixed concurrency is validated, investigate adaptive concurrency based on:

- Throughput.
- Request latency.
- Flood waits.
- Retry rates.
- Proxy health.
- Account load.
- Available memory.
- Pending spool size.
- Concurrent playback latency.

Keep adaptive behavior bounded.

Provide a sequential fallback.

### ROXI-07E — Download concurrency

Implement:

- Concurrent ranged downloading where supported.
- Ordered byte delivery.
- Bounded buffering.
- Download cancellation.
- Integrity verification.
- Resume behavior.
- HTTP Range integration.

### ROXI-07F — Quality of service

Ensure large uploads do not make music playback or ordinary file browsing unusable.

Investigate:

- Per-account concurrency limits.
- Priority queues.
- Fair scheduling.
- Reserved playback capacity.
- Interactive request prioritization.
- Bulk-transfer throttling.

### Acceptance criteria

- Parallel uploads preserve exact file integrity.
- Memory remains bounded.
- Browser upload and Telegram upload overlap.
- Interrupted transfers recover correctly.
- Sequential fallback works.
- Concurrent playback remains responsive.
- Real A/B benchmark evidence exists.

---

## Phase 8 — Recovery, Finalization and Destination Verification

Priority: P0.

Reimplement the original D-series recovery and verification requirements.

### ROXI-08A — Crash recovery

Support recovery from:

- HTTP process termination.
- Transfer worker termination.
- Full application restart.
- Redis restart.
- Database reconnect.
- Host restart where durable storage survives.
- Lost wake-up events.
- Expired leases.
- Interrupted Telegram requests.

### ROXI-08B — Proxy switching during active transfer

Support controlled proxy changes.

Define:

- Existing connection drain behavior.
- Cancellation behavior.
- Session ownership handoff.
- In-flight request settlement.
- Transfer checkpoint preservation.
- Reconnect verification.
- Safe transfer continuation.

Do not assume a proxy can be swapped underneath an existing authenticated connection without reconnecting.

### ROXI-08C — Finalization

Finalize only after:

- Complete ingress.
- Integrity verification.
- Required Telegram parts acknowledged.
- Active transfer generation verified.
- Authorization revalidated where required.
- Cancellation state checked.
- Destination readiness confirmed.

Use stable Telegram request identifiers where supported.

Prevent duplicate Telegram messages and duplicate local metadata records.

Reconcile ambiguous outcomes when Telegram succeeds but local persistence fails.

### ROXI-08D — Supervised destination verification

Verify the uploaded destination using suitable Telegram operations.

Validate:

- Expected destination.
- Expected account.
- Expected message.
- File metadata.
- Size.
- Remote reference.
- Integrity where feasible.

Do not declare success solely because a multipart upload request returned successfully.

Distinguish metadata verification from full downloaded checksum verification.

### ROXI-08E — Spool retirement

Delete temporary bytes only after:

- Durable success.
- Verified safe cancellation.
- Explicit safe expiration.
- Another documented retirement condition.

Prevent premature deletion.

Implement orphan spool recovery and reconciliation.

### Acceptance criteria

- Worker crash tests pass.
- Uncertain Telegram outcomes reconcile safely.
- Duplicate publication is prevented under tested failure modes.
- Spool cleanup is safe.
- Failed verification cannot become successful publication.

---

## Phase 9 — Proxy Monitoring and Network Diagnostics

Priority: P0/P1.

Preserve and improve the original multi-layer proxy diagnostics.

Implement:

- Proxy CRUD.
- Proxy authentication.
- Proxy assignment.
- Proxy status.
- Connection-specific routing.
- Probe history.
- Probe scheduling.
- Administrative diagnostics.

Support diagnostic layers where relevant:

- Local proxy listener TCP connectivity.
- SOCKS5 handshake.
- Telegram DC connectivity.
- MTProto protocol-level response.
- Telegram API connectivity.
- Fixed external HTTPS destinations.
- DNS resolution.
- DNS-over-HTTPS where appropriate.
- Local gateway availability.
- TCP retransmission diagnostics where available.

Use native Laravel Ticks, Scheduler, Queues, Cache, and Events where appropriate.

Record:

- Probe timestamps.
- Duration.
- Result.
- Failure classification.
- Destination.
- Route identity.
- Recent availability history.

Do not expose proxy passwords, account authorization keys, or sensitive routing credentials.

A successful connectivity probe must not be treated as proof of sustained transfer throughput.

---


## Phase 10 — Core File Manager

Priority: P0/P1.

Implement complete feature parity with the original file manager.

### ROXI-10A — Files and folders

- Virtual nested folders.
- Folder creation.
- File listing.
- File upload.
- File download.
- Rename.
- Move.
- Copy.
- Bulk operations.
- Trash.
- Restore.
- Permanent deletion.
- Breadcrumbs.
- Folder navigation.
- File selection.
- Multi-selection.
- Context menus.
- Drag and drop.
- Keyboard shortcuts.

### ROXI-10B — Metadata

- Filename.
- MIME type.
- Size.
- Extension.
- Timestamps.
- Storage provider.
- Storage connection.
- Content checksum.
- Encryption status.
- Custom metadata.
- File properties.

### ROXI-10C — Preview

Support existing preview capabilities for:

- Images.
- Audio.
- Video.
- PDF.
- Text.
- Supported document formats.

Implement safe HTTP response headers and MIME handling.

Prevent unsafe active content from executing in the application's trusted origin.

### ROXI-10D — File operations

Ensure operations preserve:

- Ownership.
- Authorization.
- Folder hierarchy.
- Storage identity.
- Encryption restrictions.
- Sharing restrictions.
- Metadata consistency.
- Quota accounting.

Use transactions and workflows where appropriate.

### ROXI-10E — Advanced file features

Implement or retain roadmap coverage for:

- File versioning.
- Duplicate detection.
- Favorites.
- Stars.
- Pins.
- Bulk metadata updates.
- Storage reconciliation.
- File recovery.

---

## Phase 11 — Transfer Manager UI

Priority: P0/P1.

Reimplement the existing transfer manager in React.

Preserve all completed and planned FILE-10E functionality.

### ROXI-11A — Transfer panel

- Compact interface.
- Collapsible panel.
- Responsive layout.
- Desktop and mobile support.
- Light and dark themes.
- Persian and English.
- RTL and LTR.

Separate:

- Active transfers.
- Queued transfers.
- Completed transfers.
- Failed transfers.
- Cancelled transfers.

### ROXI-11B — Dual progress monitoring

Display independently:

- Browser upload progress.
- Telegram upload progress.
- Browser upload speed.
- Telegram upload speed.
- Confirmed bytes.
- Backlog size.
- ETA.
- Retry countdown.
- Active part count.
- Configured concurrency.
- Effective concurrency from actual admitted worker batches, distinct from configured width, active claims and adaptive target; actual Global/Account/Connection/DC grants, reduction reasons, music pressure/cap and measured acknowledged-byte goodput, with explicit stale/unavailable states. Download cache reports real configured/effective read batch width, committed-byte goodput and fence/freshness; mark upload-specific controls not applicable. Controlled monitoring and music feedback benchmarks must report observed throughput and sample limitations; successful live round-trip is a separate gate.
- Transfer state.
- Verification state.

### ROXI-11C — Transfer controls

Support:

- Pause.
- Resume.
- Cancel.
- Retry.
- Queue management.
- Safe cancellation outcomes.
- Manual recovery.
- Transfer details.
- Completed transfer history.

Distinguish pausing browser ingress from stopping downstream Telegram transfer work.

Expose only actions that the backend can safely perform.

### ROXI-11D — Real-time updates

Use native Laravel broadcasting and Reverb when suitable.

Use Laravel Echo in React.

Coalesce high-frequency progress events.

Do not broadcast an event for every tiny byte range.

Implement reconnect and state resynchronization.

The WebSocket channel must not be the authoritative transfer state.

Use authenticated snapshots to recover after disconnect.

### ROXI-11E — Notifications

- Completion notifications.
- Failure notifications.
- Retry status.
- Browser notifications where permitted.
- Notification deduplication.

---

## Phase 12 — Tags, Smart Folders and Search

Priority: P1.

Preserve existing advanced organization features.

### ROXI-12A — Tags

- File tags.
- Folder tags.
- Music tags.
- Playlist tags.
- Tag categories.
- Tag hierarchy.
- Aliases.
- Tag merging.
- Bulk assignment.
- Bulk removal.
- Tag Explorer.
- Duplicate cleanup.
- AND/OR/NOT matching.

### ROXI-12B — Smart folders

- Saved conditions.
- Dynamic folder contents.
- Advanced query builder.
- Reusable saved searches.
- Nested conditions.
- Metadata filters.
- Tag filters.
- Date filters.
- File size filters.
- Storage filters.

### ROXI-12C — Search

Prefer native Laravel Search where appropriate.

Use PostgreSQL capabilities for:

- Filename search.
- Fuzzy search.
- Trigram indexing.
- Full-text search.
- Metadata filtering.
- Tag queries.
- Music search.

Use pgvector for semantic search when implemented.

Avoid introducing a separate search service without measured need.

### ROXI-12D — Protected metadata

Ensure encrypted metadata is not exposed through server-side indexing, search, logs, or analytics.

Preserve client-side search semantics for metadata that the server is not authorized to decrypt.

---

## Phase 13 — Offline Storage and Browser Filesystem

Priority: P1.

Reuse existing framework-independent TypeScript modules whenever safe and practical.

Do not rewrite tested browser infrastructure solely because the UI is changing from Vue to React.

### ROXI-13A — Browser storage architecture

Support:

- OPFS.
- IndexedDB.
- File System Access API.
- Browser storage capability detection.
- Local filesystem drivers.
- Mixed storage drivers.
- Offline catalogs.
- Storage preferences.

### ROXI-13B — Offline file operations

- Download for offline access.
- Offline file availability.
- Offline media playback.
- File verification.
- Local copy management.
- Local storage budgets.
- Quota management.
- Pinning.
- Selective offline synchronization.

### ROXI-13C — Reconciliation

- File fingerprints.
- Missing file detection.
- Metadata reconciliation.
- Recovery manifests.
- Storage driver migration.
- Verified copy migration.
- Orphan cleanup.

### ROXI-13D — TUS offline recovery

Preserve:

- Exact-source recovery.
- OPFS staging.
- IndexedDB recovery metadata.
- Account-scoped namespaces.
- Installation-scoped namespaces.
- Web Locks.
- Multi-tab coordination.
- Cancellable checksum workers.
- In-place OPFS adoption.
- Prevention of redundant file copies.
- Logout retention policies.
- Scoped erasure.

### ROXI-13E — Large-file performance

Test representative files at:

- 16 MiB.
- 64 MiB.
- 100 MiB.
- 200 MiB.
- Larger sizes where browser quotas and test environments permit.

Measure memory, processing time, storage writes, duplicate staging, and recovery behavior.

Preserve existing performance improvements from the original project.

### Acceptance criteria

- Offline files remain accessible after browser restart.
- Catalog recovery works.
- Cross-account isolation is enforced.
- Native picker behavior is tested.
- Chromium and Firefox tests pass.
- Unsupported browser capabilities degrade safely.

---

## Phase 14 — Client-Side Encryption and Protected Storage

Priority: P0 security / P1 feature delivery.

This phase must preserve the original application's cryptographic compatibility and threat boundaries.

### ROXI-14A — Encryption protocol audit

Inspect the complete existing encryption implementation.

Document:

- ROXIF001 format.
- Header structure.
- Chunk authentication.
- AES-GCM usage.
- Key derivation.
- HKDF usage.
- Ciphertext layout.
- Metadata protection.
- Device key storage.
- Recovery behavior.
- Existing cryptographic test vectors.

### ROXI-14B — Encryption compatibility

Preserve the existing encrypted file format unless a reviewed migration is explicitly justified.

Existing ciphertext must remain decryptable using the appropriate existing keys and authorized client-side implementation.

Reuse tested framework-independent Web Crypto modules.

### ROXI-14C — Encryption modes

Preserve original supported modes, including:

- Unencrypted files.
- Encrypted file contents.
- Encrypted contents and metadata.

### ROXI-14D — Server-side boundaries

The Rust backend must not:

- Receive plaintext user master keys.
- Persist plaintext file keys.
- Decrypt protected file contents for convenience.
- Index protected metadata without authorization.
- Log cryptographic secrets.
- Silently downgrade encrypted uploads.

Use native Laravel encryption for server-managed secrets.

Keep server-managed encryption separate from user-owned end-to-end encryption.

### ROXI-14E — Device identity

Preserve and validate:

- Sharing device registration.
- Device fingerprints.
- Non-extractable browser keys.
- Proof of possession.
- Trusted recipients.
- Key rotation.
- Device revocation.
- Local private key lifecycle.

### ROXI-14F — Security validation

- Existing test vectors.
- Cross-implementation compatibility.
- Corrupted ciphertext.
- Modified headers.
- Invalid tags.
- Truncated chunks.
- Wrong keys.
- Wrong recipients.
- Cross-account isolation.
- Browser restart.
- Interrupted encrypted transfer.

Do not design a new cryptographic protocol merely because the backend language changes.

---

## Phase 15 — Sharing, Grants and Workspaces

Priority: P1.

Use native Laravel policies and domain-specific authorization services.

### ROXI-15A — Sharing links

Support:

- Public links.
- Private links.
- Password protection.
- Expiration.
- Download limits.
- Revocation.
- Verified-account recipients.
- Share management.
- Shared by me.
- Shared with me.

Usage-limited grants must be enforced atomically.

### ROXI-15B — Workspaces

Preserve the original workspace model and role hierarchy.

Support:

- Workspace members.
- Role assignments.
- Delegated uploads.
- File access.
- File editing.
- Member management.
- Comments.
- Activity history.
- Unread indicators.
- Workspace invitations.

### ROXI-15C — File requests

Support public upload-only requests with:

- Expiration.
- Password protection.
- Upload quotas.
- Submission limits.
- Scoped authorization.
- Private receipts.
- Submission tracking.

### ROXI-15D — Save to personal library

Allow authorized users to save independent copies of shared files.

Preserve:

- Source authorization.
- Destination authorization.
- Ownership separation.
- Copy integrity.
- Quota accounting.
- Encryption restrictions.

### ROXI-15E — Encrypted sharing

Preserve and reimplement the original encrypted sharing candidate and remaining roadmap.

Support only reviewed recipient-specific key grants.

Maintain:

- Device identity.
- Recipient trust.
- Key envelopes.
- Explicit file grants.
- Grant revocation.
- Grant expiration.
- Replay protection.
- Scoped ciphertext access.

Do not expose connection master keys.

Do not enable experimental encrypted sharing features before their security release gates pass.

### ROXI-15F — Encrypted workspaces and playlists

Preserve all existing architectural requirements and planned capabilities.

Implement only after foundational encrypted grants are secure.

---

## Phase 16 — Music Player, Media and Playlists

Priority: P1.

Preserve all music and media features currently implemented in the original RoxiFile.

Design modules so they can later be extracted into RoxiMedia without requiring that product split now.

### ROXI-16A — Telegram music discovery

- Chat discovery.
- Channel discovery.
- Music discovery.
- Chat history synchronization.
- Media metadata extraction.
- Paginated tracks.
- Incremental synchronization.
- Duplicate detection.
- Track identity.

### ROXI-16B — Music library

- Personal music library.
- Storage-backed tracks.
- Chat-backed tracks.
- Favorites.
- Ratings.
- Tags.
- Search.
- Sorting.
- Filtering.
- Listening history.

### ROXI-16C — Music player

- Play.
- Pause.
- Seek.
- Previous.
- Next.
- Repeat.
- Shuffle.
- Queue.
- Volume.
- Crossfade.
- Playback resume.
- Current track synchronization.
- Keyboard controls.
- Media session integration where available.
- Active track highlighting.
- Focus current track.
- Dynamic page title.
- Playback-aware favicon.

### ROXI-16D — Visualizer

- Web Audio API.
- Wave visualizer.
- Existing alternative modes.
- Configurable visualizer.
- Efficient rendering.
- Saved preferences.

### ROXI-16E — Playlists

- Manual playlists.
- Smart playlists.
- Playlist folders.
- Playlist search.
- Track ordering.
- Bulk operations.
- Saved snapshots.
- Playlist artwork.
- Playlist tags.

### ROXI-16F — Collaboration

- Shared playlists.
- Collaborative playlists.
- Member roles.
- Contributor permissions.
- Follow.
- Like.
- Public discovery.
- Opt-in guest playback.
- Contributor-authorized track copying.

### ROXI-16G — Offline music

- Offline track download.
- Per-track progress.
- Offline playlist playback.
- Cached chat music.
- Storage management.
- Exact file verification.

### ROXI-16H — Listening statistics

- Play counts.
- Actual listening duration.
- Unique tracks.
- Dashboard statistics.
- Shared playback statistics.
- Future completion and skip analytics.

### ROXI-16I — Media streaming

Implement:

- HTTP Range requests.
- Partial content responses.
- Seek support.
- Bounded streaming buffers.
- Backpressure.
- Cancellation.
- Concurrent playback.
- Telegram file reference recovery.

Encrypted media must be decrypted only within authorized client-side boundaries.

---

## Phase 17 — Frontend Architecture and Complete React Migration

Priority: Continuous across all phases.

Use the original Vue application as a visual and behavioral reference.

Do not introduce an entirely different UX without justification.

### ROXI-17A — Design system

Build a consistent design system using:

- shadcn/ui.
- Tailwind CSS.
- Lucide.
- Semantic design tokens.
- CSS variables.
- Accessible interaction patterns.

Preserve the compact desktop-application feeling of RoxiFile.

Avoid oversized cards, excessive whitespace, unnecessary headings, and decorative components that reduce information density.

### ROXI-17B — Application layout

- Sidebar.
- Top navigation.
- Main content.
- Resizable panels where justified.
- Responsive mobile layout.
- Persistent player.
- Compact transfer manager.
- Context menus.
- Popovers.
- Dialogs.
- Toolbars.
- Keyboard shortcuts.

Ensure file lists and playlist lists do not overlap the persistent media player.

### ROXI-17C — State architecture

Use Zustand for suitable cross-component client state.

Possible state boundaries:

- File selection.
- File manager preferences.
- Transfer UI.
- Music player.
- Playback queue.
- Offline status.
- Clipboard.
- Connection status.
- Encryption UI.
- Workspace UI.

Do not place every application concern into global stores.

Keep transport engines, encryption modules, and offline-storage engines independent of React where practical.

Use Inertia for ordinary page data and navigation.

Use TanStack Query only where independently managed API server state is genuinely needed.

Avoid duplicate authoritative state between Inertia, Zustand, and TanStack Query.

### ROXI-17D — Large lists

Use:

- TanStack Table.
- TanStack Virtual.
- Server-side pagination.
- Cursor pagination where appropriate.
- Efficient selection.
- Bulk actions.
- Configurable page sizes.
- Go-to-page controls.

Measure unnecessary renders and memory consumption.

### ROXI-17E — Localization

Preserve:

- English.
- Persian.
- RTL.
- LTR.
- Localized validation.
- Localized errors.
- Localized transfer status.
- Localized file metadata.
- Appropriate date and number formatting.

Test shadcn dialogs, menus, popovers, portals, and tooltips in RTL.

### ROXI-17F — Accessibility

- Keyboard navigation.
- Focus management.
- Accessible dialogs.
- Accessible menus.
- Appropriate ARIA usage.
- Screen-reader labels.
- Reduced-motion support.
- Contrast requirements.

---

## Phase 18 — Caching, Database Optimization and Concurrency

Priority: P0/P1.

### ROXI-18A — Native Laravel caching

Use Laravel's native cache abstractions.

Investigate caching for:

- File metadata.
- Folder navigation.
- Storage connection capabilities.
- Tag metadata.
- Chat discovery.
- Music metadata.
- Dashboard statistics.
- Search configuration.
- Expensive derived values.

Use bounded and versioned caching.

Define invalidation explicitly.

Do not cache security-sensitive allow decisions without a documented consistency strategy.

### ROXI-18B — Database optimization

Inspect actual PostgreSQL query plans.

Optimize:

- File listings.
- Folder trees.
- Tags.
- Smart folders.
- Music pagination.
- Chat synchronization.
- Shared resources.
- Workspace access.
- Active transfers.
- Transfer ledgers.
- Proxy history.

Use appropriate:

- Composite indexes.
- Partial indexes.
- GIN indexes.
- Trigram indexes.
- Foreign keys.
- Constraints.
- Transactions.
- Row locks.

Avoid N+1 queries.

### ROXI-18C — Distributed consistency

Test:

- Concurrent uploads.
- Concurrent quota reservation.
- Concurrent file operations.
- Concurrent sharing changes.
- Concurrent grant consumption.
- Worker crashes.
- Lost events.
- Stale cache entries.
- Expired locks.
- Redis outages.
- Database deadlocks.

Use durable state and explicit conflict handling.

### ROXI-18D — Resource budgets

Define limits for:

- Active transfers.
- Active Telegram sessions.
- In-flight parts.
- Open file descriptors.
- Database connections.
- Pending jobs.
- Process memory.
- Spool usage.
- Cache capacity.

Use Rust's bounded concurrency primitives and native Laravel infrastructure.

---

## Phase 19 — Administrative Dashboard and Observability

Priority: P1.

Implement a comprehensive administrative dashboard.

Support:

- User management.
- Storage connections.
- Telegram session status.
- Active transfers.
- Worker status.
- Queue status.
- Workflow status.
- Proxy monitoring.
- Database health.
- Redis health.
- Reverb connectivity.
- Spool utilization.
- Storage quotas.
- Transfer failures.
- Recent security events.

### Observability

Use native Laravel logging and tracing where suitable.

Support:

- Structured logs.
- Request correlation.
- Transfer correlation.
- Workflow identifiers.
- Worker identifiers.
- Error classification.
- OpenTelemetry where supported.

Metrics should include:

- Transfer throughput.
- Upload latency.
- Download latency.
- Part latency.
- Retry rates.
- Flood waits.
- Proxy availability.
- Active sessions.
- Active transfers.
- Queue backlog.
- Workflow failures.
- Database latency.
- Cache hit rate.
- CPU usage.
- Memory usage.
- Disk usage.

Avoid high-cardinality labels and sensitive data exposure.

Provide health, readiness, and liveness checks appropriate to each process role.

---

## Phase 20 — REST API, PWA and External Integrations

Priority: P2.

Implement remaining original roadmap capabilities.

### ROXI-20A — REST API

- Versioned API.
- Scoped API tokens.
- Authentication.
- File operations.
- Folder operations.
- Storage connections.
- Transfers.
- Search.
- Sharing.
- Workspaces.
- Pagination.
- Consistent errors.
- Rate limiting.
- OpenAPI documentation.

### ROXI-20B — Webhooks and automation

- Transfer completion.
- File creation.
- File deletion.
- Sharing events.
- Storage events.
- Signed webhooks.
- Retry behavior.
- Delivery history.

### ROXI-20C — PWA

- Installability.
- Appropriate service worker integration.
- Offline shell.
- Offline catalog access.
- Safe cache policies.
- Application update handling.

Do not cache private plaintext responses insecurely.

### ROXI-20D — Desktop synchronization foundation

Prepare API contracts for future native desktop agents.

Support:

- Device identity.
- File fingerprints.
- Change detection.
- Selective synchronization.
- Resumable transfers.
- Conflict handling.

Do not build the complete desktop agent before its API and security foundations are ready.

---

## Phase 21 — Multi-Storage, Mesh and Future Capabilities

Priority: P2/P3.

Preserve the original future roadmap.

### ROXI-21A — Multi-storage

- Provider registration.
- Storage selection.
- Storage quotas.
- Cross-provider copy.
- Cross-provider migration.
- Verification.
- Provider health.
- Reconciliation.
- Backup and recovery.

### ROXI-21B — RoxiFile Mesh

Investigate future private device-to-device storage access.

Possible technologies:

- QUIC.
- Peer discovery.
- NAT traversal.
- Relay fallback.
- Device authentication.
- Encrypted transport.
- Direct filesystem access.

Do not implement a custom networking protocol without security review.

### ROXI-21C — AI-assisted organization

Investigate native Laravel capabilities and appropriate integrations for:

- Semantic file search.
- Content indexing.
- Automatic tagging.
- Duplicate detection.
- Media recommendations.
- Smart organization.

Preserve encrypted-data boundaries.

### ROXI-21D — Product extraction readiness

Keep appropriate shared modules reusable by:

- RoxiMedia.
- RoxiGallery.
- RoxiChat.
- Future RoxiTel services.

Do not prematurely split the application into independent deployments.

---

## Phase 22 — Database and Application Migration Compatibility

Priority: P1.

Although the old application is not production-critical, create a documented migration strategy.

Do not assume every legacy table must be preserved unchanged.

### ROXI-22A — Schema comparison

- Inventory original PostgreSQL schema.
- Identify reusable domain data.
- Identify obsolete implementation-specific tables.
- Define target schema.
- Define mapping rules.
- Define compatibility constraints.

### ROXI-22B — Data migration

Provide optional import tooling for applicable data:

- Users.
- Storage connection metadata.
- Files.
- Folders.
- Tags.
- Saved searches.
- Workspaces.
- Sharing metadata.
- Playlists.
- Music metadata.
- Listening statistics.
- Preferences.

### ROXI-22C — Compatibility

Verify:

- Telegram file references.
- Existing storage locators.
- Encrypted file format.
- Protected metadata format.
- Browser offline catalogs.
- Sharing grant compatibility where secure.
- Account identifiers.

Require reauthentication where session migration is unsupported.

Do not weaken security to preserve incompatible legacy sessions or grants.

### ROXI-22D — Migration testing

Use cloned or synthetic data.

Verify:

- Record counts.
- Referential integrity.
- Checksums.
- Ownership.
- Authorization.
- Idempotency.
- Rollback or safe recovery.

Never modify or delete the original application database during migration development.

---

## Phase 23 — Security Review

Priority: P0 continuous release gate.

Maintain a threat model from the beginning.

Review:

- Authentication.
- Session management.
- Broken object-level authorization.
- Cross-user resource access.
- Administrative privilege escalation.
- Storage connection isolation.
- Telegram session isolation.
- Proxy credential security.
- SSRF risks.
- File upload abuse.
- Path traversal.
- MIME confusion.
- Unsafe previews.
- CSRF.
- XSS.
- SQL injection.
- Quota exhaustion.
- Race conditions.
- Lock expiry.
- Stale workers.
- Duplicate publication.
- Grant replay.
- Encryption boundaries.
- Browser storage isolation.
- WebSocket authorization.
- Background job authorization.
- API token scope.
- Sensitive log exposure.

Implement:

- Secure defaults.
- Fail-closed authorization.
- Explicit resource limits.
- Sensitive data redaction.
- Dependency security audits.
- Negative security tests.
- Cryptographic compatibility tests.
- Concurrency security tests.

Do not mark experimental security features production-ready without appropriate review.

---

## Phase 24 — Comprehensive Testing

Priority: P0 continuous.

### Rust backend tests

- Unit tests.
- Domain state-machine tests.
- Native Laravel integration tests.
- PostgreSQL integration tests.
- Redis integration tests.
- Queue tests.
- Workflow tests.
- Policy tests.
- Transfer tests.
- Session lifecycle tests.
- Storage provider tests.
- Recovery tests.

### Frontend tests

- React component tests.
- Zustand store tests.
- Browser engine tests.
- Encryption tests.
- OPFS tests.
- IndexedDB tests.
- TUS tests.
- Music player tests.
- RTL tests.
- Accessibility tests.
- Browser end-to-end tests.

### Fault injection

Test:

- Network interruption.
- Actual proxy interruption.
- Browser disconnection.
- Worker SIGKILL.
- Process restart.
- Redis restart.
- PostgreSQL failure.
- Disk exhaustion.
- Corrupt files.
- Expired Telegram parts.
- Flood waits.
- Lost events.
- Duplicate events.
- Concurrent requests.
- Expired leases.
- Uncertain finalization.

### Live Telegram testing

Use isolated authorized test accounts and destinations.

Preserve test evidence.

Do not fabricate test results.

Do not treat synthetic transport success as proof of real Telegram reliability.

### Feature parity validation

Every completed original feature must have:

- A corresponding Rust implementation.
- Behavioral verification.
- Security verification.
- Relevant integration tests.
- Documented remaining limitations.

---

## Phase 25 — Performance and Stress Testing

Priority: P0 release gate.

Compare the Rust implementation with the original Laravel PHP + MadelineProto application.

### Benchmark fairness

Use equivalent:

- Hardware.
- Network conditions.
- Telegram account.
- Data center.
- Proxy.
- File sizes.
- Concurrency.
- Encryption settings.
- Storage destination.

Repeat paired tests.

Do not infer performance improvements from unrelated network conditions.

### Measure

- CPU consumption.
- Peak RSS.
- Average RSS.
- File upload throughput.
- File download throughput.
- Time to first Telegram part acknowledgement.
- End-to-end transfer time.
- Part latency.
- TUS request latency.
- Spool backlog.
- Disk write volume.
- Database queries.
- Database pool utilization.
- Redis operations.
- Active sessions.
- Concurrent transfer capacity.
- Concurrent playback latency.
- WebSocket event volume.
- Browser memory.
- Recovery time.

### Test scenarios

- Small files.
- Medium files.
- Large files.
- Multiple simultaneous uploads.
- Multiple simultaneous downloads.
- Upload and download together.
- Upload and music playback together.
- Multiple accounts.
- Multiple proxies.
- Slow Telegram.
- Slow ingress.
- Intermittent network.
- Worker restart.
- Adaptive concurrency.

### Performance objectives

Establish targets from measured baselines.

Aim for:

- No regression in correctness.
- Bounded memory consumption.
- Reduced unnecessary process overhead.
- Improved concurrency.
- Efficient streaming.
- Reduced IPC complexity.
- Competitive or improved transfer throughput.

Do not claim Rust automatically makes network transfers faster.

Do not run heavy compilation or stress testing on resource-constrained Finland or gateway servers.

Use the development machine or explicitly approved benchmark infrastructure.

---

## Phase 26 — Deployment and Operational Readiness

Priority: P1 release gate.

### ROXI-26A — Build

- Reproducible Rust builds.
- Release optimization.
- Dependency locking.
- Frontend asset build.
- Build documentation.
- Version identification.

### ROXI-26B — Deployment

Support:

- Native application binary.
- systemd deployment.
- Docker Compose deployment.
- PostgreSQL.
- Redis.
- Persistent spool volumes.
- Caddy reverse proxy.
- WebSocket proxying.
- TLS.
- Secure configuration.

Configure proxy request buffering and timeouts appropriately for TUS and streaming.

### ROXI-26C — Process supervision

Implement:

- Graceful shutdown.
- Restart policies.
- Readiness checks.
- Worker supervision.
- Transfer draining.
- Recovery after restart.
- Deployment-safe workflow execution.

### ROXI-26D — Reverb readiness

Use native Laravel Rust Reverb where suitable.

Verify whether the installed version is suitable for self-hosted production.

If the current implementation is development-only or lacks required multi-process or multi-server capabilities, document the limitation.

Retain an explicitly configured compatible broadcasting fallback if necessary.

Do not silently deploy an unsuitable development WebSocket server as production infrastructure.

### ROXI-26E — Backup and restore

Provide:

- PostgreSQL backup guidance.
- Storage metadata backup.
- Telegram session backup where appropriate.
- Spool recovery guidance.
- Secret management.
- Restore verification.

### ROXI-26F — Operations

Provide:

- Installation documentation.
- Configuration documentation.
- Upgrade instructions.
- Troubleshooting.
- Health commands.
- Transfer recovery commands.
- Administrative maintenance commands.

Use native Laravel console integration.

---

## Phase 27 — Final Feature Parity and Release Validation

Priority: Final release gate.

Review the original repository again.

Verify:

- Every original feature is represented.
- Every original completed feature is implemented or explicitly documented as blocked.
- Every experimental feature retains appropriate gates.
- Every planned feature is preserved in the new roadmap.
- Existing cryptographic compatibility is verified.
- Telegram integration is verified.
- Transfer recovery is verified.
- Database consistency is verified.
- Frontend behavior is verified.
- RTL is verified.
- Offline storage is verified.
- Media streaming is verified.
- Security review is complete for the declared release scope.
- Deployment is reproducible.
- Benchmarks are documented.
- Remaining limitations are disclosed.

Do not declare complete feature parity if features remain missing.

Do not declare production readiness based solely on successful compilation or synthetic tests.

---

## 9. Git and Development Workflow

Follow these rules throughout the project:

- Work only inside `roxifile-rust`.
- Treat `../roxifile` as read-only.
- Never create a new Git branch or Git worktree. Do not switch branches.
- Inspect Git status before modifying files.
- Preserve unrelated existing changes.
- Use small, coherent commits.
- Keep commit messages meaningful.
- Do not commit credentials.
- Do not commit real Telegram session secrets.
- Do not commit user encryption keys.
- Do not commit private datasets.
- Do not push without explicit authorization.
- Do not publish packages without explicit authorization.

Use:

    cargo fmt
    cargo check
    cargo clippy
    cargo test
    cargo doc

Use appropriate frontend lint, type-check, test, and build commands from the installed starter kit.

Keep dependency versions locked.

Do not bypass failing tests merely to complete a phase.

Do not suppress compiler warnings without justification.

---

## 10. Roadmap Management

Maintain `docs/ROADMAP.md` continuously.

Each task must include:

- Stable task identifier.
- Priority.
- Description.
- Dependencies.
- Acceptance criteria.
- Implementation status.
- Test evidence.
- Security requirements.
- Performance requirements where relevant.
- Known limitations.
- Related commits.

Suggested statuses:

- Planned.
- In progress.
- Implemented.
- Partially validated.
- Fully validated.
- Blocked.
- Experimental.
- Release-ready.

Implementation completion and production readiness must remain separate concepts.

Preserve all previously discovered feature requirements.

Do not delete completed roadmap items.

---

## 11. Definition of Done

A feature is complete only when:

1. Its original behavior has been understood.
2. Its native Laravel implementation options have been evaluated.
3. Its Rust-specific implementation options have been evaluated.
4. Its architecture is documented where necessary.
5. It is implemented.
6. It compiles.
7. Its relevant automated tests pass.
8. Its negative tests pass.
9. Its authorization boundaries are preserved.
10. Its error handling is implemented.
11. Its relevant concurrency behavior is tested.
12. Its relevant recovery behavior is tested.
13. Its frontend integration works where applicable.
14. Its documentation is updated.
15. Its roadmap status is accurate.

Do not confuse scaffolding with implementation.

Do not confuse implementation with validation.

Do not confuse validation with production readiness.

---

## 12. Execution Instructions

Begin immediately with Phase 0.

First inspect the original RoxiFile repository and the fresh Laravel Rust application.

Then:

1. Create the comprehensive feature parity matrix.
2. Create the Laravel capability matrix.
3. Create the architecture documentation.
4. Create the phased roadmap.
5. Identify missing or incompatible framework capabilities.
6. Identify Grammers feasibility risks.
7. Begin implementing Phase 1.
8. Continue into the Telegram feasibility phase once the foundation is operational.

Do not stop after producing documentation.

Implement and validate each phase incrementally.

Prioritize critical architectural feasibility before spending excessive time rebuilding frontend features.

The first complete vertical slice should demonstrate:

- Native Laravel Rust authentication.
- PostgreSQL persistence.
- Redis integration.
- An authorized Telegram storage connection.
- Persistent Grammers session.
- File upload through TUS.
- Concurrent forwarding to Telegram before ingress completes.
- Durable multipart acknowledgement tracking.
- Successful Telegram finalization.
- Destination verification.
- File metadata persistence.
- File listing in React.
- Real-time transfer progress.
- File download.
- SHA-256 integrity verification.
- Recovery after a controlled interruption.

This vertical slice must be validated before the architecture is expanded across every remaining feature.

At the end of each implementation milestone, report:

- Completed tasks.
- Remaining tasks.
- Architectural decisions.
- Native Laravel capabilities used.
- Rust-specific capabilities used.
- Tests executed.
- Actual test results.
- Performance measurements.
- Security findings.
- Framework limitations.
- Blockers.
- Commits created.
- Recommended next implementation step.

When blocked by external connectivity, authentication, missing credentials, or an upstream limitation, document the blocker and continue with independent safe tasks where possible.

Never invent results.

Never expose credentials.

Never silently weaken security.

Never modify the original application.

---

## Final Architectural Principle

RoxiFile Rust must be a Laravel application first and an idiomatic Rust application throughout.

Laravel Rust should provide the application infrastructure.

Rust should provide type safety, memory safety, ownership, efficient asynchronous execution, and predictable concurrency.

Tokio should provide the low-level asynchronous execution capabilities required by the transfer engine.

Grammers should provide native Telegram integration after its suitability is proven.

PostgreSQL should provide authoritative durable state and transactional consistency.

Redis should improve caching, scheduling, and coordination without becoming an unsafe substitute for durable state.

React should provide a responsive and compact user interface.

Browser-native technologies should provide efficient offline storage and end-to-end encryption.

The resulting application must preserve everything valuable in the original RoxiFile while becoming simpler, safer, more efficient, more maintainable, and more extensible.

Build the application using the full power of Laravel Rust and Rust itself, not by recreating Laravel PHP in another language.

Local usability priority: complete browser-owned Telegram authentication (bounded isolated auth worker, owner-bound challenge, TTL/rate limits, private secret input, assigned proxy, OTP/2FA and safe cancellation, no secrets in logs) after the owner-scoped pending connection and terminal-auth increment. Continue ROXI-19A.01 beyond initial user list/edit/verification with explicit scoped administrative policies and durable audit before enabling broader role, suspension or deletion operations.
