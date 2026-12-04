# Verified remote download cache (ROXI-07E, ROXI-10A)

## Contract

The remote file identity remains the immutable verified storage object and
its original Telegram upload binding, publication marker and destination
locator. A file entry is not itself a remote object. Copy entries share one
cache row keyed by storage object ID. HTTP requests never accept a remote
message identifier or session credential supplied by the browser.

POST /files/{id}/download-status authorizes the logical entry and its visible
ancestors, then reserves a cache when the verified upload spool has been
cleaned. GET on the same path returns progress without starting a download.
Both are owner-scoped and private/no-store. POST uses normal web CSRF
protection. Responses contain state, confirmed_bytes and total_bytes; byte
counts are decimal strings. States: local (retained source), missing, queued,
retry_waiting, paused, removing, ready, failed. A local state reports database spool retention,
not a filesystem health probe. A missing/corrupt retained source is not
automatically replaced: that needs separate repair handling. Cleanup-pending
sources cannot be rehydrated until cleanup settles.

GET/HEAD /files/{id}/download serve either the retained source or a ready
cache through the same bounded digest-checking range reader. If neither is
available the response is 503. Partial cache bytes are never served, even for
ranges already filled. Headers remain attachment-only, octet-stream, nosniff
and private/no-store. Single byte ranges, HEAD, 206 and 416 are supported.
A corrupt part aborts the stream before its bytes can be sent.

## Worker and durable checkpoints

Run the existing interactive, exclusive account worker with the additional
flag --download. Example command (replace the three positional arguments
with the intended user, session and numeric API ID):

```bash
cargo run --locked --features grammers-client -- telegram:forward USER_ID SESSION_ID API_ID --download
```

This worker continues to process upload parts. Add --publish only if
publication of completed uploads is intended. It borrows the same restored,
verified personal account runtime. No extra sender or auth-key copy is
created. It checks the immutable account, session and DC, fetches fresh
message/document metadata for each chunk, and matches the original locator,
document size, publication filename and caption. It only issues inspection
and read RPCs in the cache-fill path. Current adapter supports the bound home
DC; cross-DC/CDN and live file-reference/error compatibility remain gates.

One tick downloads at most 512 KiB. It obtains the existing stable spool
file lock and allocates a PostgreSQL fencing token. It checks the committed
cursor and geometry, reopens the generated private .cache file, truncates
any uncommitted tail, checks each received part against the original durable
ACK digest, syncs file and directory, then advances the fenced database
cursor. A short physical file or mismatching digest fails closed. It rereads
all committed parts and the whole SHA-256 before marking the cache ready.
The file is kept on disk; the scan uses a bounded part buffer and ledger.
Cache and upload share the same configured global/user logical reservation
budgets and free-space floor; capacity is checked at reservation and again
before fetching a chunk. A repeated request does not reserve twice.

Initially, read errors retried at a persisted 60-second deadline, up to five consecutive
failures. A successful chunk resets consecutive failures. Integrity/identity
conflicts fail closed. The account worker stops on retry or failure; explicit
restart is required. Other work for that account respects pending cache retry
deadlines. Generic provider errors are not yet classified by actual Telegram
FloodWait duration; the fixed delay is not proof of safe provider pacing.
The exclusive Grammers session ownership gate remains unchanged.

The worker services at most one cache chunk before considering upload or
publication work; no extra idle delay follows a productive tick. This is
serial remote retrieval, not concurrent ranged MTProto reads or full QoS.
HTTP reader admission is four streams per process and the stable exclusive
object lock prevents competing file operations. There is no global
multi-process memory/concurrency scheduler or automatic cache eviction yet.
Cache reservations, including failed rows, continue to consume quota until
a future explicit safe eviction/repair implementation. No production service
was started, and no existing spool was cleaned by this development task.

## UI

The React/Inertia file manager has Prepare download; it posts a request,
displays state and committed bytes, and polls pending requests every two
seconds while the page is mounted. When local/ready, the attachment link is
offered. Navigation cancels pending polling. Build/typecheck pass; actual
browser/visual and long-running session tests remain open.

## Validation (2026-12-04)

- Applied forward migration 2026_12_04_060000_create_download_cache in
  dedicated roxi_storage; no legacy PHP data modified.
- Local HTTP-to-TCP simulator test: publish exactly once, corrupt local source
  and reject its read, retire the test spool, prepare from both original and
  copied entries, create exactly one cache row, retrieve from the remote
  simulator, then download correct full bytes and range. Unauthorized/guest
  requests denied. No second publication.
- Remote cache Resume test: commit first chunk, reject duplicate fill under
  actual OS flock, inject a temporary read interruption, preserve deadline
  and cursor, simulate an uncommitted synced tail, reopen spool, truncate tail,
  resume only missing bytes. Full object hash verified. Exact remote payload
  byte count proves no already committed chunk was fetched again.
- Corrupt remote part fails without advancing the committed cursor and is
  never exposed by the download handler.
- Shared budget test: a full upload reservation blocks cache reservation,
  releasing that test reservation permits cache reservation, and the cache
  reservation prevents a subsequent oversized upload reservation.
- Strict Clippy with Grammers, TypeScript, Vite production build and targeted
  integration tests pass. No external Telegram requests were needed.

## Cache lifecycle and parallel reads (2026-12-04)

Historical implementation; removal and retry behavior below is superseded by the durable intent section.

Forward migration 2026_12_04_070000_download_cache_lifecycle adds paused
state, last_access_at and an index for LRU selection. PATCH on
/files/{id}/download-status accepts action pause, resume, cancel or evict.
Controls authorize the file entry, resolve its shared object, then acquire
the same nonblocking stable file lock as cache fills and downloads. A busy
operation returns 409 and can be retried after the current batch or stream.
Pause preserves the committed cursor; resume requeues it. Cancel removes
only the local partial/failed cache and reservation. Evict removes only a
ready cache for a currently authorized bound account; it never deletes
Telegram documents, catalog rows, original spools or stable lock files.
Pending retry deadlines cannot be bypassed by pause or cancel. All copies
of the object share the cache action. UI exposes those controls and confirms
cancel/evict. Active RPC cancellation is not implemented.

The worker accepts --download-width 1..4 (default 1). Each batch performs
up to four concurrent bounded read RPCs after fresh locator inspection.
All local futures settle before commits; responses are validated and
committed in offset order. A failure preserves only the contiguous
successful prefix; later responses may be fetched again. The maximum
successful payload batch is 2 MiB. This is not a measured total process
memory bound, nor proof that a timed-out remote RPC has settled. The worker
checks upload/publication work between batches. There is no music-streaming
priority or multi-account bandwidth arbiter yet.

A scheduled task runs every minute when the scheduler is deployed. It
selects at most eight ready caches by oldest last_access_at, after 24 hours
of inactivity or under physical disk pressure (free space below twice the
configured free-space floor). Successful cache opens refresh access time.
The lock excludes active readers/fillers and the state/age/account gates are
rechecked before eviction. Removal syncs the private directory before the
database reservation is released. If process death occurs between unlink
and database commit, a stale row may remain; reads fail closed and explicit
eviction/retry can reconcile it. No full two-phase eviction crash test yet.
Authorized session metadata is not proof that the remote document still
exists. The cache is disposable; it is not an independent backup. Scheduler
is registered, not started. No real cache files were removed by these tests.

Validation: cache_pause_resume_parallel_and_lru and
parallel_cache_retry_commits_only_contiguous_prefix passed against the local
TCP simulator (four concurrent read futures, ordered verified bytes, no
early retry, pause/resume, busy-reader exclusion, access refresh, stale
eviction, rehydration and cancellation). Existing HTTP integration verifies
owner isolation, invalid action, pause/resume/evict/cancel. Strict Clippy
with Grammers and TypeScript/Vite build passed. No live MTProto requests.

## Durable cancellation, removal and provider pacing (2026-12-04)

Forward migration 2026_12_04_080000_download_cache_removal_intent adds
an indexed removal_requested flag. The local development PostgreSQL database
roxi_storage was migrated; roxi_storage_test uses isolated test fixtures.

Cancel and evict return the removing state once intent is persisted. Repeated
requests are idempotent and preparation cannot allocate a replacement until
cleanup finishes. Pending removals remain charged to the shared reservation
budget. A ready cache with removal intent is no longer available for new
HTTP GET/HEAD or range streams. Eviction still requires the stable lock and
an authorized remote binding; cancel can be accepted while a fill owns that
lock. Pause/resume still require a free lock and cannot undo removal.

The worker checks removal before metadata inspection, before issuing a
read batch and before advancing its fenced cursor. A concurrent write may
have reached disk, but cannot advance the committed cursor after removal
intent. Successful in-flight read futures settle without committing more
bytes; errors still preserve retry behavior. No attempt is made to cancel
an already dispatched MTProto request on the wire. This is cooperative,
durable cancellation with bounded read deadlines, not instantaneous network
cancellation. At most the in-flight batch continues; partial bytes are
never exposed.

Removal reconciliation is separate from the request transaction. Every
minute the scheduler processes up to eight pending removals, and the
download-enabled worker checks them during its five-second recovery cycle.
The reconciler takes the stable lock, rechecks pending intent and retry
deadline, unlinks the private cache if present, fsyncs its directory and
then releases the database reservation. A crash before unlink or after
unlink but before DELETE can safely be reconciled; the stable lock file
is not removed. The LRU pass uses the same mechanism. No remote messages
or original upload spool files are deleted. The scheduler/worker must be
running for asynchronous cleanup to finish.

The Grammers read adapter now recognizes FLOOD_WAIT and FLOOD_PREMIUM_WAIT.
For a parallel batch the largest returned wait wins, even if a different
offset failed first. The batch is discarded without advancing its cursor;
the full delay is persisted in PostgreSQL and existing session work
selection respects it. An unknown duration uses the conservative fallback
86401 seconds; this is not proof of the actual provider duration. Generic
read failures retain the 60-second retry. After five consecutive failures
a rate-limited cache remains retry_waiting until its deadline; it then fails
without another RPC. Cancellation cannot bypass that deadline. Worker restart
is still required after retry/failure, and live pacing remains unverified.

Tests use the local TCP simulator, a deliberately injected typed rate-limit
response, private spool fixtures and isolated PostgreSQL. The active-cancel
test simulates an unlink-before-DELETE interruption, not an actual host
power loss or SIGKILL during this specific operation. Live MTProto cache
rehydration, wire-level cancellation, cross-DC/CDN, stale retained-source
repair, browser visual tests, multi-account QoS and release gates remain open.

Final validation for this increment:
- Full simulator regression before the final rate-limit refinement: 31 passed,
  3 ignored (explicit subprocess/private-cluster QA fixtures), 0 failed.
- Final implementation: seven cache-specific simulator tests passed, including
  active cancellation, missing-file removal recovery, maximum FloodWait,
  retry exhaustion, LRU, quota, corruption and resume; the catalog HTTP
  full/range/download-control integration test also passed (8 targeted tests).
- Grammers-enabled strict Clippy for all targets, rustfmt check, TypeScript
  typecheck, Vite production build and git diff --check passed.
- Development migration applied successfully. No live Telegram RPCs,
  production services, branch, worktree, commit or push in this increment.
