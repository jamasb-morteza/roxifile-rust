# Telegram provider integration (ROXI-04C)

Status: owner-scoped multipart upload integration candidate. Local fake-provider tests pass; live Telegram authorization and multipart RPCs, final publication and destination verification are not yet validated. This is not a complete storage provider implementation.

## Routing contract

The native TUS POST may include the application-specific header Roxifile-Telegram-Session with the selected positive decimal session ID. This is a RoxiFile header, not a TUS standard extension. Creation plus binding runs in one PostgreSQL transaction, including spool quota reservation. A failed binding rolls back the new transfer. Normal TUS uploads without the header retain the existing unbound behavior.

Only a personal session owned by the authenticated application user, currently authorized with a verified home DC, is accepted. The initial destination is explicitly Saved Messages on that same account. Bots, shared/invite sessions, arbitrary peer/channel destinations and secondary DCs are not yet supported. Browser input never selects the account ID, DC, peer ID or access hash. Empty files and incompatible Telegram part geometry are rejected for this provider. The 4,000-part cap remains the provisional local ceiling.

Forward migration 2026_12_04_020000_bind_telegram_uploads adds verified_home_dc to telegram_sessions and a separate telegram_upload_bindings table. Composite foreign keys enforce the transfer owner and session owner/account identity at the DB boundary. The binding is created once for a queued transfer with no forwarding history; the application rejects rebinding to another account, session or DC. No HTTP update/delete binding endpoint exists. Existing authorized sessions without the verified DC must be restored before creating a bound upload. Explicit invalidation clears verified_home_dc, and subsequent forwarding is rejected.

The transfer aggregate is not exposed to Telegram access hashes or message IDs. The provider scope is telegram:<session-id>:<account-id>:<dc-id>; the durable temporary file handle appends its random file ID. The destination key is telegram:saved_messages:<account-id>. The provider now stores a typed MessageLocator for a verified destination; short-lived access hashes/file references stay in the adapter and are fetched from the message when required. There is deliberately no claimed final file identifier before publication and verification.

## Account-specific forwarding

Use the existing session authentication workflow (docs/TELEGRAM-SESSIONS.md) with a dedicated QA personal account. Then explicitly start the operator-managed command:

```bash
cargo run --features grammers-client -- telegram:forward USER_ID SESSION_ID API_ID
```

It requires a real terminal and confirmation. SOCKS5 URL is prompted with hidden input; direct access is possible only with explicit --direct. --width sets the bounded part window (1 through 8, default 4); --once processes at most one available dispatch tick.

The runtime exclusively acquires the session, restores authorization and checks get_me before exposing a borrowed Grammers part adapter. That adapter cannot outlive the session runtime. The observed home DC must match the immutable transfer binding; the command never switches DC to make a previously bound upload work. The sender pool remains running across ticks, preserving account-specific network state.

PostgreSQL is the durable discovery mechanism. The running command scans only owner/account/DC-matching uploads with complete committed bytes or a completed ingress cursor. It excludes unbound, expired, terminated, invalidated, paused, finished and lease-owned transfers. Batches execute sequentially at the account level, with concurrent bounded part RPCs inside a batch; the same session cannot be acquired by another process. Work ordering uses updated_at and transfer ID. It waits 500 ms when idle or no part progressed; productive ticks do not add a sleep. This is automatic discovery while the operator command is running, not an installed daemon, automatic process launch, global account scheduler or a Laravel queue job.

A second scope check runs under the transfer row lock before dispatch. A bound upload cannot automatically steal an expired forwarding lease: expiry is not evidence that the remote RPC drained. The scheduler conservatively blocks the account if a bound transfer has a paused provider handle or expired worker ownership. A future rate-limited retry also blocks other transfers on this session while that retry remains recorded. The operator command stops after a retry/review outcome or unexpected error and joins its sender pool before releasing the session lease. A standalone durable account-wide cooldown that survives transfer cancellation, automatic process recovery and reconciliation remain open. No automatic replay of ambiguous expired work was added.

Ctrl+C/SIGTERM is trapped at the command boundary; the current bounded tick is not cancelled mid-flight. The existing session runtime requires successful joined shutdown before releasing ownership. This does not claim remote cancellation proof or implement a production supervisor.

Without --publish, the worker still stops a successfully forwarded upload at ready_to_publish. With explicit --publish, it performs the publication and verification flow below; it does not automatically delete the spool. Part RPCs use the current PartTransport interface; broader provider contracts (ROXI-04A/B) remain open.

## Validation

Four new isolated PostgreSQL integration tests use synthetic session rows and a fake PartTransport:
- authenticated TUS creation and rollback for foreign, pending or bot connections; immutable binding and composite FK rejection;
- durable work discovery, wrong scope rejection and ACK of the first full part before the final bytes arrive, then ready_to_publish;
- wrong/stale DC rejection and no automatic expired bound worker takeover;
- account-level flood-wait and paused/uncertain-work dispatch exclusion.

No Telegram RPC or message was sent; tests use synthetic data only. CLI help and Grammers integration are build-checked. Full Grammers-enabled suite: 76 tests passed; default suite: 71 tests passed. Strict all-target Clippy in both builds, rustfmt and git diff checks passed. Migration applied to dedicated roxi_storage in batch 8; all ten migrations report ran. No live worker was started.


## Publication and destination verification (ROXI-04C.07)

With the feature-enabled binary and a dedicated, already authorized personal QA session:

```bash
cargo run --features grammers-client -- telegram:forward USER_ID SESSION_ID API_ID --publish
```

The default command requires a terminal and explicit confirmation. For an already-authorized personal session, a process supervisor can use `--assume-yes` with exactly one route: `--assigned-proxy`, `--proxy-file`, or explicit `--direct`. This skips only the terminal confirmation; it does not perform login or credential entry. Runtime restoration still verifies that Telegram is authorized and that the account identity and home DC match the registry. `--once` bounds execution to one dispatch/publication unit for supervised probes; without it the durable PostgreSQL queue is polled until shutdown. No automatic service is installed, and no real account or RPC has been used by the local integration tests.

The worker discovers only fresh ready_to_publish transfers without an existing publication intent or active lease. It revalidates the binding and retains the exclusive verified account runtime. Source verification opens the private spool under its stable filesystem lock, checks exact length and every acknowledged range/digest in the active generation, and computes full SHA-256 plus MD5 using bounded memory (one 1 MiB buffer and the at-most-4,000-part digest ledger). MD5 is only the MTProto InputFile protocol checksum, not a security or integrity decision. Files above 10 MiB use InputFileBig. A changed or missing source fails before sendMedia.

A random nonzero i64 is persisted in the existing unique publication_key before dispatch. The raw messages.sendMedia request uses that random_id, InputPeerSelf, force_file, no paid options, and the bound DC. Unlike the library's convenience method, this code does not generate a new random_id inside each send. The initial storage document uses roxifile-<transfer-id>.bin, MIME application/octet-stream and a deterministic caption RoxiFile upload <random-id>. Original filename/MIME metadata preservation is a later file-manager integration task. No user-supplied path, peer or access hash is forwarded.

Only one automatic sendMedia attempt is permitted. Response handling accepts a positive short-sent ID or an exact matching UpdateMessageID. It does not choose an unrelated update. The worker first persists the positive message ID in telegram_message_id under the current fenced publication intent, then fetches that exact message, checks the Saved Messages account, message ID, document ID, filename, caption, size and fixed DC, and records the typed locator in file_identifier. A unique partial index on (destination_key, telegram_message_id) prevents two transfers from claiming the same remote message. The receipt is not destination verification and does not expose a file in the catalog. The locator includes account, message, document and DC; it does not persist access hashes or expiring file references. The verification adapter reads the remote bytes directly using upload.getFile in 512 KiB chunks, checks exact length of each chunk, and incrementally hashes SHA-256. No full-file allocation or second download spool is needed. The worker renews the fenced lease between remote calls. Only matching full SHA-256, byte count and original publication intent permit the existing atomic completed transition. The original source is retained even after successful verification until the separate cleanup protocol runs.

Each remote operation has a 30-second local timeout. Unknown response, RPC failure, inconsistent metadata or bad/missing bytes enters needs_review where possible; if persistence or the process fails, the already recorded publishing/verifying state prevents automatic re-publication. The account scheduler excludes unresolved publication work. There is no automatic absence inference or new random_id retry, and no claim of exactly-once behavior on the live Telegram service. A pre-intent failure conditionally releases the current ready-to-publish lease only if there is still no intent; an ambiguously committed intent cannot be cleared by that path. Expired bound leases are not automatically stolen. The intent transaction checks active provider generation, ACK count, complete ingress, cancellation and exact authorized destination under row locks; the completion transaction checks authorization again. No database lock is held over Telegram I/O. There is no separate remote upload-part existence guarantee.

### Read-only remote reconciliation

After a known message has been identified by the operator and the previous runtime has stopped, use:

```bash
cargo run --features grammers-client -- telegram:verify-publication USER_ID SESSION_ID API_ID TRANSFER_ID [MESSAGE_ID]
```

The command restores the same exclusive verified personal account, confirms the explicit operation, and uses the existing durable intent and source digest. It does not publish or delete a remote message. It requires the finalization lease to be available (a previous lease may need to expire). MESSAGE_ID may be omitted only if a durable receipt exists; a supplied ID must match that receipt. The selected message must match the persisted locator if present and must always match the original account, deterministic filename/caption, size and complete byte hash. When the receipt itself was lost before local persistence, an operator still needs to identify a candidate message explicitly. When there is no recorded locator, this is operator-assisted matching, not proof of which RPC produced a message. Failed verification does not release or retire source bytes. Automatically locating an unknown message, proving remote absence, resolving duplicates, provider part expiry, file-reference refresh mid-download, cross-DC/CDN handling and production recovery remain open. No automatic replay is introduced.

### Local evidence

Seven additional PostgreSQL/fake-transport tests cover successful full hash verification, persisted intent before dispatch, repeated publication denial, an ambiguous send, changed source, wrong account, wrong downloaded bytes, short reads and read-only reconciliation of an existing message. One feature-gated unit test validates random-ID response matching. No live Telegram account or message was touched. This was the initial implementation evidence; the receipt migration and hardening follow below.

Full suite evidence: 84 Grammers-enabled tests and 78 default tests passed, including 11 provider integration tests. Strict all-target Clippy in both builds, formatting and git diff checks passed. CLI help verified for both telegram:forward --publish and telegram:verify-publication.

## Live QA bootstrap and provider smoke test (ROXI-04C.06)

The local app still has no browser login/registration UI. A guarded local-only
operator path allows live provider QA without bypassing HTTP authentication,
copying a legacy session or storing credentials in CLI arguments.

On an empty development database, explicitly prepare a dedicated QA user and
pending personal session:

```bash
cargo run --locked --features grammers-client -- telegram:qa-prepare --confirm
```

This creates a synthetic application identity with a randomly generated hashed
password (not displayed), and no Telegram authentication. Use the returned IDs.
Only a fresh QA user with an unused transfer history is accepted by the next
command. Both commands require APP_ENV=local and the exact roxi_storage database
and roxifile_rust role.

On the authorized local machine, from an actual terminal:

```bash
cargo run --locked --features grammers-client -- telegram:qa-live USER_ID SESSION_ID API_ID
```

Replace API_ID with the numeric ID of an explicitly authorized Telegram API
application. Use a dedicated test personal account. Confirm the operation,
enter the SOCKS5 URL (local proxy: socks5://127.0.0.1:2080), then enter the
API hash, phone, OTP and 2FA password if requested. Do not send secrets via
chat or put them in command arguments. Existing authorized QA sessions can be
restored rather than logging in again.

The bounded synthetic fixture is 1,048,593 bytes (two 512 KiB parts and a
17-byte tail). It reserves and binds a TUS resource using the same durable
ingress service as the HTTP handler. It commits the first part, executes real
Grammers forwarding, checks that the first ACK precedes ingress completion,
then commits the remaining bytes, forwards the final parts, publishes one
document to Saved Messages, downloads it in bounded chunks and checks the
persisted verified size and SHA-256 against the independently generated
fixture. The command records transfer/message IDs, byte count and hash,
and does not delete the file, the session, or the spool. A failed transfer
must be reviewed, not silently replayed. This is a staged provider smoke
test; it does not exercise browser HTTP auth/TUS requests or truly concurrent
network ingress. Those remain separate live validation gates. It exercises
the small InputFile path only; InputFileBig, interruptions, retries, proxy
switching and large files remain pending.

2026-12-04 preflight on Omarchy: dedicated development DB initially contained
zero users, sessions and transfers. SOCKS5 CONNECT to the installed Grammers
default DC2 IPv4 endpoint on TCP port 443 succeeded in 29 ms; no MTProto
handshake or Telegram RPC was sent. The local QA bootstrap actually created
user 1 and pending personal session 1; no Telegram account was accessed.
The live command compiled, passed strict Clippy and its CLI help was verified.
No live upload/verification result can be claimed until the operator supplies
the authorized test account inputs in the local terminal.

### Actual live result — 2026-12-04

The operator authorized a separate Grammers session for the existing central Roxi
account using telegram:roxi-auth and hidden local OTP input. No legacy MTProto
authorization key was copied. The legacy PHP worker remained active. The
configured local .env supplies TELEGRAM_APP_ID, TELEGRAM_API_HASH,
TELEGRAM_ROXI_PHONE and TELEGRAM_PROXY_URL; do not commit their values.

The guarded command telegram:roxi-qa-live USER_ID SESSION_ID --confirm restores
an already authorized local QA session without requesting credentials. It rejects
a QA user with prior transfer history. Do not replay the completed fixture.

Observed actual Home DC4, despite the prior DC2 TCP preflight. Executed one small
synthetic file on the existing central account with explicit operator permission,
not an isolated Telegram identity. This is bounded smoke-test evidence only.

- Transfer 1, session 1, Saved Messages message [redacted].
- First 524288 bytes were acknowledged by Telegram before committing the remaining bytes.
- All three parts (524288, 524288, 17 bytes) acknowledged.
- Actual publication, full remote download and SHA-256 verification succeeded.
- SHA-256: 052e57059cf7d8f67840e648801de73cfcce75a4dafed5bd5bd2c3dd7eb7924a.
- Elapsed 13.08 seconds for the staged provider fixture.
- Independent PostgreSQL query confirmed completed, total/ingress/confirmed/verified bytes all 1048593, digest equality, retained source and released worker/session leases.
- Exit code 0; feature build and strict all-target Clippy passed.
- HTTP browser auth and TUS traffic, real simultaneous network ingress, InputFileBig, interruptions, proxy switch, performance benchmarking and production supervisor remain pending.


## Initial live performance baseline

2026-12-04: telegram:roxi-bench measured four 2 MiB ABBA staged runs and one real overlapping durable ingress/MTProto run on DC4. All five transfers completed with verified SHA-256. Explicit internal overlap proven by timestamp ordering; browser HTTP TUS remains pending. See PERFORMANCE-BASELINE.md for data, resource sample and independent PHP diagnostic.


## Transfer crash recovery update

The account worker now periodically classifies expired transfer leases under the transfer row lock. No outstanding current-generation claims and no publication intent allow a clean checkpoint to resume; unresolved claims are paused, publication intents require review, and all old worker writes are fenced. This does not itself clear a stale Telegram session owner token or prove remote RPC settlement. The later explicit same-host recovery command is documented below. See CRASH-RECOVERY.md for the private-cluster and SIGKILL evidence.


## ROXI-08C finalization hardening — 2026-12-04

Migration 2026_12_04_090000_add_telegram_publication_receipts adds a nullable positive receipt and destination-scoped uniqueness. Existing canonical bound message locators are backfilled; no invented receipt is created for ambiguous sends. A receipt survives inspection failure and catalog rollback; it is not sufficient to publish metadata or delete source bytes. Generic unbound providers retain the existing authoritative-absence contract; Telegram-bound transfers cannot reset an old intent for resend. A local database error immediately after the remote response but before receipt persistence can still require explicit message identification.

New regression coverage: durable receipt before inspection, wrong receipt refusal, receipt uniqueness across transfers, cancellation between source scan and intent, missing active-generation ACK, destination/authorization mismatch, authorization change before completion and atomic catalog failure/reconciliation. Simulator message IDs now vary per transfer to reflect per-account uniqueness. On the final implementation, 18 provider, 12 durable ledger, 5 database and 35 simulator tests passed (3 subprocess/cluster fixtures ignored); strict Clippy in both builds, formatting and git diff checks passed. The new migration ran successfully in the dedicated development database. The optional CLI argument was confirmed via --help. No real Telegram request or service restart in this step. Full live readiness, actual process death between remote ACK and local receipt commit, durable account-wide cooldown, cross-DC/CDN and remote-part lifetime remain gates.


## ROXI-08D supervised destination verification

See [DESTINATION-VERIFICATION.md](DESTINATION-VERIFICATION.md) for the updated
verification levels and reference refresh contract. The previous limitation
on reference refresh during publication verification is addressed locally:
at most two immediate read-only refreshes for an explicit FILE_REFERENCE_EXPIRED
per attempt, with strict same-document metadata validation and no replay of
publication. A final message inspection precedes atomic completion.
Live behavior and cross-DC/CDN are not certified.


## Automatic single-host transfer supervisor (ROXI-05D)

The Grammers-enabled binary now registers the native Laravel Rust 0.1.6 long-running command
`telegram:supervise`. It discovers durable work without a per-upload command or a Redis wakeup.
It does not log in, select an arbitrary DC, use an unassigned proxy, or fall back to direct access.
Existing manual `telegram:forward` shares the same dispatch loop and keeps its explicit routing
and confirmation guards.

### Operator configuration

Use an already-authorized personal session and an enabled owner-scoped proxy assignment.
The existing `proxy:create USER_ID NAME PRIVATE_ROUTE_FILE` and
`proxy:assign USER_ID SESSION_ID PROXY_ID` commands manage the assignment.
The SOCKS5 URL file must be private; never put its credentials on the command line.
Set `TELEGRAM_APP_ID` in the application's private configuration. The supervisor reads this ID,
not the API hash, and does not prompt for credentials. Use the same database, spool root,
service user and application configuration as the HTTP server.

Build and run in a dedicated foreground process (or configure an external service manager):

```bash
cargo build --locked --features grammers-client
./target/debug/roxifile-rust telegram:supervise --confirm --workers 2 --width 4 --download --adaptive
```

The example is for local development. Use the appropriate release binary for deployment.
The explicit `--confirm` authorizes publication of bound uploads to their already-authorized
Saved Messages destination. `--download` and `--adaptive` are optional; upload publication is
always enabled for this opt-in service. The existing maintenance schedule should run separately
(e.g. `laravel schedule:work` in local development, or the documented scheduler deployment).
No system service or proxy assignment is installed automatically by this change.

### Lifecycle and limits

- A private spool-root flock permits one automatic supervisor for that root; it is not a
  distributed lock. The existing PostgreSQL session ownership and transfer lease fences still
  arbitrate with manual workers. The persisted spool budget must match the configured root.
- A bounded, keyset-paged session scan and existing provider dispatch predicates admit only
  eligible authorized account/DC bindings. Expired transfer leases can enter conservative
  recovery classification; uncertain parts and publication intents are not automatically replayed.
- Default two accounts, configurable one through four; upload part width one through eight,
  default four; download width one. The cap applies to this supervisor, not other manual
  workers or a distributed fleet. Discovery is at most once per second while slots are free;
  active account workers poll at 500 ms when idle.
- Each admitted runtime keeps its sender across batches, checks assignment changes at the
  same drain boundary as manual forwarding and shares the existing weighted work order.
  A 15-second idle or 120-second active time slice allows other accounts a turn; these
  are cooperative boundaries, not hard RPC/publication timeouts.
- Runtime errors delay local readmission for 30 seconds; normal exits delay it one second.
  Persisted provider retry/flood-wait and review gates are still checked. This local cooldown
  is not a durable account-wide retry policy.
- Ctrl+C/SIGTERM or discovery failure stops new admission and requests active workers to
  stop after their current operation. No in-flight future is intentionally dropped on this
  path; the existing runtime joins its sender before releasing session ownership.
  SIGKILL or uncertain sender shutdown may leave ownership for operator review. Do not clear
  that owner token merely because a clock expired; use the explicit guarded recovery below.
- Publication and destination verification reuse the existing immutable intent, receipt,
  source and destination SHA-256 checks and fenced catalog commit. Successful sources are
  retained until the existing explicit retirement policy; cleanup remains scheduled.

### Laravel primitive selection

Version-matched Laravel Rust 0.1.6 queue, workflow, cache lock, event, tick, scheduler and
console APIs were inspected. Native commands handle the stateful sender lifetime and the
native scheduler handles bounded maintenance. PostgreSQL already persists ingress, part
ACKs, leases, retry deadlines, publication intent, verification and cleanup checkpoints.
Adding a second native Workflow or Queue job per part would introduce duplicate durable
state and another delivery/replay boundary. A cache lock cannot prove that a sender stopped.
Use native queues/workflows for independent coarse-grained operations where useful (copy,
storage migration, notifications) in their respective implementation phases. Process-local
events/ticks are not a cross-process durable wakeup; they are not required for this polling
candidate. Native integrations for suitable coarse operations are described below; no per-part queue or workflow is introduced.

### Validation and limitations

Local provider integration suite: 30 passing tests, including authorized route assignment,
unowned session admission, partial ingress readiness, owned/disabled session exclusion,
and rediscovery after new committed bytes. Existing provider regressions cover flood waits,
uncertain dispatch and checksum-gated publication. Grammers-enabled library: 60 tests passed,
one intentional subprocess fixture ignored; includes exclusive spool-root supervisor lock.
A local TCP simulator test drove discovery, early first-part dispatch, remaining ingress,
publication and full verification to the completed state, then confirmed no further work.
Strict feature-enabled library Clippy and compile check, formatting and diff checks passed.
This tests discovery and the data-plane primitives, not actual multi-account MTProto
supervisor operation or production service deployment. No live supervisor has been started.

### Native orchestration operations

The default scheduler still performs maintenance directly. Set
`ROXIFILE_MAINTENANCE_QUEUE=true` only with a running worker on the **same host and
configured spool root**. Use the existing configured queue connection and include
the dedicated maintenance queue and the ordinary workflow queue, e.g.:

```sh
cargo run --features grammers-client -- queue:work --queue=roxifile-maintenance,default
```

The scheduler must also be running for recurring dispatch. Do not enable the
flag with an unconsumed queue; jobs would accumulate. The job checks the persisted
spool identity/limits before touching any transfer or cache, acquires a five-minute
advisory cache lock, and runs bounded expiration, pruning, retirement and
reclamation passes. It retries up to three times (10/30-second backoff; 120-second
attempt timeout). PostgreSQL and filesystem fences, not cache locks, remain the
authority. The completion event aggregates counts in each worker and a named
60-second tick logs them, including on graceful worker shutdown. These metrics
are process-local and best effort, never durable transfer status. The direct
scheduler is retained so deployments without a queue worker do not silently
lose maintenance. The actual configured queue/cache worker lifecycle is still a
deployment test gate.

Explicit operator commands (use a new lowercase UUID per new logical operation,
and the same UUID for retries):

```sh
cargo run --features grammers-client -- catalog:copy-workflow USER_ID SOURCE_FILE_ID REQUEST_UUID --confirm
cargo run --features grammers-client -- catalog:storage-cutover USER_ID FILE_ID SOURCE_VERSION DESTINATION_FILE_ID DESTINATION_VERSION REQUEST_UUID --confirm
```

Both commands submit native workflows. Inspect the returned run ID with the
framework workflow CLI. The copy operation is a logical same-owner copy of an
already verified object, not an independent remote upload. The cutover operation
requires two visible same-owner catalog files, distinct storage objects on
different authorized personal Telegram accounts, matching size and SHA-256,
verified durable publication evidence, current expected versions and no deletion
intent. It locks the owner and session evidence, appends an immutable version and
switches only the source file's current object, leaving both original objects,
destination file and prior versions intact. No remote calls are made during
cutover; the destination must have been independently uploaded and verified first.
A durable owner/UUID receipt commits atomically with each mutation, so replay
after a crash between DB commit and workflow checkpoint cannot duplicate a
copy or append another version. Reusing the key with different parameters fails.
Receipts record the original result, not a guarantee that the entry is still
visible or current. No automatic remote deletion, storage reclamation, cross-driver
migration or byte staging is implemented. Full migration remains open.

Validation: 9 TUS HTTP, 30 provider, 60 Grammers-enabled library and two targeted
local TCP simulator workflow tests passed (101 distinct passing tests; one
intentional library fixture ignored). Both workflow tests use the PostgreSQL
workflow store and assert two completed run rows while proving one catalog
mutation on replay. The maintenance test rejects a wrong root and a held lock,
then completes and emits counts; the cutover rejects different SHA-256 at equal
size. All 15 pending development migrations applied (batch 21, three new plus
twelve previous). No live queue worker or supervisor was started; no Telegram
account or remote file was modified during this validation.

### Session ownership, heartbeats and local crash recovery

ROXI-05E retains the nonexpiring PostgreSQL session reservation. The live
Grammers runtime now requires the existing configured private persistent spool
root, even for auth-only commands, and takes a stable per-session lock named
`.telegram-session-USER_ID-SESSION_ID.lock`. The session adapter retains the
open locked file descriptor; Grammers sender/runner references keep the
adapter alive. The persisted guard identity hashes the host machine ID,
root and lock device/inode, owner/session IDs and an fsynced random nonce.
The lock is never unlinked during shutdown or spool orphan maintenance.
Only same-host cooperating processes using the same dedicated local root
are supported; do not put these locks on shared/network filesystems, copy
or replace them, or run older unguarded binaries concurrently. Reboot/remount
identity changes may conservatively prevent recovery.

A dedicated task refreshes the exact token/fence every 15 seconds, with a
five-second DB timeout. Ownership is stale after 90 seconds without a
successful heartbeat; missing heartbeat evidence is unknown. A failed
heartbeat or preflight latches the runtime as unusable. New logical
operations check current PostgreSQL ownership and the running sender;
live adapters also check the in-process failure latch before each RPC,
without a DB write per part. Already issued requests may remain ambiguous.
Session checkpoint writes and authorization require the current fresh
fence. The durable transfer ledger still owns claims, ACKs, generation,
publication intent, verification and cleanup. Expired transfer leases
quarantine unresolved dispatches rather than blindly replay them.

Graceful shutdown disconnects and joins the sender pool, then stops the
heartbeat and releases the exact owner token. Proxy reconnection joins the
previous pool without releasing ownership. Abandoning a runtime does not
release its database reservation. Use these operator commands:

```sh
cargo run --features grammers-client -- telegram:session-status USER_ID SESSION_ID
cargo run --features grammers-client -- telegram:session-recover USER_ID SESSION_ID OBSERVED_FENCE --confirm
```

The status command reports health and fence without exposing credentials or
owner tokens. Recovery is **explicit and local only**: it requires a stale
heartbeat, acquires the original existing inode exclusively without creating
a replacement, verifies its persisted identity and exact observed fence,
then atomically clears the reservation, increments the fence and records
a recovery receipt. It never issues a Telegram request or replays a transfer.
If a process still owns the lock, the old owner is unknown/unguarded, the
root or inode differs, or the fence changed, recovery fails closed. An
operator must investigate legacy reservations; never force-clear them on
a timer. Starting a new runtime requires normal verified identity/route
restoration and durable transfer classification.

Validation: 63 feature-enabled library tests passed (two intentional
subprocess fixtures ignored in the ordinary run), 6 session tests, 12
durable upload tests, 30 provider tests and 9 targeted local TCP simulator
tests = 120 distinct passing. New tests cover stale/unknown heartbeat,
old-fence rejection, idle heartbeat refresh and failure latch, clean
shutdown, original-inode proof (including refusal of a replacement with
identical content), an independently held kernel lock and SIGKILL of the
lock-holder before recovery. Existing targeted tests cover ingress SIGKILL,
expired claims and publication/verification, and proxy switching. The
subprocess holds the exact lock but is not a real MTProto sender; an actual
in-flight Grammers process-crash/restart and deployed service validation
remain release gates. Strict feature-enabled library Clippy, default and
feature compile checks, formatting and diff checks passed. The heartbeat/
guard/recovery-receipt migration ran on local roxi_storage, batch 22. No
real Telegram recovery, publication, service restart or deployment performed.

## Concurrency telemetry live QA (2026-12-06)

Added local-only bounded `telegram:roxi-bench USER_ID SESSION_ID --confirm --verify-cache`. Only a freshly published and checksum-verified synthetic 2 MiB fixture may have its source retired and cache rehydrated; previous files and Telegram messages are retained. The actual transfer 7 test authenticated on DC4, admitted four parts, then all four RPCs timed out after 30 seconds; PostgreSQL recorded paused/proxy, zero ACKs, four unresolved claims, retained bytes, and released leases. No new document publication or cache verification occurred. Do not retry unresolved claims or claim live round-trip success. See ROADMAP ROXI-11B.11 and local logs.

Independent real read-only full remote audit of QA object 1 on the same configured route passed (PID 1133137, exit 0, 11.62 s, ContentMatches). This does not resolve transfer 7's ambiguous writes or establish live parallel cache rehydration.

## Live DC4 Roundtrip, HTTP CONNECT Bridge & Discovery QA (2026-12-13)

With explicit operator authorization for bounded non-destructive QA against local session `1` (`user_id = 1`, `verified_home_dc = 4`, `Saved Messages`, paused transfer `7` left untouched), `telegram:roxi-discovery-qa 1 1 --confirm` executed against live Telegram servers (`--features grammers-client`) with zero phone numbers, chat titles, message text, or session keys logged:

- **Live encrypted restore + discovery over SOCKS5 (`socks5://127.0.0.1:10808`):** `home_dc=4`, `restore_ms=1730`; `list_dialogs(10, 0)` returned `10` (`has_more=true`, `dialogs_ms=3819`); `list_messages("saved_messages", "me", 10)` scanned `10` messages (`doc_messages=1`, `history_ms=684`); `refresh_document_reference` on `msg_id=38779` refreshed `25` reference bytes (`refresh_ms=1001`); `read_document_chunk(&loc, 0, 4096)` read `4096` bytes (`chunk_dc=4`, `chunk_sha256_prefix=48359453cfc1`, `read_ms=229`).
- **Live encrypted restore + discovery over HTTP CONNECT (`http://127.0.0.1:10808` via `HttpConnectBridge`):** `home_dc=4`, `restore_ms=1362`; `list_dialogs` `10` (`has_more=true`, `dialogs_ms=4495`); `list_messages` `10` (`doc_messages=1`, `history_ms=862`); `refresh_document_reference` `25` bytes (`refresh_ms=317`); `read_document_chunk` `4096` bytes (`chunk_sha256_prefix=48359453cfc1`, `read_ms=181`).
- **Live bounded `1 MiB + 17 B` roundtrip + publication + full SHA-256 verification + discovery over HTTP CONNECT (`--roundtrip`):**
  - Transfer `8` (`1,048,593` bytes, `3` parts, `DC 4`): `part=0` (`524288` B, `11.36s`) acknowledged before ingress completion (`Early forwarding proven`); `part=2` (`16.73s`) & `part=1` (`16.76s`) -> `ReadyToPublish`; source verify `0.176s`; Saved Messages publication RPC (`message 38829`) `0.211s`; full `GetFile` destination download & SHA-256 `052e57059cf7d8f67840e648801de73cfcce75a4dafed5bd5bd2c3dd7eb7924a` match in `5.605s` (`35.56s` total elapsed).
  - Subsequent live discovery scan right after publication: `dialogs=10` (`4728 ms`), `saved_messages_scanned=10` (`doc_messages=2`, `942 ms`), `refresh_document_reference(38829)` (`25` bytes, `368 ms`), `read_document_chunk` (`4096` bytes, `chunk_sha256_prefix=3dbfe5cbfb03`, `159 ms`).
- **Operational note:** On Linux Btrfs hosts, rebooting shifts anonymous minor `st_dev` (`54:18732755 -> 55:18732755`) while keeping the spool directory inode identical (`18732755`); local `roxi_storage.upload_spool_budget.root_identity` was explicitly updated to `55:18732755` without weakening application root-identity validation. Large live files (>200 MiB), multi-account live stress, worker SIGKILL live crash recovery, and paired PHP-vs-Rust live benchmarks remain open (`Release: Not ready`).
