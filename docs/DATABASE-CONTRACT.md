# PostgreSQL database contract

Status: local PostgreSQL 18 integration verified; production sizing and deployment topology remain pending.

## Connection pooling

RoxiFile uses Laravel Rust's native SQLx PostgreSQL pool. Do not create a second application-level pool or open a new pool per request.

| Environment | DB_MAX_CONNECTIONS | DB_TIME_PRECISION |
| --- | ---: | ---: |
| Local development | 10 | 6 |
| Integration tests | 1 | 6 |

DB_MAX_CONNECTIONS is the maximum number of physical connections per application process and per configured host pool, not a global server-wide limit. Budget the sum across web instances, queue workers, schedulers, and read/write endpoints against PostgreSQL max_connections, preserving capacity for administration and maintenance. The current local PostgreSQL server allows 100 connections; this does not imply that a future production server should use the same pool size.

Laravel Rust native defaults are retained for other pool controls: lazy pool opening, 30-second acquire timeout, 10-minute idle timeout, 30-minute maximum connection lifetime, and its built-in idle-aware connection health check. Pool size is configurable through DB_MAX_CONNECTIONS; zero is rejected during configuration. No custom pool or per-request pool is introduced.

The test role may create numbered disposable databases because the framework test harness clones the isolated roxi_storage_test base database. It remains non-superuser and cannot create roles.

## UTC and timestamp semantics

- Every absolute instant in application code uses laravel::time::Timestamp (Jiff), not a local wall-clock date-time.
- The application explicitly initializes each PostgreSQL physical connection with SET TIME ZONE 'UTC'. SQLx also defaults PostgreSQL sessions to UTC.
- Laravel Rust schema-builder timestamp, timestamps() and soft_deletes() columns on PostgreSQL are TIMESTAMP WITHOUT TIME ZONE. Laravel writes and reads these instants as UTC. Treat their stored values as UTC by contract; never reinterpret them using the server or user's local timezone.
- Use laravel::time::civil::DateTime only for a wall-clock value that intentionally has no timezone, such as a local appointment. Store the applicable IANA timezone separately whenever that wall-clock value must be interpreted as an instant.
- User-facing timezone conversion belongs at the presentation boundary. Convert a UTC Timestamp to the user's chosen IANA timezone for display; do not mutate the stored instant.
- DB_TIME_PRECISION=6 is enforced at application configuration time as the canonical contract: microseconds, the maximum supported by PostgreSQL and Laravel Rust. A different value fails closed rather than silently creating a schema with mixed precision. Framework-created time columns use the same precision by default. Do not set a lower connection precision or create a lower-precision time column without a reviewed migration and an explicit compatibility decision.
- date values remain calendar dates and must not be converted to UTC instants.

## Migration and test policy

- Migrations are forward-only. Change an applied schema with a new migration; never edit a migration that has already run.
- Current starter migrations already created temporal columns at precision 6. No destructive schema rewrite was needed for this contract.
- Integration tests verify the effective SQLx pool maximum, PostgreSQL session timezone, and precision of every framework-created temporal column.
- Before adding transfer tables, use Timestamp for lease acquisition/expiry, state transitions, retries, part acknowledgements, and audit events. Use BIGINT for byte counts and offsets. Keep timestamps and monotonic elapsed durations conceptually separate.


## PostgreSQL extensions

The current rewrite specification requires pg_trgm and PostgreSQL built-in full-text search. The forward-only migration 2026_12_03_180000_enable_pg_trgm installs pg_trgm in public under the existing restricted database owner and verifies the similarity function is callable. The migration fails if the extension is unavailable or not usable in the expected schema; no privilege escalation or silent fallback. The host must provide the extension files before deployment.

- pg_trgm: required now for future filename and fuzzy-search indexes. Local version 1.6.
- PostgreSQL full-text search and JSONB: built-in, no extension required.
- pgvector (extension name vector): deferred to semantic search as explicitly required by the rewrite specification; host has version 0.8.7 available, not installed. This extension is not trusted and requires separate administrator provisioning when needed.
- pgcrypto, unaccent, btree_gin and uuid-ossp: not required by the current phase; not installed speculatively.

No index for an application file table is created yet: search schema and workload-dependent indexing belong to Phase 12. Tests verify the extension and actual similarity results in isolated test copies; no search throughput claim.

## File sizes and byte offsets (ROXI-01B.08)

- PostgreSQL: BIGINT NOT NULL with CHECK (value >= 0) for nonnegative byte values. For transfer rows additionally require confirmed <= ingress <= total, and validate ranges and lease generation independently. The future durable schema must apply these constraints explicitly.
- Rust: ByteCount is the shared bounded integer (0 through i64::MAX). FileSize, ByteOffset and ByteLength are distinct validated types with checked conversion to/from i64. PartIndex stays u32; persistence must use BIGINT or enforce a narrower provider limit before using INTEGER.
- Checked arithmetic: ByteOffset::advance and distance_from reject overflow and underflow; ByteRange uses half-open [start,end), permits an empty range at EOF, and rejects any end beyond FileSize. Existing PartPlan uses the same range constructor.
- JSON wire values: canonical ASCII decimal strings, no numeric JSON token, sign, leading zero (except "0"), fraction, exponent or whitespace. Maximum 9223372036854775807. This preserves values above JavaScript Number.MAX_SAFE_INTEGER. Rust Serde implements this on the three typed units. TypeScript helpers parse, format and validate using bigint.
- HTTP TUS decimal headers use the same validated nonnegative range; HTTP Range conversion from inclusive end requires a checked +1. Actual TUS and HTTP Range handlers remain future work.
- Browser Blob/File APIs use Number for size/offset; reject unsafe values before conversion at that boundary, never blindly coerce bigint. Provider file-size and part limits, quota and storage limits are stricter independent constraints. The BIGINT maximum is a representation limit, not a supported upload size.
- Unknown size is represented by an explicit optional value where allowed, never by -1 or another sentinel.

Implementation: src/support/transfers.rs, src/support/transfers/byte_units.rs, resources/js/lib/byte-units.ts. Tests in tests/database.rs use a temporary table with real BIGINT checks, including negative values and invalid cursor ordering; no durable transfer table is created in this phase. Run npm run test:byte-units for the three Node tests.

Evidence (2026-12-03): 33 Rust tests and 3 TypeScript/Node tests passed. Strict all-target Clippy and Rust formatting passed, frontend typecheck passed. Development migration ledger contains four applied migrations. Production deployment validation remains open.

## Durable upload tables

The upload_transfers and upload_transfer_parts tables now enforce the nonnegative BIGINT cursor contract and part geometry constraints. The durable SQL adapter uses TIMESTAMPTZ(6) explicitly for absolute lease, retry and acknowledgement instants and PostgreSQL clock_timestamp() for expiry; the original framework-created model columns retain their established UTC timestamp contract. All writes are fenced and scoped by the adapter. Five migrations are applied to the development database. See TRANSFER-ENGINE.md for remaining integration gates.

The sixth migration adds upload_provider_generations plus durable publication, verification and cleanup evidence. Its constraints require a publication intent and matching verification evidence for completed rows, settlement timestamp for cancelled rows, and consistent cleanup timestamps. The generation history prevents provider ID reuse within one transfer.


## Persistent spool reservation schema

Migration 2026_12_03_210000_add_spool_reservations adds nullable unique upload_transfers.spool_key and the singleton upload_spool_budget row. The row binds the database to one local spool root identity (st_dev, st_ino) and immutable global/per-user reservation limits. A FOR UPDATE lock serializes quota reservations across workers. Non-cleaned rows consume declared-size quota; disk capacity accounting additionally sums the still-unwritten portion of active reservations and preserves the configured free-space floor. The adapter rejects a different root identity or different limits rather than silently mixing local spool roots.

The spool is deliberately single-host/local-filesystem only. A shared PostgreSQL database cannot be used with multiple independent local spool roots. Multi-host storage and distributed locking require a separate reviewed design.


## Telegram session registry

Migration 2026_12_04_010000_create_telegram_sessions adds an owner-scoped registry with a unique verified Telegram account ID across authorized rows, fenced non-expiring owner tokens, and an authenticated encrypted session snapshot. Credentials and permanent auth keys are not stored in plaintext fields. See TELEGRAM-SESSIONS.md for key management, ownership, snapshot bounds and recovery limitations.


The additive 2026_12_04_090000_add_telegram_publication_receipts migration adds upload_transfers.telegram_message_id, checks positive receipt IDs against a durable publication state/intent, backfills canonical bound locators, and enforces a partial unique destination/message index. The test schema now has 16 migrations. A receipt is not a verified storage object; verified bytes, digest and atomic catalog completion remain mandatory. Applied to roxi_storage on 2026-12-04; local PostgreSQL integration and simulator tests passed.

The additive 2026_12_04_100000_create_proxy_registry migration adds owner-scoped telegram_proxies, a composite session assignment foreign key, and revision/token-fenced telegram_proxy_probes history. Isolated test databases now contain 17 migrations; the migration also ran successfully on roxi_storage. The route is encrypted and bound to owner, ID and revision.

The additive 2026_12_04_110000_extend_proxy_diagnostics migration widens the fixed diagnostic layer constraint and adds nullable, typed HTTP status, DNS answer count and namespace TCP counter deltas with layer constraints. The isolated test database migration count is 18. Existing probe evidence remains valid.

The additive 2026_12_04_120000_create_proxy_probe_runs migration adds the PostgreSQL admission singleton and durable owner/revision/token-scoped run envelopes. Existing samples are grouped into legacy runs without invented total duration. The isolated test migration count is 19.

The additive 2026_12_04_130000_create_object_deletion_requests migration adds owner-composite last-reference deletion intents, reciprocal storage-object-row-lock triggers on file/cache reference creation and intent creation, and a target-directory lookup index. Isolated test databases contain 20 migrations. No historical orphan objects are automatically queued.

The additive 2026_12_04_140000_add_provider_deletion_settlement migration extends last-reference requests with fenced lease, dispatch intent/frozen locator, ACK, verified absence and reclamation timestamps/state constraints. The isolated test database migration count is 21. Audit tombstones are retained after local reclamation.

The additive 2026_12_04_150000_add_file_custom_metadata migration adds per-entry JSONB custom_metadata and nonnegative metadata_revision to files. Copies inherit a snapshot; no storage-object content or provider binding is changed. Isolated test databases contain 22 migrations.

The additive 2026_12_04_150012_create_storage_reconciliation_history migration adds owner/transfer-bound audit runs and deduplicated incidents, redacted bounded evidence and same-source ordering. Audit history has no authority over provider or file lifecycle operations. See STORAGE-RECONCILIATION.md. The isolated test database now applies 28 migrations.

The additive 2026_12_04_150007_create_file_versions migration backfills immutable version 1 snapshots, enforces owner-scoped current-version projection and historical reference/deletion fencing. The isolated test database now applies 29 migrations. See FILE-VERSIONING.md.

The additive 2026_12_04_150008_create_source_repairs migration adds durable per-object/target repair journals and retained quarantine reservations, included in spool/cache quota admission, local audit totals and reclamation fencing. See FILE-RECOVERY.md. The isolated test database now applies 30 migrations.

The additive 2026_12_04_150009_add_quarantine_release_receipts migration adds ordered release intent/completion timestamps. Released journals retain historical evidence but no longer consume quarantine quota or prevent reclamation. See FILE-RECOVERY.md. Isolated test databases apply 31 migrations.

The additive 2026_12_04_150010_add_abandoned_repair_receipt migration preserves abandoned journal evidence and excludes safely abandoned reservations from active accounting and reclamation fencing. Isolated test databases apply 32 migrations. See FILE-RECOVERY.md.

The additive 2026_12_04_150011_add_source_repair_generations migration backfills generation 1, uses a generation-scoped repair primary key, and enforces one active journal per object/physical target. Released/abandoned history is retained; generation-specific quarantine paths and explicit command pins prevent stale cross-generation operations. Isolated test databases apply 33 migrations. See FILE-RECOVERY.md.

Integration note: upstream TUS source digest migration retains 150006; the independent local storage audit history migration is now 150012. The combined migration set contains 34 files. Previous per-increment counts are historical.
