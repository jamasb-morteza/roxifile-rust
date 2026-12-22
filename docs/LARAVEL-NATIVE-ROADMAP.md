# RoxiFile Rust — Laravel-Native Modernization Roadmap (`ROXI-NATIVE`)

> Created: 2026-12-22. Target framework: **`laravel-rust 0.4.0`** (`database-postgres`, `redis`, `sqs`; optional `opentelemetry`, `grammers-client`).
> Preserves the mandatory **domain-first, folder-first** layout under `src/domains/<domain>/` (`scripts/check-domain-layout.sh`), all API contracts, PostgreSQL transactions/locks/fencing invariants, and existing unrelated working-tree docs.

## Baseline Audit Summary (2026-12-22)

Measured across `src/` and `database/migrations/` on `19ce99a` (+ existing uncommitted docs):

| Area | Current raw / starter usage | Current native `laravel-rust 0.4.0` usage | Gap summary |
| --- | --- | --- | --- |
| Models & relations | `1,301` raw `db::query!` hits across `104` files; `4` `tx.query(...)` | `4` `#[model]` structs (`0` relationships), `3` `#[policy]` structs out of `103` domain tables | Massive gap; Stage 1–2 |
| Migrations | `113 / 119` files in raw PostgreSQL SQL | `3` `tx.schema()` + `3` framework macros (`cache`, `queue`, `workflow`) | High gap (98 hybrid PG-only + 8 pure + 7 non-table); Stage 3 |
| Validation inputs | — | `151` `#[laravel::input]` structs across `40` files | Good; upgrade to `fills = Model` & `authorize(...)` in Stage 2 |
| Middleware & auth | Starter `example_middleware` still mounted in `src/app.rs` | `5` `#[middleware]` fns; `Authenticate` (5 hits), `RequireVerifiedEmail` (0), `Throttle::` (106 hits) | Needs `MiddlewareGroup`s, `ApiTokens` guard, dynamic plan throttle; Stage 4 |
| Jobs, workflows, events | Starter `ExampleEvent`, `handle_example`, `inspire` command | `3` `#[job]`, `2` `#[workflow]`, `2` `#[derive(Event)]`, `2` `#[listener]` | Move periodic tasks to `#[job]` + events/listeners; Stage 5 |
| Concurrency & tasks | `17` `tokio::spawn`, `25` `tokio::time::sleep`, `114` `tokio::time::timeout` | `13` `laravel::task::` hits across `6` files | Propagate context/tracing spans via `laravel::task`; Stage 6 |
| Processes | `6` `std/tokio::process::Command` hits across `6` files | `0` `laravel::process::` hits | Replace with `laravel::process::Process` (+ `process::fake()`); Stage 6 |
| Cache & locks | Custom wrapper in `src/observability/cache.rs` | `laravel::cache::` used inside wrapper (`0` direct call sites) | Evaluate `cache::remember` / `cache::lock`; Stage 6 |
| HTTP client | `38` `reqwest::` hits across `6` files | `0` `laravel::http::client` hits | Migrate standard HTTP calls; keep `reqwest` only for pinned proxy/SSRF; Stage 6 |
| Broadcasting / Reverb | Starter `example-channel` (`async \|\| true`) in `src/routes/channels.rs` | `1` probe reference (`src/observability/reverb.rs`) | Real channels, `#[event(broadcast(...))]`, Echo + snapshot fallback; Stage 7 |
| Notifications / storage / flags | Custom flows | `0` `laravel::notification` / `laravel::storage` / `laravel::feature` | Adopt where idiomatic; Stage 7 |

---

## Stage 1 — `ROXI-NATIVE-01`: Native Models, Attributes, Relationships, Join Rows & Policies

**Goal:** Give every single-PK non-array domain table an idiomatic `#[model]` (with `#[key]`, `#[default]`, `#[serde(skip)]`, `#[derive(Enum)]`, typed relations, scopes, and co-located `#[policy]`/`#[factory]`) and every M2M pivot table with extra columns a `#[join_row]`.

### Verified `laravel-rust 0.4.0` Type & Macro Boundaries
- `User.id` stays `u64` (preserving active `recent_password.rs` sessions, serialized workflows `CopyCatalogFile` / `VerifiedStorageCutover`, and 386 existing call sites). All foreign-key fields referencing `users.id` on `#[model]` and `#[join_row]` structs use `u64` / `Option<u64>` so `ForeignKey<K>` matches identically in both directions.
- All other domain PKs/FKs (`BIGINT`) use `i64` / `Option<i64>`.
- `#[model]` and `#[join_row]` auto-derive `Clone`, `Debug`, and `Serialize`; never re-derive them.
- Sensitive fields (password hashes, remember tokens, token/code/receipt hashes, TOTP secrets, recovery hashes, passkey SPKI/challenges, signing secrets, signatures, system message bodies, encrypted envelopes/nonces, SHA-256 bytes) carry `#[serde(skip)]`.
- Self-referential `BelongsTo<Option<Self>>` and `HasOne<Option<Self>>` are heap-boxed (`Option<Box<T>>`) in `0.4.0` and work directly.
- **Documented `0.4.0` boundaries (no `#[model]` generated in Stage 1):**
  - Composite-PK non-join ledger/receipt tables: `catalog_copy_receipts`, `file_versions`, `discovery_tag_assignments`, `protection_vault_envelopes`, `legacy_import_map` (plus Wave 1B composite-PK ledgers such as `telegram_session_recovery_receipts`, `mesh_bandwidth_leases`, `source_repairs`, `storage_cutover_receipts`, `upload_provider_generations`, `upload_source_part_digests`, `upload_transfer_parts`).
  - Singleton boolean-PK tables (`upload_spool_budget`, `telegram_proxy_probe_admission`), because `bool` does not implement `laravel::model::ModelKey` in `0.4.0`.
  - PostgreSQL `ARRAY` columns (`text[]`, `double precision[]`): `file_content_indexes` (`laravel-rust 0.4.0` `Decode` does not support PG `ARRAY` natively).
  - Read-only SQL views (`storage_quota_charges`, `telegram_transfer_routes`, `personal_storage_quota_charges`, `telegram_session_enabled_proxies`, `telegram_session_proxy_routes`) and framework-managed tables (`migrations`, `cache*`, `jobs*`, `sessions`, `password_reset_tokens`, `workflow_*`).

### Checklist
- [x] **ROXI-NATIVE-01A (Wave 1A):** Models, attributes, relations, join rows, enums, scopes, and policies for `identity`, `catalog`, `discovery`, `protection`, `sharing`, `media`, and `storage::StorageObject`, re-exported from `src/models/mod.rs`, with `tests/models_relationships.rs` integration suite.
- [x] **ROXI-NATIVE-01B (Wave 1B):** Models, relations, `TelegramSessionProxyFallback` (`#[join_row]`), and policies for `networking`, `telegram`, remaining `storage` tables (`s3_*`, `mesh_*`, `storage_*`), and `transfers` (`upload_transfers`, `download_cache`), plus back-relations on `User` and expanded `tests/models_relationships.rs` (verified `7 passed` sequentially via `cargo test --test models_relationships -- --test-threads=1`).

---

## Stage 2 — `ROXI-NATIVE-02`: Typed Queries, Fill Structs, Route Model Binding & Policies

**Goal:** Gradually replace ordinary CRUD/read `db::query!` calls with typed `Model::query()`, `.with(...)`, `.with_count(...)`, `create!`, `update!`, `#[laravel::input(fills = Model)]`, `paginate` / `cursor_paginate`, route model binding (`scope_bindings`), and `user.authorize(Policy::ability, &model)` / `#[validate(authorize(...))]`.

**Keep raw SQL strictly for:** `FOR UPDATE` fencing/owner locks, recursive CTEs, advisory locks, PostgreSQL trigram/expression search queries, and complex aggregate/reporting queries.

- [x] **ROXI-NATIVE-02A:** `identity` actions & handlers (plans, overrides, audit logs, passkeys, TOTP, API tokens, webhooks, system messaging, account, connections). Verified with `check-domain-layout.sh`, strict `clippy` (default & `grammers-client`), and 61 passing tests across 10 integration suites (`--test-threads=1`). Handler route model binding deferred until Stage 4 `admin` middleware preserves `403` vs `404` isolation; raw SQL retained only for multi-table `FOR SHARE OF u, a` admin re-check, `FOR UPDATE SKIP LOCKED` claims, single-roundtrip dashboard/queue aggregates, framework `sessions`, and `lower(email)` predicate.
- [ ] **ROXI-NATIVE-02B:** `catalog` & `discovery` actions & handlers (directories, files, tags, aliases, saved searches, AI preferences/suggestions).
- [ ] **ROXI-NATIVE-02C:** `protection`, `sharing` & `media` actions & handlers (devices, trusted recipients, links, requests, encrypted grants, workspaces, chats, tracks, playlists, folders).
- [ ] **ROXI-NATIVE-02D:** `networking`, `telegram`, `storage` & `transfers` non-locking read/CRUD actions.

---

## Stage 3 — `ROXI-NATIVE-03`: Native Migrations (`tx.schema()`)

**Goal:** Bring migrations onto Laravel's `tx.schema()` builder (`create`, `alter`, typed columns, foreign keys, standard indexes, named `check` via `db::raw!`).

- [ ] **ROXI-NATIVE-03A:** Establish migration standard for all **new** migrations: `tx.schema()` first, raw `tx.query` only for PostgreSQL-specific constructs (`WHERE` partial indexes, `GIN`/`pg_trgm`/expression indexes, `plpgsql` functions/triggers, views, extensions, DML backfills).
- [ ] **ROXI-NATIVE-03B:** Convert the 8 pure table-DDL migrations and the 2 latest uncommitted migrations (`2026_12_22_030000`, `2026_12_22_040000`) while preserving exact PostgreSQL constraint/index names via `.name(...)` and verifying zero schema diff (`pg_dump --schema-only`).
- [ ] **ROXI-NATIVE-03C:** Convert the remaining hybrid migrations in domain batches while preserving exact constraint names referenced by later `DROP CONSTRAINT` statements, verifying zero diff between pre- and post-conversion `pg_dump --schema-only` on a fresh database plus full `cargo test` (Note: already-applied migrations in production never re-run, so exact constraint/index name parity is mandatory).
- [ ] **ROXI-NATIVE-03D:** Consider `laravel schema:dump` squashing strategy once schema stabilizes.

---

## Stage 4 — `ROXI-NATIVE-04`: Native Middleware, Auth Guards & Rate Limiting

- [ ] **ROXI-NATIVE-04A:** Remove starter `example_middleware` from `src/app.rs` and `src/http/middleware/mod.rs`.
- [ ] **ROXI-NATIVE-04B:** Define reusable `MiddlewareGroup`s (`authenticated`, `verified`, `admin`, `api_bearer`) using `Authenticate`, `RequireVerifiedEmail`, verified-admin `#[middleware]`, and native `Authenticate::via::<ApiTokens>()` request guard.
- [ ] **ROXI-NATIVE-04C:** Consolidate `Throttle` buckets and implement dynamic per-plan throttling backed by `UserPlan` / `UserLimitOverride` (`Throttle::per_minute(...).by(...).handle(request, next)`).

---

## Stage 5 — `ROXI-NATIVE-05`: Queues, Jobs, Workflows, Events, Listeners & Scheduler

- [ ] **ROXI-NATIVE-05A:** Remove starter `ExampleEvent`, `handle_example`, and `src/console/inspire.rs`.
- [ ] **ROXI-NATIVE-05B:** Move periodic scheduled callbacks (`webhooks_dispatch`, `cross_provider_transfers`, `mesh_transfer_expiry`) onto native `#[job]` structs (`Queueable`, `unique_for`, `retry_for`, `max_errors`) with `without_overlapping` / `on_one_server` scheduler guards.
- [ ] **ROXI-NATIVE-05C:** Introduce typed domain events (`#[derive(Event)]`) and listeners (`#[listener]`) for audit logging, cache invalidation, webhook dispatch, and transfer lifecycle transitions.
- [ ] **ROXI-NATIVE-05D:** Verify `event:list`, `route:list`, and `queue:work` smoke tests.

---

## Stage 6 — `ROXI-NATIVE-06`: Concurrency & Tasks, Processes, Cache/Locks & HTTP Client

- [ ] **ROXI-NATIVE-06A:** Replace application-level `tokio::spawn` / `tokio::time::sleep` / `tokio::time::timeout` with `laravel::task::{spawn, background, try_join!, map, timeout, sleep, spawn_blocking}` so context and tracing spans propagate automatically (retain raw Tokio strictly inside low-level MTProto/socket transport loops).
- [ ] **ROXI-NATIVE-06B:** Replace all 6 `std/tokio::process::Command` call sites with `laravel::process::Process` and cover them with `process::fake()` tests.
- [ ] **ROXI-NATIVE-06C:** Audit `src/observability/cache.rs` for native `cache::remember` / `cache::lock` / atomic cache patterns.
- [ ] **ROXI-NATIVE-06D:** Migrate standard outbound HTTP requests from raw `reqwest::` to `laravel::http::client` (keeping `reqwest` only where custom SOCKS5 proxy matcher or SSRF connector pinning is mandatory).

---

## Stage 7 — `ROXI-NATIVE-07`: Realtime Broadcasting, Notifications, Mail, Storage & Flags

- [ ] **ROXI-NATIVE-07A:** Replace starter `example-channel` in `src/routes/channels.rs` with authenticated private/presence channels (`users.{user}`, `transfers.{transfer}`, `workspaces.{workspace}`) using route model binding and `Authenticated<User>`.
- [ ] **ROXI-NATIVE-07B:** Add `#[event(broadcast(...))]` events (`TransferUpdated`, `WorkspaceActivityCreated`, `StorageNetworkUpdated`), optional `reverb` feature, and `@laravel/echo-react` client integration with authenticated snapshot resync fallback.
- [ ] **ROXI-NATIVE-07C:** Adopt `laravel::notification` (mail + Telegram/database channels) for security, sharing, and transfer alerts.
- [ ] **ROXI-NATIVE-07D:** Evaluate `laravel::storage` (local/S3 adapters) and `laravel::feature` (replacing ad-hoc env feature toggles where appropriate).

---

## Stage 8 — `ROXI-NATIVE-08`: Final Cleanup, Parity Reconciliation & Verification

- [ ] **ROXI-NATIVE-08A:** Reconcile `docs/FEATURE-PARITY.md`, `docs/ACTION-INVENTORY.md`, `docs/LARAVEL-CAPABILITIES.md`, and `docs/ROADMAP.md`.
- [ ] **ROXI-NATIVE-08B:** Remove any retired legacy import / starter leftovers confirmed unneeded.
- [ ] **ROXI-NATIVE-08C:** Run `bash scripts/check-domain-layout.sh`, `cargo fmt --all -- --check`, strict `cargo clippy --locked --all-targets -- -D warnings` (default, `--features grammers-client`, `--features opentelemetry`), full Rust test suite, frontend `vp check` / `tsc` / `test:frontend` / `build`, and browser E2E checks.
