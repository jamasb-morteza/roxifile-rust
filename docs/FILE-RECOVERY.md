# File recovery — ROXI-10E.08

First increment, 2026-12-04. Explicit recovery of missing physical sources.

```bash
cargo run --features grammers-client -- telegram:recover-source USER_ID SESSION_ID API_ID OBJECT_ID
cargo run --features grammers-client -- telegram:recover-source USER_ID SESSION_ID API_ID OBJECT_ID --cache
```

The operator must confirm and restore the exact authorized personal session.
A completed, referenced, managed object with immutable verification evidence,
matching canonical receipt and no deletion intent is required. Historical
version references count. Only a missing retained spool or missing ready
cache with its existing reservation is eligible. No unreserved allocation,
metadata/receipt rewrite, new publication, remote deletion or automated
incident resolution occurs. Existing paths (even corrupt files and symlinks)
are never replaced. The stable lock excludes cooperative readers and writers.

Read the exact document with bounded 512 KiB chunks and validate every
acknowledged part, expected lengths and complete SHA-256. Stage in an
anonymous private Linux O_TMPFILE inode in the configured spool root.
Check free-space admission and limit each operation to 64 MiB. Fsync and
read back the complete staged content; recheck exact remote metadata.
Under short final database locks recheck binding/session, reference,
deletion fence, target evidence and root identity. Install via no-replace
linkat from the still-open inode through /proc/self/fd, then fsync the
root directory. An incomplete anonymous inode has no visible destination
and is released when its final descriptor closes. This requires Linux
and filesystem/procfs support for O_TMPFILE and linkat; unsupported
environments fail closed. A failure during final directory fsync can
leave a fully verified installed file; inspect before retrying.

Network calls are bounded at 30 seconds each, with a 120-second staging
and verification timeout after the initial metadata RPC. Blocking
filesystem work can outlive an async timeout but retains its descriptor
and lock. No automatic retry is introduced. Existing reservations remain
unchanged; capacity admission is conservative, not a global atomic free
space guarantee against unrelated disk activity.

After recovery, run the existing recorded local audit to verify the
source and resolve its incident by positive matching evidence. Previous
trash and version restore operations remain available. No existing corrupt
file is discarded, quarantined or overwritten by this command. For missing
remote content, preserve all remaining verified local copies and historical
references; no republish is authorized. Full database/host disaster recovery,
safe accounted quarantine/replacement, local-to-local repair, larger objects,
operator UI, persistent repair receipts, actual crash/concurrent fault tests
and live Telegram acceptance remain open.

Validation: 2 new isolated PostgreSQL/simulator tests passed. Reconstructed
missing retained spool and ready cache bytes; local digest verified;
reservation and transfer/cache row snapshots unchanged; refusal of existing
damaged file, busy lock, corrupt remote data, wrong binding and purged
object. A failed corrupt-remote attempt left no named stage. No additional
publication/deletion. Nine previous storage audit/integrity/version tests
passed; strict Clippy both default and Grammers configurations and format/diff
checks passed. No migration or dependency added. No live user file or
Telegram message was modified. ROXI-10E.08 remains partial.

## Corrupted source recovery — second increment

Explicit operator opt-in, using the same authorized runtime:

```bash
cargo run --features grammers-client -- telegram:recover-source USER_ID SESSION_ID API_ID OBJECT_ID --corrupt
cargo run --features grammers-client -- telegram:recover-source USER_ID SESSION_ID API_ID OBJECT_ID --cache --corrupt
cargo run -- spool:repair-status USER_ID OBJECT_ID
```

The additive 150008 migration introduces source_repairs, with one journal
per immutable object and physical target (data/cache). A pending journal
records the damaged length, digest and conservative extra reservation
(maximum of damaged and verified lengths). Existing healthy-source,
foreign-owner, unsafe-path, missing-source and conflicting quarantine
requests fail closed. Both lengths are bounded to 64 MiB. The normal
missing-source command cannot bypass a journal. The budget lock serializes
repair reservation with spool/cache admission. Global/user quota totals
and audit_budget include pending and completed repair reservations;
free-space admission conservatively includes pending repair capacity.
Quarantine reservations are retained until a separately authorized future
retention/release workflow. A failed operation may therefore retain quota.

Stage and verify the replacement in an anonymous inode, then fsync and
link without replacing the deterministic quarantine name. Under stable
file lock and final SQL evidence locks, recheck both fingerprints and
perform Linux RENAME_EXCHANGE atomically. The original damaged bytes
remain at the quarantine name; the verified bytes become the normal
source. Fsync the directory before recording completion. A journal with
the old source and verified quarantine stage can resume the exchange; a
journal with the new source and matching damaged quarantine can record
completion without another download. A pending journal without a named
stage can retry verified remote staging. Ambiguous layouts fail closed.
Final fingerprint checks and directory sync are synchronous inside the
short final transaction; local I/O latency is not independently bounded.

The repair receipt does not authorize changes to transfer/publication
receipts or provider deletion. Existing reclamation settlement cannot
report reclaimed while a source_repairs reservation exists. Orphan
inventory recognizes journaled quarantine names and reports unowned ones.
The ordinary purge/retirement workflow is not a quarantine disposal
workflow. A lifecycle change during a pending repair can leave a case
requiring manual review. No automatic quarantine removal, quota release,
repair of a second corruption after completed journal, or recovery of an
arbitrary changed layout. The completed journal retains evidence, not a
claim that the source remains healthy forever. Re-run the recorded local
audit after recovery.

Validation: 2 new isolated simulator/PostgreSQL tests passed, including
retained spool and ready cache replacement, original bytes preserved,
quota admission/refusal, failed remote verification preserving the original
and pending reservation, retry, receipt stability, and simulated layouts
before/after atomic exchange. Both previous missing-source tests passed.
Strict Clippy passed in default and Grammers configurations; formatting and
diff checks passed. Simulated interruption layouts are not an actual
SIGKILL, power-loss or filesystem crash test. No live Telegram or ordinary
user file was modified. Migration tested only in isolated databases.
Full disaster recovery, real crash testing, explicit quarantine
retention/release and live acceptance remain open. ROXI-10E.08 remains partial.

## Quarantine lifecycle — third increment

The additive 150009 migration adds release_requested_at and released_at
to the repair journal. Historical reserved_bytes and damaged fingerprint
remain evidence; active quota sums exclude released receipts. Reclamation
fencing and orphan classification distinguish active and released
quarantine reservations.

```bash
cargo run -- spool:repair-status USER_ID OBJECT_ID
cargo run -- spool:release-quarantine USER_ID OBJECT_ID GENERATION
cargo run -- spool:release-quarantine USER_ID OBJECT_ID GENERATION --cache
```

The operator must confirm in an interactive terminal. A completed journal
must be at least 24 hours old. This is a conservative default policy;
there is no automatic expiration or scheduler. Owner, root, stable lock,
recorded damaged length/digest and verified healthy local source are
checked. A verified/reclaimed provider-deletion receipt with no current or
historical references is an alternative authorization for release. No
Telegram call is made. Pending repairs, changed quarantine bytes, unhealthy
sources and absence without prior release intent fail closed.

Commit release intent before unlink. Recheck the journal and fingerprints
under the stable file lock and final SQL locks; unlink only the matching
generated quarantine file, fsync the root directory, then commit the
released_at receipt under the quota lock. A retry of a pending release
after unlink can settle verified local absence and release the quota.
Completed releases are idempotent when the quarantine remains absent.
This is filesystem absence, not secure physical erasure. No repair
journal is deleted. A released journal no longer blocks missing-source
reconstruction, but a second corrupt-source repair of that same physical
target remains a manual-review case. Orphan inventory flags unexpected
files at released quarantine paths.

Validation: one isolated PostgreSQL/simulator lifecycle test passed
(retention, ownership, changed fingerprint, unhealthy source, busy lock,
successful and repeated release, missing-source repair after release,
no-intent absence refusal and persisted-intent post-unlink settlement).
One real SIGKILL subprocess test passed using the production filesystem
unlink/fsync helper on a synthetic fixture; the successor reacquired
the lock and verified absence. The database crash boundary was simulated
separately, not a single end-to-end killed application transaction.
Five database tests and four prior missing/corrupt-source regression
tests passed (11 distinct tests total). Both strict Clippy configurations
and format/diff checks passed. No live Telegram, ordinary user files or
development database migration. Full host/database disaster recovery,
actual process kill across the entire SQL/filesystem transaction, second
corruption retention workflow, abandoned pending repairs, live acceptance
and multihost validation remain open. ROXI-10E.08 remains partial.

## Abandoned repair settlement — fourth increment

Migration 150010 adds abandoned_at to the durable repair receipt. All
active reservation sums, free-space admission, orphan classification
and reclamation fences exclude abandoned journals. Historical rows
remain available to operators.

```bash
cargo run -- spool:settle-repair USER_ID OBJECT_ID GENERATION
cargo run -- spool:settle-repair USER_ID OBJECT_ID GENERATION --cache
cargo run -- spool:settle-repair USER_ID OBJECT_ID GENERATION --abandon
```

The operator explicitly confirms in an interactive terminal. Settlement
takes the stable file lock and serializes the final decision under budget,
object, transfer and cache locks. It requires the same managed root,
completed immutable verification evidence, a surviving version reference,
no deletion intent and an eligible retained spool or ready cache with
its original reservation. No Telegram session is opened. Exact local
fingerprints distinguish the two staged/exchanged layouts and allow
completion using the existing atomic exchange/fsync implementation.
If the original damaged source is unchanged and no stage exists,
return NeedsRemoteRetry. Explicit abandonment is permitted only when
the original reservation covers all damaged bytes. It syncs the directory
before recording abandonment and freeing the extra reservation. No bytes
are removed. Ambiguous layouts and lifecycle changes fail closed. No
automatic abandonment based on elapsed time. Terminal receipts are not
reopened; a second corrupted-source attempt after abandonment or release
requires a future journal-generation workflow. Ordinary missing-source
recovery may proceed after abandonment subject to its own evidence gates.
An abandoned source is not repaired and an audit incident is not resolved.

Validation: 2 new isolated PostgreSQL/simulator tests passed, including
offline settlement of staged and already-exchanged layouts, preservation
of changed/ambiguous evidence, ownership/busy-lock rejection, explicit
abandonment and reservation accounting. Five DB tests and five prior
quarantine/repair/missing-source tests passed (12 distinct tests).
Both strict Clippy configurations passed. No live operations, shared
development database migration or actual crash of the full SQL/filesystem
transaction in this increment.

## Disaster recovery boundary

ROXI-26E owns deployment backup/restore and restore verification. Before
a deployment restore, stop ingress, forwarding, cache, retirement and
deletion workers; preserve an independently secured, mutually consistent
database backup, managed spool filesystem, compatible application version
and necessary encryption keys. Restore first in an isolated environment
with all provider writes disabled. Verify owner/object/session bindings,
receipts, catalog/version references and repair journals; run catalog,
local integrity, orphan and reservation audits before any worker resumes.
A restored spool root can have a different device/inode; never bypass the
root identity fence by blindly editing the budget record. Require a
separate verified root-rebinding procedure. Restoring an old database can
lose publication/deletion evidence; never infer permission to replay a
remote operation from missing rows. Missing encryption keys or
unrecoverable inconsistent snapshots remain manual-review blockers.
This is preliminary recovery guidance, not an implemented or tested
host/database restore workflow. ROXI-10E.08 remains partial.


## Multi-generation repair journals — fifth increment

Migration 150011 backfills generation 1 without renaming any existing
quarantine file. The primary key is (object_id,target,generation);
a partial unique index allows only one unreleased, unabandoned journal
per object/physical target. Under the stable lock and quota admission
lock, a new corruption after release or abandonment allocates the next
generation, up to 1000 per target. An active journal must first be settled
and released/abandoned. No historical receipt is reused or deleted.
The prior single-generation limitations in earlier increments are
superseded by this contract.

Generation 1 retains the original quarantine-data/quarantine-cache
suffix; later generations use quarantine-data-gN/quarantine-cache-gN.
The generated name is validated and tied to the exact journal generation.
Orphan inventory recognizes only canonical suffixes and checks the exact
owner/object/target/generation; a stale reappearing released file is a
review candidate, not an instruction to unlink. A previous terminal
generation's unexpectedly present quarantine blocks the next generation.
Global and owner quota count only active journal reservations.

All release and settlement operations now require an explicit generation,
including old generation 1. This is an intentional operator CLI contract
change to prevent stale commands affecting newer generations. History
is paginated per target (50 rows descending, --before GENERATION).
The default target is spool; --cache selects download cache.

```bash
cargo run -- spool:repair-status USER_ID OBJECT_ID
cargo run -- spool:repair-status USER_ID OBJECT_ID --cache --before GENERATION
cargo run -- spool:release-quarantine USER_ID OBJECT_ID GENERATION
cargo run -- spool:settle-repair USER_ID OBJECT_ID GENERATION --abandon
```

Validation: 2 new isolated PostgreSQL/simulator tests passed for a
second repair after release and after abandonment, database-enforced
active uniqueness, distinct quarantine paths, old-command fencing,
historical receipt equality, reservation accounting, orphan classification
and owner/retention rejection. Five database tests and seven existing
settlement/quarantine/missing/corrupt-source regression tests passed
(14 distinct tests). Both strict Clippy configurations, formatting and
diff checks passed. Generation tests specifically exercise retained
spool; cache generation shares the implementation and generation-1 cache
regression passed. No live provider operation or ordinary user data
mutation. No migration of the shared development database. The complete
local File Recovery candidate is now implemented. End-to-end killed
SQL/filesystem transaction, multihost and live provider acceptance remain
release gates; deployment restore belongs to ROXI-26E. No claim of
production readiness or simultaneous multiple active quarantines per target.
