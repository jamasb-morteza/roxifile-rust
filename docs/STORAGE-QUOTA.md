# ROXI-10D.08 — Durable storage quota

2026-12-06. Local acceptance PASS for per-owner application-managed
Telegram storage accounting. This does not measure Telegram's actual
account capacity or certify production readiness.

## Contract

The PHP reference StorageAccounting and EnsureStorageCapacity distinguish
durable storage and temporary transfer capacity. The Rust rewrite charges
each independently bound transfer once, not each file entry: logical
copies and historical version references share immutable storage identity.
Identical SHA-256 across independent publications does not deduplicate.

Migration 2026_12_06_000006_storage_quota_accounting adds the per-owner
storage_quota_limits policy/serialization row, owner binding index and
storage_quota_charges view. Initial default is 10737418240 bytes (10 GiB)
from ROXIFILE_STORAGE_DEFAULT_USER_LIMIT_BYTES, following the legacy
default. The value is persisted on first admitted binding; changing the
environment default does not update existing rows. Existing bound
transfers are included in usage without backfilling counters. Before
first admission the read-only report uses the configured default.
Existing over-limit usage is retained, not deleted or retroactively
invalidated. No user-facing limit editing or per-connection cap yet.

The authorized new provider binding locks/initializes the owner quota
row with an UPSERT, reads the aggregate charge and admits only if the
entire new size fits. The same transaction inserts the binding; replays
of identical eligible bindings do not reserve twice. Normal and
protected TUS create use the same admission path; HTTP 507 rolls back
the new transfer/reservation/binding if durable quota is exhausted.
TUS creation uses the owner-before-spool lock order. Direct unbound
spool reservation remains temporary-only until provider binding.
The admission guarantee is for the application path, not privileged
SQL writes that bypass it. Existing direct internal staged reservations
must use the binding service to acquire remote capacity.

Each bound transfer reserves total_bytes including protected ciphertext
overhead; completion switches its classification from reserved to
verified without a second charge. Unknown publication, paused/failed
or otherwise unsettled transfers remain conservatively charged.
Cancellation releases only after cancelled + cleaned, no publication
or file locator, no storage object and no unresolved part claim.
Trash, restore, logical copies, version changes, and ordinary spool
retirement do not release durable capacity. Final catalog purge keeps
the charge in retirement_pending; only the existing reclaimed receipt
(after verified provider absence and durable local cleanup) releases it.
Repeated settlement cannot release twice. Download cache and repair
reservations remain under the independent local disk budget.

Authenticated GET /files/quota is owner-only and private/no-store:
limit_bytes, charged_bytes, remaining_bytes (clamped at zero),
reserved_bytes, verified_bytes, retirement_pending_bytes,
logical_file_bytes and logical_file_count, all decimal strings.
Logical fields describe current file references including trash and
hidden descendants; historical objects are accounted in the durable
charge, not repeated in logical current-file totals. Logical bytes
are informational, not a second enforced storage cap. No dashboard
UI change in this increment. One SQL snapshot and PostgreSQL numeric
sums avoid double count at the reservation/completion transition and
integer overflow in aggregate sums.

## Evidence

PID 508698 passed sharing boundary regression. PID 511717 passed the
new ordinary/protected HTTP quota test, then failed test compilation
due to an unqualified CacheTick; corrected test import. PID 512467
passed lifecycle and private independent-pool contention test.
PID 515539 exit 0: 32 TUS HTTP + 17 persistent spool + 34 Telegram
provider + 14 file catalog + 11 focused simulator + 3 private-cluster
cases (quota race, protected restart, real Chromium file manager)
= 111 distinct top-level tests, zero final failures. One opt-in Redis
case ignored. Rustfmt, shell syntax and git diff checks passed.

HTTP: 20 ordinary + 80 protected bytes fill 100-byte limit; both
additional upload types rejected with 507 and no orphan reservation.
Owner-only report; cancellation retains charge until cleanup, then
80 bytes can be admitted again. Lifecycle: two independently published
64-byte objects at 128-byte quota; alias increases logical bytes only;
version append retains both objects, spool retirement/cache change
only temporary budget, purge holds 128 bytes until each remote
absence + cleanup receipt; final charged and spool totals zero.
Private cluster: separate DB pools, pre-reserved 60-byte sources,
100-byte owner cap, exactly one provider binding admitted (60 remote,
120 physical), identical replay free; no spool lock arbitrates this
binding race. Protected restart resumes exact staged bytes; ordinary
Chromium upload/download/copy/metadata/move/trash/purge succeeds.

## Remaining scope

Per-connection caps (ROXI-03C.06), quota administration and UI,
multi-host production-scale performance/query plans, provider-native
quota discovery, independent security audit, real Telegram/Grammers
and sharing/protected catalog admission semantics remain separate.
Failed/uncertain terminal transfers are intentionally not released
without durable settlement proof. No provider deletion on real
accounts, no actual development database migration, no commit/push,
branch or worktree. No separate first-initialization race test or
privileged SQL bypass protection claimed.
