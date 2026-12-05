# Storage reconciliation — local evidence audit

ROXI-10E.07, first increment, 2026-12-04.

Run the trusted operator command:

```bash
cargo run -- catalog:audit-storage USER_ID
cargo run -- catalog:audit-storage USER_ID --after TRANSFER_ID
```

The report is read-only and owner-scoped. It inspects at most 100 transfers
per page, plus one lookahead row, with a decimal transfer-ID cursor. Each page
uses one PostgreSQL statement, so object, binding, reference, deletion and cache
evidence comes from one statement snapshot. Separate pages are not a single
point-in-time snapshot. Bounded result size does not guarantee a bounded index
scan; representative large-library query plans remain to be measured.

The report includes transfer state, presence of the storage object, whether
any catalog entry references it (including trashed/hidden files), persisted
deletion state, currently authorized binding status, and recorded local spool
and cache reservation bytes. Findings distinguish a completed bound transfer
without its object, verification evidence mismatch, missing provider binding,
malformed or inconsistent receipt, missing managed spool identity, unreferenced
object without deletion intent, deletion intent with references, unavailable
connection authorization, mismatched deletion locator, cache size mismatch
and inconsistent reclamation state. Registry authorization is not proof of
current Telegram connectivity. An unavailable connection can be expected after
invalidation and should not be mistaken for missing content.

Only local durable evidence is checked. No credentials, account IDs, remote
locators or user filenames are emitted. The command does not touch the spool
filesystem, hash content, enumerate Telegram messages, open a provider
session, repair rows, enqueue deletion or republish anything. The reservation
values are ledger values, not measurements of physical disk space. The
existing spool:audit-orphans command remains a separate read-only filesystem
inventory; neither audit establishes remote absence or permits automatic
destruction. Provider inspection, content verification, durable audit history,
and reconciliation/repair policy remain open. Versioning must integrate all
future reference types with the deletion fence before implementation.

Validation: 3 isolated PostgreSQL/simulator tests passed, including expected
active, verified, trashed, pending deletion and reclaimed states; intentionally
inconsistent receipt/orphan report without repair; owner separation and 100+1
pagination. Strict Clippy passed for default and Grammers configurations.
Formatting and diff checks passed. No migration, actual Telegram operation,
production database mutation or commit. This increment does not close the
complete storage reconciliation checklist.


## Remote evidence audit — second increment

An explicit operator command now inspects a single existing referenced
verified object using the exclusively restored personal Telegram runtime:

```bash
cargo run --features grammers-client -- telegram:audit-storage USER_ID SESSION_ID API_ID OBJECT_ID
cargo run --features grammers-client -- telegram:audit-storage USER_ID SESSION_ID API_ID OBJECT_ID --full
```

The operator confirms before opening the connection. The immutable
owner/session/account/DC binding, completed transfer receipt, stored size,
source/verified digests, verification timestamp, canonical message/document
locator, publication key, surviving logical reference (including trashed
entries) and absence of a deletion intent are required. No arbitrary remote
message ID can be supplied. The check is restricted to referenced objects,
not deletion tombstones or unresolved publications. Those retain their
separate workflows.

A matching explicit provider absence response is the only absence evidence.
For a present document, inspection checks identity, size, deterministic
filename and caption using the original publication verification contract.
MetadataMatches is not a content hash check. With --full, read sequential
512 KiB chunks, require exact expected lengths, compute SHA-256 without
creating a local cache, and inspect identity again after the hash. Full
audits are limited to 64 MiB per object, 30 seconds per RPC and 120 seconds
for the remote phase. Larger files can still use metadata-only inspection.
No automatic retry, reference refresh, persistent audit scheduler or
account-wide FloodWait policy is introduced. Provider rate-limit responses,
timeouts, inconsistent metadata/content and generic unavailable responses
remain separate observations; a failed read never proves absence.

Recheck the same local evidence after the remote operation. If it is no
longer eligible or differs, discard the result as LocalEvidenceChanged.
This is a point-in-time observation, not a global atomic snapshot or proof
of future remote availability. No file/catalog/transfer/deletion mutation,
provider deletion, publication or download-cache creation is performed.
The normal exclusive runtime lease and session persistence still apply.
Output is a redacted object ID and outcome; no raw locator, hash, credentials
or content. No durable remote-audit history is written.

Validation: 2 new isolated simulator tests and 3 previous local-audit tests
passed together (5/5). New tests cover metadata and full digest match,
changed caption, changed byte, explicit absence, generic absence RPC
failure, wrong account, rejection of purged objects, unchanged transfer
snapshot and absence of deletion requests or new publications/deletions.
Strict Clippy passed with and without Grammers; format/diff checks passed.
No actual Telegram connection or ordinary user data was used in testing.
Dedicated time-budget, size-limit, FloodWait and concurrent evidence-change
fault tests, live verification, filesystem/ledger cross-check, durable
audit history and recovery/repair policy remain open. No schema or
dependency changes. ROXI-10E.07 remains partial.


## Local filesystem and reservation integrity — third increment

The operator may inspect one managed transfer on the configured private
spool root:

```bash
cargo run -- spool:audit-integrity USER_ID TRANSFER_ID
cargo run -- spool:audit-integrity USER_ID TRANSFER_ID --full
```

The root identity (device/inode) and persisted global/user limits must match.
The transfer must belong to the supplied owner. The existing stable
per-transfer lock is opened read-only, without creation, and acquired
nonblocking. MissingLock is inconclusive (including legitimately unstarted
uploads); Busy and UnsafeLock also provide no content verdict. Under the
same lock, read the current database evidence and inspect both generated
.data and .cache names through the pinned directory descriptor. Use
read-only, no-follow, nonblocking opens and require a regular, service-owned
0600 file with a single link. The audit never resolves arbitrary paths.
The blocking read retains the lock even if its async caller is cancelled.

For each file, report declared reservation, committed prefix and observed
logical length. Partial upload/cache reservations cover the full declared
length, so observed bytes below the reservation are not by themselves a
discrepancy. Distinguish no expected file, not started, missing committed
bytes, short file, uncommitted tail, unreserved file, excess reservation,
cleanup pending, unsafe path and I/O unavailability. Cleanup intent can
legitimately outlive the file; do not infer missing data or release a
reservation from that condition. Metadata-only mode checks length, not hash.

With --full, hash an exact-length complete retained spool or ready cache
only when the completed object's immutable verification evidence supplies
its expected digest. Read in bounded chunks (512 KiB) and cap hashing at
64 MiB per physical file. Partial/unverified content does not receive a
positive content verdict. Check length and modification/change timestamps
again after hashing; recheck the selected database evidence under the lock
before returning a verdict. This protects cooperative writers; it is not
proof against arbitrary external filesystem mutations. No wall-clock
deadline is asserted for blocking local I/O.

The separate budget snapshot sums all managed non-cleaned spool reservations
and existing cache reservations, using PostgreSQL NUMERIC aggregation and
decimal string output. Compare global and requested-owner totals against
their persisted limits. This is a declared-capacity ledger check, not a
measurement of allocated filesystem blocks, nor an atomic snapshot together
with the preceding file inspection. Large-library aggregate performance
has not been benchmarked. Unknown files remain the responsibility of the
existing spool:audit-orphans inventory.

No file creation, truncation, unlink, LRU update, receipt/state update,
reservation release or automatic repair is performed. Normal filesystem
read access may affect OS atime. No new dependency or migration.

Validation: 3 new isolated PostgreSQL/simulator tests passed, including
legitimate partial upload, missing lock without creation, busy lock,
uncommitted tail left intact, short and missing data, cross-owner rejection,
complete spool and ready cache hash matches and corruption, unchanged cache
row, symlink rejection and a deliberately over-limit synthetic ledger.
Previous 5 storage audit tests reran successfully (8 distinct tests).
Strict Clippy passed in default and Grammers configurations; formatting and
diff checks passed. No ordinary user files or live Telegram operations.
Dedicated size-limit/cleanup-pending/concurrent DB-change fault tests,
large-library scan measurements, live remote verification, durable audit
history and repair policy remain open. ROXI-10E.07 remains partial.

## Durable reconciliation history — fourth increment

History is explicit opt-in. The original observation commands remain
nonmutating unless --record is supplied. For a single owned transfer:

```bash
cargo run -- catalog:record-audit USER_ID TRANSFER_ID
cargo run -- spool:audit-integrity USER_ID TRANSFER_ID --full --record
cargo run --features grammers-client -- telegram:audit-storage USER_ID SESSION_ID API_ID OBJECT_ID --full --record
cargo run -- catalog:audit-history USER_ID TRANSFER_ID
cargo run -- catalog:audit-incidents USER_ID TRANSFER_ID
cargo run -- catalog:acknowledge-audit USER_ID TRANSFER_ID INCIDENT_ID LAST_RUN_ID
```

The additive 150006 migration creates storage_audit_runs and
storage_audit_incidents with owner/transfer composite foreign keys, constrained
states and bounded redacted JSONB check evidence. A run is allocated before
inspection and completed in a short transaction. No database lock is held
during network or filesystem I/O. Begin, finish and acknowledgement serialize
on the existing transfer row. For each source, an older overlapping run that
finishes after a newer run starts is superseded; it cannot change incidents.
A running row older than ten minutes is marked interrupted when a later
same-source audit starts; this does not assert the previous process died.
A late completion of an interrupted run cannot change incidents.
Unavailable/failed observations do not imply absence or recovery.
Remote recording begins after the runtime has successfully restored.

Incidents are unique by owner, transfer, check kind and symbolic finding code.
Repeated findings increment the occurrence counter and retain the same case;
acknowledgement records operator review, not repair. Acknowledgement requires
the currently observed last_run_id. A later recurrence after resolution
reopens the case. A complete catalog snapshot can clear a predicate no
longer observed. For local and remote checks only a positive observation
of the same kind clears its incidents. In particular metadata or length
success never clears an earlier content hash mismatch; not-started,
cleanup-pending, missing-lock, busy and other inconclusive observations do
not clear cases. Resolution is an evidence observation, not a guarantee of
future availability. Separate pages are not a global atomic snapshot.

History and incident commands return at most 50 rows per request, with
--before and --after cursors respectively. Only symbolic findings and run
metadata are recorded: no filenames, actual digests, credentials, provider
locators or content. The displayed reservation aggregate is not persisted
as a per-transfer incident; owner/global budget history remains separate
future work. No automatic history retention/purge or scheduler is enabled.

### Conservative manual recovery policy

1. Preserve all remaining verified sources and original receipts. Do not
   truncate, unlink, republish, alter a binding, release quota or settle a
   deletion based on an incident or a missing/failed observation.
2. Acknowledge the case against its latest run, then repeat the relevant
   check. For uncertain RPC or lock availability, wait for the existing
   worker/lease and provider retry policy. Never bypass session ownership.
3. For an uncommitted tail, use only the existing fenced ingress recovery
   path. For a lost local source with a positively verified remote object,
   consider the existing verified-cache workflow only if its admission
   contract permits it. Otherwise retain evidence and require an explicit
   recovery workflow. No forced eviction or ledger edit is authorized here.
4. For receipt/identity/digest discrepancies or explicit remote absence,
   retain the catalog and any local copy; investigate independently. Do not
   infer permission to create a replacement publication. Recheck the relevant
   evidence after an authorized repair; acknowledgement alone cannot close it.

Validation: four new isolated PostgreSQL/simulator tests passed, including
deduplication, stale acknowledgement rejection, reopen, owner isolation,
metadata-only/busy checks preserving hash incidents, remote verification,
deterministic out-of-order completion, interrupted runs and bounded history.
Five database tests and all eight prior storage-audit regression tests
passed (17 distinct tests). Strict Clippy passed with and without Grammers.
No live Telegram operation, real user file mutation or shared development
database migration. No actual process-crash or two-connection stress test
of the new history ordering; no automatic recovery implementation.
The local reconciliation implementation is complete as a review candidate;
live provider QA, full fault coverage, large-library performance and release
gates remain open. Lost-source repair is ROXI-10E.08, not an audit side effect.

The first explicit recovery increment now supports reconstructing a missing reserved retained spool or ready cache from exact verified Telegram content. See FILE-RECOVERY.md. Audit acknowledgement still never authorizes repair.
