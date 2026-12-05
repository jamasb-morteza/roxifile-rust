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

The account worker now periodically classifies expired transfer leases under the transfer row lock. No outstanding current-generation claims and no publication intent allow a clean checkpoint to resume; unresolved claims are paused, publication intents require review, and all old worker writes are fenced. This does not clear a stale Telegram session owner token or prove remote RPC settlement. See CRASH-RECOVERY.md for the private-cluster and SIGKILL evidence.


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
