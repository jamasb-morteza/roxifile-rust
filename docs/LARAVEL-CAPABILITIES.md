# Laravel Rust capability matrix

## 0.4.0 decisions · 2026-12-18

The registry dependency moved from 0.3.0 to 0.4.0 with the existing PostgreSQL, Redis and SQS features. [Release](https://github.com/laravel/rust-framework/releases/tag/v0.4.0). The installed upgrade guide identified no existing framework ULID keys, Typesense literals, conflicting load_where members or old choice-rule syntax needing migration. Old remember-me cookies require a fresh login after session expiry. No new environment key is required for these changes.

| API | Application decision |
| --- | --- |
| Precognition, validation.md | Drive creation and managed Telegram policy editing accept live field validation. Only declared input rules run. The action still validates owner, target and quota on submit. Keep login, pairing consumption and MTProto calls outside validation. Client integration remains open. |
| Unique jobs, queues.md | ReceivePairings uses the managed account ID as unique_id for two minutes with a 90-second job timeout. PostgreSQL session ownership remains authoritative. Bound the single periodic TransferMaintenance dispatch lock to eight minutes for three 120-second attempts plus 40 seconds of backoff and scheduling margin. Use a shared cache per deployment with an isolated namespace. Preserve the spool guard and PostgreSQL leases when locks expire or local fallback runs. |
| Debounced jobs, queues.md | Consider debounce_for and debounce_id for rebuilding the latest derived media index. Never discard individual Inbox receipts or upload operations. |
| Filtered relationships, model-relationships.md | Consider with_where and load_where for scoped admin read models when native relationships exist. Keep atomic quota and authorization SQL. |
| Authentication, authentication.md | Evaluate current-device logout for account settings and native attempt throttles against the existing route throttle. Avoid applying two different lockout policies. |
| Transaction outcomes, database.md | Use db::observe_transaction() for best-effort commit/rollback metrics. Keep durable receipts and outbox writes in the transaction because an observer can be lost on process exit. |
| Selective throttling, rate-limiting.md | Pairing can count invalid confirmations via check and hit while retaining a separate overall request limit and durable attempt cap. |
| Listener inventory, events.md | Run event:list in release smoke checks to inspect synchronous and queued listeners for transfers and future imports. |

## Historical capability baseline

Baseline: installed `laravel-rust` 0.1.5, features `database-postgres`, `redis`, `sqs`. Evidence: version-matched docs bundled with the installed crate and starter source. API availability is not a successful runtime integration test.

| Requirement | Native Laravel / exact docs | Rust contribution | Selected approach | Validation / limitation |
| --- | --- | --- | --- | --- |
| Bootstrap / routing | `Application::configure`, `with_routing`, `.health("/up")` — routing.md | Typed handlers | Retain starter, separate readiness from liveness | `/up` does not test dependencies |
| PostgreSQL | `Database::from_env`, `db::query!`, SQLx, migrations — database.md, migrations.md | Typed IDs, checked arithmetic | PostgreSQL only; dedicated databases | Local 18.7 available; Rust starter currently points to legacy database; migration blocked until isolation |
| Test database | `for_testing`, `refresh_database` — testing.md | Isolated test processes | Dedicated test role/database; numbered copies | Requires CREATEDB for test role, never grant to runtime role |
| Redis | Named connections `default`, `cache` — redis.md | Bounded tasks | Separate queue/cache databases or dedicated Redis instance | Local Redis 7.2.4, target 8 not yet verified; queue keys unprefixed |
| Cache & locks | `laravel::cache` — cache.md | Fencing + ownership state | Native cache/atomic locks; PostgreSQL fencing | Redis flush ignores prefix; durable fencing still required |
| Queues | Native `queue:work` — queues.md | Tokio data-plane tasks | Queue orchestration, not job per part | Runtime test pending |
| Workflows | Native durable database store — workflows.md | Typed state | Durable lifecycle transitions | Requires delayed-job capable queue; persistence test pending |
| Authentication / policies | `with_auth`, `#[policy]` — authentication.md, authorization.md | Typed ownership | Native guards and authorization-aware queries | Starter session guard exists, actual auth flows pending |
| Social login | social-login.md | Typed errors | Native integration evaluation | Google flow and legacy passkeys/2FA parity pending |
| Broadcasting | broadcasting.md, websockets.md | Coalesced progress | Native event publishing; authenticated snapshot recovery | **0.1.5 `reverb:start` is development-only, single-process**; self-hosted production alternative required |
| Scheduling / tasks | scheduling.md, tasks.md | Bounded concurrency | Maintenance and probe scheduling | Runtime pending |
| Request / response streaming | requests.md, responses.md, installed `src/stream.rs` | Tokio IO and backpressure | Validate streaming before TUS design | End-to-end streaming proof pending |
| Storage | filesystem.md | Provider capability traits | Laravel Storage for local/S3 when appropriate | S3 Cargo feature not enabled; Grammers candidate pending |
| Search | search.md, queries.md | Typed filters | PostgreSQL first, authorized queries | Index and query plan validation pending |
| Frontend | inertia.md | Strict TypeScript | Existing React/Inertia/Vite starter | Runtime UI parity pending |
| Logging / tracing | logging.md, tracing.md | Structured redaction | Native tracing | OpenTelemetry feature not enabled |
| Encryption | encryption.md, hashing.md | Explicit secret boundaries | Native server-managed secret encryption; existing Web Crypto protocol for E2EE | ROXIF001 compatibility not validated |

## Blocking feasibility checks

Grammers authentication/session, proxy routing and low-level multipart behavior are not yet proven. Do not select alternative clients or remove functionality without evaluation. TUS streaming, database-backed workflow restart, and production broadcasting must pass dedicated tests before release.
