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

## Interactive Music and supervised transfers

With `grammers-client`, `telegram:supervise` owns the private socket and the warm session pool. The standard launcher includes this service when Telegram is configured. Use the same Linux host, service UID, private spool mount, application key, database and Telegram configuration for the web, supervisor, scheduler, queue and notification processes. Restart them together when upgrading this protocol. There is no TCP listener or new database migration.

1. The web action derives the owner from its authenticated user. The worker receives a typed operation through `.telegram-runtime.sock` in the verified private spool directory. Both ends check peer UID. The socket has mode 0600. Each request uses Laravel authenticated encryption and a fresh per-connection challenge. The worker loads the active actor and rechecks resource ownership and applicable role, account and route constraints. Keys and Telegram document locators stay inside the provider boundary.
2. The first operation for an owner and connection obtains the original file lock and PostgreSQL lease and restores the Telegram identity. Subsequent operations reuse the verified Grammers sender. Admission validates persisted restrictions, the account and the active route. The startup mutex is released before application RPCs. Login, logout, route replacement, incident recovery and operator CLI maintenance require exclusive access.
3. Per connection the pool admits four playback range reads, two browsing operations and one operation each for music sync, scheduled transfer work, managed inbox and notification delivery. At most 32 sessions and 96 socket handlers are admitted. A full class waits up to 40 seconds. While range reads are active, new supervised upload batches use at most two parallel parts. A lower adaptive limit still wins. Upload, publication and cache-fill dispatch retain their existing scheduling and durable claim checks.
4. HEAD and invalid ranges use local metadata after authorization. For GET the first aligned 512 KiB block is resolved before HTTP headers. The remaining chunks use bounded channels and length-checked frames. Closing a browser stream releases its reader after any in-flight RPC. Sync can fetch and commit its audio page during that read. Closing a reader leaves other operations intact. Session-wide provider restrictions such as FloodWait still apply.
5. Idle sessions become eligible for joined shutdown after 20 seconds. On shutdown the supervisor stops admitting clients, cancels browser reads, lets submitted mutations finish and joins the senders. If the listener is absent, overlapping requests can share a process-local sender for the lifetime of their handles. An independent operator process can still cause contention. The shared waiter file remains a fallback for competing local owners. No submitted command is automatically reissued on another sender after an IPC failure.

### Local validation and rollout

The local regression test holds a transfer handle, serves the first 512 KiB of a synthetic track, blocks its last 88 KiB, then runs a separate application process that submits Music sync. It requires an inserted track and an advanced cursor before the last block can complete. It also checks another owner, route mismatch, lease continuity and FloodWait. The PostgreSQL lease, file lock, Unix socket and Grammers runner are real. Login and audio responses are simulated.

Live verification remains open. On a dedicated QA account measure cold and warm discovery, time to first audio byte, seek latency, 409 and 429 rates, and transfer progress together. Check worker restart, proxy change, archived folders and a sync gap larger than the newest audio page. The page-local channel cache and latest-page sync do not provide durable dialog pagination or full history recovery.

## Local operator CLI (feature enabled)

These are local operator/admin-only console commands, not public user endpoints. First create an application user via the app's normal auth workflow. Then use an explicitly dedicated Telegram QA account:

```bash
cargo run --features grammers-client -- telegram:session-create <app-user-id>
cargo run --features grammers-client -- telegram:session-create <app-user-id> --bot
cargo run --features grammers-client -- telegram:session-status <app-user-id> <session-id>
cargo run --features grammers-client -- telegram:session-auth <app-user-id> <session-id> <telegram-api-id>
```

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
