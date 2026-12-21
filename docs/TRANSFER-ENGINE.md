# Transfer engine — initial Rust domain core

Status: provider-independent upload reducer, PostgreSQL durable upload/finalization checkpoints, a single-host persistent spool adapter and native TUS 1.0 HTTP endpoints are implemented and locally integration-tested. Live Telegram forwarding and publication worker integration remain pending.

## Telegram and Linux Mesh copies

The 2026-12-20 changes cover ROXI-04A.07, ROXI-05D.09–.12, ROXI-08 and ROXI-21B.12–.14. The copy bridge uses the RoxiFile server and its private spool. Existing direct Mesh peer traffic keeps its own transport. A copy preserves the original file. Cross-account Telegram migration also leaves the original in place.

### Deployment and old records

1. Review existing cross-provider history and back up PostgreSQL before applying `2026_12_20_100000_pin_telegram_mesh_transfers`. Stop older workers before switching versions. The migration marks historical Telegram/Mesh stages without safe source or mount bindings as failed. It also flags earlier completion claims lacking matching Telegram destination evidence. It never removes files, cancels independent legacy uploads or replays a request. Inspect both locations and outstanding Telegram uploads before submitting a fresh request.
2. Deploy the matching application, frontend and Linux agent. Run the scheduler, the Telegram upload and download workers with access to the same persistent spool, and `roxifile-mesh-agent serve` with the intended root mapping. The scheduler calls the bounded cross-provider batch every minute. `storage:process-cross-transfers` runs a batch manually. Keep the agent connected for long copies.
3. Pair a Linux device and grant write permission for incoming files or read permission for outgoing ones. Use a relative path within that root. The bridge uses authenticated Mesh HTTP requests, the device process session when enrolled, and a 704 KiB body limit for base64-encoded chunks of at most 512 KiB. Allow these requests through the HTTPS reverse proxy.

### Progress and recovery

| Direction | What advances progress | What completes the request |
| --- | --- | --- |
| Telegram to Mesh | A device reads acknowledged parts of a visible, pinned, verified Telegram upload. Missing local content requests the existing download cache. Progress counts bytes served. | The agent syncs and hashes its private staging file, requests permission to publish, renames without replacement, reopens the final file and submits the matching size and SHA-256. The service trusts this paired agent for the final receipt. |
| Mesh to Telegram | The agent hashes the source on open and resume. PostgreSQL binds one Telegram upload, stores the first size and digest and commits the ingress cursor with the parent. | The worker checks the complete source digest before publication. The parent completes in the catalog transaction after verification of the actual message, file size and digest. |
| Telegram to Telegram | The batch reads a bounded window from the original object into one upload on the pinned target account. | The same Telegram publication and independent verification rules apply. |

- When resuming a download the agent can reread an earlier offset after a crash. It cannot skip bytes. A lost receipt can be retried against a published file after readback. The agent refuses symlinks, nested mounts, hard-linked files and existing destinations without prior authorization.
- Telegram uploads support 1 to 4,000 parts of up to 512 KiB each. At 16 MiB ahead of confirmed progress the spool applies backpressure. Per-request range verification loads the relevant part receipts and hashes each touched part in full. Full-file recovery and audit reads keep their whole-ledger checks.
- Cancellation before publication stops further writes and fences the bound upload. After publication begins, reconcile the existing destination. For an ambiguous Telegram result, use the existing publication review process. A paused upload remains recoverable. A source mismatch stops the child before the publish call.
- Server source selection requires unprotected, verified Telegram uploads. Device keys, protected ciphertext conversion, arbitrary chat imports and native non-Linux endpoints remain outside this bridge. The bridge observes available destination capacity and the configured free-space reserve when reported. It paces each sequential upload or download after releasing transaction locks. A nonzero fleet bandwidth cap pauses bridge data requests until coordinated bandwidth leases are supported.
- Open release checks include physical interruption and reboot, full application plus agent against a dedicated Telegram account, throughput and per-direction pacing under competing traffic, partial-file cleanup after terminal cancellation, and receipt recovery after permanent device loss. Preserve any private `.roxifile-transfer-telegram-*.part` file while its transfer can still resume.

### Load and recovery checks on 2026-12-20

The first local round trip stalled on the 60-request API limit. Each 512 KiB part used one request, and both directions competed with heartbeats and other API calls. The chunk POST now keeps the HTTPS and 704 KiB body requirements, verifies the device and process session before decoding the body and has its own counters. The per-client guard allows 128 requests per second. Authentication failures are limited to 60 per minute per IP. An authenticated device can send 64 requests per second, which bounds raw chunk data at 32 MiB/s before protocol costs. The existing directional QoS policy can impose a lower rate. Polling and device pairing retain their original limits.

- A busy read slot or a locked destination spool returns HTTP 429. The Linux agent retries the same chunk and offset after 1, 2, 4 and 8 seconds. Continued pressure defers the copy to a later poll. An agent restarting with extra unconfirmed bytes in its private staging file truncates to the server cursor and syncs before continuing. A shorter local file resumes at its actual length. Publication still requires full readback.
- After the Telegram retry budget is exhausted, the transfer manager can offer an explicit retry for an incomplete Mesh copy or Telegram account migration. The upload must have an active parent with identical size and cursor, a live reservation and a prefix ending on a part boundary. The server checks every stored part against its digest, the session, retry evidence and the current fence before requeueing. The original upload ID, generation, retry budget and acknowledgements survive. Expired reservations, corrupt data, unknown provider outcomes and stale tokens cannot use this path.
- Account copy workers skip paused, expired and fully buffered children. A worker that loses a read slot defers without recording a failed copy. Overlapping workers can reuse progress for the same pinned Telegram source. A device writing at an obsolete offset still gets a conflict.

| Local fixture | Observed result |
| --- | --- |
| [Linux agent and application](../tests/support/telegram_mesh_restart.rs) with PostgreSQL and simulated Telegram | A 17,301,541-byte file round-tripped exactly. SIGKILL stopped the agent after 1,048,576 bytes in each direction. The upload stalled at the 16 MiB limit with forwarding withheld, then resumed and completed in 34 sends and one publication. The test advances the exited process’s 120-second lease in its private database. |
| [Crash scenarios](../scripts/qa-crash-local.sh) | All 13 isolated cases passed. They include HTTP interruption, server and worker SIGKILL, PostgreSQL outage and restart, unknown acknowledgements, publication recovery, cancellation, playback capacity and concurrent worker limits. |
| [Private Redis](../tests/support/redis_app.rs) | Six opt-in tests passed. They covered Mesh heartbeat feedback, playback batch limits and expiry, feedback validation and throttling, and preservation of durable acknowledgements, flood deadlines and maintenance ownership across Redis outages and queue loss. |
| [Telegram stress](../tests/telegram_feasibility_stress.rs) and [simulator](../tests/telegram_simulator.rs) | Four stress cases passed with concurrent accounts, proxy faults, worker takeover and playback during upload. The independent 52,428,817-byte run verified 101 parts at peak concurrency eight. The local simulator reported 4,534 ms upload and 12,994 ms total, excluding fixture preparation. |
| [Two Linux peers](../scripts/qa-mesh-quic-local.py) | Two independent agent pairs on one host ran concurrently. The scoped LAN pair verified 200 MiB. The 16 MiB forced-relay pair resumed from 1 MiB after both agents stopped and the shared root reconnected. Separate cases passed for lost receipts, denied publication, cancellation, live QoS reload and playback priority. Two additional LAN pairs ran concurrently with separate control fixtures. One retained the published inode after a lost receipt and the other left no final file after denial. The metadata fixture bounds each control message to 4 KiB and allows elapsed-time headroom for repeated polling in longer benchmarks. |

The scoped application run passed 217 tests across `cross_provider_transfers`, `mesh_telegram_permissions`, `storage_mesh`, `telegram_feasibility_stress`, `telegram_simulator`, `transfer_status` and `tus_http` with `grammers-client`. It filtered out two S3 cases and skipped 36 opt-in tests. The process and Redis checks above ran separately. Linux agent and core tests passed 35 cases with the relay features enabled. The scoped application and Mesh Clippy checks passed with warnings denied.

These timings describe a local debug build. External throughput, process restart on separate physical devices, real Telegram limits and real device reboot remain open. See the [commands](TESTING.md#telegram-and-mesh-recovery).

### Local validation on 2026-12-20

- The application used `APP_ENV=testing`, isolated PostgreSQL, temporary spools and `cargo test --offline --locked --features grammers-client` with one test thread. The final nine targets were `cross_provider_transfers`, `mesh_telegram_permissions`, `telegram_connections`, `telegram_provider`, `multi_provider_storage`, `mesh_index_and_pools`, `storage_mesh`, `telegram_drive_precognition` and `tus_http`. They passed 100 tests with two ignored. The simulator separately passed `local_sigkill_ingress_tail_recovery` and `sharing_boundary_never_combines_foreign_sources_or_destinations`. Avoid rebuilding the simulator during the crash test because it launches its own executable.
- [Bridge HTTP tests](../tests/cross_provider_transfers.rs) cover a file larger than one chunk, replayed reads and receipts, bad offsets, a changed digest and verified catalog output. [Device access tests](../tests/mesh_telegram_permissions.rs) cover scope, mount, grants, reserved paths, the fleet limit, cancellation, zero publications on a digest mismatch and a single publication after lost acknowledgement.
- The [Linux agent tests](../crates/roxifile-mesh-agent/src/telegram_transfer.rs) use a loopback HTTP fixture and local files to exercise interrupted reads, a lost final response, backpressure, changed sources and confined publication. The agent, core and Android package tests passed 37 cases in total. Android coverage concerns existing peer features.
- The [Chromium scenario](../tests/frontend/file-manager-browser.mjs) uses synthetic routes to exercise the Persian UI, a dropped response followed by reuse of the same request ID, direction-specific grants and background status refresh. This is separate from the PostgreSQL and Linux agent fixtures. No real Telegram account, external object store or production installation was used.

## Source and architectural decision

The original application has a dual ingress/Telegram cursor in `app/Domains/Files/Models/ResumableUpload.php` and a bounded out-of-order window in `app/Domains/Files/Services/ResumablePartLedger.php`. The latter folds only a contiguous acknowledged prefix, rejects expired leases and changed source digests, and persists the cursor and ledger in PostgreSQL. The Rust reducer preserves those invariants that can be represented without infrastructure. It is not a replacement for durable leases, persistence or remote verification.

Implementation: `src/support/transfers.rs`. Keep it independent of Grammers and Laravel infrastructure; bind those in transfer actions and supervised workers after feasibility. No new dependency or crate is required for this slice.

## Typed geometry

- `ByteCount`: nonnegative bytes in PostgreSQL signed BIGINT range; reject larger values. The persistence adapter must validate signed input before conversion.
- `Generation`: positive monotonic number in BIGINT range, with checked next generation.
- `PartIndex`: zero-based u32; provider must supply validated maximum part count and nonzero part size. No Telegram limits assumed here.
- `PartPlan`: exact half-open byte ranges, including final short part; empty objects have zero parts and require provider-specific finalization handling.
- `Sha256Digest`: exactly 32 bytes. Hashing and spool-source verification are future worker responsibilities.

## Bounded acknowledgement reducer

`UploadWindow` separates committed ingress from the contiguous confirmed remote prefix. Claims contain generation, part index, monotonic attempt and expected digest. A claim is accepted only when its entire range is committed, it is within the configured sliding window, and it does not conflict with a previous claim or acknowledgement. Out-of-order ACKs stay pending until the missing prefix closes; memory is proportional to the configured width rather than total file size. The reported backlog is ingress minus contiguous confirmation, not necessarily every unacknowledged network byte.

A same-generation retry must preserve its digest and use a strictly newer attempt; a stale callback cannot advance the cursor. A generation restart clears remote acknowledgement state and retains ingress. It does not prove that the old remote worker stopped.

`restore_pending` reconstructs a cursor and pending claims from an atomic durable snapshot, rejects duplicates, inconsistent prefix or stale generations, and preserves out-of-order acknowledgements. `restore` is only suitable when no outstanding durable claims exist. Restore does not establish worker ownership. Database integration must allocate durable attempts and fence old workers before scheduling resumed requests.

## Remaining integration requirements

- Connect the existing durable cursor, part ledger, provider generation and lease checkpoints to a supervised Grammers worker.
- Compare the spool's SHA-256 readback with the persisted claim digest before dispatch and acknowledgement; retain the exact spool until safe retirement.
- Dispatch only fully committed parts while TUS ingress is still active; bound per-transfer and global/account concurrency and apply provider-specific limits.
- Persist remote ACKs through the existing guarded transaction and fold only the contiguous acknowledged prefix. A crash before commit requires reconciliation or safe replay.
- Apply retry budgets, cancellation/drain and temporary part-expiry handling in the actual worker.
- `parts_ready` means the complete contiguous part prefix is confirmed, **not** final publication or destination verification. Authorization, integrity, finalization and cancellation still need independent gates.

## Evidence

2026-12-03: `cargo test --locked --lib` passed (11 tests: 10 transfer tests + 1 readiness test); `cargo clippy --locked --lib -- -D warnings` and `cargo fmt --all --check` passed. Transfer tests cover boundary geometry, overflow, committed-only claims, bounded windows, all six three-part acknowledgement orders, stale attempts/generation, changed digest, snapshot restore, duplicate and inconsistent checkpoints.

No live or database tests executed because development isolation is not yet configured. No claim of transfer throughput or production readiness.


## Upload lifecycle (ROXI-05A.13–14)

The pure reducer in `src/support/transfers/lifecycle.rs` permits only explicit transitions: queued → transferring → ready to publish → publishing → verifying → completed. Pause and retry waiting require drained work and explicit resume. Cancellation before publication moves through CancellationRequested and becomes Cancelled only after settlement. Publication uncertainty moves to NeedsReview; no direct retry or cancellation is allowed after publication begins. Reconciliation may re-enter ReadyToPublish only after proven absence and preserved valid source; observed publication re-enters Verifying. Terminal states do not reopen.

These events are internal evidence assertions, not authorization tokens or public API commands. The worker must check durable leases/fencing, integrity, quota, cancellation, authorization and transaction commits before applying them. The reducer does not execute remote calls or prove remote absence. Manual recovery after publication requires reconciliation, not silent cancellation. Download lifecycle and durable state migration are pending.

Evidence: six lifecycle tests plus ten existing transfer tests, four database guard tests and one readiness test passed (21 total). Cargo format, check and strict library clippy passed. No live transfer or database integration executed.

## Byte boundary contract (ROXI-01B.08)

Checked FileSize, ByteOffset, ByteLength and ByteRange now share ByteCount bounds. PartPlan delegates range validation to ByteRange. PostgreSQL uses nonnegative BIGINT with cursor ordering constraints; JSON uses canonical decimal strings and TypeScript uses bigint. See [DATABASE-CONTRACT.md](DATABASE-CONTRACT.md). PostgreSQL temporary-table tests validate the numeric contract; durable transfer tables and HTTP protocol integration remain pending.


## Durable upload checkpoint (ROXI-05B)

Migration: database/migrations/2026_12_03_190000_create_upload_transfers.rs (applied to the dedicated development database). Adapter: src/support/transfers/durable.rs. The two tables are upload_transfers and upload_transfer_parts. PostgreSQL is authoritative; no Redis state is used. Owner user_id references users; final file identifier is nullable until a future publication flow creates and verifies it.

All claim, ACK, ingress and generation mutations serialize using the transfer row lock in a short Laravel database transaction. An ACK is bound to the exact transfer ID, generation, fence, part, attempt and digest. A bounded query folds only a contiguous acknowledged prefix; completed ledger rows remain for history and digest matching across generations. Duplicate exact ACKs are idempotent while the lease is valid and state permits it. Claim/ACK methods assert evidence supplied by the internal caller; they do not prove bytes were written or Telegram accepted them. Dispatch only after the claim transaction commits. Do not wrap dispatch in a surrounding uncommitted transaction.

Lease acquisition increments the fence; renewal requires a live matching lease. Expiration uses PostgreSQL clock_timestamp and each ledger mutation rechecks the fence and expiry at its final update. A new lease rejects stale callbacks. Generation restart retains ingress, resets confirmation, preserves old ledger digests and fences the old worker. The caller must guarantee a fresh provider identifier and retained exact source; only immediate prior ID reuse is currently checked. No assumption is made that an expired lease stopped an in-flight Telegram request.

Retry count, classification and next eligibility are persisted. A retry or cancellation request fences the old lease. Cancellation remains cancellation_requested until a future settlement worker verifies that outstanding operations stopped. mark_parts_ready requires the complete acknowledged prefix but does not publish. Spool reservations and physical file association are now wired through the internal Spool adapter. Destination verification evidence remains an internal trusted-worker assertion; actual Telegram publication and overlapping worker dispatch are not wired. Native TUS endpoints are implemented; trusted worker checkpoint methods remain internal.

Evidence: 8 local PostgreSQL integration tests covering contiguous ACK folding and duplicate ACK, bounds and changed digest, expired lease takeover, owner scope/cancellation, SQL constraints, retry timing, generation restart and cross-transfer callback rejection. Total Rust suite: 41 passed. Tests use Laravel's isolated rollback test copies, not a process crash or simultaneous independent worker connections. Production concurrency, crash recovery, provider-specific idempotence and remote verification remain pending.


## Durable finalization and cleanup checkpoints

The forward migration 2026_12_03_200000_add_upload_finalization_checkpoints adds upload_provider_generations and publication/verification/cancellation/cleanup evidence columns and constraints. The durable/finalization.rs adapter provides owner-scoped recovery snapshots, finalization leases, publication intent, observation, uncertainty/reconciliation, verification commit, cancellation settlement and cleanup intent/lease/receipt.

- Provider upload identifiers cannot be reused across any recorded generation of the same transfer. A claim requires an already-bound provider identifier. Account/DC-specific global uniqueness and provider-specific upload validity remain transport concerns.
- A publication key is unique across transfers and bound to the exact destination and source digest. Expired publishing/verifying leases atomically enter needs_review. No publication can begin from that state. Proven absence may restore ready_to_publish only if there is no recorded file identifier; an observed identifier cannot be replaced. The caller must ensure old dispatches cannot publish later, not merely that the file is absent at one instant.
- Completion accepts only evidence matching the intended key, destination, observed identifier, byte count and source SHA256. It records verification and clears/fences ownership atomically. Source and remote hashing are not performed by this adapter; the internal trusted worker must independently establish evidence before calling it.
- Cancellation request fences the active worker; cancellation settlement requires a new live lease and verified drain/no future spool writes. A lease is not proof of drain. No cancellation is accepted during uncertain/in-flight publication.
- Cleanup intent is permitted only after completed or settled cancelled state. Cleanup is separately leased and fenced; the cleaned receipt requires the current lease and verified durable file absence. Failed transfers retain source. The single-host physical spool adapter is implemented in ROXI-06B. Its orphan sweeper and production recovery orchestration remain open in ROXI-08E. No public endpoint exposes these trusted-worker methods.

Validation at finalization stage: 12 PostgreSQL durable tests; 45 Rust tests passed. Strict Clippy, formatting and diff checks passed. The spool follow-up below supersedes the earlier statement that physical cleanup was not implemented. No live Telegram or concurrent independent DB workers.


## Persistent spool (ROXI-05B.14 / ROXI-06B)

Implementation: src/support/transfers/durable/spool.rs; configuration: src/config/spool.rs; migration: 2026_12_03_210000_add_spool_reservations.rs.

### Storage contract

- One dedicated local filesystem root per database/host. The root must already exist, be owned by the service UID, and have exactly mode 0700; its ancestors must be trusted and not writable by untrusted users. Each data/lock file must be owned by the service UID, regular, single-link and exactly mode 0600.
- Open the root without following a final-component symlink. Data and lock files are opened relative to the held directory descriptor with O_NOFOLLOW; filenames are derived only from a database-generated UUID. The persisted (device,inode) root identity prevents a second machine or alternate local path from using the same database reservation.
- This is deliberately single-host. Do not mount the same spool DB budget against multiple independent local roots or treat NFS/shared filesystems as supported. Distributed spool requires a different storage and locking contract.
- Stable per-transfer lock files use nonblocking OS flock; lock files are retained after data retirement so a waiter cannot lock an unlinked inode while another process creates a new lock inode. A future janitor may retire lock files only with a separate no-open-handle proof.

### Reservation and disk accounting

upload_spool_budget is a singleton configuration row serialized with FOR UPDATE. Its root identity and configured global/per-user limits are immutable after first use; a mismatching process fails closed. Each transfer reserves its entire declared size before it receives a spool_key. Global and per-user limits count all non-cleaned reservations. The filesystem capacity check accounts for all still-unwritten bytes on active transfers plus the new reservation and a configured minimum-free-space floor. Every append repeats the outstanding-reservation capacity check immediately before writing. External processes can still consume disk between the check and the write; write errors remain fatal and do not advance the durable offset.

Configuration: ROXIFILE_SPOOL_PATH, ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES, ROXIFILE_SPOOL_USER_LIMIT_BYTES, and ROXIFILE_SPOOL_MIN_FREE_BYTES. The local .env uses storage/app/private/spool as a private directory; .env.example documents the same relative default. The SpoolStorage configuration section constructs the adapter. Root provisioning is intentionally explicit; the app does not silently create a permissive directory.

### Write and recovery protocol

1. Acquire the current PostgreSQL lease and stable per-transfer flock.
2. Lock the transfer row; validate owner, generation, fence, lease expiry, expected offset and declared file size.
3. Check outstanding reservations and filesystem free space.
4. Open/create the generated data file without following symlinks. Reconcile any existing tail to the last PostgreSQL-committed ingress offset. If file length is shorter than that offset, fail with MissingBytes; never move the offset backwards silently.
5. Write at most 1 MiB, sync_all() the file and then the spool directory. Only after both succeed, update the PostgreSQL ingress offset in the same guarded transaction.
6. If the filesystem write or PostgreSQL commit fails, leave the durable cursor unchanged. The next append/recovery truncates any uncommitted tail and syncs that repair before continuing.
7. read_part returns only a complete range whose end is at or below committed ingress, bounds memory to 1 MiB, and computes SHA-256 from the actual stored bytes. The Telegram worker must compare/record this digest in its durable claim before dispatch.

The generic commit_ingress adapter now rejects transfers with a managed spool_key; callers cannot advance a managed TUS cursor without the physical write path.

### Retirement protocol

Only a completed or settled-cancelled transfer can request cleanup. A cleanup worker acquires a separate fenced lease, locks the same stable flock, verifies the DB state, opens the generated data file without following symlinks, unlinks only that name, fsyncs the directory, and records the cleaned receipt while the lease remains valid. If the process stops after unlink/fsync but before the DB receipt, retry treats an already-absent file as success and writes the receipt. The lock inode remains. Failed and needs-review transfers retain their spool.

### Evidence and remaining gates

Migration 2026_12_03_210000 applied to the dedicated roxi_storage development database. Six isolated PostgreSQL/filesystem tests cover durable append and exact offset, SHA-256 readback, uncommitted-tail truncation, missing committed bytes, global/per-user quotas, disk floor, writer exclusion, wrong-root rejection, symlink rejection, stale-fence rejection and the unlink-before-receipt retry window. The full Rust suite passed 59 tests after native TUS integration; strict all-target Clippy, rustfmt and git diff --check passed.

Not yet validated: abrupt SIGKILL/power-loss testing, multi-process independent DB connections, high concurrency, filesystem fault injection, orphan scanning/repair, Telegram worker streaming, end-to-end cancellation drain, production volume provisioning, large-file throughput/RSS and independent security review. This implementation is a single-host local-filesystem adapter, not a production-ready distributed storage service.


## Native TUS ingress (ROXI-06A)

The HTTP implementation lives in `src/http/handlers/tus.rs`; routes are registered in the Laravel `web` group and documented in [TUS-PROTOCOL.md](TUS-PROTOCOL.md). The web group is intentional: it supplies session authentication and CSRF protection. The public resource identifier is a database-generated UUID and all lookups are owner-scoped. OPTIONS advertises only the extensions actually implemented: creation, expiration, termination and SHA-256 checksum. Deferred lengths, creation-with-upload, concatenation and cross-origin access are not advertised or supported.

The forward migration `2026_12_03_220000_add_tus_upload_sessions.rs` adds TUS resource metadata/expiry and a distinct ingress lease owner, expiry and monotonic fence. TUS PATCH calls `Spool::append_ingress`; it never acquires or replaces the Telegram worker's `UploadLease`. Both ingress append and worker part-read share the stable per-transfer filesystem lock. This permits a worker to read already committed complete parts while later browser PATCH requests continue, without allowing stale ingress requests to advance the durable offset. The PostgreSQL offset advances only after the data file and spool directory have been synced.

Termination and expiration immediately make the TUS resource unavailable and fence ingress. Active worker ownership is also fenced where the state permits, but the handler does not pretend that fencing proves an in-flight remote call has stopped. Physical deletion is deferred until the existing cancellation settlement and separately fenced cleanup protocol has completed.

HTTP integration coverage includes OPTIONS capabilities, authenticated creation, HEAD offset/metadata/expiry, successful PATCH with SHA-256 checksum, checksum mismatch rejection, stale offset conflict, cross-owner 404, DELETE termination, expiry-to-410, missing authentication and unsupported version. Protocol unit tests cover strict base64, metadata parsing, checksum matching, opaque UUID validation and RFC 7231 expiry formatting. PostgreSQL/filesystem coverage verifies that a worker lease remains valid while the separate ingress lease appends and that stale ingress fences cannot mutate the spool.

Still pending: Grammers dispatch of committed parts during browser ingress (ROXI-06C), browser uploader integration, automatic expiry/orphan sweeper, supervised cancellation drain, cross-origin CORS, SIGKILL/power-loss QA, independent multi-process connections, large-file performance/RSS and independent security review. Native TUS endpoints are implemented, but the complete transfer pipeline is not release-ready.


## Bounded provider forwarding tick (ROXI-06C)

Implemented in src/support/transfers/durable/pipeline.rs. The internal tick receives an already authorized PartTransport, application user ID and transfer ID. It acquires a fenced worker lease, selects only complete committed parts within the durable window, skips acknowledged parts, reads actual source bytes and persists SHA256 claims before dispatch. It then concurrently awaits at most eight bounded RPC futures; no database transaction spans a remote call. Each successful response commits its exact fenced claim and folds only the contiguous acknowledged prefix. A new tick can start while browser ingress remains incomplete; the ingress lease is independent and can commit additional bytes during a pending provider RPC. A normal tick releases its worker lease after draining its local futures. When all bytes are acknowledged it enters ready_to_publish, never completed.

The optional Cargo feature grammers-client pins grammers-client 0.12.0 with proxy support. TelegramParts checks get_me against the expected Telegram account, uses an explicit fixed DC and invokes SaveFilePart or SaveBigFilePart depending on total length (10 MiB threshold). The generated provider ID is stable per generation and bound to the account/DC scope. Only successful Bool true responses count as ACK. Part geometry follows https://core.telegram.org/api/files; the 4,000-part ceiling is provisional, since Telegram reports account-specific limits dynamically. Session creation, account ownership authorization and DC authentication remain the responsibility of the future authorized provider registry. No session credentials are stored in the ledger.

Retry: explicit temporary provider failures retry after five seconds, flood waits respect the reported delay (up to one day), with five retries before pause. Unexpected or uncertain provider outcomes pause for review, without automatically starting another generation or publishing. A timeout only ends local waiting, not necessarily the remote request. A process killed during a call can leave a claim in the ledger; safe replay and temporary part lifetime must be validated on Telegram before production. An expired or terminated TUS cannot acquire/renew a transferring worker lease or commit more forwarding checkpoints.

Backpressure: from immutable Telegram binding (or an existing generic provider handle), ingress refuses to exceed 16 MiB of contiguous-unconfirmed backlog. The check runs under the transfer row lock before touching the physical source; the bound-session lookup occurs after locking when the candidate write would exceed the cap. PATCH returns 429 with Retry-After: 1 and the unchanged committed offset. Unbound resources without a provider handle remain governed by spool quotas; the limit is deliberately not applied to those resources, since no worker may be configured yet. An explicitly staged internal unbound source can already exceed the cap before binding; such a source is not truncated and no further ingress beyond the cap is admitted until the worker catches up. In retry_waiting the browser may continue until this cap. The default 16 MiB limit, maximum eight part calls, 30-second RPC deadline and 120-second worker lease are conservative development decisions, not benchmark-proven production settings.

Validation: 6 new simulated-provider PostgreSQL/filesystem tests cover early dispatch, ingress during a remote call, parallel out-of-order ACKs, stable file ID, retry eligibility and ACK skipping, uncertain response pausing, expired resources and backpressure with actual spool writes. Default Rust suite: 65 passed; feature-enabled library suite: 31 passed, including validation of Telegram part geometry; strict all-target Clippy with the feature, rustfmt and git diff checks passed. Grammers adapter compiled; no Telegram account was accessed and no remote bytes were uploaded. Automatic Laravel queue/supervisor wakeup, authorized provider mapping, account-wide concurrency, controlled process shutdown, real MTProto replay/expiry and final publication/verification remain required. Do not mark the complete ROXI-06C release gate as passed.


## Authorized Telegram forwarding update (ROXI-04C)

A TUS transfer can now be atomically bound to an authorized personal Telegram session at creation. The provider module separates routing metadata from the generic transfer aggregate. Both pre-acquisition and locked batch scope checks enforce the stored account/session/DC binding. A foreground account worker discovers committed work from PostgreSQL; its borrowed Grammers adapter cannot outlive the verified sender runtime. Expired bound leases require review, not automatic takeover. Live forwarding, publication and verification remain pending. See TELEGRAM-PROVIDER.md.


## Publication and destination checksum (ROXI-04C.07)

The operator worker can opt into --publish to process fresh ready_to_publish work. It rehashes the complete retained source against the active-generation part ACK ledger, persists the stable random_id intent, sends a forced document to the bound Saved Messages account, then re-reads its bytes in bounded 512 KiB chunks and commits completion only on exact SHA-256 and length equality. An ambiguous intent is never automatically resent; telegram:verify-publication can read and validate an operator-identified existing message. See TELEGRAM-PROVIDER.md for limitations. No live Telegram transfer or automatic spool retirement has been validated.


## Expired lease classification

The recovery module preserves committed generation/ingress/ACK evidence, fences expired ownership and distinguishes resumable, part-review and publication-review checkpoints. The isolated crash harness demonstrates actual worker subprocess death and PostgreSQL immediate restart. Production session ownership recovery remains separate. See CRASH-RECOVERY.md.


## ROXI-08E retirement follow-up

See [SPOOL-RETIREMENT.md](SPOOL-RETIREMENT.md). The scheduled terminal cleanup and conservative cancellation/expiry settlement now reconcile known pending cleanup after lease expiry. Successful source retirement requires explicit intent; orphan inventory is read-only. Unknown files and unresolved remote claims remain retained.

### ROXI-06C.02 — Independent HTTP/forwarding overlap (2026-12-05)

Reproduce the local independent-process test:

```bash
./scripts/qa-crash-local.sh --overlap
```

This opt-in case starts its own Unix-socket-only PostgreSQL cluster, migrates it,
runs the actual application HTTP server on loopback, and drives the real
durable forwarding pipeline from a separate committed database context with a
local TCP Telegram simulator. It uses a synthetic authenticated account, TUS
creation with immutable owner/session/DC binding, and a 17,301,521-byte file.
A partial first part is not scheduler-ready; a complete part is eligible.
Before any provider upload ID exists, the 16 MiB backlog limit returns 429,
Retry-After 1 and the unchanged Upload-Offset, with unchanged committed part
digests and physical file length. Once the first part is acknowledged, the
simulator holds the next Save response at a one-shot TCP barrier. The independent
HTTP process commits another PATCH and returns status with a larger ingress
cursor, unchanged ACK prefix and one active part claim before that barrier is
released. Final ingress completes, the worker sends the remaining complete
parts (34 total, bounded width four), publishes once and verifies the full
destination SHA-256. The catalog contains exactly one verified object.

```text
HTTP_OVERLAP_RESULT bytes=17301521 first_ack_before_final_patch=true committed_patch_during_rpc=true initial_backpressure=429 exact_offset=true parts=34 publications=1 sha256_verified=true
```

Observed process 1072656, exit 0. No wall-clock network throughput claim:
the one-shot barrier explicitly proves the overlap. This is actual HTTP
socket traffic and independent PostgreSQL connections, not a physical
browser process, live Grammers MTProto or deployed supervisor. The 16 MiB
cap is a conservative policy, not a production-tuned value. A stalled or
unavailable worker can intentionally backpressure the browser; explicit
unbound staging remains quota-limited. No live session/proxy is opened by
the test. Production deployment, live provider, multi-host and sustained
throughput/RSS gates remain open.
