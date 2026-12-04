# Telegram integration and persistent sessions (ROXI-03A–03D)

Status: initial internal authentication runtime, owner-scoped encrypted PostgreSQL session backend and local operator commands. Local tests do not establish live Telegram compatibility or production readiness.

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

A lease is non-expiring. A DB timeout or process disappearance is not proof that a network sender has stopped. Acquisition succeeds only when no owner is recorded; release/invalidation requires the exact token and fence. An abandoned runtime intentionally leaves the reservation in place. There is no automatic takeover or public unlock endpoint. Manual recovery must first prove old sender termination; a production recovery procedure and real multi-process tests remain open. No runtime is started as part of an HTTP request.

## Encrypted Grammers backend

src/support/telegram/session.rs implements the version-matched Session trait. PostgreSQL stores the complete bounded session snapshot (home DC, DC options and permanent auth keys, peer access information and update state). Uses Laravel crypt::encrypt/decrypt with the application's configured encryption key/cipher and previous-key support. Authenticated encrypted envelope includes schema version, user ID and session ID to reject ciphertext substitution. Keys are not included in public SessionInfo and never stored in plaintext columns or CLI arguments.

Reads use the in-memory snapshot; asynchronous mutations serialize through a Tokio mutex, persist the next encrypted snapshot with the fenced registry write, then publish the new in-memory snapshot. If the save is ambiguous, fails or is cancelled after starting persistence, the adapter fails closed rather than continuing with stale auth material. Snapshot limits: 64 DC options, 16,384 peers, 16,384 update channels and 8 MiB ciphertext. These are development limits, not benchmark-proven. Rewriting the whole encrypted snapshot for each mutation is deliberately simple but must be profiled; high-volume peers/updates may need separate encrypted tables. Session keys necessarily exist in process memory; this is server-side encryption at rest, not end-to-end encryption or an HSM-backed vault.

The encrypted snapshot must be backed up together with securely stored APP_KEY/current and previous keys. Losing the keys makes snapshots unreadable. Do not copy secrets into test fixtures or source control. The storage adapter is intentionally not a MadelineProto session importer. All production runtime callers must start after an outer transaction commits; captured Laravel context is used by library callbacks, and no DB transaction should enclose network activity.

## Internal runtime

src/support/telegram/runtime.rs starts a single lazy sender pool and retains ownership for its lifetime. Proxy must be chosen by the trusted caller, or direct connection explicitly allowed. NoRetries disables library-level automatic retry policy. An auth RPC has a 45-second local deadline. Temporary LoginToken and PasswordToken are held only in that runtime, with at most five attempts per challenge; no automatic sign-in after uncertainty. An existing authorized session must be restored explicitly, and get_me must match the stored account identity and kind before registry authorization. A pending session that already authenticated remotely may be restored with the verified actual identity. Unusual library panic/error behavior, challenge expiration, durable rate limiting, and supervised reconnect remain release gates. This runtime is RPC-only; update receiver is dropped and active update consumption is not implemented.

Controlled shutdown sends quit and awaits the sender pool's join before releasing the registry lease. Explicit logout first requires verified identity and a successful remote sign_out, then shutdown and local invalidation. Failure/timeout or abandoned runtime retains ownership, rather than automatically permitting another process to reuse the keys. No actual sign-out was invoked during development.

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
