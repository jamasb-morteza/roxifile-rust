# Telegram integration and persistent sessions (ROXI-03A–03D)

The local implementation combines an authentication runtime, encrypted owner-scoped PostgreSQL sessions, a single-host supervisor and operator commands. Live Telegram compatibility and production readiness still require dedicated QA.

## Version-matched source audit

Audited the installed grammers-client, grammers-session, grammers-mtsender and grammers-tl-types 0.12.0 sources. Both direct dependencies are pinned exactly; the optional Cargo feature is grammers-client. The session crate enables serde, not its SQLite storage feature. The bundled api.tl identifies layer 233.

| Concern | Observed source behavior |
| --- | --- |
| Authentication | Client::request_login_code, sign_in, check_password, bot_sign_in, is_authorized, get_me and sign_out are available. LoginToken and PasswordToken carry temporary challenges; the former is opaque. |
| QR | No high-level QR orchestration was found in the inspected auth module. Layer 233 has auth.exportLoginToken, importLoginToken and acceptLoginToken plus migration/success variants. Legacy RoxiFile has QR login (MadelineProtoPersonalTelegramSessionClient::qrLogin); this is a required parity gap, not optional. |
| Session persistence | The Session trait has cheap synchronous home_dc_id/dc_option reads and asynchronous mutations, peer and update-state APIs. Default MemorySession is not persistent. Upstream optional SQLite backend is not selected. |
| Sender pool | One running SenderPoolRunner coordinates on-demand connections; current implementation finds an existing connection by DC or creates one. The upstream request channel is unbounded, so caller-side concurrency bounds remain necessary. Parallel RPCs do not imply multiple network connections to one DC. |
| Transport | Default Full MTProto transport; source also includes Abridged, Intermediate and Obfuscated implementations. SOCKS5 configuration supports optional authentication; direct fallback is not implicitly selected in the RoxiFile runtime. |
| DC | invoke_in_dc explicitly targets a DC; login code migration may alter the home DC. Raw invoke_in_dc does not itself call the high-level client's private copy_auth_to_dc. Live secondary-DC authorization must be verified before selecting a transfer DC. |
| Upload/download | upload_stream/upload_file, iter_download/download_media and raw SaveFilePart/SaveBigFilePart exist; existing pipeline uses low-level part methods. |
| Errors/retry | InvocationError distinguishes RPC, IO, transport, session, invalid DC, authentication and dropped calls. Default AutoSleep can sleep/retry flood or slow-mode waits; our runtime opts into NoRetries so the application can control retry decisions. |
| Compatibility risks | Raw methods are outside the minor-version stability guarantee. request_login_code has panic/unimplemented branches for unusual SentCode variants; check_password assumes SRP fields and has panic paths. These must be handled/reviewed before an Internet-facing auth UI. Live Telegram interoperability, recovery, flood behavior, account quotas, proxy changes and throughput are not proven by reading source. |

## PostgreSQL registry and ownership

Forward migration 2026_12_04_010000_create_telegram_sessions creates telegram_sessions with an owner user_id, personal/bot connection kind, pending/authorized/invalidated state, optional verified Telegram account ID, encrypted snapshot and an opaque UUID owner token with monotonic BIGINT fence. Owner scope is included in every registry lookup and mutation. A partial unique index prevents two authorized registry rows from claiming the same Telegram account ID, including across application users. This is intentionally a restrictive initial policy; shared/invite access must be implemented as explicit grants rather than duplicate ownership rows. Concurrent pending logins might still create separate remote sessions before the DB identity check; supervised reconciliation is required.

A lease is non-expiring. A DB timeout or process disappearance alone cannot establish that a sender stopped. Acquisition requires a free owner record. Normal shutdown joins the sender and releases its exact token and fence. Guarded stale recovery checks the original local lock identity, the observed fence and a stale heartbeat, then writes a recovery receipt. Disconnect and explicit lock release first ask the supervisor to retire an idle sender. Active work prevents retirement. Pending login challenges retain their separate cancellation path.

## Encrypted Grammers backend

`src/domains/telegram/services/session.rs` implements the version-matched Session trait. PostgreSQL stores the complete bounded session snapshot (home DC, DC options and permanent auth keys, peer access information and update state). Uses Laravel crypt::encrypt/decrypt with the application's configured encryption key/cipher and previous-key support. Authenticated encrypted envelope includes schema version, user ID and session ID to reject ciphertext substitution. Keys are not included in public SessionInfo and never stored in plaintext columns or CLI arguments.

Reads use the in-memory snapshot; asynchronous mutations serialize through a Tokio mutex, persist the next encrypted snapshot with the fenced registry write, then publish the new in-memory snapshot. If the save is ambiguous, fails or is cancelled after starting persistence, the adapter fails closed rather than continuing with stale auth material. Snapshot limits: 64 DC options, 16,384 peers, 16,384 update channels and 8 MiB ciphertext. These are development limits, not benchmark-proven. Rewriting the whole encrypted snapshot for each mutation is deliberately simple but must be profiled; high-volume peers/updates may need separate encrypted tables. Session keys necessarily exist in process memory; this is server-side encryption at rest, not end-to-end encryption or an HSM-backed vault.

The encrypted snapshot must be backed up together with securely stored APP_KEY/current and previous keys. Losing the keys makes snapshots unreadable. Do not copy secrets into test fixtures or source control. The storage adapter is intentionally not a MadelineProto session importer. All production runtime callers must start after an outer transaction commits; captured Laravel context is used by library callbacks, and no DB transaction should enclose network activity.

## Internal runtime

`src/domains/telegram/services/runtime.rs` starts a single lazy sender pool and retains ownership for its lifetime. Proxy must be chosen by the trusted caller, or direct connection explicitly allowed. NoRetries disables library-level automatic retry policy. An auth RPC has a 45-second local deadline. Temporary LoginToken and PasswordToken are held only in that runtime, with at most five attempts per challenge; no automatic sign-in after uncertainty. An existing authorized session must be restored explicitly, and get_me must match the stored account identity and kind before registry authorization. A pending session that already authenticated remotely may be restored with the verified actual identity. Unusual library panic/error behavior, challenge expiration, durable rate limiting, and supervised reconnect remain release gates. This runtime is RPC-only; update receiver is dropped and active update consumption is not implemented.

Controlled shutdown sends quit and awaits the sender pool's join before releasing the registry lease. Explicit logout first requires verified identity and a successful remote sign_out, then shutdown and local invalidation. Failure/timeout or abandoned runtime retains ownership, rather than automatically permitting another process to reuse the keys. No actual sign-out was invoked during development.

## Session and transport review

Review dated 2026-12-20 for ROXI-03B, ROXI-03D, ROXI-03E, ROXI-05F and ROXI-09A. Treat identity, transport and in-flight operation state independently. A connectivity problem does not justify clearing an encrypted snapshot.

| Observation | What can go wrong | Recovery and boundary |
| --- | --- | --- |
| Proxy does not connect | A previously allowed direct connection could conceal an unavailable saved route. A disabled primary could also hide valid backups from the scheduler. | Resolve all enabled choices in one owner-scoped query. Only an explicitly unassigned route is eligible for existing direct policy. Follow [saved order](PROXY-MANAGEMENT.md#saved-profiles-and-telegram-fallback) before any Telegram payload. Preserve session identity. |
| Proxy opens but the DC never responds | A TCP success or a successful probe against DC2 does not establish the health of the actual home or media DC. | Check the assigned route and the verified DC separately. After a successful tunnel, surface a Telegram timeout. Changing a proxy cannot confirm whether an RPC ran. |
| Lost response after upload, publication or message send | Repeating an ambiguous request on another route could duplicate a message or invalidate transfer progress. | Preserve the lease, acknowledged offsets and generation. Use the operation's recovery evidence before any retry. A bridge never copies an existing request onto a new stream. |
| Other requests own the connection | Web, sync and transfer workers can contend for one sender. Replacing a sender during a read can leave overlapping owners. | The pool compares ordered endpoints, credentials, attempt limit and direct policy. Existing handles finish first. A busy route change may return a temporary error. Idle replacement joins the old sender before another runtime opens. A stale heartbeat alone cannot release the PostgreSQL lease. |
| Sign-in challenge expires or the web process changes | Phone, QR and password challenge state is process-local. A restart or request routed to another process can lose an in-progress challenge. | Keep the flow on one process. After interruption, use the recovery timer and restart sign-in on the same card. A live owner retains its lock. Retry counts in routing settings do not change login attempts. |
| Flood wait, permission error or identity mismatch | Treating these responses as network failures can send more unwanted requests. | Respect the persisted wait or restriction. Check account and destination permissions. A backup cannot remove a Telegram account restriction. |
| Login redirect or media DC redirect | A pending login can have a retained identity before it has a verified DC. A media redirect need not change the home DC. | Continue an eligible pending login as documented below. Keep authorized home-DC review and the bounded media read redirect separate. Never clear a migration marker to resume a transfer. |
| Stream returns 409 | Pending login, worker contention and missing references require different action. An extra reconnect clears the old snapshot. | Inspect the owner-only sign-in hint. Resume a pending login on the existing card. Check worker ownership for busy sessions. Preserve local document references. |
| Disconnected locally while Telegram was unreachable | The web disconnect operation can finish after a best-effort remote sign-out fails. Local invalidation alone does not confirm remote revocation. | Check active authorizations in the Telegram client if revocation matters. Preserve the distinction between disconnect, explicit logout and a route edit. |

**Live checks still open.** On a dedicated QA account, exercise phone, QR and password challenges across an unavailable primary, cold and warm playback, a media-DC seek and an active transfer. Record first-byte latency, number of pre-dispatch attempts and duplicate acknowledgements. Include a proxy that accepts CONNECT and then stalls. Check that no mutation replays and no approved proxy is bypassed. The local tests use controlled sockets and synthetic identities.

### Interrupted browser sign-in

The five-minute challenge belongs to the web process. Losing that process ends the challenge. The saved connection, proxy assignments, retained account identity and encrypted session checkpoint remain available. A missing challenge by itself never permits a takeover. When the original kernel lock is free and its identity matches a pending lease, the server reports the remaining time to the 90-second heartbeat threshold with `Retry-After` and `X-Roxi-Telegram-Login: interrupted`. Submission of the lost challenge returns 410. An early new attempt returns 409. A live owner stays busy.

After the wait, the next request can reclaim a stale guarded lease only with the matching lock identity and fence. Expired challenges are discarded. The user requests a fresh code or QR link on the same card. The browser never resends a code automatically or persists a password to recover a challenge. Test coverage includes a held lock, process loss, a fresh heartbeat, a stale heartbeat and acquisition after recovery. Resuming the same in-memory challenge after process death remains unsupported.

## Interactive Music and supervised transfers

With `grammers-client`, `telegram:supervise` owns the private socket and the warm session pool. The standard launcher includes this service when Telegram is configured. Use the same Linux host, service UID, private spool mount, application key, database and Telegram configuration for the web, supervisor, scheduler, queue and notification processes. Run the [route activity](PROXY-MANAGEMENT.md#active-proxy-on-a-connection-card) migration before updating the processes together. There is no TCP listener.

1. The web action derives the owner from its authenticated user. The worker receives a typed operation through `.telegram-runtime.sock` in the verified private spool directory. Both ends check peer UID. The socket has mode 0600. Each request uses Laravel authenticated encryption and a fresh per-connection challenge. The worker loads the active actor and rechecks resource ownership and applicable role, account and route constraints. Keys and Telegram document locators stay inside the provider boundary.
2. The first operation for an owner and connection obtains the original file lock and PostgreSQL lease and restores the Telegram identity. Subsequent operations reuse the verified Grammers sender. Admission validates persisted restrictions, the account and the active route. The startup mutex is released before application RPCs. Login, logout, route replacement, incident recovery and operator CLI maintenance require exclusive access.
3. Per connection the pool admits four playback range reads, two browsing operations and one operation each for music sync, scheduled transfer work, managed inbox and notification delivery. At most 32 sessions and 96 socket handlers are admitted. A full class waits up to 40 seconds. While range reads are active, new supervised upload batches use at most two parallel parts. A lower adaptive limit still wins. Upload, publication and cache-fill dispatch retain their existing scheduling and durable claim checks.
4. HEAD and invalid ranges use local metadata after authorization. For GET the first aligned 512 KiB block is resolved before HTTP headers. The remaining chunks use bounded channels and length-checked frames. Closing a browser stream releases its reader after any in-flight RPC. Sync can fetch and commit its audio page during that read. Closing a reader leaves other operations intact. Session-wide provider restrictions such as FloodWait still apply.
5. Idle sessions become eligible for joined shutdown after 20 seconds. On shutdown the supervisor stops admitting clients, cancels browser reads, lets submitted mutations finish and joins the senders. If the listener is absent, overlapping requests can share a process-local sender for the lifetime of their handles. An independent operator process can still cause contention. The shared waiter file remains a fallback for competing local owners. No submitted command is automatically reissued on another sender after an IPC failure.

### Playback after reconnect

Reconnecting an existing Telegram account keeps its local connection ID, bound Telegram identity and indexed documents. It clears the old session and leaves the connection pending until the user signs in with the same Telegram account. The owner can open Sign in on that connection card in Account settings, finish by phone or QR and retry the same track. A new connection does not take over old document references.

During personal sign-in the saved account ID restricts which identity may complete the challenge. A pending connection has no verified home DC. Grammers can follow its phone redirect to a known DC in the range 1–5. The QR flow uses the destination of the login token for identity and password checks. Both flows still require the original account when reconnecting.

If a previous build recorded a DC block during reconnect, choose **Sign in** again on the same card. Only explicit sign-in can consume this marker, with an existing pending personal checkpoint, a retained account ID, a known different target, a current owner lease and no conflicting session or flood restriction. A conditional PostgreSQL write saves the encrypted checkpoint and clears the matching marker together. A failed conditional update leaves the old route intact. Automatic restoration and authorized sessions retain their migration safeguards. Never clear the marker manually to make a transfer proceed.

After a Telegram audio error, the player sends one `HEAD` with `X-Roxi-Playback-Check: 1`. If an authorized connection is held, the check gives the supervisor up to 400 ms to confirm whether it can share the sender. A timeout alone cannot establish contention. Ordinary HEAD requests skip this check. Neither request opens a Telegram session or reads audio.

HTTP 409 uses `X-Roxi-Telegram-State` to identify sign-in, busy, authentication restrictions and DC review. Only a sign-in response includes the owner's local connection ID in `X-Roxi-Telegram-Sign-In`. Pending connections open the sign-in dialog. This includes a pending personal reconnect with a retained identity, encrypted checkpoint and eligible login redirect. Playback leaves that marker intact. A disconnected account requires Reconnect first. Foreign documents and missing files return 404 without an identifier.

A GET can retry once after 150 ms if admission reports a busy session within 750 ms and no response bytes have been sent. A long wait, a provider restriction or an interrupted stream does not trigger that retry. The ownership and provider checks for each chunk now use two queries in place of seven. Closing a range finishes the database checks before cancelling the remote read, protecting other users of the same sender.

### Music sync progress and connection failures

The authenticated `POST /media/chats/{id}/sync-live` accepts either a `limit` from 1 to 2,147,483,647 (default 50) or `all_history: true`. Supplying both returns 422. The count covers the newest Telegram Music search results per source, including tracks already in the library. It does not count unrelated text or request N additional tracks. The optional `full_resync` flag ignores the saved boundary on that run. The picker uses normal incremental mode.

The first all-history sync walks back to the oldest accessible music result. Each Music page requests at most 99 tracks and one lookahead result, keeping the request within the Grammers 100-result window. A partial latest-N run leaves any older gap open. The legacy newest message ID alone never implies complete coverage. PostgreSQL keeps the previous finished boundary, the exclusive offset for the next older page and the peak of the current scan. A source or checkpoint change invalidates a stale writer. Each page indexes documents idempotently, then saves tracks and the checkpoint in one owner-locked transaction. An interrupted all-history scan resumes on the next all-history request and then rechecks the head for posts added during the interruption. Later scans stop at the last completed boundary. Switching the linked session clears the history checkpoint.

The Music panel opts into newline-delimited JSON with `progress: true` on the existing authenticated live sync POST. The default remains a single JSON response. The web process emits `preparing`, then relays `connecting`, `fetching`, `indexing` with the number of scanned messages and `saving` with the candidate track count. A `page_saved` frame carries cumulative pages, scanned messages and inserted tracks for the current request plus the source's total library count. Only the final `complete` frame confirms the entire request. A terminal `error` carries a status and a public message. The HTTP status alone cannot indicate success after streaming begins. While the private broker handles a progress request it sends bounded provisional frames before its regular final reply.

The shared sender allows 20 seconds per initial identity RPC. A timed-out initial connection can return from the Grammers 0.12 runner before the first DC write. Once a DC write starts, shutdown must let the runner finish its writes and join the senders. Both paths require a successful join and the existing evidence and fencing checks before releasing ownership. A failed restore may recheck the assigned tunnel to the session's home address for up to five seconds. There is no direct fallback.

A failed proxy route, a timed-out Telegram response, a busy owner and a stale worker with a held lock have separate messages. The browser waits up to 75 seconds for discovery or 90 seconds without a sync progress frame. Each broker frame resets its own read timeout. Stopping manually prevents the next source from starting. The server checks for a disconnected progress listener between pages and allows an in-flight page to finish. Only an explicit busy response before a saved page gets one automatic retry.

### Local validation and rollout

The local regression test holds a transfer handle, serves the first 512 KiB of a synthetic track, blocks its last 88 KiB, then runs a separate application process that submits Music sync. It requires an inserted track and an advanced cursor before the last block can complete. It also checks another owner, route mismatch, lease continuity and FloodWait. The PostgreSQL lease, file lock, Unix socket and Grammers runner are real. Login and audio responses are simulated.

Live verification remains open. On a dedicated QA account measure cold and warm discovery, time to first audio byte, seek latency, 409 and 429 rates, and transfer progress together. Check worker restart, proxy change, archived folders and a sync gap larger than the newest audio page. Synthetic archive tests cover limits, restart, a repeated page and gaps larger than a page. Live archive completeness and durable pagination of the separate dialog picker remain unverified.

## Local operator CLI (feature enabled)

These are local operator/admin-only console commands, not public user endpoints. First create an application user via the app's normal auth workflow. Then use an explicitly dedicated Telegram QA account:

```bash
cargo run --features grammers-client -- telegram:session-create <app-user-id>
cargo run --features grammers-client -- telegram:session-create <app-user-id> --bot
cargo run --features grammers-client -- telegram:session-status <app-user-id> <session-id>
cargo run --features grammers-client -- telegram:route-check <app-user-id> <session-id>
cargo run --features grammers-client -- telegram:session-auth <app-user-id> <session-id> <telegram-api-id>
```

The status command reads the local registry. The route check uses the assigned proxy and Grammers' bootstrap address for the verified home DC. It checks a tunnel and an unauthenticated MTProto response without opening the account session, modifying scheduled DC2 probe history or printing proxy details. A passing check does not establish authenticated RPC availability.

The auth command requires a real terminal and explicit confirmation, prompts for a SOCKS5 URL (hidden input), and prompts for API hash, phone/code/2FA or bot token only when needed. The nonsecret numeric API ID is supplied as an argument. Use --direct only when intentionally permitting direct connectivity. Do not pass credentials in command-line arguments, logs, or chat. The command restores an already-authorized session without requesting new credentials, then shuts down the sender. If an existing authorized row is no longer authorized remotely, this candidate does not automatically replace its account. Stop and review.

Explicit local logout (not executed in tests):

```bash
cargo run --features grammers-client -- telegram:session-logout <app-user-id> <session-id> <telegram-api-id>
```

It requires a real terminal, a confirmation and a verified restored identity. It logs out that exact Telegram authorization, not all devices. Do not run it on a production or legacy session for QA.

## Validation and release gaps

Local tests use synthetic DC auth key bytes and isolated PostgreSQL copies: owner isolation, exclusive token/fence and no age-based takeover, invalidation, uniqueness/check constraints, encrypted DC/peer/update restoration, corrupted or substituted ciphertext rejection, lazy sender startup/shutdown without any network RPC. Five dedicated feature-enabled PostgreSQL integration tests passed. Full feature-enabled suite: 72 tests passed; default suite: 67 tests passed. Both strict all-target Clippy runs, rustfmt and git diff checks passed. The ninth migration is applied to roxi_storage (batch 7). CLI help for telegram:session-auth was verified without invoking authentication. No real Telegram account, OTP, password, bot token or API hash was used; no session from the sibling PHP project was copied. The full authentication flows are compile-checked, not live-tested.

Remaining: real personal/bot auth and restore/logout QA, QR flow, durable challenge throttling and supervised crash recovery, shared/invite connections, connection quotas, authorized transfer-to-session/destination binding, safe secondary DC selection, automatic queue dispatch, live upload/verification and independent security/performance review. Do not connect this runtime to public endpoints or automatically start transfer forwarding before these boundaries are implemented and tested.


## Provider integration update

The ROXI-04C forward migration adds verified_home_dc, recorded after successful identity restoration/login. A transfer binds to that exact owner, account, session and DC. Existing authorized rows require restoration to populate it. See TELEGRAM-PROVIDER.md for the new account-specific forwarding command and remaining live gates.

## Session & runtime privacy verification checklist (`ROXI-TRUST.10`)

Local implementation controls (added with `ROXI-TRUST` Package B, zero schema migrations):

- [x] **Recognizable session name in Telegram:** `Runtime::connection_params` (`src/domains/telegram/services/runtime.rs`) sets `ConnectionParams::device_model = "RoxiFile Web"` (`TELEGRAM_CLIENT_DEVICE_MODEL` in `src/domains/telegram/services/privacy.rs`) and `app_version = env!("CARGO_PKG_VERSION")` so users can identify and terminate the session independently under *Telegram → Settings → Devices*.
- [x] **Zero 2FA password persistence & transient secret wiping:** OTP codes, 2FA passwords, and bot tokens passed through `browser_auth.rs` are wrapped in `privacy::RedactedSecret` (redacted `Debug`/`Display`, backing bytes wiped on `Drop` via safe `fill(0)` + `compiler_fence`). Only temporary `PasswordToken` / `LoginToken` challenges exist in memory; passwords are never written to PostgreSQL or logs.
- [x] **Strict log & debug redaction:** `privacy::redact_log_text` strips control characters and redacts `tg://login?token=...`, proxy URL credentials (`socks5://`, `socks5h://`, `http://`, `https://`), `rxtg_*` / `rxtg_auth_*` tokens, bot tokens (`<digits>:<secret>`), sensitive key-value pairs (`password`, `passwd`, `pass`, `code`, `otp`, `api_hash`, `bot_token`, `token`, `owner_token`, `session_id`, `encrypted_snapshot`, `cookie`, `authorization`, `secret`), and long `eyJ...` ciphertext blobs. `SessionLease` implements a manual `Debug` redacting `owner_token` as `"[REDACTED]"`. Telegram runtime/auth/event/session-manager warning logs pass error strings through `redact_log_text`.
- [x] **Honest remote vs. local disconnect semantics & true snapshot erasure:** `disconnect_connection_with_remote_logout` (`src/domains/telegram/actions/connections.rs`) returns `DisconnectTelegramConnectionResult` distinguishing `confirmed` (`user_disconnected_remote_signed_out`), `unconfirmed` (`user_disconnected_local_only`), and `not_applicable` (`user_disconnected`). In all cases, `telegram_sessions` atomically clears `encrypted_snapshot`, `verified_home_dc`, `authentication_required_at`, `dc_migration_required_at`, `migration_target_dc`, and lease fields, sets `state='invalidated'`, increments `fence`, revokes active invites/grants, and blocks future `registry::acquire` calls until explicit reconnect and re-authentication.
- [x] **Automated verification coverage:** `domains::telegram::services::privacy::tests::*`, `domains::telegram::services::runtime::tests::connection_params_sets_recognizable_device_model_and_preserves_proxy` (`--features grammers-client`), `tests/trust_and_privacy.rs::telegram_disconnect_distinguishes_remote_signed_out_vs_local_only_and_erases_snapshot`, and `tests/frontend/trust-privacy.test.ts`.
- [ ] **Open live verification gate:** Confirm `"RoxiFile Web"` display and actual remote revocation behavior under *Telegram → Settings → Devices* on a dedicated QA Telegram account (`ROXI-03H`, `ROXI-27A`).
