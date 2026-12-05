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
