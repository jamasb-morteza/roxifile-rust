# Local PostgreSQL and Redis isolation

Status: both local databases and their dedicated roles are provisioned. The three starter migrations and pg_trgm migration have been applied to `roxi_storage`. Laravel Rust integration tests use isolated numbered copies of the empty `roxi_storage_test` base database.

## Database names and roles

| Environment | Database | Login role | Privileges |
| --- | --- | --- | --- |
| Development/runtime | roxi_storage | roxifile_rust | Own only its database; no SUPERUSER, CREATEDB or CREATEROLE |
| Local integration tests | roxi_storage_test | roxifile_rust_test | Own its test database; CREATEDB for Laravel numbered disposable copies; no SUPERUSER or CREATEROLE |

Use separate PostgreSQL instances for production and local development. The configuration guard enforces exact database and role names; it does not prove that the configured server is the intended server or that the role has the expected privileges. Read/write overrides are disabled pending explicit endpoint validation. The runtime role does not own the legacy database and has no direct table grants there. A read-only audit found zero legacy relations with effective SELECT privilege. PostgreSQL still grants CONNECT to PUBLIC by default, so this role can establish a connection to the legacy database, but cannot currently select its relations. We deliberately did not revoke PUBLIC CONNECT or change legacy ACLs because that could disrupt the original application. If a strict no-connect boundary is required, isolate the Rust app on a separate PostgreSQL cluster or plan an audited pg_hba/ACL change after identifying every legacy client.

## Provisioning (administrator, dedicated resources only)

The development database `roxi_storage` is owned by `roxifile_rust`. The runtime role has LOGIN only, no SUPERUSER, CREATEDB or CREATEROLE. The test database `roxi_storage_test` is owned by `roxifile_rust_test`; this role has CREATEDB solely because Laravel Rust creates numbered test copies (for example `roxi_storage_test_1`). It has no SUPERUSER or CREATEROLE. Both credentials are generated independently and stored only in ignored local environment files with mode 0600.

```sql
CREATE ROLE roxifile_rust_test LOGIN NOSUPERUSER CREATEDB NOCREATEROLE;
\password roxifile_rust_test
CREATE DATABASE roxi_storage_test OWNER roxifile_rust_test;
REVOKE CONNECT ON DATABASE roxi_storage_test FROM PUBLIC;
```

The actual `.env` and `.env.testing` files are local, ignored and mode 0600. The examples contain placeholders only. `src/config/database.rs` validates the effective `DATABASE_URL`, connection type, database name and login role. Laravel Rust loads `.env.testing` for `for_testing()`; its `refresh_database()` builds numbered copies of `roxi_storage_test`, migrates each copy and wraps each test in a rollback transaction. The base test database intentionally remains empty.

See DATABASE-CONTRACT.md for the canonical pool, UTC and timestamp rules.

## Redis

The local development example uses queue/lock database 14 and cache database 15 on the local Redis host. These logical databases separate queue and cache within this environment; they do not prove isolation from other applications on the Redis server. Do not flush a shared Redis database. Use a dedicated Redis service per deployed environment, or distinct database numbers for every environment on a deliberately shared service. Queue keys are unprefixed, so never reuse a queue database across environments.

`.env.testing` replaces `.env` rather than merging with it. Its example and the application test harness use memory cache and synchronous queues by default (`src/testing.rs` also forces both settings). The framework's default Redis URL is still loopback port 6379, so a test that directly probes Redis must explicitly override it to a separately provisioned disposable service and use supported database numbers that do not overlap local 14/15 (for example 12/13 on a default 16-database Redis). Never run a real Redis integration test against the shared local or production service. Redis 7.2.4 currently installed is a local compatibility limitation; use a dedicated Redis 8 service for release/deployment.

## Validation sequence

1. Confirm `roxi_storage` and its restricted runtime role before local development.
2. Run `cargo run -- migrate:status` to inspect the migration ledger.
3. Run `cargo run -- migrate --force` only against the dedicated `roxi_storage` target.
4. Run `cargo test --locked`; tests load `.env.testing` and create isolated numbered copies of `roxi_storage_test`.
5. Run `cargo clippy --locked --all-targets -- -D warnings`, `cargo fmt --all --check` and `cargo check --locked --all-targets`.
6. Never run `migrate:fresh` against the original application database.



## Verified local state (2026-12-03)

- `roxi_storage`: UTF8, owner `roxifile_rust`; four migrations applied (including pg_trgm). Tables: `users`, `sessions`, `cache`, `cache_locks`, `jobs`, `job_batches`, `job_batch_jobs`, `failed_jobs`, and `migrations`. The unique users email index is present.
- `roxi_storage_test`: empty template database owned by `roxifile_rust_test`.
- Laravel Rust generated `roxi_storage_test_1`, `_2`, and `_3` during the test run. Each numbered database is owned by the test role and is safe for the framework to rebuild.
- Test role permissions: LOGIN and CREATEDB; no SUPERUSER or CREATEROLE. Runtime role: LOGIN; no SUPERUSER, CREATEDB or CREATEROLE. Development pool cap 10, test pool cap 1, both with microsecond precision.
- `cargo test --locked`: 26 passed across library, API, database integration and welcome tests. PostgreSQL model CRUD, bound query values, isolated database identity and migration state are covered.
- Strict all-target Clippy, formatting, all-target check and diff checks passed.
- The original `roxifile` database was not migrated or modified.

The pg_trgm migration (2026_12_03_180000_enable_pg_trgm) runs under the existing database owner. The host extension must be available; see [DATABASE-CONTRACT.md](DATABASE-CONTRACT.md). The latest suite passed 33 Rust tests and 3 Node byte-unit tests.

## Verified local state (2026-12-12)

- Development database `roxi_storage`, owner/login `roxifile_rust`, PostgreSQL 18.7: 88 migration records applied through batch 26; no pending migration files.
- The eight Mesh migrations `2026_12_11_000001`–`000008` were applied on 2026-12-12 after a verified custom-format backup. The QoS singleton has defaults revision 1, global/account/direction/peer limits 16/4/1/1, free-space floor 64 MiB, upload/download ceilings 8 MiB/s, adaptive disabled and fleet budget disabled. `mesh_bandwidth_leases` exists and is empty. Pre-migration Mesh device/transfer/root tables had zero rows.
- Backup: `/home/jamasb/Backups/roxifile-rust/roxi_storage-before-mesh-migrations-20261212T053213Z.dump` (336 KiB). `pg_restore --list` parsed 691 entries; SHA-256 `930b14b8812518ef54c3ba0305451fbfa8e495a7942dc288839c4dd594c666c9`.
- Post-migration local regression: 459 Rust tests passed, zero failed, 35 ignored; strict all-target Clippy and formatting passed. See [TESTING.md](TESTING.md) for the full evidence and logs.
- This update applies only to the local development database. No production/staging or legacy `roxifile` database migration, no service restart and no Mesh agent rollout occurred. Migrations are forward-only; retain the backup for recovery planning.

## Verified local state (2026-12-13)

- Development database `roxi_storage`, owner/login `roxifile_rust`: **91/91** migration records applied through batch 27; zero pending migration files.
- Applied `2026_12_12_000001_add_mesh_lan_scope`, `2026_12_13_000001_add_mesh_lan_identity`, and `2026_12_13_000002_add_mesh_control_sessions` on 2026-12-13 after verifying zero active sessions and zero rows in `mesh_devices`, `mesh_transfers`, and `mesh_shared_roots`.
- Backup: `/home/jamasb/Backups/roxifile-rust/roxi_storage-before-lan-v2-sessions-20261213T091724Z.dump` (350,974 bytes). `pg_restore --list` parsed 686 entries; SHA-256 `4e65b40eeff64362d11b7fa3bd5c8e22704e76d29b4dc62e19e675feaca20eda`.
- Verified `storage_mesh` 9/9 (1 Redis ignored), `admin_observability` 3/3, Mesh feature crates 36/36, workspace Clippy `-D warnings`, `vp check`, `test:frontend` 96/96, Vite build, and headless Chromium `test:browser` pass at baseline `af33d64`.
