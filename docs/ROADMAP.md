# RoxiFile Rust — Implementation roadmap

> Planning baseline: 2026-12-03. Target: full behavioral parity with the original RoxiFile plus an idiomatic Laravel Rust architecture. No implementation or release validation is implied by this document.

## Tracking rules

- Existing branch only. Never create or switch to another branch or create a Git worktree. Original `../roxifile` is read-only.
- Stable IDs: ROXI-NNA for work packages; ROXI-NNA.NN for individual feature/engineering tasks. Never renumber or delete IDs after publication.
- Checkboxes track completion of the specific requirement; record evidence before checking one. Package implementation and validation/release status are separate.
- Implementation states: Planned, In progress, Implemented, Blocked, Experimental. Validation: Not run, Partially validated, Fully validated, Failed. Release: Not ready, Release-ready.
- P0 = critical / release-blocking; P1 = next delivery; P2 = subsequent; P3 = exploration. Continuous gates run alongside implementation, not only after earlier phases.
- Each package has dependencies (initial planning assumptions), acceptance criteria, security/performance requirements and fields for evidence, blockers and commits. Refine them during discovery; do not infer passing tests from source existence.
- New entries start Planned / Not run / Not ready; narrowly verified discovery checks may be recorded independently. The original implementation status is separately tracked in [FEATURE-PARITY.md](FEATURE-PARITY.md).
- Source: [full rewrite specification](REWRITE-PROMPT.md). Legacy requirements not yet mapped remain open in the parity register. Do not copy secrets or production data.
- Before a task is complete: understand old behavior, evaluate native Laravel and Rust options, implement, compile, pass positive/negative tests, verify authorization/concurrency/recovery/UI where relevant, update docs and record evidence. Production release also requires applicable live, security and performance gates.

## First vertical slice (P0)

- [ ] **ROXI-VS.01** Native Laravel Rust authentication
- [ ] **ROXI-VS.02** PostgreSQL persistence and Redis integration
- [ ] **ROXI-VS.03** Authorized Telegram storage connection and persistent Grammers session
- [ ] **ROXI-VS.04** TUS upload with overlapping Telegram forwarding
- [ ] **ROXI-VS.05** Durable multipart acknowledgements and verified finalization
- [ ] **ROXI-VS.06** File metadata persistence and React listing
- [ ] **ROXI-VS.07** Real-time transfer progress
- [ ] **ROXI-VS.08** Download and SHA-256 integrity verification
- [ ] **ROXI-VS.09** Recovery after controlled interruption

Validate this slice before expanding feature delivery. Dependencies: Phases 01–08, minimum Phase 10/11 UI, continuous 23/24 gates.

## Required documentation deliverables

Priority P0 for discovery documents; remaining documents accompany their relevant implementation phase. A checked item means the initial file exists, not that its full technical content is validated. Dependencies: ROXI-00A–00D and relevant domain phases. Acceptance: current technical contracts, decisions, limitations, test evidence and links maintained; no secrets.

- [x] **ROXI-DOC.01** `README.md` — initial documentation created.
- [x] **ROXI-DOC.02** `AGENTS.md` — initial documentation created.
- [x] **ROXI-DOC.03** `docs/ROADMAP.md` — initial documentation created.
- [ ] **ROXI-DOC.04** `docs/FEATURE-PARITY.md` — initial register exists; audit and mapping pending.
- [x] **ROXI-DOC.05** `docs/ARCHITECTURE.md`
- [x] **ROXI-DOC.06** `docs/LARAVEL-CAPABILITIES.md`
- [ ] **ROXI-DOC.07** `docs/STACK.md`
- [ ] **ROXI-DOC.08** `docs/DATA-MODEL.md`
- [ ] **ROXI-DOC.09** `docs/TELEGRAM-ENGINE.md`
- [ ] **ROXI-DOC.10** `docs/SESSION-MANAGEMENT.md`
- [ ] **ROXI-DOC.11** `docs/TRANSFER-ENGINE.md`
- [ ] **ROXI-DOC.12** `docs/TUS-PROTOCOL.md`
- [ ] **ROXI-DOC.13** `docs/TRANSFER-RECOVERY.md`
- [ ] **ROXI-DOC.14** `docs/CONCURRENCY.md`
- [ ] **ROXI-DOC.15** `docs/CACHING.md`
- [ ] **ROXI-DOC.16** `docs/ENCRYPTION.md`
- [ ] **ROXI-DOC.17** `docs/THREAT-MODEL.md`
- [ ] **ROXI-DOC.18** `docs/SECURITY.md`
- [ ] **ROXI-DOC.19** `docs/OFFLINE-STORAGE.md`
- [ ] **ROXI-DOC.20** `docs/FRONTEND-ARCHITECTURE.md`
- [ ] **ROXI-DOC.21** `docs/API.md`
- [ ] **ROXI-DOC.22** `docs/DEPLOYMENT.md`
- [ ] **ROXI-DOC.23** `docs/OBSERVABILITY.md`
- [ ] **ROXI-DOC.24** `docs/TESTING.md`
- [ ] **ROXI-DOC.25** `docs/BENCHMARKS.md`
- [ ] **ROXI-DOC.26** `docs/MIGRATION.md`
- [ ] **ROXI-DOC.27** `docs/KNOWN-LIMITATIONS.md`
- [ ] **ROXI-DOC.28** `docs/adr/`

## Phase index

| Phase | Scope | Initial status |
| --- | --- | --- |
| 00 | Discovery, Planning and Architectural Validation | Planned |
| 01 | Laravel Rust Application Foundation | Planned |
| 02 | Authentication, Identity and Application Security | Planned |
| 03 | Native Rust Telegram Engine | Planned |
| 04 | Storage Provider Architecture | Planned |
| 05 | Advanced Transfer Engine | Planned |
| 06 | Native TUS Resumable Upload | Planned |
| 07 | Parallel and Adaptive Telegram Transfers | Planned |
| 08 | Recovery, Finalization and Destination Verification | Planned |
| 09 | Proxy Monitoring and Network Diagnostics | Planned |
| 10 | Core File Manager | Planned |
| 11 | Transfer Manager UI | Planned |
| 12 | Tags, Smart Folders and Search | Planned |
| 13 | Offline Storage and Browser Filesystem | Planned |
| 14 | Client-Side Encryption and Protected Storage | Planned |
| 15 | Sharing, Grants and Workspaces | Planned |
| 16 | Music Player, Media and Playlists | Planned |
| 17 | Frontend Architecture and Complete React Migration | Planned |
| 18 | Caching, Database Optimization and Concurrency | Planned |
| 19 | Administrative Dashboard and Observability | Planned |
| 20 | REST API, PWA and External Integrations | Planned |
| 21 | Multi-Storage, Mesh and Future Capabilities | Planned |
| 22 | Database and Application Migration Compatibility | Planned |
| 23 | Security Review | Planned |
| 24 | Comprehensive Testing | Planned |
| 25 | Performance and Stress Testing | Planned |
| 26 | Deployment and Operational Readiness | Planned |
| 27 | Final Feature Parity and Release Validation | Planned |

## Phase 0 — Discovery, Planning and Architectural Validation

**Priority:** P0.

### ROXI-00A — Repository inspection

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: inspected starter files, Cargo lock and native docs; legacy repository accessible and dirty, read-only. Main remains unborn, one checkout. Rust 1.100.1, Laravel Rust 0.1.5. Full source audit pending. No commit.

- [ ] **ROXI-00A.01** Inspect both repositories.
- [x] **ROXI-00A.02** Confirm the original application is accessible.
- [x] **ROXI-00A.03** Inspect the fresh Laravel Rust installation.
- [x] **ROXI-00A.04** Verify current Git branch and working-tree status.
- [x] **ROXI-00A.05** Identify installed Rust toolchain.
- [x] **ROXI-00A.06** Identify framework version and features.
- [x] **ROXI-00A.07** Inspect available native Laravel components.

### ROXI-00B — Full feature inventory

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [static legacy source inventory](LEGACY-SOURCE-INVENTORY.md) contains 251 route/group declaration lines, 77 migrations, 65 statically detected table names, 4 jobs, 14 commands, 6 policies, 35 pages, 183 components and 256 test/benchmark source files. Dynamic routes, complete schema, permissions, behavior and per-requirement mappings still pending. No commit.

- [ ] **ROXI-00B.01** Build the feature parity matrix.
- [ ] **ROXI-00B.02** Inventory every route.
- [ ] **ROXI-00B.03** Inventory every database table.
- [ ] **ROXI-00B.04** Inventory every background job.
- [ ] **ROXI-00B.05** Inventory every console command.
- [ ] **ROXI-00B.06** Inventory every application permission.
- [ ] **ROXI-00B.07** Inventory frontend pages and major components.
- [ ] **ROXI-00B.08** Inventory all existing tests.
- [ ] **ROXI-00B.09** Inventory active and planned roadmap features.

### ROXI-00C — Architecture

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [architecture baseline](ARCHITECTURE.md) documents ownership, domain and process boundaries, recovery invariants and feasibility risks. Concrete provider/error contracts pending. No commit.

- [ ] **ROXI-00C.01** Define module boundaries.
- [ ] **ROXI-00C.02** Define process roles.
- [ ] **ROXI-00C.03** Define data ownership.
- [ ] **ROXI-00C.04** Define storage provider contracts.
- [ ] **ROXI-00C.05** Define error-handling conventions.
- [ ] **ROXI-00C.06** Define concurrency and cancellation conventions.
- [ ] **ROXI-00C.07** Define security boundaries.

### ROXI-00D — Technical feasibility

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [native capability matrix](LARAVEL-CAPABILITIES.md) based on installed framework docs; PostgreSQL 18.7 and Redis 7.2.4 respond locally. Redis 8 target and native runtime integration unverified. TypeScript check and Vite production build passed. Native Reverb server is development-only; Grammers and streaming tests pending. No commit.

Validate:

- [ ] **ROXI-00D.01** Laravel Rust + PostgreSQL.
- [ ] **ROXI-00D.02** Laravel Rust + Redis.
- [ ] **ROXI-00D.03** Native queues.
- [ ] **ROXI-00D.04** Native workflows.
- [ ] **ROXI-00D.05** Native authorization.
- [ ] **ROXI-00D.06** Native caching.
- [ ] **ROXI-00D.07** Native broadcasting.
- [ ] **ROXI-00D.08** React + Inertia.
- [ ] **ROXI-00D.09** Grammers integration.
- [ ] **ROXI-00D.10** HTTP request streaming.
- [ ] **ROXI-00D.11** HTTP response streaming.
- [ ] **ROXI-00D.12** TUS feasibility.

### Phase acceptance gate

**Validation:** Not run.

- [x] **ROXI-00-GATE.01** Architecture documentation exists.
- [ ] **ROXI-00-GATE.02** Feature parity matrix is comprehensive.
- [ ] **ROXI-00-GATE.03** Critical framework APIs are verified.
- [ ] **ROXI-00-GATE.04** Major risks are identified.
- [ ] **ROXI-00-GATE.05** Original repository remains unchanged.

---

## Phase 1 — Laravel Rust Application Foundation

**Priority:** P0.

### ROXI-01A — Framework setup

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: added dependency-aware GET /api/ready (PostgreSQL and both Redis connections; bounded probes, no connection details in response), kept /up as liveness. cargo check --locked, cargo fmt --all --check, cargo test --locked --lib readiness_requires_every_dependency (1 passed; eight dependency combinations), and cargo clippy --locked --lib -- -D warnings passed. Live HTTP readiness and dependency outage tests remain pending isolation. No commit.

- [ ] **ROXI-01A.01** Configure the existing Laravel Rust installation.
- [ ] **ROXI-01A.02** Preserve native starter conventions.
- [ ] **ROXI-01A.03** Enable required Cargo features.
- [ ] **ROXI-01A.04** Configure development and production environments.
- [ ] **ROXI-01A.05** Establish consistent error handling.
- [ ] **ROXI-01A.06** Configure logging and tracing.
- [ ] **ROXI-01A.07** Configure application health checks.

### ROXI-01B — PostgreSQL

**Task priority:** P0.

**Implementation:** Blocked · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: Rust starter DATABASE_URL points to original roxifile database on the same host. Dedicated development and test roles/databases plus fail-closed config are proposed in a Desktop Commander review; not yet executed. No database migrations or database tests run. No commit.

- [ ] **ROXI-01B.01** Configure PostgreSQL connection.
- [ ] **ROXI-01B.02** Configure connection pooling.
- [ ] **ROXI-01B.03** Create a dedicated development database.
- [ ] **ROXI-01B.04** Use isolated test databases.
- [ ] **ROXI-01B.05** Configure migrations.
- [ ] **ROXI-01B.06** Enable required PostgreSQL extensions.
- [ ] **ROXI-01B.07** Establish UTC timestamp conventions.
- [ ] **ROXI-01B.08** Establish file-size and byte-offset conventions using appropriate integer types.

Do not connect destructive migrations to the original production or development database.

### ROXI-01C — Redis

**Task priority:** P0.

**Implementation:** Blocked · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: existing Redis 7.2.4 has active legacy keys; logical databases 14 and 15 were empty when checked. Isolated configuration is pending approved setup; Redis 8 and failure behavior remain unverified. No commit.

- [ ] **ROXI-01C.01** Configure cache.
- [ ] **ROXI-01C.02** Configure queues.
- [ ] **ROXI-01C.03** Configure distributed atomic locks.
- [ ] **ROXI-01C.04** Configure cache namespaces.
- [ ] **ROXI-01C.05** Configure environment isolation.
- [ ] **ROXI-01C.06** Verify Redis failure behavior.

### ROXI-01D — Frontend

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: existing React 19/Inertia 3/Tailwind 4 starter; npm run types:check and npm run build both passed, build transformed 646 modules (547 ms reported build). Strict TS is enabled. shadcn, Zustand, frontend tests and UI parity pending. No commit.

- [ ] **ROXI-01D.01** Establish React + Inertia.
- [x] **ROXI-01D.02** Configure TypeScript strict mode.
- [ ] **ROXI-01D.03** Configure Tailwind.
- [ ] **ROXI-01D.04** Configure shadcn/ui.
- [ ] **ROXI-01D.05** Configure Lucide icons.
- [ ] **ROXI-01D.06** Establish Zustand stores where required.
- [ ] **ROXI-01D.07** Configure frontend testing.
- [x] **ROXI-01D.08** Configure production asset builds.

### ROXI-01E — Native Laravel infrastructure

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Validate:

- [ ] **ROXI-01E.01** Service providers.
- [ ] **ROXI-01E.02** Dependency injection.
- [ ] **ROXI-01E.03** Models.
- [ ] **ROXI-01E.04** Policies.
- [ ] **ROXI-01E.05** Events.
- [ ] **ROXI-01E.06** Queues.
- [ ] **ROXI-01E.07** Workflows.
- [ ] **ROXI-01E.08** Scheduler.
- [ ] **ROXI-01E.09** Cache.
- [ ] **ROXI-01E.10** Atomic locks.
- [ ] **ROXI-01E.11** Reverb.
- [ ] **ROXI-01E.12** Notifications.
- [ ] **ROXI-01E.13** Mail.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-01-GATE.01** Application boots successfully.
- [ ] **ROXI-01-GATE.02** PostgreSQL and Redis integration works.
- [ ] **ROXI-01-GATE.03** Database migrations pass.
- [ ] **ROXI-01-GATE.04** React frontend builds.
- [ ] **ROXI-01-GATE.05** A native queue job executes.
- [ ] **ROXI-01-GATE.06** A native workflow executes and resumes correctly.
- [ ] **ROXI-01-GATE.07** Basic broadcasting works.
- [ ] **ROXI-01-GATE.08** Automated foundation tests pass.

---

## Phase 2 — Authentication, Identity and Application Security

**Priority:** P0.

Implement full parity with the original identity system.

### ROXI-02A — Authentication

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-02A.01** Registration.
- [ ] **ROXI-02A.02** Login.
- [ ] **ROXI-02A.03** Logout.
- [ ] **ROXI-02A.04** Password reset.
- [ ] **ROXI-02A.05** Remember-me behavior.
- [ ] **ROXI-02A.06** Session management.
- [ ] **ROXI-02A.07** Email verification.
- [ ] **ROXI-02A.08** Password confirmation.
- [ ] **ROXI-02A.09** Google social login.
- [ ] **ROXI-02A.10** User profiles.
- [ ] **ROXI-02A.11** Account settings.
- [ ] **ROXI-02A.12** Account suspension where applicable.
- [ ] **ROXI-02A.13** Passkey registration, authentication, management and step-up; audit Fortify/WebAuthn compatibility (legacy LEG-0307).
- [ ] **ROXI-02A.14** Two-factor authentication, recovery codes and account settings (legacy LEG-0307).

### ROXI-02B — Authorization

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel Rust policies.

Implement:

- [ ] **ROXI-02B.01** Administrator permissions.
- [ ] **ROXI-02B.02** Ordinary user permissions.
- [ ] **ROXI-02B.03** Resource ownership.
- [ ] **ROXI-02B.04** Storage connection ownership.
- [ ] **ROXI-02B.05** File permissions.
- [ ] **ROXI-02B.06** Folder permissions.
- [ ] **ROXI-02B.07** Workspace permissions.
- [ ] **ROXI-02B.08** Playlist permissions.
- [ ] **ROXI-02B.09** Sharing permissions.
- [ ] **ROXI-02B.10** Public grant permissions.
- [ ] **ROXI-02B.11** Scoped administrative actions.

Use reusable authorization-aware queries to prevent unauthorized rows from appearing in listings.

Apply authorization before pagination, counts, search, exports, or other resource disclosure.

Do not introduce an external authorization framework or the Authority package.

### ROXI-02C — Account security

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-02C.01** CSRF protection.
- [ ] **ROXI-02C.02** Rate limiting.
- [ ] **ROXI-02C.03** Session security.
- [ ] **ROXI-02C.04** Secure cookies.
- [ ] **ROXI-02C.05** Session revocation.
- [ ] **ROXI-02C.06** Sensitive-operation password confirmation.
- [ ] **ROXI-02C.07** Secure redirects.
- [ ] **ROXI-02C.08** Input validation.
- [ ] **ROXI-02C.09** Administrative audit logging.
- [ ] **ROXI-02C.10** Secure SMTP configuration and verification where supported.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-02-GATE.01** Authentication flow passes browser tests.
- [ ] **ROXI-02-GATE.02** Cross-user resource access is denied.
- [ ] **ROXI-02-GATE.03** Native policies protect all sensitive endpoints.
- [ ] **ROXI-02-GATE.04** Unauthorized records cannot appear in query results.
- [ ] **ROXI-02-GATE.05** Existing identity features are mapped and tested.

---

## Phase 3 — Native Rust Telegram Engine

**Priority:** P0. Critical feasibility gate.

This phase must establish whether Grammers can safely replace MadelineProto before implementing the full transfer architecture.

### ROXI-03A — Grammers audit

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Inspect:

- [ ] **ROXI-03A.01** Current library source.
- [ ] **ROXI-03A.02** Supported Telegram API layer.
- [ ] **ROXI-03A.03** Authentication.
- [ ] **ROXI-03A.04** Session persistence.
- [ ] **ROXI-03A.05** Async behavior.
- [ ] **ROXI-03A.06** Connection management.
- [ ] **ROXI-03A.07** Supported transport modes.
- [ ] **ROXI-03A.08** SOCKS5 support.
- [ ] **ROXI-03A.09** Data center routing.
- [ ] **ROXI-03A.10** Upload and download APIs.
- [ ] **ROXI-03A.11** Raw Telegram methods.
- [ ] **ROXI-03A.12** Error handling.
- [ ] **ROXI-03A.13** Flood-wait behavior.
- [ ] **ROXI-03A.14** Parallel request behavior.
- [ ] **ROXI-03A.15** Library maturity and compatibility.

Pin and document the evaluated dependency versions.

### ROXI-03B — Telegram authentication

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-03B.01** Phone number login.
- [ ] **ROXI-03B.02** OTP submission.
- [ ] **ROXI-03B.03** Telegram two-factor authentication.
- [ ] **ROXI-03B.04** Authorization status.
- [ ] **ROXI-03B.05** Session restoration.
- [ ] **ROXI-03B.06** Session logout.
- [ ] **ROXI-03B.07** Bot authentication.
- [ ] **ROXI-03B.08** Existing QR authentication if supported by the original application.
- [ ] **ROXI-03B.09** Multiple Telegram accounts.

### ROXI-03C — Connection types

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve support for the original connection models:

- [ ] **ROXI-03C.01** Personal Telegram connections.
- [ ] **ROXI-03C.02** Bot connections.
- [ ] **ROXI-03C.03** Shared Roxi storage connections.
- [ ] **ROXI-03C.04** Invite-based storage connections.
- [ ] **ROXI-03C.05** Multiple storage connections.
- [ ] **ROXI-03C.06** Connection-specific quotas and limits.

### ROXI-03D — Session management

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-03D.01** Persistent session storage.
- [ ] **ROXI-03D.02** Encrypted session secrets where required.
- [ ] **ROXI-03D.03** Session ownership.
- [ ] **ROXI-03D.04** Session registry.
- [ ] **ROXI-03D.05** Session lifecycle management.
- [ ] **ROXI-03D.06** Controlled startup.
- [ ] **ROXI-03D.07** Controlled shutdown.
- [ ] **ROXI-03D.08** Automatic reconnect.
- [ ] **ROXI-03D.09** Session invalidation.
- [ ] **ROXI-03D.10** Session recovery.
- [ ] **ROXI-03D.11** Session isolation between users.
- [ ] **ROXI-03D.12** Prevention of concurrent unauthorized session ownership.

Investigate the most suitable Grammers session backend.

Do not assume local SQLite session files are suitable as the sole authoritative solution for the target deployment.

A PostgreSQL-backed session adapter may be implemented if supported by verified Grammers extension points and justified by testing.

If local session persistence is selected, define durable storage, locking, backup, permissions, and recovery contracts.

### ROXI-03E — Telegram networking

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-03E.01** SOCKS5 proxies.
- [ ] **ROXI-03E.02** Proxy authentication.
- [ ] **ROXI-03E.03** Connection-specific proxy selection.
- [ ] **ROXI-03E.04** Proxy health monitoring.
- [ ] **ROXI-03E.05** Direct connection only when explicitly permitted.
- [ ] **ROXI-03E.06** Data center routing.
- [ ] **ROXI-03E.07** Authorized DC persistence.
- [ ] **ROXI-03E.08** Media DC handling.
- [ ] **ROXI-03E.09** Telegram migration error handling.
- [ ] **ROXI-03E.10** Controlled reconnect.
- [ ] **ROXI-03E.11** Network timeout classification.
- [ ] **ROXI-03E.12** HTTP CONNECT proxy support with optional authentication, preserving fail-closed routing (legacy LEG-0303).

Do not hardcode a Telegram DC in application logic.

Respect configured connection routing while handling legitimate Telegram DC migration requirements.

Preserve fail-closed behavior when a required proxy is unavailable.

Do not silently fall back to direct connections.

### ROXI-03F — Telegram operations

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement and verify:

- [ ] **ROXI-03F.01** Chat discovery.
- [ ] **ROXI-03F.02** Channel discovery.
- [ ] **ROXI-03F.03** User discovery where needed.
- [ ] **ROXI-03F.04** Dialog pagination.
- [ ] **ROXI-03F.05** Message retrieval.
- [ ] **ROXI-03F.06** Message history.
- [ ] **ROXI-03F.07** File discovery.
- [ ] **ROXI-03F.08** Document upload.
- [ ] **ROXI-03F.09** Document download.
- [ ] **ROXI-03F.10** Media metadata.
- [ ] **ROXI-03F.11** Message deletion.
- [ ] **ROXI-03F.12** File reference refresh.
- [ ] **ROXI-03F.13** Telegram error classification.
- [ ] **ROXI-03F.14** Flood-wait handling.

### ROXI-03G — Session compatibility

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate migration from existing MadelineProto sessions.

Do not assume session formats are interchangeable.

Determine:

- [ ] **ROXI-03G.01** Whether authorized session migration is technically possible.
- [ ] **ROXI-03G.02** Whether cryptographic authorization keys can be safely imported.
- [ ] **ROXI-03G.03** Whether reauthentication is necessary.
- [ ] **ROXI-03G.04** Whether Telegram account identity and existing file references remain usable.

Never expose actual authorization keys in logs or test output.

### ROXI-03H — Telegram live feasibility tests

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use dedicated, explicitly authorized test connections.

Test:

- [ ] **ROXI-03H.01** Small file upload/download.
- [ ] **ROXI-03H.02** Large file upload/download.
- [ ] **ROXI-03H.03** SHA-256 integrity.
- [ ] **ROXI-03H.04** Parallel operations.
- [ ] **ROXI-03H.05** Multiple accounts.
- [ ] **ROXI-03H.06** Proxy failures.
- [ ] **ROXI-03H.07** Connection recovery.
- [ ] **ROXI-03H.08** DC routing.
- [ ] **ROXI-03H.09** Worker termination.
- [ ] **ROXI-03H.10** Session restart.
- [ ] **ROXI-03H.11** Simultaneous media streaming and upload.

Do not use the owner's ordinary Telegram account for destructive or stress tests.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-03-GATE.01** Grammers authentication works.
- [ ] **ROXI-03-GATE.02** Persistent sessions survive restart.
- [ ] **ROXI-03-GATE.03** All required connection types have a verified implementation path.
- [ ] **ROXI-03-GATE.04** File upload and download preserve integrity.
- [ ] **ROXI-03-GATE.05** Concurrent Telegram operations work.
- [ ] **ROXI-03-GATE.06** Proxy isolation is preserved.
- [ ] **ROXI-03-GATE.07** Critical unsupported features are documented.
- [ ] **ROXI-03-GATE.08** Live test evidence exists.

Do not claim MadelineProto replacement is complete until this gate passes.

---

## Phase 4 — Storage Provider Architecture

**Priority:** P0.

Implement a provider-independent storage architecture.

Telegram must remain the initial primary provider, but it must no longer dictate the architecture of every file operation.

### ROXI-04A — Storage contracts

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Define typed storage interfaces for:

- [ ] **ROXI-04A.01** Upload.
- [ ] **ROXI-04A.02** Download.
- [ ] **ROXI-04A.03** Streaming.
- [ ] **ROXI-04A.04** Metadata retrieval.
- [ ] **ROXI-04A.05** Existence checks.
- [ ] **ROXI-04A.06** Deletion.
- [ ] **ROXI-04A.07** Copy.
- [ ] **ROXI-04A.08** Move where supported.
- [ ] **ROXI-04A.09** Verification.
- [ ] **ROXI-04A.10** Capability discovery.
- [ ] **ROXI-04A.11** Quota discovery where supported.

Use streaming interfaces rather than requiring complete files in memory.

### ROXI-04B — Provider capabilities

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Providers should explicitly declare supported capabilities.

For example:

- [ ] **ROXI-04B.01** Random access.
- [ ] **ROXI-04B.02** Range reads.
- [ ] **ROXI-04B.03** Multipart uploads.
- [ ] **ROXI-04B.04** Resumable uploads.
- [ ] **ROXI-04B.05** Server-side copy.
- [ ] **ROXI-04B.06** Native folders.
- [ ] **ROXI-04B.07** Native metadata.
- [ ] **ROXI-04B.08** Remote deletion.
- [ ] **ROXI-04B.09** Maximum object size.
- [ ] **ROXI-04B.10** Integrity verification.

Do not pretend every provider has identical semantics.

### ROXI-04C — Telegram provider

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Integrate Grammers through the storage provider contract.

Keep Telegram-specific message identifiers, file references, DC information, and locator metadata isolated from ordinary file management logic.

### ROXI-04D — Local and S3 storage

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel Storage where suitable.

Support:

- [ ] **ROXI-04D.01** Local filesystem storage.
- [ ] **ROXI-04D.02** Persistent application volumes.
- [ ] **ROXI-04D.03** S3-compatible storage.
- [ ] **ROXI-04D.04** Future MinIO compatibility.

Retain a unified application storage-provider interface.

### ROXI-04E — Future providers

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Create documented extension points for:

- [ ] **ROXI-04E.01** WebDAV.
- [ ] **ROXI-04E.02** SFTP.
- [ ] **ROXI-04E.03** Remote devices.
- [ ] **ROXI-04E.04** RoxiFile Mesh.
- [ ] **ROXI-04E.05** Additional cloud storage.

Do not implement speculative providers before core Telegram storage is stable.

---

## Phase 5 — Advanced Transfer Engine

**Priority:** P0. Core application infrastructure.

Reimplement the original transfer engine with native Rust concurrency and Laravel-native orchestration.

Preserve all proven requirements from the original FILE-10, D-series, E-series, F-series, and G-series roadmap.

### ROXI-05A — Transfer domain

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Define strongly typed:

- [ ] **ROXI-05A.01** Transfer identifiers.
- [ ] **ROXI-05A.02** Transfer generations.
- [ ] **ROXI-05A.03** Transfer direction.
- [ ] **ROXI-05A.04** Transfer state.
- [ ] **ROXI-05A.05** Byte offsets.
- [ ] **ROXI-05A.06** Part identifiers.
- [ ] **ROXI-05A.07** Checksums.
- [ ] **ROXI-05A.08** Retry classifications.
- [ ] **ROXI-05A.09** Cancellation state.
- [ ] **ROXI-05A.10** Transfer ownership.
- [ ] **ROXI-05A.11** Storage destinations.
- [ ] **ROXI-05A.12** Session ownership.

Use explicit state machines and exhaustive matching.

Prevent invalid transfer state transitions.

### ROXI-05B — Durable transfer state

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Store authoritative state in PostgreSQL.

Track:

- [ ] **ROXI-05B.01** Total expected bytes.
- [ ] **ROXI-05B.02** Committed ingress bytes.
- [ ] **ROXI-05B.03** Telegram-confirmed bytes.
- [ ] **ROXI-05B.04** Confirmed multipart ranges.
- [ ] **ROXI-05B.05** Transfer generation.
- [ ] **ROXI-05B.06** File identifier.
- [ ] **ROXI-05B.07** Part checksums.
- [ ] **ROXI-05B.08** Ownership leases.
- [ ] **ROXI-05B.09** Fencing tokens.
- [ ] **ROXI-05B.10** Retry state.
- [ ] **ROXI-05B.11** Cancellation state.
- [ ] **ROXI-05B.12** Finalization state.
- [ ] **ROXI-05B.13** Destination verification.
- [ ] **ROXI-05B.14** Spool lifecycle.

Use Redis only for caching, wake-ups, and coordination.

### ROXI-05C — Native asynchronous pipeline

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use Tokio and appropriate streaming abstractions.

Required capabilities:

- [ ] **ROXI-05C.01** Bounded memory.
- [ ] **ROXI-05C.02** Bounded channels.
- [ ] **ROXI-05C.03** Bounded task concurrency.
- [ ] **ROXI-05C.04** Async file reads and writes.
- [ ] **ROXI-05C.05** Streaming byte processing.
- [ ] **ROXI-05C.06** Backpressure.
- [ ] **ROXI-05C.07** Cancellation propagation.
- [ ] **ROXI-05C.08** Controlled shutdown.
- [ ] **ROXI-05C.09** Resource cleanup.
- [ ] **ROXI-05C.10** Fair scheduling.

Never load a multi-gigabyte file entirely into RAM.

### ROXI-05D — Native Laravel orchestration

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate and use:

- [ ] **ROXI-05D.01** Laravel Queues.
- [ ] **ROXI-05D.02** Laravel Workflows.
- [ ] **ROXI-05D.03** Laravel Atomic Locks.
- [ ] **ROXI-05D.04** Laravel Events.
- [ ] **ROXI-05D.05** Laravel Ticks.
- [ ] **ROXI-05D.06** Laravel Scheduler.

Use durable workflows for suitable logical operations, such as:

- [ ] **ROXI-05D.07** Transfer initialization.
- [ ] **ROXI-05D.08** Transfer completion.
- [ ] **ROXI-05D.09** Destination verification.
- [ ] **ROXI-05D.10** Recovery orchestration.
- [ ] **ROXI-05D.11** File copying.
- [ ] **ROXI-05D.12** Storage migration.
- [ ] **ROXI-05D.13** Cleanup.

Do not create a separate queue job or durable workflow step for every small Telegram part unless benchmarks justify it.

Keep high-frequency data transfer inside an efficient bounded asynchronous engine.

Persist the required checkpoints independently.

### ROXI-05E — Ownership and fencing

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-05E.01** Session ownership.
- [ ] **ROXI-05E.02** Transfer ownership.
- [ ] **ROXI-05E.03** Renewable leases.
- [ ] **ROXI-05E.04** Fencing generations.
- [ ] **ROXI-05E.05** Worker heartbeats.
- [ ] **ROXI-05E.06** Stale ownership detection.
- [ ] **ROXI-05E.07** Controlled ownership handoff.
- [ ] **ROXI-05E.08** Graceful shutdown.
- [ ] **ROXI-05E.09** Crash recovery.

Use native Laravel Atomic Locks where suitable.

Do not assume an expired distributed lock proves that an old worker or remote Telegram request has stopped.

Use durable fencing for critical state changes.

Prevent stale workers from publishing files or modifying current transfer state.

### ROXI-05F — Retry and failure handling

**Task priority:** P0. Core application infrastructure.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Classify:

- [ ] **ROXI-05F.01** Network interruptions.
- [ ] **ROXI-05F.02** Proxy failures.
- [ ] **ROXI-05F.03** Temporary Telegram failures.
- [ ] **ROXI-05F.04** Flood waits.
- [ ] **ROXI-05F.05** Authentication failures.
- [ ] **ROXI-05F.06** Invalid sessions.
- [ ] **ROXI-05F.07** Invalid file references.
- [ ] **ROXI-05F.08** DC migrations.
- [ ] **ROXI-05F.09** Expired multipart data.
- [ ] **ROXI-05F.10** Disk failures.
- [ ] **ROXI-05F.11** Database failures.
- [ ] **ROXI-05F.12** Redis failures.
- [ ] **ROXI-05F.13** Cancellation.

Implement:

- [ ] **ROXI-05F.14** Bounded retry budgets.
- [ ] **ROXI-05F.15** Exponential backoff.
- [ ] **ROXI-05F.16** Jitter.
- [ ] **ROXI-05F.17** Flood-wait-aware scheduling.
- [ ] **ROXI-05F.18** Retry countdowns.
- [ ] **ROXI-05F.19** Controlled reconnect.
- [ ] **ROXI-05F.20** Safe manual retry.
- [ ] **ROXI-05F.21** Durable recovery.

Avoid uncontrolled retry loops.

---

## Phase 6 — Native TUS Resumable Upload

**Priority:** P0.

Implement TUS inside the Laravel Rust application.

Do not introduce a separate tusd service unless native integration proves unsuitable.

Use native Laravel routing, middleware, authentication, validation, and streaming facilities.

### ROXI-06A — TUS protocol

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support required TUS 1.0 operations:

- [ ] **ROXI-06A.01** OPTIONS.
- [ ] **ROXI-06A.02** POST.
- [ ] **ROXI-06A.03** HEAD.
- [ ] **ROXI-06A.04** PATCH.
- [ ] **ROXI-06A.05** DELETE.

Implement applicable protocol extensions:

- [ ] **ROXI-06A.06** Creation.
- [ ] **ROXI-06A.07** Expiration.
- [ ] **ROXI-06A.08** Termination.
- [ ] **ROXI-06A.09** Checksums.

Support only extensions that are fully implemented and tested.

Advertise accurate TUS capabilities.

### ROXI-06B — Persistent spool

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-06B.01** Private spool storage.
- [ ] **ROXI-06B.02** Quota reservation.
- [ ] **ROXI-06B.03** Per-user limits.
- [ ] **ROXI-06B.04** Global spool limits.
- [ ] **ROXI-06B.05** Disk-space checks.
- [ ] **ROXI-06B.06** Exclusive writer coordination.
- [ ] **ROXI-06B.07** Committed byte offsets.
- [ ] **ROXI-06B.08** Partial-write recovery.
- [ ] **ROXI-06B.09** Uncommitted-tail recovery.
- [ ] **ROXI-06B.10** Durable writes.
- [ ] **ROXI-06B.11** Safe cleanup.
- [ ] **ROXI-06B.12** Crash-safe retirement.

The confirmed TUS offset must never exceed durably committed bytes.

Define a recovery protocol for consistency between PostgreSQL state and filesystem contents.

### ROXI-06C — Simultaneous browser and Telegram upload

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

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

- [ ] **ROXI-06C.01** Browser to RoxiFile.
- [ ] **ROXI-06C.02** RoxiFile to Telegram.

Apply backpressure when Telegram is slower than ingress.

### ROXI-06D — Protected uploads

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve the original encrypted upload contract.

Support:

- [ ] **ROXI-06D.01** Exact ciphertext registration.
- [ ] **ROXI-06D.02** Existing encrypted headers.
- [ ] **ROXI-06D.03** Expected ciphertext size.
- [ ] **ROXI-06D.04** Whole-file ciphertext checksum.
- [ ] **ROXI-06D.05** Per-request checksums.
- [ ] **ROXI-06D.06** Resume with identical ciphertext.
- [ ] **ROXI-06D.07** Opaque protected metadata.
- [ ] **ROXI-06D.08** Secure spool storage.

Do not persist plaintext user encryption keys.

Do not decrypt end-to-end encrypted uploads on the server.

### ROXI-06E — TUS recovery

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Test:

- [ ] **ROXI-06E.01** Browser disconnect.
- [ ] **ROXI-06E.02** Browser restart.
- [ ] **ROXI-06E.03** Network interruption.
- [ ] **ROXI-06E.04** Partial PATCH failure.
- [ ] **ROXI-06E.05** Duplicate PATCH.
- [ ] **ROXI-06E.06** Concurrent PATCH.
- [ ] **ROXI-06E.07** Offset conflict.
- [ ] **ROXI-06E.08** Application restart.
- [ ] **ROXI-06E.09** Database outage.
- [ ] **ROXI-06E.10** Disk exhaustion.
- [ ] **ROXI-06E.11** Expired upload.
- [ ] **ROXI-06E.12** Cancelled upload.
- [ ] **ROXI-06E.13** Corrupted spool.

---

## Phase 7 — Parallel and Adaptive Telegram Transfers

**Priority:** P0.

### ROXI-07A — Low-level multipart upload

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate and implement safe low-level Telegram multipart operations through Grammers.

Preserve:

- [ ] **ROXI-07A.01** Stable file identifiers.
- [ ] **ROXI-07A.02** Stable part numbering.
- [ ] **ROXI-07A.03** Per-part checksums.
- [ ] **ROXI-07A.04** Durable acknowledgements.
- [ ] **ROXI-07A.05** Transfer generations.
- [ ] **ROXI-07A.06** Explicit finalization.

Use Telegram's supported part sizes and file limits.

Verify these against the current Telegram API instead of relying on outdated constants.

### ROXI-07B — Parallel part upload

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support configurable concurrency at:

- [ ] **ROXI-07B.01** Global level.
- [ ] **ROXI-07B.02** Account level.
- [ ] **ROXI-07B.03** Storage connection level.
- [ ] **ROXI-07B.04** Transfer level.
- [ ] **ROXI-07B.05** Data center level where useful.

Investigate fixed concurrency widths such as 1, 2, 4, and 8.

Treat these as benchmark candidates, not assumed optimal settings.

Avoid unbounded task creation.

Maintain bounded memory regardless of file size.

### ROXI-07C — Durable part ledger

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-07C.01** Out-of-order acknowledgements.
- [ ] **ROXI-07C.02** Contiguous acknowledged progress.
- [ ] **ROXI-07C.03** Missing part detection.
- [ ] **ROXI-07C.04** Uncertain part replay.
- [ ] **ROXI-07C.05** Generation changes.
- [ ] **ROXI-07C.06** Part expiration recovery.
- [ ] **ROXI-07C.07** Duplicate prevention.

Preserve the spool until safe finalization.

Do not assume Telegram permanently retains uploaded temporary parts.

If acknowledged parts expire, safely replay or restart the Telegram upload from retained source data.

### ROXI-07D — Adaptive concurrency

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

After fixed concurrency is validated, investigate adaptive concurrency based on:

- [ ] **ROXI-07D.01** Throughput.
- [ ] **ROXI-07D.02** Request latency.
- [ ] **ROXI-07D.03** Flood waits.
- [ ] **ROXI-07D.04** Retry rates.
- [ ] **ROXI-07D.05** Proxy health.
- [ ] **ROXI-07D.06** Account load.
- [ ] **ROXI-07D.07** Available memory.
- [ ] **ROXI-07D.08** Pending spool size.
- [ ] **ROXI-07D.09** Concurrent playback latency.

Keep adaptive behavior bounded.

Provide a sequential fallback.

### ROXI-07E — Download concurrency

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-07E.01** Concurrent ranged downloading where supported.
- [ ] **ROXI-07E.02** Ordered byte delivery.
- [ ] **ROXI-07E.03** Bounded buffering.
- [ ] **ROXI-07E.04** Download cancellation.
- [ ] **ROXI-07E.05** Integrity verification.
- [ ] **ROXI-07E.06** Resume behavior.
- [ ] **ROXI-07E.07** HTTP Range integration.

### ROXI-07F — Quality of service

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Ensure large uploads do not make music playback or ordinary file browsing unusable.

Investigate:

- [ ] **ROXI-07F.01** Per-account concurrency limits.
- [ ] **ROXI-07F.02** Priority queues.
- [ ] **ROXI-07F.03** Fair scheduling.
- [ ] **ROXI-07F.04** Reserved playback capacity.
- [ ] **ROXI-07F.05** Interactive request prioritization.
- [ ] **ROXI-07F.06** Bulk-transfer throttling.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-07-GATE.01** Parallel uploads preserve exact file integrity.
- [ ] **ROXI-07-GATE.02** Memory remains bounded.
- [ ] **ROXI-07-GATE.03** Browser upload and Telegram upload overlap.
- [ ] **ROXI-07-GATE.04** Interrupted transfers recover correctly.
- [ ] **ROXI-07-GATE.05** Sequential fallback works.
- [ ] **ROXI-07-GATE.06** Concurrent playback remains responsive.
- [ ] **ROXI-07-GATE.07** Real A/B benchmark evidence exists.

---

## Phase 8 — Recovery, Finalization and Destination Verification

**Priority:** P0.

Reimplement the original D-series recovery and verification requirements.

### ROXI-08A — Crash recovery

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support recovery from:

- [ ] **ROXI-08A.01** HTTP process termination.
- [ ] **ROXI-08A.02** Transfer worker termination.
- [ ] **ROXI-08A.03** Full application restart.
- [ ] **ROXI-08A.04** Redis restart.
- [ ] **ROXI-08A.05** Database reconnect.
- [ ] **ROXI-08A.06** Host restart where durable storage survives.
- [ ] **ROXI-08A.07** Lost wake-up events.
- [ ] **ROXI-08A.08** Expired leases.
- [ ] **ROXI-08A.09** Interrupted Telegram requests.

### ROXI-08B — Proxy switching during active transfer

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support controlled proxy changes.

Define:

- [ ] **ROXI-08B.01** Existing connection drain behavior.
- [ ] **ROXI-08B.02** Cancellation behavior.
- [ ] **ROXI-08B.03** Session ownership handoff.
- [ ] **ROXI-08B.04** In-flight request settlement.
- [ ] **ROXI-08B.05** Transfer checkpoint preservation.
- [ ] **ROXI-08B.06** Reconnect verification.
- [ ] **ROXI-08B.07** Safe transfer continuation.

Do not assume a proxy can be swapped underneath an existing authenticated connection without reconnecting.

### ROXI-08C — Finalization

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Finalize only after:

- [ ] **ROXI-08C.01** Complete ingress.
- [ ] **ROXI-08C.02** Integrity verification.
- [ ] **ROXI-08C.03** Required Telegram parts acknowledged.
- [ ] **ROXI-08C.04** Active transfer generation verified.
- [ ] **ROXI-08C.05** Authorization revalidated where required.
- [ ] **ROXI-08C.06** Cancellation state checked.
- [ ] **ROXI-08C.07** Destination readiness confirmed.

Use stable Telegram request identifiers where supported.

Prevent duplicate Telegram messages and duplicate local metadata records.

Reconcile ambiguous outcomes when Telegram succeeds but local persistence fails.

### ROXI-08D — Supervised destination verification

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Verify the uploaded destination using suitable Telegram operations.

Validate:

- [ ] **ROXI-08D.01** Expected destination.
- [ ] **ROXI-08D.02** Expected account.
- [ ] **ROXI-08D.03** Expected message.
- [ ] **ROXI-08D.04** File metadata.
- [ ] **ROXI-08D.05** Size.
- [ ] **ROXI-08D.06** Remote reference.
- [ ] **ROXI-08D.07** Integrity where feasible.

Do not declare success solely because a multipart upload request returned successfully.

Distinguish metadata verification from full downloaded checksum verification.

### ROXI-08E — Spool retirement

**Task priority:** P0.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Delete temporary bytes only after:

- [ ] **ROXI-08E.01** Durable success.
- [ ] **ROXI-08E.02** Verified safe cancellation.
- [ ] **ROXI-08E.03** Explicit safe expiration.
- [ ] **ROXI-08E.04** Another documented retirement condition.

Prevent premature deletion.

Implement orphan spool recovery and reconciliation.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-08-GATE.01** Worker crash tests pass.
- [ ] **ROXI-08-GATE.02** Uncertain Telegram outcomes reconcile safely.
- [ ] **ROXI-08-GATE.03** Duplicate publication is prevented under tested failure modes.
- [ ] **ROXI-08-GATE.04** Spool cleanup is safe.
- [ ] **ROXI-08-GATE.05** Failed verification cannot become successful publication.

---

## Phase 9 — Proxy Monitoring and Network Diagnostics

**Priority:** P0/P1.

Preserve and improve the original multi-layer proxy diagnostics.

### ROXI-09A — Proxy management and diagnostics

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-03D–03E; Phase 05 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-09A.01** Proxy CRUD.
- [ ] **ROXI-09A.02** Proxy authentication.
- [ ] **ROXI-09A.03** Proxy assignment.
- [ ] **ROXI-09A.04** Proxy status.
- [ ] **ROXI-09A.05** Connection-specific routing.
- [ ] **ROXI-09A.06** Probe history.
- [ ] **ROXI-09A.07** Probe scheduling.
- [ ] **ROXI-09A.08** Administrative diagnostics.

Support diagnostic layers where relevant:

- [ ] **ROXI-09A.09** Local proxy listener TCP connectivity.
- [ ] **ROXI-09A.10** SOCKS5 handshake.
- [ ] **ROXI-09A.11** Telegram DC connectivity.
- [ ] **ROXI-09A.12** MTProto protocol-level response.
- [ ] **ROXI-09A.13** Telegram API connectivity.
- [ ] **ROXI-09A.14** Fixed external HTTPS destinations.
- [ ] **ROXI-09A.15** DNS resolution.
- [ ] **ROXI-09A.16** DNS-over-HTTPS where appropriate.
- [ ] **ROXI-09A.17** Local gateway availability.
- [ ] **ROXI-09A.18** TCP retransmission diagnostics where available.

### ROXI-09B — Probe evidence and scheduling

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-03D–03E; Phase 05 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel Ticks, Scheduler, Queues, Cache, and Events where appropriate.

Record:

- [ ] **ROXI-09B.01** Probe timestamps.
- [ ] **ROXI-09B.02** Duration.
- [ ] **ROXI-09B.03** Result.
- [ ] **ROXI-09B.04** Failure classification.
- [ ] **ROXI-09B.05** Destination.
- [ ] **ROXI-09B.06** Route identity.
- [ ] **ROXI-09B.07** Recent availability history.

Do not expose proxy passwords, account authorization keys, or sensitive routing credentials.

A successful connectivity probe must not be treated as proof of sustained transfer throughput.

---

## Phase 10 — Core File Manager

**Priority:** P0/P1.

Implement complete feature parity with the original file manager.

### ROXI-10A — Files and folders

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-10A.01** Virtual nested folders.
- [ ] **ROXI-10A.02** Folder creation.
- [ ] **ROXI-10A.03** File listing.
- [ ] **ROXI-10A.04** File upload.
- [ ] **ROXI-10A.05** File download.
- [ ] **ROXI-10A.06** Rename.
- [ ] **ROXI-10A.07** Move.
- [ ] **ROXI-10A.08** Copy.
- [ ] **ROXI-10A.09** Bulk operations.
- [ ] **ROXI-10A.10** Trash.
- [ ] **ROXI-10A.11** Restore.
- [ ] **ROXI-10A.12** Permanent deletion.
- [ ] **ROXI-10A.13** Breadcrumbs.
- [ ] **ROXI-10A.14** Folder navigation.
- [ ] **ROXI-10A.15** File selection.
- [ ] **ROXI-10A.16** Multi-selection.
- [ ] **ROXI-10A.17** Context menus.
- [ ] **ROXI-10A.18** Drag and drop.
- [ ] **ROXI-10A.19** Keyboard shortcuts.

### ROXI-10B — Metadata

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-10B.01** Filename.
- [ ] **ROXI-10B.02** MIME type.
- [ ] **ROXI-10B.03** Size.
- [ ] **ROXI-10B.04** Extension.
- [ ] **ROXI-10B.05** Timestamps.
- [ ] **ROXI-10B.06** Storage provider.
- [ ] **ROXI-10B.07** Storage connection.
- [ ] **ROXI-10B.08** Content checksum.
- [ ] **ROXI-10B.09** Encryption status.
- [ ] **ROXI-10B.10** Custom metadata.
- [ ] **ROXI-10B.11** File properties.

### ROXI-10C — Preview

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support existing preview capabilities for:

- [ ] **ROXI-10C.01** Images.
- [ ] **ROXI-10C.02** Audio.
- [ ] **ROXI-10C.03** Video.
- [ ] **ROXI-10C.04** PDF.
- [ ] **ROXI-10C.05** Text.
- [ ] **ROXI-10C.06** Supported document formats.

Implement safe HTTP response headers and MIME handling.

Prevent unsafe active content from executing in the application's trusted origin.

### ROXI-10D — File operations

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Ensure operations preserve:

- [ ] **ROXI-10D.01** Ownership.
- [ ] **ROXI-10D.02** Authorization.
- [ ] **ROXI-10D.03** Folder hierarchy.
- [ ] **ROXI-10D.04** Storage identity.
- [ ] **ROXI-10D.05** Encryption restrictions.
- [ ] **ROXI-10D.06** Sharing restrictions.
- [ ] **ROXI-10D.07** Metadata consistency.
- [ ] **ROXI-10D.08** Quota accounting.

Use transactions and workflows where appropriate.

### ROXI-10E — Advanced file features

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement or retain roadmap coverage for:

- [ ] **ROXI-10E.01** File versioning.
- [ ] **ROXI-10E.02** Duplicate detection.
- [ ] **ROXI-10E.03** Favorites.
- [ ] **ROXI-10E.04** Stars.
- [ ] **ROXI-10E.05** Pins.
- [ ] **ROXI-10E.06** Bulk metadata updates.
- [ ] **ROXI-10E.07** Storage reconciliation.
- [ ] **ROXI-10E.08** File recovery.

---

## Phase 11 — Transfer Manager UI

**Priority:** P0/P1.

Reimplement the existing transfer manager in React.

Preserve all completed and planned FILE-10E functionality.

### ROXI-11A — Transfer panel

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-11A.01** Compact interface.
- [ ] **ROXI-11A.02** Collapsible panel.
- [ ] **ROXI-11A.03** Responsive layout.
- [ ] **ROXI-11A.04** Desktop and mobile support.
- [ ] **ROXI-11A.05** Light and dark themes.
- [ ] **ROXI-11A.06** Persian and English.
- [ ] **ROXI-11A.07** RTL and LTR.

Separate:

- [ ] **ROXI-11A.08** Active transfers.
- [ ] **ROXI-11A.09** Queued transfers.
- [ ] **ROXI-11A.10** Completed transfers.
- [ ] **ROXI-11A.11** Failed transfers.
- [ ] **ROXI-11A.12** Cancelled transfers.

### ROXI-11B — Dual progress monitoring

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Display independently:

- [ ] **ROXI-11B.01** Browser upload progress.
- [ ] **ROXI-11B.02** Telegram upload progress.
- [ ] **ROXI-11B.03** Browser upload speed.
- [ ] **ROXI-11B.04** Telegram upload speed.
- [ ] **ROXI-11B.05** Confirmed bytes.
- [ ] **ROXI-11B.06** Backlog size.
- [ ] **ROXI-11B.07** ETA.
- [ ] **ROXI-11B.08** Retry countdown.
- [ ] **ROXI-11B.09** Active part count.
- [ ] **ROXI-11B.10** Configured concurrency.
- [ ] **ROXI-11B.11** Effective concurrency.
- [ ] **ROXI-11B.12** Transfer state.
- [ ] **ROXI-11B.13** Verification state.

### ROXI-11C — Transfer controls

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-11C.01** Pause.
- [ ] **ROXI-11C.02** Resume.
- [ ] **ROXI-11C.03** Cancel.
- [ ] **ROXI-11C.04** Retry.
- [ ] **ROXI-11C.05** Queue management.
- [ ] **ROXI-11C.06** Safe cancellation outcomes.
- [ ] **ROXI-11C.07** Manual recovery.
- [ ] **ROXI-11C.08** Transfer details.
- [ ] **ROXI-11C.09** Completed transfer history.

Distinguish pausing browser ingress from stopping downstream Telegram transfer work.

Expose only actions that the backend can safely perform.

### ROXI-11D — Real-time updates

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel broadcasting and Reverb when suitable.

Use Laravel Echo in React.

Coalesce high-frequency progress events.

Do not broadcast an event for every tiny byte range.

Implement reconnect and state resynchronization.

The WebSocket channel must not be the authoritative transfer state.

Use authenticated snapshots to recover after disconnect.

### ROXI-11E — Notifications

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-11E.01** Completion notifications.
- [ ] **ROXI-11E.02** Failure notifications.
- [ ] **ROXI-11E.03** Retry status.
- [ ] **ROXI-11E.04** Browser notifications where permitted.
- [ ] **ROXI-11E.05** Notification deduplication.

---

## Phase 12 — Tags, Smart Folders and Search

**Priority:** P1.

Preserve existing advanced organization features.

### ROXI-12A — Tags

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-12A.01** File tags.
- [ ] **ROXI-12A.02** Folder tags.
- [ ] **ROXI-12A.03** Music tags.
- [ ] **ROXI-12A.04** Playlist tags.
- [ ] **ROXI-12A.05** Tag categories.
- [ ] **ROXI-12A.06** Tag hierarchy.
- [ ] **ROXI-12A.07** Aliases.
- [ ] **ROXI-12A.08** Tag merging.
- [ ] **ROXI-12A.09** Bulk assignment.
- [ ] **ROXI-12A.10** Bulk removal.
- [ ] **ROXI-12A.11** Tag Explorer.
- [ ] **ROXI-12A.12** Duplicate cleanup.
- [ ] **ROXI-12A.13** AND/OR/NOT matching.

### ROXI-12B — Smart folders

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-12B.01** Saved conditions.
- [ ] **ROXI-12B.02** Dynamic folder contents.
- [ ] **ROXI-12B.03** Advanced query builder.
- [ ] **ROXI-12B.04** Reusable saved searches.
- [ ] **ROXI-12B.05** Nested conditions.
- [ ] **ROXI-12B.06** Metadata filters.
- [ ] **ROXI-12B.07** Tag filters.
- [ ] **ROXI-12B.08** Date filters.
- [ ] **ROXI-12B.09** File size filters.
- [ ] **ROXI-12B.10** Storage filters.

### ROXI-12C — Search

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Prefer native Laravel Search where appropriate.

Use PostgreSQL capabilities for:

- [ ] **ROXI-12C.01** Filename search.
- [ ] **ROXI-12C.02** Fuzzy search.
- [ ] **ROXI-12C.03** Trigram indexing.
- [ ] **ROXI-12C.04** Full-text search.
- [ ] **ROXI-12C.05** Metadata filtering.
- [ ] **ROXI-12C.06** Tag queries.
- [ ] **ROXI-12C.07** Music search.

Use pgvector for semantic search when implemented.

Avoid introducing a separate search service without measured need.

### ROXI-12D — Protected metadata

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Ensure encrypted metadata is not exposed through server-side indexing, search, logs, or analytics.

Preserve client-side search semantics for metadata that the server is not authorized to decrypt.

---

## Phase 13 — Offline Storage and Browser Filesystem

**Priority:** P1.

Reuse existing framework-independent TypeScript modules whenever safe and practical.

Do not rewrite tested browser infrastructure solely because the UI is changing from Vue to React.

### ROXI-13A — Browser storage architecture

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-13A.01** OPFS.
- [ ] **ROXI-13A.02** IndexedDB.
- [ ] **ROXI-13A.03** File System Access API.
- [ ] **ROXI-13A.04** Browser storage capability detection.
- [ ] **ROXI-13A.05** Local filesystem drivers.
- [ ] **ROXI-13A.06** Mixed storage drivers.
- [ ] **ROXI-13A.07** Offline catalogs.
- [ ] **ROXI-13A.08** Storage preferences.

### ROXI-13B — Offline file operations

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-13B.01** Download for offline access.
- [ ] **ROXI-13B.02** Offline file availability.
- [ ] **ROXI-13B.03** Offline media playback.
- [ ] **ROXI-13B.04** File verification.
- [ ] **ROXI-13B.05** Local copy management.
- [ ] **ROXI-13B.06** Local storage budgets.
- [ ] **ROXI-13B.07** Quota management.
- [ ] **ROXI-13B.08** Pinning.
- [ ] **ROXI-13B.09** Selective offline synchronization.

### ROXI-13C — Reconciliation

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-13C.01** File fingerprints.
- [ ] **ROXI-13C.02** Missing file detection.
- [ ] **ROXI-13C.03** Metadata reconciliation.
- [ ] **ROXI-13C.04** Recovery manifests.
- [ ] **ROXI-13C.05** Storage driver migration.
- [ ] **ROXI-13C.06** Verified copy migration.
- [ ] **ROXI-13C.07** Orphan cleanup.

### ROXI-13D — TUS offline recovery

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve:

- [ ] **ROXI-13D.01** Exact-source recovery.
- [ ] **ROXI-13D.02** OPFS staging.
- [ ] **ROXI-13D.03** IndexedDB recovery metadata.
- [ ] **ROXI-13D.04** Account-scoped namespaces.
- [ ] **ROXI-13D.05** Installation-scoped namespaces.
- [ ] **ROXI-13D.06** Web Locks.
- [ ] **ROXI-13D.07** Multi-tab coordination.
- [ ] **ROXI-13D.08** Cancellable checksum workers.
- [ ] **ROXI-13D.09** In-place OPFS adoption.
- [ ] **ROXI-13D.10** Prevention of redundant file copies.
- [ ] **ROXI-13D.11** Logout retention policies.
- [ ] **ROXI-13D.12** Scoped erasure.

### ROXI-13E — Large-file performance

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Test representative files at:

- [ ] **ROXI-13E.01** 16 MiB.
- [ ] **ROXI-13E.02** 64 MiB.
- [ ] **ROXI-13E.03** 100 MiB.
- [ ] **ROXI-13E.04** 200 MiB.
- [ ] **ROXI-13E.05** Larger sizes where browser quotas and test environments permit.

Measure memory, processing time, storage writes, duplicate staging, and recovery behavior.

Preserve existing performance improvements from the original project.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-13-GATE.01** Offline files remain accessible after browser restart.
- [ ] **ROXI-13-GATE.02** Catalog recovery works.
- [ ] **ROXI-13-GATE.03** Cross-account isolation is enforced.
- [ ] **ROXI-13-GATE.04** Native picker behavior is tested.
- [ ] **ROXI-13-GATE.05** Chromium and Firefox tests pass.
- [ ] **ROXI-13-GATE.06** Unsupported browser capabilities degrade safely.

---

## Phase 14 — Client-Side Encryption and Protected Storage

**Priority:** P0 security / P1 feature delivery.

This phase must preserve the original application's cryptographic compatibility and threat boundaries.

### ROXI-14A — Encryption protocol audit

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Inspect the complete existing encryption implementation.

Document:

- [ ] **ROXI-14A.01** ROXIF001 format.
- [ ] **ROXI-14A.02** Header structure.
- [ ] **ROXI-14A.03** Chunk authentication.
- [ ] **ROXI-14A.04** AES-GCM usage.
- [ ] **ROXI-14A.05** Key derivation.
- [ ] **ROXI-14A.06** HKDF usage.
- [ ] **ROXI-14A.07** Ciphertext layout.
- [ ] **ROXI-14A.08** Metadata protection.
- [ ] **ROXI-14A.09** Device key storage.
- [ ] **ROXI-14A.10** Recovery behavior.
- [ ] **ROXI-14A.11** Existing cryptographic test vectors.

### ROXI-14B — Encryption compatibility

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve the existing encrypted file format unless a reviewed migration is explicitly justified.

Existing ciphertext must remain decryptable using the appropriate existing keys and authorized client-side implementation.

Reuse tested framework-independent Web Crypto modules.

### ROXI-14C — Encryption modes

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve original supported modes, including:

- [ ] **ROXI-14C.01** Unencrypted files.
- [ ] **ROXI-14C.02** Encrypted file contents.
- [ ] **ROXI-14C.03** Encrypted contents and metadata.

### ROXI-14D — Server-side boundaries

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

The Rust backend must not:

- [ ] **ROXI-14D.01** Receive plaintext user master keys.
- [ ] **ROXI-14D.02** Persist plaintext file keys.
- [ ] **ROXI-14D.03** Decrypt protected file contents for convenience.
- [ ] **ROXI-14D.04** Index protected metadata without authorization.
- [ ] **ROXI-14D.05** Log cryptographic secrets.
- [ ] **ROXI-14D.06** Silently downgrade encrypted uploads.

Use native Laravel encryption for server-managed secrets.

Keep server-managed encryption separate from user-owned end-to-end encryption.

### ROXI-14E — Device identity

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve and validate:

- [ ] **ROXI-14E.01** Sharing device registration.
- [ ] **ROXI-14E.02** Device fingerprints.
- [ ] **ROXI-14E.03** Non-extractable browser keys.
- [ ] **ROXI-14E.04** Proof of possession.
- [ ] **ROXI-14E.05** Trusted recipients.
- [ ] **ROXI-14E.06** Key rotation.
- [ ] **ROXI-14E.07** Device revocation.
- [ ] **ROXI-14E.08** Local private key lifecycle.

### ROXI-14F — Security validation

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-14F.01** Existing test vectors.
- [ ] **ROXI-14F.02** Cross-implementation compatibility.
- [ ] **ROXI-14F.03** Corrupted ciphertext.
- [ ] **ROXI-14F.04** Modified headers.
- [ ] **ROXI-14F.05** Invalid tags.
- [ ] **ROXI-14F.06** Truncated chunks.
- [ ] **ROXI-14F.07** Wrong keys.
- [ ] **ROXI-14F.08** Wrong recipients.
- [ ] **ROXI-14F.09** Cross-account isolation.
- [ ] **ROXI-14F.10** Browser restart.
- [ ] **ROXI-14F.11** Interrupted encrypted transfer.

Do not design a new cryptographic protocol merely because the backend language changes.

---

## Phase 15 — Sharing, Grants and Workspaces

**Priority:** P1.

Use native Laravel policies and domain-specific authorization services.

### ROXI-15A — Sharing links

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-15A.01** Public links.
- [ ] **ROXI-15A.02** Private links.
- [ ] **ROXI-15A.03** Password protection.
- [ ] **ROXI-15A.04** Expiration.
- [ ] **ROXI-15A.05** Download limits.
- [ ] **ROXI-15A.06** Revocation.
- [ ] **ROXI-15A.07** Verified-account recipients.
- [ ] **ROXI-15A.08** Share management.
- [ ] **ROXI-15A.09** Shared by me.
- [ ] **ROXI-15A.10** Shared with me.

Usage-limited grants must be enforced atomically.

### ROXI-15B — Workspaces

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve the original workspace model and role hierarchy.

Support:

- [ ] **ROXI-15B.01** Workspace members.
- [ ] **ROXI-15B.02** Role assignments.
- [ ] **ROXI-15B.03** Delegated uploads.
- [ ] **ROXI-15B.04** File access.
- [ ] **ROXI-15B.05** File editing.
- [ ] **ROXI-15B.06** Member management.
- [ ] **ROXI-15B.07** Comments.
- [ ] **ROXI-15B.08** Activity history.
- [ ] **ROXI-15B.09** Unread indicators.
- [ ] **ROXI-15B.10** Workspace invitations.

### ROXI-15C — File requests

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support public upload-only requests with:

- [ ] **ROXI-15C.01** Expiration.
- [ ] **ROXI-15C.02** Password protection.
- [ ] **ROXI-15C.03** Upload quotas.
- [ ] **ROXI-15C.04** Submission limits.
- [ ] **ROXI-15C.05** Scoped authorization.
- [ ] **ROXI-15C.06** Private receipts.
- [ ] **ROXI-15C.07** Submission tracking.

### ROXI-15D — Save to personal library

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Allow authorized users to save independent copies of shared files.

Preserve:

- [ ] **ROXI-15D.01** Source authorization.
- [ ] **ROXI-15D.02** Destination authorization.
- [ ] **ROXI-15D.03** Ownership separation.
- [ ] **ROXI-15D.04** Copy integrity.
- [ ] **ROXI-15D.05** Quota accounting.
- [ ] **ROXI-15D.06** Encryption restrictions.

### ROXI-15E — Encrypted sharing

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve and reimplement the original encrypted sharing candidate and remaining roadmap.

Support only reviewed recipient-specific key grants.

Maintain:

- [ ] **ROXI-15E.01** Device identity.
- [ ] **ROXI-15E.02** Recipient trust.
- [ ] **ROXI-15E.03** Key envelopes.
- [ ] **ROXI-15E.04** Explicit file grants.
- [ ] **ROXI-15E.05** Grant revocation.
- [ ] **ROXI-15E.06** Grant expiration.
- [ ] **ROXI-15E.07** Replay protection.
- [ ] **ROXI-15E.08** Scoped ciphertext access.

Do not expose connection master keys.

Do not enable experimental encrypted sharing features before their security release gates pass.

### ROXI-15F — Encrypted workspaces and playlists

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve all existing architectural requirements and planned capabilities.

Implement only after foundational encrypted grants are secure.

---

## Phase 16 — Music Player, Media and Playlists

**Priority:** P1.

Preserve all music and media features currently implemented in the original RoxiFile.

Design modules so they can later be extracted into RoxiMedia without requiring that product split now.

### ROXI-16A — Telegram music discovery

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16A.01** Chat discovery.
- [ ] **ROXI-16A.02** Channel discovery.
- [ ] **ROXI-16A.03** Music discovery.
- [ ] **ROXI-16A.04** Chat history synchronization.
- [ ] **ROXI-16A.05** Media metadata extraction.
- [ ] **ROXI-16A.06** Paginated tracks.
- [ ] **ROXI-16A.07** Incremental synchronization.
- [ ] **ROXI-16A.08** Duplicate detection.
- [ ] **ROXI-16A.09** Track identity.

### ROXI-16B — Music library

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16B.01** Personal music library.
- [ ] **ROXI-16B.02** Storage-backed tracks.
- [ ] **ROXI-16B.03** Chat-backed tracks.
- [ ] **ROXI-16B.04** Favorites.
- [ ] **ROXI-16B.05** Ratings.
- [ ] **ROXI-16B.06** Tags.
- [ ] **ROXI-16B.07** Search.
- [ ] **ROXI-16B.08** Sorting.
- [ ] **ROXI-16B.09** Filtering.
- [ ] **ROXI-16B.10** Listening history.

### ROXI-16C — Music player

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16C.01** Play.
- [ ] **ROXI-16C.02** Pause.
- [ ] **ROXI-16C.03** Seek.
- [ ] **ROXI-16C.04** Previous.
- [ ] **ROXI-16C.05** Next.
- [ ] **ROXI-16C.06** Repeat.
- [ ] **ROXI-16C.07** Shuffle.
- [ ] **ROXI-16C.08** Queue.
- [ ] **ROXI-16C.09** Volume.
- [ ] **ROXI-16C.10** Crossfade.
- [ ] **ROXI-16C.11** Playback resume.
- [ ] **ROXI-16C.12** Current track synchronization.
- [ ] **ROXI-16C.13** Keyboard controls.
- [ ] **ROXI-16C.14** Media session integration where available.
- [ ] **ROXI-16C.15** Active track highlighting.
- [ ] **ROXI-16C.16** Focus current track.
- [ ] **ROXI-16C.17** Dynamic page title.
- [ ] **ROXI-16C.18** Playback-aware favicon.

### ROXI-16D — Visualizer

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16D.01** Web Audio API.
- [ ] **ROXI-16D.02** Wave visualizer.
- [ ] **ROXI-16D.03** Existing alternative modes.
- [ ] **ROXI-16D.04** Configurable visualizer.
- [ ] **ROXI-16D.05** Efficient rendering.
- [ ] **ROXI-16D.06** Saved preferences.

### ROXI-16E — Playlists

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16E.01** Manual playlists.
- [ ] **ROXI-16E.02** Smart playlists.
- [ ] **ROXI-16E.03** Playlist folders.
- [ ] **ROXI-16E.04** Playlist search.
- [ ] **ROXI-16E.05** Track ordering.
- [ ] **ROXI-16E.06** Bulk operations.
- [ ] **ROXI-16E.07** Saved snapshots.
- [ ] **ROXI-16E.08** Playlist artwork.
- [ ] **ROXI-16E.09** Playlist tags.

### ROXI-16F — Collaboration

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16F.01** Shared playlists.
- [ ] **ROXI-16F.02** Collaborative playlists.
- [ ] **ROXI-16F.03** Member roles.
- [ ] **ROXI-16F.04** Contributor permissions.
- [ ] **ROXI-16F.05** Follow.
- [ ] **ROXI-16F.06** Like.
- [ ] **ROXI-16F.07** Public discovery.
- [ ] **ROXI-16F.08** Opt-in guest playback.
- [ ] **ROXI-16F.09** Contributor-authorized track copying.

### ROXI-16G — Offline music

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16G.01** Offline track download.
- [ ] **ROXI-16G.02** Per-track progress.
- [ ] **ROXI-16G.03** Offline playlist playback.
- [ ] **ROXI-16G.04** Cached chat music.
- [ ] **ROXI-16G.05** Storage management.
- [ ] **ROXI-16G.06** Exact file verification.

### ROXI-16H — Listening statistics

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-16H.01** Play counts.
- [ ] **ROXI-16H.02** Actual listening duration.
- [ ] **ROXI-16H.03** Unique tracks.
- [ ] **ROXI-16H.04** Dashboard statistics.
- [ ] **ROXI-16H.05** Shared playback statistics.
- [ ] **ROXI-16H.06** Future completion and skip analytics.

### ROXI-16I — Media streaming

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-16I.01** HTTP Range requests.
- [ ] **ROXI-16I.02** Partial content responses.
- [ ] **ROXI-16I.03** Seek support.
- [ ] **ROXI-16I.04** Bounded streaming buffers.
- [ ] **ROXI-16I.05** Backpressure.
- [ ] **ROXI-16I.06** Cancellation.
- [ ] **ROXI-16I.07** Concurrent playback.
- [ ] **ROXI-16I.08** Telegram file reference recovery.

Encrypted media must be decrypted only within authorized client-side boundaries.

---

## Phase 17 — Frontend Architecture and Complete React Migration

**Priority:** Continuous across all phases.

Use the original Vue application as a visual and behavioral reference.

Do not introduce an entirely different UX without justification.

### ROXI-17A — Design system

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Build a consistent design system using:

- [ ] **ROXI-17A.01** shadcn/ui.
- [ ] **ROXI-17A.02** Tailwind CSS.
- [ ] **ROXI-17A.03** Lucide.
- [ ] **ROXI-17A.04** Semantic design tokens.
- [ ] **ROXI-17A.05** CSS variables.
- [ ] **ROXI-17A.06** Accessible interaction patterns.

Preserve the compact desktop-application feeling of RoxiFile.

Avoid oversized cards, excessive whitespace, unnecessary headings, and decorative components that reduce information density.

### ROXI-17B — Application layout

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-17B.01** Sidebar.
- [ ] **ROXI-17B.02** Top navigation.
- [ ] **ROXI-17B.03** Main content.
- [ ] **ROXI-17B.04** Resizable panels where justified.
- [ ] **ROXI-17B.05** Responsive mobile layout.
- [ ] **ROXI-17B.06** Persistent player.
- [ ] **ROXI-17B.07** Compact transfer manager.
- [ ] **ROXI-17B.08** Context menus.
- [ ] **ROXI-17B.09** Popovers.
- [ ] **ROXI-17B.10** Dialogs.
- [ ] **ROXI-17B.11** Toolbars.
- [ ] **ROXI-17B.12** Keyboard shortcuts.

Ensure file lists and playlist lists do not overlap the persistent media player.

### ROXI-17C — State architecture

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use Zustand for suitable cross-component client state.

Possible state boundaries:

- [ ] **ROXI-17C.01** File selection.
- [ ] **ROXI-17C.02** File manager preferences.
- [ ] **ROXI-17C.03** Transfer UI.
- [ ] **ROXI-17C.04** Music player.
- [ ] **ROXI-17C.05** Playback queue.
- [ ] **ROXI-17C.06** Offline status.
- [ ] **ROXI-17C.07** Clipboard.
- [ ] **ROXI-17C.08** Connection status.
- [ ] **ROXI-17C.09** Encryption UI.
- [ ] **ROXI-17C.10** Workspace UI.

Do not place every application concern into global stores.

Keep transport engines, encryption modules, and offline-storage engines independent of React where practical.

Use Inertia for ordinary page data and navigation.

Use TanStack Query only where independently managed API server state is genuinely needed.

Avoid duplicate authoritative state between Inertia, Zustand, and TanStack Query.

### ROXI-17D — Large lists

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use:

- [ ] **ROXI-17D.01** TanStack Table.
- [ ] **ROXI-17D.02** TanStack Virtual.
- [ ] **ROXI-17D.03** Server-side pagination.
- [ ] **ROXI-17D.04** Cursor pagination where appropriate.
- [ ] **ROXI-17D.05** Efficient selection.
- [ ] **ROXI-17D.06** Bulk actions.
- [ ] **ROXI-17D.07** Configurable page sizes.
- [ ] **ROXI-17D.08** Go-to-page controls.

Measure unnecessary renders and memory consumption.

### ROXI-17E — Localization

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Preserve:

- [ ] **ROXI-17E.01** English.
- [ ] **ROXI-17E.02** Persian.
- [ ] **ROXI-17E.03** RTL.
- [ ] **ROXI-17E.04** LTR.
- [ ] **ROXI-17E.05** Localized validation.
- [ ] **ROXI-17E.06** Localized errors.
- [ ] **ROXI-17E.07** Localized transfer status.
- [ ] **ROXI-17E.08** Localized file metadata.
- [ ] **ROXI-17E.09** Appropriate date and number formatting.

Test shadcn dialogs, menus, popovers, portals, and tooltips in RTL.

### ROXI-17F — Accessibility

**Task priority:** Continuous across all phases.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-17F.01** Keyboard navigation.
- [ ] **ROXI-17F.02** Focus management.
- [ ] **ROXI-17F.03** Accessible dialogs.
- [ ] **ROXI-17F.04** Accessible menus.
- [ ] **ROXI-17F.05** Appropriate ARIA usage.
- [ ] **ROXI-17F.06** Screen-reader labels.
- [ ] **ROXI-17F.07** Reduced-motion support.
- [ ] **ROXI-17F.08** Contrast requirements.

---

## Phase 18 — Caching, Database Optimization and Concurrency

**Priority:** P0/P1.

### ROXI-18A — Native Laravel caching

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use Laravel's native cache abstractions.

Investigate caching for:

- [ ] **ROXI-18A.01** File metadata.
- [ ] **ROXI-18A.02** Folder navigation.
- [ ] **ROXI-18A.03** Storage connection capabilities.
- [ ] **ROXI-18A.04** Tag metadata.
- [ ] **ROXI-18A.05** Chat discovery.
- [ ] **ROXI-18A.06** Music metadata.
- [ ] **ROXI-18A.07** Dashboard statistics.
- [ ] **ROXI-18A.08** Search configuration.
- [ ] **ROXI-18A.09** Expensive derived values.

Use bounded and versioned caching.

Define invalidation explicitly.

Do not cache security-sensitive allow decisions without a documented consistency strategy.

### ROXI-18B — Database optimization

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Inspect actual PostgreSQL query plans.

Optimize:

- [ ] **ROXI-18B.01** File listings.
- [ ] **ROXI-18B.02** Folder trees.
- [ ] **ROXI-18B.03** Tags.
- [ ] **ROXI-18B.04** Smart folders.
- [ ] **ROXI-18B.05** Music pagination.
- [ ] **ROXI-18B.06** Chat synchronization.
- [ ] **ROXI-18B.07** Shared resources.
- [ ] **ROXI-18B.08** Workspace access.
- [ ] **ROXI-18B.09** Active transfers.
- [ ] **ROXI-18B.10** Transfer ledgers.
- [ ] **ROXI-18B.11** Proxy history.

Use appropriate:

- [ ] **ROXI-18B.12** Composite indexes.
- [ ] **ROXI-18B.13** Partial indexes.
- [ ] **ROXI-18B.14** GIN indexes.
- [ ] **ROXI-18B.15** Trigram indexes.
- [ ] **ROXI-18B.16** Foreign keys.
- [ ] **ROXI-18B.17** Constraints.
- [ ] **ROXI-18B.18** Transactions.
- [ ] **ROXI-18B.19** Row locks.

Avoid N+1 queries.

### ROXI-18C — Distributed consistency

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Test:

- [ ] **ROXI-18C.01** Concurrent uploads.
- [ ] **ROXI-18C.02** Concurrent quota reservation.
- [ ] **ROXI-18C.03** Concurrent file operations.
- [ ] **ROXI-18C.04** Concurrent sharing changes.
- [ ] **ROXI-18C.05** Concurrent grant consumption.
- [ ] **ROXI-18C.06** Worker crashes.
- [ ] **ROXI-18C.07** Lost events.
- [ ] **ROXI-18C.08** Stale cache entries.
- [ ] **ROXI-18C.09** Expired locks.
- [ ] **ROXI-18C.10** Redis outages.
- [ ] **ROXI-18C.11** Database deadlocks.

Use durable state and explicit conflict handling.

### ROXI-18D — Resource budgets

**Task priority:** P0/P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Define limits for:

- [ ] **ROXI-18D.01** Active transfers.
- [ ] **ROXI-18D.02** Active Telegram sessions.
- [ ] **ROXI-18D.03** In-flight parts.
- [ ] **ROXI-18D.04** Open file descriptors.
- [ ] **ROXI-18D.05** Database connections.
- [ ] **ROXI-18D.06** Pending jobs.
- [ ] **ROXI-18D.07** Process memory.
- [ ] **ROXI-18D.08** Spool usage.
- [ ] **ROXI-18D.09** Cache capacity.

Use Rust's bounded concurrency primitives and native Laravel infrastructure.

---

## Phase 19 — Administrative Dashboard and Observability

**Priority:** P1.

Implement a comprehensive administrative dashboard.

### ROXI-19A — Administrative dashboard

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05, 09; ongoing telemetry (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-19A.01** User management.
- [ ] **ROXI-19A.02** Storage connections.
- [ ] **ROXI-19A.03** Telegram session status.
- [ ] **ROXI-19A.04** Active transfers.
- [ ] **ROXI-19A.05** Worker status.
- [ ] **ROXI-19A.06** Queue status.
- [ ] **ROXI-19A.07** Workflow status.
- [ ] **ROXI-19A.08** Proxy monitoring.
- [ ] **ROXI-19A.09** Database health.
- [ ] **ROXI-19A.10** Redis health.
- [ ] **ROXI-19A.11** Reverb connectivity.
- [ ] **ROXI-19A.12** Spool utilization.
- [ ] **ROXI-19A.13** Storage quotas.
- [ ] **ROXI-19A.14** Transfer failures.
- [ ] **ROXI-19A.15** Recent security events.

### ROXI-19B — Observability

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05, 09; ongoing telemetry (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel logging and tracing where suitable.

Support:

- [ ] **ROXI-19B.01** Structured logs.
- [ ] **ROXI-19B.02** Request correlation.
- [ ] **ROXI-19B.03** Transfer correlation.
- [ ] **ROXI-19B.04** Workflow identifiers.
- [ ] **ROXI-19B.05** Worker identifiers.
- [ ] **ROXI-19B.06** Error classification.
- [ ] **ROXI-19B.07** OpenTelemetry where supported.

Metrics should include:

- [ ] **ROXI-19B.08** Transfer throughput.
- [ ] **ROXI-19B.09** Upload latency.
- [ ] **ROXI-19B.10** Download latency.
- [ ] **ROXI-19B.11** Part latency.
- [ ] **ROXI-19B.12** Retry rates.
- [ ] **ROXI-19B.13** Flood waits.
- [ ] **ROXI-19B.14** Proxy availability.
- [ ] **ROXI-19B.15** Active sessions.
- [ ] **ROXI-19B.16** Active transfers.
- [ ] **ROXI-19B.17** Queue backlog.
- [ ] **ROXI-19B.18** Workflow failures.
- [ ] **ROXI-19B.19** Database latency.
- [ ] **ROXI-19B.20** Cache hit rate.
- [ ] **ROXI-19B.21** CPU usage.
- [ ] **ROXI-19B.22** Memory usage.
- [ ] **ROXI-19B.23** Disk usage.

Avoid high-cardinality labels and sensitive data exposure.

Provide health, readiness, and liveness checks appropriate to each process role.

---

## Phase 20 — REST API, PWA and External Integrations

**Priority:** P2.

Implement remaining original roadmap capabilities.

### ROXI-20A — REST API

**Task priority:** P2.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-20A.01** Versioned API.
- [ ] **ROXI-20A.02** Scoped API tokens.
- [ ] **ROXI-20A.03** Authentication.
- [ ] **ROXI-20A.04** File operations.
- [ ] **ROXI-20A.05** Folder operations.
- [ ] **ROXI-20A.06** Storage connections.
- [ ] **ROXI-20A.07** Transfers.
- [ ] **ROXI-20A.08** Search.
- [ ] **ROXI-20A.09** Sharing.
- [ ] **ROXI-20A.10** Workspaces.
- [ ] **ROXI-20A.11** Pagination.
- [ ] **ROXI-20A.12** Consistent errors.
- [ ] **ROXI-20A.13** Rate limiting.
- [ ] **ROXI-20A.14** OpenAPI documentation.

### ROXI-20B — Webhooks and automation

**Task priority:** P2.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-20B.01** Transfer completion.
- [ ] **ROXI-20B.02** File creation.
- [ ] **ROXI-20B.03** File deletion.
- [ ] **ROXI-20B.04** Sharing events.
- [ ] **ROXI-20B.05** Storage events.
- [ ] **ROXI-20B.06** Signed webhooks.
- [ ] **ROXI-20B.07** Retry behavior.
- [ ] **ROXI-20B.08** Delivery history.

### ROXI-20C — PWA

**Task priority:** P2.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-20C.01** Installability.
- [ ] **ROXI-20C.02** Appropriate service worker integration.
- [ ] **ROXI-20C.03** Offline shell.
- [ ] **ROXI-20C.04** Offline catalog access.
- [ ] **ROXI-20C.05** Safe cache policies.
- [ ] **ROXI-20C.06** Application update handling.

Do not cache private plaintext responses insecurely.

### ROXI-20D — Desktop synchronization foundation

**Task priority:** P2.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Prepare API contracts for future native desktop agents.

Support:

- [ ] **ROXI-20D.01** Device identity.
- [ ] **ROXI-20D.02** File fingerprints.
- [ ] **ROXI-20D.03** Change detection.
- [ ] **ROXI-20D.04** Selective synchronization.
- [ ] **ROXI-20D.05** Resumable transfers.
- [ ] **ROXI-20D.06** Conflict handling.

Do not build the complete desktop agent before its API and security foundations are ready.

---

## Phase 21 — Multi-Storage, Mesh and Future Capabilities

**Priority:** P2/P3.

Preserve the original future roadmap.

### ROXI-21A — Multi-storage

**Task priority:** P2/P3.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-21A.01** Provider registration.
- [ ] **ROXI-21A.02** Storage selection.
- [ ] **ROXI-21A.03** Storage quotas.
- [ ] **ROXI-21A.04** Cross-provider copy.
- [ ] **ROXI-21A.05** Cross-provider migration.
- [ ] **ROXI-21A.06** Verification.
- [ ] **ROXI-21A.07** Provider health.
- [ ] **ROXI-21A.08** Reconciliation.
- [ ] **ROXI-21A.09** Backup and recovery.

### ROXI-21B — RoxiFile Mesh

**Task priority:** P2/P3.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate future private device-to-device storage access.

Possible technologies:

- [ ] **ROXI-21B.01** QUIC.
- [ ] **ROXI-21B.02** Peer discovery.
- [ ] **ROXI-21B.03** NAT traversal.
- [ ] **ROXI-21B.04** Relay fallback.
- [ ] **ROXI-21B.05** Device authentication.
- [ ] **ROXI-21B.06** Encrypted transport.
- [ ] **ROXI-21B.07** Direct filesystem access.

Do not implement a custom networking protocol without security review.

### ROXI-21C — AI-assisted organization

**Task priority:** P2/P3.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate native Laravel capabilities and appropriate integrations for:

- [ ] **ROXI-21C.01** Semantic file search.
- [ ] **ROXI-21C.02** Content indexing.
- [ ] **ROXI-21C.03** Automatic tagging.
- [ ] **ROXI-21C.04** Duplicate detection.
- [ ] **ROXI-21C.05** Media recommendations.
- [ ] **ROXI-21C.06** Smart organization.
- [ ] **ROXI-21C.07** Audit and preserve the existing text-to-speech API, including scoped authentication and rate limits (legacy routes/api.php).

Preserve encrypted-data boundaries.

### ROXI-21D — Product extraction readiness

**Task priority:** P2/P3.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Keep appropriate shared modules reusable by:

- [ ] **ROXI-21D.01** RoxiMedia.
- [ ] **ROXI-21D.02** RoxiGallery.
- [ ] **ROXI-21D.03** RoxiChat.
- [ ] **ROXI-21D.04** Future RoxiTel services.

Do not prematurely split the application into independent deployments.

---

## Phase 22 — Database and Application Migration Compatibility

**Priority:** P1.

Although the old application is not production-critical, create a documented migration strategy.

Do not assume every legacy table must be preserved unchanged.

### ROXI-22A — Schema comparison

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; target schemas and compatibility tests (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-22A.01** Inventory original PostgreSQL schema.
- [ ] **ROXI-22A.02** Identify reusable domain data.
- [ ] **ROXI-22A.03** Identify obsolete implementation-specific tables.
- [ ] **ROXI-22A.04** Define target schema.
- [ ] **ROXI-22A.05** Define mapping rules.
- [ ] **ROXI-22A.06** Define compatibility constraints.

### ROXI-22B — Data migration

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; target schemas and compatibility tests (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Provide optional import tooling for applicable data:

- [ ] **ROXI-22B.01** Users.
- [ ] **ROXI-22B.02** Storage connection metadata.
- [ ] **ROXI-22B.03** Files.
- [ ] **ROXI-22B.04** Folders.
- [ ] **ROXI-22B.05** Tags.
- [ ] **ROXI-22B.06** Saved searches.
- [ ] **ROXI-22B.07** Workspaces.
- [ ] **ROXI-22B.08** Sharing metadata.
- [ ] **ROXI-22B.09** Playlists.
- [ ] **ROXI-22B.10** Music metadata.
- [ ] **ROXI-22B.11** Listening statistics.
- [ ] **ROXI-22B.12** Preferences.

### ROXI-22C — Compatibility

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; target schemas and compatibility tests (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Verify:

- [ ] **ROXI-22C.01** Telegram file references.
- [ ] **ROXI-22C.02** Existing storage locators.
- [ ] **ROXI-22C.03** Encrypted file format.
- [ ] **ROXI-22C.04** Protected metadata format.
- [ ] **ROXI-22C.05** Browser offline catalogs.
- [ ] **ROXI-22C.06** Sharing grant compatibility where secure.
- [ ] **ROXI-22C.07** Account identifiers.

Require reauthentication where session migration is unsupported.

Do not weaken security to preserve incompatible legacy sessions or grants.

### ROXI-22D — Migration testing

**Task priority:** P1.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; target schemas and compatibility tests (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use cloned or synthetic data.

Verify:

- [ ] **ROXI-22D.01** Record counts.
- [ ] **ROXI-22D.02** Referential integrity.
- [ ] **ROXI-22D.03** Checksums.
- [ ] **ROXI-22D.04** Ownership.
- [ ] **ROXI-22D.05** Authorization.
- [ ] **ROXI-22D.06** Idempotency.
- [ ] **ROXI-22D.07** Rollback or safe recovery.

Never modify or delete the original application database during migration development.

---

## Phase 23 — Security Review

**Priority:** P0 continuous release gate.

Maintain a threat model from the beginning.

### ROXI-23A — Threat review and security hardening

**Task priority:** P0 continuous release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before every release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Review:

- [ ] **ROXI-23A.01** Authentication.
- [ ] **ROXI-23A.02** Session management.
- [ ] **ROXI-23A.03** Broken object-level authorization.
- [ ] **ROXI-23A.04** Cross-user resource access.
- [ ] **ROXI-23A.05** Administrative privilege escalation.
- [ ] **ROXI-23A.06** Storage connection isolation.
- [ ] **ROXI-23A.07** Telegram session isolation.
- [ ] **ROXI-23A.08** Proxy credential security.
- [ ] **ROXI-23A.09** SSRF risks.
- [ ] **ROXI-23A.10** File upload abuse.
- [ ] **ROXI-23A.11** Path traversal.
- [ ] **ROXI-23A.12** MIME confusion.
- [ ] **ROXI-23A.13** Unsafe previews.
- [ ] **ROXI-23A.14** CSRF.
- [ ] **ROXI-23A.15** XSS.
- [ ] **ROXI-23A.16** SQL injection.
- [ ] **ROXI-23A.17** Quota exhaustion.
- [ ] **ROXI-23A.18** Race conditions.
- [ ] **ROXI-23A.19** Lock expiry.
- [ ] **ROXI-23A.20** Stale workers.
- [ ] **ROXI-23A.21** Duplicate publication.
- [ ] **ROXI-23A.22** Grant replay.
- [ ] **ROXI-23A.23** Encryption boundaries.
- [ ] **ROXI-23A.24** Browser storage isolation.
- [ ] **ROXI-23A.25** WebSocket authorization.
- [ ] **ROXI-23A.26** Background job authorization.
- [ ] **ROXI-23A.27** API token scope.
- [ ] **ROXI-23A.28** Sensitive log exposure.

Implement:

- [ ] **ROXI-23A.29** Secure defaults.
- [ ] **ROXI-23A.30** Fail-closed authorization.
- [ ] **ROXI-23A.31** Explicit resource limits.
- [ ] **ROXI-23A.32** Sensitive data redaction.
- [ ] **ROXI-23A.33** Dependency security audits.
- [ ] **ROXI-23A.34** Negative security tests.
- [ ] **ROXI-23A.35** Cryptographic compatibility tests.
- [ ] **ROXI-23A.36** Concurrency security tests.

Do not mark experimental security features production-ready without appropriate review.

---

## Phase 24 — Comprehensive Testing

**Priority:** P0 continuous.

### ROXI-24A — Rust backend tests

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-24A.01** Unit tests.
- [ ] **ROXI-24A.02** Domain state-machine tests.
- [ ] **ROXI-24A.03** Native Laravel integration tests.
- [ ] **ROXI-24A.04** PostgreSQL integration tests.
- [ ] **ROXI-24A.05** Redis integration tests.
- [ ] **ROXI-24A.06** Queue tests.
- [ ] **ROXI-24A.07** Workflow tests.
- [ ] **ROXI-24A.08** Policy tests.
- [ ] **ROXI-24A.09** Transfer tests.
- [ ] **ROXI-24A.10** Session lifecycle tests.
- [ ] **ROXI-24A.11** Storage provider tests.
- [ ] **ROXI-24A.12** Recovery tests.

### ROXI-24B — Frontend tests

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-24B.01** React component tests.
- [ ] **ROXI-24B.02** Zustand store tests.
- [ ] **ROXI-24B.03** Browser engine tests.
- [ ] **ROXI-24B.04** Encryption tests.
- [ ] **ROXI-24B.05** OPFS tests.
- [ ] **ROXI-24B.06** IndexedDB tests.
- [ ] **ROXI-24B.07** TUS tests.
- [ ] **ROXI-24B.08** Music player tests.
- [ ] **ROXI-24B.09** RTL tests.
- [ ] **ROXI-24B.10** Accessibility tests.
- [ ] **ROXI-24B.11** Browser end-to-end tests.

### ROXI-24C — Fault injection

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Test:

- [ ] **ROXI-24C.01** Network interruption.
- [ ] **ROXI-24C.02** Actual proxy interruption.
- [ ] **ROXI-24C.03** Browser disconnection.
- [ ] **ROXI-24C.04** Worker SIGKILL.
- [ ] **ROXI-24C.05** Process restart.
- [ ] **ROXI-24C.06** Redis restart.
- [ ] **ROXI-24C.07** PostgreSQL failure.
- [ ] **ROXI-24C.08** Disk exhaustion.
- [ ] **ROXI-24C.09** Corrupt files.
- [ ] **ROXI-24C.10** Expired Telegram parts.
- [ ] **ROXI-24C.11** Flood waits.
- [ ] **ROXI-24C.12** Lost events.
- [ ] **ROXI-24C.13** Duplicate events.
- [ ] **ROXI-24C.14** Concurrent requests.
- [ ] **ROXI-24C.15** Expired leases.
- [ ] **ROXI-24C.16** Uncertain finalization.

### ROXI-24D — Live Telegram testing

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use isolated authorized test accounts and destinations.

Preserve test evidence.

Do not fabricate test results.

Do not treat synthetic transport success as proof of real Telegram reliability.

### ROXI-24E — Feature parity validation

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Every completed original feature must have:

- [ ] **ROXI-24E.01** A corresponding Rust implementation.
- [ ] **ROXI-24E.02** Behavioral verification.
- [ ] **ROXI-24E.03** Security verification.
- [ ] **ROXI-24E.04** Relevant integration tests.
- [ ] **ROXI-24E.05** Documented remaining limitations.

---

## Phase 25 — Performance and Stress Testing

**Priority:** P0 release gate.

Compare the Rust implementation with the original Laravel PHP + MadelineProto application.

### ROXI-25A — Benchmark fairness

**Task priority:** P0 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use equivalent:

- [ ] **ROXI-25A.01** Hardware.
- [ ] **ROXI-25A.02** Network conditions.
- [ ] **ROXI-25A.03** Telegram account.
- [ ] **ROXI-25A.04** Data center.
- [ ] **ROXI-25A.05** Proxy.
- [ ] **ROXI-25A.06** File sizes.
- [ ] **ROXI-25A.07** Concurrency.
- [ ] **ROXI-25A.08** Encryption settings.
- [ ] **ROXI-25A.09** Storage destination.

Repeat paired tests.

Do not infer performance improvements from unrelated network conditions.

### ROXI-25B — Measure

**Task priority:** P0 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-25B.01** CPU consumption.
- [ ] **ROXI-25B.02** Peak RSS.
- [ ] **ROXI-25B.03** Average RSS.
- [ ] **ROXI-25B.04** File upload throughput.
- [ ] **ROXI-25B.05** File download throughput.
- [ ] **ROXI-25B.06** Time to first Telegram part acknowledgement.
- [ ] **ROXI-25B.07** End-to-end transfer time.
- [ ] **ROXI-25B.08** Part latency.
- [ ] **ROXI-25B.09** TUS request latency.
- [ ] **ROXI-25B.10** Spool backlog.
- [ ] **ROXI-25B.11** Disk write volume.
- [ ] **ROXI-25B.12** Database queries.
- [ ] **ROXI-25B.13** Database pool utilization.
- [ ] **ROXI-25B.14** Redis operations.
- [ ] **ROXI-25B.15** Active sessions.
- [ ] **ROXI-25B.16** Concurrent transfer capacity.
- [ ] **ROXI-25B.17** Concurrent playback latency.
- [ ] **ROXI-25B.18** WebSocket event volume.
- [ ] **ROXI-25B.19** Browser memory.
- [ ] **ROXI-25B.20** Recovery time.

### ROXI-25C — Test scenarios

**Task priority:** P0 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-25C.01** Small files.
- [ ] **ROXI-25C.02** Medium files.
- [ ] **ROXI-25C.03** Large files.
- [ ] **ROXI-25C.04** Multiple simultaneous uploads.
- [ ] **ROXI-25C.05** Multiple simultaneous downloads.
- [ ] **ROXI-25C.06** Upload and download together.
- [ ] **ROXI-25C.07** Upload and music playback together.
- [ ] **ROXI-25C.08** Multiple accounts.
- [ ] **ROXI-25C.09** Multiple proxies.
- [ ] **ROXI-25C.10** Slow Telegram.
- [ ] **ROXI-25C.11** Slow ingress.
- [ ] **ROXI-25C.12** Intermittent network.
- [ ] **ROXI-25C.13** Worker restart.
- [ ] **ROXI-25C.14** Adaptive concurrency.

### ROXI-25D — Performance objectives

**Task priority:** P0 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Establish targets from measured baselines.

Aim for:

- [ ] **ROXI-25D.01** No regression in correctness.
- [ ] **ROXI-25D.02** Bounded memory consumption.
- [ ] **ROXI-25D.03** Reduced unnecessary process overhead.
- [ ] **ROXI-25D.04** Improved concurrency.
- [ ] **ROXI-25D.05** Efficient streaming.
- [ ] **ROXI-25D.06** Reduced IPC complexity.
- [ ] **ROXI-25D.07** Competitive or improved transfer throughput.

Do not claim Rust automatically makes network transfers faster.

Do not run heavy compilation or stress testing on resource-constrained Finland or gateway servers.

Use the development machine or explicitly approved benchmark infrastructure.

---

## Phase 26 — Deployment and Operational Readiness

**Priority:** P1 release gate.

### ROXI-26A — Build

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

- [ ] **ROXI-26A.01** Reproducible Rust builds.
- [ ] **ROXI-26A.02** Release optimization.
- [ ] **ROXI-26A.03** Dependency locking.
- [ ] **ROXI-26A.04** Frontend asset build.
- [ ] **ROXI-26A.05** Build documentation.
- [ ] **ROXI-26A.06** Version identification.

### ROXI-26B — Deployment

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Support:

- [ ] **ROXI-26B.01** Native application binary.
- [ ] **ROXI-26B.02** systemd deployment.
- [ ] **ROXI-26B.03** Docker Compose deployment.
- [ ] **ROXI-26B.04** PostgreSQL.
- [ ] **ROXI-26B.05** Redis.
- [ ] **ROXI-26B.06** Persistent spool volumes.
- [ ] **ROXI-26B.07** Caddy reverse proxy.
- [ ] **ROXI-26B.08** WebSocket proxying.
- [ ] **ROXI-26B.09** TLS.
- [ ] **ROXI-26B.10** Secure configuration.

Configure proxy request buffering and timeouts appropriately for TUS and streaming.

### ROXI-26C — Process supervision

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [ ] **ROXI-26C.01** Graceful shutdown.
- [ ] **ROXI-26C.02** Restart policies.
- [ ] **ROXI-26C.03** Readiness checks.
- [ ] **ROXI-26C.04** Worker supervision.
- [ ] **ROXI-26C.05** Transfer draining.
- [ ] **ROXI-26C.06** Recovery after restart.
- [ ] **ROXI-26C.07** Deployment-safe workflow execution.

### ROXI-26D — Reverb readiness

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Use native Laravel Rust Reverb where suitable.

Verify whether the installed version is suitable for self-hosted production.

If the current implementation is development-only or lacks required multi-process or multi-server capabilities, document the limitation.

Retain an explicitly configured compatible broadcasting fallback if necessary.

Do not silently deploy an unsuitable development WebSocket server as production infrastructure.

### ROXI-26E — Backup and restore

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Provide:

- [ ] **ROXI-26E.01** PostgreSQL backup guidance.
- [ ] **ROXI-26E.02** Storage metadata backup.
- [ ] **ROXI-26E.03** Telegram session backup where appropriate.
- [ ] **ROXI-26E.04** Spool recovery guidance.
- [ ] **ROXI-26E.05** Secret management.
- [ ] **ROXI-26E.06** Restore verification.

### ROXI-26F — Operations

**Task priority:** P1 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Provide:

- [ ] **ROXI-26F.01** Installation documentation.
- [ ] **ROXI-26F.02** Configuration documentation.
- [ ] **ROXI-26F.03** Upgrade instructions.
- [ ] **ROXI-26F.04** Troubleshooting.
- [ ] **ROXI-26F.05** Health commands.
- [ ] **ROXI-26F.06** Transfer recovery commands.
- [ ] **ROXI-26F.07** Administrative maintenance commands.

Use native Laravel console integration.

---

## Phase 27 — Final Feature Parity and Release Validation

**Priority:** Final release gate.

Review the original repository again.

### ROXI-27A — Final feature parity and release validation

**Task priority:** Final release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** All applicable phases and release gates (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Verify:

- [ ] **ROXI-27A.01** Every original feature is represented.
- [ ] **ROXI-27A.02** Every original completed feature is implemented or explicitly documented as blocked.
- [ ] **ROXI-27A.03** Every experimental feature retains appropriate gates.
- [ ] **ROXI-27A.04** Every planned feature is preserved in the new roadmap.
- [ ] **ROXI-27A.05** Existing cryptographic compatibility is verified.
- [ ] **ROXI-27A.06** Telegram integration is verified.
- [ ] **ROXI-27A.07** Transfer recovery is verified.
- [ ] **ROXI-27A.08** Database consistency is verified.
- [ ] **ROXI-27A.09** Frontend behavior is verified.
- [ ] **ROXI-27A.10** RTL is verified.
- [ ] **ROXI-27A.11** Offline storage is verified.
- [ ] **ROXI-27A.12** Media streaming is verified.
- [ ] **ROXI-27A.13** Security review is complete for the declared release scope.
- [ ] **ROXI-27A.14** Deployment is reproducible.
- [ ] **ROXI-27A.15** Benchmarks are documented.
- [ ] **ROXI-27A.16** Remaining limitations are disclosed.

Do not declare complete feature parity if features remain missing.

Do not declare production readiness based solely on successful compilation or synthetic tests.

---
