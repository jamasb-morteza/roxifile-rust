# Laravel Rust capability matrix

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
