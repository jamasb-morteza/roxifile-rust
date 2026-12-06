# Crash recovery (ROXI-08A)

## Durable recovery policy

PostgreSQL owns committed ingress offsets, per-generation part claims, ACKs,
publication intent, observed remote locator and verification evidence. Spool
bytes are synchronized before their database cursor commits. Filesystem length
alone is not a committed offset.

The account worker now scans at startup and every five seconds, up to 32
expired transfer leases per scan, within its verified personal session and
fixed DC. The recovery operation locks the transfer row before inspecting its
active-generation ACK ledger, then atomically increments the fence and clears
the expired worker lease. Claim/ACK operations lock the same transfer row.

| Expired checkpoint | Recovery |
|---|---|
| Transferring, no unresolved claim, no publication intent | Keep generation, ingress and ACKs; resume eligible committed work |
| Transferring, at least one unacknowledged claim | Pause for operator review; never automatically resend |
| Ready to publish, no intent, no unresolved claim | Keep ready state; revalidate spool before beginning publication |
| Publication intent or observed destination | Needs review; preserve intent, digest and locator; no automatic sendMedia |
| Active lease, terminal state, or unrelated owner/session/DC | No change |

This is classification of committed evidence, not proof of remote request
settlement. Remote temporary-part expiration, missing/corrupt source, stale
identity, and expired TUS resources still require their existing safety gates.
No session ownership token is cleared by transfer recovery. Recovery is not a
public HTTP endpoint. The actual worker uses the same exclusive restored
runtime for discovery and dispatch.

## Reproducible local validation

```bash
./scripts/qa-telegram-local.sh --quick
./scripts/qa-telegram-local.sh --full
./scripts/qa-crash-local.sh
```

The normal simulator suite uses the framework's rollback-isolated test database.
The new crash script instead creates its own disposable PostgreSQL cluster in a
private /tmp/roxifile-crash-* directory, with no TCP listeners and a Unix socket
inside that directory. It creates a non-superuser test role and a test database;
the isolated role may inspect server settings only in that disposable cluster.
Both processes assert the database, role, socket directory and no TCP listeners.
The test app builds its configuration from the private directory rather than
the project's .env or .env.testing. It runs the actual forward migrations
and uses independent committed database transactions. No production service,
account, proxy, Redis or PostgreSQL cluster is restarted. The temporary server
is stopped and its generated directory removed by the script on exit.

### Actual worker SIGKILL and PostgreSQL restart

Observed 2026-12-04, exit 0. A separate application test process executes the
real durable pipeline against the parent's TCP simulator. It commits two of
four 512 KiB ACKs, acquires the next worker lease, and signals a checkpoint.
The parent kills only that subprocess, observes signal 9, then verifies
committed ingress and ACKs with its independent connection. It stops/restarts
only the disposable PostgreSQL cluster in immediate mode, verifies the
postmaster start time changed and reconnects using the existing application
pool. Committed progress is unchanged. The test advances the expired lease
deadline to avoid a 60-second wait, reclassifies the clean checkpoint and
reopens the source spool. It resumes two remaining parts, publishes once and
verifies the entire destination SHA-256. The simulator remains running to
represent the external provider during the worker and DB interruption.

```text
CRASH_RESULT worker_signal=9 database_immediate_restart=true durable_acks_before=2 total_sends=4 sha256_verified=true
```

This is real process death and real database crash recovery with a simulated
remote provider, not a live MTProto session crash or database failover test.

### Real HTTP TUS PATCH process SIGKILL

Observed 2026-12-04, exit 0. The ignored `local_http_patch_server_crash_recovers_upload_offset`
test launches the actual application server binary on loopback and uses a
synthetic account, private PostgreSQL database and private spool. It starts a
1 MiB PATCH with the full `Content-Length`, sends only 16 KiB, and SIGKILLs the
server process. After starting a new server and logging in again, TUS HEAD
reports offset 0; a complete PATCH then commits offset 1 MiB and the expected
private spool file length. The run used a disposable `postgres:18-alpine`
container with PGDATA and its Unix socket mounted under `/tmp/roxifile-crash-*`,
`listen_addresses` empty, and no shared application database. This validates
an interrupted HTTP request before the complete body reaches the handler; it
does not model loss after the full request body is buffered or test a host or
database restart.

```text
HTTP_PATCH_CRASH_RESULT server_signal=9 restart=true recovered_offset=0 completed_offset=1048576
```

### Physical ingress crash

An independent test subprocess takes the stable spool file lock, appends 128
bytes, synchronizes file and directory, then signals its parent while holding
the lock. The parent sends SIGKILL and verifies the actual signal. The committed
database offset remains unchanged. After the test advances ingress lease expiry,
a reopened spool and new ingress fence reject stale writes/releases, truncate
the uncommitted tail and append the correct bytes. Complete local publication
and SHA-256 verification pass. This models the exact filesystem crash boundary
but is not a real HTTP server process executing a PATCH.

### Other regression scenarios

- Live (unexpired) worker is not fenced, and a wrong owner or DC discovers no work.
- An expired clean checkpoint is rediscovered directly from PostgreSQL without
  a queue notification; recorded ACKs are not transmitted again.
- An expired unresolved claim is quarantined, stale ACKs are rejected, and
  source cleanup is denied.
- An expired pre-intent publication lease becomes eligible again.
- Lost publication response retains the intent and supports read-only
  verification of the known simulated message without a second publication.
- Observed message locator and source digest remain intact across expired
  verification; a bad destination hash still cannot complete.

## Remaining release gates

The actual Grammers session registry still deliberately retains its owner token
on unexpected process loss; a fresh production runtime cannot automatically
take over such a session. A same-host ownership proof or supervised recovery
must be implemented separately; time alone is insufficient. Full application
and host restart, isolated Redis-dependent workloads, multi-host fencing, actual
interrupted MTProto requests, and database failover remain unverified. No
automatic reset of a publication intent or source retirement after ambiguous
publication is permitted.

### ROXI-05E — Session reservation recovery (2026-12-05)

Session ownership is now independently monitored by a fenced PostgreSQL
heartbeat. The local operator recovery command requires the original
persistent kernel lock identity and exact stale fence; elapsed time alone
never grants ownership. See [session ownership and local recovery](TELEGRAM-PROVIDER.md#session-ownership-heartbeats-and-local-crash-recovery)
for the command, single-host limitations and 120 passing local tests.
The new independent subprocess test proves recovery rejects a held inode
and succeeds after SIGKILL of that holder, not the settlement of real
in-flight MTProto RPCs. Existing uncertain-part/publication review gates
remain mandatory.

### ROXI-05F.21 — Offline checkpoint recovery (2026-12-05)

The guarded single-host Maintenance pass independently fences up to 32 expired
ingress leases and classifies up to 32 expired forwarding leases on the
registered spool root. PostgreSQL row locks use SKIP LOCKED; a locked or
unexpired row is left alone. No Telegram connection is necessary, including
when a session is owned, has a FloodWait, lacks a route or requires
authentication. The same forwarding classifier is used by the account worker
and maintenance. The fence changes atomically with lease release and any stale
manual-retry grant is cleared. Recovery never clears a session owner token,
changes the retry budget or provider deadline, deletes a part claim or
publishes a message. The ingress sweep does not alter offsets, digests or file
contents; subsequent guarded append reconciles a synced uncommitted tail.
An unknown claim retains source bytes and needs review; an existing publication
intent always requires explicit reconciliation, not automatic publication.

Local integration tests cover a wrong spool root, active owner/flood/budget
preservation, uncertain claim/intent, idempotent reruns and actual Maintenance
job batches (33 expired rows plus one unexpired). The existing fsynced-tail
SIGKILL fixture now exercises ingress lease recovery before resuming.

The crash harness now creates a separate private Unix-socket-only PostgreSQL
cluster for each scenario, so persisted spool budgets cannot conflict. On
2026-12-05, all three cases exited successfully (process 1049514):

```text
CRASH_RESULT worker_signal=9 database_immediate_restart=true durable_acks_before=2 total_sends=4 sha256_verified=true
HTTP_PATCH_CRASH_RESULT server_signal=9 restart=true recovered_offset=0 completed_offset=1048576
PUBLICATION_CRASH_RESULT worker_signal=9 publication_calls=1 pre_receipt_crash=true reconciled=true sha256_verified=true
```

The third case launches an independent test worker executing the actual
publication pipeline. The test-only TCP adapter receives a successful
simulator publication response, signals its parent and suspends before returning
the receipt to the pipeline. The parent SIGKILLs the child, proves the original
intent exists without receipt/catalog completion, expires the test worker lease
and runs offline recovery. It refuses another publication, verifies the
existing simulated message and commits exactly one catalog object. The first
case also verifies offline recovery preserves a persisted retry count and
FloodWait and that admission remains blocked until the test deadline is due.

This is actual process death, actual disposable PostgreSQL immediate restart
and local filesystem recovery with a simulated remote provider. It does not
prove physical power-loss durability, storage-controller behavior, ambiguous
COMMIT at the wire, deployed PostgreSQL HA/failover, independent connection
lock-contention under load, or real in-flight MTProto settlement. No automatic
takeover of stale Telegram session ownership; the explicit ROXI-05E same-host
operator proof and all live QA gates remain required.


### ROXI-08A.02 — Combined guarded worker termination (2026-12-06)

Run `scripts/qa-crash-local.sh --worker-ownership`. This feature-enabled
integration test uses the real Grammers Runtime, heartbeat, encrypted
PostgreSQL session adapter and original local kernel lock, with a synthetic
session snapshot and private loopback SOCKS endpoint. Upload operations use
the local TCP simulator, not the Runtime's authenticated MTProto calls.
No real authorization, remote restore, account or production service is used.

The first child commits two of four ACKs and holds the next transfer lease.
Recovery is denied even after the test heartbeat becomes stale while the
original inode is locked. The parent sends actual SIGKILL; direct runtime
acquisition still cannot steal the DB owner. Incorrect fence is rejected.
Explicit local recovery fences the old owner, records a receipt and preserves
the encrypted snapshot. Offline transfer recovery then retains generation,
provider file ID and both ACKs. A successor guarded Runtime takes ownership;
the simulated pipeline sends only the remaining two parts, publishes once
and independently verifies SHA-256. The successor shuts down normally.

A second child is SIGKILLed while a simulator RPC is outstanding. The
original owner cannot be recovered while its lock is held; after death the
same proof and explicit recovery grant a new owner. Expired transfer recovery
quarantines the unresolved claim. Normal scheduler remains blocked even
with a new Runtime; the source is retained, cleanup denied, no replay or
publication. Both recovery receipts persist. Test-only heartbeat and lease
deadlines are advanced to avoid real-time expiry waits.

```text
WORKER_OWNERSHIP_RESULT actual_runtime=true sigkill=2 held_lock_rejected=true stale_fence_rejected=true snapshot_preserved=true clean_sends=4 publications=1 unknown_replay=0 retained=true recovery_receipts=2
```

PID 63938: combined test passed. PID 66477: 18 Runtime, three registry,
17 durable ledger, three real default crash cases, global-concurrency
SIGKILL and ACK-outage regressions passed. 44 distinct passing tests,
zero failures; one standalone subprocess fixture ignored (used by its
parent test). Formatting, script syntax and Git diff checks passed.
This closes the local .02 candidate without new production logic. Same-host
operator proof remains mandatory; no automatic takeover or proof of remote
MTProto settlement, physical host restart or production failover.

### ROXI-08A.03 — Full application process restart (2026-12-06)

Run `scripts/qa-crash-local.sh --full-application-restart` with the
Grammers feature enabled. The ordinary `--application-restart` case
continues to exercise the existing HTTP-only crash/resume variant.

The enhanced case uses a private PostgreSQL cluster and persistent spool,
synthetic encrypted session, and loopback simulator. Two independent
guarded worker processes start and close in sequence. Both discover
their account and transfer via the production orchestration and weighted
dispatch functions, rather than receiving a transfer ID. The first
commits one 512 KiB part while ingress is incomplete. Independent
maintenance subprocesses run the production maintenance callback before
and after restart. The HTTP server is stopped by actual SIGKILL during an
incomplete PATCH; the first worker and maintenance subprocess exit
normally. A deliberately expired test transfer lease is classified by
the replacement maintenance process. The persisted encrypted session
snapshot is unchanged.

New HTTP server and fresh authenticated client recover HEAD offset
524288 and the Transfer Manager status with both ingress and confirmed
bytes preserved. The old offset is rejected; the correct tail commits.
The second worker independently discovers the transfer and publishes
once using the same generation and provider file identifier. Exact
wire part numbering, all three ledger ACKs, destination SHA-256, one
catalog object and file, released session ownership, and final HTTP
status completed/verified are checked.

```text
FULL_RESTART_RESULT fresh_guarded_workers=true fresh_maintenance=true expired_fixture_lease_recovered=true rediscovered_without_transfer_id=true transfer_manager_verified=true
APPLICATION_RESTART_RESULT server_signal=9 recovered_offset=524288 durable_ack_before=524288 total_sends=3 publications=1 sha256_verified=true
```

PID 82413 exited zero (one enhanced case, four child fixture runs).
PID 84080 exited zero: ordinary restart, guarded worker crash, ACK outage,
13 publication, four fixed widths, four offline maintenance/recovery,
32 provider and 17 durable upload tests. 74 top-level passing
executions (72 distinct named tests, one repeat across feature
configurations and one overlapping filter), zero failures; three
optional/subprocess entries ignored in the publication filter.
Formatting, shell syntax and diff checks passed.

This validates the local restart candidate, not an actual deployment-wide
simultaneous hard stop. Worker/maintenance exit is controlled in this case;
.02 separately exercises real worker SIGKILL. The production supervisor
and long-running scheduler executables, real authenticated MTProto,
Redis restart and physical host restart remain outside this test. No
production algorithm, migration or actual environment change was needed.

### ROXI-08A.04 — Redis restart recovery (2026-12-06)

Run the opt-in cases against their existing private Redis/Valkey
fixture. The fixture has no TCP listener or persistence; only its own
Unix-socket child is stopped and restarted. PostgreSQL and spool data
survive. No shared Redis or live Telegram is used.

```bash
cargo test --locked --offline --test telegram_simulator redis_restart_during_flood_wait_and_admitted_retry -- --ignored --nocapture --test-threads=1
cargo test --locked --offline --test tus_http redis_failure_queue_loss_and_restart -- --ignored --test-threads=1
cargo test --locked --offline --test telegram_simulator redis_failure_during_transfer -- --ignored --test-threads=1
cargo test --locked --offline --test telegram_simulator playback_feedback_ -- --include-ignored --test-threads=1
```

The new case receives an explicit one-shot simulated 180-second
FloodWait for part zero while the other three parts commit ACKs.
Restart one loses cache and playback hints without changing the exact
durable deadlines, retry count, generation, provider ID or session
fence. Early dispatch is denied. A fresh adaptive controller reads
persisted retry history. After advancing only the private fixture
deadlines, the eligible second attempt consumes its retry evidence.
The simulator holds this RPC while restart two occurs. The admitted
claim survives and no additional work becomes eligible. Releasing
the reply commits the missing ACK; one verified publication and one
catalog file result. Exact wire/ledger numbering and SHA-256 checked.
Fresh playback feedback works again.

```text
REDIS_RESTART_RETRY_RESULT restarts=2 flood_preserved=true exact_attempts=5 acked_parts=4 retry_permission_consumed=true publication=1 sha256_verified=true playback_hint_recovered=true
```

Existing queue loss/restart case verifies readiness 200/503/200,
lost volatile job/cache/lock, exclusion via stable maintenance inode,
guarded fallback, restored native queue dispatch and idempotent
job handler. Existing transfer case continues during Redis outage,
then resumes a committed download cache cursor after restart.
Initial PID 113326 failed the timing assumption (one-second simulated
FloodWait elapsed before outage assertion); new long one-shot test
response fixes this without production code change.

PID 115000: six focused passing. PID 117059: 29 TUS HTTP, 17 durable
upload, 32 provider, five ledger, four offline recovery and 11 flood
tests passed. 104 successful executions, 103 distinct tests (one
recovery/flood overlap), zero final failures. Three opt-in tests
skipped in broad run were explicitly executed in the focused run.
Rustfmt, shell syntax and diff checks passed.

This closes the local Redis restart candidate, not deployed queue-worker
restart, Redis HA or live MTProto release validation. The queue job
handler is invoked directly in the existing fixture after native queue
re-dispatch. No production service, schema, environment or recovery
algorithm was modified.

### ROXI-08A.06 — Host restart: local precursor, not reboot acceptance (2026-12-06)

Run:

```bash
scripts/qa-crash-local.sh --host-recovery-local
```

This feature-enabled variant of the guarded worker crash fixture restarts
the disposable Unix-socket-only PostgreSQL cluster after each of two
actual worker SIGKILLs. The parent drops and reopens its persistent spool
handle and reconnects to PostgreSQL. Exact source data, quota reservation,
committed ACKs, generation, provider identifier, encrypted session snapshot,
lock nonce and fence survive. Recovery with a different root or a copied
lock inode is denied without writing a recovery receipt. The original
lock allows explicit same-host stale recovery. Clean work finishes with
four sends and one SHA-256 verified publication; ambiguous work stays
quarantined with retained source and no replay.

```text
HOST_RECOVERY_LOCAL_RESULT database_restarts=2 worker_crashes=2 original_spool_reopened=true quota_preserved=true copied_lock_rejected=true wrong_root_rejected=true unknown_replay=0 actual_host_reboot=false
```

PID 129946 passed. PID 131127 passed the existing guarded-worker crash,
enhanced HTTP/application restart, 18 Runtime, 17 persistent-spool and
17 durable-upload tests. 55 distinct passing top-level tests, zero
failures, one standalone child fixture ignored. Rustfmt, shell syntax
and diff checks passed. No production code, schema or environment change.

**Actual reboot acceptance remains open.** The coordinator, simulator and
kernel survive this test. It is not a reboot, remount, VM power-off or
storage durability guarantee.

#### Isolated guest/host reboot acceptance procedure

Use a dedicated disposable QA VM/host with a persistent data disk,
private PostgreSQL and Redis and the approved synthetic provider/test
account. Never apply this to the developer workstation, ordinary
Telegram accounts or production storage. Before any reboot, prepare an
independent controller/provider that survives the guest restart.

1. Verify the isolated deployment, migration state, persistent spool mount,
   service account permissions, database and application-key continuity.
   Keep the same persistent machine identity. Record boot ID locally
   (`/proc/sys/kernel/random/boot_id`), a private hash of machine identity,
   and root/session-lock device/inode pairs with `stat -c '%d:%i'`.
   Record only a private digest of the lock nonce and encrypted snapshot;
   do not export keys, tokens or session material.
2. Stage independent clean and ambiguous transfers. Observe committed
   ACKs and exact pending claim/publication evidence. Record the TUS
   offset, generation, provider ID, owner fence, quota and digest.
   Arrange the isolated remote simulator to retain its state while the
   guest stops. Record the expected remote send and publication counts.
3. With authorization for that disposable guest, stop/restart the entire
   guest (include an unclean shutdown case). Do not clear ownership or
   remove stable lock files. Confirm the boot ID actually changed.
4. Before restarting workers, check persistent mount, machine identity,
   application-key continuity, database consistency, quota and original
   lock identity. The current root identity binds device/inode; session
   guard additionally binds machine-id and persistent nonce. A different
   st_dev after a remount/reboot can legitimately fail the guard even
   when bytes survived. Treat this as a blocked recovery, not proof of
   data loss; retain the durable evidence for an operator-supported
   recovery design. Do not edit the database identity, recreate locks,
   or force takeover to bypass the proof.
5. For an original same-host guard and stale heartbeat, inspect
   `telegram:session-status USER_ID SESSION_ID` and use the explicit
   `telegram:session-recover USER_ID SESSION_ID FENCE --confirm` only
   after the original sender is proven stopped. Start HTTP/maintenance
   and workers against the validated persistent root. Check authenticated
   HEAD and transfer status; clean work should rediscover from PostgreSQL,
   send only missing parts and verify exactly one destination. Ambiguous
   claims/intents must remain quarantined, with source and quota retained.
6. Verify all recorded invariants, no stale owner can write, no duplicated
   publication, and no lost source. Record old/new boot ID evidence,
   storage identity and results. Repeat with a deliberately mismatched
   root in the disposable environment; it must fail closed.

The current machine has no installed QEMU system executable identified;
no dedicated guest was prepared in this step. Do not mark the host
reboot checklist complete from the local precursor alone.

### ROXI-08A.08 — Expired leases and stale worker fencing (2026-12-06)

The local acceptance pass retains the existing production design. Upload,
ingress, finalization and cleanup use durable time-limited leases and
fences. Session ownership additionally requires original stable kernel
lock proof and explicit exact-fence operator recovery; a stale heartbeat
is not sufficient. Download cache intentionally uses a stable exclusive
object lock and batch fence instead of a time-limited lease.

New deterministic simulator cases:

- `expired_verification_late_read_cannot_overwrite_successor_completion`:
  hold already-read simulator bytes, expire the old verification lease,
  classify the durable publication intent for reconciliation, finish the
  same message under a successor fence, release the old reply and prove
  it cannot alter the completed state or fence. One publication and one
  catalog file, three part sends.
- `cache_abandoned_read_releases_guard_and_resumes_only_committed_prefix`:
  commit one 512 KiB cache chunk; hold the next read's reply. Concurrent
  fill is idle and pause denied while the guard remains held. Dropping
  the abandoned future releases the lock, not the durable prefix. After
  pause/resume and reopening the original spool, a higher fence admits
  only the remaining 512 KiB + 17 bytes; exact ready cache bytes verified.
  This is cancellation of a read-only future, not a process crash.
- Strengthened `tus_ingress_uses_an_independent_fence_and_shares_the_worker_spool_safely`:
  maintenance fences an expired ingress lease once, the second pass is
  idempotent, forwarding fence and committed offset remain unchanged,
  and stale release cannot clear the new ingress lease.

PID 139902: three focused tests passed. PID 141115: 17 durable upload,
17 persistent spool, three session, 32 provider, eight expired-filtered,
22 cache-filtered, 18 feature Runtime and one real guarded-worker SIGKILL
case passed. 118 distinct passing tests, 121 successful top-level
executions including three focused reruns, zero failures; one standalone
subprocess fixture ignored. Rustfmt, shell syntax and diff checks passed.
No production logic or schema change required. All deadlines modified
only in isolated test fixtures, no authenticated remote MTProto calls.
This closes the local .08 candidate; physical host reboot, actual
remote settlement and multi-host takeover are not validated.

### ROXI-08A.09 — Interrupted Telegram requests (2026-12-06)

New loopback TCP fixtures exercise partial frames, not just typed failures
or whole missing responses. No production transport or recovery logic
changed.

- Partial request: the test-only SOCKS relay forwards a valid header and
  only 8192 bytes of the second upload payload. The simulator never
  accepts the complete frame. Nevertheless the sender has no authoritative
  negative reply, so the claim remains unresolved, the previously
  committed ACK survives and replay/publication/cleanup are blocked.
- Truncated part ACK: the simulator accepts all four parts but returns
  only a fragment of the first ACK. Three peer ACKs, including the 17-byte
  tail, commit durably; the missing first ACK keeps the cursor at zero.
  Reopening the original spool retains exact bytes and does not authorize
  another send or publication.
- Truncated publication receipt: after accepting the publication, the
  simulator sends only half of its response header. The durable intent
  survives without a receipt or catalog entry. Expired-lease recovery
  classifies it for review. Explicit reconciliation of the known message
  verifies SHA-256 and creates one file without another sendMedia.
- Truncated download response: partial verification bytes cannot complete
  a destination. Re-verification of the same message succeeds. During
  parallel cache fill the second response body is cut short, even while
  later offsets succeed. Only the earlier committed 512 KiB prefix
  survives; after the persisted retry deadline, the reopened spool reads
  the remaining ranges and verifies all bytes. Retry budget is preserved.

Run the four new cases with:

```bash
cargo test --locked --offline --test telegram_simulator interrupted_telegram_ -- --nocapture --test-threads=1
```

PID 166620 passed all four. PID 167977 passed the four again, five
lost-ACK, one network interruption, two proxy failure, eight expired,
one temporary failure, 22 cache, 32 provider, 17 durable upload and 111
Grammers-enabled library tests. 203 distinct passing, 207 top-level
executions including focused reruns, zero failures; two optional
subprocess library fixtures ignored. Rustfmt, shell syntax and git diff
checks passed.

Local .09 acceptance is complete. These fixtures use real loopback TCP
with simulated Telegram protocol, not authenticated MTProto or external
provider behavior. Actual remote settlement and live network failover
remain release gates. Host reboot (.06) remains open.
