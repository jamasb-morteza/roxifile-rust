# RoxiFile Rust — Implementation roadmap

> Planning baseline: 2026-12-03. Target: full behavioral parity with the original RoxiFile plus an idiomatic Laravel Rust architecture. No implementation or release validation is implied by this document.

## Current delivery order

Owner decision, 2026-12-20. This order supersedes earlier scheduling notes. Existing task IDs, evidence and release checks stay in place.

1. **Telegram and Mesh together.** Focus on personal and managed Telegram accounts, session recovery, proxy fallback and media streaming (`ROXI-03`, `ROXI-MTG`, `ROXI-09A`), alongside Mesh pairing, device access, reconnects and resumable transfers (`ROXI-21B`). Include the shared transfer engine, permissions, UI and performance work these paths need.
2. **All remaining non-S3 features.** Complete the rest of the planned product across Files, Music, Gallery, sharing, workspaces, Vault, offline access, integrations and administration. Continue security, recovery and performance checks throughout.
3. **S3 last.** Only after all other planned features are complete, resume S3-compatible storage, including R2 and MinIO, S3-specific transfers, replicas, recovery and live endpoint validation (`ROXI-04D.03–.04` and the S3 portions of `ROXI-04A` and `ROXI-21A`). No S3 endpoint or credentials are needed for Telegram or Mesh acceptance.
4. **Post-S3 — Trust, Privacy, Telegram Transparency & Consent Center (`ROXI-TRUST`).** Owner decision, 2026-12-21. After S3 work concludes, deliver the verifiable trust UX, Telegram connection transparency, opt-in Consent Center, pseudonymized music-taste sharing, ethical badges/rewards, and scoped AI/MCP access controls specified in [docs/TRUST-AND-PRIVACY.md](TRUST-AND-PRIVACY.md). Do not pull these items ahead of Telegram/Mesh, remaining non-S3 features, or S3 unless the owner explicitly re-prioritizes them.
5. **Final Stage — Standalone Local-First Mobile App, Hybrid Cloud & Monetization (`ROXI-MOBILE`).** Owner decision, 2026-12-22. After S3 and `ROXI-TRUST` conclude, deliver the standalone local-first mobile app (direct on-device Telegram drives, local SQLite catalog, native Music/Gallery/Vault, and unified Mesh P2P with zero RoxiFile Web requirement), optional server connection for sharing/workspaces/social playlists/sync, 3-layer privacy-preserving music recommendations, and the BYOS-compliant monetization layer specified in [docs/MOBILE-AND-PRODUCT.md](MOBILE-AND-PRODUCT.md). Do not pull these items ahead of Telegram/Mesh, remaining non-S3 features, S3, or `ROXI-TRUST` unless the owner explicitly re-prioritizes them.

**First joint acceptance scenario** (`ROXI-05D.12`, `ROXI-08`, `ROXI-21B.12–.14`). Exercise Telegram to Mesh and Mesh to Telegram with an interrupted transfer and a restart. Require a destination receipt and matching file size and SHA-256 on independent readback before reporting completion. Preserve the source on failure. Also verify Telegram account-to-account transfers and device-to-device transfers independently.

**Deferred risk.** Avoid S3-to-Telegram Move. The [import path](../src/domains/storage/actions/cross_provider.rs) can request source deletion without proving that Telegram stored the bytes. Correct and verify this path in the final stage. This scheduling decision leaves the existing operation available.

## 2026-12-21 — Offline Mode product/business audit & 3-package delivery plan (ROXI-13, ROXI-20C)

**Audit findings.** An inventory of `resources/js/lib/`, `public/sw.js`, `StorageSettings.tsx`, and `OfflinePins.tsx` identified a wiring gap between completed unit-tested engines and production user flows:
- `public/sw.js` and `resources/js/lib/pwa-shell.ts` were never registered in `resources/js/app.tsx`, and `sw.js` lacked an offline HTML shell fallback (reloading offline showed the browser error page).
- `StorageSettings.tsx` persisted `preferredDriver` and `logoutRetention` in `roxifile.offline-prefs.browser.v1`, but neither `OfflinePins.tsx` nor logout read that key (`handleLogoutOfflineStorage` was never called).
- `offline-storage-arch.ts` (`createIndexedDbDriver`, `createLocalFilesystemDriver`, `MixedOfflineDriverRouter`, `OfflineCatalogStore`, `reconcileOfflineCatalog`, `cleanupOrphanedFiles`, `migrateVerifiedCopy`, AES-GCM `ROXIR002` manifests), `OfflineMusicStore` (`media-player-engine.ts`), and `tus-offline-recovery.ts` were exercised only in unit tests, leaving no `/offline` library manager, direct offline preview, or offline music UI.
- `OfflinePins.tsx` required a confusing 2-step manual flow (`Prepare server download` then `Pin offline`), `window.confirm` prompts on every pin/unpin, technical jargon (`OPFS`, `Web Locks`, `MiB`), and download-only export without in-app preview.

**Business model & UX direction.**
- **Unit economics & retention:** Local offline copies eliminate repeat server/proxy/MTProto downloads for frequently opened files and favorite songs, cutting bandwidth costs and `FloodWait` pressure while turning RoxiFile into a daily habit (offline playlists/documents during commutes or outages).
- **Natural Free vs. Pro tiering:** Free covers manual single-file / single-track offline up to a base device budget (`256 MiB`) plus installable PWA shell; Pro adds one-click batch folder/playlist sync, automatic offline mixes/favorites, larger budgets / native Local Folder storage (`showDirectoryPicker`), and encrypted local offline copies.
- **Non-technical UX rules:** Single-click save (`ذخیره برای آفلاین` / auto-preparing server download behind the scenes), everyday `MB` wording instead of `OPFS`/`Web Locks`/`MiB`, one-time personal-vs-shared device trust ChoiceCards instead of repeated `window.confirm` popups, direct offline preview before browser export, calm slim offline banner, and advanced driver/capability badges tucked under a collapsible disclosure.

**Prioritized 3-package roadmap:**
1. **Package 1 (P1 — committed `c224255`, pushed & deployed to `Roxi` 2026-12-21; `ROXI-13A`, `ROXI-13B.01/.02/.04–.08`, `ROXI-13C`, `ROXI-20C`):** Real PWA SW registration (waiting-state update flow emitting the user refresh toast) + zero-PII static `/offline-shell` fallback with transitive `modulepreload` chunks, unified `roxifile.offline-prefs.browser.v1` + OPFS/IndexedDB driver fallback (`activateOfflineOwnerUnified`, key-only IndexedDB listing) + `OfflineCatalogStore` sync + awaited `Clear on sign-out` on logout (`AppShell.tsx`, verify-mode `AccountForm.tsx`), single-click `503` auto-prepare `OfflinePins`, dedicated `/offline` manager with direct verified offline preview (`image`/`pdf`/`audio`/`video`/`text`) and `Check health` reconciliation, calm offline status banner & SW update toast, row offline indicator badges on `Files`, and simplified `StorageSettings`. **Local evidence:** `check-domain-layout.sh`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `http::handlers::offline` (**1/1**), `tests/welcome.rs` (**4/4**), `vp check` (`234` formatted / `216` checked, 0 errors/warnings), both `tsc` checks, `npm run test:frontend` (**152/152**), `npm run build` (`2.76s`), and all three Chromium suites sequentially. **Preview deploy (`Roxi`):** all 6 `supervisord` services `RUNNING` as `ubuntu`, `/api/ready` `200`, `/login` `200`, `/offline` `401`/`302`, `/offline-shell` `200` (with `modulepreload`, no `csrf-token`), `/sw.js` `200` (`roxifile-static-v2`), CSS `200`.
2. **Package 2 (P1 — committed `0848aa1`, pushed & deployed to `Roxi` 2026-12-21; `ROXI-13B.03`, `ROXI-16G`):** Isolated Offline Music (`resources/js/lib/offline-music.ts` on `roxifile-offline-music-v1`, extended `OfflineMusicStore` metadata & `mergePlaylistIds`, `503` storage auto-prepare, sequential playlist downloads, `clearOfflineSessionOnLogout` music erasure, transparent `blob:` playback & `[data-playing-offline]` badge in `useMusicPlayer.ts`/`MusicPlayerBar.tsx`, `/music?view=offline` & `Save playlist offline` in `Music/Index.tsx` & `TrackCollection.tsx`) and Offline Gallery (additive `current_version` + `sha256` on `GalleryItemSummary`, `offline_owner` Inertia prop on `/music` and `/gallery`, `/gallery?view=offline`, save/remove offline badges & controls, verified `blob:` thumbnails and fullscreen viewer in `Gallery/Index.tsx`), plus `AppShell.tsx` & `CommandPalette.tsx` links. **Local evidence:** `check-domain-layout.sh`, `cargo fmt --all -- --check`, strict Clippy default & `--features grammers-client`, `media_gallery` (**2/2**), `media_library` (**3/3**), `media_playlists` (**3/3**), `vp check` (`236` formatted / `218` checked, 0 errors/warnings), both `tsc` checks, `npm run test:frontend` (**156/156**), `npm run build` (`2.74s`), and all three Chromium suites sequentially. **Preview deploy (`Roxi`):** rebuilt binary with `--features grammers-client` (SHA-256 `a47312f21a20f40f8da07e82f6df84dd27c675fced6b487af4064ae6d5d004db`), all 6 `supervisord` services `RUNNING` as `ubuntu`, `herdr`/`desktop-commander` untouched, `/api/ready` `200`, `/login` `200`, `/music` & `/gallery` `401`/`302`, `/offline-shell` `200` (`CSRF_COUNT=0`), `/sw.js` `200`, CSS `app-BIXlIxdA.css` `200`.
3. **Package 3 (P1 — committed `46c8b05`, pushed & deployed to `Roxi` 2026-12-21; `ROXI-13A.03/.05/.06/.08`, `ROXI-13B.09`, `ROXI-13C.05/.06`, `ROXI-13D`, `ROXI-13E`, `ROXI-13-GATE`):** Configurable `budgetBytes` tiers (`256 MB`–`2 GB`) across OPFS/IndexedDB/Local Folder/Music, native Local Folder handle store (`resources/js/lib/offline-local-folder.ts`, `roxifile-offline-handles-v1`), driver usage summary & verified copy migration (`migrateOfflineFilesDriver` / `Move saved copies` in `StorageSettings.tsx`), selective folder offline sync (`syncFolderForOffline` + `Save folder offline` + cancelable progress card in `Files/Index.tsx`), version update UX (`OfflinePins.tsx`), and OPFS TUS upload staging/recovery (`resources/js/lib/transfer-staging.ts` wired into `TransferManager.tsx` with `F5` `reselect` hydration fix and paused-upload preservation). **Local evidence:** `check-domain-layout.sh`, `cargo fmt`, both strict Clippy modes, `vp check` (`240`/`222`, 0 errors/warnings), both `tsc` checks, `npm run test:frontend` (**162/162**), `npm run build` (`2.97s`), all 4 Chromium suites sequentially (`offline-restart-browser.mjs`, `transfer-manager-browser.mjs`, `file-manager-browser.mjs`, `music-browser.mjs`), and real headless **Firefox 162.0.1** WebDriver BiDi smoke check on `/account?section=advanced`. **Release: Not ready** (physical OS directory-picker click QA, full interactive Firefox offline suite, `ROXI-13E.05`, and live QA remain open).

## 2026-12-21 — Stage 1 Playlists (`ROXI-16E`/`ROXI-16F`) & Stage 2 `Roxi` Telegram/Mesh live QA

- **Stage 1 deployed (`ac47365`, `7a52f67`):** Retired PHP legacy migration docs removed (`ac47365`), and full pro/collaborative playlists CRUD + Music UI (`ROXI-16E` 9/9, `ROXI-16F` 9/9, `ROXI-16G` synced with Packages 2–3) built, verified (`media_library` 3/3, `media_playlists` 4/4, `vp check` 244/226, `test:frontend` 166/166, all 4 Chromium suites), pushed, and deployed to `Roxi` (`f8f8b7a74d875ecd40b3df0d1675437c1422c4159b6a7aa3721a4d4ee7698daa`). All live HTTPS smoke checks passed (`/api/ready` `200`, `/login` `200`, `/music` `401`/`302`, `/media/playlists/discover` `200`, `/offline-shell` `200` `CSRF_COUNT=0`, `/sw.js` `200`, `app-D1t09icI.css` & `app-yNGzDjjN.js` `200`).
- **Stage 2 read-only live QA on `Roxi`:** All migrations through `2026_12_20_100000_pin_telegram_mesh_transfers` status `ran`; all 6 `supervisord` services `RUNNING` (`roxifile-*` as `ubuntu` `uid=1000`); `queue:failed` and `workflow:list` empty; `valkey-tls-proxy`, `web`, `worker`, `scheduler` clean since `08:02Z` (initial provisioning `CaUsedAsEndEntity` / `view app` errors did not recur); `/storage-network` auth gate `401`/`302` (`nosniff`, `SAMEORIGIN`). `spool:audit-orphans` reported `SpoolError::Quota` at `retirement.rs:164` because `upload_spool_budget` is not yet initialized prior to the first spool upload (`/var/lib/roxifile/spool` uses `12K` with `99G` free). Fixed locally on 2026-12-27 (`retirement.rs`, `src/console/spool.rs`, `tests/persistent_spool.rs`): `audit_orphans` now calls `check_root()`, permits a strictly read-only scan with `budget_initialized = false` only when `upload_spool_budget` is absent and zero spool-backed `upload_transfers`/`download_cache`/`source_repairs` rows exist, and still fails closed on wrong roots or missing anchor rows once spool state exists (verified: `check-domain-layout.sh`, `cargo fmt --all -- --check`, strict `clippy` default & `--features grammers-client`, `persistent_spool` `18/18`, `--lib domains::transfers::services::engine::durable::spool` `14 passed / 1 ignored`; not yet committed/deployed to `Roxi`). `roxifile-mesh-agent` is not installed on `Roxi`; `psql` is not installed on `Roxi`.
- **Stage 2 P0 fix — cross-DC Telegram media streaming (`src/domains/telegram/services/runtime.rs`):** Logs at `13:06:16–13:06:29Z` showed `6x 409` on `/telegram/documents/{id}/stream` and `cache_peer fail Unavailable`, with `Session 1` permanently transitioned to `Invalidated` while `Session 2` remained `Authorized`. Root cause: `read_verified_document_chunk` invoked `upload::GetFile` on secondary media DCs (`dc_id != home_dc` or after `FILE_MIGRATE_X`) without exporting/importing authorization, passing the secondary DC's `401 AUTH_KEY_UNREGISTERED` into `restore_failure` -> `record_invalid_session`. Fixed with bounded `ExportAuthorization`/`ImportAuthorization` (`authorize_secondary_media_dc`) and `secondary_dc_discovery_result` / `map_secondary_dc_invocation_error` so secondary DC auth errors never wipe the home-DC session (only `FloodWait` propagates to the home session). **Validation:** `check-domain-layout.sh`, `cargo fmt --all -- --check`, strict `clippy` (default & `--features grammers-client`), `secondary_dc_auth_errors_never_invalidate_home_session` (**1/1**), `telegram_discovery` (**11/11**).
- **Release:** Not ready (reconnect `Session 1` in `/account` or test cross-DC playback on `Session 2`, and install/pair `roxifile-mesh-agent` for the joint Telegram ↔ Mesh interrupted restart acceptance test on `Roxi`).

## 2026-12-20 — Telegram and Mesh transfer review

**Local implementation on `d20da98`, uncommitted.** [Copy and recovery contract](TRANSFER-ENGINE.md#telegram-and-linux-mesh-copies) and [action inventory](ACTION-INVENTORY.md#telegram-and-mesh-transfer-engine--2026-12-20) cover ROXI-04A.07, ROXI-05D.09–.12, ROXI-08 and ROXI-21B.12–.14. A red regression first reproduced premature completion on Telegram account migration. The new bridge requires a verified Telegram destination or a Linux agent receipt after final readback. Both Mesh directions are copy-only. The existing direct peer path is separate.

- [x] Exercise multi-part delivery, interruption and replay locally. Cover changed content, early and lost receipts, restricted paths, revoked permissions, duplicate requests and cancellation boundaries.
- [x] Reproduce and fix chunk throttling and recovery after the retry budget runs out. [Local stress and restart evidence](TRANSFER-ENGINE.md#load-and-recovery-checks-on-2026-12-20) covers the Linux agent and application together, 13 crash and capacity scenarios, concurrent playback, 200 MiB over LAN and a 16 MiB relay restart. Telegram was simulated. These changes remain uncommitted on `d20da98`.
- [ ] Verify dedicated live Telegram accounts, a physical Linux device, worker and host restart, concurrent bandwidth limits and cancellation cleanup together. The new migration ran only in isolated tests. Historical requests without reliable destination evidence need inspection before retry.

**Validation on 2026-12-20.** The first full application run with `grammers-client` and isolated PostgreSQL had 632 passes, 39 ignored tests and two failures. The paused connection quota test exposed a zero charge for a 2,048-byte reservation. The crash fixture lost its own executable to an overlapping rebuild. The final scoped run passed 100 tests across nine targets with two ignored, including the corrected quota case. A separate simulator run passed the crash and cross-owner boundary tests without a concurrent rebuild. These reruns overlap the full run. The full suite was not repeated after the final edits.

The Mesh packages passed 37 tests. The frontend passed 134 tests, formatting and lint checks, type checking, build and the Chromium suite including 92 layout combinations and 19 Persian reviews. Strict Clippy passed for the application with `grammers-client` and the Linux agent and core. Rust formatting and the domain layout check passed. [Test targets and remaining gaps](TRANSFER-ENGINE.md#local-validation-on-2026-12-20).

## 2026-12-20 — Active proxy, sign-in recovery and Music playback (ROXI-03B, ROXI-03D, ROXI-03E, ROXI-05F.08, ROXI-09A, ROXI-UX-04)

**Implementation.** Local changes on `d20da98` show [active proxy names](PROXY-MANAGEMENT.md#active-proxy-on-a-connection-card) on the account cards. The bridge tracks the lifetime of successful tunnels and the sender includes their profile IDs in its fenced heartbeat. The visible tab reads all cards with one owner-scoped query. The bridge reuses parsed routes, bounds concurrent handshakes and avoids a second diagnostic dial after a failed negotiation. The database checks before a media read take two queries instead of seven. Cancelling a read no longer interrupts those checks.

**Recovery.** [Interrupted login](TELEGRAM-SESSIONS.md#interrupted-browser-sign-in) preserves the saved connection and reports the safe retry wait after a web process disappears. [Music playback](TELEGRAM-SESSIONS.md#playback-after-reconnect) now distinguishes pending login, exclusive use, provider authentication restrictions, DC review and missing documents. A pending personal reconnect with a retained identity and eligible DC redirect links to the original dialog. Only explicit sign-in can resume the redirect.

**Local validation.** Migration `2026_12_20_090000_add_route_activity_to_telegram_sessions_table` ran as the only pending migration on the Rust development database in batch 41. Isolated PostgreSQL and private socket tests cover owner scoping, stale observations, login lock recovery, DC redirects, a single retry after fast contention and cancellation of a shared stream. The shared sender test passed 13 consecutive runs. The library and selected integrations passed with Grammers (271 passed, four ignored) and default features (186 passed, one ignored). Six selected proxy simulator tests passed with two ignored. Strict Grammers all-target Clippy, Rust formatting, domain layout and diff checks passed.

The frontend passed type checking, formatting, lint, 130 tests and a production build. The Chromium fixture exercised active and idle routes, Persian mobile layout, interrupted login without code resend and the player error states, including 92 UX combinations and 19 Persian menu and panel checks.

**Open checks.** A lost process still requires a fresh login challenge. Verify authentication, DC changes, a real proxy switch and playback on a dedicated QA account. First-byte latency and throughput on a live network have not been measured. No commit or deployment.

## 2026-12-20 — Session review and ordered proxy fallback (ROXI-03D, ROXI-03E, ROXI-09A, ROXI-UX-04)

**Implementation.** Local changes on `d20da98` add a [session failure and recovery review](TELEGRAM-SESSIONS.md#session-and-transport-review), an independent [Proxies section](PRODUCT-UX.md#independent-proxies-and-telegram-routes-2026-12-20) and [ordered fallback](PROXY-MANAGEMENT.md#saved-profiles-and-telegram-fallback). Creating or editing an account saves the primary, backups and attempt limit in one owner-checked transaction. Each enabled profile gets up to three connection attempts by default. The configured range is 1–10. The bridge switches only while opening a tunnel. A disabled primary no longer excludes an enabled backup from scheduled work. A configured route that fails to resolve cannot silently fall back to direct networking.

**Local validation.** Migration `2026_12_20_080000_add_telegram_proxy_fallbacks` ran as the sole pending migration on the local Rust development database in batch 40. PostgreSQL suites exercised account and proxy ownership, atomic edits, order, explicit removal, legacy assignment and disabled profiles. Loopback fixtures covered a stalled proxy, three SOCKS5 refusals followed by a working HTTP CONNECT tunnel, all routes unavailable, a delayed healthy handshake, failure after the first payload, the actual Grammers login transport and an explicitly direct-enabled configuration with unavailable or corrupt proxies. The Grammers library and eleven selected integration suites passed 263 tests with four ignored fixtures or opt-in cases. With default features, the library and eight selected integration suites passed 181 tests with one ignored. Strict all-target Clippy with Grammers, Rust formatting and domain layout checks passed. Six proxy simulator tests passed separately with two ignored. TypeScript, formatting, lint, build, 130 frontend tests and the production Chromium fixture passed, including 92 UX combinations and 19 Persian menu and panel checks. The fixture used synthetic accounts and proxy profiles.

**Release checks open.** Test a dedicated Telegram account through real SOCKS5 and HTTP CONNECT routes, including password and QR challenges, media-DC playback, high-latency routes and a transfer during a policy change. Desktop and mobile tests cover layout and interactions. No real authentication or remote probe was attempted. No deployment or commit.

## 2026-12-20 — Music player and Telegram sign-in (ROXI-UX-09, ROXI-16B–E, ROXI-03B and ROXI-05F.08)

**Implementation on `d20da98`.** [Music](PRODUCT-UX.md#music-player-and-library-2026-12-20) combines the live waveform, seek input and separate buffered ranges in a single control. Five styles plus Off share the existing audio graph. Library rows and cards use one track component. Filters, playlist creation and adding tracks open on demand. Playback and the transfer slot remain mounted through navigation.

**Sign-in.** [Pending personal connections](TELEGRAM-SESSIONS.md#playback-after-reconnect) keep their Telegram account ID across reconnect. A valid login redirect can select the home DC before authorization. Explicit sign-in also recovers a previously blocked redirect to the recorded DC. Verified routes, transfer bindings and identity checks remain in force. The new regression failed at the DC change before the fix. Three connection tests now use private spool directories to avoid contacting a development supervisor.

**Local validation.** Serial Rust library tests passed in default and `grammers-client` builds (101 and 160 passed, with one and three subprocess fixtures ignored). In both builds `media_library`, `media_playlists`, `telegram_connections`, `telegram_discovery` and `telegram_sessions` passed (28 and 32 tests). Rust formatting, strict all-target Clippy with Grammers, domain layout, frontend typecheck, lint, build and 129 frontend tests passed. The production Chromium suite passed 88 UX combinations and 19 Persian menu and panel checks. Playback checks included a simulated 409, navigation to the sign-in dialog and retry. The isolated Chromium suite passed 24 design combinations. The Music fixture covered the five styles, reduced motion, seeking by keyboard and two separate loaded ranges totaling 40%. The player measured 49 px at 1280 px and 77 px at 320 and 390 px in the Persian library fixture.

**Release checks open.** Live phone, QR and two-step login, actual Telegram playback after sign-in, lower-power hardware and release approval remain open. No live login, account reset, deployment or migration was performed for this change.

## 2026-12-19 — Telegram and proxy settings (ROXI-UX-04, ROXI-03B, ROXI-03C, ROXI-03E and ROXI-MTG)

**Implementation on `d20da98`.** [Telegram and proxy settings](PRODUCT-UX.md#telegram-and-proxy-settings-2026-12-19) separates account cards, proxy routes and administrator controls. Existing connection, drive, sharing and policy operations open in dialogs. Proxy renames omit the route URL to preserve stored credentials. The player opens the matching pending account for sign-in.

**Local validation.** The production frontend build, TypeScript, lint and formatting, domain layout and all 127 frontend tests passed. The Chromium fixture in `tests/frontend/file-manager-browser.mjs` exercised card layout, edit cancellation and save, password prompt, sharing, drive setup, proxy diagnostics, scheduled tests, explicit route changes and administrator policy validation. At 320 px in Persian the first card fits above the transfer bar. The final browser run passed all 88 layout and accessibility combinations and 19 Persian menu and panel checks, including the wider application regressions.

**Release status.** Browser responses are synthetic. Live Telegram authentication, network proxy behavior and release approval remain open.

## 2026-12-19 — Music history scope (ROXI-16A.03–.05, .07–.09 and ROXI-REF)

**Implementation based on `d20da98`.** The [Music sync panel](PRODUCT-UX.md#music-sync-and-playback-update-2026-12-19) defaults to **All tracks** (every accessible song per channel or chat) with explicit scope/playlist button labels, while **Latest tracks** accepts N (50 by default). Both tabs support **Sync to playlist** (`playlist_id`, including inline manual playlist creation and multi-select saved sources), and **Add audio file** is now a modal dialog (`AddAudioFileModal.tsx`). [History pagination](TELEGRAM-SESSIONS.md#music-sync-progress-and-connection-failures) uses the Telegram music filter, commits at most 99 results per page with one lookahead result, preserves older gaps across bounded refreshes and reports cumulative progress. A stopped all-history request can resume from PostgreSQL. The next run also picks up songs posted while paused. The newest legacy message ID alone cannot close a history gap.

**Local database.** Applied `2026_12_19_000001_managed_telegram_inbox_and_cursors` and `2026_12_19_160253_add_music_history_to_media_chats_table` to `roxi_storage` in batch 39. The runner reported 111 applied and zero pending. A read-only schema check confirmed all three history columns, the track index, Inbox receipts and update cursors. Inbox remains opt-in.

**Local validation (2026-12-19 follow-up).** `check-domain-layout.sh`, `cargo fmt --all -- --check`, and strict all-target Clippy (`-D warnings`) passed for both default and `grammers-client` builds. Default integration tests passed: `media_library` (`3/3`), `media_playlists` (`3/3`), and `telegram_discovery` (`9/9`); `grammers-client` passed `telegram_discovery` (`9/9`, isolated supervisor socket) and `session_broker` unit tests (`4/4`, including `playlist_id` serde default/round-trip). The new `telegram_music_sync_to_playlist_authorization_and_multi_channel_idempotency` test verified `422`/`404`/`403` enforcement across JSON `sync-live`, NDJSON `progress: true`, and `POST /sync`, full-history attachment of pre-existing + new tracks (`140`), idempotent resync (`0`), completed-channel full attachment (`140`) vs. bounded latest-`10` attachment, and multi-channel contiguous positions (`0..154`). Frontend passed `vp check` (207 formatted / 189 checked, 0 warnings), `tsc --noEmit`, `127/127` unit tests, production Vite build, and full Chromium E2E (`All tracks` default including modal reopen reset, `Latest tracks` `165`, proxy/retry/stall/resume, inline `Roadtrip Mix` playlist creation + multi-select saved sources, modalized `Add audio file`, `88` UX combinations, and `19` Persian menu/panel reviews at 390 px RTL). Debug binary rebuilt with `--features grammers-client`. Prior `2026-12-19` intermittent `shared_sender_multiplexes_web_and_worker_without_releasing_its_fence` failure remains open.

**Release checks still open.** Validate completeness, provider limits, long-running sync during playback and recovery on a dedicated Telegram account. The local tests use synthetic music and no personal-account login.

## 2026-12-19 — Music sync and scheduler follow-up

**Implementation on `d20da98` (ROXI-MTG.02, ROXI-03D.06–.07, ROXI-16A.01–.04 and ROXI-REF).** Debug scheduler commands set an 8 MiB worker stack at startup when there is no operator override. Shared sender startup bounds the identity RPCs and can stop an unresponsive initial handshake before the first DC write. Established senders retain the normal join and fencing requirements. The owner-scoped [route check and sync progress protocol](TELEGRAM-SESSIONS.md#music-sync-progress-and-connection-failures) distinguish proxy, Telegram, busy and stale-worker failures. Music counts confirmed sources and lets the user stop waiting or retry the remaining batch.

**Local validation.** Reproduced a scheduler stack overflow with cold PostgreSQL connections on a disposable 110-migration database with a ten-connection pool. Ten consecutive debug runs after the fix completed eight tasks each. The Grammers library and six integration suites passed 193 tests with three ignored fixtures. A loopback proxy fixture stalled during the handshake, verified socket closure, rejected the diagnostic connection and allowed the same guarded lease to be reopened. A separate web process received all four worker stages during a blocked audio refill. The shared-sender test hit a session ownership check in two earlier runs. It passed twelve standalone repetitions and three subsequent library runs. The initial intermittent failure remains unexplained. The frontend passed 124 tests, type checking, lint and production build. Chromium verified Persian batch progress, proxy alerts, retry and stopping a stalled response at 390 px. The standard launcher dry run and domain layout check passed.

**Release checks still open.** A successful unauthenticated home-DC probe confirms point-in-time network reachability. Authenticated sync and simultaneous playback on a dedicated Telegram QA account, full launcher soak, Compose and restart coverage remain open. Stopping the browser wait does not roll back submitted work.

## 2026-12-18 — Laravel Rust 0.4 and managed Telegram (ROXI-MTG)

Checklist snapshot including ROXI-MTG (updated 2026-12-19 after `ROXI-16` Wave 2 completion): 1063/1355 checked, 292 open. Counts include historical and retired items and do not measure release readiness.

Current working tree above `efbe5cb`. Historical snapshots below retain their original version numbers. [System design](MANAGED-TELEGRAM.md) · [Framework decisions](LARAVEL-CAPABILITIES.md). Implementation, local verification and production approval are tracked separately.

- [x] **ROXI-MTG.01** P0 Define service ownership, PostgreSQL invariants, pairing protocol, cache, jobs, scheduler, hooks and recovery.
- [ ] **ROXI-MTG.02** P0 Stabilize existing development workers, validate Compose services, live scheduler, session lock recovery and Btrfs restart.
- [x] **ROXI-MTG.03** P0 Register a verified administrator's authorized MTProto session in paused state, isolate listings and test duplicate registration.
- [ ] **ROXI-MTG.04** P0 Dedicated service account setup and admin UI, role rechecks, maintenance, privacy isolation, account selection, limits and health.
- [ ] **ROXI-MTG.05** P0 User-initiated pairing, short-lived challenge, leased receiver, browser confirmation, replay protection and revocation.
- [ ] **ROXI-MTG.06** P0 Quick Drive direct peer and Add Storage UX alongside personal accounts, English and Persian.
- [ ] **ROXI-MTG.07** P0 Managed binding, quota reservation, TUS, publication, download, Range and SHA-256 verification.
- [ ] **ROXI-MTG.08** P0 Private Channel Drive, proof of owner and service rights, permission loss and recovery.
- [ ] **ROXI-MTG.09** P0 Two-user isolation, concurrent pairing, crash/retry, FloodWait, reference refresh and large transfer acceptance on dedicated accounts.
- [ ] **ROXI-MTG.10** P1 Opt-in Telegram Inbox, durable cursor, unique drains, deduplication and zero-reupload where supported.
- [ ] **ROXI-MTG.11** P1 Group Drive, explicit family and workspace permissions, revocation and deletion policy.
- [ ] **ROXI-MTG.12** P1 Private Vault browser encryption and recovery. Disclose plaintext Telegram imports.
- [ ] **ROXI-MTG.13** P1 Inbox media classification, Music and Gallery projections, duplicate handling and import rules.
- [ ] **ROXI-MTG.14** P1 Capacity planning, independent backups, export, reconciliation, signed hooks and operational alerts.
- [ ] **ROXI-MTG.15** Release gate. Review Telegram terms, privacy, abuse handling, independent security and external acceptance before public enrollment.

Live deployment on `nl-jamasb` ONLY (2026-12-31, commit `9c2a70f` above `63145ea`, binary + `public/` + migration #134 batch `4`). **Stage 5 (`ROXI-MOBILE`) M4 — Creator & Music Curator Monetization Expansion (`ROXI-MOBILE.18`):**
- **Shared core (`crates/roxifile-core/src/billing.rs`):** added `CREATOR_PACK_PLATFORM_FEE_BPS` (`750` = `7.5%`), `CURATOR_SUPPORT_PLATFORM_FEE_BPS` (`1200` = `12%`), min/max IRR & USD price bounds, `RESERVED_CURATOR_HANDLES`, `CreatorMonetizationKind`, `PlatformFeeBreakdown`, `calculate_creator_fee_breakdown`, `validate_creator_price_minor`, `validate_curator_handle`, `build_curator_deep_link` (`roxifile://curator?handle=...`), and unit test.
- **Native migration #134 & shared identity helpers:** added `database/migrations/2026_12_31_000002_create_creator_curator_monetization.rs` (`tx.schema()` altering `media_playlists.subscriber_only` and creating `media_curator_profiles`, `media_curator_supports`, `sharing_creator_offers`, `sharing_creator_purchases` + raw SQL partial unique index `sharing_creator_purchases_offer_buyer_completed_uidx`). Re-exported `rail_secret_configured`, `verify_signed_psp_webhook_request`, `verify_admin_actor_with_password`, `billing_sha256_hex`, `validate_billing_idempotency_key`, and `validate_billing_short_token` from `identity/actions/billing.rs` (`identity/mod.rs`). Added `CreatorMonetizationExportSummary` (`creator_monetization`) and permanent account-deletion cleanup across all 4 tables in `identity/{dto,actions}/trust.rs`.
- **Media Curator & Sharing Creator Offers (`src/domains/{media,sharing}/`):** added `media/{models,dto,actions,http/handlers}/curators.rs` (dual-market currency consistency, `default_market` match, `original_content_attested` requirement, suspended profile `403`, `ROXI-16H` analytics strictly excluding `ROXIF001`/`.roxif`, `subscriber_locked` redaction on `GET /p/{id}` and `402` on non-subscribed playlist reads, password-confirmed `POST /admin/curators/{id}/verify`) and `sharing/{models,dto,actions,http/handlers}/creator_offers.rs` (`original_content_attested == true` `422`, dual-market currency `422`, live target `404`, `ROXIF001`/`.roxif` `422`, `7.5%` fee, `payment_required` redaction on `GET /s/{token}`, `402` on `/access` and `/save`, redacted `GET /packs/{slug}`, self-purchase `422`, `409` idempotency mismatch, idempotent repeat-buy, password-confirmed `POST /admin/creator-offers/{id}/grant`, and unified HMAC-SHA256 `POST /api/webhooks/creator/{rail}` for `creator_offer.paid` & `curator_support.paid`). Wired web routes (`src/routes/web.rs`), 8 Bearer `/api/v1/*` method endpoints (`src/routes/api.rs`, OpenAPI entries in `identity/http/handlers/api_v1.rs`), and `tests/creator_curator_monetization.rs`.
- **Web frontend (`resources/js/`, `tests/frontend/`):** added `lib/creator-helpers.ts`, `tests/frontend/creator-helpers.test.ts`, `pages/Public/Curator.tsx`, `pages/Public/CreatorPack.tsx`, `components/media/CuratorStudioPanel.tsx` (mounted in `Music/Index.tsx` under `view === 'stats'`), and `components/sharing/CreatorOffersPanel.tsx` (mounted in `Sharing/Index.tsx` as `creator` tab); updated `Public/ShareLink.tsx` (`payment_required`) and `Public/Playlist.tsx` (`curator_handle` link + `subscriber_locked`).
- **Mobile core & Android (`crates/roxifile-mobile-core`, `clients/android-agent`):** exported `FfiCreatorFeeBreakdown`, `calculate_mobile_creator_fee`, and `validate_mobile_curator_handle` (`ffi.rs`, `tests/mtproto_and_ffi.rs`, `roxifile_mobile_core.kt` `241K`); updated `AndroidManifest.xml` (`roxifile://curator`), `PlgDeepLinkParser.kt`, `ServerApiModels.kt`, `RoxiServerApiClient.kt` (`fetchVerifiedCurators`, `fetchMyCreatorOffers`), `RoxiAppState.kt`, `RoxiAppViewModel.kt`, `AppLocale.kt` (EN/FA), `MusicScreen.kt` (Verified Curators in Discover), and `PlgAndWrappedTest.kt`.
- **Local verification (all exit `0`):** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK (`99` top-level / `102` total action modules), `cargo clippy --locked --workspace --all-targets -- -D warnings` (`16.92s`) & `--features grammers-client` (`1m 46s`) OK, `roxifile-core` **17/17** (`0.00s`), `roxifile-mobile-core` **17/17** (`mobile_core` **4/4** `18.37s`, `mtproto_and_ffi` **12/12** `23.73s`, `roxif001_interop` **1/1** `14.66s`), backend `--test-threads=1` **35/35** (`api_v1_and_webhooks` **7/7** `11.07s`, `billing_entitlements` **3/3** `2.86s`, `billing_feature_gating` **2/2** `1.82s`, `creator_curator_monetization` **2/2** `0.61s`, `media_playlists` **4/4** `0.80s`, `plg_and_wrapped` **2/2** `0.29s`, `sharing_grants` **5/5** `0.62s`, `trust_and_privacy` **10/10** `1.52s`), frontend `npm run check` (`vp check`: `271` formatted / `253` checked, `0` warnings/errors), `npm run types:check` OK, `npm run test:frontend` (**217/217**, `0` failed, `0` skipped, `17.99s`), `npm run build` (`vite build`, `1.62s`), Android `./clients/android-agent/build-apk.sh` (`roxifile_mobile_core.kt` `241K`, `app-arm64-v8a-debug.apk` `50M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,912,008 B`, `app-armeabi-v7a-debug.apk` `42M` bundling `4,623,380 B` + `7,227,548 B`), host `target/debug/libroxifile_mobile_core.so` (`28,434,408 B`), and `:app:testDebugUnitTest --rerun --no-daemon` (`55s`) **24/24**.
- **Live `nl-jamasb` deploy (`9c2a70f` — `nl-jamasb` ONLY; `Roxi`/`altare` retired per owner):** release binary built with `--features grammers-client` (`144M`, max `GLIBC_2.39`, SHA-256 `6e52f15c971536fe1d34dd56d689cc866af56002671d3570a8cd6b264f40a89a`) + fresh `public/` bundle (`vite build` `2.02s`: `manifest.json` `b7d792b9973e8b1a52016447b42bd1f646aec32994cbea67f5735ae27302fe6e`, `sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `app-CFGQZFl-.js` `75a866abea5339f7a7169be0eb44b4559a1175fa830117c9e3b148380574f07e`, `app-BEy08Cc4.css` `6883d9f02307004dba41f4e703f68c71272d15548bce17c9b4dcff93fd939af7`, `Curator-BT8zwyUc.js` `d42c8515fdf0b8b466d899633fae1b614381c3cd51516b623c037d69ade2d97d`, `CreatorPack-BP2wL0Yg.js` `cd9fed4c5dac6fa90f92a605a856f8b14d7402cbd75136f8098223239ee58d87`, `ShareLink-DrwPD6ig.js` `500a469ae6c992f8de681bd1af40b788fef8d6c2cef7c93745e486323d74ca21`, `Playlist-B3JhS_Oe.js` `4f2f265424e97ee47962e73e10fa2cf3353da8520bef7170563561d15a3d3a83`). Migration #134 (`2026_12_31_000002_create_creator_curator_monetization`) applied via staged new binary (`migrate --force`) in batch `4` (`ran=134 pending=0`); backed up to `/opt/roxifile-releases/9c2a70f/previous/`, swapped atomically (`public/` `roxifile:roxifile`), pruned `f929cf1` (kept `9c2a70f` `293M` + `d9c1345` `149M`; `/dev/vda1`: `40G / 19G / 19G` free `50%`). `spool:audit-orphans` (as `roxifile`): exit `0`, `Unrecognized directory entries: 0` (spool budget not yet initialized); `postgresql`/`redis-server`/`caddy`/`roxifile-web`/`roxifile-worker`/`roxifile-scheduler` `active` (`roxifile-telegram-supervisor` intentionally `inactive`/`disabled`). Loopback (`127.0.0.1:8001`), Caddy (`155.117.6.22:8000`, `Host: evil.example` on `/login` → `400`), and public HTTPS (`https://roxifile.roxivia.ir`) returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/app`, `/media/curators`, `/api/v1/openapi.json` (all 7 wrapped/curator/creator-offer OpenAPI paths present), `404` on `/c/nonexistent_curator_xyz`, `/packs/nonexistent-pack-xyz`, `/s/nonexistent_token_0123456789` & `/p/999999`, `401` on `/media/curator/profile`, `/sharing/creator-offers`, `/media/wrapped`, `/api/v1/media/curators`, `/api/v1/media/curator/profile`, `/api/v1/sharing/creator-offers` & `/api/v1/billing/entitlements`, `503` on `POST /api/webhooks/billing/zarinpal` & `POST /api/webhooks/creator/zarinpal`, and exact SHA-256 `MATCH` on all 8 fetched `public/` assets.
- **Open live gates:** live PSP credentials, signed release APK upload, and physical Android curator/deep-link QA.

Live deployment on `nl-jamasb` ONLY (2026-12-31, commit `d9c1345` above `fbc9d2c`, binary + `public/`, zero new migrations; `Roxi`/`altare` retired per owner instruction). **Stage 5 (`ROXI-MOBILE`) M4 — Product-Led Growth Surfaces & Listening Wrapped (`ROXI-MOBILE.17`):**
- **Shared core (`crates/roxifile-core/src/music.rs`):** added `WrappedPeriodKind`, `WrappedStatItem`, `WrappedCardData`, `xml_escape`, `render_wrapped_card_svg` (1080×1350 self-contained EN/FA SVG with zero scripts/external URLs), `build_share_deep_link` (strict raw token validation rejecting control chars/whitespace), `build_playlist_deep_link`, and 2 unit tests.
- **Backend (`src/`):** added `app_page` (`GET /app` → `Public/AppDownload`) in `storage/http/handlers/clients.rs`; `PublicSharePreview`, `preview_public_share` (zero-leak redaction on `password_required`/`requires_auth`/`restricted`/`revoked`/`expired`), and `public_page` (`GET /s/{token}`, `Throttle::per_minute(60)`) in `sharing/{dto,actions,http/handlers}/links.rs`; `PublicPlaylistTrackPreview`, `PublicPlaylistPageData`, `get_public_playlist_page` (`visibility = 'public' AND encrypted = false`, excludes `ROXIF001`/`.roxif`, joins `users` solely for `name`), and `public_page` (`GET /p/{id}`, `Throttle::per_minute(60)`) in `media/{dto,actions,http/handlers}/playlists.rs`; `ListeningWrappedSummary`, `listening_wrapped` (pure Gregorian UTC, `ROXIF001`/`.roxif` excluded, ungated per `ROXI-TRUST.14`), `wrapped` (`GET /media/wrapped`), and `wrapped_svg` (`GET /media/wrapped.svg`, sandboxed CSP SVG) in `media/{dto,actions,http/handlers}/library.rs`; and Bearer `GET /api/v1/media/wrapped` (`media:read`) + OpenAPI entry in `media/http/handlers/api_v1.rs`, `src/routes/api.rs`, and `identity/http/handlers/api_v1.rs`. Added `tests/plg_and_wrapped.rs` (using native `assert_inertia()` and `source_kind = 'copied'`).
- **Web frontend (`resources/js/`, `tests/frontend/`):** added `Public/{AppDownload,ShareLink,Playlist}.tsx`, `resources/js/lib/wrapped-helpers.ts`, `resources/js/components/media/ListeningWrappedCard.tsx` (safe `<img src={svgToDataImageUrl(...)}>`, no `dangerouslySetInnerHTML`), and `tests/frontend/wrapped-helpers.test.ts`; wired `/app` link in `PublicHeader.tsx` and mounted `ListeningWrappedCard` inside `view === 'stats'` in `Music/Index.tsx`.
- **Mobile core & Android (`crates/roxifile-mobile-core`, `clients/android-agent`):** added `LocalListeningWrapped` + `compute_local_listening_wrapped` (`catalog.rs`), `FfiWrappedStatItem`/`FfiListeningWrapped`/`compute_listening_wrapped` (`ffi.rs`), and `local_listening_wrapped_excludes_protected_and_renders_escaped_svg` (`tests/mtproto_and_ffi.rs`, asserting ingestion rejects protected items); added `PlgDeepLinkParser.kt` (strict single query param, no duplicate keys), `PlgAndWrappedTest.kt`, `roxifile://share` & `roxifile://playlist` intent filters in `AndroidManifest.xml`, and `MusicScreen` Monthly/Yearly Wrapped `AlertDialog` with `ACTION_SEND` share intent. Also removed duplicate `WrappedStatItemSummary`/`ListeningWrappedSummary` declarations in `MobileCoreGateway.kt`.
- **Local verification (all exit `0`):** `bash scripts/check-domain-layout.sh` OK (`97` top-level / `100` total action modules), `cargo clippy --locked --workspace --all-targets -- -D warnings` (`44.82s`) & `--features grammers-client` (`1m 19s`) OK, `roxifile-core` **16/16** (`0.00s`), `roxifile-mobile-core` **16/16** (`mobile_core` **4/4** `17.30s`, `mtproto_and_ffi` **11/11** `22.87s`, `roxif001_interop` **1/1** `14.05s`), backend `--test-threads=1` **28/28** (`api_v1_and_webhooks` **7/7** `6.40s`, `media_playlists` **4/4** `0.81s`, `plg_and_wrapped` **2/2** `0.30s`, `sharing_grants` **5/5** `0.59s`, `trust_and_privacy` **10/10** `1.42s`), frontend `npm run check` (`vp check`: `265` formatted / `247` checked, `0` warnings/errors), `npm run types:check` OK, `npm run test:frontend` (**214/214**, `0` failed, `0` skipped), `npm run build` (`vite build`, `1.38s`), Android `./clients/android-agent/build-apk.sh` (`roxifile_mobile_core.kt` `238K`, `app-arm64-v8a-debug.apk` `49M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,899,648 B`, `app-armeabi-v7a-debug.apk` `42M` bundling `4,623,380 B` + `7,222,724 B`), host `target/debug/libroxifile_mobile_core.so` (`28,368,568 B`), and `:app:testDebugUnitTest --rerun --no-daemon` (`36s`) **24/24** (`BillingEntitlementsTest` **2/2**, `LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `MusicRecommendationsTest` **3/3**, `PlgAndWrappedTest` **2/2**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `SharingWorkspacesSyncTest` **3/3**, `UniFfiMobileCoreTest` **2/2**).
- **Live `nl-jamasb` deploy (`d9c1345` — `nl-jamasb` ONLY; `Roxi`/`altare` retired per owner):** release binary built with `--features grammers-client` (`143M`, max `GLIBC_2.39`, SHA-256 `dc31240a57120ec9ce735d7bc8a91b64a106ee85cb35a6e033f608b3336096bd`) + fresh `public/` bundle (`vite build` `1.84s`: `manifest.json` `e82907d866926b49b10007bfac8d96aeb387a70b6337ce58fa61f5f987db912f`, `sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `app-BJ3q2cH0.js` `7c55d447703953606ef92832597bf82e4262f4c5160cad5c4c76d25d1eec2a2f`, `app-BEy08Cc4.css` `6883d9f02307004dba41f4e703f68c71272d15548bce17c9b4dcff93fd939af7`, `AppDownload-CTdfOqHp.js` `de211db6de133d4839848b9002b1ae8581da2dccc838c21228467e7c02f4cb5d`). Backed up to `/opt/roxifile-releases/d9c1345/previous/`, installed atomically (`public/` `roxifile:roxifile`), pruned `ac14817` (kept `d9c1345` `149M` + `f929cf1` `148M`; `/dev/vda1`: `40G / 15G / 23G` free `39%`). `migrate:status`: `ran=133` (`pending=0`); `spool:audit-orphans` (as `roxifile`): exit `0`, `Unrecognized directory entries: 0` (spool budget not yet initialized); `postgresql`/`redis-server`/`caddy`/`roxifile-web`/`roxifile-worker`/`roxifile-scheduler` `active` (`roxifile-telegram-supervisor` intentionally `inactive`/`disabled`). Loopback (`127.0.0.1:8001`), Caddy (`155.117.6.22:8000`, `Host: evil.example` on `/login` → `400`), and public HTTPS (`https://roxifile.roxivia.ir`) returned `200` on `/up`, `/api/ready`, `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/app`, `/api/v1/openapi.json` (`"/media/wrapped"` present), `404` on `/s/nonexistent_token_0123456789` & `/p/999999`, `401` on `/media/wrapped`, `/media/wrapped.svg`, `/api/v1/media/wrapped` & `/api/v1/billing/entitlements`, `503` on `POST /api/webhooks/billing/zarinpal`, and exact SHA-256 `MATCH` on all 5 fetched `public/` assets.
- **Open live gates:** upload signed release APK built with `./clients/android-agent/build-apk.sh --release` to serve `/app` & `/clients/android/download`, and physical Android deep-link/RTL QA.

Live deployment on `nl-jamasb` and `Roxi` (2026-12-31, commit `f929cf1` above `c70366a`, binary + `public/`, zero new migrations; `ROXIFILE_BILLING_ENFORCE_GATES=false` Free Launch Mode active). **Stage 5 (`ROXI-MOBILE`) M4 — Feature Gating with Zero Privacy Penalty & Free-Launch Default (`ROXI-MOBILE.16`):**
- **Shared core (`crates/roxifile-core/src/billing.rs`):** added `GatedFeature`, `FeatureGateDecision`, `required_tier_for`, `evaluate_feature_gate`, `evaluate_share_link_policy`, `evaluate_workspace_seat_policy`, and unit tests covering Free Launch bypass, all 6 gated features, share TTL/password/max-downloads rules, workspace seats/encryption, and `ROXI-TRUST.14` invariants.
- **Backend config & 5 domain gating surfaces (`src/`):** added `ROXIFILE_BILLING_ENFORCE_GATES` (default `false`, Free Launch Mode) in `src/config/billing.rs`, `gates_enforced`/`free_launch_mode` on `EffectiveEntitlementsResponse`, and `billing_gates_enforced`, `require_feature_gate`, `require_share_link_entitlement`, `require_workspace_entitlement`, and `require_hosted_ai_or_consume_credit` (`402`, outside DB transactions) in `identity/actions/billing.rs` (re-exported from `identity/mod.rs`). Wired gates in `media/actions/playlists.rs` (smart/collaborative/encrypted/snapshots/collaborators), `sharing/actions/{links,encrypted_grants,workspaces}.rs` (TTL `>7d`/none, password/`max_downloads`, encrypted grants, encrypted workspaces, and `FOR UPDATE`-serialized `invite_member` seat cap), `media/actions/playback_sync.rs` & `catalog/actions/sync.rs` (`CrossDeviceSync`), `storage/actions/mesh.rs` (`relay_url` heartbeat after `clean_iroh` `422` validation, and `iroh_p2p` transfer), `discovery/actions/ai.rs` (`index`/`semantic`/`auto_tag` after `>50` batch check/`smart_org`/`tts` via credit-or-tier check), and `identity/actions/consent.rs` (`create_ai_mcp_token`/`mcp_list_files`/`mcp_create_directory` after consent checks, logging `denied`/`billing_gate` on MCP denial). Core local drives, `ROXIF001` Vault, LAN P2P, manual playlists, basic `<=7d` unpassworded links, Consent Center/revocation, preferences, voluntary contributions, GDPR export, and hard delete remain unconditionally free (`ROXI-TRUST.14`).
- **Mobile core, Android & Web UI:** extended `crates/roxifile-mobile-core/src/{billing,catalog,ffi}.rs` + `tests/mtproto_and_ffi.rs` (`hosted_ai_and_mcp`, `gates_enforced`, additive SQLite `ALTER TABLE` guards, `evaluate_mobile_feature_gate` UniFFI export; regenerated `roxifile_mobile_core.kt` `230K`); updated Android Kotlin (`ServerApiModels.kt`, `RoxiServerApiClient.kt`, `MobileCoreGateway.kt`, `UniFfiMobileCoreGateway.kt`, `RoxiAppState.kt`, `RoxiAppViewModel.kt`, `AppLocale.kt`, `SettingsScreen.kt` **Free Launch Mode** badge, `BillingEntitlementsTest.kt`); and updated Web (`billing-helpers.ts` `isFeatureUnlocked`, `BillingEntitlementsSection.tsx` **Free Launch Mode** banner, `tests/frontend/billing-helpers.test.ts`). Added `tests/billing_feature_gating.rs`.
- **Local verification (all exit `0`):** `cargo fmt --all` & `bash scripts/check-domain-layout.sh` OK (`97` top-level / `100` total action modules), `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`1m 13s` post-audit; initial `1m 17s`) & `--features grammers-client` OK (`1m 20s`), `cargo test --locked -p roxifile-core -p roxifile-mobile-core` (`roxifile-core` **14/14** in `0.00s`; `roxifile-mobile-core` **15/15**: `mobile_core` **4/4** `17.77s`, `mtproto_and_ffi` **10/10** `23.08s`, `roxif001_interop` **1/1** `13.94s`), backend `--test-threads=1` **46/46** (`1` ignored, `0` failed: `api_v1_and_webhooks` **7/7** `6.99s`, `billing_entitlements` **3/3** `0.67s`, `billing_feature_gating` **2/2** `3.82s` post-audit, `media_playlists` **4/4** `0.79s`, `sharing_grants` **5/5** `0.59s`, `sharing_workspaces` **5/5** `0.64s` post-audit, `storage_mesh` **10/10** + `1` ignored `2.68s` post-audit, `trust_and_privacy` **10/10** `1.37s` post-audit), frontend `npm run check` (`vp check`: `259` formatted / `241` checked, `0` warnings/errors), `npm run types:check` OK, `npm run test:frontend` (**212/212**, `0` failed, `0` skipped), `npm run build` (`vite build`, `1.88s`), Android `./clients/android-agent/build-apk.sh` (`roxifile_mobile_core.kt` `230K`, `app-arm64-v8a-debug.apk` `49M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,822,312 B`, `app-armeabi-v7a-debug.apk` `42M` bundling `4,623,380 B` + `7,179,192 B`), host `libroxifile_mobile_core.so` (`5.30s`), and `:app:testDebugUnitTest --rerun --no-daemon` (`42s`) **22/22** (`BillingEntitlementsTest` **2/2**, `LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `MusicRecommendationsTest` **3/3**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `SharingWorkspacesSyncTest` **3/3**, `UniFfiMobileCoreTest` **2/2**).
- **Live `nl-jamasb` & `Roxi` deploy (`f929cf1`):** release binary built with `--features grammers-client` (`143M`, max `GLIBC_2.39`, SHA-256 `6514b09c1766996d0bdec8cbcf8a3d81fe411f77bc7f34ea534dca3ab73a14be`) + fresh `public/` bundle (`vite build` `1.63s`: `manifest.json` `92e9a239a72f9bb0f5ade86ee2b031bbdfb545807f385cef318525e0f5fd946b`, `sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `app-AJprxtWF.js` `c1a47f18b98ec1e0282e548293507c8951fd262826b5d5f378a5eab43e54bc92`, `app-JZaVFqf1.css` `7dee99e925cb0fc792b66e8578c631c5500c478740e23c4ad97e8944775c2eb3`, `AccountSettings-czfAihft.js` `f7a489fdebf069051d7c96316e2ff92cbdc924133cc095e0d6e1572e141d45d1`).
  - **`nl-jamasb` (`https://roxifile.roxivia.ir`, `155.117.6.22`):** backed up to `/opt/roxifile-releases/f929cf1/previous/`, installed atomically (`public/` `roxifile:roxifile`), pruned `166e89f` (kept `f929cf1` `148M` + `ac14817` `146M`; `/dev/vda1`: `40G / 11G / 27G` free `30%`). `ran_count=133 pending_count=0`, `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`, spool budget not yet initialized), `postgresql`/`redis-server`/`caddy`/`roxifile-web`/`roxifile-worker`/`roxifile-scheduler` `active` (`roxifile-telegram-supervisor` `inactive`/`disabled`). Loopback (`127.0.0.1:8001`), Caddy (`Host: evil.example` on `/login` → `400`), and public HTTPS returned `200`/`401`/`503` with exact SHA-256 `MATCH` on all 5 fetched `public/` assets.
  - **`Roxi` (`https://t-k4zdyjcy.go.altare.global`):** backed up to `/opt/roxifile-releases/f929cf1/previous/`, installed atomically (`public/` `root:root`), pruned `ac14817` (kept `f929cf1` `148M` + `6d64c9f` `5.3M`; `/opt`: `620G / 607G / 13G` free `98%`). `ran_count=133 pending_count=0`, `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`), `6/6` services `RUNNING` (`roxifile-web` `236767`, `roxifile-worker` `236772`, `roxifile-scheduler` `236777`, `roxifile-telegram-supervisor` `236829`; `altr-tunnel` `47877` & `valkey-tls-proxy` `113` untouched). Loopback (`127.0.0.1:8000`) and public HTTPS returned `200`/`401`/`503` with exact SHA-256 `MATCH` on all 5 fetched `public/` assets.
- **Open live gates:** live PSP/IAP credentials when monetization starts (`ROXIFILE_BILLING_ENFORCE_GATES` remains `false` for free direct-APK launch), and `ROXI-MOBILE.17` (PLG share/playlist/app pages, deep-link handoff, and Listening Wrapped cards).

Live deployment on `nl-jamasb` and `Roxi` (2026-12-31, commit `ac14817` above `674bf56`, binary + `public/` + migration #133). **Stage 5 (`ROXI-MOBILE`) M4 Start — Entitlements & Dual-Market Billing Architecture (`ROXI-MOBILE.15`):**
- **Shared core (`crates/roxifile-core`):** added `src/billing.rs` (`PlanTier` with `"standard" -> Free`, `"pro"|"plus_pro" -> PlusPro`, `"workspaces" -> Workspaces`, `OfferKind`, `BillingPeriod`, `BillingMarket`, `CurrencyCode`, `DistributionChannel`, `PaymentRail`, `SubscriptionStatus`, `EntitlementCapabilities` & `resolve_entitlement_capabilities` preserving `ROXI-TRUST.14` invariants always `true`, `allowed_rails_for`, `is_rail_allowed`, `channel_allows_external_web_checkout`, `rail_requires_store_iap_receipt`, `rail_supports_psp_webhook`, integer `irr_to_toman` & `format_minor_amount`, plus 3 unit tests).
- **Native migration #133 & backend (`src/`, `database/migrations/`):** added `2026_12_31_000001_create_billing_entitlements.rs` (`tx.schema().create(...)` for `billing_catalog_offers`, `billing_subscriptions`, `billing_checkout_orders`, `billing_entitlement_addons`, `billing_ai_credit_ledger`, `billing_webhook_events`; raw SQL only for partial unique indexes and idempotent seeds for `'workspaces'` `user_plans` + 20 dual-market `iran` IRR / `international` USD offers); `src/config/billing.rs` (`BillingConfig` with redacted `Debug` & `ROXIFILE_BILLING_*` env keys defaulting `""`, registered in `src/app.rs`); `throttle.rs` (`"workspaces" => 240`); `identity/dto/api_tokens.rs` (`ALLOWED_SCOPES` `14 -> 16`, added `billing:read`, `billing:write`); `identity/{models,dto,actions,http/handlers}/billing.rs` (`Section<BillingConfig>`, lazy expiry reconciliation resetting `users.plan_id = NULL`, `409` idempotency param mismatch guard, constant-time `ring::hmac::verify` PSP webhook verification/dedup/`422` tamper guard, store IAP verification with cross-user replay `409`, `402` credit guard, cancellation, password/peer-admin guarded admin grant); GDPR export summary & hard-delete cleanup in `identity/{dto,actions}/trust.rs`; routes under `/account/billing/*`, `POST /admin/users/{id}/entitlements`, `POST /api/webhooks/billing/{rail}`, and `/api/v1/billing/*` (+ OpenAPI entries); and 3 integration tests in `tests/billing_entitlements.rs`.
- **Mobile core, Android & Web UI:** added `crates/roxifile-mobile-core/src/billing.rs`, SQLite `billing_entitlement_cache` (cleared on `disconnect_server_link`) in `catalog.rs`, UniFFI exports (`FfiBillingEntitlements`, `FfiBillingPolicy`, `resolve_mobile_billing_policy`, `save_cached_entitlements`, `load_cached_entitlements`; regenerated `roxifile_mobile_core.kt` `227K`), and `billing_policy_and_entitlement_cache_reset_cleanly_on_disconnect` (`tests/mtproto_and_ffi.rs`). Android: `BuildConfig.ROXIFILE_DISTRIBUTION_CHANNEL` (`-ProxifileDistributionChannel=android_direct_apk|google_play`), `RoxiServerApiClient.kt` billing methods & snapshot probe, `BillingUiState`, `SettingsScreen` **Plan & Add-ons** card, EN/FA strings (`AppLocale.kt`), and `BillingEntitlementsTest.kt` (**2/2**). Web: `resources/js/lib/billing-helpers.ts`, `tests/frontend/billing-helpers.test.ts`, `BillingEntitlementsSection.tsx`, and `plan` tab (`?section=billing` / `?section=plan`) in `AccountSettings.tsx`.
- **Local verification (all exit `0`):** `cargo fmt --all` & `bash scripts/check-domain-layout.sh` OK (`97` top-level / `100` total action modules excluding `mod.rs`), `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`1.29s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`1m 36s`), `cargo test --locked -p roxifile-core -p roxifile-mobile-core` (`roxifile-core` **13/13** in `0.00s`; `roxifile-mobile-core` **15/15**: `mobile_core` **4/4** in `20.30s`, `mtproto_and_ffi` **10/10** in `30.37s`, `roxif001_interop` **1/1** in `19.59s`), backend `--test-threads=1` **22/22** (`admin_plans_limits` **2/2** in `5.24s`, `api_v1_and_webhooks` **7/7** in `2.57s`, `billing_entitlements` **3/3** in `0.64s`, `trust_and_privacy` **10/10** in `1.60s`), frontend `npm run check` (`vp check`: `259` formatted / `241` checked, `0` warnings/errors), `npm run types:check` OK, `npm run test:frontend` (**211/211**, `0` failed, `0` skipped), `npm run build` (`vite build`, `2.04s`), Android native + Gradle (`roxifile_mobile_core.kt` `227K`, `app-arm64-v8a-debug.apk` `49M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,814,680 B`, `app-armeabi-v7a-debug.apk` `42M` bundling `4,623,380 B` + `7,159,460 B`), and `:app:testDebugUnitTest --rerun --no-daemon` **22/22** (`BillingEntitlementsTest` **2/2**, `LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `MusicRecommendationsTest` **3/3**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `SharingWorkspacesSyncTest` **3/3**, `UniFfiMobileCoreTest` **2/2**).
- **Live `nl-jamasb` & `Roxi` deploy (`ac14817`):** release binary built with `--features grammers-client` (`143M`, max `GLIBC_2.39`, SHA-256 `f75f6ca30ea6a8c1a10a9fe068abb783b0041d3615d9bfc5dc6705406d07ed9b`) plus fresh `public/` bundle (`vite build` in `1.41s`: `manifest.json` `26d89f4886c8403e9d56287b76020f6b18776f484e183b89b61a5609b4c9593e`, `sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `app-DlHfXbDA.js` `a19dfdeed7c8a3621225871924183637071fabfbc8bb7f07715d4cb51a9d4f47`, `app-JZaVFqf1.css` `7dee99e925cb0fc792b66e8578c631c5500c478740e23c4ad97e8944775c2eb3`, `AccountSettings-BpTMqjJw.js` `1169d13d594472f12bc75b0c067d8c4e8b76a60135ef2f7b28642185a9db57e9`).
  - **`nl-jamasb` (`https://roxifile.roxivia.ir`, `155.117.6.22`):** backed up to `/opt/roxifile-releases/ac14817/previous/`, installed atomically (`public/` owned `roxifile:roxifile`), pruned superseded `d97e634` (kept `ac14817` `146M` + `166e89f` `141M`; `/dev/vda1`: `40G / 11G / 27G` free). Migration #133 (`2026_12_31_000001_create_billing_entitlements`) applied in batch `3` (`ran=133 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`, spool budget not yet initialized), `postgresql`/`redis-server`/`caddy`/`roxifile-web`/`roxifile-worker`/`roxifile-scheduler` `active` (`roxifile-telegram-supervisor` intentionally `inactive`/`disabled`). Loopback (`127.0.0.1:8001`), Caddy (`155.117.6.22:8000`, `Host: evil.example` on `/login` → `400`), and public HTTPS returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/api/v1/openapi.json` (contains all 5 `/billing/*` routes), `401` on `/api/v1/billing/entitlements` & `/account/billing/entitlements`, `503` on `POST /api/webhooks/billing/zarinpal`, and exact SHA-256 `MATCH` on all 5 fetched `public/` assets.
  - **`Roxi` (`https://t-k4zdyjcy.go.altare.global`):** backed up to `/opt/roxifile-releases/ac14817/previous/`, installed atomically (`public/` owned `root:root`), pruned superseded `166e89f` (kept `ac14817` `146M` + `6d64c9f` `5.3M`; `/opt`: `620G / 606G / 14G` free). Migration #133 applied in batch `17` (`ran=133 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`), `6/6` services `RUNNING` (`roxifile-web` pid `224933`, `roxifile-worker` pid `224936`, `roxifile-scheduler` pid `224942`, `roxifile-telegram-supervisor` pid `224945`; `altr-tunnel` pid `47877` & `valkey-tls-proxy` pid `113` untouched). Loopback (`127.0.0.1:8000`) and public HTTPS returned `200` on `/up`, `/api/ready`, `/api/version`, `/login`, `/privacy`, `/.well-known/security.txt`, `/api/v1/openapi.json` (contains all 5 `/billing/*` routes), `401` on `/api/v1/billing/entitlements` & `/account/billing/entitlements`, `503` on `POST /api/webhooks/billing/zarinpal`, and exact SHA-256 `MATCH` on all 5 fetched `public/` assets.
- **Open live gates:** live PSP / store IAP credentials (`ROXIFILE_BILLING_*`), and downstream feature enforcement (`ROXI-MOBILE.16`).

Live deployment on `Roxi` and `nl-jamasb` (2026-12-31, commit `166e89f` above `d97e634`, binary-only + migration #132). **Stage 5 (`ROXI-MOBILE`) M3 Close — Three-Layer Music Recommendation Engine (`ROXI-MOBILE.14`):**
- **Shared core (`crates/roxifile-core`):** added `src/music.rs` (`taste_fingerprint` normalized SHA-256 versioned artist/genre label fingerprints, wired via `Cargo.toml`/`lib.rs`).
- **Mobile core (`crates/roxifile-mobile-core`):** added `src/recommendations.rs` (on-device Roxi Mix, time-of-day picks, and forgotten favorites with zero server egress; pseudonymous taste signal builder excluding `is_protected` items and raw titles/paths/Telegram IDs), SQLite playback completion/skip telemetry in `catalog.rs`, UniFFI exports in `ffi.rs` (regenerated `roxifile_mobile_core.kt` `220K`), and `three_layer_on_device_mixes_and_pseudonymous_taste_signals_exclude_protected` in `tests/mtproto_and_ffi.rs`.
- **Backend & migration #132:** added native `tx.schema()` migration `2026_12_30_000002_create_mobile_music_taste_signals.rs` (`mobile_music_taste_signals` with FK cascade to `consent_records`, unique `(consent_id, fingerprint_hex)`, index, and named checks), updated `identity/actions/consent.rs` (`lock_music_taste_consent` serializing mobile/web writes with revocation, Consent Center totals including mobile fingerprints, unified revocation erasing mobile & web personal signals), added `src/domains/media/{dto,actions}/recommendations.rs` (`k >= 3` active consenting peers threshold, public playlist/curator graph excluding protected tracks, atomic bounded snapshot replacement), exposed Bearer adapters in `media/http/handlers/api_v1.rs` (`GET /api/v1/media/recommendations`, `POST`/`DELETE /api/v1/media/recommendations/taste-signals`, routes in `src/routes/api.rs`, OpenAPI updated), and added 2 tests in `tests/api_v1_and_webhooks.rs` (`bearer_api_v1_three_layer_music_recommendations_enforce_consent_and_protect_roxif001`, `mobile_music_matches_only_public_interests_shared_by_three_active_peers`).
- **Android native app (`clients/android-agent`):** Music → Discover computes on-device mixes and browses public playlists with sharing off; Consent-Center gated manual `Sync Taste` (checks consent before building upload, <=30 fingerprints) and account-wide `Withdraw`; non-destructive `Disconnect` preserves local mixes and does not revoke consent; `RoxiMusicController.kt` records 85% completions and <3s early skips without crediting seeked time; full EN/FA strings (`AppLocale.kt`), and `MusicRecommendationsTest.kt` (**3/3**). Docs synced in `docs/ACTION-INVENTORY.md` (`96` top-level / `99` total action modules), `docs/API.md`, and `clients/android-agent/README.md`.
- **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK (`96` top-level / `99` total action modules), `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`0.67s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`0.61s`), `cargo test --locked -p roxifile-core -p roxifile-mobile-core` (`roxifile-core` **10/10** in `0.00s`; `roxifile-mobile-core` **14/14**: `mobile_core` **4/4** in `27.73s`, `mtproto_and_ffi` **9/9** in `29.01s`, `roxif001_interop` **1/1** in `15.66s`), backend `--test-threads=1` **21/21** (`api_v1_and_webhooks` **7/7** in `1.94s`, `media_playlists` **4/4** in `1.09s`, `trust_and_privacy` **10/10** in `1.58s`), `./clients/android-agent/build-apk.sh` **PASSED** (`BUILD SUCCESSFUL in 1m 18s`; `roxifile_mobile_core.kt` `220K`; `app-arm64-v8a-debug.apk` `49M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,785,048 B`; `app-armeabi-v7a-debug.apk` `42M` bundling `4,623,380 B` + `7,135,836 B`), and `gradle -p clients/android-agent :app:testDebugUnitTest --rerun --no-daemon` **PASSED** (`BUILD SUCCESSFUL in 33s`; JVM/UniFFI **20/20**: `LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `MusicRecommendationsTest` **3/3**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `SharingWorkspacesSyncTest` **3/3**, `UniFfiMobileCoreTest` **2/2**).
- **Live `Roxi` & `nl-jamasb` deploy (`166e89f`):** release binary built with `--features grammers-client` (`141M`, max `GLIBC_2.39`, SHA-256 `35b5aebfe679dec14b4cc3e9332349aa42c076fd6c83aa6e23b7f257b371bb31`; zero `resources/` or `public/` changes since `c56d176`).
  - **`Roxi` (`https://t-k4zdyjcy.go.altare.global`):** streamed via `gzip`, verified SHA-256, backed up to `/opt/roxifile-releases/166e89f/previous/roxifile-rust`, installed atomically, pruned superseded `c56d176` backup (kept `166e89f` `141M` + `6d64c9f` `5.3M`; `/opt`: `620G / 610G / 11G` free). Migration #132 (`2026_12_30_000002_create_mobile_music_taste_signals`) applied in batch `16` (`ran=132 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`), `6/6` RoxiFile services `RUNNING` (`roxifile-web` pid `203496`, `roxifile-worker` pid `203500`, `roxifile-scheduler` pid `203505`, `roxifile-telegram-supervisor` pid `203508`; `altr-tunnel` pid `47877` & `valkey-tls-proxy` pid `113` untouched). Local (`127.0.0.1:8000`) and public HTTPS returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/api/v1/openapi.json` (contains `"/media/recommendations"` & `"/media/recommendations/taste-signals"`), and `401` on `/api/v1/{media/recommendations,sync/playback,media/playlists,sharing/incoming}`.
  - **`nl-jamasb` (`https://roxifile.roxivia.ir`, `155.117.6.22`):** streamed via `gzip`, verified SHA-256, backed up to `/opt/roxifile-releases/166e89f/previous/roxifile-rust`, installed atomically (`/dev/vda1`: `40G / 9.5G / 28G` free). Migration #132 applied in batch `2` (`ran=132 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`, spool budget not yet initialized), `postgresql`/`redis-server`/`caddy`/`roxifile-web`/`roxifile-worker`/`roxifile-scheduler` all `active` (`roxifile-telegram-supervisor` intentionally `inactive`/`disabled`). Loopback (`127.0.0.1:8001`), Caddy (`155.117.6.22:8000` incl. `Host: evil.example` → `400`), and public HTTPS returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/api/v1/openapi.json` (contains `"/media/recommendations"` & `"/media/recommendations/taste-signals"`), and `401` on `/api/v1/{media/recommendations,sync/playback,media/playlists,sharing/incoming}`.
- **Open live gates:** live multi-account (`>=3` peers) collaborative recommendation QA, and physical Android playback/RTL/TalkBack hardware QA.

Live deployment on `Roxi` (2026-12-30, commit `c56d176` above `dc061d1`, binary-only + migration #131). **Stage 5 (`ROXI-MOBILE`) M3 — Four-Path Sharing Delivery (`ROXI-MOBILE.11`), Mobile Sharing & Workspaces (`ROXI-MOBILE.12`), and Collaborative/Discover Playlists & Cross-Device Playback Sync (`ROXI-MOBILE.13`):**
- **Backend REST API v1 parity & migration #131:** added native `tx.schema()` migration `2026_12_30_000001_create_media_playback_sync_state.rs` (`media_playback_sync_state` with FK cascades/null-on-delete and named checks for position, revision, and JSON array length), cleanup inside `identity/actions/trust.rs::hard_delete_account`, `src/domains/media/{dto,actions}/playback_sync.rs` (optimistic `expected_revision` `409` fencing and canonical `ROXIF001` `422` exclusion aligned with `dossier.rs`), expanded `ALLOWED_SCOPES` in `identity/dto/api_tokens.rs` (`9 -> 14`: added `sharing:write`, `workspaces:write`, `media:read`, `media:write`, `sync:write`), created domain-owned Bearer adapters `src/domains/sharing/http/handlers/api_v1.rs` and `src/domains/media/http/handlers/api_v1.rs` (`#[validate(anyone)]` + `ValidRequest` + `require_api_scope`, zero adapter SQL), mounted routes in `src/routes/api.rs`, refactored `openapi()` to `serde_json::Map` (avoiding macro recursion limit), and added `bearer_api_v1_sharing_workspaces_playlists_and_playback_sync_end_to_end` in `tests/api_v1_and_webhooks.rs`.
- **Shared Rust mobile core (`crates/roxifile-mobile-core`):** added `src/sharing.rs` (`ShareDeliveryPath`, `plan_four_path_share` with Android Doze / iOS foreground-only scope notes and `AUTH_KEY_DUPLICATED` prevention, `roxifile://channel?peer=...&msg=...[&title=...]` builder/parser), additive SQLite `sync_cursor_state` + `remote_catalog_mirror` tables & sync/playback reconciliation (`load_sync_cursor`, `apply_remote_sync_delta`, `list_remote_catalog_mirror`, `reconcile_playback_resume`, `mark_playback_revision`) in `catalog.rs` (cleared on `disconnect_server_link` without touching local drives), UniFFI exports in `ffi.rs` (regenerated `roxifile_mobile_core.kt` `208K`), and 2 new tests in `tests/mtproto_and_ffi.rs`.
- **Android native app (`clients/android-agent`, `versionCode = 3`, `versionName = "0.3.0"`):** added `ServerApiModels.kt`, expanded `RoxiServerApiClient.kt` (full Sharing/Requests/Grants/Workspaces/Playlists/Discover/Sync/Playback methods + `ApiConflictException`), wired `MobileCoreGateway.kt`/`UniFfiMobileCoreGateway.kt`, `RoxiAppState.kt`, `RoxiAppViewModel.kt` (injectable `readSecret` for pure-JVM testing, `suspend` `withModeBToken`, `roxifile://channel` URI routing), `ShareItemSheet.kt`, `SharingWorkspacesSheet.kt`, updated `FilesScreen.kt`, `MusicScreen.kt` (`Tracks`/`Playlists`/`Discover`/`Queue`, cloud collaborative playlists, follow/like, `Copy OK` badge, per-track Share), `SettingsScreen.kt` (Cross-Device Sync metrics + `Sync Now` + `Sharing & Workspaces`), `RoxiFileApp.kt`, `MainActivity.kt`, `AndroidManifest.xml` (`roxifile://channel`), full EN/FA strings (`AppLocale.kt`), and `SharingWorkspacesSyncTest.kt` (loopback `java.net.ServerSocket` + live UniFFI).
- **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`1m 25s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`1m 38s`), `cargo test --locked -p roxifile-mobile-core` **13/13** (`mobile_core` **4/4** in `19.43s`, `mtproto_and_ffi` **8/8** in `30.07s`, `roxif001_interop` **1/1** in `19.87s`), backend suites **29/29** (`api_v1_and_webhooks` **5/5** in `3.47s`, `media_playlists` **4/4** in `0.81s`, `sharing_grants` **5/5** in `0.60s`, `sharing_workspaces` **5/5** in `0.65s`, `trust_and_privacy` **10/10** in `1.47s`), `build-apk.sh` native cross-compiles + `uniffi-bindgen` + `gradle assembleDebug testDebugUnitTest --no-daemon` **PASSED** (`app-arm64-v8a-debug.apk` `40M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,654,280 B`; `app-armeabi-v7a-debug.apk` `36M` bundling `4,623,380 B` + `7,033,572 B`; JVM/UniFFI **17/17**: `LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `SharingWorkspacesSyncTest` **3/3**, `UniFfiMobileCoreTest` **2/2**).
- **Live `Roxi` deploy (`c56d176`):** release binary built with `--features grammers-client` (`141M`, max `GLIBC_2.39`, SHA-256 `c0d43a6778c9f7cbf71b0488dc2491c3e291533f9e2e35d0bc9f2183a37f13f0`), streamed losslessly via `gzip`, verified, backed up to `/opt/roxifile-releases/c56d176/previous/roxifile-rust`, and installed atomically (pruned superseded `f57b99b` backup; kept `6d64c9f` `5.3M` + `c56d176` `140M`; `df -h /opt`: `620G / 616G / 3.8G` free on shared host overlay). Migration #131 (`2026_12_30_000001_create_media_playback_sync_state`) applied in batch `15` (`ran=131 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`), `6/6` RoxiFile services `RUNNING` (`altr-tunnel` pid `47877` and `valkey-tls-proxy` pid `113` untouched). Local (`127.0.0.1:8000`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, `/api/v1/openapi.json` (contains `"/sync/playback"`, `"/media/playlists/discover"`, `"/sharing/links/{id}/save"`), and `401` on `/api/v1/sync/playback`, `/api/v1/media/playlists`, `/api/v1/sharing/incoming`.
- **Open live gates:** live multi-device API v1 `rxk_*` sync/sharing/playlist QA, physical two-device Wi-Fi LAN transfer soak, Bluetooth/EQ/camera backup/RTL/TalkBack QA, and real Telegram MTProto login.

Committed & pushed on `main` (`dc061d1` above `85aa100`, 21 files, 2026-12-30). **Stage 5 (`ROXI-MOBILE`) M2 Close (`ROXI-MOBILE.09`) & M3 Start (`ROXI-MOBILE.10`) — Unified Encrypted Direct LAN P2P & Optional Mode B Server Connect:** added `crates/roxifile-mobile-core/src/lan_p2p.rs` (reusing `roxifile_mesh_core::confined_fs::{ConfinedRoot, RootRegistry}`, `lan_discovery::detect_lan_ip_hint`, and `protocol::{ActiveTickets, LanReceiverHandle, LanSendRequest, send_file_over_lan, start_lan_receiver}` with 32-byte URL-safe tickets, 2-thread Tokio receiver runtime, and confined `inbox_dir`), wired `pub mod lan_p2p;` in `lib.rs`, exported `FfiLanReceiverInfo`, `FfiLanTransferOutcome`, `MobileLanReceiverHandle`, `lan_detect_ip_hint()`, and `lan_send_file_direct(...)` in `ffi.rs`, added `direct_lan_p2p_encrypted_transfer_roundtrip_and_bad_ticket_rejection` in `tests/mtproto_and_ffi.rs`, and regenerated `roxifile_mobile_core.kt` (`182K`). On Android: implemented `com.roxifile.mobile.mesh.LanTransferLinkParser` (`roxifile://lan?addr=<host>:<port>&id=<transferId>&secret=<base64url>` IPv4/bracketed-IPv6 parser, validator, and `secret=[REDACTED]` log redactor), `com.roxifile.mobile.server.RoxiServerApiClient` (JDK `HttpURLConnection` REST API v1 client enforcing `https://` for public hosts and `http://` only for localhost/RFC1918/`.local`, rejecting userinfo, requiring `rxk_` token prefix len 12..256, probing `/api/v1/openapi.json`, `/files`, `/directories`, `/connections`, `/sharing/links`, `/workspaces`, and `/sync/changes?since=0&limit=50`, failing closed on `401` and tracking partial `grantedScopes`/`deniedScopes` on `403`), extended `MobileCoreGateway.kt`/`UniFfiMobileCoreGateway.kt` (64 KiB SAF chunk staging in `cacheDir/lan-send-stage` + SHA-256 + `finally` cleanup), `AppLocale.kt` (EN/FA `lan*` & Mode B `settings*` strings), `RoxiAppState.kt` (`DirectLanUiState`, `ServerCloudUiState`), `RoxiAppViewModel.kt` (`MODE_B_TOKEN_ALIAS = "roxi_mode_b_api_token"`, `connectModeBServer`, `refreshModeBSnapshot`, keystore-erasing non-destructive `disconnectServerLink`, `activeLanReceiver` lifecycle stopped on `onCleared()`, `MESH_LAN_TRANSFER` budget gate, canonical inbox containment check, `roxifile://lan` deep-link & QR routing), `DrivesScreen.kt` (`DirectLanP2pCard` with honest Android Doze / iOS foreground-only scope note preserving server-paired Mesh controls), `SettingsScreen.kt` (Mode B connect form, scope pills, Refresh & Disconnect to Standalone), `RoxiFileApp.kt`, `MainActivity.kt` (`OpenDocument` sender launcher), and `AndroidManifest.xml` (`roxifile://lan` intent filter). Added `ServerModeBAndLanP2pTest.kt` (loopback `java.net.ServerSocket` + real UniFFI LAN round-trip; replaced `com.sun.net.httpserver.HttpServer` hidden by `android.jar`). Zero backend web/PostgreSQL/live `Roxi` changes. **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`2.60s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`0.32s`), `cargo test --locked -p roxifile-mobile-core` **11/11** (`mobile_core` **4/4** in `17.91s`, `mtproto_and_ffi` **6/6** in `23.60s`, `roxif001_interop` **1/1** in `14.18s`), `./clients/android-agent/build-apk.sh` **PASSED** (`app-arm64-v8a-debug.apk` `44M` bundling `libroxifile_mesh_android.so` `6,674,552 B` + `libroxifile_mobile_core.so` `9,563,344 B`; `app-armeabi-v7a-debug.apk` `38M` bundling `4,623,380 B` + `6,972,248 B`), and `gradle -p clients/android-agent testDebugUnitTest --no-daemon` **14/14** (`LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `RoxiAppStateTest` **1/1**, `ServerModeBAndLanP2pTest` **3/3**, `UniFfiMobileCoreTest` **2/2**). **Open live gates:** physical two-device Wi-Fi LAN transfer soak, live `Roxi` API v1 `rxk_*` token sign-in QA, Bluetooth/EQ/camera backup/RTL/TalkBack hardware QA, and real Telegram MTProto account sign-in.

Committed & pushed on `main` (`85aa100` above `2812736`, 32 files, 2026-12-30). **Stage 5 (`ROXI-MOBILE`) M2 Package B — Media3 Background Music Player (`ROXI-MOBILE.07`), Gallery & Opt-In Camera Backup, and On-Device `ROXIF001` Vault UX (`ROXI-MOBILE.08`):** extended `crates/roxifile-mobile-core/src/{catalog,ffi}.rs` with `delete_playlist`, `FfiStreamEncryptedFile`, `vault_verify_unlock`, `vault_encrypt_file_path`, and `vault_decrypt_file_path` (bounded 1 MiB chunk RAM, cleans up partial output on failure), regenerated `roxifile_mobile_core.kt` (`164K`), and added `FOREGROUND_SERVICE_MEDIA_PLAYBACK` + `RoxiPlaybackService` in `AndroidManifest.xml`. Implemented `com.roxifile.mobile.media` (`MusicPlayerModels.kt` + `QueueNavigator`, `RoxiPlaybackService.kt` Media3 `MediaSessionService` with becoming-noisy pause, crossfade volume ramp & safe 5-band `Equalizer`, `RoxiMusicController.kt` replacing `MediaPlayerFoundation.kt` with queue/shuffle/repeat/speed/EQ/crossfade/durable resume), `MusicScreen.kt` (`Tracks` / `Playlists` / `Queue`, inline ratings, favorite, play counts, SAF audio folder sync, offline playlist pinning under Rust `OFFLINE_PLAYLIST_SYNC` budget), `NowPlayingSheet.kt`, and upgraded mini-player strip in `RoxiFileApp.kt`. Implemented `com.roxifile.mobile.gallery` (`LocalThumbnailLoader.kt` bounded 16 MiB `LruCache` strictly refusing `isProtected` items, `CameraBackupConfig.kt` with opt-in default-OFF `CameraBackupPolicy`, `CameraBackupPlanner` SHA-256 dedup & `CameraBackupWorker` gated by Rust `CAMERA_BACKUP` budget), `com.roxifile.mobile.vault` (`LocalVaultStore.kt` storing ONLY public envelopes in `noBackupFilesDir`, canonical `roxifile-recovery-v1` JSON encoder/decoder & zeroized `VaultUnlockedSession`), upgraded `GalleryScreen.kt` (filter chips, collapsible Camera Backup card, date-grouped thumbnails, pinch/double-tap zoom lightbox), `VaultSheet.kt` (irreversible-loss warning, create/unlock via password or Recovery Kit, streaming encrypt/export decrypt, rotated Recovery Kit export saving new envelope back to `LocalVaultStore`, change password), full EN/FA & RTL/LTR strings (`AppLocale.kt`), and `MainActivity.kt` launchers (`CreateDocument`/`OpenDocument`/`OpenDocumentTree`). Added `testImplementation("org.json:json:20240303")` and fixed a real Recovery Kit rotation mismatch bug caught by `MusicGalleryVaultLogicTest` (`exportRecoveryKit()` now persists the rotated `envelope` returned by Rust `create_recovery_kit`). Zero backend web/PostgreSQL/live `Roxi` changes. **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`3.08s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`0.33s`), `cargo test --locked -p roxifile-mobile-core` **10/10** (`mobile_core` **4/4** in `19.30s`, `mtproto_and_ffi` **5/5** in `24.79s`, `roxif001_interop` **1/1** in `16.66s`), `./clients/android-agent/build-apk.sh` **PASSED** (`app-arm64-v8a-debug.apk` `39M` bundling `libroxifile_mesh_android.so` `6.4M` + `libroxifile_mobile_core.so` `4.5M`; `app-armeabi-v7a-debug.apk` `35M` bundling `4.4M` + `3.2M`), and `gradle -p clients/android-agent testDebugUnitTest --no-daemon` **11/11** (`LocalizationAndFormatTest` **5/5**, `MusicGalleryVaultLogicTest` **3/3**, `RoxiAppStateTest` **1/1**, `UniFfiMobileCoreTest` **2/2**). **Open live gates:** physical Android hardware Bluetooth/lock-screen playback, hardware 5-band EQ, camera backup soak, RTL/TalkBack UI QA, and real Telegram MTProto account sign-in.

Committed & pushed on `main` (`2812736` above `7f54a91`, 2026-12-30). **Stage 5 (`ROXI-MOBILE`) M2 Package A — Standalone Local-First Android Shell (`ROXI-MOBILE.05` + `ROXI-MOBILE.06`):** evolved `clients/android-agent/` into a native **Kotlin + Jetpack Compose + Material 3 + Media3** app (zero WebView; `org.jetbrains.kotlin.plugin.compose` `2.0.21`, Compose BOM `2024.12.01`, Media3 `1.5.1`, `versionCode = 2`, `versionName = "0.2.0"`) bound directly to `crates/roxifile-mobile-core` typed `uniffi 0.33.0` Kotlin bindings (`roxifile_mobile_core.kt`), while preserving all existing Mesh P2P agent flows (`roxifile://pair` deep links, QR scan, SAF confinement, `MeshPowerWorker`, `MeshTransferForegroundService`). Extended `crates/roxifile-mobile-core/src/{catalog,ffi}.rs` with `delete_folder`, `rename_item`, `set_item_trashed`, and `delete_item` (plus renamed `FfiError` fields from `message` → `detail` to eliminate Kotlin `Throwable.message` collision). Updated `clients/android-agent/build-apk.sh` (auto Java 21, compiles both `roxifile-mesh-android` and `roxifile-mobile-core` for `arm64-v8a` & `armeabi-v7a`, runs `uniffi-bindgen`, and forwards `HTTPS_PROXY` env vars dynamically to Gradle) and `proguard-rules.pro`. Implemented `com.roxifile.mobile.{core,i18n,state,ui}`: hardware-backed `AndroidSecretKeystore` (`AES/GCM/NoPadding` in `noBackupFilesDir`, `allowBackup="false"`, zero plaintext secrets in SQLite/SharedPreferences), `MobileCoreGateway`/`UniFfiMobileCoreGateway` (64 KiB streaming SAF import + SHA-256 offline cache verification & SAF folder indexing), `MediaPlayerFoundation` (Media3 `ExoPlayer` lifecycle), full EN/FA & RTL/LTR localization (`AppLocale.kt`, `Formatters.kt` with proxy credential masking and least-privilege drive ordering), `RoxiTheme` (light/dark/system Material 3), zero-account standalone `OnboardingScreen`, 5-tab `RoxiFileApp` (`FilesScreen`, `MusicScreen`, `GalleryScreen`, `DrivesScreen` with Direct Telegram Drives + honest `"RoxiFile Mobile"` trust disclosures & Mesh P2P tab, `SettingsScreen` with offline cache reconcile & non-destructive Mode B disconnect), and removed obsolete `res/layout/activity_main.xml`. Zero backend web/PostgreSQL/live `Roxi` changes. **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `cargo clippy --locked --workspace --all-targets -- -D warnings` OK (`2.57s`), `cargo clippy --locked --all-targets --features grammers-client -- -D warnings` OK (`0.31s`), `cargo test --locked -p roxifile-mobile-core` **10/10** (`mobile_core` **4/4** in `19.89s`, `mtproto_and_ffi` **5/5** in `14.27s`, `roxif001_interop` **1/1** in `16.30s`), `./clients/android-agent/build-apk.sh` **PASSED** (`app-arm64-v8a-debug.apk` `35M` bundling `libroxifile_mesh_android.so` `6.4M` + `libroxifile_mobile_core.so` `4.5M`; `app-armeabi-v7a-debug.apk` `32M` bundling `libroxifile_mesh_android.so` `4.5M` + `libroxifile_mobile_core.so` `3.2M`), and `gradle -p clients/android-agent testDebugUnitTest --no-daemon` **8/8** (`LocalizationAndFormatTest` **5/5**, `RoxiAppStateTest` **1/1**, `UniFfiMobileCoreTest` **2/2** calling real JNA/UniFFI `libroxifile_mobile_core.so` incl. `ROXIF001` Vault round-trip). **Open live gates:** physical Android device UI/RTL/TalkBack QA and real Telegram MTProto account sign-in on hardware.

Committed & pushed on `main` (`7f54a91` above `90e8516`, 2026-12-30). **Stage 5 (`ROXI-MOBILE`) M1 Package B — On-Device `grammers-client` MTProto (`ROXI-MOBILE.02`) & Typed UniFFI Bindings (`ROXI-MOBILE.01`):** updated `crates/roxifile-mobile-core/Cargo.toml` (`cdylib`/`staticlib`/`rlib`, `mtproto` feature with `grammers-client = 0.12.0` + `grammers-session = 0.12.0`, `bindgen-cli` feature with `uniffi = 0.33.0`, `tokio`, `url`); implemented `crates/roxifile-mobile-core/src/mtproto.rs` (`SessionKeystore`, `MemoryKeystore`, `SealedFileKeystore` with `0600` AES-256-GCM sealing, `MobileProxyRoute` with redacted `Debug`, loopback `LocalHttpConnectBridge` SOCKS5 → HTTP CONNECT with Basic auth, `MobileSession` enforcing `"RoxiFile Mobile"` / `roxifile-mobile-session-v1` to block `"RoxiFile Web"` snapshots & prevent `AUTH_KEY_DUPLICATED`, and `MobileMtprotoClient` whose `sign_out` always wipes local keystore and distinguishes `RemotelySignedOut` vs `LocalOnlyUnconfirmed`); implemented strongly-typed UniFFI exports (`ffi.rs`, `src/bin/uniffi-bindgen.rs`, `uniffi::setup_scaffolding!()` in `lib.rs`, `MobileCoreHandle` guarded by `Mutex<MobileCore>`, top-level Vault/Recovery/Metadata/Proxy helpers); added `tests/mtproto_and_ffi.rs` (`5/5` incl. real authenticated loopback HTTP CONNECT tunnel test and full UniFFI handle/vault round-trip); and recorded the owner's **`ROXI-MOBILE.05` UI stack decision: Android-first Native (Kotlin + Jetpack Compose + Media3)** in `docs/MOBILE-AND-PRODUCT.md`. **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `uniffi-bindgen` generated `roxifile_mobile_core.kt` (`155K`), `roxifile_mobile_core.swift` (`121K`), `roxifile_mobile_coreFFI.h` (`50K`), and `roxifile_mobile_coreFFI.modulemap` (`156 B`), `cargo clippy --workspace --all-targets -- -D warnings` OK (`1m 32s`), `cargo clippy --all-targets --features grammers-client -- -D warnings` OK (`0.42s`), and `cargo test -p roxifile-mobile-core` **10/10** (`mobile_core` **4/4** in `17.57s`, `mtproto_and_ffi` **5/5** in `15.81s`, `roxif001_interop` **1/1** in `15.84s`). Zero backend web/migration changes; live real-account Telegram MTProto login on physical Android hardware remains a release QA gate.

Committed & pushed on `main` (`90e8516` above `57f28ab`, 2026-12-30). **Stage 5 (`ROXI-MOBILE`) M1 Package A — Shared Rust Mobile Core (`crates/roxifile-mobile-core`):** registered `crates/roxifile-mobile-core` in workspace `Cargo.toml` (`rusqlite 0.44` bundled, `ring`, `sha2`, `base64`, `getrandom`, `zeroize`, `serde`, `thiserror`) re-exporting `roxifile_core` and `roxifile_mesh_core` under the `MobileCore` facade; implemented 100% wire-compatible native Rust `ROXIF001` Vault, Recovery Kit (`roxifile-recovery-v1`), `MetadataEnvelope` v1, and bounded-RAM streaming encryption/decryption (`crates/roxifile-mobile-core/src/vault.rs`, `ROXI-MOBILE.03`, with redacted `Debug` & `Drop` zeroization); added battery/Doze/memory budgets with honest iOS `MeshBackgroundHost` block (`budget.rs`) and unified incremental SHA-256 offline cache (`offline_cache.rs`, `File`/`MusicTrack`/`GalleryMedia`, atomic `sync_all()` + rename, LRU unpinned-only eviction, corruption quarantine, `reconcile()`, `ROXI-MOBILE.04`); and implemented the WAL SQLite local-first catalog (`catalog.rs`, 8 tables, `keystore_alias` validation rejecting raw secrets, `is_protected = 0` plaintext search isolation, non-destructive Mode B `disconnect_server_link()`). Zero backend web routes, PostgreSQL migrations, or live `Roxi` changes (`Roxi` read-only health check passed: `6/6` services `RUNNING`, `ran=130 pending=0`, `spool:audit-orphans: 0`, local & public `/up`, `/api/ready`, `/api/version` all `200`). **Local verification:** `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, `cargo clippy --workspace --all-targets -- -D warnings` OK (`1m 30s`), `cargo clippy --all-targets --features grammers-client -- -D warnings` OK (`1m 22s`), `cargo test -p roxifile-mobile-core` **5/5** (`mobile_core` **4/4** in `18.45s`, bidirectional real Node.js `roxif001-crypto.ts` ↔ Rust `roxif001_interop` **1/1** in `14.53s` covering both `connection` and `managed_drive` scopes, `0 B` and `1.2 MiB` streaming, recovery kit, and metadata), and sibling crate tests **44/44** (`roxifile-core` **10/10**, `roxifile-mesh-android` **5/5**, `roxifile-mesh-core` **28/28** + `two_peer_zero_server_bandwidth` **1/1**).

Live deployment on `Roxi` (2026-12-30, commit `6d64c9f` above `c2b0bfe`). Shipped **Dead Frontend Cleanup, Final Production `<AppSelect>` & `Roxi` Container Cleanup (frontend-only, zero migrations):** reclaimed **609 MiB** inside the 15 GB `Roxi` container (`/opt/roxifile-releases`: `735M -> 150M`, removed 8 obsolete backups `d1b3d15`, `2f84d33`, `91d89e5`, `946ccdd`, `2ae01b3`, `2ff6560`, `e8a862c`, `3915216` while keeping `f57b99b` latest binary backup & `6d64c9f` latest frontend backup after pruning superseded `9bdb39d`; removed unused `/opt/roxifile-rust` clone `24M`; `/opt` reduced from `1.8G` to `~1.1G`). Deleted 7 dead Dec 6 prototype components (`GalleryLibrary.tsx`, `GalleryThumbnail.tsx`, `GalleryViewer.tsx`, `gallery-state.ts` + empty `components/gallery/`, `MusicLibrary.tsx`, `SharingPanel.tsx`, `WorkspacePanel.tsx`; kept `sharing-state.ts`), obsolete `tests/frontend/music-fixture/` harness (`music-browser.mjs`, `gallery-browser-checks.mjs`, `gallery-media-fixture.mjs`, `sharing-browser-checks.mjs`, `gallery-state.test.ts`, plus unused `runDesignUXAudit` from `ux-audit-browser.mjs`), 7 zero-reference shadcn UI files (`alert.tsx`, `card.tsx`, `icon.tsx`, `navigation-menu.tsx`, `placeholder-pattern.tsx`, `toggle-group.tsx`, `toggle.tsx`), and `reduced-motion.ts` (`reduced-motion.test.ts`). Replaced the last 2 visible raw `<select>` controls in production (`resources/js/components/sharing/EncryptedGrantsPanel.tsx`, `#encrypted-grant-file` & `#encrypted-grant-recipient`) with `<AppSelect>` and updated `tests/frontend/file-manager-browser.mjs` to use `pickSelect`; only the intentional `opacity-0` native OS mobile country-picker `<select>` overlay remains in `TelegramPhoneInput.tsx:96`. **Local verification:** `grep -rn "<select" resources/js/` (only `TelegramPhoneInput.tsx:96`), `bash scripts/check-domain-layout.sh` OK, `vp check` (`255` formatted, `0` warnings/errors in `238` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **209/209** (`0` failed, `0` skipped), `vite build` (`1.37s`; deploy rebuild `1.14s`, `app-Dl0UmQFO.css` `204.91 kB` `-14.25 kB`, `app-BtzOL5Bp.js` `851.95 kB`, `manifest.json` `22.23 kB`), `node tests/frontend/file-manager-browser.mjs` **PASS** (full suite incl. `EncryptedGrantsPanel` `<AppSelect>`, **92** production UX combinations, and **19** Persian reviews), and `node tests/frontend/transfer-manager-browser.mjs` **PASS**. **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/6d64c9f/previous/public`, swapped atomically, restarted `roxifile-web` only (`pid 170633`; `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched), and pruned superseded `/opt/roxifile-releases/9bdb39d` (`f57b99b` `144M` + `6d64c9f` `5.3M` kept). `migrate:status`: `ran=130 pending=0` (batch 14); `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`. Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files`, `/music`, `/gallery`, & `/sharing`; public SHA-256 matched local build on `build/manifest.json` (`b125673d6cfde831a5e9e7d338b83cf5b4e85003d40ada5e1a8e5989a8175367`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-BtzOL5Bp.js` (`bfebfd9b87b5736cfd661e6f426c3881b86ea2ef0f0d52af124ec4716d12834f`), and `build/assets/app-Dl0UmQFO.css` (`d044612df17a81ce0537eea1b1b588e2adcbaa5a8a0daf4a5a834fce6ac8b39a`).

Live deployment on `Roxi` (2026-12-30, commit `9bdb39d` above `f1b9e2e`). Shipped **File Manager Modals, Previews, Properties, Versions, Folder Picker & Deletion Receipts UI/UX Overhaul — Phase 5 (frontend-only, zero migrations):** upgraded `Modal` (`size: 'sm' | 'md' | 'lg'`, solid `bg-card`, header bar with icon-only dismiss button), `BulkMetadataForm` (info banner, `<Input>`, styled checkbox), and `purge`/error callouts in `resources/js/pages/Files/Index.tsx`; overhauled `resources/js/components/file-manager/FilePreview.tsx` (replaced raw `<select>` with `<AppSelect>`, `<CatalogIcon>` identity card, `BIGINT`-safe human sizes + progress bar, cinema stages for image/video, framed audio/text/emerald E2EE cards, `<Button>` actions), `PdfPreview.tsx` (rounded toolbar strip with icons, pills, `<Spinner />`, preserving `hidden` on `<canvas>` parent), `DocumentPreview.tsx` (disclaimer banner, `<Spinner />`, framed `<pre>`), `FileProperties.tsx` (`<CatalogIcon>` header + provider/encryption badges, one-click SHA-256 copy, structured `<dl>` card, `<Input>` metadata rows preserving `dir="auto"`/`dir="ltr"`/no-`dir` contracts), `FileVersions.tsx` (timeline cards with highlighted current version, human sizes, contiguous `Current version: X / 100`, framed replacement section keeping `<AppSelect>`), `DestinationPicker.tsx` (pill breadcrumbs with `Home`/`ChevronRight`, Lucide `Folder` rows replacing `📁`, empty/loading/error states, `<Button>` footer), and `DeletionRequests.tsx` (collapsible card, semantic `<Badge>` states, human sizes); and removed the `📁` prefix from 6 selectors across `tests/frontend/file-manager-browser.mjs` and `tests/frontend/file-manager-e2e.mjs`. **Local verification:** `vp check` (`282` formatted, `0` warnings/errors in `263` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **214/214** (`0` failed, `0` skipped), `vite build` (`1.33s`; deploy rebuild `1.66s`, `app-BMH1tXwS.css` `219.16 kB`, `app-HpLhgv_v.js` `851.95 kB`, `manifest.json` `22.23 kB`), `node tests/frontend/file-manager-browser.mjs` **PASS** (full suite incl. DestinationPicker, Properties, Bulk metadata, Preview text/image/audio/video/PDF/DOCX/ODT/extraDocs/E2EE, Versions, Deletion requests, **92** production UX combinations, and **19** Persian reviews), and `node tests/frontend/music-browser.mjs` **PASS** (incl. **24** isolated UX combinations). **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/9bdb39d/previous/public`, swapped atomically, and restarted `roxifile-web` only (`pid 163720`; `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched). `migrate:status`: `ran=130 pending=0` (batch 14); `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`; `df -h /opt`: `620G / 611G / 9.1G` free (`99%`, shared host overlay — low disk alert). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files`, `/music`, & `/gallery`; public SHA-256 matched local build on `build/manifest.json` (`4c032ff312957e7c59575b8f598d3349e73bb3e383a8ff4aeb264d06ce26e44a`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-HpLhgv_v.js` (`c2b1a53ee875a5b4a74235af0bbda0c5a9c197137083a7dd7123a3475bf4aefd`), and `build/assets/app-BMH1tXwS.css` (`93c6af4b35d8c49f82f0a7e26719f930ad51238f62312d9494fb25a04f9fead4`).

Live deployment on `Roxi` (2026-12-30, commit `3915216` above `ed55242`). Shipped **Gallery UI/UX Overhaul — Phase 4 (frontend-only, zero migrations):** added `GalleryDensity` and `normalizeGalleryDensity` in `resources/js/lib/gallery-helpers.ts` (unit test in `tests/frontend/gallery-helpers.test.ts`); overhauled `resources/js/pages/Gallery/Index.tsx` with server pagination (`roxifile.gallery.per_page`), `IntersectionObserver` infinite scroll (`loadMoreGallery` using `appendUniqueById` with empty/error auto-load pause) and collapsible `<PaginationBar>`, `<AppSelect>` replacements for raw `<select>` controls, Cozy/Compact density toggle (`roxifile.gallery.density`), elevated header (`IconBadge`, pill `<nav>`, rounded filter bar with leading search icon), date-group count badges, polished media/album cards (preserving the tile `<button>` as first button inside `article[data-gallery-item]`), dark gradient video tiles with frosted Play badge, and cinema-grade zoomable lightbox viewer (`bg-zinc-950/95`, `ZoomIn`/`ZoomOut` + click-to-zoom, inline favorite toggle, floating Prev/Next, crisp `bg-card` `data-gallery-metadata-panel`); fixed the pre-existing `TelegramTrustDisclosures.tsx` (`data-connection-reason` on `TelegramDisconnectGuidance`) selector; tightened `Files/Index.tsx` `[role="toolbar"]` below `360px` (`gap-0.5`, `px-1`, `max-[360px]:size-7`, `max-[360px]:mx-0` divider) to fix `320px` overflow introduced in Phase 2 (`2ae01b3`); and synced the stale `"Standard (server-searchable)"` assertion in `tests/frontend/file-manager-browser.mjs:4751` (updated in `91d89e5`). **Local verification:** `vp check` (`282` formatted, `0` warnings/errors in `263` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **214/214** (`0` failed, `0` skipped), `vite build` (`1.19s`; deploy rebuild `1.28s`, `app-D1lMiNsp.css` `217.16 kB`, `app-EsjMIl3l.js` `850.42 kB`, `manifest.json` `21.77 kB`), `node tests/frontend/file-manager-browser.mjs` **PASS** (full suite incl. 320/390/1280px toolbar & zero-shift, Telegram `data-connection-reason`, Gallery, Offline Gallery, Albums/Timeline/EXIF, focus restoration, **92** production UX combinations, and **19** Persian menu/panel reviews), and `node tests/frontend/music-browser.mjs` **PASS** (incl. Gallery/Sharing/Music design fixtures & **24** isolated UX combinations). **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/3915216/previous/public`, swapped atomically, and restarted `roxifile-web` only (`roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched). `migrate:status`: `ran=130 pending=0` (batch 14); `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`; `df -h /opt`: `620G / 577G / 44G` free (`94%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files`, `/music`, & `/gallery`; public SHA-256 matched local build on `build/manifest.json` (`3b9f411673f34c0909e007812ed585b8a762222432892b9563f45c9ca847a221`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-EsjMIl3l.js` (`2d75404c313abc7a3529aaa587f336eec37796077f07d184d2f4801e8a1ca0bc`), and `build/assets/app-D1lMiNsp.css` (`0ddb21d91ccdbc37557172f80b265fdeeb2f141ea4130eec667d3db1f0a94a2f`).

Live deployment on `Roxi` (2026-12-29, commit `e8a862c` above `a04ba36`). Shipped **Transfers UI/UX Redesign — Phase 3 (frontend-only, zero migrations):** added pure helpers (`resources/js/lib/transfer-ui-helpers.ts`: `inferTransferMime`, `transferToneForState`, `transferProgressPercent`, `sumBigIntRates`) with unit tests (`tests/frontend/transfer-ui-helpers.test.ts`); redesigned `resources/js/components/transfers/TransferManager.tsx` (`h-10` opaque `bg-card` dock with hairline progress bar, live pulse dot, aggregate speed pill, `All verified` hint, sticky drawer header, gradient visual overall-progress bar + `sr-only` `<progress>`, pill-framed `DualProgress`, `<CatalogIcon>` upload/queue/download cards with instant `dark:border-*` semantic borders without `transition-colors` lag, sibling section count badges outside `<h3>`, polished technical details & empty states while preserving all exact browser test selectors); and upgraded `/storage-network?tab=transfers` (`CrossProviderTransferPanel.tsx` & `StorageNetwork/Index.tsx` Direct P2P/LAN section) with `IconBadge` headers, active/completed/failed summary pills, elevated capability/form/source-destination cards, and live progress bars. **Local verification:** `vp check` (`282` formatted, `0` errors/warnings in `263` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **213/213** (`0` skipped), `vite build` (`1.15s`), `node tests/frontend/transfer-manager-browser.mjs` **PASS** (full suite incl. dual-progress, measured downloads, managed/recipient drives, retry countdown, notifications, offline & 507 recovery, dark/light contrast, process restart, RTL/mobile), `node tests/frontend/music-browser.mjs` **PASS** (incl. persistent `[data-transfer-slot]` & 24 UX combinations), and headless Firefox 162.0.2 active-dock check on `/files` (`177 MB -> 207 MB`, `29.9%` CPU @6.0s; run before removing `transition-colors` from cards). **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/e8a862c/previous/public`, swapped atomically, and restarted `roxifile-web` only (`roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched). `migrate:status`: `ran=130 pending=0`; `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`; `df -h /opt`: `620G / 584G / 36G` free (`95%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files`, `/music`, & `/storage-network`; public SHA-256 matched local build on `build/manifest.json` (`181edfda48bd8259b2bea0b13e49f156dcbf110fa193b378c9c5199872da20ee`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-BAp3fnVu.js` (`1b765f12f9365b2c97f4077a7be3f725bc9419099d89da1c86538d0ce6592848`), and `build/assets/app-DbzYGCiO.css` (`3abf1030b96f5bcb59bdb3f9a377185063659148a9a3caa1de2864958dce56a1`).

Live deployment on `Roxi` (2026-12-29, commit `2ff6560` above `7d0b8dc`). Shipped **Firefox OOM Crash Hotfix & Music/Files UX Polish (frontend-only, zero migrations):** fixed the critical Firefox slow-script freeze & OOM memory explosion (`423 MB -> 1,850 MB` and `420 MB -> 1,888 MB` in ~3s on `/files`) caused by `MusicPlayback.tsx`'s `MutationObserver` re-triggering on HTML `document.title` whitespace normalization whenever a resumed/playing track had consecutive/leading/trailing whitespace or empty base title — added `normalizeDocumentTitlePart` and `isPlaybackFormattedTitle` in `resources/js/lib/media-player-engine.ts`, re-entrancy-safe `applyDocumentTitle` (`applyingTitleRef` + `observerRef.current?.takeRecords()` + canonical `document.title` readback) in `resources/js/components/music/MusicPlayback.tsx`, and unit tests in `tests/frontend/media-player-engine.test.ts`; added `autoLoadPaused` retry-loop guard in `PaginationBar.tsx`, `Files/Index.tsx`, and `Music/Index.tsx` (empty page or fetch error pauses auto-load while keeping manual `Load more` enabled); added `appendUniqueById` and `buildPageWindow` in `resources/js/lib/catalog-ui.ts`; upgraded `PaginationBar.tsx` with `IntersectionObserver` infinite scroll and collapsible caret toggle (`data-testid="pagination-caret"`, compact page-number pills, `Rows`, and `Go to page` jump form) wired into both `Music/Index.tsx` and `Files/Index.tsx` (with updated `file-manager-browser.mjs` caret step); moved `[data-focus-current-track]` (`Current track` / `قطعه فعلی`) into the main `MusicPlayerBar.tsx` strip (removing the duplicate inside `Player options`, adding `FOCUS_CURRENT_TRACK_EVENT` support for `file:*` rows in `Files/Index.tsx`); and decluttered `Music/Index.tsx` header using icon-only `<IconButton>`s (`Refresh`, `Telegram sync`, `Add audio file`/`Add tracks`/`New playlist`, preserving exact `sr-only` labels) while adding a `Quick actions` group (`Add audio file`, `Telegram sync`) in `AppShell.tsx` Music sidebar. Added unit tests in `tests/frontend/large-list-pagination.test.ts`. **Local verification:** `vp check` (`280` formatted, `0` errors/warnings in `261` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **209/209** (`0` skipped), `vite build` (`1.55s`), `node tests/frontend/music-browser.mjs` **PASS** (all Gallery, Sharing, Music playback/waveform/focus-current/pagination/RTL-dark checks + 24 UX audit combinations), and **headless Firefox 162.0.2** on `/files` (`Isolated Web Content`: double-space track `189 MB -> 207 MB`, `27.3%` CPU @6.0s; trailing-space track `118 MB -> 206 MB`, `32.7%` CPU @6.0s; normal request counts). `node tests/frontend/file-manager-browser.mjs` passed initial catalog/search/tags/quota checks then failed on an unrelated pre-existing `TelegramConnectionDetailsDialog` assertion at line `4227` (`[data-connection-reason]`). **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/2ff6560/previous/public`, swapped atomically, and restarted `roxifile-web` only (`roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched). `migrate:status`: `ran=130 pending=0`; `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`; `df -h /opt`: `620G / 599G / 22G` free (`97%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files` & `/music`; public SHA-256 matched local build on `build/manifest.json` (`065fc4699134c2e8d49c019eca9c1c6f6180c773285e32b03792f9b46b742de7`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-D3N3jcXP.js` (`ff513cdb10de9ee82cc6d5ff3f5abe9ed851dba62e3521766f9e516a88595c1b`), and `build/assets/app-GwtXrtGD.css` (`e11c93e78579f9693b582e9eb23ef28f914a2ee973873f594232764220523c6e`).

Live deployment on `Roxi` (2026-12-29, commit `2ae01b3` above `5312a70`). Shipped **File Manager Visual & UX Overhaul & Direct Audio Playback — Phase 2 (frontend-only, zero migrations):** extracted pure helpers (`resources/js/lib/file-manager-helpers.ts`), upgraded `CatalogIcon.tsx` (`sm`/`md`/`lg`, `encrypted`, PDF/spreadsheet/code/archive tints), added Finder + Google Drive-style `FileGridView.tsx` (separate Folders/Files bands, image thumbnails, ambient-palette audio cover cards with Play/Pause overlays, clean protection/offline badges) and `FileInspectorSheet.tsx` (interactive audio card with Play/Play Next/Now Playing, emerald E2EE vault card, structured metadata & action grid), added `Open in Media Player` handoff to `FilePreview.tsx`, guarded `MusicPlayback.tsx::reportPlay` against non-numeric `file:*` IDs and updated `NowPlayingDrawer.tsx` (defaults to `audio` tab for direct Files playback with bilingual Library CTAs), and overhauled `Files/Index.tsx` (elevated toolbar with responsive `Upload`/`New folder` labels, inline folder filter `lg:`+, Sort select `xl:`+ / mobile menu, category filter chips + `Play audio (N)` button inside `<header data-file-header>`, chevron pill breadcrumbs, active-audio row highlight & inline Play/Pause buttons, `Play in Media Player`/`Play next` context menu items, human-readable file types, and BigInt total-size footer while preserving all existing `data-*` selectors and zero-shift selection invariants). Added unit tests in `tests/frontend/file-manager-helpers.test.ts` (**4** tests). **Local verification:** `vp check` (`280` formatted, `0` errors/warnings in `261` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **208/208** (`0` skipped), `vite build` (`1.20s`; deploy rebuild `1.22s`). `ux-audit-browser.mjs` and `file-manager-browser.mjs` **skipped** due to host CPU load (`load average: 2.69, 3.85, 4.47`). **Live `Roxi` deploy (frontend-only):** uploaded `public/` bundle (`1.9M` tar.gz), backed up previous `public/` to `/opt/roxifile-releases/2ae01b3/previous/public`, swapped atomically, and restarted `roxifile-web` only (`roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched). `migrate:status`: `ran=130 pending=0`; `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`); supervisor `6/6` RoxiFile services `RUNNING`; `df -h /opt`: `620G / 601G / 20G` free (`97%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/files`, `/music`, & `/media/showcase`; public SHA-256 matched local build on `build/manifest.json` (`d817c01fc89ed4a9b04da4cb5a97609bb9effa4570a935103a59879453c78db5`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-DjOmyaoU.js` (`4e623e0aa84a6332abf517ef0e394cea46a8180d923b90fc2e85f77542bfdc2f`), and `build/assets/app-Bxj20_6l.css` (`3a5273925478c521f58c9974353b9d6ce5a3d20bb00c58e9960f6e90e0f86061`).

Live deployment on `Roxi` (2026-12-29, commit `f57b99b` above `5537f9b`). Shipped **Media Player Overhaul & Hybrid «معرفی موسیقی» (Music Guide / Showcase) — Phase 1:** native `tx.schema()` migration #130 (`2026_12_29_000002_create_music_dossiers_and_comments`) creating `media_track_dossiers`, `media_track_comments`, and `media_track_showcase_reactions`; models/policies (`media/models/dossier.rs`), DTOs (`media/dto/dossier.rs`), actions (`media/actions/dossier.rs`), 7 authenticated routes (`media/http/handlers/dossier.rs`), `TrackSummary` flags (`has_lyrics`, `has_dossier`, `is_public_showcase`, `comment_count`), bidirectional owner like/rating sync between `update_track_preferences` and `media_track_showcase_reactions`, `ROXIF001` `422` exclusion from public showcase & AI drafting, `ai_processing` consent gate (`403`) with Ollama + `local_template` fallback, non-owner `cover_file_id` stripping (`can_play: false`), and `DELETE /account` cleanup. Frontend adds Apple Music + Roon + Spotify-inspired `NowPlayingDrawer` (ambient artwork color wash, inline heart + 1–5 star rating, kinetic LRC/plain lyrics, story, timestamped comments, queue controls, 5-band Web Audio `BiquadFilterNode` EQ inside single `enableWaveform` graph, speed, sleep timer), `MusicShowcaseView` (`/music?view=showcase`), `TrackDossierSheet` (reader/editor, fun facts, credits, publish opt-in, AI starter draft), `StarRatingControl`, `MusicPlayerBar` quick expand/like with toast error handling (preserving `[data-music-player]` `<= 84px` & existing `data-*` selectors), `TrackCollection` micro-badges/`Play next`/`Story, lyrics & comments`, `AppShell` Music guide link, `Music/Index.tsx` wiring (`TRACK_META_UPDATED_EVENT` + quick filters), and 6 Persian error mappings (`localized-errors.ts`). **Local verification:** `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict Clippy workspace (`1m 26s`) & `--features grammers-client` (`1m 32s`) OK, `APP_ENV=testing --test-threads=1`: `media_library` **6/6** (`3.57s`), `media_playlists` **4/4** (`0.95s`), `models_relationships` **8/8** (`1.07s`), `trust_and_privacy` **10/10** (`1.46s`); `vp check` (`276` formatted, `0` errors/warnings in `257` files), `tsc --noEmit` exit `0`, `npm run test:frontend` **204/204** (`0` skipped), `vite build` (`2.66s`; deploy rebuild `1.28s`). `node tests/frontend/music-browser.mjs` **skipped** due to host CPU load (`load average: 6.09, 5.35, 3.92`). **Live `Roxi` deploy:** release binary built with `--features grammers-client` (`140M`, max `GLIBC_2.39`, SHA-256 `8653f4f288659884d5fb84f660fc91606c97bd70755789c429f7cbf641816a6b`), uploaded losslessly via `xz` (`25M` at `4.6MB/s`), decompressed & SHA-256 verified, and installed atomically at `/usr/local/bin/roxifile-rust` alongside rebuilt `public/` bundle (`1.9M` tar.gz); previous binary and `public/` backed up under `/opt/roxifile-releases/f57b99b/previous/`. Migration #130 applied in batch 14 (`1 migration ran.`; `migrate:status`: `ran=130 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 RoxiFile supervisor processes `RUNNING` (`altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and all `roximarket-*` untouched); `df -h /opt`: `620G / 601G / 20G` free (`97%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt`, and HTTP `401` on `/music`, `/media/showcase`, `/media/tracks`, & `/account/consent-center`; public SHA-256 matched local build on `build/manifest.json` (`368340da41c10129bbbfaea52c1e1374a23ce6b998f8dcf42e59f65f6a8c9ecd`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-CFcAaino.js` (`4a39bbbb8a2fa9df2d7c63990adf016101eb409b1251842dcbf7246820277e81`), and `build/assets/app-319fJ2RM.css` (`8ef9d82bee4626b08428f7e9e9a038325f94ede8fb802c6b3696fd02e8162c34`). **Next:** Phase 2 (File Manager visual & UX overhaul + direct audio playback wiring from Files).

Live deployment on `Roxi` (2026-12-29, commit `946ccdd` above `f3683a1`). Shipped `ROXI-TRUST` Package C (`ROXI-TRUST.11–.15`: versioned `consent_records` ledger with stale-version `409` & cascading revocation, OFF-by-default EN/FA Consent Center UI `?section=consent` with 5 independent 4-line cards, HMAC-SHA256 pseudonymized music-taste sharing excluding `ROXIF001` tracks while preserving non-identifiable aggregates on withdrawal, zero-privacy-penalty voluntary contributions & badges with `ROXIF001` `422` rejection, and isolated expiring AI/MCP bearer tokens `ResolvedApiToken`/`require_ai_mcp_token` with pre-grant preview, folder scoping, separate `ai_model_training` opt-in, per-call `ai_mcp_access_audit_logs`, `GET /api/v1/mcp/files`, `POST /api/v1/mcp/directories`, and `DELETE /account` cleanup across all 5 new tables). Release binary built with `--features grammers-client` (`139M`, max `GLIBC_2.39`, SHA-256 `c75107d76dc1b2be415d79db35a0a5e39034ab0257fe490dbaf609d06ac1d1e1`), uploaded losslessly via `xz` (`25M`), decompressed & SHA-256 verified, and installed atomically at `/usr/local/bin/roxifile-rust` alongside rebuilt `public/` bundle (`1.9M` tar.gz); previous binary and `public/` backed up under `/opt/roxifile-releases/946ccdd/previous/`. Migration #129 (`2026_12_29_000001_create_consent_center_and_scoped_ai_mcp`) applied in batch 13 (`1 migration ran.`; `migrate:status`: `ran=129 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 RoxiFile supervisor processes `RUNNING` (`altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and `roximarket-*` untouched); `df -h /opt`: `620G / 598G / 23G` free (`97%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `cache-control: public, max-age=3600`, `x-content-type-options: nosniff`, `Canonical` matching origin), `/api/v1/openapi.json` (contains `"/mcp/files"` & `"/mcp/directories"`), and HTTP `401` on `/account/consent-center`, `/account/security-overview`, `/account/data-export`, `/account/telegram-connections`, & `/api/v1/mcp/files`; public SHA-256 matched local build on `build/manifest.json` (`a21c114e9401834e52a29cea18c4974a90763db26f07b7f40d2c2ff9be1b8fef`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-CnXm9mOk.js` (`93acb5698e67454f8a79e2bf8530d17f6a55094a50b83f23cf75e0355fbc9855`), and `build/assets/app-BV2GAylv.css` (`c2e92a316799900a7285ce8db92a2c05aa7cb524e177d4e6fcafbba14dfce9a0`).

Live deployment on `Roxi` (2026-12-28, commit `2f84d33` above `3963584`). Shipped `ROXI-TRUST` Package B (`ROXI-TRUST.07–.10`: 3-tier least-privilege Telegram connection picker `Managed` → `Bot` → `Personal MTProto`, honest pre-login MTProto disclosure card, recognizable `RoxiFile Web` session name via `Runtime::connection_params`, safe zeroizing `RedactedSecret` + `redact_log_text` + `SessionLease` redacted `Debug`, honest remote-vs-local disconnect status `user_disconnected_remote_signed_out` / `user_disconnected_local_only` / `user_disconnected` with full local snapshot erasure, and `ROXI-TRUST.10` checklist). Release binary built with `--features grammers-client` (`138M`, max `GLIBC_2.39`, SHA-256 `8cd2ca61b6404d4aac58ba4da54a3d9295eae52587fa7f1df31b10fce9422132`), uploaded losslessly via `xz` (`25M`), decompressed & SHA-256 verified, and installed atomically at `/usr/local/bin/roxifile-rust` alongside rebuilt `public/` bundle; previous binary and `public/` backed up under `/opt/roxifile-releases/2f84d33/previous/`. Zero new migrations (`migrate:status`: `ran=128 pending=0`, batch 12 unchanged), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` pid 47877 and `valkey-tls-proxy` pid 113 untouched); `df -h /opt`: `620G / 604G / 17G` free (`98%`, shared host overlay). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `cache-control: public, max-age=3600`, `x-content-type-options: nosniff`, `Canonical` matching origin), and HTTP `401` on `/account/telegram-connections`, `/account/security-overview` & `/account/data-export`; public SHA-256 matched local build on `build/manifest.json` (`647d811834cdd17bbd497f411c65dab249a8be04d03fd245bc693f4c0998de36`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-mPaFZz4p.js` (`c875f211e5345cce10736f3217f4897ef5baa6806379884dc78b7d0a8cb50c5d`), and `build/assets/app-CA4kmGMI.css` (`b77218457707e3c665357995f0426de1340ed28e4cb7ce08555f528e8100b211`).

Live deployment on `Roxi` (2026-12-28, commit `91d89e5` above `f7e4c8b`). Shipped `ROXI-TRUST` Package A (`ROXI-TRUST.01–.06`: `Protected (E2EE)` vs `Standard` badges + Vault irreversible-loss warning, public EN/FA `/privacy` page and RFC 9116 `/.well-known/security.txt`, Account Activity & Security overview `GET /account/security-overview`, secret-free export `GET /account/data-export?download=1`, password- & `DELETE`-confirmed hard deletion `DELETE /account` with blocker checks, ordered FK deletes, zero-PII `account_hard_deleted` tombstone & `Spool::remove_deleted_account_spools`, `docs/SELF-HOSTING.md`, and `docs/SECURITY.md` disclosure policy). Release binary built with `--features grammers-client` (`138M`, max `GLIBC_2.39`, SHA-256 `afc4322fdf88b47544a99db30156890af43864594ef2b4c99d09301afa87d5c6`), installed atomically at `/usr/local/bin/roxifile-rust` alongside rebuilt `public/` bundle; previous binary and `public/` backed up under `/opt/roxifile-releases/91d89e5/previous/`. Zero new migrations (`migrate:status`: `ran=128 pending=0`, batch 12 unchanged), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` pid 47877 and `valkey-tls-proxy` pid 113 untouched); `df -h /opt`: `620G / 593G / 28G` free (`96%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `cache-control: public, max-age=3600`, `x-content-type-options: nosniff`, `Canonical` matching origin), and HTTP `401` on `/account/security-overview` & `/account/data-export`; public SHA-256 matched local build on `build/manifest.json` (`385b09f5cfd00cc1f3129dd53c0031f57cb3df112caf74f39dabd48182ac3541`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-DkckVXFh.js` (`8feba29f4c85747af3723d8381c70ed107e0d4801b77cdfe3264769a924d5035`), and `build/assets/app-JaqIxP8j.css` (`4f2e646ebbca7b6d3c1ba3946272f617d307189d85890a0a4f72f1335229b7bc`).

Live deployment on `Roxi` (2026-12-28, commit `d1b3d15` above `88acf3b`). Shipped Priority 4.2 (direct TUS → S3/MinIO uploads via `s3_upload_bindings`, AWS SigV4 RFC-3986 path/query hardening + optional empty `key_prefix`, `CommittedIngressReader`, `s3_uploads.rs` multipart/SHA-256 readback + `retry_waiting` backoff/recovery, direct S3 streaming downloads/`HEAD`/`Range`/`416`/text-preview/`download-status`, and catalog/properties/copy/versions/search `provider: "s3"` visibility). Zero frontend changes; release binary built with `--features grammers-client` (`138M`, max `GLIBC_2.39`, SHA-256 `33a24e2a9ce676c643fd6fdcf0f9ad7ab208fdad220839263beba0eb4bb57435`), installed atomically at `/usr/local/bin/roxifile-rust`, previous binary backed up under `/opt/roxifile-releases/d1b3d15/previous/roxifile-rust`. Migration #128 (`2026_12_28_000004_create_s3_upload_bindings`) applied in batch 12 (`1 migration ran.`; `migrate:status`: `ran=128 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched); `df -h /opt`: `620G / 588G / 32G` free (`95%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, and HTTP `401` on `/storage-network/local-volume`; public SHA-256 matched local build on `build/manifest.json` (`2acf523d52b5f978895306f1fe4f2addaba66a375853e18abe299797a11f57a8`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-BagoMHn3.js` (`e32ef740592b9704bedf89e0752a3f50e9b2ec3e5ff9035b1a58c9f`), and `build/assets/app-C_kPrW1N.css` (`3ecd76f01c94b92d9365a21ae98130a33ee71d0769b3276271f08cd009f15f3a`).

Live deployment on `Roxi` (2026-12-28, commit `88acf3b` above `1ce580c`). Shipped Priority 4.1 (`S3 -> Telegram` zero-data-loss transfer fix via durable TUS spool, Telegram upload publication, SHA-256 readback, and post-verification move settlement). Release binary built with `--features grammers-client` (`137M`, max `GLIBC_2.39`, SHA-256 `077cfa03202a796cc25f373da6805739464e988774d1a365fda107f52d18e2f2`), installed atomically at `/usr/local/bin/roxifile-rust`, previous binary and `public/` backed up under `/opt/roxifile-releases/88acf3b/previous/`. Migration #127 (`2026_12_28_000003_add_s3_source_fields_to_cross_transfers`) applied in batch 11 (`1 migration ran.`; `migrate:status`: `ran=127 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched); `df -h /opt`: `620G / 587G / 33G` free (`95%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, and HTTP `401` on `/storage-network/local-volume`; public SHA-256 matched local build on `build/manifest.json` (`2acf523d52b5f978895306f1fe4f2addaba66a375853e18abe299797a11f57a8`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-BagoMHn3.js` (`e32ef740592b9704bedf89e0752a3f50e9b2ec3e5ff9035b1a58c9f`), and `build/assets/app-C_kPrW1N.css` (`3ecd76f01c94b92d9365a21ae98130a33ee71d0769b3276271f08cd009f15f3a`).

Live deployment on `Roxi` (2026-12-28, commit `1ce580c` above `27be199`). Shipped Priority 3 frontend/security slice (`ROXI-23A.33` npm audit `0 vulnerabilities` + dead WebGPU removal, `ROXI-24C.12/.13` lost/duplicate event handling, CI updates). Zero Rust/migration changes; deployed rebuilt `public/` bundle with `/opt/roxifile-releases/1ce580c/previous/public` backup and restarted `roxifile-web` only. `migrate:status`: `126` ran, `0` pending; `spool:audit-orphans`: `Unrecognized directory entries: 0`; supervisor `6/6` `RUNNING` (`altr-tunnel`, `valkey-tls-proxy`, `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor` untouched); `df -h /opt`: `620G / 577G / 43G` free (`94%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), and `/login`; public SHA-256 matched local build on `build/manifest.json` (`1c1e2cab15b690e8b1661ef97874bfa229117f6da22830144e9a30d1bd366ffe`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-CcKX1VJ3.js` (`a4d2310b072b3b54d867888ff771b0e1f74e2fc47af0896637322e2ecde369d9`), and `build/assets/app-C_kPrW1N.css` (`3ecd76f01c94b92d9365a21ae98130a33ee71d0769b3276271f08cd009f15f3a`).

Live deployment on `Roxi` (2026-12-28, commit `27be199` above `284b5ef`). Shipped Priority 2.4 (`ROXI-04D.01/.02` local volume storage provider, `ROXI-04E.01–.05` future provider extension contracts, and `ROXI-21D.01–.04` `crates/roxifile-core` extraction readiness). Release binary built with `--features grammers-client` (`137M`, max `GLIBC_2.39`, SHA-256 `2fe4e68833feaa89962a26923ca8f80fdf5ec31e76d3247ef577dbb35d81c28f`), installed atomically at `/usr/local/bin/roxifile-rust`, previous binary and `public/` backed up under `/opt/roxifile-releases/27be199/previous/`. Migration #126 (`2026_12_28_000002_create_local_volume_objects`) applied in batch 10 (`1 migration ran.`; `migrate:status`: `126` ran, `0` pending), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched); `df -h /opt`: `620G / 576G / 44G` free (`93%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, and HTTP `401` on `/storage-network/local-volume`; public SHA-256 matched local build on `build/manifest.json` (`8eef11d7adb6264f11fdce9bf9ded04580a91b77d394fafc02920a3cdc398fa6`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-DgaorChM.js` (`f46ccd37c747c1786b6e8c9664481e58c3e5abc147d63a72e21b67c434796e2a`), and `build/assets/app-C_kPrW1N.css` (`3ecd76f01c94b92d9365a21ae98130a33ee71d0769b3276271f08cd009f15f3a`). `ROXIFILE_LOCAL_STORAGE_ENABLED` remains `false` by default.

Live deployment on `Roxi` (2026-12-28, commit `284b5ef` above `b2b0580`). Shipped Priority 2.3 (persistent Gallery albums, pure-Rust EXIF parser, auto-capture on verified upload completion, viewer EXIF drawer, and on-demand extraction). Release binary built with `--features grammers-client` (`136M`, max `GLIBC_2.39`, SHA-256 `23d0dde5f7a07e9b6ec2755d71895757dd3c0c097d6e834be351efc1ed261407`), installed atomically at `/usr/local/bin/roxifile-rust`, previous binary and `public/` backed up under `/opt/roxifile-releases/284b5ef/previous/`. Migration #125 (`2026_12_28_000001_create_gallery_albums_and_exif`) applied (`1 migration ran.`; `migrate:status`: `total=125 ran=125 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched); `df -h /opt`: `620G / 570G / 50G` free (`92%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, and HTTP `401` on `/media/gallery/albums`; public SHA-256 matched local build on `build/manifest.json` (`ec520c9df1f04bb5f47b74faf540308b5d70572dd9b823bfac303cbe352dd5fc`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-XQo1Obpx.js` (`9817c75e1f36a63e1a1e9eb040817e231e4b4ed951740122a65866f37273ca4d`), and `build/assets/app-C_kPrW1N.css` (`3ecd76f01c94b92d9365a21ae98130a33ee71d0769b3276271f08cd009f15f3a`).

Live deployment on `Roxi` (2026-12-28, commit `b2b0580` above `c226e58`). Shipped Priority 2.1 (browser E2EE upload/preview/local Vault-only Search, `EncryptedGrantsPanel` UI, and `ROXI-14F.10`/`.11` restart/resume verification). Release binary built with `--features grammers-client` (`136M`, max `GLIBC_2.39`, SHA-256 `0aed1ea887d956abf7cf6dae42d9c416cc6538f469d6b89e8442c57d8a01a9f4`), installed atomically at `/usr/local/bin/roxifile-rust`, previous binary and `public/` backed up under `/opt/roxifile-releases/b2b0580/previous/`. No new migrations (`migrate:status`: `total=124 ran=124 pending=0`), `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched); `df -h /opt`: `620G / 572G / 49G` free (`93%`). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global` and `X-Forwarded-Proto: https`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), and `/login`; public SHA-256 matched local build on `build/manifest.json` (`a4d165bef4bdaad94a6ff30eccbd1ec98b12232f115d488dd5cd04fa94ea5b32`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-Dh18begM.js` (`5667b4bc954f373e3bb2162608b2ea0ba791f2c5cd79d51c2b22cd0f85e5aecb`), and `build/assets/app-DR-wDPlK.css` (`e91df3e2f8f5f1d167a27eb8eaff7f5f6cf7393431d8f43092c30ac89f89e9bb`).

Live deployment on `Roxi` (2026-12-27, commit `e90f1ec` above `a5e726d`). Shipped **ROXI-MTG.14** (capacity planning, independent backups, export, reconciliation, signed hooks, and operational alerts). Release binary built with `--features grammers-client` (`136M`, max `GLIBC_2.39`, SHA-256 `260ee89454ed384045e09a94b4498c276f6ed464c5998f68d8f653069c8e5792`), installed atomically at `/usr/local/bin/roxifile-rust` via `/usr/local/bin/roxifile-run`, previous binary and `public/` backed up under `/opt/roxifile-releases/e90f1ec/previous/`. Migration `2026_12_27_000004_managed_telegram_ops_and_outbox` applied in batch 8 (`migrate:status`: `total=124 ran=124 pending=0`). CLI checks confirmed `telegram:managed-outbox` and `telegram:managed-reconcile` registered, `spool:audit-orphans` exit `0` (`Unrecognized directory entries: 0`), and `telegram:managed-outbox --limit 10` exit `0` (`claimed=0 processed=0 retrying=0 failed=0`). All 6/6 supervisor processes are `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched). Local (`127.0.0.1:8000` with `Host: t-k4zdyjcy.go.altare.global`) and public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), and `/login`; public SHA-256 matched local build on `build/manifest.json` (`898ac68e87f9bfc8777a0118dfcaeacb55910ecdf84e99e0143201ced892f544`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-CLmBJSEM.js` (`78eec0ff9579b56e1a5413382f407e154538d7fb2f497f08ca364c43e4060312`), and `build/assets/app-D8BJ5Z3g.css` (`46fb1d3d9cc3095782b179c097e2f9f9624d098055259ea2daf8d9ce9d2a0688`). Note: `df -h /opt` reported the host overlay at `620G / 618G` (`100%`, `2.0G` free).

Live deployment on `Roxi` (2026-12-27, commit `a5e726d` above `9abde1b`). Upgraded `laravel-rust` `0.5.0` → `0.7.0` and shipped **ROXI-MTG.12**. Pre-flight confirmed neither `ASSET_URL` nor `SQS_REGION` is set in `/opt/roxifile/.env` or `/etc/roxifile/*.env`. Release binary built with `--features grammers-client` (max `GLIBC_2.39`, 135M, SHA-256 `99cf4239ce5300ae2cf60c4faf470a48b5c483c179c902ef2a96c2f51b5b364c`), previous binary and `public/` backed up under `/opt/roxifile-releases/a5e726d/previous/`. Migration `2026_12_27_000003_managed_protection_vault_envelopes` applied in batch 7 (`migrate:status`: `total=123 ran=123 pending=0`). Live `spool:audit-orphans` exited `0` (`Unrecognized directory entries: 0`). All 6/6 supervisor processes are `RUNNING` (`altr-tunnel` and `valkey-tls-proxy` untouched). Public HTTPS verified on `https://t-k4zdyjcy.go.altare.global`: HTTP `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), and `/login`; public SHA-256 matched local build on `build/manifest.json` (`57efc2685eab517f0040332022c7840c3f98e230cf7e472ffb256737ee8771bc`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-BLxu4_NH.js` (`1f38651ec9a4031683f73cf8454cea61a630310506a459d2a7eb5990fb0008b0`), and `build/assets/app-D8BJ5Z3g.css` (`46fb1d3d9cc3095782b179c097e2f9f9624d098055259ea2daf8d9ce9d2a0688`).

Pilot progress on 2026-12-27 (committed, pushed, and deployed to `Roxi` in `e90f1ec` above `a5e726d`). **ROXI-MTG.14** (capacity planning, independent backups, export, reconciliation, signed hooks, and operational alerts) is implemented locally with forward-only `tx.schema()` migration `2026_12_27_000004_managed_telegram_ops_and_outbox` (**124** total migrations; 2 PostgreSQL partial indexes) creating `managed_telegram_outbox_events`, `managed_telegram_reconciliation_runs`, and `managed_telegram_operational_alerts`, plus native models/enums in `src/domains/telegram/models/managed.rs`. Transactional outbox hooks (`record_outbox_event`, `record_transfer_verified_if_managed`) are wired inside committing transactions for `PairingObserved`, `DriveActivated`, `AccessRevoked` (including direct & cascaded channel/group revocations), `InboxImported`, and `TransferVerified` (`finalization.rs`), processed via `FOR UPDATE SKIP LOCKED` leasing across 4 independent retryable consumers (`audit`, `cache`, `broadcast`, `webhooks`). Extended `ALLOWED_WEBHOOK_EVENTS` from 5 to 10 (`managed.pairing.observed`, `managed.drive.activated`, `managed.access.revoked`, `managed.inbox.imported`, `managed.transfer.verified`) with `event_id` idempotency and HMAC-SHA256 delivery via `identity::webhooks::enqueue_for_user_event`. Added daily reconciliation (`reconcile_all`: account/drive checks, stale `sharing_workspace_members` grant revocation, expired challenge sweep, `permission_lost` & quota drift detection, alert creation/auto-resolution) notifying admins once per open alert via `ManagedOpsAlertNotification` (mail + `TelegramSystemChannel` + `DatabaseAlertChannel`), owner-scoped `GET /account/telegram-managed-export` (optional `?download=1` `Content-Disposition`, exact `sha256_hex`/`has_private_vault`, zero internal/admin IDs), admin endpoints (`GET /admin/managed-telegram-accounts/ops`, `POST /admin/managed-telegram-accounts/reconcile`, `POST /admin/managed-telegram-accounts/alerts/{id}/acknowledge`), `ProcessManagedOutbox`/`ReconcileManagedTelegram` coalescing jobs, `telegram:managed-outbox` & `telegram:managed-reconcile` CLI commands, and scheduled minute/daily `.without_overlapping()` entries. Frontend adds fail-soft `[data-managed-ops-panel]` in `ManagedTelegramAccountsPanel.tsx` (capacity metrics, reconcile trigger, alerts + ack, bilingual backup checklist) and `ManagedBackupExport.tsx` in `TelegramDrivesTab.tsx` (linking to `/account?section=vault`, Persian errors in `localized-errors.ts`). Local verification (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict all-target Clippy (`-D warnings`) OK for both default & `grammers-client`, `cargo run --locked -- list` confirmed both `telegram:managed-outbox` and `telegram:managed-reconcile`, lib job test `domains::telegram::jobs::managed_ops` **1/1**, default integration suites **41/41** (`api_v1_and_webhooks` 4, `database` 5, `events_and_console` 6, `models_relationships` 8, `telegram_managed_accounts` 2, `telegram_managed_groups` 3, `telegram_managed_inbox` 6, `telegram_managed_ops` 3, `telegram_pairings` 4), `grammers-client` integration suites **6/6** (`telegram_managed_groups` 3, `telegram_managed_ops` 3), `vp check` (261 formatted / 243 checked, 0 warnings/errors), `tsc --noEmit`, `npm run test:frontend` (**186/186**), `npm run build` (`1.41s`), and `npm run test:browser` (passed end-to-end including admin capacity ops/alert ack/reconcile, beneficiary backup export card + 390px RTL containment, 92 UX combinations, and 19 Persian reviews). Live dedicated-account MTProto acceptance (`ROXI-MTG.09`–`.14`), production soak/backup drills, independent key recovery review (`ROXI-MTG.12`), and release approval (`ROXI-MTG.15`) remain open.

Framework upgrade on 2026-12-27 (committed, pushed, and deployed to `Roxi` in `a5e726d` above `9abde1b`). Upgraded `laravel-rust` from `0.5.0` to `0.7.0` (`Cargo.toml` `version = "0.7"`, keeping `database-postgres`, `redis`, `sqs`, and optional `grammers-client`, `opentelemetry`, `reverb` features; `laravel-rust-inflector v0.7.0`, `laravel-vite-rust v0.1.2`, `qrcode v0.14.1` added, `pluralizer v0.6.0` removed). Reviewed all `v0.6.0` and `v0.7.0` breaking API items in `docs/upgrade.md`: zero source edits were required (all `#[model]` table names explicit or standard, `users` has no `token_can`/`two_factor` conflict, `sessions.ip_address` already uses `length(45)`, no `App {`/`S3Disk {`/`Mail {`/`Anthropic {`/`Cloud {` struct literals, no `isolation_lock_expires_at`, `RelationCount`, or `#[validate(distinct)]`). Verified locally: `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict Clippy (`--locked --all-targets -- -D warnings`) OK across all 4 feature profiles (`default`, `grammers-client`, `opentelemetry`, `reverb`), `cargo run --locked -- route:list` & `event:list` OK, and `APP_ENV=testing --test-threads=1` integration suites **125 passed, 0 failed, 1 ignored** (`default`: `account_security` 23, `api_v1_and_webhooks` 4, `database` 5, `events_and_console` 6, `file_catalog` 14, `models_relationships` 8, `protection_vaults` 2, `sharing_workspaces` 5, `social_auth` 6, `telegram_managed_groups` 3, `telegram_managed_inbox` 6, `tus_http` 33/1 ignored; `grammers-client`: `protection_vaults` 2, `telegram_managed_groups` 3; `reverb`: `sharing_workspaces` 5).

Live deployment on `Roxi` (2026-12-27, commit `9abde1b` above `45c782b`). Release binary built with `--features grammers-client` (max `GLIBC_2.39`, SHA-256 `5a4bebd546c698597173accd53832e4e655d8ba4db7a7e86a0d919357bf241a7`), previous binary and `public/` backed up under `/opt/roxifile-releases/9abde1b/previous/`. Migrations `2026_12_27_000001_add_managed_inbox_classification_and_rules` and `2026_12_27_000002_managed_group_drives_and_grants` applied cleanly in batch 6 (`migrate:status`: `total=122 ran=122 pending=0`). Live `spool:audit-orphans` exited `0` (`Unrecognized directory entries: 0`), verifying the pre-initialization read-only fix in production. All 6/6 supervisor processes are `RUNNING` (`roxifile-web`, `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor`, `valkey-tls-proxy` untouched, and `altr-tunnel` restarted once to clear a stale `gb-lon01` edge tunnel returning Cloudflare `502`; reconnected via Amsterdam). Public HTTPS verified on `https://t-k4zdyjcy.go.altare.global`: HTTP `200` on `/up`, `/api/ready`, `/api/version`, and `/login`; public SHA-256 matched local build on `build/manifest.json` (`88f61b1292f38d48e616e34b702d5c941d6c808f058b3a1d5536f46fd7e090f4`), `sw.js` (`79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`), `build/assets/app-CSAMaFAq.js` (`fc993cc3eeae80e5b0532cacb5e6affb1eace5fe8af55f53766206439a016538`), and `build/assets/app-D8BJ5Z3g.css` (`46fb1d3d9cc3095782b179c097e2f9f9624d098055259ea2daf8d9ce9d2a0688`).

Pilot progress on 2026-12-27 (committed, pushed, and deployed to `Roxi` in `a5e726d` above `9abde1b`). **ROXI-MTG.12** (Private Vault browser encryption and recovery + plaintext Telegram import disclosure) is implemented locally with forward-only `tx.schema()` migration `2026_12_27_000003_managed_protection_vault_envelopes` (**123** total migrations, separate table & sequence from personal `protection_vault_envelopes`, FK cascade to `users` and `managed_telegram_drives`, `octet_length(envelope_json) <= 2048` check) and native `ManagedProtectionVaultEnvelope` model/policy in `src/domains/protection/models/vault.rs`. Backend (`src/domains/protection/{dto,actions,http/handlers}/vaults.rs`, `src/routes/web.rs`) extends `GET /protection/vaults` to list personal authorized connections (`scope: "connection"`) plus owner-only usable managed drives (`scope: "managed_drive"`, `drive_id`, `destination_kind`, `drive_state`; excluding revoked drives and Group Drive grantees, never exposing `service_session_id`, `peer_id`, `destination_chat_id`, or `managed_account_id`) and adds `POST` & `PUT /protection/managed-vaults/{drive_id}` (`LimitBody::bytes(4096)`, `PUT` gated by `require_recent_password`, rejecting unknown JSON fields and invalid PBKDF2/base64 payloads with `422`). Browser crypto (`resources/js/lib/roxif001-crypto.ts`, `resources/js/lib/vault-session.ts`) adds `ROXIF001_MIME`, `VaultScope`, strict domain separation (`roxifile:managed-vault:1:${userId}:${connectionId}` vs personal `roxifile:vault:1:${userId}:${connectionId}`), recovery-kit scope enforcement on `readRecoveryKit`, and scope-prefixed tab-memory keys so identical numeric IDs never collide. `VaultSection.tsx` adds managed-drive vault cards, scope/`permission_lost` badges, managed recovery-kit filenames, a password-rotation bugfix (passing `newPassword || password` to `createRecoveryKit` with 12-character minimum validation), a bounded 64 MiB local browser `.roxif` encrypt/decrypt workbench, and bilingual EN/FA plaintext Telegram import disclosure; matching disclosure callouts linking directly to `/account?section=vault` appear in `QuickDrivePairing.tsx`, `ManagedChannelDrives.tsx`, `ManagedGroupDrives.tsx`, and `ManagedTelegramInbox.tsx`, with Persian errors in `localized-errors.ts`. Local verification (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict all-target Clippy (`-D warnings`) OK for both default & `grammers-client`, `database` 5/5, `models_relationships` 8/8, `protection_devices` 2/2, `protection_vaults` 2/2 (both default & `grammers-client`, covering cross-user/grantee/revoked 404s, zero internal/admin ID leak, unknown-field 422s, duplicate 409, and recent-password 403->200), `telegram_managed_groups` 3/3 (both default & `grammers-client`), `telegram_managed_inbox` 6/6, `vp check` (260 formatted / 242 checked, 0 warnings/errors), `tsc --noEmit`, `npm run test:frontend` (186/186, including new `managed_drive` domain separation, recovery-kit scope mismatch, password rotation, and session isolation tests), `npm run build`, and `npm run test:browser` (passed end-to-end with Quick/Channel/Group/Inbox disclosures, `/account?section=vault` `connection:5` + `managed_drive:5` coexistence, create/unlock/lock/rotate flow, `.roxif` workbench, 92 UX combinations, and 19 Persian reviews). Live dedicated-account MTProto acceptance (`ROXI-MTG.09`–`.13`), independent key recovery review (`ROXI-MTG.12`), operations/backups (`ROXI-MTG.14`), and release approval (`ROXI-MTG.15`) remain open.

Pilot progress on 2026-12-27 (committed and deployed to `Roxi` in `9abde1b` above `45c782b`). **ROXI-MTG.11** (Private Group Drive, explicit family and workspace permissions, revocation, and deletion policy) is implemented locally with forward-only `tx.schema()` migration `2026_12_27_000002_managed_group_drives_and_grants` (**122** total migrations): admin `allow_group_drives` opt-in policy (cancels pending group challenges on pause/disable); private supergroup (`megagroup = true`, `!broadcast`, `!gigagroup`, no public username) enrollment via `ROXI-GRP-<32hex>` non-anonymous creator proof (`managed_telegram_group_challenges`, rejecting anonymous posts in `runtime.rs` `extract_updates_batch` and `recent_group_proofs`, plus `check_managed_group_rights` checking `delete_messages` and send restrictions); explicit `managed_telegram_group_grants` (`scope = 'family' | 'workspace'`, `role = 'viewer' | 'uploader' | 'manager'`, zero implicit Telegram/workspace web access, live `sharing_workspace_members` checks on overview, `available_drives`, `managed_uploads`, Storage Network `can_write`/`can_delete`, and `telegram_transfer_routes`); owner-only deletion policy (`retain_telegram` default settling purge locally with `'retained:telegram_policy'` and defense-in-depth guard in `deletion.rs`, vs `delete_telegram` queueing normal remote deletion); revocation cascade from Quick Drive pairing and Group Drive revoke; `managed_inbox` group opt-in parity; EN/FA `ManagedGroupDrives.tsx` + `allow_group_drives` admin toggle + Persian errors in `localized-errors.ts`. Local verification (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict all-target Clippy (`-D warnings`) OK for both default & `grammers-client`, `database` 5/5, `file_catalog` 14/14, `models_relationships` 8/8, `storage_mesh` 10/10 (1 ignored requiring redis-server), `telegram_managed_accounts` 2/2, `telegram_pairings` 4/4, `telegram_managed_inbox` 6/6, `telegram_managed_acceptance` 7/7 (both default & `grammers-client`), `telegram_managed_groups` 3/3 (both default & `grammers-client`, covering admin gate, Precognition, lifecycle, pairing cascade, least-privilege family/workspace/`manager`/self-leave grants, and deletion policy), `domains::telegram` (`grammers-client`) 75/75 (2 ignored subprocess fixtures), `vp check` (260 formatted / 242 checked), `tsc --noEmit`, `npm run test:frontend` (184/184), `npm run build`, and `npm run test:browser` (passed on rerun after fixing `wait(!!...)` in the new Group Drive assertion; includes Group Drive challenge, confirmation, deletion policy, family grant/revoke, and 390px RTL containment, plus 92 UX combinations and 19 Persian reviews). Live dedicated-account MTProto acceptance (`ROXI-MTG.09`/`.10`/`.11`/`.13`), Private Vault (`ROXI-MTG.12`), operations/backups (`ROXI-MTG.14`), and release approval (`ROXI-MTG.15`) remain open.

Pilot progress on 2026-12-27 (committed and deployed to `Roxi` in `9abde1b` above `45c782b`). **ROXI-MTG.13** (Inbox media classification, Music and Gallery projections, duplicate handling, and per-drive import rules) is implemented locally with forward-only `tx.schema()` migration `2026_12_27_000001_add_managed_inbox_classification_and_rules` (**121** total migrations): deterministic classification of non-protected `MessageMedia::Document` payloads using Telegram `media_kind`, sanitized MIME type, and raster/audio/video extension allowlists (preserving `storage_objects.mime_source = 'unknown'`, excluding `image/svg+xml` from `photo`/Gallery and stripping metadata from `.roxif`/`application/x-roxifile-encrypted`/`ROXIF001` payloads); MTProto `DocumentAttribute::Audio` metadata extraction (`title`, `performer`, `duration`) in `runtime.rs`; per-drive import rules (`inbox_import_documents`, `inbox_import_audio`, `inbox_import_video`, `inbox_import_photos`, `inbox_project_music`, `inbox_project_gallery`, `inbox_duplicate_policy` `'skip' | 'keep_both'`); automatic Music (`media_tracks` `source_kind='storage'`, `storage:{file_id}`) and Gallery (`gallery_projected` flag checked in `media::actions::gallery::list_gallery_items`) projections with cache invalidation; duplicate `document_id` detection per active catalog file (`skipped_duplicate` vs `keep_both`, re-import after soft delete); retry support for `skipped_rule`/`skipped_duplicate`; and collapsible EN/FA rule controls + projection/duplicate/rule badges in `ManagedTelegramInbox.tsx` with Persian error mappings in `localized-errors.ts`. Local verification (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict all-target Clippy (`-D warnings`) OK for both default & `grammers-client`, `database` 5/5, `models_relationships` 8/8, `media_gallery` 2/2, `media_library` 3/3, `telegram_managed_inbox` 6/6 (both default & `grammers-client`), `domains::telegram::services::runtime::tests::extract_updates_batch` (`grammers-client`) 1/1, `vp check` (259 formatted / 241 checked), `tsc --noEmit`, `npm run test:frontend` (184/184), `npm run build`, and `npm run test:browser` (passed on rerun after a parallel-load menu focus timeout; includes Inbox rules, Music/Gallery badges, duplicate/rule-filtered states, and 390px RTL containment, plus 92 UX combinations and 19 Persian reviews). Live dedicated-account MTProto acceptance (`ROXI-MTG.09`/`.10`/`.13`), Group Drive (`ROXI-MTG.11`), Private Vault (`ROXI-MTG.12`), operations/backups (`ROXI-MTG.14`), and release approval (`ROXI-MTG.15`) remain open.

Pilot progress on 2026-12-19 above `4f2d8ff` (committed `c3158af`). **ROXI-MTG.10** (Opt-in Telegram Inbox & durable update cursor) is implemented locally with migration `2026_12_19_000001_managed_telegram_inbox_and_cursors` (**110** total migrations): admin `allow_inbox` opt-in policy (default `false`), durable `managed_telegram_update_cursors` (`updates.getState` / `updates.getDifference` up to 5 slices + `too_long` re-anchor + channel `messages.getHistory` delta scan), transactional cursor + receipt deduplication (`managed_telegram_inbox_receipts` unique on `(managed_account_id, peer_kind, peer_id, message_id)`), ignoring outgoing echoes, bot senders, unpaired senders, and opted-out drives, unique bounded `DrainManagedInbox` job (`unique_for = 2.minutes()` keyed by `drive_id:generation`), zero-reupload `inbox_reference` catalog import (`mime_source = 'unknown'`), quota admission & `quota_exceeded` -> retry recovery, `.roxif`/`application/x-roxifile-encrypted`/`ROXIF001` exclusion (`skipped_protected`), `source_missing` reporting without deleting catalog metadata, bilingual EN/FA `ManagedTelegramInbox.tsx` with plaintext confidentiality warning, and admin `allow_inbox` toggle. Local verification (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict all-target Clippy (`-D warnings`) OK for both default & `grammers-client`, `domains::telegram::jobs::inbox` 1/1, `domains::telegram` (`grammers-client`) 48/0/1 ignored, `telegram_drive_precognition` 4/4, `telegram_managed_accounts` 2/2 (both builds), `telegram_pairings` 4/4 (both builds), `telegram_managed_acceptance` 7/7 (both builds), `telegram_managed_inbox` 3/3 (both builds), `vp check` (203 formatted / 185 checked), `tsc --noEmit`, `npm run test:frontend`, `npm run build`, and `npm run test:browser` (including Inbox toggle, plaintext disclosure, receipt statuses, retry, and 390px RTL containment). Live dedicated-account MTProto acceptance (`ROXI-MTG.09`/`.10`), Group Drive (`ROXI-MTG.11`), Private Vault (`ROXI-MTG.12`), media classification (`ROXI-MTG.13`), and release approval (`ROXI-MTG.15`) remain open.

Pilot progress on 2026-12-18 above `efbe5cb` (committed `648a8ec`). ROXI-MTG.04–.08 are implemented locally: admin policy panel with `allow_channel_drives`, Precognition on drive & channel challenges, unique scheduled receiver, Quick Drive (`DirectUser`) and Private Channel Drive (`Channel`) proof-of-owner + service-rights verification, `permission_lost` pause/recovery without file deletion, terminal revocation, managed TUS upload -> publication -> download -> Range -> SHA-256 verification, beneficiary-only search indexing without leaking admin session IDs, Storage Network provider exposure, `TransferManager` destination selection, session deletion protection, and `ROXIFILE_MANAGED_TRANSFERS=true` opt-in gate outside tests. (Durable update cursor & opt-in Inbox added on 2026-12-19 above `4f2d8ff`.) Live dedicated-account MTProto acceptance, Group Drive (`ROXI-MTG.11`), Private Vault (`ROXI-MTG.12`), and release approval (`ROXI-MTG.15`) remain open.

Local regression and acceptance evidence for ROXI-MTG.04–.09 (above `efbe5cb`, `APP_ENV=testing`, sequential `--test-threads=1`). Formatting, domain layout (`scripts/check-domain-layout.sh`), and strict all-target Clippy (`-D warnings`) passed for both default and `grammers-client` builds. Default sequential suite passed **125, failed 0, ignored 3** across 13 targets (`file_catalog` 14/0/0, `search_discovery` 0/0/1 ignored, `storage_mesh` 9/0/1 ignored, `telegram_channel_publication` 3/0/0, `telegram_connections` 9/0/0, `telegram_discovery` 5/0/0, `telegram_drive_precognition` 4/0/0, `telegram_managed_acceptance` 7/0/0, `telegram_managed_accounts` 2/0/0, `telegram_pairings` 4/0/0, `telegram_provider` 34/0/0, `transfer_status` 1/0/0, `tus_http` 33/0/1 ignored). Grammers sequential suite (`--features grammers-client`) passed **100, failed 0, ignored 1**: `--lib domains::telegram` 43/0/1 ignored (including `managed_channel_rights_enforce_private_broadcast_service_admin_and_owner_creator`) and 6 integration targets (`telegram_channel_publication` 3, `telegram_managed_acceptance` 7, `telegram_managed_accounts` 2, `telegram_pairings` 4, `telegram_provider` 34, `telegram_sessions` 7). Private search isolation (`bash scripts/qa-search-local.sh`) passed 1/1 (`1.931 ms` on disposable PostgreSQL). Frontend & Chromium suites passed: `vp check` (202 formatted / 184 checked), TypeScript (`tsc --noEmit`), `npm run test:frontend` (**121/121**), `npm run build`, `npm run test:browser` (`file-manager-browser.mjs`, including admin `allow_channel_drives` toggle, Quick Drive, Private Channel Drive challenge/confirm/`permission_lost`/recovery RTL UI, 88 UX combinations, and 19 Persian reviews), and `node tests/frontend/transfer-manager-browser.mjs` (Managed Drive selection, isolated `Roxifile-Managed-Drive` TUS header, and RTL mobile) on synthetic fixtures. Earlier local pilot checks (persistent spool 17/17 on Btrfs and isolated Redis restart 1/1) were not re-run in this pass; no live Telegram accounts or host reboots were tested.

Operations rehearsal on 2026-12-18 above `efbe5cb`. Fresh `grammers-client` binary passed `bash scripts/qa-release-ops.sh` on disposable PostgreSQL and Valkey instances. All **109 migrations** ran cleanly, including `2026_12_18_000001`–`2026_12_18_000008` (`2026_12_18_000008_managed_channel_drives`). Production HTTP health/404/TrustHosts/Valkey outage 503→200 recovery, graceful `SIGTERM` supervision restart (`serve`, `schedule:work`, `queue:work`), `pg_dump` + SHA-256 + `pg_restore` + restored readiness, `docker-compose.prod.yml` config, and systemd unit syntax checks passed. No live containers, Telegram accounts or host reboots were tested.

Earlier upgrade evidence on 2026-12-18. Laravel Rust 0.4.0, unchanged dependency features. Full default test run (`APP_ENV=testing cargo test --locked --no-fail-fast -- --test-threads=1`) passed 530, failed 0, ignored 35, including four Precognition checks, paused admin registration and the repeated scheduler dispatch test with a fake queue. Strict all-target Clippy passed for default and grammers-client. Formatting, domain layout, diff checks, Compose config, worker shell syntax and route:list / event:list with the dedicated test environment passed. The initial parallel run exceeded PostgreSQL shared memory on seven library tests. Registration remains paused. No live account, deployment or development database migration.

## 2026-12-14 — Historical checkpoint (Phase 21 AI-Assisted Organization `ROXI-21C` + Mesh `ROXI-21B.17–.18`) & Active Focus Track

- **Repository baseline (`main` above `4fe810f`, Phase 21 `ROXI-21C`):** `laravel-rust 0.3.0`, **10** domains / **71** top-level `actions/*.rs` modules (**74** including `proxy_probe` sub-modules) + shared `src/observability/` facade (`scripts/check-domain-layout.sh` pass), **100/100** migrations applied on local development `roxi_storage` (`2026_12_14_000003_create_ai_organization_tables`; 0 pending). Implemented opt-in AI organization (`ROXI-21C.01–.03, .05–.07`): `ai_user_preferences` (default-off), local Ollama HTTP `/api/embeddings` client with SSRF-guarded URLs + deterministic offline lexical vector fallback (`src/domains/discovery/services/ai.rs`), `file_content_indexes`, semantic search (`GET /ai/search`), auto-tagging (`POST /ai/auto-tag`), media recommendations (`GET /ai/recommendations/media`), smart folder organization (`GET/POST /ai/organize/{plan,apply}`), bilingual UI (`AiOrganizationPanel.tsx` in `Search/Index.tsx`), strict encrypted/protected boundary exclusion (`protected_header IS NOT NULL OR protected_metadata IS NOT NULL`), and scoped Bearer TTS API (`POST /api/v1/tts`, `tts:synthesize` scope, cache-backed per-user rate limit returning `429`). Strict Clippy (`--locked --all-targets -- -D warnings`), `discovery_ai` (**2/2**), `api_v1_and_webhooks` (**3/3**), `roxifile_start` (**5/5**), `roxifile_start_command` (**3/3**), `telegram_connections` (**5/5**), frontend typecheck/`vp check`/`test:frontend`/`build` all passing. (Live external Ollama instance QA remains optional; legacy PHP `roxifile` entity ETL & 457-row parity comparison remain formally retired per owner instruction.)
- **Slice A–K baseline (`7fcf590`..`5cdab90`):** Browser QR login (`ROXI-03B.08`), secondary media DC proxy routing (`ROXI-03E.08`), streaming S3 multipart up to `2 GiB` + cross-provider execution worker (`ROXI-04A.01–.04`, `ROXI-05D.12`), private channel/group/authorized bot direct publication + verification (`ROXI-04C.08`), durable per-session cooldown, native PostgreSQL circuit breaker & supervised orchestration (`ROXI-04C.09`, `ROXI-05F.22`), fail-open read-through metadata caching, optional `opentelemetry` Cargo feature, verified-admin Prometheus `0.0.4` `/admin/metrics`, Reverb TCP probe & `ErrorClass` telemetry (`ROXI-19A.11`, `ROXI-19B.03–.06`), `@tanstack/react-table` v9 + `@tanstack/react-virtual` pagination, epoch/fingerprint-keyed catalog/quota/dashboard caching, `ResourceBudgets` + `InFlightPartGuard` + `get_or_load_bounded`, PostgreSQL `40P01`/`40001` deadlock retry, desktop resizable sidebar, catalog clipboard, localized EN/FA validation & HTTP error translation, keyboard/focus/ARIA/menu/dialog/13-pair contrast accessibility (`ROXI-17B..17F`, `ROXI-18A/C/D`), and unified multi-storage overview/selection/quotas/health/reconciliation/backup-manifest/replica recovery (`ROXI-21A.01–.09`).
- **Mesh checkpoint (`af33d64`):** Authenticated LAN v2 (TLS 1.3 RFC 7250 raw Ed25519 keys for Linux & Android), HTTPS-only Secure Control Plane, signed exclusive process sessions, password-confirmed `rotate_device` & `reenroll_device` UI/tests (`storage_mesh` 9/9, `admin_observability` 3/3, Mesh feature crates 36/36). External OTLP collector ingest, live multi-host HA Reverb/Redis failover benchmarks, manual NVDA/VoiceOver assistive-tech walkthrough & external WCAG certification, physical WAN/Android UI, live external S3/MTProto/multi-host failover soak, and independent security audit remain open (**Release: Not ready**).
- **Equal-weight Roadmap checklist:** `1089 / 1346` (`80.91%`, `257` open) — recalculated dynamically from this document outside fenced code blocks.

### Historical Telegram implementation sequence

These milestones record earlier Telegram work. See the [current delivery order](#current-delivery-order) for upcoming work.

1. **Step 1 (Committed & pushed `5cd3f2c`; migrated batch 28; live MTProto QA open) — Browser Telegram Auth Wizard & Connection/Destination Management (`ROXI-03B.01–.07`, `.09`, `ROXI-03C.01–.06`, `ROXI-04C.08` partial):** Added `2026_12_13_000003_extend_telegram_connections.rs`, `src/domains/telegram/{dto,actions,http/handlers}/connections.rs`, `src/domains/telegram/services/browser_auth.rs`, 14 `/account/telegram-connections*` endpoints, multi-account defaults, `Personal`/`Bot`/`Shared`/`Invite` connection types & grants, per-connection `quota_bytes`/`max_upload_bytes` TUS admission enforcement, selectable destination fields, and `TelegramConnectionsSection.tsx`. (QR auth `03B.08` and live MTProto OTP/2FA/bot QA remain open.)
2. **Step 2 (Committed & pushed `5613adb`; migrated batch 29; live MTProto QA open) — Real Dialog/History Discovery, Live Music Sync & Streaming File-Ref Recovery (`ROXI-03F.01–.14`, `ROXI-16A`, `ROXI-16I.08`):** Added `2026_12_13_000004_add_telegram_discovery_and_imports.rs` (`telegram_chat_documents`, `media_chats` + `media_tracks` + `telegram_upload_bindings` extensions), `src/domains/telegram/{dto,services,actions,http/handlers}/discovery.rs`, `Runtime` Grammers dialog/history/message-refresh/`GetFile` helpers (`runtime.rs`), idempotent zero-reupload catalog import (`POST /telegram/documents/{id}/import`), `POST /media/chats/{id}/sync-live`, `/telegram/documents/{id}/stream` HTTP Range endpoint with automatic `FILE_REFERENCE_EXPIRED` DB persistence recovery (`read_chunk_with_reference_recovery`), and `TelegramSyncPanel.tsx` inside `Music/Index.tsx`.
3. **Step 3 (Committed & pushed `c537875`; migrated batch 30; live MTProto/network QA open) — Proxy Management UI, Live Diagnostics & HTTP CONNECT (`ROXI-09A`, `ROXI-03E.01–.07`, `.09–.12`):** Added `2026_12_13_000005_add_http_connect_proxy_support.rs` (`http_connect` probe/failure layer), fail-closed HTTP/1.1 CONNECT tunnel + Basic auth (`networking/services/proxy.rs`) & loopback SOCKS5-to-HTTP-CONNECT bridge (`http_connect_bridge.rs` + `Runtime` wiring), extended/basic `http_connect` probe layers, `networking/{dto/proxies.rs, actions/web_proxies.rs, http/handlers/proxies.rs}`, 8 `/account/proxies*` & `/account/telegram-connections/{id}/proxy` endpoints, `telegram_connections.proxy_id`, and bilingual EN/FA `ProxyManagerSection.tsx` in Account Settings. (Secondary media DC handling `ROXI-03E.08` and live external proxy/MTProto QA remain open.)
4. **Step 4 (Committed & pushed `2d76097`; migrated batch 31; live external S3/MTProto QA open) — Cross-Provider Storage Transfers (`Telegram ↔ Mesh / S3`) (`ROXI-04A/04B`, `ROXI-05D.12`, `ROXI-21B.12`):** Added `2026_12_13_000006_create_cross_provider_transfers.rs` (`storage_provider_transfers`, `s3_object_replicas`, `s3_import` binding destination), `storage/services/providers.rs` (`capability_matrix()`), `head_object` + verified `Telegram ↔ S3` copy/move bridge (`cross_provider.rs`, SHA-256 readback fail-closed up to 64 MiB), `S3 -> Telegram` catalog import, staged `Telegram ↔ Mesh` & `Telegram Account A -> B` migrations + cancel, 4 `/storage-network/{capabilities,cross-transfers}` endpoints, and `CrossProviderTransferPanel.tsx` in `StorageNetwork/Index.tsx`. (>64 MiB streaming S3 multipart & background Mesh/migration workers remain open.)
5. **Step 5 (Committed local stress `067be9f` + bounded live DC4 QA passed 2026-12-13; large live files & multi-account soak open) — Live Telegram Feasibility, Multi-Account Stress & Paired Benchmarks (`ROXI-03H`, `ROXI-24D`, `ROXI-25`):** Added `tests/telegram_feasibility_stress.rs` (4/4 both builds) + `scripts/qa-telegram-stress-local.sh` (`local_large_50_mib` `52.4 MiB`, `peak_rss_kib=84812`) and `telegram:roxi-discovery-qa --roundtrip` (`src/console/telegram.rs`). Operator-authorized live DC4 QA passed over both `socks5://127.0.0.1:10808` and `http://127.0.0.1:10808` (`HttpConnectBridge`): session restore (`1052–1730ms`), paginated dialogs (`10`), Saved Messages scan (`10`), `file_reference` refresh (`25` B, `317–1001ms`), `GetFile` 4 KiB chunk reads (`159–229ms`), and `1 MiB + 17 B` roundtrip (`transfer 8`, `msg 38829`, SHA-256 `052e5705...`, `35.56s`). Large (>200 MiB) live transfers, multi-account live stress, and paired PHP-vs-Rust live benchmarks remain open (**Release: Not ready**).

## 2026-12-12 — Mesh migration and regression checkpoint

Scope: local `main` working tree on `morteza-omarchi`; this is local development validation only. Before applying migrations, the target was verified as `roxi_storage` / `roxifile_rust` on PostgreSQL 18.7 (14 MiB), with 80 migrations applied, exactly eight pending, no active target-database sessions and zero rows in `mesh_devices`, `mesh_transfers` and `mesh_shared_roots`. No Mesh QUIC agent was running on this host; the active `roxi-agent.service` is the separate Roxi Remote Commander agent. Legacy `roxifile` services were left running and untouched.

- Backup created before schema changes: `/home/jamasb/Backups/roxifile-rust/roxi_storage-before-mesh-migrations-20261212T053213Z.dump` (336 KiB, custom format). `pg_restore --list` parsed 691 archive entries. SHA-256: `930b14b8812518ef54c3ba0305451fbfa8e495a7942dc288839c4dd594c666c9`.
- Applied exactly `2026_12_11_000001`–`2026_12_11_000008` to local `roxi_storage`, batch 26. The migration ledger now reports 88/88 with no pending files. Verified the new columns, check constraints, `mesh_qos_policy` singleton defaults (16/4/1/1, 8 MiB/s per direction, adaptive off, fleet budget off) and empty `mesh_bandwidth_leases`. No production, staging or legacy database was migrated.
- Fresh full default regression: `cargo test --locked --offline -j 2` passed 459, failed 0, ignored 35 across 39 test-result entries (38 test targets plus doc tests). Full all-target strict Clippy and Rust formatting passed. Mesh feature crates passed 27/27; admin/storage API tests passed 7/7 combined, and the isolated private-Redis playback test passed 1/1.
- Re-ran the actual compiled Linux Mesh Agent CLI with two local agent processes and a metadata-only mock control plane (`scripts/qa-mesh-quic-local.py --qos-reload`): a live direct-QUIC transfer changed the policy revision 1→2 and effective cap 2→1 MiB/s mid-transfer; all 12,582,933 bytes verified against SHA-256 `b3c3c8c805b2f96e58ffe4d3de66d9044683a9ef7c8ca3f867d49ab5e64a838b`, zero file payload traversed the mock control plane. This is two processes on one host, not multi-host/WAN evidence. Log: `/tmp/roxifile-post-migration-qos-reload.log`.
- Re-ran the browser-driven playback QoS fixture (`scripts/qa-mesh-quic-local.py --browser-playback-qos`): Chromium audio used the production feedback reporter; both local Linux agents moved `fleet_share` 2 MiB/s → `music_buffer_risk` 0.5 MiB/s → `fleet_share` 2 MiB/s. Browser feedback reported a 60,000 ms buffer after a 3,051 ms wait. Direct QUIC verified 33,554,453 bytes (SHA-256 `9722daed653eb4e2c0d228ae3c9146809d4ea2c9b56f810104cd49e441756b16`), zero control-plane file payload, two agent processes on one host. This is not a WAN or production HTTP/DB test. Log: `/tmp/roxifile-post-migration-browser-quic.log`.
- Frontend: 96/96 unit tests, TypeScript, Vite Plus formatting/lint/type checks and production build passed. Chromium browser suite passed, including a production-component Mesh QoS fixture covering live snapshot polling, policy edit, revisioned password-confirmed PATCH, adaptive toggle, policy refresh and password non-disclosure; the same run passed 96 UX combinations and 17 Persian menu/panel reviews. The browser uses isolated synthetic HTTP fixtures, not a deployed production server.
- Current Roadmap checkbox count: 931/1345 (69.22%, 414 open), recalculated outside fenced code blocks. This is an equal-weight checklist count, not production readiness. All 457 legacy requirements still need per-row mapping/sign-off. Historical 923/1340 and 928/1340 values below are dated snapshots.
- Release remains not ready: distinct physical Linux peers, WAN/NAT/blocked-UDP, actual deployed HTTP/Redis/Agent end-to-end, hard NIC/wire-rate enforcement, physical pressure/failover and independent security review remain open. No commit or push.
- Read-only preflight commands sent to the separate `joolio-builder` and `joolio-dev` hosts timed out at the Remote Desktop Commander transport; neither returned a shell result. No agent binary, files, services or firewall changes were deployed there. Distinct-host/WAN qualification therefore remains open.

## 2026-12-11 — implementation/evidence reconciliation (baseline 2e5ef0f)

Scope: current local main, including four unpublished commits above 06a44b8. This is a documentation reconciliation, not a new runtime qualification. Historical test results remain tied to their recorded revisions. Fresh checks at this baseline: domain layout/module boundaries/adapter SQL/canonical imports passed; SHA-256 verification of the three existing Dec 8 Linux-agent and unsigned Android archives passed. Those artifacts predate the Dec 10 Android changes and framework upgrade; they do not prove a current release build. No database migration, live Telegram action, full test suite or new release build was run in this reconciliation.

| Scope | Implementation evidence | Remaining acceptance |
| --- | --- | --- |
| ROXI-01A/B | 2e5ef0f: Laravel Rust 0.1.6 to 0.3.0; Cargo lock and PostgreSQL migration/API compatibility changes | Current full default/Grammers regression, isolated migration replay, release build and runtime smoke |
| ROXI-02A/B/C | 54f70c1, 34bed2e, 5c09f70: TOTP/recovery, ES256 passkeys, login step-up; historical account_security, social_auth, sharing and playlist tests | Physical WebAuthn, live Google/SMTP/MTProto, broad policy audit; no external security claim |
| ROXI-04D/21A | e9fbd2f: S3 connection registry, SigV4 probe, SSRF fence, UI and s3_storage test source | Actual S3 byte-transfer, cross-provider copy/migration, live endpoint tests |
| ROXI-12/14 | e9fbd2f, 98839a7: owner-scoped digest duplicate detection and opaque vault envelopes, UI, dedicated test sources | Full legacy mapping, restart/recovery and independent cryptographic review |
| ROXI-19 | 54f70c1, f6f5d7c, e9fbd2f: Redis/spool/worker/mesh panels, request correlation, host load and memory | Reverb, trace export, full disk/CPU telemetry and load qualification |
| ROXI-21B | c995b25, 756d2ca, f6d5dca, 34bed2e, b9e1dae, 6e0fb08: control plane, LAN E2EE, WebRTC, RemoteFs, HTTP Range and Android SAF responder; 3aa0986, dc0bff0, 7c4a50e: LAN transport fixes and Android UI; Dec 11 local work: opt-in real Linux QUIC path, scoped tickets, auto negotiation, TLS self-hosted relay and QAD/stale-hint discovery, physical Android native regression (10/10) | Separate-host QUIC, live relay/NAT/blocked UDP, mount lifecycle, cross-provider transfers, resumability, browser playback, physical Android UI/Windows/macOS and security acceptance |
| ROXI-26 | ff5bbc2, 31e7ebb, de33399, 35d42ac, 06a44b8: release workflow, Linux agent archive, unsigned split Android APKs and isolated CI configuration | Rebuild current HEAD, signed APK, native platform smoke and live staging rollout |

Checklist reconciliation: 11 narrowly evidenced existing account/authorization requirements were closed using previously recorded local acceptance (account_security, admin_observability, file_catalog, sharing_workspaces, media_playlists, sharing_grants and UX-AUDIT). Broad release and live gates remain unchecked. Counts: 923/1340 (68.88%), previously 912/1340 (68.06%); counts include cross-cutting and documentation tasks with equal checkbox weight, not percentage of production readiness. No stable IDs removed or added. The 457-row legacy audit is not declared complete.

## 2026-12-11 — Laravel Rust 0.3.0 regression checkpoint

See [TESTING.md](TESTING.md) for the initial checkpoint and completed release/opt-in evidence. Grammers suite: 497 passed, 0 failed, 37 ignored. Optimized Linux Grammers release built and isolated HTTP smoke passed with all 80 migrations, PostgreSQL/Redis readiness and Redis failure status. All 30 distinct runnable opt-in cases across default/Grammers passed, including three real authenticated Chromium/private PostgreSQL/simulator E2E suites; 10 other ignored entries are subprocess-only fixtures. Full clean default rerun after pool correction: 456 passed, 0 failed, 34 ignored across 39 groups. Fresh Chromium synthetic rerun, 96 UX combinations, 17 Persian reviews, transfer-manager browser, 95 frontend tests, 12 Mesh tests and both strict Clippy modes passed. Five scoped checklist items closed (01A.01, 01A.03, 01A.07, 24A.05, 26B.01): 928/1340 (69.25%). Actual production rollout, physical platforms, live Telegram, independent security and paired live benchmarks remain open.

## Tracking rules

- Existing branch only. Never create or switch to another branch or create a Git worktree. Original `../roxifile` is read-only.
- Stable IDs: ROXI-NNA for work packages; ROXI-NNA.NN for individual feature/engineering tasks. Never renumber or delete IDs after publication.
- Checkboxes track completion of the specific requirement; record evidence before checking one. Package implementation and validation/release status are separate.
- Implementation states: Planned, In progress, Implemented, Blocked, Experimental. Validation: Not run, Partially validated, Fully validated, Failed. Release: Not ready, Release-ready.
- P0 = critical / release-blocking; P1 = next delivery; P2 = subsequent; P3 = exploration. Continuous gates run alongside implementation, not only after earlier phases.
- Each package has dependencies (initial planning assumptions), acceptance criteria, security/performance requirements and fields for evidence, blockers and commits. Refine them during discovery; do not infer passing tests from source existence.
- New entries start Planned / Not run / Not ready; narrowly verified discovery checks may be recorded independently. The original implementation status is separately tracked in [FEATURE-PARITY.md](FEATURE-PARITY.md).
- Source: [full rewrite specification](REWRITE-PROMPT.md). Legacy requirements not yet mapped remain open in the parity register. Do not copy secrets or production data.
- Before a task is complete: understand old behavior, evaluate native Laravel and Rust options, implement, compile, pass positive/negative tests, verify authorization/concurrency/recovery/UI where relevant, update docs and record evidence. Production release also requires applicable live, security and performance gates.

## Cross-cutting P0 — Domain-first Handler / DTO / Action refactor (ROXI-REF)

Baseline: `d270786`. Inventory: [ACTION-INVENTORY.md](ACTION-INVENTORY.md). Domain ownership and minimal module contract: [ARCHITECTURE.md](ARCHITECTURE.md). Behavior-preserving refactor; do not renumber existing feature IDs. Work sequentially on main only. **Execution order (owner decision, 2026-12-06): pause further structural domain migration after the existing changes; complete the shared UI/UX baseline first. Resume ROXI-REF after the UI baseline acceptance gate below. Keep current HTTP/DTO/API contracts and completed moves intact.**

- [x] **ROXI-REF-01** Architecture foundation: revised plan and identity domain relocation complete; account tests passed.
  - [x] **ROXI-REF-01.01** Revise architecture to seven current domains and three future domains; define ownership, shared framework boundaries, compatibility and transaction rules.
  - [x] **ROXI-REF-01.02** Establish `src/domains/mod.rs` with identity first; relocate the initial action/DTO slice and owned HTTP handlers; register modules and preserve routes. Remove temporary top-level action/DTO modules when unused. Compile and rerun account tests.
- [x] **ROXI-REF-02** Identity: complete auth/account actions, including secure current-password proof and native session lifecycle.
  - [x] **ROXI-REF-02.01** Complete identity use cases; keep HTTP-only pages, middleware and error rendering at adapters; do not bypass native current-password proof or trust caller-supplied identity.
  - [x] **ROXI-REF-02.02** Review User model/policy/factory ownership and compatibility exports; retain framework auth registration and run account/security tests.
- [x] **ROXI-REF-03** Catalog: file and directory listings, edits, trash, bulk and quota integration.
  - [x] **ROXI-REF-03.01** Move catalog entry points and typed actions/DTOs; preserve IDs, pagination, visibility, owner locks and atomic bulk behavior.
  - [x] **ROXI-REF-03.02** Separate quota ownership into storage through the existing atomic admission path; no new DB schema; run catalog and quota regression.
- [x] **ROXI-REF-04** Catalog metadata/version actions and discovery domain.
  - [x] **ROXI-REF-04.01** Metadata, favorites, properties and versions; preserve revisions and pins.
  - [x] **ROXI-REF-04.02** Search, saved searches and smart folders; maintain owner-scoped queries and protected metadata boundaries.
- [x] **ROXI-REF-05** Telegram and networking: user/bot sessions, proxy management and diagnostics.
  - [x] **ROXI-REF-05.01** Networking registry/probes and CLI adapters; preserve route policy and scheduled evidence.
  - [x] **ROXI-REF-05.02** Telegram connection/auth/reconnect entry points; retain supervised runtime and provider transport. Map current transfer/runtime dependencies without breaking them.
- [x] **ROXI-REF-06** Transfers: TUS/protected ingress actions. Preserve protocol error/header semantics, bounded chunk processing, quota admission, checksum, opaque metadata, durable offsets and ingress fencing. Run TUS/protected/spool regressions.
- [x] **ROXI-REF-07** Transfers: download/preview actions. Preserve HTTP Range/HEAD, version pins, bounded streaming, cache controls and playback pressure. Run download/catalog/browser regressions.
- [x] **ROXI-REF-08** Transfers: transfer controls, retry, finalization and recovery.
  - [x] **ROXI-REF-08.01** Status/history/control actions; keep dual-progress and retry evidence.
  - [x] **ROXI-REF-08.02** Engine ownership and supervised coordination; preserve parallel/adaptive scheduling, QoS, atomic publication/materialization and recovery fencing. No algorithm rewrite. Run durable/spool/simulator/fault tests and compare existing benchmarks where applicable.
- [x] **ROXI-REF-09** Storage audit, workflows, maintenance jobs and scheduled actions.
  - [x] **ROXI-REF-09.01** Storage-object quota, audit, reconciliation, deletion and cutover ownership; catalog copy stays catalog, cache pruning stays transfers. Preserve verified retirement and provider deletion semantics.
  - [x] **ROXI-REF-09.02** Thin CLI/job/workflow entry points; review persisted job/workflow type names before moves, preserve explicit identifiers/step names and idempotency; test registration and execution.
- [x] **ROXI-REF-10** Architecture enforcement and full regression suite; remove obsolete compatibility exports only after consumers migrate, review direct SQL in adapters, dependency directions, duplicate wrappers, enabled feature combinations, frontend and performance. Future sharing/protection/media follow the new pattern when their existing roadmap phases begin.

Evidence inherited from the initial layer-first extraction (not domain migration): ten auth/account operations extracted; `cargo check --lib --locked --offline` passed (two unused imports subsequently removed); `cargo test --locked --offline --test account_security` passed 19/19 on isolated `roxi_storage_test`. 2026-12-06: domain relocation complete (actions, DTOs, account and Google HTTP adapters under src/domains/identity; root temporary modules removed; route/bootstrap imports updated). Account security tests rerun on isolated roxi_storage_test: 19 passed, zero failed (PID 570468). Scoped rustfmt and diff checks passed. User model/current-password extraction stays in ROXI-REF-02. No full-suite/live validation or commit/push.

2026-12-06 ROXI-REF-02 local completion: moved User model/factory/policy together to src/domains/identity/user.rs, preserved public crate::models exports, native model/auth registration and table. Extracted change_password, revoke_other_sessions and confirm_password into identity/actions/security.rs; private-field inputs retain native current_password validation and consume ValidRequest (not a caller-constructible Valid tuple), derive the actor from the validated request and match native auth actor before updating. Session confirmation remains bound to session/user/hash and five-minute window. Native token validation and protected 204 status stay at adapters, session/Telegram inventories stay combined in the existing action. No new routes, schema or public contract. On isolated roxi_storage_test, 20/20 account_security tests passed including new change-password proof, mismatch rejection, session revocation and confirmation invalidation (PID 611882). Cargo check --lib --locked --offline and scoped rustfmt/diff check passed. Live OAuth/mail and wider authorization/production gates remain separate. No commit/push.

Acceptance per stage: unchanged routes/CLI names, response shapes, authorization, error mapping, schema, persistence/queue identity and semantics; scoped formatting/compile checks, positive and negative regression tests on isolated DB and simulator, no live destructive tests, evidence recorded before completion. No big-bang rewrite. New features follow these boundaries while this staged refactor proceeds. A candidate action may be merged into another action or remain an engine/helper operation with explicit rationale; 128 is an inventory count, not a required file count.

2026-12-06 — ROXI-REF-03 local completion: moved the cohesive catalog implementation from support/catalog into src/domains/catalog; existing bulk/purge/copy_workflow/properties/versions/migration/audit_history/reconciliation modules are byte-identical relocations. File and Directory models/policies moved together with public models compatibility reexports. New typed Listing/Collection and response DTOs in catalog/dto.rs; list_files, list_directories and breadcrumbs in catalog/actions.rs derive owner from trusted User and retain all three original SQL literals, transactions, owner locks, visibility, cursor ordering and verification joins. Domain HTTP adapter has no direct SQL, retains native Query/Valid extraction and original route/response/status/cache contracts. Shared bulk entry parsing removes duplicate wire decoding; explicit purge confirmation remains at the HTTP boundary. Existing catalog actions are reused directly, not duplicated behind wrappers. Identity owns authenticated User ID conversion (catalog owner compatibility alias). Durable quota moved to storage/quota.rs with original admission/usage SQL unchanged; Telegram provider binding and TUS typed error mapping import storage directly. Binding transaction, serialization of competing admissions, replay-free binding and exact decimal strings retained. Existing support::catalog and catalog::quota aliases retain all callers; pending deletion, storage audit/reconciliation/cutover and publication/placement coordination remain cohesive pending ROXI-REF-09, metadata/version review and discovery pending ROXI-REF-04. No new schema, migrations, durable workflow/job identifiers, dependencies, API routes or frontend changes.

Evidence: cargo check --lib --locked --offline PID 836639 exit 0; scoped rustfmt/diff check and source-level comparison verified unchanged SQL, eight byte-identical child modules, and no direct SQL in the catalog adapter (PID 839370 exit 0). Verified test DB roxi_storage_test without exposing credentials. Sequential test PID 837553 exit 0 (76.40s): file_catalog 14/14; tus_http durable_storage_quota_rejects_growth_and_releases_only_settled_reservations 1/1; simulator storage_quota_tracks_unique_objects_versions_and_verified_reclamation 1/1 and stream_a_catalog_identity_favorites_and_quota_integrity 1/1; disposable private PostgreSQL catalog concurrency 1/1 (independent connections, metadata winners=1, opposing move winners=1, both folders visible); disposable private PostgreSQL quota race 1/1 (independent connections, winners=1, remote bytes=60, physical reserved=120, replay free). Total 19/19 targeted tests. No live Telegram or full feature matrix run in this stage. No commit/push; next ROXI-REF-04.

2026-12-06 — ROXI-REF-04 local completion: moved discovery into src/domains/discovery/{actions,dto,http}.rs and query.sql; the old support::search module is a compatibility reexport. Definition, Condition and typed result DTOs separated from use cases; direct identity owner derivation, saved-view owner locks, bounded condition validation, cursor digest and owner scope, file-only smart folders, visibility/verified-object joins and existing protected metadata restriction retained. All 11 inline SQL literals and query.sql verified unchanged, as were the seven search routes and their HTTP contracts. Existing catalog properties, favorites, metadata and version actions were already domain-owned after REF-03; kept properties.rs and versions.rs byte-identical rather than creating duplicate action wrappers. Shared canonical nonnegative BIGINT metadata revision normalization in catalog/dto.rs with new unit test; original error/status and parsing order retained. Version restore still appends immutable snapshots, and stale download/version pins are retained; transfer adapter pin SQL relocation is deferred to REF-07. No schema, dependencies, frontend or public API changes. No commit/push.

Evidence: cargo check --lib --locked --offline PID 852201 exit 0; scoped rustfmt and git diff --check; source comparison PID 854318. PID 853056 passed metadata revision unit test, properties/metadata/ownership, favorites/bulk metadata/quota, version history/purge/stale streaming, and private PostgreSQL catalog concurrency (independent connections, metadata winners=1, opposing move winners=1). Initial search test compilation failed because the EXPLAIN harness referenced the old SQL path; updated tests/search_discovery.rs to use the relocated query. Final PID 857537 exit 0: isolated search_discovery 1/1 (5.23s), file_catalog 14/14 (1.79s). Total 20 distinct targeted tests passed; zero final failures. Search EXPLAIN ANALYZE used existing trigram indexes for synthetic selective directory/file queries, execution 1.655/2.854 ms respectively (not a production benchmark). No full regression suite, live provider, or new protected-metadata functionality validated. Next ROXI-REF-05.

2026-12-06 — ROXI-REF-05 local completion: relocated the existing Telegram module to src/domains/telegram and extracted proxy, proxy_registry and proxy_probe (including extended TLS/HTTPS/DNS/DoH and durable run evidence) into src/domains/networking. Registry, session, provider (including pre-existing uncommitted changes), publication, deletion, remote_audit, orchestration, rpc, flood and TLS fixture files were byte-identical moves. Other moved files changed module imports/reexports or the exact runtime subprocess test selector only (plus scoped formatting). Existing SessionError type and downcast semantics, atomic proxy assignment SQL, session fencing, encrypted checkpoint, challenge limits, route policy, controlled reconnect, provider/transfer dependencies and durable scheduler admission preserved. support::telegram and telegram proxy reexports remain for compatibility; CLI commands and scheduler stay at composition adapters; proxy CLI and scheduled callback reference networking directly. All 73 inspected inline SQL literals (including test literals) across registry/runtime/proxy modules unchanged; all 26 explicit CLI command attributes unchanged. No schema, new API, dependencies, frontend, job/workflow identity, engine algorithm or live session changes. Storage settlement/QA CLI and transfer orchestration cleanup remain REF-08/09. No commit/push.

Evidence: cargo check --lib --locked --offline both default and grammers-client succeeded (PID 869823 exit 0); scoped rustfmt/diff check (PID 874873); SQL and CLI identity comparison (PID 874009). Test chain PID 870713 exit 0 (337.00s): proxy_registry 12/12; telegram_sessions with grammers-client 6/6; full grammers-client library 119 passed, 2 subprocess fixtures ignored at top level; telegram_provider 34/34; simulator proxy filter 6 passed, 2 crash/child fixtures ignored at top level; private PostgreSQL proxy-crash suite 1/1 explicitly executed with child processes (SIGKILL, three independent processes, max admitted=2, interrupted=2, stale samples=0, stale reply rejected, successor and cooldown preserved, scheduled recovery successful). Total 178 passing top-level tests, zero failures, excluding nested child executions. No full integration matrix, live Telegram or deployed scheduler validation. Next ROXI-REF-06.

2026-12-06 — ROXI-REF-06 local completion: introduced src/domains/transfers with ingress actions, DTOs and protocol HTTP adapters. Extracted create_tus_upload, append_tus_chunk, register_protected_upload and get_protected_upload_metadata. Creation retains atomic owner lock, spool reservation, quota/provider binding and directory placement. Protected registration consumes a normalized descriptor carrying its original validated destination and opaque metadata; existing feature flags, strict wire-shape and canonical base64/SHA-256 checks, ciphertext geometry and owner-only metadata query preserved. The two protected SQL literals are unchanged. Existing durable status, termination, expiry and prefix verification primitives reused without wrappers; adapter retains protocol/header parsing, checksum validation, response status/headers and bounded request body. Typed append outcomes retain the existing lease acquisition/append/release and offset reconciliation, including protected ingress fencing. Existing routes/middleware unchanged except module paths and formatting; no SQL or transaction remains in ingress HTTP adapters. No engine rewrite, migration, dependency, frontend, new feature or public API changes. Engine relocation and maintenance/job entry points remain REF-08/09. No commit/push.

Evidence: source comparison of both protected SQL literals and normalized route/middleware declarations (PIDs 894112, 895209); first textual route comparison was formatting-sensitive and failed, corrected comparison passed. Scoped rustfmt and git diff --check passed (PID 896585). Test chain PID 893655 exit 0 (80.42s) using verified isolated roxi_storage_test: cargo check default and grammers-client both passed; tus_http 32 passed, 1 opt-in private Redis outage test ignored; persistent_spool 17/17; durable_upload 17/17; TUS protocol unit tests 6/6. Total 72 passing tests, zero failures. No live Telegram, full integration suite or independent security audit; protected forwarding remains intentionally gated as before. Next ROXI-REF-07.

2026-12-06 — Owner-requested mandatory folder-first normalization (after REF-06, before REF-07): all seven current domains now have declaration/reexport-only root mod.rs files, with implementation grouped by responsibility even for a single file. Catalog actions (including former root implementation), DTOs, models and resource handler relocated; identity owner helper, model and HTTP handlers grouped; discovery actions, DTO, HTTP and SQL query grouped; storage quota and StorageObject model grouped; Telegram actions and runtime services separated; networking actions and proxy service grouped; all transfer HTTP handlers moved under http/handlers, ingress action/DTO grouped. Download/transfer history/status moves were byte-identical; StorageObject model byte-identical. Existing model policy/factory declarations remain colocated as recommended by the installed framework; existing engine ownership, download extraction, storage audit and durable workflow/job adapters remain future REF-07/08/09. Existing public compatibility exports, feature gates, route registrations and durable identity retained; runtime subprocess test selector and search SQL include/test paths updated. No new routes, schema, dependencies, algorithm, or product features. AGENTS.md and ARCHITECTURE.md now require this structure; scripts/check-domain-layout.sh guards domain-root and HTTP-root flat files and is wired to CI (local guard executed, hosted CI not run). ACTION-INVENTORY.md updated to current paths.

Evidence: all-targets cargo check with grammers-client succeeded (PID 904811), default cargo check and regression chain PID 906645 exit 0 (130.40s): account_security 20/20, file_catalog 14/14, proxy_registry 12/12, transfer_history 1/1, transfer_status 1/1, tus_http 32 passed (one opt-in private Redis outage test ignored), private search 1/1, Grammers telegram_sessions 6/6, exact stale session recovery subprocess test 1/1. Total 88 passing tests, zero failures. Scoped rustfmt and diff checks, layout guard, 44 unchanged web route path literals and all seven domain roots verified (PIDs 909437, 911156); byte-identical moves verified (PID 908328). No live Telegram, full regression suite or hosted CI run. No commit/push. REF-07 remains next.

2026-12-06 — ROXI-REF-07 local completion: extracted download/preview/cache/playback use cases to transfers/actions/download.rs, typed version/read/source DTOs to dto/download.rs and shared bounded range interpretation to services/range.rs. HTTP handler retains streaming, native query/input validation, response status/headers and security policy headers. All five owner-scoped operations share one authorization/visibility/version-pin helper inside their original transactions; four SQL literals unchanged; no SQL or transaction in download adapter. VerifiedSource keeps the same reader guard, QoS permit and bounded per-part reads. GET status remains read-only, POST explicitly admits cache, existing control actions and signature-only MIME/size limits preserved. Text preview converts its already bounded UTF-8 buffer to an owned String without an extra full copy. Existing transfer engine, routes, spool/cache algorithms and public API unchanged. Folder-first layout enforced. No commit/push.

Evidence: source comparison PID 922450; scoped rustfmt/diff/layout PID 925554. Backend chain PID 922116 exit 0: cargo check default and grammers-client; transfer unit 9/9, catalog 14/14, preview 3/3, range download 1/1, version history 1/1, cache regressions 23/23, playback QoS 1/1, playback feedback 3/3 including both opt-in isolated Redis tests. Frontend PID 922586 exit 0: typecheck, 60/60 unit tests, production build. Private PostgreSQL/real HTTP E2E PID 926283: document preview 1/1 (6 types rendered, 9 rejected), media preview 1/1 (5 rendered, 2 rejected, explicit remote cache, range/seek), playback capacity 1/1 (reserved lanes, disconnected slot reused, verified range bytes). Initial full file-manager browser test timed out because the prior UX redesign moved global Trash from a toolbar button to a sidebar link; updated only its two navigation selectors in tests/frontend/file-manager-e2e.mjs, preserving all assertions. Rerun PID 929711 exit 0: authenticated browser TUS upload, verified remote-cache bytes, metadata, copy/move/trash/restore, purge, provider settlement and quota reclamation all passed. Total 59 passing Rust tests including four E2E cases and 60 frontend unit tests (119 distinct successful final validations); one initial stale-selector failure corrected. Playback synthetic A/B timings are observations only, not a throughput guarantee. No live Telegram, full integration suite, deployed CI or independent security audit. Next REF-08.

2026-12-06 — ROXI-REF-08 local completion: extracted status/history/retry actions and typed status/history DTOs from the existing transfer HTTP handlers. Owner scoping, decimal ID/byte strings, nullable keys, limits, keyset cursors, independent ingress/confirmed counters, retry/flood deadlines and manual-retry fence/evidence remain unchanged. All four status/history SQL literals and the retry adapter behavior are preserved; transfer HTTP adapters no longer contain direct SQL or transactions. Relocated the entire 20-file concrete engine from support/transfers into domains/transfers/services/engine, preserving the nested durable privacy hierarchy, canonical imports and compatibility reexport. Extracted forward and supervised dispatch loops into transfers/services/worker; CLI keeps operator confirmation, configuration validation, exclusive supervisor admission guard and shutdown setup. No engine algorithm, API route, schema, dependencies, frontend or persisted job/workflow/event identities changed. The fenced maintenance job and storage audit/workflow adapter review remain REF-09.

Evidence: normalized engine source comparison (20 files unchanged apart from import paths/order and one subprocess fixture selector), command attributes and unchanged registered job/workflow/event sources checked in PID 943252; worker loop comparison and 24 upload/12 download DTO keys checked in PID 952098. First strict source comparison detected only rustfmt import reordering; normalized comparison passed. Global rustfmt, layout guard, diff checks and no direct SQL/transaction in transfer HTTP confirmed in PID 951482. Default and grammers-client cargo checks passed. PID 943252 exit 0: transfer status/history 2/2, durable_upload 17/17, persistent_spool 17/17, tus_http 32 passed (one opt-in private Redis test ignored), Grammers library 119 passed (two child fixtures ignored), telegram_provider 34/34, full default simulator 160 passed (30 opt-in/child tests ignored initially). Total 381 passing Rust tests. PID 947226 exit 0: real Chromium with synthetic loopback transfer API passed dual progress, independent rates/ETAs, retry, offline/online, history, measured exact download, theme and RTL/mobile. Desktop screenshots: /tmp/roxifile-transfer-ux07-desktop-947226.png, /tmp/roxifile-download-dual-progress-947226.png, /tmp/roxifile-transfer-ux07-rtl-mobile-947226.png (local device only).

Private PostgreSQL fault chain PID 949674 exit 0: 8/8 additional tests passed (worker/database crash, HTTP PATCH crash, publication receipt crash, overlapping ingress/forwarding with backlog, ACK outage, active cancellation, Grammers worker ownership SIGKILL, playback capacity/client disconnect). Exact verification and no unknown replay/publication duplication retained. Fresh local 4 MiB simulator widths 1/2/4/8: 971/655/628/440 ms upload, peak 1/2/4/8, eight parts and destination verification each. Four benchmark executions repeat already-passing simulator cases; total 389 distinct successful Rust tests / 393 executions, plus Chromium suite. Historical ROXI-07-GATE width-1 observations 785/814/844 ms, width-2 620 ms, width-4 452/479/485 ms and width-8 380 ms; current absolute samples are slower, but host load and timing conditions are not controlled. Fresh width 4 was 35.3% shorter and width 8 54.7% shorter than the fresh sequential observation. These measurements do not establish non-regression or an algorithmic performance change. The 50 MiB+17 B simulator test passed; full-process RSS is not comparable to historical isolated RSS runs. No live MTProto, full cross-feature release matrix, all opt-in fault/Redis cases, deployed CI or independent security audit. No commit/push. Next ROXI-REF-09.

2026-12-06 — ROXI-REF-09 local completion: moved storage audit history, reconciliation and verified migration/cutover from catalog into storage/actions; audit/history/incident and repair inspection DTOs under storage/dto. Quota and StorageObject retain storage ownership. Moved durable reclamation receipt to storage/actions/deletion and extracted operator-only deletion preflight; actual single-attempt destructive provider RPC and independent absence reconciliation remain Telegram-owned. Catalog copy remains catalog; spool/cache and physical verified retirement remain transfer-engine-owned. Spool repair status now uses typed domain query instead of CLI SQL. Catalog/spool operator adapters have no direct SQL; Telegram operational deletion preflight uses storage action; QA/benchmark fixture SQL remains in CLI for final REF-10 review. Atomic owner locks, verified placement/version pins, audit incident semantics, deletion tombstones and quota release fences unchanged. Extracted maintenance action with identical fenced phases and optional metrics event behavior. Moved native maintenance Job to transfers/jobs/maintenance.rs with explicit original default identifier app::jobs::TransferMaintenance, verified from installed Laravel Rust 0.1.6 job naming contract and app crate name; queue/retry/backoff/timeout and input schema unchanged. Catalog copy and storage cutover workflows now in their owning domains, explicit identifiers roxifile.catalog.copy.v1 and roxifile.storage.verified-cutover.v1, input fields, step names, I/O scope and output types unchanged. Existing public jobs/workflows/catalog/provider aliases retained. Central scheduler, event/listener identities and worker metrics tick retained. No migrations, frontend, routes or provider algorithms changed.

Evidence: all-targets cargo check with grammers-client (PID 971579), default check and targeted regression chain PID 972648 exit 0: TUS 32 plus explicitly executed private Redis maintenance outage/restart 1, audit 10, storage 10 (5 overlap audit tests, private quota initially ignored), provider deletion 6, repair 6 (extended existing real CLI test for owner/target/cursor isolation and generations), retirement 1, native catalog copy workflow 1, durable recovery 4, file catalog 14, persistent spool 17. Both durable database workflows executed and replay receipts preserved. Existing maintenance test asserts legacy Job::NAME and queue, executes handler under correct/wrong spool roots, held/released lock and replay; Redis test exercises queued dispatch, outage fallback and restart. 97 distinct tests / 102 executions. Private chain PID 976680 exit 0: storage quota concurrent admission 1/1, independent connections exactly one winner, replay free; host recovery 1/1 using actual Grammers runtime with synthetic snapshot and private PostgreSQL, two worker SIGKILLs and two database restarts, original spool/quotas retained, copied lock/wrong root rejected, no unknown replay. Total 99 distinct successful Rust tests / 104 successful executions. No actual host reboot. Source comparison PID 974451 confirmed unchanged SQL literals (audit history 11, migration 5, reconciliation 1, plus deletion/preflight/repair), unchanged workflow payload fields/step names/output types and maintenance sequence, queue options; global formatting, layout and diff checks passed. Test assertion helper corrected to installed framework's assert_successful before test compilation. No live MTProto, independently deployed queue worker, full release matrix or hosted CI run. Compatibility removal and QA CLI review are REF-10. No commit/push. Next ROXI-REF-10.

2026-12-06 — ROXI-REF-10 local architecture acceptance: removed src/support and obsolete catalog/storage and Telegram/networking/reclamation aliases after migrating all internal and integration-test consumers to owning domain imports. Retained intentional framework model/job/workflow export facades and durable identifiers. Extracted local QA database guards, fixture creation/reservation and verification into telegram/actions/qa.rs; confirmation, bounded RPC orchestration and logging remain at CLI. Only the literal infrastructure readiness SELECT 1 probe remains as adapter SQL. Added real command regression that rejects live QA preparation in the testing environment without creating a QA user. Reviewed reciprocal durable dependencies in ARCHITECTURE.md; no artificial cycle-breaking or algorithm rewrite. Seven domains, 127 Rust files at structural audit, 44 web route paths and Telegram command attributes preserved; no schema/dependency change. Enhanced source-level folder/category/root/SQL/legacy import guard and CI feature matrix and frontend unit-test step. No claim of AST-level authorization proof.

Evidence: full default and grammers-client suites PID 984121 exit 0: 401 and 442 passing tests respectively, zero failures, 33 and 36 ignored opt-in/child cases respectively (843 successful executions, not distinct tests). Private Search and catalog concurrency, Redis queue/transfer outage, restart and playback feedback PID 999005 exit 0: 8 additional successful executions, one repeated case; exact metadata/opposing-move winners each 1. Frontend typecheck and 60/60 unit tests PID 985452; formatting/lint and production build PID 988223, initial browser run exposed a stale-row timing race in the test after catalog reload. Adjusted click helper to await an existing row atomically, retaining assertions. PID 992051 exit 0: File Manager, search, settings/auth, transfer manager and isolated Music/Gallery/Sharing fixtures; 24 production and 24 isolated-design UX combinations passed. The fixture build reports a chunk-size advisory. Formatting-only frontend fixes in byte-units and dropped-files test. Rust Clippy strict all-targets Default exit 0 PID 1036768 and Grammers exit 0 PID 1038165 after style-only fixes (field shorthand, test module position, precomputed string comparisons retaining string type, unnecessary borrows and equivalent if-let chains). Full runtime suites were executed before those final Clippy-only corrections, not repeated afterward. Layout and diff checks pass. No fresh live Telegram, complete opt-in fault matrix, deployed CI or independent security audit. Architecture refactor local acceptance is not feature parity or production release readiness.

## Cross-cutting — Product UX and UI modernization (ROXI-UX)

See [PRODUCT-UX.md](PRODUCT-UX.md). One shared Shadcn rust-react / UI SDK visual system for Files, Music and Gallery. Scope is product interaction redesign, not merely component replacement. Foundation and existing features are P0 within the refactor; new media/sharing features retain their product-phase dependencies and priority. Do not renumber ROXI-REF or Phase 16/17 IDs.

### UX and refactor sequence (2026-12-06)

1. Finish the UX audit and shared visual baseline (ROXI-UX-01/02/03). The shell and starter-kit installation already have recorded local validation.
2. Redesign the existing user-facing screens and interactions on their current backend contracts: account/settings, file manager, search, transfers, storage and advanced settings (ROXI-UX-04–08). Keep changes frontend-focused; only narrowly necessary backend compatibility/security fixes are allowed, with evidence. Do not start new structural domain moves as prerequisites for styling.
3. Establish consistent Music and Gallery layouts, responsive interaction and persistent-player/viewer component contracts (design-only fixtures where real backend capability is not ready). Treat this as a visual baseline under ROXI-UX-09/10, not completion of their product features. Do not expose fake data, nonfunctional routes or inactive navigation in the normal app. Sharing/workspace layouts are likewise optional design fixtures until real features exist.
4. Review the shared UI baseline (ROXI-UX-12 local design/interaction gate): visual consistency, responsive and RTL/LTR behavior, themes, accessibility, usable navigation, preservation of existing feature flows, frontend and Chromium regressions. Record limitations. This is not the final product release gate.
5. Resume remaining backend refactors from ROXI-REF-03 onward, domain by domain, against the agreed frontend contracts; ROXI-REF-02 was completed locally during the paired UX-04 execution. Complete new Music/Gallery/Sharing capabilities with real APIs, permissions and data in their original product phases. Final ROXI-UX-12 and ROXI-REF-10 release checks still require real feature integration.

- [x] **ROXI-UX-01** UX audit, task flows, menu and capability map — completed retrospectively against actual routes and feature gates; see UX-AUDIT.md.
- [x] **ROXI-UX-02** Controlled starter-kit component/theme adoption, lockfile, primitive smoke test and build (full accessibility review remains ROXI-UX-12).
- [x] **ROXI-UX-03** Shared shell, Files/Music/Gallery switcher (only active modules), responsive navigation, theme and RTL, persistent player/transfer layout slots.
- [x] **ROXI-UX-04** Identity/settings UI on existing contracts; ROXI-REF-02 also completed locally in this paired execution before the UI baseline gate.
- [x] **ROXI-UX-05** Catalog/File Manager UI on existing contracts; preserve existing interactions.
- [x] **ROXI-UX-06** Discovery and search UI on existing contracts.
- [x] **ROXI-UX-07** Compact transfer manager UI; preserve transfer-engine behavior.
- [x] **ROXI-UX-08** Storage and advanced settings UI; expose only supported controls.
- [x] **ROXI-UX-09** Music library and persistent compact player. Phase 16 production components are wired and locally tested. Live playback validation remains open.
- [x] **ROXI-UX-10** Gallery photo/video timeline, albums, viewer and contextual metadata — Priority 2.3 (2026-12-28) adds migration #125 (`2026_12_28_000001_create_gallery_albums_and_exif`: `gallery_albums`, `gallery_album_items`, `media_object_exif`), native models/policy (`GalleryAlbum`, `GalleryAlbumPolicy`, `GalleryAlbumItem`, `MediaObjectExif`), pure-Rust bounded EXIF & image dimension parser (`src/domains/media/services/exif.rs` for JPEG/PNG/WebP/GIF/TIFF, zero `unsafe`/new deps), automatic capture during verified upload finalization (`materialize_verified_with_exif`), owner-scoped album CRUD & item assignment (`POST`/`PATCH`/`DELETE /media/gallery/albums*`, non-destructive item/album removal), on-demand `POST /media/gallery/items/{id}/exif/extract`, month/camera/album filtering on `GET /media/gallery`, and production `Gallery/Index.tsx` Albums view, UTC date-grouped timeline, accessible checkbox multi-select bar, and viewer EXIF drawer. Local evidence (`APP_ENV=testing`, `--test-threads=1`): `check-domain-layout.sh` OK, `cargo fmt` OK, strict `clippy` (default & `grammers-client`) OK, `domains::media::services::exif` **6/6**, `media_gallery` **4/4**, `telegram_managed_inbox` **6/6**, `telegram_provider` **34/34**, `vp check` (266 formatted / 248 checked, 0 warnings/errors), `tsc --noEmit`, `npm run test:frontend` (**192/192**), `npm run build` (`2.71s`), Chromium `offline-restart-browser.mjs` (incl. `ROXI-13D`, `ROXI-14F.10`, `ROXI-14F.11`), `transfer-manager-browser.mjs`, `npm run test:browser` (incl. Priority 2.3 Albums/timeline/EXIF 390px FA RTL, Priority 2.1, **92** UX combinations, **19** Persian reviews), and headless **Firefox 162.0.1** WebDriver BiDi smoke check (`/gallery` item/albums/date group + `/account?section=advanced` OPFS/IndexedDB with `fileSystemAccess: false`, `jsErrors: 0`). Physical OS directory picker (`ROXI-13-GATE.04`), Safari QA, `> 200 MiB` browser quota (`ROXI-13E.05`), and live Telegram/Mesh QA remain open.
- [x] **ROXI-UX-11** Sharing and workspaces — local design baseline only; Phase 15 production grant, workspace, request and authorization integration remains open.
- [ ] **ROXI-UX-12** Product UX acceptance reopened after review. Local browser regression evidence remains valid for the scenarios exercised. Current acceptance criteria and outstanding validation are recorded in UX-AUDIT.md.
  - Layout follow-up: Files, Search, Account and Admin Users share page insets, heading styles and section spacing. The shell breadcrumb aligns with the content through scrollbar changes in LTR and RTL. Welcome, Error and authentication share the responsive page gutter. Local verification passed TypeScript, lint, production build, 60 frontend tests and 28 Chromium combinations with production assets and synthetic responses, including the new cross-page geometry assertions.

2026-12-06 initial implementation: pinned upstream shadcn/laravel-starter-kits rust-react registry commit ff806c1227229620d05c49fb63c3acfd1004e1c9, 30 registry files including 25 primitives, two hooks, utils, components.json and merged app.css; license retained in docs/SHADCN-LICENSE.md. Exact UI SDK 0.1.0-beta.24, shadcn 4.24.0 and registry dependency versions locked. Preserved reduced-motion CSS and system dark preference; first AccountForm slice adopts Button/Input/Label/Card with existing Inertia form contracts. TypeScript, 41 frontend tests, production build and existing Chromium file-manager regression passed (PIDs 574096, 575083). Expanded Chromium suite passed (PID 577837), including UI SDK login label/input/button, Google link, dark/light system preference switching, FormData field serialization and mobile containment. Synthetic screenshots: /tmp/roxifile-browser-FeyhQ8/file-manager-rtl-mobile.png and /tmp/roxifile-browser-FeyhQ8/auth-starter-kit-mobile.png. Scoped Vite Plus lint passed: 0 warnings/errors. Login submission itself was not tested by the synthetic browser; Rust account_security tests cover backend authentication. Full shell, locale/theme preference control, settings, Music and Gallery remain open. No new commit/push.

2026-12-06 ROXI-UX-03 local completion: persistent Inertia AppShell replaces TransferLayout across Files, Search and Account; starter-kit sidebar grouping/menu and breadcrumb primitives, active route navigation, typed active workspace registry, responsive RTL native modal navigation with focus restoration, shared locale and light/dark/system preferences persisted locally, catalog navigation guard, and independent scroll content plus reserved player/transfer slots. Only Files is registered; Music/Gallery remain gated until ROXI-UX-09/10. Transfer manager remains mounted and in flow, not an overlay; underlying engine unchanged. Folder breadcrumbs and contextual operations remain in Files. TypeScript, 41/41 frontend tests (PID 593196), scoped formatting/lint (0 warnings/errors), production build and final Chromium fixture suite (PID 596353) passed. Browser verified persistent shell/transfer DOM across three routes, theme override/system mode, active-only navigation, RTL mobile dialog/focus and transfer/content separation collapsed and expanded; existing file-manager, media-preview, offline and auth smoke scenarios passed. First browser attempt failed on a CDP DOM serialization in the new test harness, fixed and rerun successfully. Screenshots: /tmp/roxifile-browser-0csgHG/shell-desktop.png, /tmp/roxifile-browser-0csgHG/file-manager-rtl-mobile.png, /tmp/roxifile-browser-0csgHG/auth-starter-kit-mobile.png. Full account localization and redesign remain UX-04; full media, accessibility and release/live validation remain later tasks. No Rust/schema changes, no commit/push for this task.

2026-12-06 ROXI-UX-04 local completion: all six auth modes share starter-kit cards, theme/language controls, localized EN/FA labels and known status messages, accessible field errors and RTL; preserve existing form fields, Google redirect, native remember checkbox, reset token and read-only email, logout/offline clearing. Account settings separates Profile, Password, Sensitive operations, Devices & sessions, and Storage connections; one form mounted per section, pending navigation guard, neutral components, owner-scoped inventory, advanced connection details collapsed, no invented routes. Backend paired ROXI-REF-02 complete locally. TypeScript, 41/41 frontend tests, scoped lint (0 warnings/errors), production build and final Chromium fixture suite passed (PID 611613); browser verified profile, form field serialization, session/connection inventory, RTL mobile settings and all six auth modes, plus existing catalog/preview/offline/shell regressions. Screenshots: /tmp/roxifile-browser-N6V4HQ/account-settings-rtl-mobile.png and /tmp/roxifile-browser-N6V4HQ/auth-starter-kit-mobile.png. Browser auth/account POSTs not performed; Rust HTTP tests cover actual mutations. Server/framework validation errors remain original English when not translated; full error-message localization, live OAuth/mail, MFA/passkeys and full accessibility/release review are separate gates. No commit/push.

2026-12-06 ROXI-UX-05 local completion: redesigned the existing Files page with neutral starter-kit tokens, compact toolbar, functional Upload entry to the existing persistent TransferManager (current folder selected), New folder, contextual collection/trash controls, shared breadcrumb primitives, selection-dependent actions, responsive fixed-layout semantic table, Lucide MIME icons, tag badges, loading skeleton, context-specific empty/error states, and on-demand shortcuts/download help. Mobile folds size/type into the name cell without horizontal table overflow in the tested 390px viewport. Retained native dialog/focus, row identity, selection cap, context menu, keyboard and drag/drop, version/offline/download/metadata/trash contracts; existing detail/preview/picker components use the same visual tokens. No new routes, schema, catalog domain moves or transfer-engine changes. Upload entry opens the existing upload panel; actual provider upload not part of this test. TypeScript, 41/41 frontend tests, production build and scoped lint (0 warnings/errors) passed (PIDs 626937, 628935). Final Chromium production-built fixture passed the new upload-panel/new-folder dialog/error recovery/table containment scenarios and all existing catalog, preview, offline, auth and shell regressions (PID 628935). PostgreSQL file_catalog passed 14/14 on isolated roxi_storage_test (PID 629728). Screenshots: /tmp/roxifile-browser-pPuV91/catalog-desktop.png, catalog-mobile.png and file-manager-rtl-mobile.png. No live provider QA, broad accessibility or final release certification; ROXI-REF-03/04 stay deferred to the UI baseline gate.

2026-12-06 ROXI-UX-06 local completion: rebuilt Search around a focused query field, basic type/match/sort controls, on-demand advanced filters and bounded nested AND/OR editor, active filter badges, reset, compact typed result rows, cursor pagination and accessible loading/empty/error/retry states. Saved searches and smart folders live in an on-demand section; existing create/edit/apply/delete contracts retained with explicit delete confirmation, separate loading/mutation feedback, and independent result/saved-view requests. Resetting filters clears unapplied condition drafts and repeated reset does not leave results stuck loading. No backend changes, no fake search routes. Browser verified query debounce, keyboard navigation and focus return, exact BIGINT result links, pagination, advanced filters, condition application, smart-folder create/edit/load/cancel/delete, reset, no-result/error/retry and RTL mobile geometry using synthetic endpoint fixtures. Initial typecheck exposed numeric UI SDK Input values (converted to strings without changing JSON types); later expanded browser test passed new UX scenarios but exposed shared catalog request-counter contamination, fixed by separating saved-view request accounting. Final full suite PID 628935 exit 0. Existing private Search Discovery integration explicitly executed under repository lock with scripts/qa-search-local.sh (PID 630791): 1 passed, 0 failed, 5.09s test runtime, disposable PostgreSQL only. Screenshots: /tmp/roxifile-browser-pPuV91/search-desktop.png and search-rtl-mobile.png. Full visual/accessibility and live integration release gate, deeper tag/music/path search, and future protected metadata remain open. No commit/push for UX-05/06.

2026-12-06 ROXI-UX-07 local completion: compact persistent transfer summary, upload/download/attention counts, All/Uploads/Downloads/History views and upload-state filters, neutral starter-kit styling, on-demand technical details and existing guarded controls. Following user feedback, one shared DualProgress component now uses a single horizontal track with overlapping light first-stage and dark second-stage fills, independent accessible values, labels, bytes and upload rates. Upload uses real browser ingress and Telegram confirmed bytes, retaining final verification gate. Download uses confirmed cache bytes from Telegram; the second browser-managed stage is explicitly unavailable rather than displaying invented progress. Native download links and engine semantics remain unchanged. Current-folder Upload opens upload view; view switching preserves queue/offset/history. Unauthorized polling clears owner-scoped history. TypeScript, scoped lint, 44/44 tests and production build passed. Final dedicated Chromium fixture PID 659320 exit 0 (70.93s) verified overlapping two-stage upload geometry/colors, known download cache progress and honest unknown browser progress, filters, unchanged offset, history, interrupted PATCH, offline/online, 507 recovery, guarded retry, exact-source reselection, full browser restart, verified completion, notification consent/deduplication, ETA/speed/countdown, native filename, theme and RTL. Earlier harness runs exposed premature offset and selection assertions, obsolete text selector and async theme-class assertion; fixed test synchronization/selectors. Screenshots: /tmp/roxifile-transfer-ux07-desktop-659320.png, /tmp/roxifile-download-dual-progress-659320.png, /tmp/roxifile-transfer-ux07-rtl-mobile-659320.png. Live provider and release/accessibility validation remain separate.

2026-12-06 ROXI-UX-08 local completion: Account Settings adds Storage Usage using existing authenticated GET /files/quota, charged/available/limit and verified/reserved/retirement pending breakdown, exact BigInt numeric aggregate parsing and bounded progress, on-demand logical file count/size, explicit quota vs logical references vs device disk distinction. Inconsistent or failed responses fail closed with refresh. Existing connection inventory and advanced Telegram details preserved. Advanced Settings shares real theme/language preferences with shell, detects browser offline capability and shows actual per-file/account limits plus on-demand origin-wide browser storage estimate (not exact offline consumption). No invented controls for quota mutation, proxy or Telegram setup. Three added quota unit tests; 44/44 frontend tests, TypeScript, scoped lint and production build passed. Full production Chromium catalog/search/account/shell suite PID 662942 exit 0 (25.26s), verifies quota error/retry/malformed response, exact aggregates, RTL, offline limits and shared preferences plus existing regressions. Real isolated PostgreSQL quota contract test PID 645906 passed 1/1 on roxi_storage_test. Storage screenshots: /tmp/roxifile-browser-XG6urp/storage-desktop.png, storage-rtl-mobile.png, advanced-settings-desktop.png. No Rust/schema changes for these UI stages. No commit/push.

2026-12-06 ROXI-UX-09 local design baseline: inspected Rust routes/migrations and Phase 16: only existing file/audio preview and playback feedback exist; no authenticated music library, playlist or chat-sync API. Created reusable feature-local MusicLibrary, MusicPlayerBar, useMusicPlayer, Artwork, Waveform and queue/time helpers under resources/js/components/music. Shared AppShell accepts a capability registry, workspace navigation and optional non-overlay player slot; default production registry remains Files-only. Test-only Inertia entry under tests/frontend/music-fixture imports the same shell and real Files page, with fixture library/playlist data and original generated 30-second PCM WAV tones served by loopback HTTP; separate temporary build never deployed to public/build. Library offers responsive compact rows, title/artist/album search, client sorting and 20-row pagination, album/artist filtering, favorite and recent views, playlist display, current-track indicator and focus. Single real HTMLAudioElement supports user-initiated play/pause, seek, next/previous, shuffle/repeat, queue, volume, error state and optional actual Web Audio waveform (animation stopped on reduced motion/paused). Two-row mobile player, collapsed queue/options by default, RTL/light/dark and independent transfer slot. Persistent fixture shell preserves audio and transfer instances across Inertia navigation between Music and actual Files. Logout/offline scope event, storage changes, pagehide and teardown clear/stop playback; real owner binding and authorization integration remain Phase 16. No new Rust routes, migrations, fake production navigation or media storage engine. Track/playlist state is fixture-local in memory, no persistent library CRUD, listening analytics, real offline music, Telegram sync or restored playback across reload; no Phase 16 product task marked complete. Media session, crossfade, saved playback position, dynamic title/favicon, full queue editing, alternate visualization modes, provider streaming/QoS integration, large server-paginated libraries and live authorization remain open.

Evidence: main and fixture TypeScript, scoped lint (0 warnings/errors), 53/53 frontend tests (3 new queue/time tests), production build and isolated Chromium fixture passed PID 722011 exit 0. Real user-gesture playback, seek slider, queue, next/previous, repeat/shuffle controls, actual waveform pixels and reduced-motion still frame, search/empty/pagination, playlist/favorites views, focus-current, same native audio/transfer DOM across Inertia routes, 390px mobile RTL dark and simultaneous queue/transfer geometry, scope reset. Initial synthetic click was rejected by autoplay policy and DOM assignment caused CDP serialization error; corrected harness, not relaxed browser policy. Final screenshots inspected for desktop and settled dark mobile contrast: /tmp/roxifile-music-evidence-722011/ (music-library-desktop.png, music-queue-desktop.png, music-waveform-desktop.png, music-transfer-desktop.png, music-rtl-mobile.png, music-dark-rtl-mobile.png, music-rtl-mobile-queue-transfers.png). Fixture-only build reports 525.92 kB main chunk warning; production build succeeded and fixture track names/routes/tones absent from production JS. Full catalog/search/account/native download/OPFS/browser regression and dedicated transfer regression passed in the same sequential PID 724108, exit 0 (78.46s), including measured browser download, retry/restart, dual progress and notifications. No commit/push.

2026-12-06 ROXI-UX-10 local design baseline: inspected authenticated routes, domain modules and migrations; existing file image/video preview and download exist, but no gallery index, authorized thumbnail service, capture metadata or album API. Added reusable feature-local GalleryLibrary, GalleryThumbnail, GalleryViewer and typed gallery-state helpers under resources/js/components/gallery. The existing isolated Music fixture now registers Gallery and renders the real shared Inertia AppShell and Files page; production registry remains Files-only. Responsive photo/video timeline with lazy thumbnails, exact calendar-day grouping (capture date preferred; explicitly labeled added-date fallback; unknown group), search/type/Gregorian-month filters, 24-item client-side batches, album overview and favorites, bounded 100-item selection and fixture-only album membership add/remove without deleting original. Viewer uses native full-viewport modal dialog, focus restoration, keyboard navigation with RTL reversal, image zoom, real video controls and source release on close/navigation, collapsible metadata, missing/broken media and retry, optional original download link, and scope/pagehide cleanup. Actual PNG raster artwork and MP4 video generated by test-only Node/FFmpeg code; audio and transfers persist across all three fixture workspaces. No new Rust routes, migrations, production nav entries, storage engines or real gallery features claimed. Album/favorite mutations and sample capture metadata are test-only; production thumbnail authorization, capture metadata extraction, durable albums, server-side pagination, storage/transfer integration, offline, sharing/trash and release/security QA remain open.

2026-12-07 — ROXI-UX-10 production Gallery backend & workspace completion: added owner-scoped `GET /media/gallery` query (`src/domains/media/{dto,actions,http/handlers}/gallery.rs`) over verified, non-trashed, non-protected image/video objects with kind/favorite/normalized-search filters and bounded pagination, plus `GET /gallery` Inertia page (`src/domains/media/http/handlers/pages.rs`, registered in `src/routes/web.rs`). Registered the `gallery` workspace in `resources/js/layouts/workspaces.ts` and Gallery navigation links in `resources/js/layouts/AppShell.tsx`, and implemented `resources/js/pages/Gallery/Index.tsx` wired to `GET /media/gallery` and `PATCH /files/{id}/favorite` (responsive grid, `/files/{id}/preview` streaming, lightbox viewer with keyboard navigation & on-demand metadata; zero fake sample items). Verified `bash scripts/check-domain-layout.sh`, `cargo fmt`, `cargo clippy --all-targets -- -D warnings` (default + `grammers-client`), `cargo test --test media_gallery` (2/2), `npm run types:check`, `npm run check`, `npm run test:frontend` (89/89), `npm run build`, and `npm run test:browser` (Gallery grid/viewer/390px RTL, 96 production UX combinations, and 17 Persian menu/panel reviews). Durable gallery albums and server-side EXIF capture metadata remain open.

Evidence: main and fixture TypeScript, scoped lint (0 warnings/errors), 57/57 frontend tests (4 new gallery-state tests, PID 765647 exit 0), final combined Music/Gallery Chromium fixture PID 775782 exit 0 (20.45s), including real decoded PNG, missing/corrupt thumbnail, date/type/search/empty, loading/error/retry, pagination, actual zoom, metadata exact byte count, native download exact saved bytes, real MP4 playback and source cleanup, album membership without deleting file, favorite views, keyboard/focus restoration and RTL/dark mobile, persistent same audio/transfer DOM, and scope reset. Initial browser run failed to deliver Escape correctly via CDP; fixed native key code and reran successfully. Inspected timeline and mobile viewer screenshots; corrected RTL position count and month labeling, then reran. Screenshots: /tmp/roxifile-music-evidence-775782/ (gallery-timeline-desktop.png, gallery-albums-desktop.png, gallery-viewer-desktop.png, gallery-video-desktop.png, gallery-dark-rtl-mobile.png, gallery-viewer-dark-rtl-mobile.png). Main production build and both full existing browser regressions passed PID 773422 exit 0 (81.89s), including measured download, TUS recovery, catalog/preview/offline/auth and localization. Fixture-only build warns of 549.68 kB main chunk; FFmpeg with libx264 is required by the isolated test. No production backend changes, no commit/push.

2026-12-06 ROXI-UX-11 local design baseline: inspected authenticated Rust routes/migrations and Phase 15 (no operational sharing/workspace/request endpoints). Read-only legacy ManageWorkspaces and request contracts confirm ordered viewer/downloader/uploader/editor/manager/owner roles. Added feature-local SharingPanel, WorkspacePanel and typed sharing-state helpers. Isolated shared Inertia design fixture adds Shared by me, Shared with me, File requests and Shared workspaces under Files, not a fourth media mode. Private verified-recipient form default, optional public-link audience, expiration, download/submission limits, optional password input, active/expired/exhausted/revoked status, search and explicit revoke confirmation. Encrypted files excluded until reviewed grants exist; upload-only request form separate from download grants. Incoming-copy request state retains the original share and does not claim copied bytes; view-only and encrypted copy controls excluded. Workspace list and files/effective-role, members, activity tabs, owner/manager delegation boundaries, invitation pending/revoke and explicit role-change/member-removal confirmation. Viewer has no management controls or member email display. All mutations and sample identity/recipient checks are in-memory fixture only; no issued token, password persistence, real invitation, upload, download grant or actual authorization proof. Production menu, routes and database remain unchanged. Actual public/private link issuance/copy/consumption, authentication, atomic limits, request quotas/submissions/receipts, durable member/invitation lifecycle and acceptance, workspace editing/delegated uploads, comments/activity, independent-copy engine, encryption grants and release QA remain Phase 15.

Evidence: main and fixture TypeScript, scoped lint (0 warnings/errors), 60/60 frontend tests (3 added sharing-state tests, PID 790203 exit 0), final combined Music/Gallery/Sharing Chromium fixture PID 794882 exit 0 (27.45s). Verified private default, encrypted exclusion, simulated recipient failure, limit validation, password not retained in rendered records, revoke/cancel, incoming copy eligibility and retained source, upload-only form, owner/manager/viewer controls, pending invitation, member role change/cancel/removal and revocation, dark mobile RTL containment. Two initial browser runs failed on numeric CSS member selectors; corrected test expression escaping and reran. Screenshots reviewed: /tmp/roxifile-music-evidence-794882/ (sharing-outgoing-desktop.png, sharing-create-desktop.png, sharing-requests-desktop.png, shared-workspaces-desktop.png, workspace-members-desktop.png, workspace-dark-rtl-mobile.png). Production build, full catalog/account Chromium regression and dedicated transfer regression all passed in PID 796144, exit 0 (83.00s), including measured browser download, retry/restart, dual progress and notifications. Fixture-only build warns of 580.60 kB main chunk; production build succeeded and sharing fixture names/data absent from production JS. No backend/schema changes, no commit/push.

2026-12-06 — ROXI-UX-01 and ROXI-UX-12 local design/interaction gate completed. New docs/UX-AUDIT.md maps the actual production route and capability boundaries, contextual file actions, supported account/transfer/offline flows, and fixture-only Music/Gallery/Sharing. Completed retrospective UX audit after initial implementation. Replaced stock WebGPU Welcome with neutral localized product entry using existing routes; redesigned Error with status headings and preserved server detail; shared AppearanceControls and once-initialized root locale synchronization; stronger input/focus and error-text contrast, keyboard skip-to-content. No new backend routes/schema or feature activation. Production root no longer bundles terrain/sky, old source/dependencies retained for later cleanup. Actual Chromium AX/layout/contrast smoke checks across six production and six isolated design views, four configurations each (320/390/1280 widths, EN/FA and light/dark): 48/48, one main and H1 each, named focusable controls for audited roles, no horizontal overflow/overlap, Tab/Enter skip link. Sampled minimum ratios foreground 18.97, muted 4.74, danger 7.21, focus 6.79, input 3.23 against background. Existing system preference, modal/drawer, reduced motion and player/transfer interactions covered by prior and repeated browser suites. Main and fixture TypeScript, 60/60 frontend tests, lint 111 files zero warnings/errors, production build, diff check. Production full browser PID 823014 exit 0 (31.39s), 24 combinations; isolated Music/Gallery/Sharing PID 824853 exit 0 (18.78s), 24 combinations; final types/tests/lint and dedicated measured download/TUS recovery/transfer browser regression PID 827202 exit 0 (81.92s). Evidence: /tmp/roxifile-browser-ofRi64/ux-audit-production.json and /tmp/roxifile-music-evidence-824853/ux-audit-design.json, screenshot directories and /tmp/roxifile-download-dual-progress-827202.png. Local ROXI-UX checklist 12/12; next ROXI-REF-03 catalog domain. Full WCAG/manual assistive tech, other browsers/devices/touch/zoom, backend error localization, live Rust/provider/auth/mail and actual Phase 15/16/media integration remain open release obligations. Fixture-only bundle warning 581.29 kB, production build successful. No release certification; no commit/push.

## First vertical slice (P0)

- [x] **ROXI-VS.01** Native Laravel Rust authentication (local registration, login, verification, reset, step-up, suspension, audit logs tested in `account_security` 23/23 & `admin_observability` 1/1; Passkeys/2FA & live OAuth/SMTP open)
- [ ] **ROXI-VS.02** PostgreSQL persistence and Redis integration (PostgreSQL migrations 68/68 & pools verified; opt-in local Valkey outage tests pass; live Redis production/HA validation remains open)
- [ ] **ROXI-VS.03** Authorized Telegram storage connection and persistent Grammers session (encrypted PostgreSQL Grammers session & bounded 1 MiB staged live QA passed; sustained multi-account live QA remains open)
- [x] **ROXI-VS.04** TUS upload with overlapping Telegram forwarding (`tus_http`, `persistent_spool`, `durable_upload`, and actual HTTP/PG socket overlap tests verified against local simulator)
- [x] **ROXI-VS.05** Durable multipart acknowledgements and verified finalization (`ROXI-07A/C` & `ROXI-08C/D` durable ACK ledgers, unique intent, immutable verification, and atomic publication receipts verified locally)
- [x] **ROXI-VS.06** File metadata persistence and React listing (`file_catalog` 14/14, `discovery_tags` 4/4, and Chromium File Manager E2E passed locally)
- [x] **ROXI-VS.07** Real-time transfer progress (dual upload/forward progress, ETA, retry countdown, and Chromium Transfer Manager suite verified locally; deployed Reverb HA open)
- [x] **ROXI-VS.08** Download and SHA-256 integrity verification (`ROXI-07E`, `media_streaming_range`, `File Manager E2E`, and browser measured-download SHA-256 verification passed locally)
- [x] **ROXI-VS.09** Recovery after controlled interruption (`ROXI-06E`, `ROXI-08A`, `CRASH-RECOVERY.md`: worker SIGKILL, HTTP disconnect, PG restart, TUS offline recovery verified locally; Release: Not ready)

Validate this slice before expanding feature delivery. Dependencies: Phases 01–08, minimum Phase 10/11 UI, continuous 23/24 gates.

## Required documentation deliverables

Priority P0 for discovery documents; remaining documents accompany their relevant implementation phase. A checked item means the initial file exists, not that its full technical content is validated. Dependencies: ROXI-00A–00D and relevant domain phases. Acceptance: current technical contracts, decisions, limitations, test evidence and links maintained; no secrets.

- [x] **ROXI-DOC.01** `README.md` — initial documentation created.
- [x] **ROXI-DOC.02** `AGENTS.md` — initial documentation created.
- [x] **ROXI-DOC.03** `docs/ROADMAP.md` — initial documentation created.
- [ ] **ROXI-DOC.04** `docs/FEATURE-PARITY.md` — recent target work packages reconciled through `2e5ef0f` (2026-12-11); all 457 legacy rows still require per-requirement audit/mapping.
- [x] **ROXI-DOC.05** `docs/ARCHITECTURE.md`
- [x] **ROXI-DOC.06** `docs/LARAVEL-CAPABILITIES.md`
- [ ] **ROXI-DOC.07** `docs/STACK.md` (covered across `README.md`, `LARAVEL-CAPABILITIES.md`, and `ARCHITECTURE.md`; dedicated standalone file not yet created)
- [x] **ROXI-DOC.08** `docs/DATA-MODEL.md` (`4624e3c`)
- [ ] **ROXI-DOC.09** `docs/TELEGRAM-ENGINE.md` (covered in `docs/TELEGRAM-PROVIDER.md` and `docs/TELEGRAM-SIMULATOR.md`; exact filename not created)
- [ ] **ROXI-DOC.10** `docs/SESSION-MANAGEMENT.md` (covered in `docs/TELEGRAM-SESSIONS.md`; exact filename not created)
- [x] **ROXI-DOC.11** `docs/TRANSFER-ENGINE.md`
- [x] **ROXI-DOC.12** `docs/TUS-PROTOCOL.md`
- [ ] **ROXI-DOC.13** `docs/TRANSFER-RECOVERY.md` (covered in `docs/CRASH-RECOVERY.md` and `docs/FILE-RECOVERY.md`; exact filename not created)
- [ ] **ROXI-DOC.14** `docs/CONCURRENCY.md` (covered in `docs/QUALITY-OF-SERVICE.md` and `docs/TRANSFER-ENGINE.md`; exact filename not created)
- [ ] **ROXI-DOC.15** `docs/CACHING.md` (covered in `docs/REMOTE-DOWNLOAD.md`; full Redis caching guide deferred with `ROXI-18A`)
- [x] **ROXI-DOC.16** `docs/ENCRYPTION.md` (`fe79ee0`)
- [x] **ROXI-DOC.17** `docs/THREAT-MODEL.md` (`4624e3c`)
- [x] **ROXI-DOC.18** `docs/SECURITY.md` (`4624e3c`)
- [x] **ROXI-DOC.19** `docs/OFFLINE-STORAGE.md`
- [ ] **ROXI-DOC.20** `docs/FRONTEND-ARCHITECTURE.md` (covered in `docs/PRODUCT-UX.md` and `docs/UX-AUDIT.md`; exact filename not created)
- [x] **ROXI-DOC.21** `docs/API.md` (`4624e3c`)
- [x] **ROXI-DOC.22** `docs/DEPLOYMENT.md` (`4624e3c`)
- [x] **ROXI-DOC.23** `docs/OBSERVABILITY.md` (`4624e3c`)
- [x] **ROXI-DOC.24** `docs/TESTING.md` (`4624e3c`)
- [ ] **ROXI-DOC.25** `docs/BENCHMARKS.md` (initial baseline recorded in `docs/PERFORMANCE-BASELINE.md`; 200 MiB+ paired report pending `ROXI-25`)
- [x] **ROXI-DOC.27** `docs/KNOWN-LIMITATIONS.md` (`4624e3c`)
- [ ] **ROXI-DOC.28** `docs/adr/` (architecture decisions currently recorded inline in `ARCHITECTURE.md`, `ROADMAP.md`, and `AGENTS.md`)

## Phase index

| Phase | Scope | Current local status (2026-12-13, baseline `af33d64`) |
| --- | --- | --- |
| 00 | Discovery, Planning and Architectural Validation | In progress locally (`ROXI-REF` 10/10 complete; per-`LEG-*` legacy audit open) |
| 01 | Laravel Rust Application Foundation | Partial locally (`laravel-rust 0.3.0`, 91 migrations, `ROXI-01D` production workspaces; live Redis/HA open) |
| 02 | Authentication, Identity and Application Security | Partial locally (TOTP 2FA, ES256 Passkeys, Google One Tap, Telegram Widget/Bot/bot-less OTP, suspension, audit logs; live OAuth/SMTP/real authenticator open) |
| 03 | Native Rust Telegram Engine | Active focus (**Telegram Track Steps 1–3 & 5**; encrypted Grammers session & CLI auth exist; browser wizard, dialog sync, HTTP CONNECT, live QA open) |
| 04 | Storage Provider Architecture | Partial locally (`ROXI-04A/04B` capability matrix + verified `Telegram ↔ S3` bridge up to 64 MiB + Mesh/cross-account staging in Step 4 batch 31; >64 MiB streaming S3, channel/bot destinations & live QA open) |
| 05 | Advanced Transfer Engine | Local baseline complete (21/22 retry/failure tasks checked; circuit breaker planned; **Step 4** auto byte migration & live MTProto open) |
| 06 | Native TUS Resumable Upload | Local candidate complete (44/44 checked; live provider & production gates open) |
| 07 | Parallel and Adaptive Telegram Transfers | Local candidate complete (46/47 checked; live A/B playback benchmark open) |
| 08 | Recovery, Finalization and Destination Verification | Local candidate complete (35/39 checked; live MTProto reconnect/settlement open) |
| 09 | Proxy Monitoring and Network Diagnostics | Local CLI/probe candidate complete (25/25 checked; **Telegram Track Step 3** browser UI & live scheduler open) |
| 10 | Core File Manager | Local candidate complete (50/52 checked; cross-browser & sharing UI wired in `bd2bec9`/`961f222`) |
| 11 | Transfer Manager UI | Local candidate complete (40/40 checked; deployed Reverb/live validation open) |
| 12 | Tags, Smart Folders and Search | Local candidate complete (30/30 checked; SHA-256 duplicate detector added in `e9fbd2f`; Release: Not ready) |
| 13 | Offline Storage and Browser Filesystem | Local candidate complete for `13A–13D`; large-file `13E` & restart/Firefox QA open |
| 14 | Client-Side Encryption and Protected Storage | Local crypto, spec, `protection` devices/vaults UI (`5357b5a`, `98839a7`) complete (37/39 checked; `14F.10/.11` open) |
| 15 | Sharing, Grants and Workspaces | Local backend & production React pages (`bd2bec9`, `961f222`) complete (41/41 checked; live encrypted UI/audit open) |
| 16 | Music Player, Media and Playlists | Local backend, engine, offline store, range tests, Music & Gallery UI (`c00fe86`, `269bbf0`) complete (80/81 checked; **Step 2** `16I.08` & live chat sync open) |
| 17 | Frontend Architecture and Complete React Migration | Partial locally (design system, shell, state engines, EN/FA RTL, 96 UX combinations; TanStack Table/Virtual & WCAG audit open) |
| 18 | Caching, Database Optimization and Concurrency | Partial locally (schema indexes, PG/simulator/Valkey consistency verified; caching/deadlock/HA open) |
| 19 | Administrative Dashboard and Observability | Partial locally (Admin Dashboard + Mesh QoS + Redis/spool/worker + `X-Request-Id` + CPU/RAM; OTel export open) |
| 20 | REST API, PWA and External Integrations | Local candidate complete (33/34 checked; `webhooks:dispatch` worker added in `3e4aa4a`; live remote TLS soak open) |
| 21 | Multi-Storage, Mesh and Future Capabilities | `ROXI-21B` Storage Mesh pushed (`af33d64`, QUIC v3, TLS relay, admission/QoS leases, LAN v2, Linux/Android); `21A` S3 probe; `21C/21D` Planned |
| 23 | Security Review | Local internal review & docs complete (`SECURITY.md`/`THREAT-MODEL.md`; independent audit open) |
| 24 | Comprehensive Testing | Local Rust/Node/Chromium/Mesh/fault suites passing (`TESTING.md`); sustained live Telegram QA (**Step 5**) open |
| 25 | Performance and Stress Testing | In progress (`qa-bench-200m.sh` 200 MiB release-agent LAN loopback `4.13 MiB/s` verified; paired live MTProto 200 MiB+ benchmark open) |
| 26 | Deployment and Operational Readiness | Partial (`Dockerfile`, `docker-compose.prod.yml`, `deploy/Caddyfile`, `deploy/systemd/*`, `scripts/{build-release-artifacts,backup-postgres,qa-release-ops,qa-security-audit}.sh`, fresh `28M` server / `6.5M` agent / `8.6M`+`6.6M` APK builds & ephemeral `apksigner verify` passed; live TLS staging & CI keystore secrets open) |
| 27 | Final Feature Parity and Release Validation | **Release: Not ready** — external/live Telegram, physical Mesh hosts, benchmarks, and external pentest open in `KNOWN-LIMITATIONS.md` |

## Phase 0 — Discovery, Planning and Architectural Validation

**Priority:** P0.

### ROXI-00A — Repository inspection

**Task priority:** P0.

**Implementation:** In progress (legacy-side inspection blocked) · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: inspected starter files, Cargo lock and native docs; legacy repository accessible and dirty, read-only. Main remains unborn, one checkout. Rust 1.100.1, Laravel Rust 0.1.5. Full source audit pending. 2026-12-04: inspected the available Rust checkout (branch `work`, HEAD `63fc16f`, clean before edits), including manifest, application/routing entry points, migrations, frontend and existing evidence docs. Reviewed the existing legacy inventory, which records a static scan at legacy HEAD `0e4e4ee96e52916cf4e753b1fe68fc76c47aa662` on 2026-12-03; it explicitly is not behavioral verification. The expected `../roxifile` checkout is absent now (`git -C ../roxifile` reports no such directory); no alternate `roxifile` directory was found under `/workspace` or `/tmp`. Therefore legacy-side inspection and confirmation that the original remains unchanged cannot be repeated in this environment; **ROXI-00A.01 remains unchecked**. No tests run and no commit created.

- [ ] **ROXI-00A.01** Inspect both repositories.
- [x] **ROXI-00A.02** Confirm the original application is accessible.
- [x] **ROXI-00A.03** Inspect the fresh Laravel Rust installation.
- [x] **ROXI-00A.04** Verify current Git branch and working-tree status.
- [x] **ROXI-00A.05** Identify installed Rust toolchain.
- [x] **ROXI-00A.06** Identify framework version and features.
- [x] **ROXI-00A.07** Inspect available native Laravel components.

### ROXI-00B — Full feature inventory

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [static legacy source inventory](LEGACY-SOURCE-INVENTORY.md) contains 251 route/group declaration lines, 77 migrations, 65 statically detected table names, 4 jobs, 14 commands, 6 policies, 35 pages, 183 components and 256 test/benchmark source files. Dynamic routes, complete schema, permissions, behavior and per-requirement mappings still pending. No commit.

- [ ] **ROXI-00B.01** Build the feature parity matrix.
- [ ] **ROXI-00B.02** Inventory every route.
- [ ] **ROXI-00B.03** Inventory every database table.
- [ ] **ROXI-00B.04** Inventory every background job.
- [ ] **ROXI-00B.05** Inventory every console command.
- [ ] **ROXI-00B.06** Inventory every application permission.
- [ ] **ROXI-00B.07** Inventory frontend pages and major components.
- [ ] **ROXI-00B.08** Inventory all existing tests.
- [ ] **ROXI-00B.09** Inventory active and planned roadmap features.

### ROXI-00C — Architecture

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [architecture baseline](ARCHITECTURE.md) documents ownership, domain and process boundaries, recovery invariants and feasibility risks. Concrete provider/error contracts pending. No commit.

- [ ] **ROXI-00C.01** Define module boundaries.
- [ ] **ROXI-00C.02** Define process roles.
- [ ] **ROXI-00C.03** Define data ownership.
- [ ] **ROXI-00C.04** Define storage provider contracts.
- [ ] **ROXI-00C.05** Define error-handling conventions.
- [ ] **ROXI-00C.06** Define concurrency and cancellation conventions.
- [ ] **ROXI-00C.07** Define security boundaries.

### ROXI-00D — Technical feasibility

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** None (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: [native capability matrix](LARAVEL-CAPABILITIES.md) based on installed framework docs; PostgreSQL 18.7 and Redis 7.2.4 respond locally. Redis 8 target and native runtime integration unverified. TypeScript check and Vite production build passed. Native Reverb server is development-only; Grammers and streaming tests pending. No commit.

Validate:

- [ ] **ROXI-00D.01** Laravel Rust + PostgreSQL.
- [ ] **ROXI-00D.02** Laravel Rust + Redis.
- [ ] **ROXI-00D.03** Native queues.
- [ ] **ROXI-00D.04** Native workflows.
- [ ] **ROXI-00D.05** Native authorization.
- [ ] **ROXI-00D.06** Native caching.
- [ ] **ROXI-00D.07** Native broadcasting.
- [ ] **ROXI-00D.08** React + Inertia.
- [ ] **ROXI-00D.09** Grammers integration.
- [ ] **ROXI-00D.10** HTTP request streaming.
- [ ] **ROXI-00D.11** HTTP response streaming.
- [ ] **ROXI-00D.12** TUS feasibility.

### Phase acceptance gate

**Validation:** Not run.

- [x] **ROXI-00-GATE.01** Architecture documentation exists.
- [ ] **ROXI-00-GATE.02** Feature parity matrix is comprehensive.
- [ ] **ROXI-00-GATE.03** Critical framework APIs are verified.
- [ ] **ROXI-00-GATE.04** Major risks are identified.
- [ ] **ROXI-00-GATE.05** Original repository remains unchanged.

---

## Phase 1 — Laravel Rust Application Foundation

**Priority:** P0.

### ROXI-01A — Framework setup

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: added dependency-aware GET /api/ready (PostgreSQL and both Redis connections; bounded probes, no connection details in response), kept /up as liveness. cargo check --locked, cargo fmt --all --check, cargo test --locked --lib readiness_requires_every_dependency (1 passed; eight dependency combinations), and cargo clippy --locked --lib -- -D warnings passed. Live HTTP readiness and dependency outage tests remain pending isolation. No commit.

- [x] **ROXI-01A.01** Configure the existing Laravel Rust installation (0.3.0 local application build, route list and isolated release HTTP smoke verified).
- [ ] **ROXI-01A.02** Preserve native starter conventions.
- [x] **ROXI-01A.03** Enable required Cargo features (database-postgres, redis, sqs configured; strict Clippy and local default/Grammers build/test configurations validated; external SQS integration not claimed).
- [ ] **ROXI-01A.04** Configure development and production environments.
- [ ] **ROXI-01A.05** Establish consistent error handling.
- [ ] **ROXI-01A.06** Configure logging and tracing.
- [x] **ROXI-01A.07** Configure application health checks (release /up 200, /api/ready 200 with private PostgreSQL/Redis and 503 after Redis shutdown).

### ROXI-01B — PostgreSQL

**Task priority:** P0.

**Implementation:** Local foundation complete · **Validation:** Local PostgreSQL integration validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: provisioned `roxi_storage` owned by restricted `roxifile_rust` (LOGIN only; no SUPERUSER/CREATEDB/CREATEROLE); `.env` updated, mode 0600. Applied all three starter migrations; `migrate:status` reports all three ran. Schema contains users/sessions/cache/jobs tables and indexes. Provisioned isolated `roxi_storage_test` owned by `roxifile_rust_test` (CREATEDB for framework numbered copies; no SUPERUSER/CREATEROLE); `.env.testing` mode 0600. Laravel Rust created numbered copies and the integration tests verified database identity, migration ledger, User model CRUD and parameterized PostgreSQL queries. `cargo test --locked`: 26 passed. All-target Clippy, fmt, check and diff checks passed. Read-only legacy audit found zero selectable relations; no legacy schema/data/ACL was modified. 2026-12-03: completed native SQLx pool configuration (development cap 10, test cap 1), retained framework acquire/idle/lifetime defaults, explicitly initializes every physical PostgreSQL connection to UTC, and fails closed unless application time precision is 6 microseconds and the pool cap is nonzero. Added a normal-mode integration test for the actual SQLx pool cap plus live test-session assertions for UTC and all temporal columns at precision 6. Laravel's refresh-database test pool is intentionally pinned to one connection. Added DATABASE-CONTRACT.md. 2026-12-03: pg_trgm migration ran on dedicated roxi_storage and isolated test copies; similarity verified. Built-in FTS/JSONB require no extension; vector deferred to semantic search, other extensions not required. Added checked ByteCount conversions and typed FileSize/ByteOffset/ByteLength/ByteRange, canonical decimal-string serde, TypeScript bigint helpers and real PostgreSQL temporary-table BIGINT constraint tests. Existing PartPlan uses checked ranges. 33 Rust tests and 3 Node tests passed; Clippy/fmt/frontend typecheck passed. All local foundation checklist items complete. Remaining release gates: production endpoint isolation, actual durable transfer schema and broader schema/concurrency coverage. No commit in this turn.

- [x] **ROXI-01B.01** Configure PostgreSQL connection.
- [x] **ROXI-01B.02** Configure connection pooling.
- [x] **ROXI-01B.03** Create a dedicated development database.
- [x] **ROXI-01B.04** Use isolated test databases.
- [x] **ROXI-01B.05** Configure migrations.
- [x] **ROXI-01B.06** Enable required PostgreSQL extensions.
- [x] **ROXI-01B.07** Establish UTC timestamp conventions.
- [x] **ROXI-01B.08** Establish file-size and byte-offset conventions using appropriate integer types.
- [x] **ROXI-01B.09** Fail-closed effective database/role configuration guard and isolated test configuration example; unit tests passed.

Do not connect destructive migrations to the original production or development database.

- [x] **ROXI-01B.10** Provision a restricted test role and isolated test database; verify Laravel numbered test copies.
- [x] **ROXI-01B.11** Add live PostgreSQL integration tests for isolated identity, migrations, parameterized queries and model CRUD.

- [x] **ROXI-01B.12** Configure native SQLx connection pooling with per-environment caps and verify the effective pool.
- [x] **ROXI-01B.13** Enforce UTC PostgreSQL sessions and microsecond timestamp precision; add integration assertions and a documented contract.

### ROXI-01C — Redis

**Task priority:** P0.

**Implementation:** Blocked · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: `.env.example` documents Redis as the cache store, cache prefix `roxifile_rust_v1_`, and separate queue/cache logical DBs 14/15. Laravel Rust 0.1.6's native cache config uses the named `cache` Redis connection and prefixes cache keys; no custom cache adapter is needed. Actual local environment still points to the shared Redis service; production isolation remains pending. 2026-12-04: with a disposable Redis 8 container bound only to `127.0.0.1:16379` and a test-only server configured `CACHE_STORE=redis`, `CACHE_PREFIX=roxi_cache_failure_probe_`, queue DB 14 and cache DB 15, the throttled `/auth/google/redirect` route stored one prefixed limiter key in DB 15 and returned HTTP 429 on the sixth request after five allowed requests. After stopping the isolated container, that route returned HTTP 500 (cache failure propagated; no silent memory fallback); after restarting the container, the route again reached its expected downstream HTTP 404 because Google OAuth is not configured, and the prefixed limiter key was recreated. The HTTP status is only the throttle-backed cache behavior; direct cache get/put operations and queue dispatch outage behavior are not separately covered. Redis test container and test server were stopped; host/shared Redis was not used or modified. 2026-12-04: separately verified readiness against a disposable Redis 8 container: with both named connections available, `GET /api/ready` returned HTTP 200 `ready` (0.073s); after stopping the container it returned HTTP 503 `unavailable` (2.004s, bounded by the probe timeout); restarting the isolated service restored HTTP 200 `ready` (0.007s). `cargo test --locked --lib readiness_requires_every_dependency`: 1 passed. No code change or commit.

**Queue configuration evidence / limitations:** `Cargo.toml` enables the native `redis` feature. `.env.example` sets `QUEUE_CONNECTION=redis`, `REDIS_QUEUE_CONNECTION=default`, `REDIS_QUEUE=roxifile-rust`, `REDIS_DB=14`, and `REDIS_CACHE_DB=15`; Laravel Rust 0.1.6 documents native Redis dispatch/`queue:work` and warns queue keys are unprefixed. On 2026-12-04, a temporary `Queueable` integration probe using isolated Redis 8 on `127.0.0.1:16379` dispatched serialized jobs to DB 14; `queues:{roxifile-rust-probe}` and its payload hash were present (two successful probe dispatches). `cargo test --locked --test redis_queue_probe`: 1 passed. After stopping that container, rerunning with `ROXI_QUEUE_PROBE_EXPECT_FAILURE=1` asserted dispatch returned an error: 1 passed. The isolated test service and temporary probe source were removed; shared Redis and database were not used or modified. No worker-consumption test was possible because this application has no production job types yet. Retry/failure handling, live worker operation, and production service isolation remain unvalidated. No persistent code change or commit.

**Distributed lock evidence / limitations:** `.env.example` now explicitly routes cache values through Redis `cache` (DB 15) and cache locks through Redis `default` (DB 14), sharing the latter with the Redis queue. Laravel Rust 0.1.6's native Redis cache store implements atomic `SET NX` with expiry and owner-fenced release/refresh, and documents cross-process lock use. On 2026-12-04, a temporary lock probe built two independent application contexts against disposable Redis 8 on `127.0.0.1:16379`: the first acquired the lock, the second was denied, then acquired after owner release. While held, the prefixed key existed in DB 14 on `default` and not in cache-values DB 15. `cargo test --locked --test redis_lock_probe`: 1 passed. With the isolated Redis container stopped, an acquisition returned an error rather than succeeding locally: the expected-failure probe passed (1 test). The container and temporary probe were removed; no other Redis service was accessed. This validates cross-application-context behavior in one process, not separate OS processes or multi-host/network partitions. Crash/expiry fencing, deployment-wide Redis isolation, lock use by production code, and Redis 8 production readiness remain open. No persistent code or commit beyond making the two existing native settings explicit in `.env.example`.

**Cache namespace evidence / limitations:** The local `.env` and `.env.example` both set `CACHE_PREFIX=roxifile_rust_v1_`; Laravel Rust 0.1.6's native cache repository prefixes item keys with this setting. On 2026-12-04, a temporary integration probe configured two Laravel application contexts with different prefixes against the same disposable Redis 8 cache DB 15, wrote the same logical key, and confirmed each context read its own value while both distinct prefixed raw keys existed. `cargo test --locked --test cache_namespace_probe`: 1 passed. The isolated Redis service and probe source were removed; the shared Redis service and databases were not accessed or modified. Prefixes prevent ordinary cache-key collisions but do not isolate bulk flushes: the native Redis store flush uses the whole selected Redis database regardless of prefix. Separate Redis databases/instances are needed for true environment isolation; see the ROXI-01C.05 evidence below. No code change or commit.

**Environment isolation evidence / limitations:** `.env.example` now labels its Redis host local-development-only and uses separate queue/lock DB 14 and cache DB 15. `.env.testing.example` now explicitly selects memory cache and synchronous queues, matching the test overrides in `src/testing.rs`; Laravel Rust loads `.env.testing` instead of merging `.env`. Documentation requires direct Redis tests to override the framework URL to a separately provisioned disposable service, choose supported non-overlapping DBs (for example 12/13 on a default 16-DB Redis), and requires separate Redis instances or database allocations per deployed environment because queue keys are unprefixed. On 2026-12-04, a temporary integration probe used only disposable Redis 8 bound to `127.0.0.1:16379`: local Redis context used DBs 14/15, explicit Redis testing context used DBs 12/13, and the normal testing context used memory/sync. All reported the configured stores/queues; the same logical cache key returned distinct local and test values across DBs, while the memory-backed test context kept its own value. `cargo test --locked --test environment_isolation_probe`: 1 passed. The disposable service and probe source were removed; the shared Redis and database were not accessed or modified. The test example intentionally leaves `REDIS_URL` unset because normal tests do not use Redis; direct Redis APIs in a test process still use the framework's default URL unless an isolated URL is provided. Production/staging Redis services and runtime configuration remain unprovisioned. No code change or commit.

- [x] **ROXI-01C.01** Configure cache.
- [x] **ROXI-01C.02** Configure queues.
- [x] **ROXI-01C.03** Configure distributed atomic locks.
- [x] **ROXI-01C.04** Configure cache namespaces.
- [x] **ROXI-01C.05** Configure environment isolation.
- [x] **ROXI-01C.06** Verify Redis readiness failure and recovery behavior.

### ROXI-01D — Frontend

**Task priority:** P0.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: existing React 19/Inertia 3/Tailwind 4 starter; npm run types:check and npm run build both passed, build transformed 646 modules (547 ms reported build). Strict TS is enabled. shadcn, Zustand, frontend tests and UI parity pending. No commit.

- [ ] **ROXI-01D.01** Establish React + Inertia.
- [x] **ROXI-01D.02** Configure TypeScript strict mode.
- [ ] **ROXI-01D.03** Configure Tailwind.
- [ ] **ROXI-01D.04** Configure shadcn/ui.
- [ ] **ROXI-01D.05** Configure Lucide icons.
- [ ] **ROXI-01D.06** Establish Zustand stores where required.
- [ ] **ROXI-01D.07** Configure frontend testing.
- [x] **ROXI-01D.08** Configure production asset builds.

### ROXI-01E — Native Laravel infrastructure

**Task priority:** P0.

**Implementation:** File tags projected from existing revision-fenced owner metadata and rendered as file-list labels · **Validation:** Isolated simulator/API and production Chromium regressions passed · **Release:** Not ready

**Dependencies:** ROXI-00A–00D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** File properties and verified-file listing expose the existing comma-separated `custom_metadata.tags` field as an ordered `tags` array for display, without rewriting or further restricting legacy values. The file properties editor remains the assignment path; owner isolation and metadata revision fencing are unchanged. PostgreSQL/simulator test verifies raw metadata compatibility and the projected labels; production Chromium fixture verifies labels render, and frontend typecheck/build/tests pass. Folder/music/playlist tags, tag vocabulary/categories, filtering/Explorer, aliases and bulk dedicated-tag operations remain open. No new migration or normalized taxonomy introduced.

Validate:

- [ ] **ROXI-01E.01** Service providers.
- [ ] **ROXI-01E.02** Dependency injection.
- [ ] **ROXI-01E.03** Models.
- [ ] **ROXI-01E.04** Policies.
- [ ] **ROXI-01E.05** Events.
- [ ] **ROXI-01E.06** Queues.
- [ ] **ROXI-01E.07** Workflows.
- [ ] **ROXI-01E.08** Scheduler.
- [ ] **ROXI-01E.09** Cache.
- [ ] **ROXI-01E.10** Atomic locks.
- [ ] **ROXI-01E.11** Reverb.
- [ ] **ROXI-01E.12** Notifications.
- [ ] **ROXI-01E.13** Mail.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-01-GATE.01** Application boots successfully.
- [ ] **ROXI-01-GATE.02** PostgreSQL and Redis integration works.
- [ ] **ROXI-01-GATE.03** Database migrations pass.
- [ ] **ROXI-01-GATE.04** React frontend builds.
- [ ] **ROXI-01-GATE.05** A native queue job executes.
- [ ] **ROXI-01-GATE.06** A native workflow executes and resumes correctly.
- [ ] **ROXI-01-GATE.07** Basic broadcasting works.
- [ ] **ROXI-01-GATE.08** Automated foundation tests pass.

---

## Phase 2 — Authentication, Identity and Application Security

**Priority:** P0.

Implement full parity with the original identity system.

### ROXI-02A — Authentication

**Task priority:** P0.

**Implementation:** Partial · **Validation:** Local account tests passed; integrated gates open · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Native registration/login/logout/reset/verification, account settings, password confirmation, Google OAuth (`social::Provider::GOOGLE`), Google One Tap ID token verification (`POST /auth/google/one-tap`, `e1c5d22`), Telegram Login Widget HMAC verification (`POST /auth/telegram/callback`), selectable Administration Telegram Account direct MTProto OTP/system messaging (`cdb0cd8`), bot-less Telegram OTP account linking & password recovery (`587ae65`), TOTP two-factor authentication + single-use recovery codes (`54f70c1`), and WebAuthn ES256 Passkeys (`account_passkeys`, `account_passkey_challenges`, `/account/passkeys/*`, `/auth/passkey/*`, `PasskeysSection.tsx`) implemented; verified by `tests/account_security.rs` (23/23), `tests/social_auth.rs` (5/5), `tests/telegram_system_messaging.rs` (2/2), `tests/totp_two_factor.rs` (1/1), and `tests/passkeys.rs` (1/1) against local JWKS/Bot HTTP mocks, real ECDSA P-256 signatures, and Postgres session isolation. Live Google OAuth E2E, browser biometric hardware E2E, live mail delivery, and external security audit remain open. See [Stream B](parallel/STREAM-B.md).

- [x] **ROXI-02A.01** Registration.
- [x] **ROXI-02A.02** Login.
- [x] **ROXI-02A.03** Logout.
- [x] **ROXI-02A.04** Password reset.
- [x] **ROXI-02A.05** Remember-me behavior (HTTP feature test covers opt-in 400-day encrypted cookie, recovery after session expiry and opt-out).
- [x] **ROXI-02A.06** Session management (database session inventory hides raw IDs/payloads; password-confirmed sign-out of other devices invalidates old sessions and remember cookies. Per-device revocation remains unavailable because remember tokens are shared per user).
- [x] **ROXI-02A.07** Email verification.
- [x] **ROXI-02A.08** Password confirmation.
- [ ] **ROXI-02A.09** Google social login (OAuth/One Tap implementation and historical mocked-provider tests exist; real Google verification remains open).
- [x] **ROXI-02A.10** User profiles (owner-bound profile update and mass-assignment/cross-user rejection; historical account_security 23/23, UX-AUDIT.md).
- [x] **ROXI-02A.11** Account settings (authenticated Inertia account, owned connection/session inventory and security controls; historical account_security and Chromium account regression).
- [x] **ROXI-02A.12** Account suspension where applicable (`users.suspended_at`, `PATCH /admin/users/{id}/suspension`, login enforcement tested in `tests/admin_observability.rs`).
- [x] **ROXI-02A.13** Passkey registration, authentication, management and step-up (ES256 P-256 WebAuthn verification, single-use challenges, monotonic sign-count enforcement, suspension gate, `PasskeysSection.tsx` & `tests/passkeys.rs` 1/1; real authenticator hardware E2E remains an operational check).
- [x] **ROXI-02A.14** Two-factor authentication, recovery codes and account settings (RFC 6238 TOTP `HMAC-SHA1`, replay step tracking, 8 single-use SHA-256 recovery codes, `TwoFactorSection.tsx`, `POST /login` interactive `totp_code` challenge step-up & `tests/totp_two_factor.rs` 1/1).

### ROXI-02B — Authorization

**Task priority:** P0.

**Implementation:** Partial · **Validation:** Local account tests passed; integrated gates open · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Native UserPolicy and additive administrator membership implemented; existing resource ownership boundaries audited; cross-account, administrator membership and privilege escalation tests passed; existing file-catalog and TUS regression suites passed (17 tests). Scoped administration and relationship/grant integration remain open. See [Stream B](parallel/STREAM-B.md).

Use native Laravel Rust policies.

Implement:

- [x] **ROXI-02B.01** Administrator permissions (explicit verified administrator membership; historical account_security and admin_observability).
- [x] **ROXI-02B.02** Ordinary user permissions (self-only profile access, no implicit admin, cross-user denial; historical account_security).
- [ ] **ROXI-02B.03** Resource ownership.
- [x] **ROXI-02B.04** Storage connection ownership (owner-scoped connection inventory and verified-owner pending personal connection; historical account_security and storage_mesh).
- [ ] **ROXI-02B.05** File permissions.
- [x] **ROXI-02B.06** Folder permissions (owner boundaries, foreign-ID denial, bulk and purge authorization; historical file_catalog 14/14).
- [x] **ROXI-02B.07** Workspace permissions (role hierarchy, invitation and delegated access, trusted-device checks; historical sharing_workspaces 4/4).
- [x] **ROXI-02B.08** Playlist permissions (collaborator roles, guest playback and encrypted-device gates; historical media_playlists 3/3).
- [x] **ROXI-02B.09** Sharing permissions (source/destination ownership, recipient scope, revocation and encrypted grant checks; historical sharing_grants 5/5).
- [x] **ROXI-02B.10** Public grant permissions (audience, password, expiry, revocation and atomic limits; historical sharing_grants 5/5; live public landing/access QA remains open).
- [x] **ROXI-02B.11** Scoped administrative actions (verified membership and password-confirmed account management; historical account_security and admin_observability).

Use reusable authorization-aware queries to prevent unauthorized rows from appearing in listings.

Apply authorization before pagination, counts, search, exports, or other resource disclosure.

Do not introduce an external authorization framework or the Authority package.

### ROXI-02C — Account security

**Task priority:** P0.

**Implementation:** Partial · **Validation:** Local account tests passed; integrated gates open · **Release:** Not ready

**Dependencies:** Phase 01 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Native CSRF, session/CSRF rotation, HTTPS-derived secure cookies, throttling, password-confirmed revocation and five-minute step-up tested locally; fixed redirect targets and protocol 401 compatibility. Production must set the externally served HTTPS `APP_URL` (also behind a TLS-terminating proxy), or explicitly set `SESSION_SECURE_COOKIE=true`; local HTTP remains supported. Durable administrative auditing and mail acceptance remain open. See [Stream B](parallel/STREAM-B.md).

- [x] **ROXI-02C.01** CSRF protection.
- [x] **ROXI-02C.02** Rate limiting.
- [x] **ROXI-02C.03** Session security.
- [x] **ROXI-02C.04** Secure cookies (Laravel Rust 0.1.6 applies `SESSION_SECURE_COOKIE` or derives the Secure attribute from `APP_URL`; HTTP feature test covers HTTPS default, local HTTP, explicit override, HttpOnly and SameSite=Lax. Production proxy/TLS deployments must configure public HTTPS `APP_URL`.)
- [x] **ROXI-02C.05** Session revocation.
- [x] **ROXI-02C.06** Sensitive-operation password confirmation.
- [x] **ROXI-02C.07** Secure redirects.
- [x] **ROXI-02C.08** Input validation.
- [x] **ROXI-02C.09** Administrative audit logging (`account_security_audit_logs` + `GET /admin/audit-logs`, verified in `tests/admin_observability.rs`).
- [ ] **ROXI-02C.10** Secure SMTP configuration and verification where supported.

### Phase acceptance gate

**Validation:** Partial — 14 local account/security tests and 17 file-catalog/TUS regression tests passed; all phase gates remain open.

- [ ] **ROXI-02-GATE.01** Authentication flow passes browser tests.
- [ ] **ROXI-02-GATE.02** Cross-user resource access is denied.
- [ ] **ROXI-02-GATE.03** Native policies protect all sensitive endpoints.
- [ ] **ROXI-02-GATE.04** Unauthorized records cannot appear in query results.
- [ ] **ROXI-02-GATE.05** Existing identity features are mapped and tested.

---

## Phase 3 — Native Rust Telegram Engine

**Priority:** P0. Critical feasibility gate.

This phase must establish whether Grammers can safely replace MadelineProto before implementing the full transfer architecture.

### ROXI-03A — Grammers audit

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Source audit performed; compatibility and live gates pending · **Validation:** Installed source inspection and compile checks; no live QA · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: audited pinned Grammers 0.12.0 and bundled Telegram layer 233. See docs/TELEGRAM-SESSIONS.md for auth, persistence, asynchronous sender pool, transport/SOCKS5, DC routing, file APIs, raw RPCs and retry semantics. QR requires raw orchestration; legacy QR support confirmed. Source inspection is not proof of maturity or compatibility. No commit.

Inspect:

- [x] **ROXI-03A.01** Current library source.
- [x] **ROXI-03A.02** Supported Telegram API layer.
- [x] **ROXI-03A.03** Authentication.
- [x] **ROXI-03A.04** Session persistence.
- [x] **ROXI-03A.05** Async behavior.
- [x] **ROXI-03A.06** Connection management.
- [x] **ROXI-03A.07** Supported transport modes.
- [x] **ROXI-03A.08** SOCKS5 support.
- [x] **ROXI-03A.09** Data center routing.
- [x] **ROXI-03A.10** Upload and download APIs.
- [x] **ROXI-03A.11** Raw Telegram methods.
- [x] **ROXI-03A.12** Error handling.
- [x] **ROXI-03A.13** Flood-wait behavior.
- [x] **ROXI-03A.14** Parallel request behavior.
- [ ] **ROXI-03A.15** Library maturity and compatibility.

Pin and document the evaluated dependency versions.

### ROXI-03B — Telegram authentication

**Task priority:** P0 (Step 1 browser auth wizard & multi-connection management implemented locally; live MTProto OTP/2FA/bot QA remains next gate). Critical feasibility gate.

**Implementation:** Browser phone/OTP/2FA/bot auth wizard (`src/domains/telegram/services/browser_auth.rs`, `actions/connections.rs`, `http/handlers/connections.rs`, `TelegramConnectionsSection.tsx`), restore and password-confirmed disconnect/logout alongside local CLI · **Validation:** Isolated PostgreSQL integration (`telegram_connections` 3/3 both builds, `account_security` 23/23, `telegram_sessions` 7/7), strict Clippy (`default` & `--features grammers-client`), frontend 96/96 & isolated Chromium E2E pass; live MTProto OTP/2FA/bot QA not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: Runtime and hidden-input operator CLI implemented for personal/bot auth, OTP, 2FA, restore/get_me and explicit logout; `account_settings_lists_only_owned_telegram_connections_without_secrets` passes with synthetic personal/bot/foreign records. 2026-12-13 (Telegram Track Step 1): added `src/domains/telegram/services/browser_auth.rs` (bounded in-memory challenge flow with `laravel::task::background`, 1 active flow/user, 16 global max, 5-minute TTL, `503` when `grammers-client` feature is off), `src/domains/telegram/actions/connections.rs`, 14 `/account/telegram-connections*` endpoints, password-confirmed disconnect/logout (`POST /account/telegram-connections/{id}/disconnect`), and bilingual EN/FA `TelegramConnectionsSection.tsx` inside Account Settings. `tests/telegram_connections.rs` (3/3 in both default and `--features grammers-client`), `tests/account_security.rs` (23/23), `tests/telegram_sessions.rs` (7/7), strict Clippy both builds, `vp check` (168/151), frontend 96/96 and isolated Chromium E2E pass. QR auth (`03B.08`), persistent multi-pod challenge storage across restarts, live MTProto OTP/2FA/bot sign-in QA and upstream edge branches remain open. See docs/TELEGRAM-SESSIONS.md. No commit.

Implement:

- [x] **ROXI-03B.01** Phone number login (browser wizard + `browser_auth::start_phone_auth` + `/account/telegram-connections/{id}/auth/phone`, compiled with `grammers-client`; live MTProto QA open).
- [x] **ROXI-03B.02** OTP submission (browser OTP form + `submit_phone_code`, compiled with `grammers-client`; live MTProto QA open).
- [x] **ROXI-03B.03** Telegram two-factor authentication (browser 2FA password step + `submit_2fa_password`, compiled with `grammers-client`; live MTProto SRP QA open).
- [x] **ROXI-03B.04** Authorization status (account settings show owner-scoped personal/bot state and verified DC; no credential material).
- [x] **ROXI-03B.04a** Create one pending owner-scoped personal connection through Account Settings (verified email, throttle, serialized owner admission, up to 10 active connections; local operator-configured SOCKS5 route assigned atomically). Complete login through interactive telegram:connect USER SESSION with configured app credentials and assigned proxy (plus browser auth endpoints landed in Step 1).
- [x] **ROXI-03B.05** Session restoration (encrypted PostgreSQL session restoration + runtime ownership verified locally via `telegram_sessions` 7/7; live multi-account soak open).
- [x] **ROXI-03B.06** Session logout (password-confirmed `POST /account/telegram-connections/{id}/disconnect` verified in `telegram_connections` 3/3).
- [x] **ROXI-03B.07** Bot authentication (`POST /account/telegram-connections/{id}/auth/bot` implemented & compiled with `grammers-client`; live bot token MTProto QA open).
- [x] **ROXI-03B.08** Existing QR authentication if supported by the original application (implemented via `Runtime::export_qr_login` `auth::ExportLoginToken` / cross-DC `ImportLoginToken` + `SESSION_PASSWORD_NEEDED` 2FA fallback, `browser_auth::{start_qr_login, poll_qr_login}`, `POST /account/telegram-connections/{id}/auth/qr{,/poll}`, `TelegramConnectionsSection.tsx` QR flow, and `tests/telegram_connections.rs` auth guard assertions; live QR scan QA open).
- [x] **ROXI-03B.09** Multiple Telegram accounts (per-user multi-account registry, `is_default` promotion, labels, and browser switching verified in `telegram_connections` 3/3).

### ROXI-03C — Connection types

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Owner-scoped Personal, Bot, Shared, and Invite storage connections, multi-connection defaults, destination selection, and per-connection `quota_bytes`/`max_upload_bytes` limits · **Validation:** Isolated PostgreSQL integration (`telegram_connections` 3/3 default & `--features grammers-client`, `telegram_provider` 34/34) and frontend/Chromium E2E pass; live MTProto account QA open · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: registry supports multiple personal/bot records per app user and unique verified authorized account ownership. 2026-12-13 (Telegram Track Step 1): added migration `2026_12_13_000003_extend_telegram_connections.rs` (`label`, `is_default`, `destination_kind`, `destination_chat_id`, `destination_title`, `quota_bytes`, `max_upload_bytes`, `shared_enabled` + `telegram_connection_invites` + `telegram_connection_grants`), `telegram/dto/connections.rs`, `telegram/actions/connections.rs`, TUS `bind_with_mode` enforcement in `telegram/actions/provider.rs`, and Account Settings UI (`TelegramConnectionsSection.tsx`). `tests/telegram_connections.rs` verifies CRUD/defaults/destinations, admin-only shared publishing, cryptographic invite create/accept/revoke + email matching, explicit grants, password-confirmed disconnect, and TUS `413`/`507` limit enforcement. Migration `2026_12_13_000003_extend_telegram_connections.rs` verified in isolated PostgreSQL and applied on local `roxi_storage` (batch 28, 92/92). No live account connected via browser wizard yet.

Preserve support for the original connection models:

- [x] **ROXI-03C.01** Personal Telegram connections (verified in `telegram_connections` 3/3 & `account_security` 23/23; live browser MTProto QA open).
- [x] **ROXI-03C.02** Bot connections (verified CRUD, destination settings & `auth/bot` dispatch guard in `telegram_connections` 3/3; live bot MTProto QA open).
- [x] **ROXI-03C.03** Shared Roxi storage connections (`shared_enabled` admin restriction + `telegram_connection_grants` verified in `telegram_connections` 3/3).
- [x] **ROXI-03C.04** Invite-based storage connections (`telegram_connection_invites` single-use hashed token create/accept/revoke & verified-email matching verified in `telegram_connections` 3/3).
- [x] **ROXI-03C.05** Multiple storage connections.
- [x] **ROXI-03C.06** Connection-specific quotas and limits (per-connection `quota_bytes` & `max_upload_bytes` PATCH clear/set + TUS admission enforcement verified in `telegram_connections` 3/3).

### ROXI-03D — Session management

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Encrypted PostgreSQL Grammers Session implementation and controlled runtime candidate · **Validation:** Local PostgreSQL integration and no-network startup/shutdown validated · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: migration 2026_12_04_010000_create_telegram_sessions; authenticated Laravel encryption envelope binds session/user; durable DC auth keys, peers and update state; token/fence ownership without expiry-based takeover; controlled lazy SenderPool startup, joined shutdown and explicit invalidation. Five feature-enabled PostgreSQL tests passed with synthetic fixtures and no network RPC. Full feature-enabled Rust suite: 72 passed; default suite: 67 passed. Migration applied on roxi_storage (batch 7); nine migrations ran. Native CLI auth help verified. Strict Clippy in both builds, rustfmt and git diff checks passed. Automatic reconnect, real crash recovery, live auth and production security/performance gates remain open. See docs/TELEGRAM-SESSIONS.md. No commit.

**2026-12-19 local implementation based on `c3158af` (ROXI-03D.05–.07, .11–.12, ROXI-04C.09, ROXI-16A, ROXI-16C, ROXI-REF).** The [Telegram supervisor](TELEGRAM-SESSIONS.md#interactive-music-and-supervised-transfers) shares a verified sender across web requests, supervised transfers, Music, managed inbox and claimed system messages. Each owner and connection retains its own route, bounded operation permits, PostgreSQL fence and spool lock. Interactive range reads reduce subsequent supervised upload width. The standalone path shares only overlapping calls in one process.

**Local validation.** A second process completed Music sync and advanced its cursor before a pending audio refill was released. The test uses a real Unix socket, Grammers runner and isolated PostgreSQL with synthetic remote responses. It checks TUS admission on the held connection, active lock protection, cancellation and listener restart. Three additional consecutive runs passed. The Grammers build passed 156 library tests and 104 integration tests in 17 suites. Three subprocess helpers were excluded from standalone execution. Five default-feature suites passed 54 tests. Strict all-target Clippy passed with and without Grammers. The Grammers debug build, frontend type checking, lint, asset build, 121 unit tests, synthetic browser checks, the domain layout check and a standard launcher dry run passed.

**Release evidence still open.** Measure sustained playback and sync on a dedicated QA Telegram account, including recovery after a full process or host restart. No deployment or release approval is recorded.

Implement:

- [x] **ROXI-03D.01** Persistent session storage.
- [x] **ROXI-03D.02** Encrypted session secrets where required.
- [x] **ROXI-03D.03** Session ownership.
- [x] **ROXI-03D.04** Session registry.
- [ ] **ROXI-03D.05** Session lifecycle management.
- [x] **ROXI-03D.06** Controlled startup.
- [x] **ROXI-03D.07** Controlled shutdown.
- [ ] **ROXI-03D.08** Automatic reconnect.
- [x] **ROXI-03D.09** Session invalidation.
- [ ] **ROXI-03D.10** Session recovery.
- [x] **ROXI-03D.11** Session isolation between users.
- [x] **ROXI-03D.12** Prevention of concurrent unauthorized session ownership.

Investigate the most suitable Grammers session backend.

Do not assume local SQLite session files are suitable as the sole authoritative solution for the target deployment.

A PostgreSQL-backed session adapter may be implemented if supported by verified Grammers extension points and justified by testing.

If local session persistence is selected, define durable storage, locking, backup, permissions, and recovery contracts.

### ROXI-03E — Telegram networking

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Encrypted SOCKS5 & fail-closed HTTP/1.1 CONNECT proxy registry/bridge, browser CRUD/probe UI, per-connection assignment, health monitoring, single-DC route verification & migration quarantine, and controlled `reconnect_proxy` (`networking/services/{proxy,http_connect_bridge}.rs`, `networking/{dto,actions/web_proxies,http/handlers/proxies}.rs`, `ProxyManagerSection.tsx`, `telegram/{services/runtime,services/rpc}.rs`) · **Validation:** `domains::networking` unit 12/12, `proxy_management_http` 3/3 & `proxy_registry` 12/12 (default & `--features grammers-client`), `telegram_sessions` 7/7, strict Clippy both builds & Chromium E2E pass; live MTProto redirect/external proxy QA open · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-13 (Telegram Track Step 3): added migration `2026_12_13_000005_add_http_connect_proxy_support.rs` (applied on local `roxi_storage`, batch 30, 94/94), fail-closed `http_connect_tunnel` + `ProxyScheme::HttpConnect` in `proxy.rs`, ephemeral loopback `HttpConnectBridge` wired into `Runtime`, `http_connect` probe layer & extended HTTP proxy support, web endpoints `/account/proxies*` & `/account/telegram-connections/{id}/proxy`, secret-redacted `ProxySummary` DTOs, and bilingual `ProxyManagerSection.tsx`. `tests/proxy_management_http.rs` (3/3 both builds) and `tests/proxy_registry.rs` (12/12 both builds) pass against loopback SOCKS5/HTTP CONNECT/`resPQ` mocks. Secondary media DC handling (`03E.08`) and live external MTProto/network QA remain open.

Implement:

- [x] **ROXI-03E.01** SOCKS5 proxies (`proxy.rs`, `proxy_registry.rs`, `web_proxies.rs`, `ProxyManagerSection.tsx`; `proxy_management_http` & `proxy_registry` pass).
- [x] **ROXI-03E.02** Proxy authentication (`SOCKS5` user/pass RFC 1929 + `HTTP CONNECT` Basic auth + secret redaction verified in `proxy_management_http` 3/3).
- [x] **ROXI-03E.03** Per-connection ordered proxy selection and attempt limit in `TelegramProxyRouteEditor.tsx`. Create, edit and the route-specific PATCH share a single assignment action.
- [x] **ROXI-03E.04** Proxy health monitoring (`POST /account/proxies/{id}/probe` + `GET /diagnostics` + scheduled/manual runs verified).
- [x] **ROXI-03E.05** Direct connection only when explicitly permitted (`allow_direct` fail-closed guards in `runtime.rs`/`browser_auth.rs` & no silent fallback in `proxy.rs`/`http_connect_bridge.rs`).
- [x] **ROXI-03E.06** Data center routing (`rpc::ensure_dc_route`, `dc_id` fixed per `Runtime` dispatch; live multi-DC network QA open).
- [x] **ROXI-03E.07** Authorized DC persistence (`telegram_sessions.verified_home_dc` + composite binding checks verified in `telegram_sessions` 7/7).
- [x] **ROXI-03E.08** Media DC handling (fail-closed `1..=5` secondary media DC bounds, proxy-isolation guard `!self.proxied && !self.allow_direct`, and single `FILE_MIGRATE_X` retry through the same proxied `SenderPool` in `Runtime::read_document_chunk`, verified by `secondary_media_dc_and_file_migrate_parsing_enforce_bounds`; live cross-DC media redirect soak open).
- [x] **ROXI-03E.09** Telegram migration error handling (`dc_migration_required_at` / `migration_target_dc` fail-closed pause/quarantine verified).
- [x] **ROXI-03E.10** Controlled reconnect (`Runtime::reconnect_proxy` joined-sender swap + `HttpConnectBridge` replacement verified).
- [x] **ROXI-03E.11** Network timeout classification (`probe` `timeout` outcomes, `RPC_DEADLINE` & `RetryClass::Network` classification verified).
- [x] **ROXI-03E.12** HTTP CONNECT proxy support with optional authentication, preserving fail-closed routing (`http_connect_tunnel` + `HttpConnectBridge` + `407`/`200 resPQ` loopback tests pass in `proxy_management_http` 3/3; legacy LEG-0303).

Do not hardcode a Telegram DC in application logic.

Respect configured connection routing while handling legitimate Telegram DC migration requirements.

Preserve fail-closed behavior when a required proxy is unavailable.

Do not silently fall back to direct connections.

### ROXI-03F — Telegram operations

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Dialog/history/document discovery, zero-reupload catalog import, incremental live music sync, multipart upload/download, deletion, remote audit, RPC error/FloodWait classification & streaming `file_reference` recovery (`src/domains/telegram/{services,actions,http/handlers}/discovery.rs`, `runtime.rs`, `publication.rs`, `provider.rs`, `deletion.rs`, `rpc.rs`, `flood.rs`) · **Validation:** Isolated PostgreSQL integration (`telegram_discovery` 4/4 default & `--features grammers-client`, `telegram_provider` 34/34), strict Clippy both builds & Chromium E2E pass; live MTProto multi-chat soak open · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-13 (Telegram Track Step 2): added `2026_12_13_000004_add_telegram_discovery_and_imports.rs` (applied on local `roxi_storage`, batch 29, 93/93), `telegram/{dto,services,actions,http/handlers}/discovery.rs`, `Runtime` Grammers discovery/refresh/`GetFile` helpers (`runtime.rs`), idempotent zero-reupload catalog import (`POST /telegram/documents/{id}/import`), `POST /media/chats/{id}/sync-live`, `/telegram/documents/{id}/stream` Range endpoint with automatic `FILE_REFERENCE_EXPIRED` DB persistence recovery, and `TelegramSyncPanel.tsx` in `Music/Index.tsx`. `tests/telegram_discovery.rs` (4/4 in both default and `--features grammers-client`) verifies dialog/message pagination, redaction of `access_hash`/`file_reference` in JSON, `GET /files/verified` materialization, incremental cursor sync, and `FILE_REFERENCE_EXPIRED` retry/mismatch rejection. Live MTProto multi-chat soak remains open (`ROXI-03H`).

Implement and verify:

- [x] **ROXI-03F.01** Chat discovery (`Runtime::list_dialogs`, `/account/telegram-connections/{id}/dialogs`; `telegram_discovery` 4/4; live MTProto soak open).
- [x] **ROXI-03F.02** Channel discovery (`Runtime::list_dialogs` + `channel` kind filter & `media_chats` source attachment; `telegram_discovery` 4/4).
- [x] **ROXI-03F.03** User discovery where needed (`Runtime::list_dialogs` maps `user` & `saved_messages` peers plus `resolve_discovery_peer`).
- [x] **ROXI-03F.04** Dialog pagination (`limit`/`offset`/`has_more` pagination verified in `telegram_discovery` 4/4).
- [x] **ROXI-03F.05** Message retrieval (`Runtime::list_messages` & `refresh_document_reference` `get_messages_by_id`; compiled under `grammers-client`).
- [x] **ROXI-03F.06** Message history (`iter_messages`/`search_messages` + `offset_id` cursor + `telegram_chat_documents` upsert).
- [x] **ROXI-03F.07** File discovery (document/audio/video/photo indexing + `/telegram/documents` + zero-reupload `/telegram/documents/{id}/import`).
- [x] **ROXI-03F.08** Document upload (multipart `provider.rs` / `publication.rs` + `telegram_provider` 34/34; live multi-account scale QA open).
- [x] **ROXI-03F.09** Document download (`download_cache.rs` + `/telegram/documents/{id}/stream` Range reader).
- [x] **ROXI-03F.10** Media metadata (audio/video/image attribute extraction in `runtime.rs` & secret-redacted DTOs in `discovery.rs`).
- [x] **ROXI-03F.11** Message deletion (`deletion.rs` exact-message adapter & reconciliation; live deletion QA open).
- [x] **ROXI-03F.12** File reference refresh (`refresh_document_reference` & automatic `read_chunk_with_reference_recovery` DB persistence verified in `telegram_discovery` 4/4).
- [x] **ROXI-03F.13** Telegram error classification (`rpc.rs`, `publication.rs` & `DiscoveryError` mapping verified locally).
- [x] **ROXI-03F.14** Flood-wait handling (`flood.rs`, `rpc::flood_seconds` & `DiscoveryError::FloodWait` verified across `telegram_provider` 34/34).

### ROXI-03G — Session compatibility

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Investigate migration from existing MadelineProto sessions.

Do not assume session formats are interchangeable.

Determine:

- [ ] **ROXI-03G.01** Whether authorized session migration is technically possible.
- [ ] **ROXI-03G.02** Whether cryptographic authorization keys can be safely imported.
- [ ] **ROXI-03G.03** Whether reauthentication is necessary.
- [ ] **ROXI-03G.04** Whether Telegram account identity and existing file references remain usable.

Never expose actual authorization keys in logs or test output.

### ROXI-03H — Telegram live feasibility tests

**Task priority:** P0. Critical feasibility gate.

**Implementation:** Bounded local & live CLI QA probes (`telegram:roxi-discovery-qa --roundtrip`, `telegram:roxi-qa-live`, `telegram:roxi-bench`) implemented · **Validation:** Operator-authorized bounded live DC4 QA passed (`1 MiB + 17 B` roundtrip SHA-256, `HttpConnectBridge` + SOCKS5, dialog/history/`file_reference` refresh, `GetFile` 4 KiB chunks); multi-account live stress & >200 MiB remain open · **Release:** Not ready

**Dependencies:** Phases 01–02 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-13: `telegram:roxi-discovery-qa 1 1 --confirm --roundtrip` executed with explicit operator permission on DC 4 over both `socks5://127.0.0.1:10808` and `http://127.0.0.1:10808` (`HttpConnectBridge`): session restore (`1052–1730 ms`), live `1,048,593` B upload + Saved Messages publication (`transfer 8`, `msg 38829`) + full `GetFile` SHA-256 (`052e57059cf7d8f67840e648801de73cfcce75a4dafed5bd5bd2c3dd7eb7924a`, `35.56s`), live dialogs (`10`), history (`10`), `refresh_document_reference` (`25` B, `317–1001 ms`), and `GetFile` 4 KiB chunk reads (`159–229 ms`). See `docs/TELEGRAM-PROVIDER.md` and `docs/TESTING.md`. Run on single personal QA session on DC 4; large live files, multi-account stress, proxy-failure soak, and worker crash live tests remain open.

Use dedicated, explicitly authorized test connections.

Test:

- [x] **ROXI-03H.01** Small file upload/download (2026-12-13 live DC4 `1 MiB + 17 B` `transfer 8`/`msg 38829` + `GetFile` 4 KiB chunk reads verified; large/stress gate open).
- [ ] **ROXI-03H.02** Large file upload/download.
- [x] **ROXI-03H.03** SHA-256 integrity (2026-12-13 live full `GetFile` SHA-256 `052e57059cf7d8f67840e648801de73cfcce75a4dafed5bd5bd2c3dd7eb7924a` + chunk SHA-256 prefixes verified on DC4).
- [ ] **ROXI-03H.04** Parallel operations.
- [ ] **ROXI-03H.05** Multiple accounts.
- [ ] **ROXI-03H.06** Proxy failures.
- [ ] **ROXI-03H.07** Connection recovery.
- [x] **ROXI-03H.08** DC routing (2026-12-13 live DC 4 connection over both `socks5://127.0.0.1:10808` and `http://127.0.0.1:10808` `HttpConnectBridge` verified; multi-DC migration soak open).
- [ ] **ROXI-03H.09** Worker termination.
- [x] **ROXI-03H.10** Session restart (2026-12-13 live encrypted `PostgresSession` restore on `DC 4` across 3 independent processes in `1052–1730 ms` verified).
- [ ] **ROXI-03H.11** Simultaneous media streaming and upload.

Do not use the owner's ordinary Telegram account for destructive or stress tests.

### Phase acceptance gate

**Validation:** Not run.

- [ ] **ROXI-03-GATE.01** Grammers authentication works.
- [ ] **ROXI-03-GATE.02** Persistent sessions survive restart.
- [ ] **ROXI-03-GATE.03** All required connection types have a verified implementation path.
- [ ] **ROXI-03-GATE.04** File upload and download preserve integrity.
- [ ] **ROXI-03-GATE.05** Concurrent Telegram operations work.
- [ ] **ROXI-03-GATE.06** Proxy isolation is preserved.
- [ ] **ROXI-03-GATE.07** Critical unsupported features are documented.
- [ ] **ROXI-03-GATE.08** Live test evidence exists.

Do not claim MadelineProto replacement is complete until this gate passes.

---

## Phase 4 — Storage Provider Architecture

**Priority:** P0.

Implement a provider-independent storage architecture.

Telegram must remain the initial primary provider, but it must no longer dictate the architecture of every file operation.

### ROXI-04A — Storage contracts

**Task priority:** P0.

**Implementation:** Bounded streaming SigV4 `Telegram ↔ S3` multipart (`<= 5 MiB` chunks up to `2 GiB`, incremental SHA-256 readback), S3 `head_object`/`put_object`/`create_multipart_upload`/`upload_part`/`complete_multipart_upload`/`abort_multipart_upload`/`get_object_range`/`delete_object`, cross-provider worker execution (`execute_cross_transfer`, `storage:process-cross-transfers`), capability discovery (`/storage-network/capabilities`), and Mesh / cross-account transfers (`2026_12_13_000006`) · **Validation:** `domains::storage` unit 4/4 + `tests/cross_provider_transfers.rs` 2/2 (including `6 MiB + 19 B` S3 multipart streaming & worker execution) in both default and `--features grammers-client` builds + loopback SigV4 mock S3; live external S3/MTProto QA remain open · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-13 (Telegram Track Step 4 + Completion Slice B): added `2026_12_13_000006_create_cross_provider_transfers.rs` (applied on local `roxi_storage`, batch 31, 95/95), bounded streaming S3 multipart & `get_object_range` (`services/s3.rs`), `storage/{dto,actions,http/handlers}/cross_provider.rs`, `POST /storage-network/cross-transfers/{id}/execute`, `storage:process-cross-transfers` CLI worker, and `CrossProviderTransferPanel.tsx` Execute controls. Verified `6 MiB + 19 B` S3 multipart streaming (`2` parts), streaming SHA-256 readback, fail-closed `409` on corrupted readback, idempotent `request_id` replay, `Telegram Account A -> B` TUS migration binding, `Telegram -> Mesh` `'verified'` staging, and owner isolation (`404`); live external S3/R2/MinIO & active Mesh agent pull QA remain open.

Define typed storage interfaces for:

- [x] **ROXI-04A.01** Upload (bounded streaming spool `VerifiedSource` + SigV4 `create_multipart_upload` / `upload_part` / `complete_multipart_upload` up to 2 GiB verified in `cross_provider_transfers` 2/2).
- [x] **ROXI-04A.02** Download (bounded `<= 5 MiB` `get_object_range` S3 streaming + Telegram `GetFile` Range verified in `cross_provider_transfers` 2/2 & `telegram_discovery` 4/4).
- [x] **ROXI-04A.03** Streaming (`VerifiedSource::read_next` + S3 `get_object_range` + `/telegram/documents/{id}/stream` HTTP Range streaming verified locally without full-file RAM buffering).
- [x] **ROXI-04A.04** Metadata retrieval (`head_object` size probe, incremental first-chunk `ContentType::detect`, Telegram document attribute extraction & `ProviderCapabilitiesOverview`).
- [x] **ROXI-04A.05** Existence checks (`s3::head_object` + owner-scoped DB/replica checks verified in `cross_provider_transfers` 2/2; live external S3 open).
- [x] **ROXI-04A.06** Deletion (`s3::delete_object` + `abort_multipart_upload` + Telegram exact-message deletion adapter verified locally).
- [x] **ROXI-04A.07** Copy (`create_cross_transfer` SHA-256 readback-verified streaming `Telegram -> S3` multipart, Priority 4.1 real durable TUS/Telegram `S3 -> Telegram` pipeline + `s3_object_replicas` upsert, & `execute_cross_transfer` `Telegram -> Mesh`; live external S3/Mesh pull open).
- [x] **ROXI-04A.08** Move where supported (fail-closed readback-gated soft-trash on `Telegram -> S3` and Priority 4.1 post-verification `S3 -> Telegram` move settlement: deletes source S3 key ONLY after real Telegram SHA-256 readback verification transitions status `in_progress -> verified -> completed`; verified in `cross_provider_transfers` 4/4 incl. cancel-safety test).
- [x] **ROXI-04A.09** Verification (incremental source + destination streaming SHA-256 readback rejecting corrupted readback with `409` and deleting unverified S3 object).
- [x] **ROXI-04A.10** Capability discovery (`ProviderCapabilitiesOverview` / `/storage-network/capabilities` listing Telegram, S3, and Mesh targets & limits).
- [x] **ROXI-04A.11** Quota discovery where supported (per-connection `quota_bytes`/`max_upload_bytes` and Mesh capacity surfaced via `capabilities_overview`).

Use streaming interfaces rather than requiring complete files in memory.

### ROXI-04B — Provider capabilities

**Task priority:** P0.

**Implementation:** Unified `ProviderCapabilities` matrix (`src/domains/storage/services/providers.rs`), `/storage-network/capabilities`, and `CrossProviderTransferPanel.tsx` plus exact-message Telegram deletion adapter · **Validation:** `tests/cross_provider_transfers.rs` 1/1 (both builds), deletion simulator cases, and headless Chromium E2E; live external provider QA remains open · **Release:** Not ready

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-13 (Telegram Track Step 4): `capability_matrix()` explicitly declares per-provider support across `telegram`, `s3`, and `mesh` and renders badges in `CrossProviderTransferPanel.tsx` (`cross_provider_transfers` 1/1, both builds).

Providers should explicitly declare supported capabilities.

For example:

- [x] **ROXI-04B.01** Random access (explicitly declared `false` for Telegram MTProto, `true` for S3 & Mesh in `capability_matrix()`).
- [x] **ROXI-04B.02** Range reads (declared across Telegram `GetFile` / S3 HTTP Range / Mesh `RemoteFs`).
- [x] **ROXI-04B.03** Multipart uploads (declared `true` for Telegram & S3, `false` for Mesh).
- [x] **ROXI-04B.04** Resumable uploads (declared `true` for Telegram TUS & Mesh QUIC, `false` for sync S3 PUT).
- [x] **ROXI-04B.05** Server-side copy (explicitly declared `false` across mixed providers; verified readback copy used instead).
- [x] **ROXI-04B.06** Native folders (explicitly declared `false` for Telegram/S3 flat buckets and `true` for Mesh shared roots).
- [x] **ROXI-04B.07** Native metadata (declared across Telegram/S3/Mesh in `ProviderCapabilities`).
- [x] **ROXI-04B.08** Remote deletion (explicit exact-message Telegram adapter, token-fenced intent/absence reconciliation and local simulator tests; live provider QA remains open).
- [x] **ROXI-04B.09** Maximum object size (2 GiB Telegram ceiling / unbounded S3 & Mesh declared in `max_object_size_bytes`).
- [x] **ROXI-04B.10** Integrity verification (explicitly declares `sha256_full_readback`, `sha256_sigv4_readback`, `sha256_quic_lan_p2p`).

Do not pretend every provider has identical semantics.

### ROXI-04C — Telegram provider

**Task priority:** P0.

**Implementation:** Owner-scoped Telegram multipart, publication and full destination-checksum candidate with operator-managed account worker · **Validation:** Eleven isolated PostgreSQL/fake-transport tests plus one real small-file provider smoke test passed · **Release:** Not ready

**Dependencies:** ROXI-03A–03D, ROXI-05B/C, ROXI-06A/C; broader provider interfaces (04A/B), real account/network feasibility and live finalization validation remain release dependencies.
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: migration 2026_12_04_020000_bind_telegram_uploads, atomic TUS session selection, composite ownership FKs, immutable owner/account/home-DC route, scope checks, borrowed Grammers transport, account-specific PostgreSQL work discovery and foreground telegram:forward command. Four new tests validate owner isolation, rejected binding rollback, early forwarding via fake provider, stale DC/lease refusal and account retry/review blocking. Full suites: 76 Grammers-enabled and 71 default tests passed; both strict all-target Clippy runs, rustfmt and git diff checks passed. Migration applied to roxi_storage (batch 8; all 10 migrations ran). telegram:forward --help verified without network access. See docs/TELEGRAM-PROVIDER.md. Saved Messages only for personal accounts; live Telegram RPC and publication/verification QA, bot/channel destinations, full provider contract and production supervisor remain pending. No commit.

Integrate Grammers through the storage provider contract.

Keep Telegram-specific message identifiers, file references, DC information, and locator metadata isolated from ordinary file management logic.

- [x] **ROXI-04C.01** Owner-scoped immutable session/account/DC binding and database constraints.
- [x] **ROXI-04C.02** Atomic TUS creation and authorized provider selection.
- [x] **ROXI-04C.03** Runtime identity/DC checks and borrowed Grammers multipart transport.
- [x] **ROXI-04C.04** Account-specific durable work discovery and foreground forwarding command.
- [x] **ROXI-04C.05** Local provider-bound transfer, rejection and retry/review integration tests.
- [x] **ROXI-04C.06** Real Telegram multipart forwarding and live account validation (bounded small-file smoke test passed; broader live gates remain open).
- [x] **ROXI-04C.07** Publication, typed remote object locators and destination verification (implemented, locally validated and small-file live smoke test passed).
- [x] **ROXI-04C.08** Broader storage contract, download/range operations and authorized bot/channel/shared destinations (Slice C local implementation complete: `UploadDestination` + `2026_12_13_000007_extend_telegram_destination_bindings.rs` immutable channel/group/bot bindings, `channels::GetChannels`/`messages::GetChats` preflight, `SendMedia`/`channels::GetMessages`/`channels::DeleteMessages` transport, download cache/reconciliation/audit/deletion parity, and `telegram_channel_publication` 3/3 both builds; live external MTProto bot/channel soak & cross-user shared-grant delegation remain open).
- [x] **ROXI-04C.09** Supervised recovery, durable account cooldown and production orchestration (Slice D local implementation complete: `src/domains/telegram/services/circuit.rs` durable per-session cooldown & circuit breaker, `orchestration.rs` / `worker.rs` atomic admission & graceful probe drain, `POST /account/telegram-connections/{id}/circuit/reset`, `telegram:session-circuit-reset`, `AdminOverview` circuit counters, and EN/FA `TelegramConnectionsSection.tsx` controls; live multi-account MTProto & production supervisor soak remain open).

2026-12-04 update: source spool rehash against active-generation ACK digests, durable random_id intent, raw SendMedia/InputFile/InputFileBig, typed message locator, full streamed GetFile SHA-256 verification, no automatic republish, and read-only operator reconciliation implemented. Seven new simulated-provider PostgreSQL tests and one Grammers response-mapping unit test passed. Full suites: 84 Grammers-enabled tests and 78 default tests passed; both strict all-target Clippy runs, rustfmt and git diff checks passed. Both updated CLI help pages verified without network. See docs/TELEGRAM-PROVIDER.md. Live RPC/part expiry/cross-DC/CDN and crash-process gates remain open. No new migration or commit.

2026-12-04 live evidence: operator explicitly authorized a separate Grammers session for the existing central Roxi account; no legacy MTProto keys imported and PHP worker remained active. Restored session 1, verified actual home DC4, executed telegram:roxi-qa-live 1 1 --confirm over configured SOCKS5. Transfer 1: first ACK at ingress=confirmed=524288 before ingress completed; all three parts (524288, 524288, 17 bytes) acknowledged; Saved Messages message [redacted] published and fully downloaded; independent source and verified SHA-256 both 052e57059cf7d8f67840e648801de73cfcce75a4dafed5bd5bd2c3dd7eb7924a; elapsed 13.08 s. PostgreSQL independently confirmed completed, 1048593 verified bytes, retained spool and released leases. Build and strict feature-enabled Clippy passed. Not a throughput benchmark, browser HTTP concurrency test, large-file test or production release gate. No commit.

2026-12-13 update (Telegram Track Step 1): extended `telegram_sessions` with destination selection (`destination_kind`, `destination_chat_id`, `destination_title`), per-connection `quota_bytes`/`max_upload_bytes`, `is_default`, `shared_enabled`, plus `telegram_connection_invites` and `telegram_connection_grants` (`2026_12_13_000003_extend_telegram_connections.rs`). `telegram/actions/provider.rs` (`bind_with_mode`) now enforces connection `max_upload_bytes` and cumulative `quota_bytes` (`tests/telegram_connections.rs` 3/3).

2026-12-13 update (Slice D — Durable Account Cooldown, Native Circuit Breaker & Supervised Orchestration `ROXI-04C.09` / `ROXI-05F.22`): added migration `2026_12_13_000008_add_telegram_session_circuit_cooldown.rs` (batch 33, `97/97`), PostgreSQL circuit breaker & cooldown service `src/domains/telegram/services/circuit.rs`, supervisor/orchestration atomic half-open admission & shutdown probe settlement (`orchestration.rs`, `worker.rs`), `telegram:session-circuit-reset` & expanded `telegram:session-status` (`src/console/telegram.rs`), `POST /account/telegram-connections/{id}/circuit/reset`, `AdminOverview` circuit counters (`administrators.rs`), and EN/FA `TelegramConnectionsSection.tsx` badges/reset button (`telegram_circuit_cooldown` 3/3 both builds, `domains::telegram` 34/34 + 1 ignored, `telegram_provider` 34/34, `telegram_connections` 3/3, `telegram_channel_publication` 3/3, `admin_observability` 3/3). Live multi-account MTProto & production supervisor soak remain open.

### ROXI-04D — Local and S3 storage

**Task priority:** Local storage remains available to active work. S3-compatible storage is the [final stage](#current-delivery-order) after all other features.

**Implementation:** Partial (Priority 4.2 deployed live in `d1b3d15` on `Roxi` (`128/128`): migration #128 `2026_12_28_000004_create_s3_upload_bindings` via `tx.schema().create`, AWS SigV4 RFC-3986 path/query hardening + `60s` transfer timeouts + optional empty `key_prefix` in `CreateS3ConnectionInput` for root-level MinIO path-style buckets, `CommittedIngressReader` in `spool.rs`, `src/domains/storage/actions/s3_uploads.rs` direct TUS `Roxifile-S3-Connection` → SigV4 `PutObject`/multipart + independent SHA-256 readback + `retry_waiting` backoff/worker recovery wired into `process_pending_cross_transfers`, direct S3 streaming download/`HEAD`/`Range`/`416`/text-preview/`download-status` fallback after spool cleanup, and catalog listing/properties/copy/versions/search `provider: "s3"` visibility without leaking secrets. Priority 4.1 deployed live in `88acf3b` on `Roxi` (`127/127`): fixed the `S3 -> Telegram` data-loss bug via migration #127 `2026_12_28_000003_add_s3_source_fields_to_cross_transfers`, real durable TUS/Telegram spooling + SHA-256 readback, post-verification move settlement, and `202 Accepted` async `recover_s3_replica`. Priority 2.4 deployed in `27be199` on `Roxi`: standalone local filesystem & persistent application volume storage using native `laravel::storage`, `src/config/filesystems.rs` private disk `roxifile_volume` + `LocalVolumeStorage` defaulting to `enabled = false`, migration #126 `2026_12_28_000002_create_local_volume_objects` applied batch 10 (`126/126`), `LocalVolumeProvider`, `StorageProviderAdapter`, `/storage-network/local-volume*`, and `CrossProviderTransferPanel.tsx` 4-column capability grid. Live external S3/R2/MinIO bucket QA remains open) · **Validation:** `bash scripts/check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict `cargo clippy --locked --workspace --all-targets -- -D warnings` (`1m 22s`) & `--features grammers-client` (`1m 30s`) OK, `--lib s3` **5/5**, `tests/s3_tus_direct.rs` **5/5**, `tests/s3_storage.rs` **1/1**, `tests/cross_provider_transfers.rs` **4/4**, `tests/multi_provider_storage.rs` **2/2**, `tests/file_catalog.rs` **14/14**, `tests/media_streaming_range.rs` **1/1**, `tests/search_discovery.rs` **0 passed / 1 ignored** (private PostgreSQL fixture), `tests/tus_http.rs` **33/33 (1 Redis ignored)** passed · **Release:** Priority 2.4 deployed `27be199` (`ROXIFILE_LOCAL_STORAGE_ENABLED=false` default); Priority 4.1 deployed `88acf3b` (`127/127` migrations); Priority 4.2 deployed `d1b3d15` (`128/128` migrations, batch 12); live external S3/R2/MinIO bucket QA open

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Priority 2.4 (`local_volume.rs`, migration #126, `StorageProviderAdapter`) verified fail-closed disabled `409`, missing marker `503`, readonly `healthy: false`, owner quota `507`, range `200`/`206`/`416`, traversal `422`, cross-owner `404`, non-leaking overview paths, and non-destructive delete; Priority 4.1 deployed in `88acf3b` (`127/127`); Priority 4.2 verified locally against loopback SigV4 mock S3/MinIO (`s3_tus_direct` **5/5** covering single `PutObject`, `6 MiB + 19 B` multipart across part boundary, RFC-3986 path-style UTF-8 filename with empty `key_prefix`, quota `507`, disabled `409`, stranger `404`, empty `422`, mutual exclusion `400`, corrupt readback fail-closed deletion with `0` catalog rows, and transient `503` `retry_waiting` worker recovery with `retry_at`/`retry_class`). Live external S3/R2/MinIO bucket QA remains open as release validation.

Use native Laravel Storage where suitable.

Support:

- [x] **ROXI-04D.01** Local filesystem storage (`src/config/filesystems.rs` private `laravel::storage` disk `roxifile_volume`, `LocalVolumeProvider`, `StorageProviderAdapter`, `/storage-network/local-volume*`, `tests/local_volume_storage.rs` 5/5).
- [x] **ROXI-04D.02** Persistent application volumes (`.roxifile-volume.json` marker verification with `require_existing_marker`, `volume_key` binding check, `readonly` guard, `statvfs` space reporting, migration #126 `local_volume_objects`, `enabled = false` default).
- [x] **ROXI-04D.03** S3-compatible storage (Wave 3B registry/probe/UI + Priority 4.1 `88acf3b` verified `S3 -> Telegram` pipeline + Priority 4.2 `d1b3d15` direct TUS upload/multipart/SHA-256 readback, direct S3 streaming download/Range/text-preview, and catalog/search `provider: "s3"` visibility; live external S3/R2 QA open).
- [x] **ROXI-04D.04** Future MinIO compatibility (local MinIO path-style SigV4/multipart/range parity verified in `s3_tus_direct` 5/5 & `lib s3` 5/5; live external S3/R2/MinIO bucket QA remains open as release validation).

Retain a unified application storage-provider interface.

### ROXI-04E — Future providers

**Task priority:** P0.

**Implementation:** Deployed `27be199` on `Roxi` (documented, validated extension contracts only — no speculative WebDAV/SFTP network clients implemented before Telegram/Mesh live stabilization): `docs/STORAGE-PROVIDERS.md` defines auth, integrity, transport guard, and config contracts alongside `roxifile_core::storage_contracts::{ProviderExtensionPoint, ProviderExtensionKind, ProviderLifecycleStatus, provider_extension_points, WebDavExtensionConfig, SftpExtensionConfig, CloudStorageExtensionConfig}`, exposed via `extension_points` on `/storage-network/capabilities` and `/storage-network/local-volume` · **Validation:** `cargo test --locked -p roxifile-core` **10/10** (including fail-closed `validate_confined_object_key` & extension config validator tests), `tests/cross_provider_transfers.rs` **4/4** (verifying capability matrix `["telegram", "s3", "mesh", "local"]` and `extension_points` `["web_dav", "sftp", "remote_device", "mesh", "additional_cloud"]`), strict Clippy (workspace & `grammers-client`) and `check-domain-layout.sh` passed · **Release:** Contracts deployed (`27be199`); speculative WebDAV/SFTP/additional-cloud runtime clients intentionally deferred

**Dependencies:** ROXI-00C; Phase 03 Telegram provider gate (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/STORAGE-PROVIDERS.md`, `crates/roxifile-core/src/storage_contracts.rs`, `src/domains/storage/services/providers.rs`, `/storage-network/capabilities`, and `/storage-network/local-volume` `extension_points`. Live WAN/NAT Mesh & remote-device gates remain tracked under `ROXI-21B`.

Create documented extension points for:

- [x] **ROXI-04E.01** WebDAV (documented contract + `WebDavExtensionConfig` validator; no speculative network client).
- [x] **ROXI-04E.02** SFTP (documented contract + `SftpExtensionConfig` validator; no speculative network client).
- [x] **ROXI-04E.03** Remote devices (documented contract linked to `ROXI-21B` control plane & agent model).
- [x] **ROXI-04E.04** RoxiFile Mesh (documented contract linked to `ROXI-21B` Storage Mesh & `capability_matrix()`).
- [x] **ROXI-04E.05** Additional cloud storage (documented contract + `CloudStorageExtensionConfig` validator; no speculative network client).

Do not implement speculative providers before core Telegram storage is stable.

---

## Phase 5 — Advanced Transfer Engine

**Priority:** P0. Core application infrastructure.

Reimplement the original transfer engine with native Rust concurrency and Laravel-native orchestration.

Preserve all proven requirements from the original FILE-10, D-series, E-series, F-series, and G-series roadmap.

### ROXI-05A — Transfer domain

**Task priority:** P0. Core application infrastructure.

**Implementation:** In progress · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: typed upload geometry, bounded UploadWindow, and explicit UploadState/UploadEvent lifecycle reducer implemented. Six lifecycle tests cover verification-only completion, settled cancellation, terminal-state rejection, pause/resume and publication reconciliation. Total library tests 21 passed (16 transfer, 4 configuration, 1 readiness); fmt/check/clippy passed. Full transfer identifiers, directions, retry classes, ownership, database integration and download lifecycle pending. See TRANSFER-ENGINE.md. No commit in this turn.

Define strongly typed:

- [ ] **ROXI-05A.01** Transfer identifiers.
- [x] **ROXI-05A.02** Transfer generations.
- [ ] **ROXI-05A.03** Transfer direction.
- [ ] **ROXI-05A.04** Transfer state.
- [x] **ROXI-05A.05** Byte offsets.
- [x] **ROXI-05A.06** Part identifiers.
- [x] **ROXI-05A.07** Checksums.
- [ ] **ROXI-05A.08** Retry classifications.
- [ ] **ROXI-05A.09** Cancellation state.
- [ ] **ROXI-05A.10** Transfer ownership.
- [ ] **ROXI-05A.11** Storage destinations.
- [ ] **ROXI-05A.12** Session ownership.
- [x] **ROXI-05A.13** Pure upload lifecycle reducer with explicit transitions and negative tests; integration and other directions remain open.
- [x] **ROXI-05A.14** Pure cancellation settlement and uncertain-publication reconciliation transitions; worker execution remains open.

Use explicit state machines and exhaustive matching.

Prevent invalid transfer state transitions.

### ROXI-05B — Durable transfer state

**Task priority:** P0. Core application infrastructure.

**Implementation:** Durable upload, finalization and single-host persistent spool lifecycle implemented · **Validation:** Local PostgreSQL/filesystem integration validated · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: forward migration 2026_12_03_190000_create_upload_transfers applied on roxi_storage. PostgreSQL upload checkpoint and multipart ledger, nonnegative BIGINT constraints, bounded part window (max 1024), immutable known part digests across generations, transactionally folded contiguous ACK prefix, idempotent exact ACK, owner-scoped reads, expiring leases and monotonic fencing, durable retry timing, generation restart retaining ingress, cancellation request and ready-to-publish guard. Eight PostgreSQL integration tests passed; full Rust suite 41 passed, strict Clippy/fmt/diff checks passed. No live spool or Telegram operation; no independently verified file publication or cleanup. File identifier/verification/spool fields are schema only. Provider upload IDs must be fresh across all generations; adapter currently rejects reuse of the immediate previous ID only. Parallel independent connections and process-crash tests remain open. No commit in this turn. 2026-12-03 follow-up: migration 2026_12_03_200000_add_upload_finalization_checkpoints applied to roxi_storage. Provider identifiers now recorded per transfer/generation with uniqueness across its history; a part cannot be claimed before binding its provider ID. Durable publication intent binds unique key, destination and source SHA256; expired publication/verification leases enter needs_review. Reconciliation preserves intent and refuses to replace an observed file. Verification persists matching file ID, destination, byte size and digest; completion fences the lease. Cancellation settlement and spool cleanup intent/lease/receipt persisted. Four additional integration tests, 12 durable tests and 45 total Rust tests passed; all-target Clippy and fmt/diff passed. Checkmarks denote durable state tracking only, using synthetic worker evidence. Actual remote verification, independently proven absence/drain, account/DC scope, physical private spool and fsync/deletion/recovery integration remain open; no Telegram or filesystem operation was performed. No commit in this turn. 2026-12-03 spool follow-up: migration 2026_12_03_210000_add_spool_reservations applied to roxi_storage. Added a private single-host spool adapter with 0700 root/0600 regular files, owner and hardlink checks, no-follow path opens, stable flock writer coordination, per-transfer UUID names, persisted root identity, PostgreSQL-serialized per-user/global byte reservations, outstanding-disk-reservation checks and a minimum free-space floor. Bounded 1 MiB append runs in Tokio blocking pool; file and directory are fsynced before PostgreSQL ingress offset commit. Recovery truncates uncommitted tails, refuses missing committed bytes, and reads only committed bounded parts while computing SHA256. Cleanup is separately fenced, unlinks only the generated data path, fsyncs the directory, and retries safely if the unlink happened before its PostgreSQL receipt. Added SpoolStorage typed environment configuration and local private directory. Four PostgreSQL/filesystem integration tests cover quotas, disk floor, writer lock, wrong root, symlink rejection, stale lease, tail/missing-byte recovery, digest and cleanup crash window. Full Rust suite 49 passed; strict all-target Clippy, fmt and diff checks passed. Single-host local filesystem only; no multi-host/shared filesystem, HTTP TUS wiring, Telegram worker integration, orphan sweeper, abrupt SIGKILL test, load benchmark or production security review. No commit in this turn.

Store authoritative state in PostgreSQL.

Track:

- [x] **ROXI-05B.01** Total expected bytes.
- [x] **ROXI-05B.02** Committed ingress bytes.
- [x] **ROXI-05B.03** Telegram-confirmed bytes.
- [x] **ROXI-05B.04** Confirmed multipart ranges.
- [x] **ROXI-05B.05** Transfer generation.
- [x] **ROXI-05B.06** File identifier.
- [x] **ROXI-05B.07** Part checksums.
- [x] **ROXI-05B.08** Ownership leases.
- [x] **ROXI-05B.09** Fencing tokens.
- [x] **ROXI-05B.10** Retry state.
- [x] **ROXI-05B.11** Cancellation state.
- [x] **ROXI-05B.12** Finalization state.
- [x] **ROXI-05B.13** Destination verification.
- [x] **ROXI-05B.14** Spool lifecycle.

Use Redis only for caching, wake-ups, and coordination.

### ROXI-05C — Native asynchronous pipeline

**Task priority:** P0. Core application infrastructure.

**Implementation:** Partial candidate · **Validation:** Local evidence only · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: bounded asynchronous dispatch tick with at most eight in-flight part calls and bounded 1 MiB part reads; PostgreSQL/filesystem tests exercise in-flight ingress, out-of-order ACKs and 16 MiB backpressure. No complete process supervisor, global/account semaphore, cancellation drain or fairness yet.

Use Tokio and appropriate streaming abstractions.

Required capabilities:

- [ ] **ROXI-05C.01** Bounded memory.
- [ ] **ROXI-05C.02** Bounded channels.
- [ ] **ROXI-05C.03** Bounded task concurrency.
- [ ] **ROXI-05C.04** Async file reads and writes.
- [ ] **ROXI-05C.05** Streaming byte processing.
- [ ] **ROXI-05C.06** Backpressure.
- [ ] **ROXI-05C.07** Cancellation propagation.
- [ ] **ROXI-05C.08** Controlled shutdown.
- [ ] **ROXI-05C.09** Resource cleanup.
- [ ] **ROXI-05C.10** Fair scheduling.

Never load a multi-gigabyte file entirely into RAM.

### ROXI-05D — Native Laravel orchestration

**Task priority:** P0. Core application infrastructure.

**Implementation:** Single-host supervisor, opt-in native maintenance queue, atomic lock, event/tick metrics, idempotent catalog copy and verified Telegram-account cutover candidates · **Validation:** 101 local tests passed; end-to-end live and deployment gates pending · **Release:** Not ready

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-05: `telegram:supervise --confirm` discovers authorized, unowned, explicitly routed personal sessions with committed dispatchable work. Bounded account admission, shared manual/automatic runtime, weighted upload/publication/download dispatch, cooperative stop, conservative recovery and existing checksum-gated completion. Uses PostgreSQL as the durable queue; a private spool-root flock bounds local admission without replacing session/transfer fences. Native Laravel Rust 0.1.6 command and existing maintenance scheduler are used; no duplicate workflow ledger or per-part queue job. 30 provider integration tests passed, including readiness/ownership/route; Grammers-enabled library tests: 60 passed and one intentional subprocess fixture ignored; local TCP simulator discovery-to-verified-publication test passed. Strict feature-enabled library Clippy, Grammers feature check, rustfmt and diff checks passed. See [TELEGRAM-PROVIDER.md](TELEGRAM-PROVIDER.md#automatic-single-host-transfer-supervisor-roxi-05d). Live daemon validation and deployment remain open. No automatic stale-session takeover, installed service or live Telegram RPC. No commit.

2026-12-05 continuation: opt-in native TransferMaintenance job on the dedicated same-host queue, root identity guard, advisory cache lock, completion event and per-worker tick metrics. CopyCatalogFile and VerifiedStorageCutover use native database-backed workflows and owner-scoped UUID receipts committed atomically with catalog changes. Copy creates a logical alias of a verified immutable object; cutover moves one current file version to an independently uploaded, already verified identical object on a different authorized personal Telegram account, retaining the old object and history. Tests cover wrong spool identity, lock contention, replay, key conflict, owner isolation, stale version, alias rejection and equal-size mismatched SHA-256. Both workflow tests verified persisted completed run rows. 9 TUS HTTP + 30 provider + 60 feature-enabled library + 2 targeted TCP simulator workflow tests passed (101 distinct passing; one intentional library fixture ignored). Strict library Clippy passed before final SQL/session-lock refinement; final targeted workflow tests passed after refinement. Fifteen outstanding forward migrations applied locally to roxi_storage (batch 21, including three new migrations); both CLI help pages verified. No worker or live Telegram RPC started. Automated byte staging, cross-driver migration and old-source reclamation are not implemented. See [native orchestration operations](TELEGRAM-PROVIDER.md#native-orchestration-operations).

Investigate and use:

- [x] **ROXI-05D.01** Laravel Queues (opt-in bounded same-host maintenance job; deployed worker QA pending).
- [x] **ROXI-05D.02** Laravel Workflows (database-backed copy and verified cutover; in-process workflow tests passed).
- [x] **ROXI-05D.03** Laravel Atomic Locks (advisory cache lock; wrong root and contention tested; real distributed store QA pending).
- [x] **ROXI-05D.04** Laravel Events (maintenance completion event tested).
- [x] **ROXI-05D.05** Laravel Ticks (worker-local metric flush registered; live tick lifecycle QA pending).
- [x] **ROXI-05D.06** Laravel Scheduler (existing bounded maintenance tasks registered; deployment validation pending).

Use durable workflows for suitable logical operations, such as:

- [x] **ROXI-05D.07** Transfer initialization (existing durable PostgreSQL lifecycle; no second workflow ledger; local candidate).
- [x] **ROXI-05D.08** Transfer completion (existing durable PostgreSQL lifecycle; no second workflow ledger; local candidate).
- [x] **ROXI-05D.09** Destination verification (existing durable PostgreSQL lifecycle; no second workflow ledger; local candidate).
- [x] **ROXI-05D.10** Recovery orchestration (existing durable PostgreSQL lifecycle; no second workflow ledger; local candidate).
- [x] **ROXI-05D.11** File copying (idempotent same-owner logical copy; native database workflow replay tested).
- [x] **ROXI-05D.12** Storage migration. The 2026-12-20 [local transfer review](TRANSFER-ENGINE.md#telegram-and-linux-mesh-copies) supersedes the prior source-only Mesh and Telegram staging evidence. Live multi-account and device recovery remain open.
- [x] **ROXI-05D.13** Cleanup (existing durable PostgreSQL lifecycle; no second workflow ledger; local candidate).

Do not create a separate queue job or durable workflow step for every small Telegram part unless benchmarks justify it.

Keep high-frequency data transfer inside an efficient bounded asynchronous engine.

Persist the required checkpoints independently.

### ROXI-05E — Ownership and fencing

**Task priority:** P0. Core application infrastructure.

**Implementation:** Local single-host ownership/fencing candidate complete · **Validation:** 120 local regression tests passed · **Release:** Not ready (live MTProto and deployment gates pending)

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-05: existing independent ingress/transfer/cleanup leases and generation/fence CAS retained; session runtime adds fenced PostgreSQL heartbeats (15-second cadence, 5-second check deadline, 90-second stale threshold), current-owner preflight at logical RPC boundaries, and latched failure gates in the live part/publication/read/deletion adapters. Nonexpiring session ownership is retained until joined sender shutdown. Grammers session adapter holds the original private spool-root per-session kernel flock for the sender lifetime; identity includes machine ID, root/file device/inode and durable random nonce. Explicit operator recovery requires stale heartbeat, original existing lock acquired exclusively, matching durable identity and observed fence; an atomic receipt records the fence change. No automatic replay, no expiry-only takeover. Legacy/unguarded, replaced-inode or different-host reservations fail closed. 63 Grammers-enabled library tests (two intentionally ignored subprocess fixtures), six feature-enabled session tests, 12 durable-ledger tests, 30 provider tests, nine targeted local TCP simulator tests passed = 120 distinct passing; covers real independent lock-holder subprocess kill, stale owner rejection, graceful sender join, proxy handoff, ingress SIGKILL and uncertain part/publication recovery. Strict feature-enabled library Clippy, default and feature compile checks, rustfmt and diff checks passed. Migration 2026_12_05_090003 applied to local roxi_storage (batch 22); new CLI help verified. No actual MTProto session crash or deployed distributed takeover validation; no live account RPC, service restart or commit. See [session ownership](TELEGRAM-PROVIDER.md#session-ownership-heartbeats-and-local-crash-recovery).

Implement:

- [x] **ROXI-05E.01** Session ownership (nonexpiring PostgreSQL token plus private stable kernel guard for live runtime).
- [x] **ROXI-05E.02** Transfer ownership (owner-scoped independent ingress/worker/finalization/cleanup fences; regression tested).
- [x] **ROXI-05E.03** Renewable leases (current unexpired transfer lease renewal; fenced session heartbeat).
- [x] **ROXI-05E.04** Fencing generations (durable fence, provider generation and exact ACK claims; stale writers denied).
- [x] **ROXI-05E.05** Worker heartbeats (idle and active runtime, bounded DB checks, failure latch; local tests passed).
- [x] **ROXI-05E.06** Stale ownership detection (healthy/stale/unknown/unowned status; no time-only takeover).
- [x] **ROXI-05E.07** Controlled ownership handoff (joined sender shutdown, same-owner proxy replacement, explicit original-lock recovery).
- [x] **ROXI-05E.08** Graceful shutdown (join pool before release, stop heartbeat; abandonment retains owner).
- [x] **ROXI-05E.09** Crash recovery (same-host operator recovery and conservative transfer classification; local subprocess/fixture evidence; live crash gate pending).

Use native Laravel Atomic Locks where suitable.

Do not assume an expired distributed lock proves that an old worker or remote Telegram request has stopped.

Use durable fencing for critical state changes.

Prevent stale workers from publishing files or modifying current transfer state.

### ROXI-05F — Retry and failure handling

**Task priority:** P0. Core application infrastructure.

**Implementation:** ROXI-05F.01–.21 local failure-handling candidates complete; 21/22 checklist tasks locally closed; .22 planned (P1) · **Validation:** 263 distinct selected backend/crash cases passed in .21; .20 baseline 228 backend/frontend/browser cases · **Release:** Not ready (previous live gates, real MTProto settlement, physical/HA crash and deployed concurrency validation pending)

**Dependencies:** Phases 01–04 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-05 — ROXI-05F.01 only. Existing durable retry checkpoints and fencing retained. Part transport distinguishes a proven pre-dispatch connection failure (NetworkBeforeDispatch, existing network retry class/deadline/budget) from uncertain socket I/O or timeout (NetworkUncertain, paused with network classification; no automatic replay). Grammers 0.12.0 exposes I/O errors from both connection setup and the response path, so live InvocationError::Io is conservatively uncertain, not proof of no send. The TCP simulator can prove connect refusal before any frame write. New authenticated HTTP TUS + PostgreSQL + loopback simulator test uploads 1,048,593 bytes, ACKs part 0 before ingress finishes, refuses a TCP connection on an independently bound non-listening socket, verifies durable retry class/count/deadline/released lease and new fence, refuses early dispatch, finishes browser ingress, reopens spool and uses a fresh client after advancing only the test retry deadline. Exactly three accepted part sends (0,1,2), same provider upload ID/generation, one publication and matching source/verified SHA-256; catalog lists one file. Extended lost-part-ACK test checks network classification, pause and refusal of new worker dispatch; extended lost-publication-ACK test checks needs_review, no scheduled publication and reconciliation without another send. Nine focused tests passed: network_interruption_http_tus_resumes_from_durable_ack; local_lost_part_ack_pauses_and_preserves_source; local_lost_publication_ack_reconciles_without_resend; expired_clean_checkpoint_is_rediscovered_without_resending_acks; expired_claim_is_quarantined_and_never_automatically_replayed; local_http_tus_to_verified_destination; pipeline_retry_keeps_ingress_and_skips_acknowledged_parts; local_flood_wait_resumes_without_replaying_acked_parts; local_temporary_failure_and_retry_deadline. Strict Grammers-enabled library Clippy, feature/default compile checks, rustfmt and git diff checks passed. Fresh client/spool reopening is not a real worker process kill; no external Telegram RPC or live browser test. No new migration, development DB mutation, service restart or commit. Broad preliminary edits for other retry tasks were withdrawn before tests; ROXI-05F.02–.21 unchanged and open. No offline storage work.

2026-12-05 — ROXI-05F.02 only. Pin the already locked tokio-socks 0.5.3 error type used by Grammers 0.12.0 (optional runtime dependency with simulator dev dependency). The inspected Grammers connection path wraps a typed SOCKS setup error before handing the requested RPC to the sender, with NoRetries retained. Only this evidence permits ProxyBeforeDispatch; generic I/O, dropped requests or timeout on a proxied route remain ProxyUncertain (route context, not proof of root cause), paused without automatic replay. Persist proxy retry_class using additive migration 2026_12_05_090004_add_proxy_retry_class; tested only via isolated PostgreSQL migrations, development migration remains pending. Existing retry deadline/budget and fences retained. Runtime restore/reconnect preserves the typed setup failure and never falls back to direct; existing joined sender handoff, same owner/fence and verified identity/DC gates retained. Actual Grammers test with a test-only verified runtime marker and a rejecting local SOCKS5 handshake schedules the transfer retry and preserves session ownership until shutdown. Existing failed replacement test now asserts the typed error, old sender joined, same owner/fence and no second owner. Local SOCKS5 relay accepts only the exact loopback simulator destination; CONNECT refusal before send preserves first ACK, blocks early retry and rejects disabled/foreign assigned routes. Explicit owner-scoped replacement resumes remaining two parts (same provider ID/generation; exactly three simulator sends, one publication and verified SHA-256). Separate relay cuts the second upstream reply after reading its first byte: the simulator accepted both parts, but PostgreSQL retains only the first ACK, pauses with proxy class and rejects further dispatch/publication even after authorized route replacement. Simulator recovery uses a held registry lease and fresh clients; successful live Grammers reconnect and in-flight MTProto proxy fault remain unverified. Publication verification in this fixture uses the existing simulator transport, not a proxied MTProto session. Final results: four simulator proxy tests (proxy_failure_before_dispatch_recovers_on_authorized_route_without_replaying_ack, proxy_failure_after_dispatch_keeps_ack_and_blocks_unsafe_replay, proxy_switch_mid_batch_preserves_generation_and_acknowledgements, proxy_switch_with_uncertain_ack_does_not_replay), eight feature-enabled proxy-filtered library tests (including typed evidence, real local SOCKS rejection and failed handoff), two route policy tests (noninteractive_forward_requires_one_explicit_route and private_file_observes_atomic_replacement_and_rejects_unsafe_inputs), all nine .01 focused regressions listed above = 23 distinct passed, zero failed. Strict feature-enabled library Clippy, default compile check, feature compile/test, rustfmt and diff checks passed. No live Telegram account, production service, legacy database, development database migration or deployment used. No commit/push/branch/worktree. .03–.21 unchanged and open. No broader failover/reconnect scheduling/backoff or offline work undertaken.

2026-12-05 — ROXI-05F.03 only. Shared Telegram RPC classification in support/telegram/rpc.rs accepts explicit server RPC error codes 500–599, excluding FloodWait names; generic I/O, dropped replies, auth, migration and other non-server errors are not promoted to temporary server failures. Existing fenced part retry ledger, fixed delay and upload budget are retained; exhaustion records the temporary_provider class and pauses. The part test proves a parallel batch with part 0 rejected and parts 1–3 ACKed retries only part 0 after the persisted deadline, same provider upload ID/generation, increased fence and exactly one publication. Persistent temporary failure reaches the existing sixth attempt limit, then blocks dispatch. For already known destination messages, typed TemporaryRpcFailure enables read-only verification retries for inspect and read_chunk (including reference refresh/final inspect): at most two retries across the entire verification attempt, with a five-second fixed delay and scope/lease renewal before retry; retain the hash cursor and same document identity. No retry of SendMedia: even a 5xx response may follow a committed remote publication; keep the original intent in needs_review, reconcile known message only, never republish. Verification retry exhaustion retains the receipt, source and intent for review. Existing durable remote-cache read policy unchanged; contiguous-prefix regression passed. No new migration or dependency; .02 proxy migration tested on PostgreSQL test DB, still pending on development DB. Focused tests (7): local_temporary_failure_and_retry_deadline, temporary_provider_exhaustion_preserves_transfer_and_blocks_dispatch, temporary_verification_reads_retry_same_message_and_offset, temporary_verification_exhaustion_retains_receipt_without_resend, temporary_publication_response_never_replays_send_media, temporary_read_classification_does_not_promote_uncertain_io, temporary_rpc_requires_explicit_server_error_code. All 23 distinct .02 regression tests passed (including the overlapping local_temporary_failure_and_retry_deadline above and all nine .01 tests); additional only_explicit_reference_expiry_is_refreshable and parallel_cache_retry_commits_only_contiguous_prefix passed. Total 31 distinct passing, zero failed; feature and default cargo check, strict Grammers library Clippy, rustfmt and git diff check passed. Simulator typed responses are not real authenticated MTProto 5xx responses; real-provider transient RPC handling and read-only verification after temporary errors remain live validation gates. No production service, normal account, external Telegram RPC, development migration or legacy DB mutation. No branch/worktree/commit/push. .04–.21 unchanged and open; no wider FloodWait, authentication, budget/backoff or offline storage work undertaken.

2026-12-05 — ROXI-05F.04 only. Explicit FLOOD_WAIT and FLOOD_PREMIUM_WAIT share the duration parser; preserve full u32 provider duration, zero paced for one second, absent value uses prior conservative 86401-second fallback. Additive migration 2026_12_05_090005_add_session_flood_deadline adds nullable telegram_sessions.flood_until and backfills the maximum outstanding rate-limited upload/cache wait (cache lacks a reason column; conservative preservation of existing cache pacing). PostgreSQL clock and GREATEST enforce a nondecreasing deadline for the registered session. Upload batch records every explicit wait independently of failure precedence, even if another result is ambiguous, retry budget is exhausted or wait exceeds existing 24-hour automatic retry limit; ACK and ownership rules unchanged. Existing direct fenced schedule_retry also records the wait. Existing upload/publication/cache selection and supervisor admission predicates respect the deadline; direct dispatch entry points independently reject early work. Sequential publish, verify/reconcile, audit, remote deletion and source recovery RPCs check and record the wait; cache reads drain the already-started parallel batch and preserve longest wait. Restore/reconnect cannot issue identity RPCs before the deadline; explicit logout admission respects it. A FloodWait reply to SendMedia retains the publication intent in needs_review, never retries the send. Explicit wait during verification retains the receipt and does not use temporary-error immediate retries. Already dispatched parallel RPCs may settle; no claim that remote in-flight work can be revoked. Existing retry budgets, backoff, jitter and dispatch order retained; no broader scheduler redesign, account relinking or authentication challenge flow changes. PostgreSQL test DB migration exercised; .02 and .04 migrations remain pending on development DB. Focused flood tests (9): local_flood_wait_resumes_without_replaying_acked_parts, cache_flood_wait_preserves_longest_deadline_and_retry_budget, flood_mixed_with_uncertain_ack_retains_long_session_deadline, flood_publication_reply_preserves_intent_and_blocks_reconciliation_until_due, flood_verification_reply_preserves_receipt_without_read_retry, account_scheduler_honors_flood_wait_and_blocks_uncertain_dispatch, destination_flood_wait_does_not_refresh_or_resend, flood_wait_preserves_reported_duration_and_excludes_other_rpc_errors, flood_wait_blocks_runtime_restore_before_socks_connection. Mixed fault uses a 172800-second explicit wait plus lost ACK and proves a shorter wait cannot overwrite it and cancellation cannot clear it. Publication/read tests advance only the test clock records and reconcile without another send. Runtime test observes no loopback SOCKS connection during wait and clean ownership release. Additional tests extended and passed: remote_storage_audit_checks_metadata_hash_and_explicit_absence, file_recovery_reconstructs_missing_spool_and_ready_cache_without_new_reservations, provider_deletion_verified_then_reclaims_retained_spool. All 31 prior .03 tests (including .01/.02 regressions and one overlapping flood test) passed; 42 distinct passing total, zero test failures. Strict Grammers library Clippy initially flagged four collapsible-if findings; corrected and reran successfully, along with default cargo check, rustfmt/diff check and all nine focused flood tests. Live Telegram FloodWait behavior, actual time passage across real worker restarts and failure to persist a provider response during DB outage remain unverified; account-wide scheduling across replacement sessions and broader failure-handling work remain outside this task. No production service, external Telegram RPC, ordinary account, development DB migration or legacy DB mutation. No branch/worktree/commit/push. .05–.21 unchanged and open.

2026-12-05 — ROXI-05F.05 only. Explicit Telegram authentication RPC failures are classified separately from temporary server failures; named invalid/revoked/expired session cases remain a separate .06 contract. Additive migration 2026_12_05_090006_add_authentication_required adds nullable telegram_sessions.authentication_required_at and extends the upload retry_class constraint with authentication. The durable owner-scoped marker blocks automatic restore and transfer selection/dispatch, including existing publication, verification, download-cache, audit, deletion and recovery RPC boundaries. Upload authentication failure pauses after draining the batch, preserves ACKs, generation and provider upload ID, releases the exact transfer fence and does not schedule another retry. Cache authentication failure pauses without spending retry budget or losing the existing confirmed prefix; simultaneous FloodWait remains recorded. A publication with an unknown outcome retains its original intent in needs_review; a verification failure retains the known message receipt and source, without retrying SendMedia. An explicit operator verification of the same account and DC under the current fenced session reservation can clear the authentication marker; it does not clear FloodWait, automatically resume paused transfers or resolve an unknown publication. The owner-scoped transfer-status API and bilingual Transfer Manager expose a sanitized authentication-required status; telegram:session-status reports the boolean marker without credentials or raw RPC details. Six new tests passed: authentication_part_failure_preserves_acks_and_blocks_other_requests; authentication_publication_failure_keeps_unknown_intent_without_replay; authentication_verification_failure_keeps_receipt_without_read_retry; authentication_cache_failure_pauses_without_spending_retry_budget (including concurrent FloodWait and owner-scoped status); authentication_rpc_is_not_temporary_or_invalid_session; authentication_failure_blocks_fresh_runtime_and_requires_verified_identity. The existing authentication_input_is_bounded test also passed. All 42 prior .04 regressions passed, plus the complete 30-test Telegram provider suite, six feature-enabled Telegram session tests and one transfer-status test, with overlapping tests counted only once: 84 distinct passing, zero failed. Evidence is from the prior execution, not a fresh test run during this documentation-only closure. Strict Grammers-enabled library Clippy, default/feature cargo check, Rustfmt, git diff check, TypeScript typecheck, and TransferManager.tsx-specific formatting/lint (zero warnings/errors) passed. Repository-wide frontend vp check remains failing on seven unrelated formatting issues: resources/js/app.tsx, resources/js/components/search/ConditionEditor.tsx, resources/js/lib/byte-units.ts, resources/js/pages/Auth/AccountForm.tsx, resources/js/pages/Auth/AccountSettings.tsx, resources/js/pages/Search/Index.tsx, tests/frontend/dropped-files.test.ts; these files were not changed. Migration 090006 validated through isolated PostgreSQL test migrations; development database migration remains pending, alongside 090004 and 090005. Production untouched. Live QA gates: actual authenticated MTProto 401 responses, real operator re-verification of the same Telegram identity/DC, persistence of authentication failures during database outage, and live UI/worker behavior; simulator replies and synthetic RPC classification/verified-identity checkpoint tests are not real Telegram authentication. No production service, normal account, external Telegram RPC, development migration or legacy DB mutation. .06–.21 unchanged and open. No branch/worktree/commit/push.

2026-12-05 — ROXI-05F.06 only. Explicit named Telegram RPC errors AUTH_KEY_UNREGISTERED, AUTH_KEY_INVALID, AUTH_KEY_DUPLICATED, SESSION_REVOKED and SESSION_EXPIRED have a distinct sanitized InvalidSession classification; these are neither temporary server errors nor ordinary authentication failures. A generic I/O, transport failure, or local checkpoint/decryption error is not proof of remote session revocation and must not irreversibly invalidate a recoverable credential. Additive migration 2026_12_05_090007_add_invalid_session_quarantine adds telegram_sessions.invalid_session_at, a constraint requiring an owned quarantine or a finalized invalidated session, and invalid_session retry_class. Persisted quarantine blocks new runtime acquisition, restore/reconnect, authorization and checkpoint writes, binding, supervisor/transfer selection, dispatch and verification/reconciliation. Existing sender ownership, encrypted checkpoint, account identity and fence are retained while the sender is owned; no time-only release. The exact owner release after joined shutdown, or existing same-host stale recovery with original kernel-lock proof and exact fence, atomically finalizes invalidated, removes the stored encrypted snapshot and verified home DC, and increments the fence. An already unowned session finalizes atomically when the invalid response is recorded. Repeated observations cannot reactivate it; the prior account identity and immutable transfer binding remain, so a replacement session cannot silently adopt old work. Upload batch drains and pauses with invalid_session without consuming retry budget; confirmed parts, provider upload ID, generation and transfer fencing remain. Cache pauses without losing its confirmed prefix or spending retry budget, even with simultaneous FloodWait (which remains durable). Unknown publication intent stays in needs_review; known message receipt and source remain after verification failure, and no new publication/read is attempted. Status API, bilingual Transfer Manager, owner-scoped account settings and session-status command expose sanitized invalid-session status, distinguishing owned quarantine from finalized invalidation. Seven new tests passed: invalid_session_part_failure_preserves_acks_and_blocks_other_requests; invalid_session_publication_failure_keeps_unknown_intent_without_replay; invalid_session_verification_failure_keeps_receipt_without_read_retry; invalid_session_cache_failure_pauses_without_spending_retry_budget; invalid_session_rpc_has_distinct_terminal_classification; invalid_session_quarantines_owner_until_join_and_never_reuses_checkpoint; invalid_session_guarded_recovery_requires_original_lock_release. Extended account_settings_lists_only_owned_telegram_connections_without_secrets verifies both owned quarantine and final invalidation. Final distinct results: 32 focused Telegram simulator tests (including four new), 74 feature-enabled library tests (including three new; two intentionally ignored subprocess fixtures), one persistent spool test, 30 Telegram provider tests, six feature-enabled Telegram session tests, one transfer-status test and one account-settings test = 145 passed, zero failed, with repeated focused library runs counted only once. All 84 prior .05 cases included. Strict feature-enabled library Clippy, default/feature cargo check, Rustfmt, git diff check, TypeScript and touched TransferManager.tsx lint/format (zero warnings/errors) passed. Repository-wide frontend format findings on seven unrelated files from .05 remain outside scope; global check was not rerun. Migration 090007 exercised in the isolated PostgreSQL test DB; development migrations 090004–090007 remain pending; production untouched. Live QA remains open: actual named MTProto invalid-session responses and sender shutdown during real in-flight work, revoked-session recovery after real process termination, real replacement account authorization, live UI and failure to persist the invalidation during a database outage. Synthetic RPC classification, local TCP simulator and local lock/recovery tests are not live Telegram validation. No external Telegram RPC, ordinary account, production service, development migration or legacy DB mutation. No branch/worktree/commit/push. .07–.21 unchanged and open.

2026-12-05 — ROXI-05F.07 only. Explicit FILE_REFERENCE_EXPIRED (including Grammers normalization of FILE_REFERENCE_1_EXPIRED) permits bounded read-only refresh; FILE_REFERENCE_INVALID, FILE_REFERENCE_EMPTY and FILE_ID_INVALID are typed non-refreshable errors. Existing verification refresh remains bounded to two per verification operation; shared ReferenceRefresh extends that bound per cache fill tick, audit and source recovery operation. Each refresh inspects the exact known message, checks account/message/document/DC, size, filename and publication caption, and rechecks scope and caller-specific fence/cursor/evidence before the new RPC. Cache drains parallel responses and retains successful later replies in the batch; only a failed expired-reference offset is reread, and fsync/hash/contiguous-prefix checks still precede cursor commit. Refresh exhaustion or non-refreshable reference failure terminates the current cache fill as failed without automatic retry, preserving its confirmed prefix. Replaced document or invalid identity fails closed. Audit reports typed invalid-file-reference outcome; recovery retains the existing receipt and does not install a partial file. FloodWait during refresh is recorded and prevents further early RPCs; auth and invalid-session guards retained. No SendMedia retry or publication state rewrite is introduced. Six new TCP simulator/PostgreSQL cases passed: file_reference_expiry_verification_refreshes_only_failed_offset; file_reference_expiry_cache_keeps_prefix_and_successful_parallel_reply; file_reference_expiry_cache_exhaustion_stops_without_losing_prefix; file_reference_refresh_rejects_replaced_document_and_invalid_identifier; file_reference_refresh_audit_and_source_recovery_keep_hash_cursor; file_reference_refresh_flood_wait_stops_new_reads_and_preserves_cache_cursor. Extended only_explicit_reference_expiry_is_refreshable tests actual Grammers error normalization. Final distinct results: 39 simulator tests (34 regression-run cases including one of six new tests, plus five other new cases), 74 feature-enabled library tests, 30 Telegram provider tests, six session tests, one persistent-spool test, one transfer-status test and one account-settings test = 152 passed, zero failed, two intentionally ignored subprocess fixtures. Includes all 145 .06 cases and one additional active-cache-cancellation regression. Previous process 645548 exited 0; strict Clippy, default/feature cargo check, Rustfmt and Git diff check passed. No new migration; earlier 090004–090007 development migrations still recorded as pending, not executed in this task. Live QA remains pending for real MTProto reference expiry/refresh, changed or inaccessible remote messages and long-running concurrent reads; simulator models expiry and refresh responses, not a real Telegram-issued reference. Existing broader live gates retained. No real Telegram account, production service, branch/worktree/commit/push. .08–.21 unchanged and open.

2026-12-05 — ROXI-05F.08 only. Grammers 0.12.0 source confirms raw invoke_in_dc is fixed to the specified DC, while high-level file download helpers may follow 303 redirects and login helpers may mutate home DC. Existing RoxiFile contract permits only the verified account/session/DC binding; secondary media DC authorization is not implemented. Strict named 303 FILE_MIGRATE, NETWORK_MIGRATE, PHONE_MIGRATE, USER_MIGRATE and STATS_MIGRATE become sanitized DcMigrationRequired; valid targets 1–5 are recorded, malformed/missing targets retain a block with unknown target. Migration 090008 adds durable dc_migration_required_at/migration_target_dc and dc_migration retry_class. First known target persists; conflicting later redirects cannot silently change routing. Owner-scoped status, supervisor admission, new upload binding, upload/publish/download and all existing RPC wrappers respect the block. The current session reservation and checkpoint are preserved; registered-session home DC mutation is rejected, and authorization cannot replace an already verified home DC. Pending unbound login retains the existing Grammers login behavior. A DC redirect does not invalidate the session, bypass configured SOCKS5, reset ACKs, clear FloodWait, spend retry budget or create another upload generation. Drained upload pauses with dc_migration; cache pauses retaining confirmed prefix; publication stays needs_review, with intent/receipt intact. Eight new tests: dc_migration_part_failure_preserves_binding_and_acknowledgements, dc_migration_publication_preserves_unknown_intent, dc_migration_verification_keeps_receipt_without_read_retry, dc_migration_cache_preserves_prefix_and_flood_wait, dc_migration_classifies_only_explicit_redirects_and_valid_target, dc_migration_read_adapter_never_promotes_redirect_to_reference_refresh, dc_migration_blocks_restore_and_keeps_registered_home_dc_and_owner, dc_migration_registered_checkpoint_cannot_follow_login_helper. All passed. Full simulator suite: 104 passed, 5 ignored; feature-enabled library: 78 passed, 2 ignored; provider: 30; sessions: 6; focused persistent spool, transfer status, account settings: 1 each. Total 221 distinct passed, zero failed, seven ignored fixtures; full selected regression process 720080 exited 0. Strict feature Clippy, cargo check, TypeScript, touched-file format/lint and Git diff check passed; initial test import compile error corrected. 090008 validated on isolated test DB; development migrations 090004–090008 remain pending. No new external Telegram traffic or production validation. This is completion of local detection and fail-closed handling under the current single-DC contract, NOT implementation of automatic cross-DC migration or operator unblock/rebind. Live redirects, authorized cross-DC/media routing, actual migration and restart under real MTProto remain gates; broader ROXI-03E items remain open. .09–.21 unchanged and open.

2026-12-05 — ROXI-05F.09 only. Telegram file API documentation (https://core.telegram.org/api/files and https://core.telegram.org/api/errors) distinguishes explicit FILE_PART_X_MISSING from invalid part geometry and checksum errors. Grammers 0.12.0 normalizes it to FILE_PART_MISSING plus a numeric value. Strict code 400, valid index below the requested part count is required; malformed/missing/out-of-range index, FILE_PARTS_INVALID, FILE_PART_INVALID, FILE_PART_SIZE_CHANGED, FILE_ID_INVALID, FILE_REFERENCE_EXPIRED and MD5_CHECKSUM_INVALID do not prove temporary multipart loss. The missing-part classification is scoped to upload/SendMedia, not permanent-file reads. Migration 090009 adds first missing_part_index and observed_at per upload_provider_generations row and expired_multipart retry_class. Evidence is recorded under the exact user/transfer/generation/fence/owner/nonexpired lease and matching provider handle; historical ACKs/digests remain. For an explicit prepublication missing-part reply only, after the entire batch drains with no other failures and complete committed ingress, no publication intent, retained spool and verified session/scope, generation 1 may rotate once to a fresh random provider ID under the existing restart_generation fence; confirmed cursor resets for the new temporary ID, historical source digests are rechecked when claiming, and the original binding, source and session owner are preserved. No new retry-budget policy; second-generation expiry, partial ingress, mixed lost ACK or other failure pauses rather than blindly rotating. The simulator tests model a prepublication missing-part response and a fresh endpoint; official SaveFilePart/SaveBigFilePart error lists do not establish that real Telegram will return this error at that stage. Missing part from SendMedia is recorded atomically with needs_review while preserving publication key/source digest, ACKs, generation and retained spool; no receipt is fabricated, no intent cleared, no resend or replacement after an intent. Definitive post-intent retry/recovery is not certified and remains a separate safe-retry/reconciliation gate. Six new tests passed: multipart_expiry_prepublication_replaces_only_the_temporary_generation; multipart_expiry_second_generation_requires_review_not_unbounded_reset; multipart_expiry_mixed_lost_ack_retains_old_generation_for_review; multipart_expiry_incomplete_ingress_does_not_replace_generation; multipart_missing_part_requires_explicit_index_and_not_invalid_geometry; multipart_missing_part_is_only_a_publication_adapter_error. Extended local_expired_parts_refuses_completion now verifies typed missing-part evidence, preserved intent, ACKs and refusal of replay/reset. Final selected regression process 741472 exited 0: 50 simulator, 80 feature library (two ignored fixtures), 30 provider, 12 durable_upload and one persistent_spool test = 173 distinct passed, zero failed. Includes relevant .01–.08 focused regressions; full .08 selected baseline of 221 was not repeated for .09. Strict feature Clippy, cargo check, Rustfmt and Git diff check passed. Migration 090009 validated on isolated PostgreSQL test DB; development migrations 090004–090009 remain pending, production untouched. Live QA remains pending for real temporary part retention/expiry, actual named RPCs, safe prepublication replacement and post-intent reconciliation; no automatic recovery after a SendMedia intent, no production or ordinary Telegram account test. Prior changes through .08 committed and pushed as ff4391f before starting .09; .09 remains uncommitted. .10–.21 unchanged and open; no new branch/worktree.

2026-12-05 — ROXI-05F.10 only. Local filesystem boundaries classify actual std::io and rustix errno separately from remote RPC/SQL errors. ENOSPC/EDQUOT become DiskSpace (TUS HTTP 507); other local I/O errors such as EIO/EROFS/EFBIG become sanitized DiskIo (HTTP 500). Shared bounded write_checkpoint preserves the existing private-root/file guard and write + file fsync + directory fsync before any PostgreSQL cursor/digest commit. Failed writes and syncs never advance ingress or cache cursor; retain reservations and reconcile only the uncommitted tail on the next eligible attempt. Browser ingress remains retryable at the committed offset, without inventing success. Worker reads the entire prepared batch before making claims; disk/missing/unsafe source errors pause with durable retry_class=disk, release the exact fenced transfer lease, preserve ACKs/identity and dispatch no new RPC. Prepublication disk failure pauses before any intent, without clearing ACKs or creating a message; existing post-intent reconciliation remains unchanged. Cache local disk errors after fenced fill acquisition pause without incrementing network retry failures or scheduling automatic RPCs, retaining the confirmed prefix; existing explicit cache Resume rechecks local conditions and verified digest. Raw remote I/O still uses existing remote retry policy. A failure acquiring the local cache guard before fill acquisition returns an error without changing an active owner's state. Cleanup retains cleanup_pending and reservation until unlink/absence plus directory sync and fenced receipt; no new destructive reclamation. Additive migration 2026_12_05_090010_add_disk_failure_retry_class extends the upload retry_class constraint, and disk is prohibited as an automatic schedule_retry class. Nine new tests passed: disk_errno_classification_distinguishes_capacity_and_io, disk_error_responses_distinguish_capacity_from_io, disk_partial_write_and_sync_failures_keep_ingress_and_digest_checkpoint, disk_cleanup_sync_failure_keeps_reservation_until_receipt, disk_read_failure_mid_batch_creates_no_undispatched_claims, disk_cache_sync_failure_preserves_cursor_and_requires_explicit_resume, disk_missing_spool_pauses_worker_without_new_claim_or_dispatch, disk_missing_prepublication_source_blocks_publish_and_retains_acks, disk_cache_capacity_failure_pauses_and_resumes_verified_prefix. Test-only per-Spool fault injection simulates partial ENOSPC write, EIO at file/directory sync and read; local simulator missing source uses only disposable test files and impossible free-space floor, never fills the real disk. Final selected regression process 759700 exited 0: 57 simulator, 86 feature library (two ignored subprocess fixtures), 30 provider, 12 durable_upload, 16 persistent_spool and nine tus_http = 210 distinct passed, zero failed. Includes relevant .01–.09 regressions, source hash/claim fences, cleanup, SIGKILL tail recovery and concurrent TUS tests; not a full repository run. Strict feature Clippy, default/feature cargo check, Rustfmt and Git diff check passed. Migration 090010 validated on isolated PostgreSQL test DB; development migrations 090004–090010 remain pending, production untouched. Live QA gates: actual filesystem/device ENOSPC/EDQUOT/EIO or fsync failure, power-loss durability and concurrent real worker/disk failure, disk recovery on deployed mount. No hardware-fault or real disk-full test; explicit safe upload resume remains .20, database errors .11. No production service or Telegram account test. Existing uncommitted .09 preserved; .10 uncommitted, .11–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.11 only. Explicit SQLx/Laravel database errors are distinguished from provider transport errors; TUS lookup/storage errors return sanitized HTTP 503 for recognized connection loss or unavailable pool, never invent a committed offset. An exact fenced ACK or message receipt write may be repeated once for recognized lost connection, pool timeout or after-commit confirmation error; no provider RPC or new claim is retried by this helper. Unconfirmed ACK persistence drains the existing batch, retains the lease, generation and committed claim/ACK ledger, and uses existing expired-lease classification without automatic replay of unresolved parts. A database failure before dispatch prevents the new RPC even if claims were already written. Receipt persistence failure preserves the original publication intent and retained source; explicit same-message reconciliation verifies content without a second publication. Completion/catalog materialization remains atomic; failure cannot imply that the remote message is absent. A cache cursor persistence error returns a database checkpoint failure, does not spend the remote retry budget or truncate a possibly committed tail, and the next eligible fill reconciles the committed cursor under the stable lock. If persistence of a Telegram restriction fails (FloodWait, invalid session, authentication or DC migration), propagate the distinct ProviderEvidenceUnstored condition; the runtime latches new work off, joins its sender and deliberately retains the session reservation rather than permitting automatic reopening. This is conservative operator review, not proof that the restriction itself was persisted: recovery must consider the missing provider evidence and must not infer that its wait has elapsed. Other database errors latch the current runtime off; normal joined release remains possible when safe. Deletion cleanup is best effort so its secondary error cannot mask the primary failure. No new schema migration. Nine new tests passed: database_failure_ack_checkpoint_retry_does_not_repeat_rpc; database_failure_ack_rollback_drains_batch_and_quarantines_missing_checkpoint; database_failure_before_dispatch_keeps_claims_for_review_without_rpc; database_failure_receipt_checkpoint_retry_and_persistent_failure_never_republish; database_failure_single_receipt_write_is_recovered_without_second_publish; database_failure_cache_cursor_keeps_synced_tail_without_network_retry_budget; database_failure_ack_confirmation_lost_after_write_rechecks_same_attempt; database_failure_unrecorded_provider_restriction_retains_session_after_join; database_failure_tus_lookup_returns_503_and_preserves_committed_offset. Real test PostgreSQL constraint rollback plus scoped query-hook pool timeout/connection-reset injection and a simulated lost confirmation after a successful PostgreSQL write. Initial synthetic connection reset inside a nested Laravel test transaction invalidated its outer transaction; the ACK test was corrected to use injected pool timeout and separate post-write confirmation loss. All final selected runs passed. Regression process 790622 exited 0: 63 simulator, 88 feature library (two intentionally ignored subprocess fixtures), 30 provider, 12 durable_upload, 16 persistent_spool, nine tus_http; separate HTTP case process 795407 exited 0: one additional distinct test. Total 219 passed, zero failed in final selected runs, including nine new cases, prior .10 selected regressions and existing catalog rollback/ingress checkpoint tests. Strict feature Clippy, default/feature cargo check, Rustfmt and Git diff check passed. No new migration; earlier 090004–090010 development migrations remain pending and were not applied. Live QA gates: actual PostgreSQL disconnect/restart/failover, interrupted COMMIT response across independent physical connections, real provider responses while DB unavailable, process loss with unrecorded provider evidence and operator recovery of the retained reservation. Simulated failures are not certification of actual database failover or crash durability. No production service or normal Telegram account used. Existing .09/.10 changes preserved; .11 remains uncommitted; .12–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.12 only. PostgreSQL remains the source of durable transfer, session ownership, FloodWait, publication and download cursor evidence; no transfer/provider RPC depends on Redis cache or a volatile queue. The scheduled and queued periodic maintenance paths now share a single bounded local pass and stable private .transfer-maintenance.lock inode with nonblocking exclusive flock, held for the pass and never unlinked. Both validate the persisted spool root/budget before mutation, and existing independent PostgreSQL fences, per-source locks and cleanup receipts remain authoritative. If the optional maintenance queue dispatch returns an error or exceeds eight seconds, the scheduler logs a sanitized warning and attempts that same local pass; an ambiguously delivered job or later replay is guarded and eligible DB work is re-evaluated. This is specific to idempotent periodic maintenance (expiration, cache pruning, retirement, reclaimed deletion receipts), not a general queue fallback, distributed lock failover, or automatic replay of remote actions or catalog workflows. Security/rate-limit stores and strict readiness policy are unchanged; no process-local memory lock fallback. .env.example documents the same-host worker contract. Orphan inventory recognizes the stable maintenance inode. Existing maintenance test extended to verify same inode and exclusion. Two new persistent opt-in integration cases passed: redis_failure_queue_loss_and_restart_preserve_local_maintenance_fences and redis_failure_during_transfer_preserves_acks_session_flood_and_publication. Private Valkey 9.2.1 child via redis-server binary, TCP disabled, private Unix socket, DBs 12/13, no persistence, owned child stopped/restarted and cleaned by fixture. Verified real volatile cache, lock and queued-job loss; outage errors from native Redis cache/lock/queue; readiness 200/503/200; guarded fallback and job replay without duplicate cancellation/cleanup; recovery of native queue/cache without explicit connection purge; persisted session ownership and FloodWait during outage; transfer completed with same provider ID/generation and four exactly-once ACKed simulator part attempts; single publication and verified cache continuation after restart. Tests use actual isolated PostgreSQL test DB and loopback Telegram simulator, no shared Redis or real Telegram. Initial Rust PING generic inference compile error fixed; final isolated cases passed (process 814489). Selected regression process 816140 exited 0: 63 simulator, 88 feature library (two intentionally ignored subprocess fixtures), 30 provider, 12 durable_upload, 16 persistent_spool, 10 tus_http = 219 standard passed; both new opt-in Redis cases skipped in normal selection but explicitly executed successfully, total 221 distinct passed and zero failed in final runs. Strict feature Clippy, cargo check, Rustfmt and Git diff check passed. No new migration; previously pending development migrations remain untouched. Single-host private local spool assumption; no distributed/shared filesystem lock guarantee. Actual deployed Redis failover/partition, lost queue dispatch response under live worker, worker-process crash/redelivery, persistence/HA and workflow recovery remain release gates. Test directly invokes the job handler rather than a deployed queue worker. No production service or ordinary Telegram account used. Existing .09–.11 preserved; .12 uncommitted, .13–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.13 closure audit. Existing checkout changes (not reimplemented in this audit) serialize batch admission with cancellation, commit claims and renewal atomically before dispatch, accept exact admitted ACKs across the cancellation fence, prevent subsequent batch/publication admission, preserve unresolved claims and source reservation, and defer physical retirement to proven drain and the stable file lock. TUS termination/expiry, post-intent conflict and cache cancellation contracts are documented in SPOOL-RETIREMENT.md and TUS-PROTOCOL.md. Independent focused rerun process 853507 exited 0: seven simulator cases (five cancellation-specific cases, active cache cancellation/removal and DB failure before dispatch rollback), 12 durable_upload, 16 persistent_spool and 10 tus_http = 45 distinct passing, zero failed, one opt-in Redis case ignored in this run; fmt and diff checks passed. This is local evidence only, not a full suite or verification of the previous agent's test output. No new migration for .13; existing pending migrations untouched. Live in-flight MTProto cancellation, real worker termination and operator settlement of unresolved remote claims remain gates. Existing changes preserved; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.14 only. Upload automatic retry budget remains five scheduled retries across the entire transfer, shared by network-before-dispatch, proxy-before-dispatch, temporary RPC and rate-limited failures. schedule_retry now decides admission, consumes a unit or pauses at exhaustion, stores the class/deadline and releases the exact owner/user/generation/fence under one PostgreSQL transaction and atomic conditional UPDATE. No caller-side read/check can admit a sixth retry. An already exhausted transfer retains its count; the last admitted retry may still succeed, so the existing initial attempt plus five retries semantics are unchanged. Invalid/authentication/DC/multipart/disk and uncertain outcomes do not schedule automatic retries. Full FloodWait deadline persists even when retry budget exhausted; long waits remain paused as before. No budget refund on ACK, owner change, generation restart or checkpoint recovery. Cache retains the existing five retryable failure limit across an entire cache reservation rather than resetting on each successful chunk or completion. Only retryable errors consume the budget; identity/digest/reference/other terminal failures do not, and explicit pause/resume does not refund it. The fifth non-rate-limited failure stops cache fill; a fifth FloodWait preserves its full deadline before failing without further RPC. New explicit cache reservation after authorized removal is a separate operation. Existing verification/read-only and reference-refresh per-operation bounds remain unchanged; no scheduling order, backoff, jitter or manual retry redesign. No schema change: existing PostgreSQL columns and fenced transition enforce application budget, not an added database-wide upper-bound constraint on arbitrary direct SQL. Three new tests: retry_budget_is_shared_across_classes_fences_and_generations (stale duplicate transitions rejected, mixed classes, generation change, retained ACK, terminal pause); retry_budget_cache_survives_successful_progress_and_pause_resume (alternating successful offsets and failures, exhaustion and no further reads); retry_budget_cache_reference_failure_does_not_consume_transient_budget. Focused new cases process 859087 exited 0; final selected regression process 860993 exited 0: 70 simulator, 88 feature library, 30 provider, 13 durable_upload, 16 persistent_spool, 10 tus_http = 227 distinct passing, zero failed, four intentionally ignored fixtures/opt-in cases (two subprocess fixtures and two Redis integration tests not rerun here). Includes .13 cancellation cases, prior temporary-exhaustion and FloodWait-budget cases, stale-fence/recovery and SIGKILL ingress regressions. Strict feature Clippy, default/feature cargo check, Rustfmt, Git diff check passed. No new migration; previously pending development migrations remain untouched. Local tests demonstrate repeated/stale fenced transitions and generation/worker changes, not a simultaneous independent-connection retry race or an actual process crash at budget commit; those remain live/deployment QA gates. No production service or ordinary Telegram account used. Existing .09–.13 preserved; .14 uncommitted; .15–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.15 only. Shared saturating exponential delay uses the zero-based number of previously consumed retries, doubles the base, and caps without integer overflow. An explicitly supplied minimum larger than the normal cap is retained, subject to the existing scheduling input limit. Upload uses the persisted retry_count read under the exact locked transfer lease, and stores the computed deadline in the existing atomic budget/lease transition using PostgreSQL clock and GREATEST. The ordinary five-second base yields 5/10/20/40/80 seconds for the five admitted retries, with automatic cap 300 seconds; mixed transient classes, worker changes and generation restart share the same exponent. Download Cache uses cumulative persisted failures with base 60 seconds and cap 900 seconds; ordinary failures schedule 60/120/240/480 seconds before terminal fifth failure. Successful prefix and explicit pause/resume do not reset exponent. Provider FloodWait is not multiplied or capped by this policy: exact existing session deadline and rate-limited wait handling remain, including long wait pause and exhaustion semantics. Verification's existing two bounded temporary read retries now use 5/10 seconds (cap 30), same message, same offset, same receipt, ownership/scope recheck before further RPC; this per-verification counter is in-memory as before, not a new durable budget. No new SendMedia retry, no change to retry budgets, cancellation, scheduler selection, manual retry, or Jitter. New unit test exponential_backoff_doubles_and_saturates_without_overflow covers progression, cap, explicit minimum and extreme counters. Extended mixed-class durable test checks exact persisted 5/10/20/5/80 deadlines across fences/generation (fourth is explicit rate limit), temporary-provider exhaustion checks ordinary sequence and early scheduling exclusion, cache cumulative-budget test checks each deadline across progress/pause/resume, verification same-message/offset test checks elapsed >=15 seconds. Existing cache FloodWait and verification exhaustion tests passed. Focused process 869652 exited 0: seven distinct passing. Final regression process 872365 exited 0: 70 simulator, 89 feature library, 30 provider, 13 durable_upload, 16 persistent_spool, 10 tus_http = 228 distinct passed, zero failed, four intentionally ignored fixtures/opt-in cases (two Redis integration tests not rerun and two subprocess fixtures). Strict feature Clippy, default/feature cargo check, Rustfmt, Git diff check passed. No migration; existing development migrations remain pending and untouched. Tests advance disposable DB deadlines rather than wait for all upload/cache delays, verification exercises real elapsed delay. Independent process restart at deadline commit, deployed worker timing under load, real MTProto and prior release gates remain pending. Existing .09–.14 changes preserved; .15 uncommitted; .16–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.16 only. Stable domain-separated SHA256 pseudo-random additive jitter selects a millisecond delay per upload/cache/verification lane, transfer/object ID and prior retry count. Add between zero and 25% of the existing exponential delay, limited by available headroom to the policy cap; preserve any explicitly supplied minimum above the cap. No dependency or entropy-service requirement and no resampling at scheduler polling/restart. Upload persists the jittered deadline in its existing fenced budget transaction; cache persists it in the existing fenced failure transition, using PostgreSQL clock and GREATEST. Verification applies bounded jitter to the existing two read-only sleeps; no SendMedia replay. Provider FloodWait remains exact and is not jittered; session deadlines, retry budget, existing cancellation/fencing and uncertain-outcome rules unchanged. At the cap there is no extra jitter headroom, and actual dispatch dispersion depends on scheduler polling granularity; no claim of collision-free scheduling. Added jitter_is_stable_bounded_and_spreads_distinct_operations (128 distinct IDs per lane and exponent, deterministic repeatability, caps, extreme counters, dispersion) and jitter_deadlines_are_spread_and_not_resampled_by_stale_workers (12 persisted transfer deadlines, stale scheduling and early takeover refused, unchanged stored deadlines/counts). Extended mixed-class durable, temporary provider exhaustion and cache budget deadline assertions for additive range while preserving exact rate limit. Focused process 895283 exited 0 with seven distinct passing; final selected regression process 898558 exited 0: 14 durable_upload, 90 feature library, 70 simulator, 30 provider, 16 persistent_spool, 10 tus_http = 230 distinct passed, zero failed, four intentionally ignored fixtures/opt-in cases (two Redis integration tests not rerun and two subprocess fixtures). Strict feature Clippy, default/feature cargo check, Rustfmt, Git diff check passed. Tests inspect persisted deadlines and advance disposable test DB clocks/deadlines instead of waiting for long retry windows; actual verification sleeps exercised. No new migration/dependency, existing development migrations untouched. Independent-process restart and deployed high-concurrency scheduler/real MTProto dispersion QA remain pending. Existing changes preserved; .16 uncommitted; .17–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.17 only. Discovery's bounded 32-session keyset page now excludes sessions with only future retry deadlines, includes due upload/publication/cache and expired lease recovery candidates, and retains existing coarse queued/ingress discovery. Readiness rechecks owner, enabled assigned route, identity/DC and persisted session-wide restrictions before allocating a connection slot. The forwarding loop checks the durable FloodWait before opening a runtime, at each iteration and after drained work outcomes, yielding through joined shutdown instead of sleeping/reconnecting with an occupied slot; the supervisor does not add its generic 30-second error cooldown to a typed persisted FloodWait. No change to ordinary error cooldown, session ownership, uncertain-publication gates, exact provider duration, retry budget or retry deadline calculations. Ordinary cache backoff is object-local; removed the blanket session-wide exclusion for any future cache retry in both upload/publication and download selection, relying on the already-persisted session FloodWait and legacy conservative backfill in 090005 for provider-wide waits. The existing session-wide rate-limited upload fallback remains. Automated bounded slices may continue selecting other eligible work following an ordinary cache failure; explicit standalone forwarding retains its existing break behavior. Three new cases passed: flood_scheduler_skips_future_waits_across_keyset_page_and_rechecks_candidates (34 deferred sessions, eligible other owner, stale candidate, both deadlines, owner and route rechecks); flood_scheduler_cache_retry_is_local_but_provider_wait_blocks_all_session_lanes (ordinary cache backoff permits other work, typed simulated FloodWait blocks every lane and direct admission, independent account completes, exact persisted deadline survives shorter wait, original account resumes without duplicate publication); flood_wait_releases_supervisor_slot_without_extra_error_cooldown (typed cooldown policy). Focused process 920600 exited 0. Final selected regression process 922422 exited 0: 73 simulator, 91 feature library, 31 provider, 14 durable_upload, 16 persistent_spool, 10 tus_http = 235 distinct passed, zero failed, four intentionally ignored fixtures/opt-in cases (two Redis integration tests not rerun and two subprocess fixtures). Includes previous .16 selected baseline and existing QoS/automatic discovery integration cases. Strict feature Clippy, default/feature cargo check, Rustfmt and Git diff check passed. No migration or dependency; existing pending development migrations untouched. Tests use actual test PostgreSQL, synthetic session/account rows, local simulator and controlled test deadline advancement, not a running production supervisor or live Telegram. Actual multi-account sender shutdown/slot turnaround, deployed scheduler polling latency and real FloodWait recovery remain live QA gates; no guarantee of exact dispatch at deadline or cancellation of already admitted RPCs. Existing changes preserved; .17 uncommitted; .18–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.18 only. The owner-scoped no-store transfer status endpoint now exposes nullable retry_remaining_ms and flood_remaining_ms for upload and download cache from PostgreSQL statement_timestamp, preserving the existing retry_seconds wire contract and not exposing session identifiers/credentials. The per-object and bound-session waits are separate observations; the display uses the maximum applicable remaining duration, never adds the waits or guesses an absolute browser wall-clock deadline. React RetryWait anchors each successful poll to performance.now at receipt, ticks locally at 250 ms with seconds rounded up, and uses the next accepted snapshot to replace the observation. This is deliberately conservative: network/query/render latency can overestimate the remaining time until refresh; no claim of exact server dispatch time. No extra HTTP poll per tick; timer is local to the label. English/Persian UI shows effective Telegram wait, expiry awaiting server status, and a reminder that paused/review states remain blocked. Terminal/removal/cancelled/expired/terminated or invalid/authentication/DC-blocked rows do not advertise retry; stale/offline/visibility-wake status hides countdown until refreshed. Zero is informational only and never modifies server state, dispatches RPC, or enables controls based on estimated elapsed time. Existing server-backed action gates, retry budgets and scheduling are unchanged. Five new focused tests: retry_countdown_status_reports_owner_scoped_object_and_session_waits (actual isolated PG, local simulator, separate upload/cache deadlines, longer session wait, owner scope, private no-store, expired waits and unchanged state) and four pure TS countdown cases for monotonic timing, replacing observations/max wait, invalid/terminal/stale exclusion and queued/paused semantics. Extended existing Chromium transfer-manager-browser scenario uses actual built assets and loopback synthetic status/TUS server; verifies countdown changes between polls without extra request and tolerates a ten-day Date.now shift, in addition to prior transfer UX, notifications, theme and RTL/mobile checks. Process 938541 exited 0: two focused backend tests, all 28 frontend tests, types check, production asset build and Chromium scenario passed. Final selected backend/static regression process 942687 exited 0: 19 simulator tests (one previously opt-in Redis case ignored), one transfer_status test, strict feature Clippy, default/feature Cargo check, Rustfmt, touched-file vp fmt/lint (zero warnings/errors) and Git diff check. Total 49 distinct passing cases (20 Rust + 28 JS + one Chromium scenario), zero failed; .17 235-test baseline not fully rerun for this UI/status-only change. No new migration/dependency; existing pending development migrations not applied. Browser tests use synthetic server status, not a deployed supervisor, real Telegram or actual network-latency measurement. Real deployed timing, long suspended tabs and multi-tab polling contention remain release QA; a delayed/skipped poll may defer the next fresh observation, and countdown is not a permission or scheduling authority. No full repository lint or test suite claimed. Existing .17 commit 002d766 preserved; .18 remains uncommitted; .19–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.19 only. Existing route-change reconnect remains restricted to a verified, exclusively guarded runtime between settled dispatches, without releasing its PostgreSQL session owner/fence. New explicit sender_joined proof distinguishes successful join from an absent/failed runner. Timeout borrows the JoinHandle rather than detaching it inside stop; retains the handle and latches ownership failure, forbids replacement, allows a subsequent bounded stop to obtain actual join proof before clean shutdown. Join error retains the session reservation and cannot be converted into a successful stop by an absent runner. If consuming shutdown itself cannot join within its deadline, Drop still does best-effort disconnect and deliberately retains DB ownership; no automatic recovery claim. Before creating a replacement, recheck the still-current lease/heartbeat, persisted invalid/authentication/DC/FloodWait gates, committed session checkpoint and unchanged home DC. Restore must verify the same account and DC; unsuccessful handshake blocks further in-place reconnect and requires shutdown. Chosen cap three route replacements per runtime; exhaustion blocks the challenge, returns typed ReconnectBudget and existing supervisor generic 30-second cooldown applies after joined release. This is a per-runtime cap, not a persisted global reconnect budget across supervisor/process restarts. No change to Grammers NoRetries, route selection, ordinary transfer scheduling or existing durable ACK/publication gates; no direct fallback or new RPC replay. Five new tests controlled_reconnect_rechecks_new_flood_after_join_and_releases_clean_owner, controlled_reconnect_timeout_retains_join_handle_and_fences_replacement, controlled_reconnect_failed_join_never_releases_owner, controlled_reconnect_budget_stops_route_churn_and_preserves_owner, controlled_reconnect_after_join_refuses_authentication_and_stale_owner. Existing real local SOCKS rejection test extended to check attempted replacement count and refusal of repeated handshake. Tests use actual PostgreSQL fixtures, lazy Grammers sender join, loopback SOCKS rejection, and injected delayed/aborted tasks to model join failure. Focused process 984884 exited 0 with six passing; strict feature Clippy and default/feature cargo check passed. Final selected regression process 986484 exited 0: 96 feature library, six telegram_sessions, 31 provider, 42 simulator, one transfer_status = 176 distinct passing, zero failed, three ignored (two subprocess fixtures and one opt-in Redis case). Existing simulator proxy-switch, acknowledged-part preservation, unknown ACK/publication, FloodWait, cancellation and ownership regressions passed; no actual successful MTProto replacement handshake exercised. Rustfmt and Git diff check passed. No migration/dependency; prior development migrations untouched. Prior .18 frontend changes preserved, not re-tested in browser for this backend-only change. Actual successful route replacement over live MTProto, real in-flight sender termination/timeout, sustained deployed route churn and process-restart behavior remain release gates. Existing .18 and .19 uncommitted; .20–.21 unchanged and open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.20 only. Migration 090011 adds nullable upload_transfers.manual_retry_fence, positive and no greater than the current fence; no backfill of historical pauses because a class/count alone does not distinguish an explicit retryable rejection from an unknown remote outcome. Only the drained retryable exhaustion transition (or explicit long FloodWait pause) records a grantable current-fence marker. Ordinary/uncertain pause, cancellation and ownership changes cannot reuse that marker. Owner-scoped CSRF-protected POST /transfers/{opaque-tus-id}/retry accepts canonical positive decimal fence string; unauthorized foreign resources return 404, malformed token 422, ineligible/unsafe checkpoint 409, recognized DB failures during admission 503. Status returns nullable manual_retry_token only for structurally eligible, fully ingressed verified retained source with no intent, no active transfer/ingress/session owner, same authorized immutable account/DC, enabled assigned proxy and due object/session deadlines. It is an advisory snapshot, not an authorization. The endpoint acquires the stable spool guard, checks current source geometry, streams and hashes all committed source parts using bounded memory, validates provider generation/ID and matching claim digests/ranges plus contiguous ACK prefix, and then under transaction locks rechecks exact fence, source geometry/checkpoint, ownership, account/DC, route and all persisted restrictions before queuing. No RPC, new generation, ACK deletion, publication replay or automatic budget refund; one explicit grant consumed by advancing fence and clearing marker. A subsequent definitively retryable failure may produce a new explicit grant, not an automatic retry loop. Existing budgets and publication/verification/worker admissions remain authoritative. Old paused rows, incomplete ingress, disk/corrupt, expired multipart, invalid/auth/DC and ambiguous claims/publications are not automatically grantable. Full source scan runs in blocking I/O off the async executor, retaining guard and no DB transaction across hashing; request latency for large files and independent concurrent requests still require deployment testing. Download Cache Resume now refuses exhausted budget and session restrictions while preserving cursor; failed-cache removal/recreation remains a separate explicit new reservation, not an in-place retry or prefix-preserving reset. Transfer Manager distinguishes 'Retry Telegram transfer' from browser ingress and 'Recreate cache', confirms explicit user intent, sends exact string fence once, hides absent/stale tokens and blocked cache resume. Three new cases passed: manual_retry_safe_exhaustion_preserves_ledger_and_rejects_stale_requests (real PG/HTTP, guest and other-owner rejection, malformed/stale token, FloodWait, held session, auth, disabled route, corrupt source, exact same generation/ACK/ID/budget, single publication and no RPC during requeue), manual_retry_refuses_uncertain_claim_even_with_exhausted_budget, manual_retry_cache_resume_cannot_clear_session_flood_or_budget. Initial missing Section import fixed. Focused process 1018067 exited 0 with three new cases, 28 frontend tests, TypeScript, asset build and extended Chromium scenario using synthetic loopback status/TUS server (only safe row has button, confirmation, exact >JS-safe-integer fence string and CSRF, one POST, token removed on refresh). Final process 1021012 exited 0: 47 simulator, 14 durable_upload, 96 feature library, 31 provider, one transfer_status, 10 tus_http = 199 distinct Rust passing; with 28 JS and one Chromium scenario, 228 distinct passing, zero failed in final runs, four ignored opt-in/subprocess cases. Strict feature Clippy, default/feature Cargo check, Rustfmt, touched-file vp fmt/lint, Git diff check passed. Fresh test PostgreSQL migrations exercised; 090011 not applied to development, previous pending migrations unchanged. No live MTProto or deployed worker used. True independent-connection concurrent manual admission, cancellation at hash/commit boundary, ambiguous HTTP/COMMIT and large-file request timing, live Telegram/manual retry and existing release gates remain pending. No claim of production readiness. .18/.19 changes preserved; .20 uncommitted; .21 remains open; no branch/worktree/commit/push.

2026-12-05 — ROXI-05F.21 only. Shared expired forwarding classifier now uses row locking with SKIP LOCKED, atomically fences and releases only expired retained bound transfer leases, clears stale manual retry marker, preserves committed ACKs/generation/source/intents/receipts and all retry evidence. A bounded local Maintenance sweep independently classifies up to 32 expired forwarding leases on the exact registered spool root even when the session is owned, blocked, unrouted or cooling down; no provider connection, no session ownership changes, no remote mutations. An additional bounded sweep fences up to 32 expired ingress leases without changing offsets, digests or bytes; next guarded append reconciles any uncommitted tail. Existing local maintenance lock, expiry/cancellation, cache and cleanup behavior remains. Clean checkpoint becomes eligible under existing scheduler gates, unknown part stays paused with source retained, any publication intent stays needs_review for explicit verification; no speculative replay. Four new rollback-isolated integration tests durable_recovery_offline_clean_checkpoint_requires_matching_spool_and_keeps_ack, durable_recovery_offline_maintenance_keeps_unknown_publication_for_review, durable_recovery_offline_maintenance_preserves_flood_budget_owner_and_unknown_claim, durable_recovery_maintenance_processes_bounded_batches_without_telegram_runtime passed. The job test uses 33 expired plus one active ingress/worker lease: first pass 32, second one, subsequent unchanged, no session release. Extended physical fsync-tail SIGKILL test invokes ingress sweep before append; extended committed-worker crash case verifies retry count and FloodWait survive offline classification. Crash harness uses a distinct private Unix-socket-only PostgreSQL cluster per case (one persisted spool root/budget per cluster); new opt-in local_publication_receipt_worker_crash_never_republishes and its ignored child fixture use the actual publication pipeline and a test-only loopback adapter that suspends after successful remote reply but before returning receipt. Parent SIGKILLs exact child, verifies durable intent without receipt/catalog, recovers expired lease, rejects another publication and explicitly reconciles one message via full SHA-256. Process 1049514 exited 0: three new offline cases plus extended ingress-tail case, all three independent private crash tests passed: CRASH_RESULT worker_signal=9 database_immediate_restart=true durable_acks_before=2 total_sends=4 sha256_verified=true; HTTP_PATCH_CRASH_RESULT server_signal=9 restart=true recovered_offset=0 completed_offset=1048576; PUBLICATION_CRASH_RESULT worker_signal=9 publication_calls=1 pre_receipt_crash=true reconciled=true sha256_verified=true. Process 1051460 exited 0: new maintenance batch case, strict feature Clippy, default Cargo check. Earlier feature Cargo check passed (1044395). Final process 1052386 exited 0: 84 simulator, 96 feature library, six session, 31 provider, 14 durable_upload, 16 persistent_spool, 10 tus_http, one transfer_status, two opt-in real isolated Valkey stop/restart cases = 260 distinct selected passing; plus three separate crash tests = 263 distinct, zero failed, five new executable cases, one new ignored child fixture; two ignored library subprocess fixtures not independently rerun. Redis cases skipped in ordinary selection were explicitly passed separately. Rustfmt, Git diff check and bash syntax check passed. All actual process/database crashes isolated to fixture processes/private clusters, provider simulated; no real Telegram, shared DB or Redis restarted, no 200 MB tests. No migration/dependency added; existing 090011 and prior development migrations untouched, fresh private crash clusters applied current migrations. .20 frontend baseline not rerun for backend-only .21. All 21 checklist items are locally complete; release is not certified. Actual host power loss/storage hardware, interrupted COMMIT at network boundary, PostgreSQL HA/failover, independent connection contention, real MTProto in-flight settlement and deployed workload QA remain; no automatic stale session takeover or unknown mutation replay. See CRASH-RECOVERY.md for reproduction. Existing .18–.20 changes preserved; .21 uncommitted; no branch/worktree/commit/push.

Classify:

- [x] **ROXI-05F.01** Network interruptions (local TUS/TCP/PostgreSQL evidence above; proven pre-dispatch retry, ambiguous I/O fails closed, persisted ACK preserved; live gate pending).
- [x] **ROXI-05F.02** Proxy failures (local typed SOCKS setup refusal, proxy-cut reply, owner/fence/ACK preservation and allowed route policy validated; live gate and development migration pending).
- [x] **ROXI-05F.03** Temporary Telegram failures (explicit server RPC classification, durable part retry/ACK preservation, bounded read-only verification retry and one-shot publication locally validated; live gate pending).
- [x] **ROXI-05F.04** Flood waits (explicit duration classification, monotonic durable session deadline and early-dispatch guards with local evidence; live QA and development migration pending).
- [x] **ROXI-05F.05** Authentication failures (local durable authentication block, sanitized status, preserved ACK/receipt/intent and no automatic retry validated; development migration and live QA pending).
- [x] **ROXI-05F.06** Invalid sessions (explicit invalid-session classification, durable quarantine, fenced finalization after sender/lock proof and preserved ACK/receipt/intent locally validated; development migration and live QA pending).
- [x] **ROXI-05F.07** Invalid file references (bounded explicit-expiry refresh, identity and cursor checks, no republish; local validation complete, live QA pending).
- [x] **ROXI-05F.08** DC migrations (local typed redirect detection and fail-closed handling for immutable single-DC bindings; actual cross-DC migration remains a separate release gate).
- [x] **ROXI-05F.09** Expired multipart data (typed missing-part evidence, bounded safe pre-intent generation replacement, no post-intent replay; local validation complete, live and post-intent recovery gates pending).
- [x] **ROXI-05F.10** Disk failures (local disk classification, sync-before-commit, fenced pause, retained checkpoints/reservations and explicit cache resume validated; real disk/device QA pending).
- [x] **ROXI-05F.11** Database failures (bounded exact checkpoint confirmation, no RPC replay, retained uncertain evidence and session reservation, TUS 503 and cache cursor reconciliation locally validated; real outage/COMMIT/failover QA pending).
- [x] **ROXI-05F.12** Redis failures (isolated real Valkey stop/restart, same-host maintenance exclusion and safe fallback, durable transfer/session/cache continuation validated; deployed queue-worker and HA QA pending).
- [x] **ROXI-05F.13** Cancellation (local admitted-batch drain, fenced ACK preservation, no next dispatch and conservative cleanup validated; live settlement pending).

Implement:

- [x] **ROXI-05F.14** Bounded retry budgets (atomic fenced upload budget, persistent cumulative cache failure budget, no refund on progress/worker/generation change, exhaustion and prior regressions locally validated; independent multi-worker/crash QA pending).
- [x] **ROXI-05F.15** Exponential backoff (bounded exponential upload/cache deadlines from persisted counters, bounded verification read delays, exact FloodWait preserved; local tests passed, deployed timing QA pending).
- [x] **ROXI-05F.16** Jitter (stable bounded additive millisecond jitter, persisted deadlines, exact FloodWait preserved; local tests passed, deployed scheduler dispersion QA pending).
- [x] **ROXI-05F.17** Flood-wait-aware scheduling (due-only retry discovery, readiness recheck, bounded-runtime yield, object-local ordinary cache backoff and session-wide FloodWait validated locally; deployed multi-account QA pending).
- [x] **ROXI-05F.18** Retry countdowns (owner-scoped millisecond PostgreSQL observations, monotonic client countdown, session-aware effective wait, zero remains informational; local API/frontend/Chromium validation passed, deployed timing QA pending).
- [x] **ROXI-05F.19** Controlled reconnect (explicit joined sender proof, rechecked session gates, bounded route replacements, no parallel sender or replay; local tests passed, live handshake/termination QA pending).
- [x] **ROXI-05F.20** Safe manual retry (explicit fenced safe-pause evidence, owner-scoped requeue with full verified source and session gates, no budget reset or uncertain replay; local API/frontend/Chromium validation passed, deployed concurrency/live QA pending).
- [x] **ROXI-05F.21** Durable recovery (bounded offline ingress/forwarding recovery, preserve unknown claim/intent, actual private worker/HTTP SIGKILL and PostgreSQL restart passed; live/hardware/HA QA pending).

- [x] **ROXI-05F.22** Provider circuit breaker / Laravel Fuse evaluation (Slice D local completion: evaluated `laravel-fuse` as PHP-only and incompatible with Rust/PostgreSQL lease & FloodWait fences; implemented idiomatic native PostgreSQL per-session circuit breaker & durable cooldown in `src/domains/telegram/services/circuit.rs`, atomic single-probe `half_open` admission, FloodWait/quarantine precedence, `telegram_circuit_cooldown` 3/3 both builds, `/admin/overview` telemetry & audited reset; live multi-host MTProto soak remains open).

  - Evaluate Laravel Fuse for Laravel Rust: release maturity, API/queue integration, shared-state backend, licensing and maintenance; prefer an idiomatic native Rust implementation if the package cannot satisfy the existing durability contracts. Do not add a dependency before evaluation.
  - Implement independent Closed/Open/Half-Open circuits scoped to the authorized Telegram account/session, proxy route or storage provider endpoint as appropriate; avoid cross-tenant leakage and global outages caused by a single unhealthy route.
  - Configure bounded failure thresholds, observation windows, cooldowns and atomic half-open probe admission across workers; use PostgreSQL durable state or a proven equivalent with restart-safe recovery and fail-closed behavior on coordination failure.
  - Integrate admission with existing retry/backoff/jitter, FloodWait, authentication quarantine, lease fencing and retry budgets. Open-circuit deferral must not consume a dispatch attempt, block a worker, override a provider deadline or replay unknown-outcome writes/publications. Preserve ACKs and checkpoints; use safe read-only probes and bounded recovery concurrency.
  - Expose sanitized circuit state, reason, next eligible probe time, transitions and metrics in Transfer Manager/admin observability; audit any authorized manual reset without bypassing existing safety gates.
  - Acceptance: isolated PostgreSQL/simulator tests for threshold, cooldown, concurrent probe exclusion, restart recovery, provider/tenant isolation, FloodWait precedence, no unsafe replay or budget consumption, and unaffected healthy transfers; benchmark admission overhead and validate real provider behavior in approved QA before release.

Avoid uncontrolled retry loops.

---

## Phase 6 — Native TUS Resumable Upload

**Priority:** P0.

Implement TUS inside the Laravel Rust application.

Do not introduce a separate tusd service unless native integration proves unsuitable.

Use native Laravel routing, middleware, authentication, validation, and streaming facilities.

### ROXI-06A — TUS protocol

**Task priority:** P0.

**Implementation:** Implemented native Laravel Rust handlers · **Validation:** Locally integration-tested · **Release:** Not ready

**Dependencies:** ROXI-05B durable transfer and spool foundations.
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Stateful session authentication, CSRF, owner-scoped opaque UUIDs and independent ingress fencing.
**Performance:** PATCH body capped at 1 MiB; bounded spool writes and worker window. Large-file throughput/RSS gates remain open.
**Evidence / limitations / commits:** 2026-12-03: native TUS routes implemented and migration 2026_12_03_220000_add_tus_upload_sessions.rs applied to roxi_storage (batch 6). Three HTTP integration tests cover authentication, creation, OPTIONS, HEAD, PATCH, offset conflict, checksum, owner isolation, expiration and termination. Six spool PostgreSQL/filesystem tests cover independent ingress/worker fences. Five TUS protocol unit tests cover base64, metadata, checksum and HTTP-date parsing. Full suite: 59 Rust tests passed; strict all-target Clippy, formatting and diff checks passed. TCP smoke test: OPTIONS /tus returned 200 with the advertised extensions; GET /tus correctly returned 405. See docs/TUS-PROTOCOL.md. No commit. Telegram forwarding, CORS, recovery sweeper and production release gates remain open.

Support required TUS 1.0 operations:

- [x] **ROXI-06A.01** OPTIONS.
- [x] **ROXI-06A.02** POST.
- [x] **ROXI-06A.03** HEAD.
- [x] **ROXI-06A.04** PATCH.
- [x] **ROXI-06A.05** DELETE.

Implement applicable protocol extensions:

- [x] **ROXI-06A.06** Creation.
- [x] **ROXI-06A.07** Expiration.
- [x] **ROXI-06A.08** Termination.
- [x] **ROXI-06A.09** Checksums.

Support only extensions that are fully implemented and tested.

Advertise accurate TUS capabilities.

2026-12-04 protocol hardening: SHA-1/SHA-256 checksum extension, 460 mismatch response, canonical base64/binary metadata, relative Location, empty PATCH, read-only HEAD, complete ingress survives expiry, duplicate header/encoding checks. Five isolated HTTP tests passed. Scheduled incomplete-expiry classifier is registered; cancellation settlement/deployed scheduler remain pending.

### ROXI-06B — Persistent spool

**Task priority:** P0.

**Implementation:** Implemented (single-host local filesystem adapter) · **Validation:** Partially validated · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: migration 2026_12_03_210000_add_spool_reservations applied on roxi_storage; six isolated PostgreSQL/filesystem integration tests cover both the worker and independent TUS ingress fences. Full Rust suite: 59 passed; strict all-target Clippy, formatting and diff checks passed. See docs/TRANSFER-ENGINE.md. Single-host only; Telegram orchestration, orphan sweeper, independent process-kill QA, load testing and production security review remain open. No commit.

Implement:

- [x] **ROXI-06B.01** Private spool storage.
- [x] **ROXI-06B.02** Quota reservation.
- [x] **ROXI-06B.03** Per-user limits.
- [x] **ROXI-06B.04** Global spool limits.
- [x] **ROXI-06B.05** Disk-space checks.
- [x] **ROXI-06B.06** Exclusive writer coordination.
- [x] **ROXI-06B.07** Committed byte offsets.
- [x] **ROXI-06B.08** Partial-write recovery.
- [x] **ROXI-06B.09** Uncommitted-tail recovery.
- [x] **ROXI-06B.10** Durable writes.
- [x] **ROXI-06B.11** Safe cleanup.
- [x] **ROXI-06B.12** Crash-safe retirement.

The confirmed TUS offset must never exceed durably committed bytes.

Define a recovery protocol for consistency between PostgreSQL state and filesystem contents.

### ROXI-06C — Simultaneous browser and Telegram upload

**Task priority:** P0.

**Implementation:** ROXI-06C.01–.02 local candidates complete; bounded overlap, immutable-binding backpressure and opt-in single-host supervisor · **Validation:** 198 distinct selected local backend/socket cases passed in .02; independent HTTP/forwarding overlap verified · **Release:** Not ready (live Grammers/MTProto, deployed supervisor, sustained throughput/RSS and multi-host QA pending)

**Dependencies:** ROXI-06A and ROXI-06B; live execution also requires ROXI-03B–03H and ROXI-04C authorized account/session routing.
**Acceptance:** Telegram forwarding must consume complete committed parts while browser PATCH requests continue; satisfy phase gates and the global definition of done.
**Security:** Separate ingress and worker fencing; no stale writer may advance the durable cursor.
**Performance:** Bounded spool reads/writes and worker window; throughput/RSS baselines remain open.
**Evidence / limitations / commits:** 2026-12-04: durable/pipeline.rs implements bounded worker ticks, selection of complete committed unacknowledged parts, durable digest/attempt claims before RPC, concurrent calls without DB transactions, per-ACK contiguous folding, stable provider file ID scoped to account/DC, fenced handoff, retry eligibility and pause on uncertainty. Ingress continues during retry_waiting; after a provider is bound, the 16 MiB forwarding backlog cap rejects PATCH with 429 and Retry-After without changing the offset. Six new PostgreSQL/filesystem tests with a simulated provider cover dispatch before full ingress, actual ingress commit during an in-flight call, out-of-order concurrent ACKs, retry and ACK skipping, uncertainty, expired TUS and backlog backpressure. `telegram:forward --assume-yes` now supports process-supervisor invocation only for an existing authorized session with exactly one explicit route (`--direct`, `--proxy-file`, or `--assigned-proxy`); default interactive confirmation remains, and `--once` bounds a probe. Local unit tests cover the route guard and default confirmation contract. No automatic application dispatch or real Telegram RPC is claimed; global/account/DC concurrency scheduler, provider part-expiry reconciliation and final publication remain release gates. No commit.

2026-12-05 follow-up: automatic dispatch now has an opt-in Laravel Rust supervisor command using existing durable discovery and runtime. It is not deployed or live-validated; global multi-host/DC scheduling and live release gates remain open.

This is a mandatory primary feature.

The transfer engine must begin uploading available complete parts to Telegram while the browser is still uploading the rest of the file.

Required pipeline:

    Browser
        ↓
    TUS PATCH
        ↓
    Laravel Rust Streaming Handler
        ↓
    Persistent Spool
        ↓
    Committed Byte Ranges
        ↓
    Bounded Tokio Upload Tasks
        ↓
    Grammers
        ↓
    Telegram

Do not wait for the full file to arrive before starting Telegram upload when the transfer mode permits overlapping execution.

Maintain independent progress for:

- [x] **ROXI-06C.01** Browser to RoxiFile.
- [x] **ROXI-06C.02** RoxiFile to Telegram (committed complete parts, binding-time backpressure, independent HTTP/forwarding progress and exact verified publication locally validated; live deployment gates pending).

Apply backpressure when Telegram is slower than ingress.

2026-12-04 update (ROXI-04C): owner-scoped TUS binding and operator-managed per-account PostgreSQL discovery now connect the existing pipeline to the verified Grammers runtime. Four new fake-provider tests passed. Automatic service launch, production supervisor, real account authorization/part RPCs, final publication and live end-to-end gates remain open. See docs/TELEGRAM-PROVIDER.md.

2026-12-04: local_http_tus_to_verified_destination passed through real Laravel HTTP handlers, temporary spool and local TCP simulator. First part ACK precedes final PATCH, duplicate PATCH returns 409, expired fully committed source publishes and download-verifies all 1,048,593 bytes. Staged HTTP request harness, not simultaneous real browser socket traffic.

2026-12-05 — ROXI-06C.02 only. Found a gap in the 16 MiB contiguous-unconfirmed backlog policy: it previously began only after provider_upload_id existed. append_ingress now checks immutable Telegram binding (or an existing generic provider handle) when the proposed ingress exceeds the cap, after locking the same transfer row used by binding and before any physical write or committed offset/digest mutation. No additional binding query below the cap. A bound resource throttles even if its worker has not started; HTTP 429 retains Retry-After 1 and exact Upload-Offset. Unbound resources remain quota/free-space-limited. An internal source explicitly staged before binding may already exceed the cap; no truncation or admission beyond that backlog until ACK progress. Existing width, ownership, claim and publication contracts unchanged. Existing 50 MiB provider-only benchmark stages an unbound local source then binds, preserving its original intent and separating it from concurrent bound TUS testing. New opt-in local_http_socket_ingress_overlaps_forwarding_and_enforces_backlog_from_binding runs actual app HTTP server on loopback with private socket-only PostgreSQL cluster and separate committed pipeline connections. A partial first part is not scheduler-ready; a full part is eligible. Before any provider handle exists, 429 leaves offset, file length and digest ledger unchanged at 16 MiB. First ACK is committed before final PATCH. Test-only one-shot TCP barrier holds the second Save reply; independent HTTP PATCH commits another part and authenticated status reports distinct ingress/confirmed cursors and one active claim while ACK is pending. Final short tail, bounded width four, 34 total sends, exactly one publication, full destination SHA-256 and one catalog object verified. Process 1072656 exit 0: HTTP_OVERLAP_RESULT bytes=17301521 first_ack_before_final_patch=true committed_patch_during_rpc=true initial_backpressure=429 exact_offset=true parts=34 publications=1 sha256_verified=true. Reproduce ./scripts/qa-crash-local.sh --overlap. Final regression process 1074635 exit 0: 16 persistent_spool, 10 tus_http, 31 provider, 43 simulator (including 50 MiB staged benchmark), 96 feature library, one transfer_status = 197 distinct selected passing; plus independent HTTP overlap = 198 distinct passed, zero failed, three ignored (one opt-in Redis case and two library subprocess fixtures). Strict feature Clippy, default Cargo check, Rustfmt, Git diff check and shell syntax passed. No new migration/dependency, existing development DB untouched, no 200 MB tests. Existing frontend renders independent committed progress; no UI change or real browser test claimed here. Real HTTP sockets and committed independent DB connections, simulated provider, not actual Grammers dispatch or launched production supervisor; 16 MiB is conservative policy, stalled worker can intentionally throttle ingress. Live MTProto/DC, deployed supervisor/route readiness, multi-host and sustained throughput/RSS/security gates remain pending. Existing ROXI-05F.18–.21 changes preserved, no branch/worktree/commit/push. See TRANSFER-ENGINE.md and TUS-PROTOCOL.md.

### ROXI-06D — Protected uploads

**Task priority:** P0.

**Implementation:** ROXI-06D.01–.08 local candidates complete (8/8) · **Validation:** 210 distinct selected local backend/crash tests passed in .08; .07 baseline 196 passing · **Release:** Not ready; protected verified local staging and secure spool boundary, no protected forwarding/publication

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-05 — ROXI-06D.01 only. Read legacy RegisterProtectedTusUploadRequest, EncryptedFileFormat, ManageResumableUpload and tusIngress read-only. Add /tus/register in the Rust TUS namespace (legacy /files/tus/register body field names preserved; legacy URL/response aliases and existing client integration not implemented). Default-off ROXIFILE_TUS_PROTECTED_REGISTRATION flag; even when enabled permits registration only. Authenticated, CSRF-protected bounded 128 KiB strict JSON object; reject unknown/duplicate fields, positional arrays (including nested envelope), query parameters, contradictory TUS creation headers, encoded body, noncanonical content length/base64/lowercase SHA-256, malformed name/MIME, invalid ROXIF001 public header/connection/chunk/reserved/length geometry and oversized reservation. Validate 64-byte public header and ciphertext length 64 + plaintext length + 16 * max(1, ceil(plaintext length/1048576)); zero plaintext requires 80 ciphertext bytes. No user decryption key or server AES operation. Optional legacy opaque metadata envelope is structurally validated, with opaque filename and no plaintext MIME when present; Rust does not yet have trusted per-connection encryption-mode/key-domain policy, so request descriptor is not authoritative encryption certification. Atomically reserve complete ciphertext bytes, check owner/directory, bind immutable authorized personal session/account/DC, store exact binary header/digest, name, optional envelope JSONB and MIME on upload row; ordinary TUS metadata remains empty. Migration 090012 adds protected_registration_shape and protected_registration_only constraints. Protected rows cannot acquire ingress/worker lease, advance ingress/ACK cursor, dispatch/publish or leave registration/cancellation states. Cleanup-only lease remains permitted after cancellation so reservation can retire. HTTP PATCH returns 409 and unchanged offset; HEAD returns length/offset without descriptor and status does not echo descriptor. No frontend or live MTProto; existing UI not integrated for registered protected rows. No descriptor update endpoint; no claim of immutability against privileged direct SQL. Registration validates declaration only, not bytes/authenticity. Header matching on every overlapping PATCH, actual size/digest checks, request checksums, resume identity, trusted encrypted connection policy, opaque metadata/read model and secure spool end-to-end gates remain .02–.08 or subsequent encryption tasks. Four new isolated PostgreSQL/HTTP tests cover default disabled, exact descriptor/lease/dispatch barriers/owner isolation/HEAD and status redaction/cancel cleanup, malformed/unknown/duplicate/positional/foreign fields, valid empty plaintext and full ciphertext quota rollback. Initial focused process 1097428 passed four; added cleanup lease exception and retirement assertion; process 1101600 exit 0: 14 tus_http, 14 durable_upload, 16 persistent_spool, 31 provider, one transfer_status, 17 simulator, 96 feature library = 189 distinct passing, zero failed, three ignored (one opt-in Redis and two library subprocess fixtures). Final input-shape hardening and extra assertions process 1108250 exit 0: all 14 tus_http rerun, strict feature Clippy, default/feature check, Rustfmt, git diff check passed. The other regression groups preceded the final JSON-only hardening. Fresh test migration verified, development DB untouched, no dependency change, no real ciphertext upload or live Telegram. Existing .05F/.06C work preserved, no branch/worktree/commit/push. See docs/PROTECTED-UPLOADS.md.

2026-12-05 — ROXI-06D.02 only. Add independent default-off ROXIFILE_TUS_PROTECTED_HEADER_INGRESS flag; HTTP protected PATCH requires both registration and header-ingress flags. Add 090013 forward-only migration replacing 090012 registration-only barrier: allow incomplete queued local ingress up to existing 16 MiB backlog cap, but confirmed_bytes remains zero, no provider upload ID/publication intent/forwarding lease or final ingress completion; terminal cleanup lease still allowed. Separate protected ingress admission, ordinary ingress admission still excludes protected reservations. Under existing stable private spool lock, exact ingress fence and transfer row lock, compare every incoming byte overlapping registered 64-byte ROXIF001 public header before opening/changing data file; mismatch returns 460 and authoritative unchanged offset. Verify all already committed header bytes and minimum committed physical length before reconciling or writing any subsequent PATCH, including nonoverlapping later PATCH. Protected HEAD and empty PATCH check existing committed header under stable lock and row snapshot, fail closed on missing/corrupt bytes; HEAD never truncates an uncommitted tail. Valid subsequent append reconciles tail against durable offset. Partial header and cross-header/payload PATCH accepted, stale offset rejected. Final PATCH returns 409 without writing or completing, even if structurally valid; protected reservations cannot enter the scheduler/worker path even after a complete provider-sized local part. Existing source part digests still recorded for fully ingressed parts but do not establish whole-ciphertext identity. Two new isolated PG/HTTP tests protected_header_split_patches_reject_mismatch_and_preserve_committed_prefix, protected_header_reopen_fails_closed_on_committed_corruption_and_missing_bytes cover initial/split mismatch, no data-file creation on initial mismatch, correct partial/overlapping bytes, read-only HEAD on uncommitted tail, tail reconciliation, stale offset, final gate, corrupted partial/complete header, missing committed bytes, scheduler exclusion, ordinary lease exclusion and cleanup. Existing registration-only tests remain valid with separate header flag off; direct SQL assertion now checks prohibited complete ingress. Focused process 1144803 exit 0: six protected tests passed. Final process 1146690 exit 0: 16 tus_http, 14 durable_upload, 16 persistent_spool, 31 provider, one transfer_status, 19 simulator, 96 feature library = 193 distinct selected passing, zero failed, three ignored (one opt-in Redis and two library subprocess fixtures). Strict feature Clippy, default/feature Cargo check, Rustfmt, git diff check passed. Fresh test migrations exercised; development migration not applied. No dependency or frontend change. Structural synthetic legacy header fixtures, no real AES-GCM ciphertext authentication or protected completion tested. This is intentionally bounded incomplete staging, not a released protected upload or whole-source resume guarantee. HEAD checks only committed header/length, not payload digest beyond header; final expected size/hash, checksum policy, identical-ciphertext resume, trusted encryption-mode policy and protected metadata/spool release gates remain .03–.08/subsequent encryption tasks. No actual concurrent protected HEAD/PATCH across independent connections, live MTProto or production validation. Existing changes preserved; no branch/worktree/commit/push.

2026-12-05 — ROXI-06D.03 only. Centralize public ROXIF001 geometry in support/transfers/protected.rs: checked 64-byte header plus declared plaintext plus 16 bytes per 1 MiB chunk (at least one tag), validate version magic, session, chunk geometry, reserved bytes and previous safe-integer/chunk-count bounds. Both registration and guarded append/reopen use the same function; recheck stored descriptor against immutable owner/session binding and reserved total. 090014 replaces incomplete-only barrier with protected_size_verified_at receipt, atomically coupled by SQL CHECK to ingress_bytes=total_bytes; plain rows cannot carry the receipt. Final PATCH may commit exact local ciphertext size only with the existing two experimental flags enabled; validate prior header/committed length, reconcile uncommitted tail, write and sync file/directory, then verify exact physical length and header before committing final offset, source part digests and size receipt together. Too-long PATCH rejects before data write, incomplete PATCH cannot set receipt. Completed protected HEAD/empty PATCH recheck exact physical length (including rejection of extra bytes), header, geometry and receipt; never truncate a completed source or refresh receipt on observation. Return Roxifile-Protected-Integrity: size-only for successful full local PATCH/HEAD/empty PATCH and retain Upload-Expires. Completed protected staging remains queued, confirmed_bytes=0, no provider handle/publication/forwarding lease. Separate protected ingress lease excludes fully staged rows. Completed but unverified protected resources still expire under existing TTL and can be retired/cancelled, unlike ordinary completed TUS ingress. Existing 16 MiB experimental cap deliberately retained until further protected integrity and storage policy; larger reservations may be created under normal quota but cannot yet finish staging. No keys/decryption or authenticated encryption verification. Three new cases: exact_ciphertext_size_includes_one_tag_even_for_empty_plaintext (geometry boundaries, overflow/foreign session), protected_size_exact_ciphertext_geometry_and_local_completion_never_dispatch (five sizes, short/long registration, overrun rejection, synced-tail recovery, exact receipt and source, scheduler/worker exclusions), protected_size_rejects_reopen_length_drift_and_expires_unverified_staging (atomic receipt SQL constraints, single-PATCH empty-plaintext ciphertext, one-byte physical length drift, inconsistent stored geometry, TTL and retirement). Extended split-header test to complete local size-only staging. Focused process 1157085 exit 0: eight protected HTTP cases plus one geometry unit case, nine passing. Final process 1159126 exit 0: 18 TUS, 14 durable, 16 spool, 31 provider, one transfer_status, 19 simulator, 97 feature library = 196 distinct selected passing, zero failed, three ignored (one opt-in Redis, two library subprocess fixtures). Strict feature Clippy, default/feature Cargo check, Rustfmt and Git diff check passed. Fresh test migrations exercised; 090014 not applied to development. No dependency/frontend change or actual authenticated AES-GCM round trip. Size-only receipt is not a ciphertext identity, hash or authenticity proof; arbitrary payload with correct header and length can stage locally and remains blocked from provider. Full SHA-256, protected checksum/resume/metadata/storage policies, cap strategy for larger protected resources, concurrent independent-connection protected admission and live release validation remain open. No production enablement, branch/worktree/commit/push.

2026-12-05 — ROXI-06D.04 only. Migration 090015 adds protected_verified_sha256, protected_checksum_verified_at and explicit protected_size_only_legacy flag. SQL CHECK couples nonlegacy complete protected ingress to exact expected binary digest and size/checksum receipts; incomplete and ordinary rows cannot carry checksum evidence. Existing size-only complete rows are marked legacy without claiming verified bytes, preserved for cancel/expiry, HEAD and empty PATCH reject them with 409 and require new registration. No migration of old bytes or silent receipt backfill. Under the existing private spool lock, exact ingress fence and DB transaction, final PATCH validates the header/geometry, reconciles uncommitted tail, writes and syncs, then streams the actual exact file (header, payload and tags) through SHA-256 using a fixed 64 KiB buffer in spawn_blocking. Compare the computed binary digest with the registered expected digest, check exact length and EOF, commit actual digest and both receipts together with the final offset and newly completed part digests. Definitive digest mismatch returns 460, truncates/syncs only the uncommitted tail back to the prior offset, leaves committed bytes and existing digests unchanged; if the prior committed prefix differs, retrying only the final request cannot repair it, cancel/register again is required. Storage/DB errors retain existing guarded reconciliation semantics; no false successful receipt. Completed HEAD and empty PATCH require a matching stored receipt and rehash actual file, reject same-length corruption with storage error without rewriting source or refreshing receipt. Successful full local PATCH/HEAD/empty PATCH return Roxifile-Protected-Integrity: sha256-verified and keep expiry. Ordinary TUS unchanged; protected forwarding/publication remains blocked by existing admission and DB constraints, 16 MiB experimental cap and default-off flags unchanged. No decrypt, keys, or AES-GCM authentication claim. Two new isolated PG/HTTP tests protected_checksum_rejects_same_length_wrong_ciphertext_and_commits_only_exact_digest and protected_checksum_requires_atomic_receipt_and_does_not_certify_legacy_staging passed: wrong final byte, same-size corrupted committed prefix, rollback of uncommitted tail and no receipt/digest advance, valid retry after test-only repair, exact actual binary digest, rehash catches post-commit corruption, SQL rejects missing/mismatching receipt, first final PATCH mismatch, synthetic legacy row rejected without promotion and cleanup works. Three existing completion fixtures updated to register correct SHA-256 and expect sha256-verified. Focused process 1177803 exit 0: ten protected HTTP cases passed. Final process 1179677 exit 0: 20 TUS, 14 durable, 16 spool, 31 provider, one transfer_status, 19 simulator, 97 feature library = 198 distinct selected passing, zero failed, three ignored (one opt-in Redis, two library subprocess fixtures). Strict feature Clippy, default/feature Cargo check, Rustfmt and Git diff check passed. Fresh test migration verified, synthetic legacy shape tested but not a populated pre-migration DB upgrade rehearsal; dev migration not applied. No dependency/frontend change. Actual byte hash proves identity against client declaration, not correctness of encryption/key ownership; synthetic opaque payloads only. Whole-file scan bounded by existing cap; complete HEAD rehash overhead, independent-connection contention, full protected resume identity and part-ledger consistency across preexisting corruption, larger file cap policy, trusted encryption-mode policy and live release validation remain open. No production enablement, branch/worktree/commit/push.

2026-12-05 — ROXI-06D.05 only. Reuse existing bounded TUS body checksum verification and strict base64 parser. Read legacy PHP client tusIngress.ts read-only; it sends SHA-256 per PATCH. Protected PATCH now requires exactly one valid Upload-Checksum: sha256 <canonical standard base64 of 32 digest bytes>, including an empty body (SHA-256 of empty bytes). SHA-1 downgrade, omitted, malformed, nontext or combined invalid values return 400; valid-format mismatch returns 460. Existing duplicate critical header rejection remains before lookup. For admitted requests checksum policy/verification now runs after owner-scoped resource lookup, expiry/flag and offset gates, before opening spool or acquiring ingress lease; checksum failures return current observed Upload-Offset and no-store without mutating bytes, offset, part ledger or fence. A foreign resource returns 404 before checksum validation (except general protocol syntax gates). Ordinary TUS still accepts no checksum or valid SHA-1/SHA-256; error precedence now checks resource/offset before optional checksum. HEAD and registration remain unchanged; full-file verification independent and unchanged. One new isolated PostgreSQL/HTTP test protected_request_checksum_is_mandatory_and_rejects_bad_requests_before_spool_or_lease covers omitted/weak/malformed/combined/wrong digest, foreign owner, no file creation or lease fence change, unchanged committed prefix/part ledger, empty PATCH policy and successful final verification. Six existing protected PATCH fixture closures now supply the exact per-request SHA-256, including whole-file mismatch tests whose per-request checksums are valid. Process 1192925 exit 0: all 21 TUS tests passed, one opt-in Redis ignored. Process 1195005 exit 0: 97 feature library and four selected local simulator tests (HTTP TUS, interruption/resume, slow ingress, SIGKILL tail recovery), zero failed, two subprocess fixtures ignored; strict feature Clippy, default Cargo check, Rustfmt and Git diff check passed. Total 122 distinct selected tests, zero failed, three ignored. Previous 198-case .04 baseline not fully rerun for this HTTP-only change. No new migration/dependency/frontend change, existing development migrations untouched. Duplicate separate raw HTTP header lines not newly tested (combined-value rejection covered, existing duplicate guard retained); independent-connection protected contention, legacy browser integration, full identical-ciphertext resume identity, trusted encryption-mode policy and live deployment remain unverified. Per-request SHA-256 is integrity against client-supplied digest, not AES-GCM authentication. Existing experimental cap/flags and no-dispatch barrier unchanged. No production enablement, branch/worktree/commit/push.

2026-12-05 — ROXI-06D.06 only. Migration 090016 adds protected_committed_sha256 and protected_resume_legacy, CHECK couples nonempty protected committed prefix to a 32-byte receipt; complete nonlegacy prefix equals existing verified full digest; ordinary/zero rows cannot carry evidence. Existing verified complete rows inherit the already stored full digest; historical incomplete or size-only rows without evidence are marked legacy, refused for resume, remain cancellable/expirable, no scan/backfill that certifies unknown historical bytes. Protected PATCH (including empty) requires canonical lowercase full ciphertext identity in Roxifile-Ciphertext-SHA256 and SHA-256 of exact prior committed prefix in Roxifile-Committed-SHA256 (empty digest at offset 0). After owner/resource/flag/offset check, validate both declarations against the stored identity before lease/spool; malformed/missing 400, mismatch/legacy 409 with observed offset; ordinary TUS rejects protected identity headers. Existing duplicate guard extended; strict registration rejects resume headers. Authenticated protected HEAD optionally accepts full source identity and, only on matching identity, returns verified prefix SHA-256; HEAD without this header still performs storage verification but does not echo descriptor or prefix. Under existing stable spool lock, transfer row lock and ingress fence, stream and compare actual committed prefix before tail reconciliation/write, including arbitrary partial provider parts; no silent repair of corrupt committed bytes. Hash exact newly fsynced prefix with bounded 64 KiB buffer and atomically persist receipt, offset and part digests; final full-file digest must still match registration, uncommitted mismatched final tail rolled back. HEAD/empty PATCH rehash committed prefix without truncating uncommitted tail; complete rows require exact length/full receipt. Incomplete nonheader corruption now fails storage verification before final PATCH, not just at whole-file check. No bypass of previous expiry, quota, 16 MiB experimental cap, no-worker and default-off gates. New standalone resources/js/lib/protected-tus-resume.ts reuses existing bounded SHA-256 helper and uploadBytes; given original ciphertext Blob and registration receipt (path, length, SHA-256), recompute whole source before any network call, validate server prefix on each HEAD, send local source/prefix digest with each PATCH and existing per-request SHA-256, reject backwards offset, prefix mismatch or missing final verified receipt. Lost response resumes via authoritative HEAD, no blind replay. No new UI, encryption/key persistence or automatic re-encryption. Whole digest declaration alone is not a cryptographic proof that an arbitrary future slice belongs to that digest; a dishonest client can misdeclare source/prefix, but final full SHA-256 remains mandatory, and no protected forwarding is possible. Current bounded staging permits scanning entire prefix per PATCH/HEAD; repeated scans can grow quadratically across a large file, must optimize/benchmark before relaxing cap. Two new isolated PG/HTTP cases protected_resume_checks_both_identities_and_committed_prefix_before_append and protected_resume_legacy_partial_without_evidence_requires_new_registration cover same-header same-length different source, missing/incorrect prefix and source, ownership, no lease advance for mismatched identity, nonheader partial corruption, exact prefix/offset/tail recovery, constraints, legacy refusal and cleanup. Seven prior protected fixture closures adapted to exact source/prefix headers. Five new Node client cases cover wrong source before network, prefix mismatch before PATCH, lost response/HEAD reconciliation with exact request headers, missing final receipt, backwards offset. Process 1208529 exit 0: TypeScript and 33 frontend tests. Process 1209945 exit 0: 23 TUS, 97 feature library, four selected simulator cases, strict Clippy/default Cargo check/fmt/diff passed; three ignored opt-in/subprocess fixtures. Process 1213603 exit 0: actual private Unix-socket PostgreSQL and HTTP server SIGKILL/restart test local_protected_http_restart_resumes_only_identical_ciphertext, partial HTTP request interrupted, previous offset/hash survives, reauth after restart, wrong source/prefix rejected, exact final file/receipt and no provider confirmation. PROTECTED_RESUME_RESULT server_signal=9 recovered_offset=77 wrong_identity_rejected=true wrong_prefix_rejected=true completed_offset=1104 sha256_verified=true. Reproduce ./scripts/qa-crash-local.sh --protected-resume. Process 1217894 exit 0: 14 durable, 16 persistent spool, 31 provider, one transfer_status, touched TS fmt/lint, Rustfmt, git diff and shell syntax passed. Total 187 distinct Rust incl actual socket restart +33 JS=220 distinct selected passing, zero failed, eight new executable tests, three ignored in selected ordinary runs (private restart separately passed). No claim of full suite rerun. Fresh private/test migrations exercised, legacy shape simulated, no populated upgrade rehearsal, no development migration. No dependency change, no actual UI integration or authenticated AES-GCM round trip, no physical power loss or live Telegram. Actual independent protected HTTP restart tested, simultaneous protected write contention, per-part ledger integrity under historical corruption, trusted encryption-mode policy and remaining .07/.08 release gates pending. No commit/push/branch/worktree.

2026-12-05 — ROXI-06D.07 only. Review legacy ManageResumableUpload, RegisterProtectedTusUploadRequest and contentsEncryption.ts read-only: metadata envelope version 1 (canonical base64 salt/IV/ciphertext) and identity-dependent HKDF/AAD require retaining the client-generated opaque identity exactly. No server crypto or key acceptance. Migration 090017 adds nullable telegram_sessions.protected_upload_mode restricted to personal sessions and values contents/contents_and_metadata, immutable via trigger; NULL preserves ordinary sessions and bots. This is a narrow trusted admission policy, not full Phase 14 encryption-mode/vault implementation. Operator can create a new pending personal protected connection via registry::create_protected and feature-gated telegram:session-create --protected-mode contents|contents_and_metadata. Existing sessions cannot change mode; no automatic policy inference or mutation/backfill from historical descriptors. No actual user session created. provider::bind requires ordinary mode; explicit protected binding requires exact selected mode under existing transfer/session locks, atomic reservation rollback on mismatch; plaintext TUS cannot target protected connection, envelope omission/injection or unconfigured protected registration rejected. Existing protected reservations on ordinary/unconfigured sessions fail closed at HEAD/PATCH, ingress lease and locked spool geometry; cancellable/expirable, not promoted. Strict original JSON envelope parser/canonical base64 limits retained; contents-only uses canonical catalog filename validation. DB CHECK validates envelope shape, exact four keys/types, encoded length and restricted ASCII opaque identity without plaintext MIME; additional DB trigger prevents replacement/removal of metadata/identity/MIME or clearing protected marker after registration. No change to encryption algorithm/metadata AAD, no decryption. Protected HEAD/PATCH reject contradictory metadata/destination headers and query parameters; descriptor cannot be overwritten by ingress. Dedicated GET /tus/{id}/protected-metadata with authenticated owner, enabled registration flag, valid public UUID, live queued nonexpired/unterminated reservation and same authorized personal session/account/DC/mode returns only opaque filename identity, decimal connection_id and unchanged encrypted envelope; private no-store, no plaintext/key/content hash/header. Reject foreign, malformed, missing, contents-only, invalid/auth-required/DC-mismatched, expired/cancelled or unconfigured resources. Generic HEAD never emits envelope; /transfers/status emits protected/metadata_protected booleans and generic protected-upload-ID.bin name, no descriptor/fingerprint/client ID, ordinary connection selector excludes protected-only sessions. Existing no-provider/size cap/feature flags unchanged; no catalog indexing or publication for protected rows. Three new isolated PG/HTTP tests protected_metadata_policy_prevents_plaintext_and_envelope_downgrades, protected_metadata_is_opaque_immutable_and_readable_only_by_owner, protected_metadata_legacy_unconfigured_rows_are_not_promoted_or_disclosed cover rollback, no mode mutation, ordinary/bot compatibility, exact envelope owner read/redaction, foreign/guest denial, no metadata injection, immutable descriptor and lifecycle gates, full staged read/cleanup and synthetic legacy rejection. Existing protected fixtures now explicitly create trusted modes; private protected restart fixture uses contents mode. Focused process 1239900 exit 0: three new tests passed. Final process 1241266 exit 0: 26 TUS, 14 durable, 16 spool, 31 provider, one transfer_status, six telegram_sessions, 97 feature library, four selected simulator, one private HTTP SIGKILL/restart = 196 distinct selected backend/crash cases passed, zero failed, three ignored in ordinary selected groups. Restart PROTECTED_RESUME_RESULT server_signal=9 recovered_offset=77 wrong_identity_rejected=true wrong_prefix_rejected=true completed_offset=1104 sha256_verified=true. Strict feature Clippy, default/feature Cargo checks, Rustfmt and Git Diff Check passed. New migration verified on fresh private/test databases, no populated upgrade rehearsal, no dev migration. No frontend or dependency change; .06 frontend tests not rerun. Envelope validation is structural, not proof of encryption authenticity, correct key/AAD, randomness or absence of deliberately encoded plaintext; user/client responsibility remains. Only new operator-created protected connections supported; existing account migration, per-connection key domain/vault, authorized client-side decryption, metadata search/catalog/share UI, expiry/cleanup metadata retention policy, concurrent protected contention, large file cap/performance and live validation remain pending. Metadata remains stored as opaque descriptor on retained transfer history even when resource is no longer readable via endpoint; no physical secure-erasure claim. No new commit, push, branch or worktree; .08 remains independent.

2026-12-05 — ROXI-06D.08 only. Prior .05F/.06C/.06D.01–.07 changes committed and pushed on main at a95f3f8660c95b0d4b9eaeb0f41555e8a96ff9c0; verified local and remote refs and clean baseline before .08. Harden the existing shared private Spool rather than introducing a second ciphertext directory. Walk absolute root paths component-by-component using descriptor-relative O_DIRECTORY/O_NOFOLLOW/CLOEXEC; relative configuration resolves against the current directory; reject parent traversal, symbolic directory components, untrusted ancestor ownership or group/other writable ancestor (root-owned sticky ancestor such as /tmp is allowed). Dedicated spool root must be service-owned exact 0700, file/lock service-owned exact 0600 with no special bits, regular file and link count one. Check existing entry type/ownership/permissions/links with no-follow stat before opening; reject symlink, hardlink, FIFO, directory and other special files. Exclusive creation with concurrent-create fallback that repeats validation, no user-controlled path components, descriptor and directory-entry dev/inode comparison. Reopen configured root and compare its dev/inode with retained descriptor before reservation and transfer guard; protected append and HEAD repeat root/data/lock checks at the observed fsynced/hash boundary before checkpoint/response. Existing durable root identity, owner/fence, lock and SHA-256 prefix/whole-file gates retained. Cleanup under exact lease/row/stable lock validates the private entry, keeps its descriptor during unlink, requires zero link count and confirmed name absence, syncs directory, rechecks root/lock before cleaned receipt; unsafe path defers without releasing quota or following/removing an external target. Existing absence reconciliation and cancellation/expiry unchanged; stable lock inode retained, no recursive deletion or secure physical erase. No forwarding or publication, experimental flags/cap unchanged, no schema/dependency/frontend change. Three new isolated tests spool_root_rejects_linked_or_untrusted_ancestors_and_detects_replacement, protected_spool_rejects_unsafe_entries_and_never_touches_external_bytes and protected_spool_retirement_defers_unsafe_file_and_releases_quota_only_after_unlink cover linked/writable ancestor, parent traversal, root permission and inode replacement, unsafe lock/data entries (symlink/hardlink/directory/FIFO/0644), unchanged external sentinel/committed offset, invalid retained mode/link count, correct staged completion, cancellation deferral and retained quota, restored private file, successful unlink and stable lock inode, idempotent retirement. Focused process 1254983 exit 0: three new tests passed. Final process 1260106 exit 0: 28 TUS, 14 durable, 17 persistent spool, 31 provider, one transfer_status, six telegram_sessions, 97 feature library, 15 selected simulator (incl cache/repair/retirement/disk/recovery), one private HTTP restart = 210 distinct selected backend/crash cases, zero failed, three ignored in ordinary selected groups. Restart PROTECTED_RESUME_RESULT server_signal=9 recovered_offset=77 wrong_identity_rejected=true wrong_prefix_rejected=true completed_offset=1104 sha256_verified=true. Strict feature Clippy, default/feature Cargo checks, Rustfmt and Git Diff Check passed. Initial local edit formatting failure was corrected against verified clean committed baseline; no unrelated changes lost. Test-only private roots, no development migration, no actual live Telegram or protected UI. Deployment requires dedicated trusted local filesystem, service UID isolation and non-symlink ancestor path; existing symlink/group-writable deployments must explicitly reconfigure (no automatic chmod or migration of files). Checks are not a security boundary against root/compromised service UID or hostile same-UID rename races, do not persist data/lock inode identities across all operations, and cannot undo already leaked bytes or guarantee SSD/backup erasure. No physical power loss or production contention benchmark; 16 MiB experimental cap and repeated scan overhead remain. All eight .06D tasks now locally implemented, not release-ready; Phase 14 crypto/key/UI gates and live provider release still pending. No new .08 commit/push; no branch/worktree. Next independent task ROXI-06E.01 browser disconnect.

Preserve the original encrypted upload contract.

Support:

- [x] **ROXI-06D.01** Exact ciphertext registration (legacy-shaped strict JSON, owner-scoped immutable binding, full ciphertext reservation and expected digest persisted; registration-only local candidate, no protected ingress or publication).
- [x] **ROXI-06D.02** Existing encrypted headers (exact overlapping PATCH header comparison, guarded committed-prefix check at HEAD/reopen, unchanged offset on mismatch; incomplete local staging only, full integrity gates pending).
- [x] **ROXI-06D.03** Expected ciphertext size (shared checked ROXIF001 geometry, exact fsynced physical length and atomic size-only receipt, fail-closed reopen and expiration; no whole-file verification or dispatch).
- [x] **ROXI-06D.04** Whole-file ciphertext checksum (bounded streaming SHA-256 of exact guarded file, atomic digest receipt with final ingress, rollback of uncommitted mismatched tail, fail-closed complete reopen; no protected dispatch).
- [x] **ROXI-06D.05** Per-request checksums (mandatory canonical SHA-256 on protected PATCH including empty bodies, reject before lease/spool; ordinary TUS remains optional SHA-1/SHA-256).
- [x] **ROXI-06D.06** Resume with identical ciphertext (durable full committed-prefix digest, mandatory source/prefix identity on PATCH, exact guarded reopen, client verifies original ciphertext and reconciles HEAD, real private HTTP restart passed; no protected dispatch).
- [x] **ROXI-06D.07** Opaque protected metadata (immutable server-selected protected admission mode, exact opaque envelope shape and identity, owner-scoped no-store read, metadata and downgrade guards; no server decryption or dispatch).
- [x] **ROXI-06D.08** Secure spool storage (descriptor-relative no-follow path traversal, trusted ancestors, private regular single-link files, root/data/lock inode checks, safe deferred retirement; three new local tests and restart regression passed).

Do not persist plaintext user encryption keys.

Do not decrypt end-to-end encrypted uploads on the server.

### ROXI-06E — TUS recovery

**Task priority:** P0.

**Implementation:** HTTP recovery candidates and bounded incomplete-expiry task · **Validation:** Isolated HTTP and TCP simulator integration passed · **Release:** Not ready

**Dependencies:** ROXI-05A–05F (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-06 — ROXI-06E.01 local transport candidate: new opt-in real HTTP socket test via scripts/qa-crash-local.sh --disconnect against disposable PostgreSQL and a private spool. Commit 524288 bytes, truncate the next PATCH in both Content-Length and chunked framing, observe socket termination without server restart, verify HEAD and DB offset, unchanged ingress fence, exact physical prefix and existing part digest, then resend remaining bytes and verify all three part digests and complete source bytes. Process 53139: one passed, zero failed; process 54766: 28 TUS regression tests passed, zero failed, one opt-in Redis case ignored. Total 29 distinct passing tests. Rustfmt and git diff --check passed; strict Clippy for telegram_simulator exited 101 on three existing warnings (collapsible_if in tests/support/redis_app.rs and two needless_borrows_for_generic_args in unrelated simulator cases). No new-test lint diagnostic was reported; unrelated warnings left unchanged. No production code, migration, dependency or frontend change; no live Telegram, actual browser UI, proxy or deployment validation. Existing implementation passed without a production fix. Real browser interruption/restart UX and release gates remain pending.


2026-12-06 — ROXI-06E.02: Existing server-backed resume path validated without broadening browser storage. English/Persian UI explains that registered uploads can be rediscovered after browser exit and that unregistered items are session-only. Extended built-asset headless Chromium fixture to preserve the original reload scenario, terminate the browser process, relaunch with the same profile/new page, assert a different PID and absent sessionStorage receipt, rediscover the registered transfer, reject wrong same-size source before HEAD, resume correct source from 1048576 bytes, exhaust transient retries and retry manually. Exactly one creation and committed PATCH offsets [0,1048576]; final size 1048579. Browser regression process 62610 printed PASS; 33 frontend unit tests and TypeScript passed (60690); final frontend build passed (61395), targeted lint/format and diff check passed (63139). Browser test uses a synthetic loopback TUS contract, not actual Rust backend or Telegram; real transport evidence is separately recorded in .01. No automatic file access, persistence of unregistered files, or protected forwarding claimed. No migration or dependency changes.

2026-12-06 — ROXI-06E.03: TUS upload loop now suspends while browser reports offline, waits for an online event with abortable listener cleanup, reconciles HEAD before sending further bytes, and does not spend the online retry budget on offline transport failures. Explicit HTTP errors retain bounded backoff/Retry-After; backwards offsets within an active invocation fail closed. Localized waiting-for-network UI. No automatic replay of ambiguous creation POST. Three new unit tests cover lost committed response and reconnect, offline cancellation and timeout followed by backwards HEAD; 36 frontend tests and typecheck passed (69361). Extended real Chromium fixture with CDP offline/online emulation after first committed MiB, no HEAD or duplicate committed PATCH while waiting, automatic HEAD after reconnect and exactly one creation; full browser suite passed (70243, exit 0). Production frontend build passed; targeted lint/format and diff check passed (71430). Existing PostgreSQL/TCP provider simulator network interruption test passed (72228): persisted ACK and generation recovery. Browser fixture uses synthetic loopback backend; network availability hint is not an end-to-end reachability guarantee, online-but-unreachable server retains bounded retries, closed browser still requires reselection, no live Telegram or production network validation. No migration or dependency changes.

2026-12-06 — ROXI-06E.04: Added isolated HTTP regression with 524288 committed bytes and a subsequent 1048576-byte PATCH spanning two provider parts. Test-only conflicting digest at the second new part forces transaction failure after the first new digest insert. Assert HTTP 500 and authoritative prior offset, released ingress lease, unchanged prior digest, rollback of first new digest, unchanged confirmed bytes and exact uncommitted physical tail. HEAD is read-only and stale PATCH returns 409. Remove injected conflict, retry from prior offset using different uncommitted bytes, verify exact final spool and all three digest/range receipts. Existing production recovery implementation passed without modification. Focused test 76285 passed; regression 76756 exit 0: 29 TUS HTTP + 17 persistent spool + 1 feature-enabled disk fault injection = 47 distinct passed, zero failed, one opt-in Redis ignored; partial write, file sync and directory sync failures covered by existing test-only injection. Rustfmt and git diff check passed. No actual disk exhaustion, host power loss, real Telegram or production deployment validation; conflict removal is test-only, not an automatic production repair of corrupt ledger rows. No migration or dependency changes.

2026-12-06 — ROXI-06E.08: Added opt-in scripts/qa-crash-local.sh --application-restart test using actual HTTP subprocesses, disposable PostgreSQL and persistent private spool, and local TCP provider simulator. Commit and acknowledge 524288 bytes, interrupt the next incomplete PATCH with SIGKILL, start a different HTTP PID, reauthenticate, verify HEAD and status retain ingress/confirmed offsets and exact spool prefix, reject stale offset, resume remaining bytes, preserve generation/provider upload ID and publish exactly once with verified SHA-256. Process 80271 exit 0: new test passed, 3 total provider sends for 3 parts. Process 81792 exit 0: existing worker SIGKILL + immediate disposable PostgreSQL restart and expired-lease recovery, zero-offset HTTP process crash, publication receipt crash/reconciliation, and protected identical-ciphertext restart all passed. Five distinct crash scenarios passed, zero failed; rustfmt and git diff check passed. Worker test advances expiry using test-only SQL; HTTP restart uses fresh authentication and manually driven simulator pipeline, not live automatic production worker startup. Protected upload remains local staging only. No production service restart, migration or dependency changes, no live Telegram or host power-loss validation.

2026-12-06 — ROXI-06E.09: Added opt-in scripts/qa-crash-local.sh --database-outage using a private Unix-socket-only PostgreSQL cluster, actual HTTP subprocess, and TCP provider simulator. Commit and acknowledge 524288 bytes, stop the verified disposable cluster with pg_ctl -m immediate, issue authenticated HEAD and PATCH while down, require retryable server failures without invented offsets, unchanged spool prefix and no extra provider sends. Restart the same cluster with explicit private socket/no TCP listener settings; recover existing connections, assert changed postmaster start time and same live HTTP PID/session, identical checkpoint/digest and generation/provider ID, reject stale offset, resume, verify final SHA-256 and one publication/one storage object. Process 93853 exit 0: observed HEAD=500/PATCH=500 at framework authentication user lookup (before TUS handler); handler-level injected pool timeout returns 503 as existing HTTP test verifies. Both 500 and 503 are already bounded retryable client errors. Process 95451 exit 0: 29 TUS HTTP + 36 frontend tests passed, zero failed, one opt-in Redis ignored; rustfmt, diff and shell syntax checks passed. Total 66 distinct tests passed including new real outage case. Existing production recovery implementation required no change. No live service stopped, no live Telegram, no production failover, no actual DB crash exactly during ingress commit (transaction rollback covered separately in .04); retry budget remains bounded. Initial test compile/restart fixture errors corrected before passing run.

2026-12-06 — ROXI-06E.10: Existing ENOSPC/EDQUOT classification and durable spool rollback/reconciliation verified. New test imposes an impossible free-space floor on a private spool after four committed bytes, asserts DiskSpace and unchanged offset, bytes and digest, releases ingress lease, reopens with normal test capacity and commits remaining bytes with correct digest. Frontend distinguishes manual 507 recovery from bounded automatic transient retries; preserves registered source/URL and allows explicit retry via HEAD, with localized free-capacity guidance. No automatic 507 retries or creation POST replay. 37 frontend unit tests passed (98698), 8 disk-related library tests and 29 TUS HTTP tests passed (100227 exit 0; one opt-in Redis ignored); TypeScript and production build succeeded before browser run. Initial browser run passed 507 recovery but timed out in later notification test due to missing consent after restart; fixture now explicitly grants consent if necessary. Full Chromium synthetic-server regression passed (102522), including one 507 without automatic repeat, successful manual retry at prior offset and one creation. Total 75 selected passing including browser suite, zero failures on final runs. Targeted lint/format, rustfmt and diff checks passed (103031). Actual isolated full-filesystem test blocked by Remote Desktop Commander mount restriction; no host disk filled, no bypass attempted. ENOSPC is injected, capacity guard reads actual filesystem stats but floor is test-controlled; real full filesystem and live deployment remain release gates. No migrations or dependency changes.

2026-12-06 — ROXI-06E.12: Added opt-in scripts/qa-crash-local.sh --cancelled-upload with real HTTP process, disposable PostgreSQL and local TCP simulator. Commit one 524288-byte part, acquire ingress lease, hold admitted provider ACK at TCP boundary and open next PATCH with partial body. DELETE returns 204, advances both fences and clears lease owners; completing already-open PATCH returns 410, fresh HEAD/PATCH return 410 and repeated DELETE returns 204. Stale ingress append and new ingress lease rejected. Pending provider claim prevents settlement/cleanup/quota reuse; releasing ACK records only admitted part (one send, no publication). Stable local file lock independently defers cleanup and quota reuse. After lock release retirement settles and unlinks private data, records cleaned state, permits full 64 MiB reservation, and remains idempotent. Recovery classifiers do not resurrect cancelled upload; no storage object created. New real socket test 107585 exit 0; regression 108568 exit 0: 5 cancellation simulator + 17 persistent spool + 29 TUS HTTP tests passed, zero failed, one opt-in Redis ignored; rustfmt, shell syntax and diff checks passed. Total 52 distinct passed. Existing production cancellation protocol required no changes. Unknown remote ACK remains deliberately retained for review; no claim that cancellation retracts already admitted RPCs. No real Telegram or deployed supervisor/browser cancellation integration tested. All 13 ROXI-06E checklist items now have local validation evidence; release remains not ready pending recorded cross-phase and production gates, including actual isolated filesystem exhaustion.

Test:

- [x] **ROXI-06E.01** Browser disconnect (local real HTTP transport candidate; truncated Content-Length and chunked requests preserve committed state and resume; actual browser UX validation pending).
- [x] **ROXI-06E.02** Browser restart (local real Chromium with synthetic TUS server; registered upload rediscovered without sessionStorage, exact source and authoritative HEAD required, no duplicate POST).
- [x] **ROXI-06E.03** Network interruption (browser offline wait, HEAD reconciliation on reconnect, bounded online retry and timeout handling; Chromium and local TCP provider simulator validated).
- [x] **ROXI-06E.04** Partial PATCH failure (isolated PostgreSQL/HTTP multi-part checkpoint rollback, read-only HEAD, stale-offset rejection, tail reconciliation and disk fault injection validated).
- [x] **ROXI-06E.05** Duplicate PATCH (committed offset and duplicate rejection via HTTP harness).
- [x] **ROXI-06E.06** Concurrent PATCH (isolated PostgreSQL/HTTP test races two same-offset requests; one body commits, one gets 409, private spool contains one complete winning body, and subsequent HEAD reports offset 4).
- [x] **ROXI-06E.07** Offset conflict (409 and authoritative HEAD offset via HTTP harness).
- [x] **ROXI-06E.08** Application restart (real HTTP process SIGKILL with nonzero committed ingress/provider ACK, worker and publication crash recovery, protected ingress restart validated locally).
- [x] **ROXI-06E.09** Database outage (real private PostgreSQL immediate stop/start, same HTTP process and authenticated session, durable offset/digest/provider ACK recovery verified locally).
- [x] **ROXI-06E.10** Disk exhaustion (local capacity-floor rejection, injected ENOSPC/IO faults, 507 mapping and explicit browser retry recovery verified; physically full isolated filesystem validation pending).
- [x] **ROXI-06E.11** Expired upload (incomplete expiry classifier/idempotence and completed ingress protection tested; deployment/physical cleanup gates remain open).
- [x] **ROXI-06E.12** Cancelled upload (real HTTP DELETE during incomplete PATCH and admitted TCP provider RPC, both fences, deferred cleanup and quota release after physical removal validated locally).
- [x] **ROXI-06E.13** Corrupted spool (new verified TUS resources persist fixed provider-part SHA-256 digests atomically with committed ingress offsets; corruption is paused before any provider RPC; tests cover arbitrary PATCH boundaries, a final short part, checkpoint failure/reconcile, and legacy in-flight resume. Existing legacy rows remain unverified and retain their previous resume behavior; this adds no retroactive integrity guarantee. Isolated PostgreSQL/HTTP and simulator tests passed; no live provider RPC.)

---

## Phase 7 — Parallel and Adaptive Telegram Transfers

**Priority:** P0.

2026-12-04: isolated HTTP test harness and simulator regression passed duplicate PATCH, a same-offset concurrent PATCH race (one committed body, one conflict, offset 4 on the subsequent HEAD), authoritative HEAD offset, bounded/idempotent incomplete expiration, complete-ingress expiry protection, and logical cancellation settlement. The request harness runs the two request futures concurrently; raw browser/socket contention, application restart and host failure remain open.

### ROXI-07A — Low-level multipart upload

**Task priority:** P0.

**Implementation:** All six local checklist candidates implemented · **Validation:** Local evidence only · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: optional Grammers raw multipart adapter, stable scoped file ID, part index, SHA256 claims and fenced durable ACKs implemented as a candidate. Official Telegram upload API specifies part geometry and dynamic account part limits; 4,000 cap is only an initial local ceiling. Live provider replay, TTL/part expiry, finalization and account-specific limits remain open.

2026-12-06 — ROXI-07A.01: Validates canonical nonzero signed 64-bit Telegram file ID against immutable session/account/DC binding, checks current pointer against generation receipt before dispatch and generation restart. New partial unique index reserves Telegram numeric IDs across transfers and historical generations; migration fails rather than rewrite collisions. Test 119739 passed duplicate/corrupt-pointer/scope rejection and exact wire ID continuation; 120567 passed 14 durable upload + generation replacement, flood retry, temporary retry and real HTTP restart (19 distinct total including new test). Migration validated in test databases only, development migration deferred; live MTProto and provider limits/TTL remain open. No commit yet.

2026-12-06 — ROXI-07A.02: Rechecked https://core.telegram.org/api/files and SaveFilePart/SaveBigFilePart method contracts: zero-based sequence, KiB divisibility, 512 KiB maximum, short final part, large-file method above 10 MiB. Account-specific max parts are still pending; local ceiling unchanged. Added migration 2026_12_06_000002_immutable_upload_part_geometry.rs to reject changes to total_bytes, part_size and part_count after insertion; window width remains mutable. Shared PartPlan validation before bound Telegram claim admission and again in Grammers. Simulator records actual TCP save IDs, indices, count, byte length and small/big flag; checks exact wire tuples and PostgreSQL ranges/attempts/ACKs at widths 1/2/4/8 (4 MiB each), 11 MiB+17 bytes (23 parts), flood retry at width 4 then 1 (only index 0 retried), and generation replacement (new file ID, unchanged numbering, final 17 bytes). PID 125483 exit 0: 15 durable tests + 7 simulator tests + 1 Grammers geometry test = 23 passing, zero failed. Development migrations remain unapplied; live provider, production benchmarks and dynamic account limits pending. No commit/push.

2026-12-06 — ROXI-07A.03: Verified TUS claim admission independently matches original ingress range and SHA-256, including when a caller bypasses read_part. Claim conflict/corruption during atomic batch admission rolls back unsent claims and pauses for review. Before publication, compare every acknowledged range and digest with original ingress ledger, then re-read spool; matching altered ACK digest and altered bytes no longer suffice. Added three simulator tests: wrong/missing ingress evidence across generations, corrupt later part prevents all four batch claims/RPCs, and matching corrupted spool/ACK digest blocks publication before intent. PID 130969 exit 0: 3 new simulator + 15 durable + 17 spool + 29 HTTP tests passed; one opt-in Redis ignored. PID 133588 exit 0: four existing corruption, legacy, flood retry and generation replacement tests passed. 68 distinct tests passed, zero failed; formatting and diff checks passed. Legacy uploads without original source ledger remain explicitly legacy; no retroactive integrity guarantee. SHA-256 is local ingress/claim evidence and whole-destination verification, not a Telegram-provided per-part checksum receipt. Live MTProto and production performance impact of extra ledger lookup remain pending. No new migration for this step; previous two development migrations still unapplied. No commit/push.

2026-12-06 — ROXI-07A.04: Fold the entire previously admitted contiguous ACK prefix independently of a reduced current window, bounded by the maximum legal window of 1024. Before ready_to_publish require current-generation ACK ledger cardinality and exact part ranges, not just confirmed_bytes=total_bytes. New durable tests verify out-of-order ACKs 3/2/1/0 after window shrink 4 to 1, idempotent ACK timestamp and rejection of missing ACK despite complete cursor. New opt-in --ack-outage test stops only a verified disposable private PostgreSQL cluster after part 1 admission and before simulator ACK, keeps database offline until checkpoint confirmation fails, restarts cluster, preserves part 0 committed ACK and unknown part 1 claim, expires test lease, classifies PartReview, blocks replay/publication and retains exact spool bytes. PID 141262: 17 durable tests passed; PID 142435: real outage passed (2 simulator ACKs, 1 durable ACK, zero replay/publication); PID 143604 exit 0: 6 database-failure + 5 cancellation + 1 flood-retry + 17 spool + 1 simulated lost-write-confirmation + 3 actual local crash tests passed. Total 51 distinct tests, zero failures; rustfmt, shell syntax and diff checks passed. Unknown ACK cannot be automatically reconciled without trustworthy provider evidence; real loss of TCP COMMIT response remains modeled rather than injected, live MTProto and production checks pending. No new migration or commit; prior two development migrations unapplied.

2026-12-06 — ROXI-07A.05: Removed the generic reset bypass for Telegram-bound transfers. Internal generation rotation now requires the drained batch's explicit missing-part claims; under the transfer row lock it verifies generation 1, complete ingress, ready authorized session/scope, and exact match of every unresolved current-generation ledger row to the failed claim's transfer/generation/index/fence/attempt/digest. Records missing-part evidence and rotates in one transaction; the previous handle, ACKs and digests remain historical, confirmed bytes reset only for the new generation, source and retry budget retained. Unrelated pending claims, mixed ambiguous outcomes, incomplete ingress, second-generation expiry, and publication intent prohibit rotation. Tests also reject direct unproven reset and generation 3; a forced generation-2 insert failure rolls back evidence and preserves unresolved claim for PartReview. PID 167518: 17 durable tests passed; PID 168643: 7 selected tests passed (included in final broader run); PID 170038 exit 0: 12 generation-filtered tests, 6 database-failure tests and 1 publication-expiry test passed; six multipart-expiry and one proxy reruns overlap. 36 distinct tests passed, zero failed; formatting and diff checks passed. Generic non-Telegram reset remains available. Remote TTL/error behavior validated against simulator, not actual Telegram; unknown claims require review, and live MTProto remains a release gate. No new migration or commit; prior two development migrations unapplied.

2026-12-06 — ROXI-07A.06: Revalidate exact current-generation ACK cardinality/ranges and verified ingress digest equality under the transfer lock before publication intent, validate canonical nonzero signed Telegram random ID and authorized session readiness. Definitive corrupt source/checkpoint before intent now pauses instead of returning to the publication scheduler; disk failure classification retained. New provider test changes ACK digest after source scan, rejects intent and invalid random IDs; new simulator test rejects files INSERT after storage object insertion, verifies both catalog rows and completed state roll back, keeps original intent/receipt/spool, and reconciles the same remote message to exactly one object/file with one publication call. PID 173732: six focused provider tests and two simulator tests passed. Full provider run 175842 initially failed one obsolete assertion expecting corrupt source to remain ready_to_publish; updated that test to require paused and no eligible publication. PID 176735 exit 0: 32 provider, 17 durable, 13 publication, 8 verification, 3 individually selected catalog/corruption/expiry, and 3 real local crash tests passed. Including the new second catalog INSERT failure case from 173732, 77 distinct tests passed, zero final failures; Redis opt-in skipped; subprocess fixture and crash test exercised through the dedicated script. Rustfmt and diff checks passed. Actual SIGKILL before publication receipt reconciliation recovered one publication and verified SHA-256. All six ROXI-07A local checklist candidates now validated; live Telegram TTL/replay/finalization, dynamic account limits, production benchmarking and development migration application remain release gates. No new migration or commit in this step.

Investigate and implement safe low-level Telegram multipart operations through Grammers.

Preserve:

- [x] **ROXI-07A.01** Stable file identifiers (canonical scoped i64 handle, unique Telegram ID across generation receipts, checkpoint validation before dispatch, local retry/restart tests passed).
- [x] **ROXI-07A.02** Stable part numbering (immutable persisted geometry; zero-based PartPlan shared by ingress, ledger and pre-admission/Grammers validation; exact TCP request numbering at widths 1/2/4/8, retry and generation replacement verified locally).
- [x] **ROXI-07A.03** Per-part checksums (verified ingress SHA-256/range required at claim admission and publication; corrupt batch rejected before RPC, retry and cross-generation evidence validated locally).
- [x] **ROXI-07A.04** Durable acknowledgements (contiguous prefix folding across window shrink, complete ACK ledger gate, real private PostgreSQL outage during provider ACK and crash recovery validated locally).
- [x] **ROXI-07A.05** Transfer generations (Telegram rotation requires exact drained missing-part claims, complete ingress, generation 1 and no publication intent; atomic evidence/rotation, bounded replacement and historical ledger retention verified locally).
- [x] **ROXI-07A.06** Explicit finalization (fenced intent rechecks exact ACK and source ledger; corrupt prepublication checkpoints pause; atomic catalog completion, reconciliation and real worker crash validated locally).

Use Telegram's supported part sizes and file limits.

Verify these against the current Telegram API instead of relying on outdated constants.

### ROXI-07B — Parallel part upload

**Task priority:** P0.

**Implementation:** All five local concurrency checklist candidates implemented · **Validation:** Local TCP matrix, layered capacity and cross-process recovery validated · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: Loopback simulator exercises real durable ingress/spool/ledger, parallel RPC and publication verification. Observed peak active saves exactly 1/2/4/8 in controlled serial tests. Per-transfer window and account worker cap remain enforced; global and per-DC scheduling pending. See docs/TELEGRAM-SIMULATOR.md. No commit.

2026-12-06 — ROXI-07B.01: Added ROXIFILE_UPLOAD_GLOBAL_PARALLEL_PARTS (default 16, valid 1..128) to TusProtocol and .env.example. Across the existing single-host database-bound private spool, nonblocking stable flock slots are acquired before transfer lease, provider ID, buffer allocation and claim admission. Partial admission shrinks the batch; zero slots reports WaitingForCapacity without claims, lease, retry-budget consumption or RPC. Shared policy lock prevents cap changes during active batches; mismatched worker settings wait until drained, then the policy is updated exclusively. Deploy one consistent setting across workers and do not unlink/replace stable policy or slot files. Guards remain held through checkpoint/drain; process exit releases local permits without clearing durable claims or proving the remote request stopped. No DB transaction/connection held for capacity, no Redis dependency, no new migration. Audit recognizes stable control filenames. At 512 KiB per Telegram part, default 16 permits bound raw upload payload buffers to 8 MiB, excluding protocol copies, DB, runtime and other memory. Scope is multipart upload buffers and locally outstanding SaveFilePart/SaveBigFilePart operations, not download/publication/auth RPCs or a distributed multi-host semaphore; strict remote concurrency after process death or uncertain network result is not claimed. No FIFO guarantee; account/connection/DC scheduling remains separate. PID 198266: 17 persistent spool tests passed. PID 201378: policy resize, stable inode, invalid cap, unsafe symlink and wrong-root regression passed. First cross-process test 200258 failed an assertion counting simulator saves before the held request completed; corrected to inspect active request and await its processing. PID 202620: private PostgreSQL + three accounts + two OS processes, cap 2, one partially admitted part, third transfer zero claims, SIGKILL releases local permit, unresolved claim quarantined, two remaining files publish once and verify; passed. PID 204120 exit 0: 4 widths + big tail + 5 cancellation + 6 database failure + 32 provider + real ACK outage passed, rustfmt, shell syntax and diff checks passed. Total 68 distinct tests, zero final failures. Production/live Telegram, mixed deployment versions, RSS/throughput benchmark and multi-host design not validated. Actual development .env untouched; prior two migrations remain unapplied on development DB. No commit/push.

2026-12-06 — ROXI-07B.02: Added ROXIFILE_UPLOAD_ACCOUNT_PARALLEL_PARTS (default 8, valid 1..128) to TusProtocol and .env.example. Reuses stable nonblocking spool locks with per-account slot names keyed by the verified immutable Telegram account ID, not user/session/DC or browser input. Account permits are acquired before global permits; zero capacity waits without claim/lease/retry/RPC, partial global admission releases surplus account permits. Shared account-policy lock fences config changes until all account batches drain. Rechecks immutable binding after lease acquisition; generic unbound providers keep global limit only. Existing FloodWait, account scheduler quarantine and adaptive underfilled-batch behavior preserved. No new DB migration, Redis dependency or actual .env change. Initial compile caught temporary config borrow (E0716), corrected with owned config clone. PID 217765 preliminary cross-process scenario passed; refined fixture to test normal scheduler safety after unknown claim instead of directly forwarding a second transfer on a quarantined account. PID 219622 exit 0: two real local cross-process SIGKILL capacity tests, two slot/policy tests, 17 persistent spool, four width tests, ten flood tests, 32 provider tests = 67 distinct passing, zero final failures; Redis opt-in skipped. Account test cap 1/global cap 2 proves second transfer on same verified account waits with zero claims/lease/retry/provider ID while another account progresses, FloodWait isolation, actual kernel permit release after SIGKILL, unresolved claim quarantine still blocks account scheduler, other account completes once and verifies. Policy test proves identity isolation, partial permit release, safe resize and stable control-file audit. Rustfmt, shell syntax and diff checks passed. Single-host multipart scope only; no strict FIFO/account fairness or multi-host/remote outstanding RPC guarantee, live MTProto and production benchmarks remain pending. Existing session worker exclusivity is not relaxed; storage connection/DC caps remain separate. Prior development migrations unapplied; no commit/push.

2026-12-06 — ROXI-07B.03: Added ROXIFILE_UPLOAD_CONNECTION_PARALLEL_PARTS (default 8, valid 1..128) to TusProtocol and .env.example. The current storage connection identity is the authorized persisted telegram_sessions.id from the immutable upload binding, not a TCP connection, proxy route or runtime ID. Reuses stable nonblocking per-session slot files and shared connection-policy lock; acquires connection before account before global, truncates surplus reservations, and retains guards through batch checkpoint/drain. Saturation returns WaitingForCapacity without claiming parts or consuming retry budget; existing session ownership, binding recheck, FloodWait and uncertain-account quarantine preserved. Generic non-Telegram path unchanged. Audit recognizes canonical control filenames; configuration changes require drained batches. PID 226352: private PostgreSQL cross-process test with global=2/account=8/connection=1 passed; same session second transfer waits with no claim/lease/retry/provider ID while separate authorized connection progresses, FloodWait isolated, SIGKILL releases local permit without bypassing quarantine. PID 227080: all three slot-policy tests passed including independent connection identities, invalid bounds, partial admission release at both narrower levels, resize and orphan audit. PID 228162 exit 0: two previous cross-process account/global tests, 17 persistent spool, four width tests, one proxy-switch generation/ACK regression, 32 Telegram provider tests passed. Total 60 distinct tests passed, zero failures; rustfmt, shell syntax and diff checks passed. Current registry enforces one authorized session per Telegram account, so end-to-end testing uses distinct accounts for distinct connections; multiple simultaneously authorized connections to one account and shared/invite connection routing are not enabled or claimed validated. Connection cap is a common configurable ceiling per connection, not a per-record override. Single-host local multipart concurrency only; remote socket-level and distributed limits, DC caps, live MTProto and production benchmarks remain pending. No new migration, actual .env change or commit/push; two prior development migrations still unapplied.

2026-12-06 — ROXI-07B.05: Added ROXIFILE_UPLOAD_DC_PARALLEL_PARTS (default 8, valid 1..128) to TusProtocol and .env.example. Shared stable nonblocking per-DC slot files keyed by verified immutable binding DC (1..5), with common DC policy lock preventing resize during active batches. Admission order connection, account, DC, global; effective width also bounded by transfer window and MAX_BATCH. Release surplus narrower permits and retain remaining guards through checkpoint/drain; saturation waits without claim/lease/retry/provider ID. No new route, automatic DC migration, or proxy policy change. Canonical DC control files recognized by spool orphan audit. PID 235273: private PostgreSQL and real child process test global=2/DC=1/account=8/connection=8 passed; two distinct authorized accounts in synthetic DC2 share capacity while synthetic DC4 progresses; SIGKILL releases local DC2 permit, unknown first claim quarantined, second account resumes, remaining two files each publish once and verify. PID 235969: four slot/policy tests passed, including invalid DC/cap, separate centers, combined partial admission and safe resize. PID 237288 exit 0: three previous global/account/connection crash tests, 17 persistent spool, four width tests, four DC migration tests, two proxy-switch tests, 32 Telegram provider tests passed. 67 distinct tests total, zero failures; rustfmt, shell syntax and diff checks passed. DC4 was synthetic QA only; no real Telegram connection or production DC selection changed. The DC cap is a common configured ceiling independently applied per verified DC, not an individual per-DC override. All five ROXI-07B local checklist candidates validated, release not ready: live MTProto, production load/RSS benchmarks, fairness, distributed multi-host admission and mixed-version deployments remain unverified. Local permit release after process death is not proof of remote RPC cancellation. Actual .env unchanged; two prior development migrations still unapplied; no new migration or commit/push.

Support configurable concurrency at:

- [x] **ROXI-07B.01** Global level (configurable shared local multipart permits, bounded buffers, partial admission, capacity wait and cross-process SIGKILL recovery validated locally).
- [x] **ROXI-07B.02** Account level (verified Telegram account-scoped shared local permits, partial global admission, FloodWait isolation, cross-process saturation and crash release with existing account quarantine preserved).
- [x] **ROXI-07B.03** Storage connection level (stable persisted session-scoped multipart permits, hierarchical partial admission, cross-process isolation, SIGKILL and proxy-switch regression validated locally).
- [x] **ROXI-07B.04** Transfer level (durable window and bounded dispatcher validated at 1/2/4/8).
- [x] **ROXI-07B.05** Data center level where useful (verified DC-scoped shared local multipart permits, hierarchical partial admission, cross-process DC2/DC4 isolation, SIGKILL and DC migration/proxy regression validated locally).

Investigate fixed concurrency widths such as 1, 2, 4, and 8.

Treat these as benchmark candidates, not assumed optimal settings.

Avoid unbounded task creation.

Maintain bounded memory regardless of file size.

### ROXI-07C — Durable part ledger

**Task priority:** P0.

**Implementation:** All seven local ledger checklist candidates implemented · **Validation:** PostgreSQL, local TCP simulator and real local crash evidence · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-03: in-memory reducer implements bounded out-of-order ACKs, contiguous folding, attempt/generation checking, and pending snapshot validation; tests pass. Durable PostgreSQL ledger, expiry handling, spool digest revalidation, fencing and live replay remain pending; no durable-ledger checkbox closed. See TRANSFER-ENGINE.md. No commit in this turn.

Support:

- [x] **ROXI-07C.01** Out-of-order acknowledgements (fenced attempt ACKs, exact timestamp idempotence, width shrink and reversed order tests).
- [x] **ROXI-07C.02** Contiguous acknowledged progress (atomic prefix folding, gap/cursor integrity gate on dispatch and recovery).
- [x] **ROXI-07C.03** Missing part detection (explicit bounded provider error classification and durable generation evidence; missing local ACK never interpreted as remote absence).
- [x] **ROXI-07C.04** Uncertain part replay (safe local replay policy: explicit retry evidence per exact attempt; unknown outcomes quarantined, no blind replay; live safe-replay contract remains a release gate).
- [x] **ROXI-07C.05** Generation changes (immutable handle/geometry, exact drained-claim validation, fenced atomic bounded rotation and preserved source/history).
- [x] **ROXI-07C.06** Part expiration recovery (one pre-intent replacement from retained source; mixed/ambiguous, incomplete or post-intent expiry requires review).
- [x] **ROXI-07C.07** Duplicate prevention (unique provider IDs, exact fenced attempt admission, one-use replay permission, committed ACK skip and single publication reconciliation).

Preserve the spool until safe finalization.

Do not assume Telegram permanently retains uploaded temporary parts.

If acknowledged parts expire, safely replay or restart the Telegram upload from retained source data.

2026-12-04: simulator-first regression proves pre-publication generation replacement with a new simulated endpoint, retained source, old lease fenced, and cross-generation digest equality. restart_generation now explicitly refuses a publication intent or non-retained spool. No automatic live expiration recovery.

2026-12-06 — ROXI-07C.01–.07 consolidated validation: retained the ROXI-07A and 07B implementation and closed remaining production-path ledger gaps without duplicating reducers. Added migration 2026_12_06_000003_add_part_retry_evidence: nullable constrained per-attempt retry_evidence, partial unresolved-claim index, and fail-closed quarantine of old unowned Telegram transfers with unacknowledged historical attempts (no synthetic backfill of safe evidence; current-fence manual grant cleared). Deploy only after draining old forwarding binaries. Exact claim transfer/generation/index/fence/attempt/digest must match before recording a typed retryable result; safe evidence and retry scheduling commit together, consumed on new claim, cleared on ACK. Explicit temporary RPC/FloodWait and proven pre-dispatch failure retain the existing same-ID/index/digest bounded retry contract; timeout, lost ACK and ambiguous failure never grant replay. Bound Telegram duplicate admission rejects unresolved attempts; generic non-Telegram low-level fixture API retains its existing caller-managed semantics. Pipeline checks all unknown current-generation claims before dispatch, including outside active window; direct schedule_retry and manual retry also reject unknown claims; status suppresses unsafe tokens. Recovery verifies generation receipt and exact contiguous ledger prefix, fences and quarantines inconsistencies; dispatch rejects missing committed ACKs and impossible ACK-at-cursor checkpoints. Generation rotation, expiry and publication guards from 07A remain authoritative; complete unknown remote replay is NOT enabled without provider proof.
Tests: PID 245502 flood retry passed; PID 247236 exit 0: five ledger-filtered, stable-ID and six multipart expiry tests passed (included in broad run). Three new targeted tests verify exact one-use retry evidence, lost committed ACK quarantine even after forced requeue, and failed evidence checkpoint without replay. Earlier unrelated-pending expiry fixture strengthened to require zero new dispatch before Missing Part RPC; corrupt provider pointer fixture now proves recovery quarantine and forced requeue rejection. PID 248620: 17 durable_upload, 17 persistent_spool, 32 telegram_provider, 29 tus_http passed; full simulator 142 passed, 1 failed, 20 ignored. The only failure was the pre-07B assumption that the spool directory contained exactly one file after failed recovery. Updated fixture to compare exact original entry names minus missing source, preserving stable control locks and checking no extra temp files. PID 254052 exit 0: corrected case passed, eight independent private PostgreSQL real-process crash/outage/global/account/connection/DC scenarios passed, 102 feature-enabled library tests passed (2 ignored subprocess fixtures), rustfmt, shell syntax and git diff checks passed. Total 348 distinct passing, no remaining failing case in these suites (143 simulator tests across full run and corrected rerun; not a fresh all-green full simulator rerun). Other ignored opt-in cases and full-repository frontend/test matrix not run in this step. No production service or live Telegram used; all three Phase 7 migrations validated on test DBs, development application deferred. Migration upgrade against a populated deployment and provider-side exactly-once/temporary expiry behavior remain unverified. Local checklist completion is not release approval. Commit includes accumulated 07A–07C changes, with actual hash verified after commit/push.

### ROXI-07D — Adaptive concurrency

**Task priority:** P0.

**Implementation:** Opt-in goodput/latency controller with layered resource, failure and experimental playback signals (9/9 local checklist candidates) · **Validation:** Deterministic policy, PostgreSQL and local simulator evidence · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: Controller grows on healthy full batches and halves on sustained relative latency or retry/review. Fixed mode retained; existing retry/review safety stops the worker. Per-process state only, proxy health/global memory/QoS not integrated. No live speed tuning. See docs/TELEGRAM-SIMULATOR.md. No commit.

After fixed concurrency is validated, investigate adaptive concurrency based on:

- [x] **ROXI-07D.01** Throughput (durably ACKed byte goodput, bounded additive probe, minimum improvement and rollback).
- [x] **ROXI-07D.02** Request latency (smoothed observed batch maximum; sustained relative latency or goodput loss reduces width).
- [x] **ROXI-07D.03** Flood waits (typed maximum wait signal, sequential fallback, persisted wait remains authoritative across workers).
- [x] **ROXI-07D.04** Retry rates (exact retryable-result density per drained batch, conservative fresh controller after persisted retries).
- [x] **ROXI-07D.05** Proxy health (typed route failure, revision-scoped recent assigned-route observations and reset on route switch).
- [x] **ROXI-07D.06** Account load (owner-scoped competing ready upload, layered hard caps and repeated actual permit contention).
- [x] **ROXI-07D.07** Available memory (advisory Linux MemAvailable and cgroup v2 ancestor headroom; unknown/low memory falls back to one part).
- [x] **ROXI-07D.08** Pending spool size (committed ingress minus contiguous ACK prefix, complete part/tail geometry; durable claims remain authoritative).
- [x] **ROXI-07D.09** Concurrent playback latency (default-off native audio preview buffer/wait feedback, owner-scoped expiring Redis hints, bounded batch policy, real Chromium player and local PostgreSQL/simulator validation).

Keep adaptive behavior bounded.

Provide a sequential fallback.

2026-12-06 — ROXI-07D.01–.08: Replaced latency-only growth with bounded goodput probing. Batch samples count exact durably acknowledged bytes (including out-of-order ACKs and short tail), full forwarding tick wall time, observed maximum part latency, retryable failures, route failures, largest explicit FloodWait, and partial permit admission. Only full healthy progress batches at target width train the controller; 80/20 EWMA, baseline plus three healthy samples before additive +1 probe, at least 5% measured goodput gain to retain the higher width, otherwise revert and hold for at least eight healthy samples. Repeated >2x latency or <50% goodput halves width; idle/partial work discards an incomplete probe; three capacity-limited observations halve target. Typed flood/proxy/review/cancellation falls to one; >=50% retryable failure density falls to one, otherwise halve. Existing persisted retry/deadline/review and lease/claim rules remain authoritative. Fresh transfer/generation profile starts conservatively after retry history, route switch resets to sequential. State remains local, bounded, and not a durable learned optimum.
Opt-in worker reads one owner/binding-scoped advisory snapshot per upload batch: committed backlog complete-part bound (may include already ACKed out-of-order parts), durable window, four configured scope caps, another eligible upload in the same session (cap two), recent current-revision assigned-route probe failures (latest relevant observations from last 32 samples, max age five minutes; DC2/MTProto probe evidence used only for DC2, SOCKS5 for any DC). No active speed/health probe introduced and no automatic route change. Available-memory advisory takes the minimum of Linux MemAvailable and readable cgroup v2 ancestor memory.max-current; unsupported v1, unknown or low memory => width one. ROXIFILE_ADAPTIVE_MEMORY_FLOOR_MIB defaults to 256 (valid 16..1048576); two MiB advisory headroom per requested part is a heuristic, not a reservation, RSS guarantee or strict memory-stop threshold. Actual admission rechecks all existing five limits. Fixed mode and --width 1 fallback unchanged. No migration or actual .env change.
Evidence: PID 513116 five existing policy tests passed; PID 515990 11 policy tests passed; PID 517031 three adaptive integration tests passed after a temporary Remote Desktop Commander disconnect/reconnect. Final PID 519697 exit 0: 108 feature-library (includes 11 adaptive policy), 17 durable_upload, 17 persistent_spool, 32 telegram_provider, 3 adaptive simulator, 4 fixed widths, 1 temporary provider, 2 proxy-failure, 11 flood-filtered (one overlaps adaptive), 1 shared-bandwidth and 1 real global-concurrency SIGKILL test = 196 distinct passing, zero failures, three ignored opt-in/subprocess cases; rustfmt/diff checks passed. Tests verify flat-goodput rollback, bounded growth, sustained loss, pressure composition, cgroup ancestor parsing, committed partial/tail backlog, owner-scoped current proxy revision/freshness, retry restart and exact ACK byte accounting despite cursor gap, proxy result classification and real partial permit admission. All external traffic simulated; no live Telegram, actual production memory-pressure/load benchmark, whole-repository test matrix or learned-profile persistence validated. .09 remains open: no real player playback-latency/buffer telemetry in this Rust app; HTTP range QoS is not equivalent to measured playback. Do not claim music-aware adaptation or release readiness. Prior three Phase 7 development migrations remain unapplied; no commit/push in this step.

2026-12-06 — ROXI-07D.09: Added default-off ROXIFILE_MUSIC_AWARE_ADAPTIVE to TusProtocol and .env.example; requires worker --adaptive. Existing verified audio preview HEAD advertises capability only for supported signature-verified audio and enabled flag. Native player measures contiguous buffered time adjusted for playback rate, waiting/startup/seek duration, and fully buffered tail; sends bounded 0..60000 ms sample at most every two seconds with four-second active heartbeat, one in-flight request, no retries or history, aborts on unmount, stops on pause/end/error. Buffered network stalled event does not imply starvation, and buffered seek completion clears wait. POST /files/{id}/playback-feedback is stateful CSRF-protected web route, 512-byte body limit, typed validation, authenticated owner-scoped 60/minute limit, catalog visibility and version pin, signature-audio-only authorization. Client hints are untrusted and may only lower own adaptive upload width; no new RPC/route/lease authorization. Redis cache connection stores at most two short-lived constant-value keys per owner with 15-second TTL; healthy reports cannot erase another tab's pressure. No track ID, raw sample or listening history stored in those keys. Dedicated environment Redis DB required; 250 ms bounded advisory read failure falls back to normal adaptive operation, write errors do not affect playback. Active cap two, buffer below 1500 ms or wait >=250 ms cap one, no growth while active, conservative recovery after expiry. Only applies at batch boundaries, not in-flight cancellation; all existing durable and five hard admission limits preserved. Same owner's uploads across owned sessions are affected, not other users. Fixed width unchanged. No migration or actual .env change.
Evidence: PID 530971 two playback unit tests passed; PID 532020 frontend typecheck/targeted format and lint passed; PID 533419 default-off and private Redis integration passed. Initial Chromium run 534504 failed autoplay without user gesture; fixed test-only CDP userGesture, no product autoplay override. PID 536268 actual native synthetic WAV playback test and full file-manager browser regression passed. Final PID 537895 exit 0: three deterministic frontend playback tests, typecheck, targeted lint/format, build and Chromium file-manager regression passed (fixture screenshot /tmp/roxifile-browser-lHo2LO/file-manager-rtl-mobile.png). PID 541382: full frontend 40 passing. PID 538716 exit 0: 110 feature library, 3 playback HTTP/Redis (two private Redis opt-in explicitly run), 3 adaptive simulator, 3 preview, 1 separate Redis outage, 17 durable upload and 32 Telegram provider tests passed = 169 backend; with 40 frontend and one browser suite, 210 distinct passing tests/suites, zero final failures; two subprocess library fixtures ignored. Rustfmt and diff checks passed. Verified disabled silence, real native playback sample, no paused heartbeat, deterministic waiting/seek handling, foreign/unauthenticated/stale version/invalid/non-audio rejection, rate limiting, same-owner width 2 then 1 with exact ACKs, concurrent-tab pressure preservation, TTL configuration/forced expiry, Redis outage and single verified publication. Browser uses synthetic local HTTP fixture; backend tests use isolated PostgreSQL, private Redis and simulator, not a simultaneous real Telegram/music workload. No measured improvement in live playback stalls, browser-to-real-backend concurrent playback benchmark, protected/shared sources or Phase 16 dedicated music player integration claimed. Live performance, actual playback latency A/B, durable learned profile and release gates remain pending. All nine ROXI-07D local checklist candidates validated, experimental feature remains disabled. No commit/push.

### ROXI-07E — Download concurrency

**Task priority:** P0.

**Implementation:** Durable verified remote cache, parallel read batches, cooperative cancellation, two-phase removal and provider pacing · **Validation:** Local simulator and isolated PostgreSQL; live compatibility pending · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Implement:

- [x] **ROXI-07E.01** Concurrent ranged downloading (bounded 1–4 read RPCs; simulator passed; live MTProto gate remains).
- [x] **ROXI-07E.02** Ordered byte delivery (verified source/cache range reader).
- [x] **ROXI-07E.03** Bounded buffering (512 KiB remote chunks, one part scan buffer and bounded HTTP stream).
- [x] **ROXI-07E.04** Download cancellation (durable cooperative intent during active batch; no subsequent committed bytes, settled read futures and safe cleanup; MTProto wire-level cancellation not claimed).
- [x] **ROXI-07E.05** Integrity verification (ACK digests and complete SHA-256 before ready).
- [x] **ROXI-07E.06** Resume behavior (durable offset, fsync, fencing and uncommitted-tail recovery).
- [x] **ROXI-07E.07** HTTP Range integration (ready cache and retained source, GET/HEAD/206/416).

2026-12-04: durable download_cache migration applied. Owner-scoped POST prepare / GET status, same-object dedup, shared upload/cache reservation budget, exclusive same-host spool lock/fence, read-only verified runtime cache fill, per-part and whole-file SHA-256, persisted retry and ordered HTTP range reader. Local simulator tests cover cache after cleaned spool, copy dedup, lock contention, partial retry and tail rollback, bad remote bytes, shared quota and unauthorized requests. Existing worker --download opt-in, UI status polling. Sequential cache fill only; live Grammers retrieval, cross-DC/CDN, actual FloodWait classification, cancellation, eviction, stale local repair and browser validation remain open. See docs/REMOTE-DOWNLOAD.md. No commit.

2026-12-04: bounded parallel read batches, pause/resume/cancel/evict controls, LRU access timestamp and scheduled bounded disk-pressure/age pruning. Local TCP simulator and HTTP integration passed. Default width 1; optional --download-width 1..4. Active RPC cancellation, crash-safe eviction receipt, music QoS and live MTProto validation remain open. See docs/REMOTE-DOWNLOAD.md.

2026-12-04: additive removal-intent migration applied to roxi_storage. Cancel can record intent during an in-flight batch; pending removal hides cached bytes and keeps reservations until lock-protected unlink/fsync/DELETE reconciliation. Scheduler and download worker reconcile pending intent; HTTP and React expose removing state. Grammers maps FLOOD_WAIT/FLOOD_PREMIUM_WAIT to typed delays, maximum parallel wait persists, and exhausted retry budget settles after the deadline without another RPC. See docs/REMOTE-DOWNLOAD.md for validation and limitations. No live MTProto rehydration, real removal SIGKILL test, cross-DC/CDN, browser visual validation or production deployment in this step. No commit.

### ROXI-07F — Quality of service

**Task priority:** P0.

**Implementation:** Account-level weighted dispatch, configurable part-RPC cap and bulk pacing, reserved local HTTP range and playback capacity · **Validation:** Local unit, simulator, native browser playback feedback and actual HTTP saturation/disconnect tests · **Release:** Not ready

**Dependencies:** Phases 03, 05–06 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: see docs/QUALITY-OF-SERVICE.md. No live MTProto or playback tests, global multi-account/host bandwidth arbitration, preemptible publication, or production deployment. No commit.

Ensure large uploads do not make music playback or ordinary file browsing unusable.

Investigate:

- [x] **ROXI-07F.01** Per-account concurrency limits (exclusive runtime, configured part-batch ceiling).
- [x] **ROXI-07F.02** Priority queues (weighted rotation over durable eligible classes).
- [x] **ROXI-07F.03** Fair scheduling (batch-boundary class rotation, existing oldest-first ordering within class; cross-account fairness pending).
- [x] **ROXI-07F.04** Reserved playback capacity (two independent authorized media preview streams per web process, shared verified-source reader locks, actual socket saturation and disconnect recovery validated locally).
- [x] **ROXI-07F.05** Interactive request prioritization (separate bounded HTTP Range lane with per-owner cap).
- [x] **ROXI-07F.06** Bulk-transfer throttling (opt-in aggregate part-dispatch pacing; publication and HTTP wire-rate shaping pending).

2026-12-06 — ROXI-07F.04: Added dedicated Playback admission lane (two permits per HTTP process, one per owner), preserving existing Bulk and Interactive two-permit lanes; aggregate local cap rises from four to six. Only authorized signature-verified inline audio/video previews with valid ranges (including open-ended/native requests) qualify. Attachment downloads and non-media previews cannot borrow Playback. Existing ownership, version, visibility, MIME, byte-range and digest checks retained. Verified immutable source reads use shared stable inode locks; all writers, retirement, cache removal and deletion retain exclusive locks. Retain admission permit and object guard through outstanding blocking source opens/reads even after async cancellation. Local capacity reservation is independent of experimental default-off music-aware adaptation. No global bandwidth reservation, cross-process HTTP limit or remote-stream latency guarantee.
Evidence: PID 547508 four existing QoS unit tests passed. PID 550046 new integration initially failed the second cleanup-deferred count because the first failed cleanup deliberately retained a lease; fixture corrected to expire that test lease, PID 553142 passed. PID 552278 private PostgreSQL/real HTTP server test passed: two 16 MiB bulk sockets and two playback sockets held concurrently, including same-object readers, third playback rejected, disconnected client slot reused with exact verified range bytes while bulk remained saturated, server remained alive. PID 554011: 111 feature-library, 17 persistent spool, 2 QoS, 3 preview, 1 retirement, 21 cache, 6 deletion passed, two subprocess fixtures ignored. Command chain then stopped at misplaced cargo --exact option, not a test failure. Corrected PID 581948: 1 catalog/range and 3 playback HTTP/Redis tests passed; rustfmt, shell syntax and diff checks passed. Total 166 distinct passing local tests, zero unresolved test failures. All six ROXI-07F local checklist candidates validated, release not ready. Actual live concurrent upload/playback A/B, network shaping, global/multi-host arbitration, production memory and latency benchmarks, publication preemption and dedicated player integration remain pending. No new migration or actual .env change.

### Phase acceptance gate

**Validation:** Six of seven local acceptance candidates verified; release remains blocked. See [Phase 7 acceptance evidence](PHASE-07-ACCEPTANCE.md).

- [x] **ROXI-07-GATE.01** Parallel uploads preserve exact file integrity (local widths 1/2/4/8, exact part ledger and independently verified SHA-256, 50 MiB + 17 B).
- [x] **ROXI-07-GATE.02** Memory remains bounded (local width-8 staged test process peak RSS 73,560 KiB at 4 MiB + 17 B and 74,208 KiB at 50 MiB + 17 B; scoped evidence, not a production RSS guarantee).
- [x] **ROXI-07-GATE.03** Browser upload and Telegram upload overlap (actual authenticated TUS HTTP PATCH commits during held simulator RPC, 34 parts and one independently verified publication; actual browser plus live MTProto remains pending).
- [x] **ROXI-07-GATE.04** Interrupted transfers recover correctly (real isolated PostgreSQL/worker/HTTP crash, disconnect, ACK outage and cancellation regressions; ambiguous remote outcomes fail closed for review).
- [x] **ROXI-07-GATE.05** Sequential fallback works (fresh width-1 trials, exact part numbering, FloodWait fallback and durable ledger tests).
- [x] **ROXI-07-GATE.06** Concurrent playback remains responsive (local media-range responsiveness candidate: actual authenticated PCM range delivery during admitted simulator upload with two bulk sockets and another media socket held; native player separately validated in 07D.09; simultaneous continuous browser playback/live upload stall benchmark remains pending).
- [ ] **ROXI-07-GATE.07** Real A/B benchmark evidence exists (fresh repeatable local measurements and historical 2026-12-04 live ABBA evidence recorded; current-build live MTProto A/B not rerun).

2026-12-06 — Acceptance run against base commit 3e9da0c plus test-only changes. PID 586844: six distinct benchmark tests (ten executions), exact ACKs/publication/destination verification, real local wall times 785/814/844 ms width 1 and 452/479/485 ms width 4; width 2 620 ms, width 8 380 ms; mean 814.33 vs 472 ms (42.04% shorter). Separate processes at fixed width 8: 4 MiB + 17 B, 9 parts, peak RSS 73,560 KiB; 50 MiB + 17 B, 101 parts, peak RSS 74,208 KiB (+0.88%). PID 588422: actual HTTP playback capacity/disconnect with five 8 KiB PCM ranges before and during admitted upload, latency 53/62/57/54/58 ms vs 62/50/50/59/58 ms; exact bytes and one verified upload publication. PID 589574 exit 0: nine private PostgreSQL real-process overlap/crash/outage/cancel cases, three private playback HTTP/Redis and three adaptive simulator tests, 17 durable_upload and 111 Grammers-enabled library tests passed. Total 150 distinct passing tests (154 executions), zero failures, two subprocess fixtures ignored. Formatting, script syntax and diff checks passed. No live Telegram, actual .env, development migrations, production account/DC settings or deployment changed. A current-build live benchmark requires explicitly approved QA session and prior migration verification. Release gate not closed.

---

## Phase 8 — Recovery, Finalization and Destination Verification

**Priority:** P0.

Reimplement the original D-series recovery and verification requirements.

### ROXI-08A — Crash recovery

**Task priority:** P0.

**Implementation:** Owner-scoped expired-lease classifier and periodic recovery discovery; isolated crash harness · **Validation:** Real HTTP TUS PATCH server SIGKILL/resume, worker SIGKILL and disposable PostgreSQL immediate restart passed with local TCP provider; production session takeover and host recovery open · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: docs/CRASH-RECOVERY.md. Atomic expired transfer classification with row lock and fenced ACK ledger, periodic account-scoped discovery (32 per scan), quarantine of unresolved claims and publication intents. Real HTTP server subprocess received a partial TUS PATCH, was SIGKILLed, and restarted with HEAD offset 0; a complete PATCH then committed the expected 1 MiB private spool file. Real worker subprocess committed 2/4 ACKs; SIGKILL, private PostgreSQL immediate restart and pool reconnect preserved durable offsets, resumed remaining parts only, and verified SHA-256. Physical ingress crash subprocess synced an uncommitted tail then SIGKILL; successor reopened spool, rejected stale fence and recovered correct bytes. No live Telegram or production DB touched; actual session ownership recovery, full application/host restart, Redis-dependent workloads and multi-host recovery pending. No commit.

Support recovery from:

- [x] **ROXI-08A.01** HTTP process termination (real loopback app server SIGKILL during partial TUS PATCH; restart HEAD offset and completion verified; host restart remains open).
- [x] **ROXI-08A.02** Transfer worker termination (actual guarded Grammers Runtime ownership, two real worker SIGKILLs, exact fenced same-host recovery, preserved ACKs/snapshot, clean continuation and unresolved-claim quarantine locally verified; authenticated MTProto takeover remains a release gate).
- [x] **ROXI-08A.03** Full application restart (local HTTP SIGKILL and fresh guarded worker/maintenance processes, persisted transfer discovery, exact TUS/ACK continuation and verified Transfer Manager completion; concurrent hard-stop of all deployed services and live MTProto remain release gates).
- [x] **ROXI-08A.04** Redis restart (private Redis/Valkey restart during durable FloodWait and admitted retry, volatile queue/cache loss, guarded maintenance fallback, exact upload and download continuation and playback hint recovery; deployed queue-worker/HA remain release gates).
- [x] **ROXI-08A.05** Database reconnect (private PostgreSQL immediate restart and existing pool reconnect; failover pending).
- [ ] **ROXI-08A.06** Host restart where durable storage survives (combined local worker/PostgreSQL crash and original-spool reopen evidence passed; actual isolated guest/host boot and storage remount identity validation still required).
- [x] **ROXI-08A.07** Lost wake-up events (durable PostgreSQL discovery without notifications).
- [x] **ROXI-08A.08** Expired leases (local upload, independent ingress, finalization/verification, cleanup, guarded session ownership and download cache lock/fence recovery validated; live MTProto settlement and multi-host ownership remain release gates).
- [x] **ROXI-08A.09** Interrupted Telegram requests (actual loopback TCP partial upload frame, truncated part/publication ACK and truncated read body; exact quarantine, reconciliation and verified cache continuation; live MTProto settlement remains unverified).

2026-12-04: local TCP simulator covers definite temporary errors with persisted retry deadlines, no premature retry, sequential missing-part replay, and supervised pre-publication generation replacement. Does not prove actual process/host crash or expired bound-lease takeover.

2026-12-06 — ROXI-08A.02: Combined previously separate worker/transfer and session-lock crash evidence in `scripts/qa-crash-local.sh --worker-ownership` (feature-enabled integration test). No new production recovery algorithm or API needed. Private PostgreSQL and spool; encrypted synthetic session snapshot created through PostgresSession, fixture-only authorization, real Grammers Runtime starts with loopback-only SOCKS route, checks ownership and holds original stable lock plus heartbeat, while transfer RPCs use the local TCP simulator (no authenticated MTProto restore/call). Two actual SIGKILLs: after two committed ACKs and during admitted outstanding part. Stale heartbeat while original lock is held cannot permit recovery or replacement; after SIGKILL direct acquisition still blocked by durable owner, wrong fence rejected, explicit exact-fence recovery writes receipt and preserves snapshot. Clean checkpoint retains generation/provider file ID, exact part ledger, resumes two remaining parts and verifies single publication; second checkpoint preserves unresolved claim, original source, no cleanup/replay/publication even after new runtime ownership. Test deadlines advanced in private DB instead of waiting 90/60 seconds. PID 63938 exit 0: combined guarded worker integration passed. PID 66477 exit 0: 18 runtime tests (one subprocess fixture ignored), 3 telegram_sessions, 17 durable_upload, 3 default real crash cases, one global concurrency SIGKILL and one ACK outage passed. Total 44 distinct passing, zero failures; rustfmt, shell syntax and diff checks passed. Test harness uses explicit synthetic test-only APP_KEY and private spool configuration; no production code, development database, credentials, actual .env, migrations, branch or worktree changed. Existing same-host operator recovery remains required; no automatic takeover, live MTProto settlement or host restart proof. Phase 7 acceptance uncommitted changes preserved. No commit/push.

2026-12-06 — ROXI-08A.03: Extended the existing actual HTTP restart case with feature-enabled independent worker and maintenance subprocesses via `scripts/qa-crash-local.sh --full-application-restart`. Fresh guarded Grammers Runtime uses a valid synthetic encrypted snapshot and explicitly assigned loopback-only proxy. Both worker invocations discover the account via production orchestration::candidates/is_ready and select work with provider::next_scheduled; no user/transfer ID is passed to the subprocess. SimulatorClient supports the same simulated publication/read verification as Simulator. First worker commits one 512 KiB ACK and closes cleanly; first maintenance invocation exits. Existing HTTP server SIGKILL interrupts next incomplete PATCH. An abandoned test transfer lease is created/expired in private PostgreSQL; fresh maintenance subprocess invokes the real maintenance dispatch callback (sync mode), clears expired lease without changing progress or session snapshot. New HTTP process reauthenticates, HEAD and Transfer Manager API show exact 524288-byte ingress and ACK, stale PATCH offset rejected, correct tail completes. Fresh worker discovers durable work without notification, sends only remaining two parts, publishes once, verifies destination SHA-256, preserves provider ID/generation and closes session. Exact wire/ledger numbering, one catalog object/file, final status completed/verified and full byte count asserted. PID 82413 exit 0: enhanced restart case and its four subprocess invocations passed. PID 84080 exit 0: default HTTP restart, guarded-worker SIGKILL, ACK outage, 13 publication, four widths, four offline maintenance/recovery, 32 Telegram provider and 17 durable-upload tests passed. Total 74 top-level passing executions (72 distinct named tests, counting feature and default restart separately in executions, with one publication/recovery filter overlap), zero failures, three opt-in/subprocess entries ignored in filtered publication run; four successful child fixture invocations additionally. Rustfmt, shell syntax and Git diff checks passed. No production recovery implementation or migration needed. The combined test proves process replacement with real HTTP crash and controlled worker/maintenance exit; simultaneous SIGKILL of all roles was not executed, and the long-running supervisor/schedule:work executables were not launched. Separate .02 test still proves actual guarded worker crash recovery. No authenticated MTProto, Redis/host restart or deployed topology validated. Prior Phase 7 and .02 uncommitted changes preserved; no actual .env, production database, commit/push, branch or worktree change.

2026-12-06 — ROXI-08A.04: Reused the production PostgreSQL durability and existing ROXI-05F.12 private Redis fixture; no production recovery logic or schema change required. Added test redis_restart_during_flood_wait_and_admitted_retry_preserves_exact_ledger with a test-only one-shot 180-second FloodWait simulator response, three out-of-order committed ACKs and exact one-use retry evidence. Private Redis with persistence disabled and Unix socket only is stopped/restarted twice: before persisted retry deadline, and while the sole eligible retry attempt is admitted with its simulated response held. Before and after first restart, exact PostgreSQL retry/flood timestamps, session fence, provider ID and generation survive, no premature send; adaptive controller uses persisted retry history after advisory playback/cache loss. After test-only deadlines expire, admitted attempt 2 consumes retry evidence, excludes competing dispatch before and after second restart, then commits the held ACK; exactly five simulator attempts for four parts, one publication, verified SHA-256, one catalog file and no further eligible work. Playback hints can be written again. Initial PID 113326 failed because existing one-second simulated FloodWait elapsed during actual Redis outage; deterministic test-only 180-second response corrected the timing assumption, no production defect inferred. PID 115000 exit 0: new retry restart, existing maintenance queue loss/restart, transfer/cache continuation, three playback HTTP tests passed. Existing maintenance test confirms readiness 200/503/200, volatile job/cache/lock loss, stable inode exclusion and safe fallback, queue re-dispatch and idempotent job handler; existing transfer case verifies continuation while Redis unavailable and download cache cursor resume after restart. PID 117059 exit 0: 29 TUS HTTP, 17 durable_upload, 32 telegram_provider, five ledger, four offline recovery and 11 flood-filtered tests passed; three opt-in entries skipped in standard selection were explicitly passed in PID 115000. 104 successful executions, 103 distinct passing (one overlapping recovery/flood case), zero final failures. Rustfmt, shell syntax and Git diff checks passed. All Redis instances are private disposable children, PostgreSQL isolated, Telegram simulated; test deadlines advanced only in fixture. No live production Redis, HA/failover, deployed long-running queue-worker or actual MTProto validated; maintenance handler directly invoked after native queue re-dispatch, not a live queue-consumer restart. Prior uncommitted changes preserved. No new migration, actual .env, commit/push, branch or worktree change.

2026-12-06 — ROXI-08A.06 partial local acceptance: Added `scripts/qa-crash-local.sh --host-recovery-local`, reusing the actual guarded Grammers worker crash harness with two private PostgreSQL immediate restarts. On each SIGKILL, drop the local spool handle and reopen the same persistent root after reconnect. Confirm source bytes, reserved quota, exact durable progress, session lock nonce, fence and snapshot. Wrong root and copied lock with replacement inode cannot recover ownership or alter receipts; restoring the original inode permits only the existing explicit exact-fence stale recovery. Clean transfer continues with same provider file ID, four total sends, one verified publication; unresolved attempt remains retained and quarantined after second DB restart, no replay or publication. PID 129946 exit 0: new combined scenario passed. PID 131127 exit 0: existing guarded worker crash, enhanced HTTP/application restart, 18 Runtime, 17 persistent spool and 17 durable upload tests passed (one standalone subprocess fixture ignored). Total 55 distinct passing, zero failures, fmt/shell syntax/diff checks passed. Test coordinator and simulator remain alive; no kernel reboot, remount or physical power failure simulated. Current machine has no installed QEMU system executable or prepared disposable VM identified; no main Omarchy reboot, host/service configuration or production data change. Keep .06 unchecked until a separate QA host/guest actually reboots. Important deployment constraint: persisted root/session identities include st_dev/st_ino and session identity includes machine-id and a persistent nonce; a mount/device identity change after reboot can intentionally block recovery even if bytes survive. Do not weaken the guard, rewrite identity or clear ownership to force recovery. QA runbook in CRASH-RECOVERY.md. No production algorithm, migration, actual .env, commit/push, branch or worktree change. Continue .08/.09 local work independently of this physical reboot gate.

2026-12-06 — ROXI-08A.08: Reused existing production lease/fence mechanisms; added two deterministic simulator tests and strengthened independent ingress maintenance test. HeldRead obtains actual simulator bytes before delaying the reply: expired verification is fenced by offline recovery, retained publication intent is reconciled by successor, then old reply is rejected without changing completed fence or duplicating the file/publication. Download cache intentionally has no timed lease: stable exclusive object flock plus per-batch durable fence. With a held read, competing fill is idle and pause denied; dropping abandoned future releases the guard, pause/resume and reopen preserve exact committed prefix, higher fence and verified remaining bytes only. Ingress maintenance fences expired browser lease once, is idempotent on second run, preserves forwarding fence and committed offset, and stale release cannot clear successor. Existing bound upload, publication intent, cleanup, guarded session and real SIGKILL tests cover the remaining paths; stale heartbeat alone never grants takeover. PID 139902 exit 0: three focused cases passed. PID 141115 exit 0: 17 durable_upload, 17 persistent_spool, three telegram_sessions, 32 telegram_provider, eight expired-filtered simulator, 22 cache-filtered simulator, 18 Runtime and one actual guarded worker crash case = 118 distinct passing, 121 successful top-level executions including focused reruns, zero failures; one standalone subprocess fixture ignored. Rustfmt, shell syntax and diff checks passed. No production recovery logic, migration, actual .env, commit/push, branch or worktree change. Test-only expiry deadlines; abandoned cache read is future cancellation, not a physical host reboot. Authenticated MTProto settlement and multi-host takeover remain unvalidated; explicit original-lock/exact-fence session recovery remains mandatory. .06 actual reboot remains open; next .09 interrupted Telegram requests.

2026-12-06 — ROXI-08A.09: Four deterministic new loopback TCP interruption cases, no production algorithm change. Simulator can return a truncated part ACK or publication ACK after accepting the complete request, and one-shot truncate a read payload after declaring its full length. Test SOCKS proxy forwards only 8192 payload bytes of the second upload frame and closes before full admission; the client's ambiguous error does not authorize replay even though simulator knows the part was not accepted. Incomplete part ACK retains three valid peer ACKs (including 17-byte tail), unknown claim, exact source and unchanged generation; new sender, cleanup and publication refused. Truncated publication ACK retains durable intent with no receipt/catalog row; expired lease classifies to review; reconcile known message once by full SHA-256 without another publication. Truncated verification read blocks completion; supervised re-verification of same message succeeds. Truncated parallel cache read preserves only committed 512 KiB prefix despite later peer responses, waits for durable retry deadline, reopens and reads only remaining ranges; exact ready bytes and retry count verified. PID 166620 exit 0: four new tests passed. PID 167977 exit 0: four new, five lost-ACK, one network interruption, two proxy failure, eight expiry, one temporary failure, 22 cache, 32 Telegram provider, 17 durable upload and 111 feature-library tests passed; 203 distinct successful tests, 207 executions including focused reruns, zero failures, two standalone library subprocess fixtures ignored. Rustfmt, shell syntax and diff checks passed. No actual MTProto session/network interruption, external account, actual .env, production database, migration, commit/push, branch or worktree change. Test-only private deadlines advanced. Eight of nine local ROXI-08A candidates validated; .06 remains partial pending actual QA guest/host reboot. Live remote settlement, deployed topology, and multi-host ownership remain release gates.

### ROXI-08B — Proxy switching during active transfer

**Task priority:** P0.

**Implementation:** Operator-controlled private route file, cooperative dispatch-boundary drain and same-lease reconnect candidate · **Validation:** Local route-file, failed reconnect and in-flight simulator handoff tests passed; live MTProto pending · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: see docs/PROXY-SWITCHING.md. Version-matched Grammers sender join inspected; private route-file validation, same-owner pool replacement, identity/DC check, adaptive reset and no direct fallback implemented. Local validation: 2 route-file/URL tests, 1 real Grammers failed SOCKS5 reconnect test with retained owner/fence, 2 in-flight simulator route-switch tests, 5 session regression tests and 2 uncertain-ACK regression tests passed. Both strict all-target Clippy configurations passed. Successful live MTProto reconnect and actual remote-part retention remain pending. Baseline 578ead6 was pushed before this change; included in the transfer-hardening/proxy-management commit.

Support controlled proxy changes.

Define:

- [x] **ROXI-08B.01** Existing connection drain behavior (old sender joins before replacement; local failed-reconnect test passed).
- [x] **ROXI-08B.02** Cancellation behavior (cooperative drain; no forced wire cancellation).
- [x] **ROXI-08B.03** Session ownership handoff (same owner token/fence across pool replacement; local test passed).
- [x] **ROXI-08B.04** In-flight request settlement (batch settlement and uncertain-ACK quarantine locally tested; live publication drain pending).
- [x] **ROXI-08B.05** Transfer checkpoint preservation (generation, provider upload ID and ACK preservation verified with local simulator).
- [ ] **ROXI-08B.06** Reconnect verification (post-handshake identity and atomic persisted restriction/fence checks locally validated; successful authenticated MTProto reconnect pending).
- [ ] **ROXI-08B.07** Safe transfer continuation (local SOCKS5 upload, publication/verification drain and cache continuation validated without duplicate ACK or publication; successful real MTProto reconnect pending).

Do not assume a proxy can be swapped underneath an existing authenticated connection without reconnecting.

2026-12-06 — ROXI-08B.06/.07 local hardening: Reconnect previously used interactive registry authorization, which could clear an authentication restriction committed while the identity RPC was in flight. Separate confirm_reconnect final PostgreSQL predicate now requires the existing exact account/kind/DC, owner token/fence, valid heartbeat, authorized state and snapshot, no authentication/invalid/DC-migration restriction or future FloodWait. It updates only updated_at; never clears restrictions or rewrites identity. Runtime keeps challenge blocked until post-get_me ownership/readiness and atomic confirmation pass. Focused test invokes the real post-identity boundary with synthetic observations (not a successful remote handshake), rejects account/kind/DC mismatch, late auth/flood including the atomic predicate independently, preserves snapshot/fence and permits matching clean observation. SimulatorClient publication/inspection/read now actually traverse its configured SOCKS5 proxy instead of direct simulator connection. Three independent loopback SOCKS5 routes: four uploaded parts, route change during held verification read, old route drains entire publication, then cache fill on second route; switch during next held read, commit 1 MiB prefix, third route reads only remaining two ranges. Exact cache bytes, no further old-route requests, same session fence and upload generation/provider binding, one publication; route counts 11/4/3. Test explicitly models dispatch boundary, not the actual production reconnect loop. PID 190934 and PID 192794 each passed one focused case; PID 195196 exit 0: 112 feature-library, six proxy-filtered, four interrupted, two expired verification, one abandoned cache read, 32 provider, three session tests = 160 distinct passing, 162 successful executions including focused reruns, zero failures, two standalone library subprocess fixtures ignored. Rustfmt and diff checks passed. Both items remain unchecked because actual authenticated MTProto reconnect and live remote multipart retention are explicitly required. No live account accessed; no migration, actual .env, commit/push, branch or worktree change. Continue independent local Phase 8 work while live QA remains open.

### ROXI-08C — Finalization

**Task priority:** P0.

**Implementation:** Hardened Saved Messages finalization with durable message receipt, atomic eligibility/authorization checks and reconciliation · **Validation:** Local PostgreSQL and full simulator regression passed · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: migration 2026_12_04_090000_add_telegram_publication_receipts applied to roxi_storage. Persisted positive Telegram message ID before metadata inspection; unique destination/message receipt; existing canonical locators backfilled. New-publication acquisition is atomic and excludes any prior intent. Under transfer-row and session share locks, validate complete ingress, active provider generation, ACK count, cancellation and authorization before intent; verify authorization again in the atomic completion/catalog transaction. Release a failed pre-intent lease only if no intent exists. Read-only reconciliation can use the durable receipt; no bound-transfer absence reset or resend. Seven new provider tests cover missing ACK, cancellation, stale authorization/wrong destination, receipt recovery, duplicate receipt, authorization change and catalog rollback/reconciliation. 18 provider + 12 ledger + 5 database + 35 simulator tests passed; 3 dedicated subprocess/cluster fixtures ignored. Strict default and Grammers-enabled all-target Clippy, rustfmt, git diff and CLI help passed. No live RPC, new process-kill publication receipt test, proof of remote part lifetime or general channel/bot destination readiness; the existing Saved Messages runtime verifies identity and DC but cannot guarantee remote acceptance. Included in the transfer-hardening/proxy-management commit.

Finalize only after:

- [x] **ROXI-08C.01** Complete ingress.
- [x] **ROXI-08C.02** Integrity verification.
- [x] **ROXI-08C.03** Required Telegram parts acknowledged.
- [x] **ROXI-08C.04** Active transfer generation verified.
- [x] **ROXI-08C.05** Authorization revalidated where required.
- [x] **ROXI-08C.06** Cancellation state checked.
- [ ] **ROXI-08C.07** Destination readiness confirmed (read-only exact-DC self identity and Saved Messages history preflight before intent implemented and locally validated; authenticated live readiness and temporary remote part lifetime remain pending).

Use stable Telegram request identifiers where supported.

Prevent duplicate Telegram messages and duplicate local metadata records.

Reconcile ambiguous outcomes when Telegram succeeds but local persistence fails.

2026-12-06 — ROXI-08C.07 local implementation: Added mandatory PublicationTransport::preflight for new publication only, after source/ACK scan and before durable intent. Real Grammers adapter performs users.getUsers(InputUserSelf) in bound DC, requires exactly the bound non-deleted non-bot full self user, then messages.getHistory(InputPeerSelf, limit=1, hash=0) in same DC; accepts normal empty or populated history, does not persist/log message data. Combined 30-second deadline, checks ownership and durable restrictions between requests; existing rpc::call records typed FloodWait/auth/invalid-session/migration evidence. No database lock spans remote requests. Existing begin_publication revalidates exact eligibility, identity, authorization, generation, digest ledger and cancellation after probe. Preflight failure releases pre-intent lease conditionally, retains source and all ACKs, no SendMedia, intent or catalog entry; existing reconciliation does not invoke preflight. Preflight is not write permission proof or a query for temporary multipart existence; actual SendMedia may still fail and existing missing-part/uncertain-intent safeguards remain authoritative. Four new tests cover two TCP refusals/FloodWait and provider restrictions plus auth/cancel race, clean subsequent publication. Initial PID 206173 provider tests passed but combined TCP fixture failed due unique authorized account reuse; split into isolated cases. PID 207554 exit 0: two TCP cases, 34 provider, 112 Grammers-enabled library and full default simulator suite (157 passed, 24 opt-in/child ignored) passed; 303 distinct passing, 307 successful executions including four focused runs, zero final failures; two library subprocess fixtures ignored. Rustfmt and git diff checks passed. No live MTProto request, new migration, actual .env, commit/push, branch or worktree. Checklist remains open for successful live QA; proceed with Phase 8 acceptance gates independently.

### ROXI-08D — Supervised destination verification

**Task priority:** P0.

**Implementation:** Strict metadata contract, bounded reference refresh and final reinspection before atomic full-checksum completion · **Validation:** Local provider, library and full simulator regression passed; live Telegram pending · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: see docs/DESTINATION-VERIFICATION.md. All seven implementation criteria covered locally. Only an explicit FILE_REFERENCE_EXPIRED permits up to two read-only refreshes in one verification attempt; exact immutable document checked after refresh and again after the full SHA-256 scan. No retry of publication, no partial-hash persistence, no automatic search or metadata-only completion. 11 new provider regression cases and one new Grammers classifier test. 29 provider, 49 library and 35 simulator tests passed; 3 dedicated fixtures ignored. Strict all-target Clippy in both builds, formatting and git diff checks passed. Live reference refresh, remote interoperability and cross-DC/CDN/channel/bot support, durable publication-specific FloodWait and release gates pending. Included in the transfer-hardening/proxy-management commit.

Verify the uploaded destination using suitable Telegram operations.

Validate:

- [x] **ROXI-08D.01** Expected destination.
- [x] **ROXI-08D.02** Expected account.
- [x] **ROXI-08D.03** Expected message.
- [x] **ROXI-08D.04** File metadata.
- [x] **ROXI-08D.05** Size.
- [x] **ROXI-08D.06** Remote reference.
- [x] **ROXI-08D.07** Integrity where feasible.

Do not declare success solely because a multipart upload request returned successfully.

Distinguish metadata verification from full downloaded checksum verification.

### ROXI-08E — Spool retirement

**Task priority:** P0.

**Implementation:** Bounded scheduled retirement, explicit verified-source intent, safe cancellation/expiry settlement and read-only orphan inventory · **Validation:** Local PostgreSQL/spool and simulator tests passed · **Release:** Not ready

**Dependencies:** Phases 05–07 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: see docs/SPOOL-RETIREMENT.md. Native minute scheduler, max 32 settlement and 32 cleanup candidates per pass, 60s cleanup lease, stable lock and no unresolved claim in any generation for cancellation. Explicit verified-object retirement only; retain successful sources by default. Five focused retirement tests, 16 spool + 12 ledger + 29 provider + 5 TUS + 1 targeted simulator tests (63 distinct) passed; strict Clippy both builds. Orphan inventory is read-only and unowned files require operator review; known pending cleanup reconciles after unlink/fsync and lease expiry. No actual new process kill or live Telegram rehydration, scheduler deployment, multi-host validation or arbitrary orphan deletion. No migration for this stage; included in the transfer-hardening/proxy-management commit.

Delete temporary bytes only after:

- [x] **ROXI-08E.01** Durable success.
- [x] **ROXI-08E.02** Verified safe cancellation.
- [x] **ROXI-08E.03** Explicit safe expiration.
- [x] **ROXI-08E.04** Another documented retirement condition (none enabled; documented fail-closed retention for failed/uncertain/unowned data).

Prevent premature deletion.

Implement orphan spool recovery and reconciliation.

### Phase acceptance gate

**Validation:** 5/5 local acceptance gates passed (2026-12-06); see [PHASE-08-ACCEPTANCE.md](PHASE-08-ACCEPTANCE.md). **Release:** Not ready; actual guest/host reboot, successful authenticated MTProto reconnect, live destination readiness/remote multipart lifetime and live settlement remain open.

- [x] **ROXI-08-GATE.01** Worker crash tests pass.
- [x] **ROXI-08-GATE.02** Uncertain Telegram outcomes reconcile safely.
- [x] **ROXI-08-GATE.03** Duplicate publication is prevented under tested failure modes.
- [x] **ROXI-08-GATE.04** Spool cleanup is safe.
- [x] **ROXI-08-GATE.05** Failed verification cannot become successful publication.

Current-build evidence: PID 222476 passed three private-cluster crash cases. PID 229191 ran the new executable `scripts/qa-phase-08-local.sh` to exit 0: six crash/outage/cancellation cases, 17 durable upload, 17 persistent spool, 34 provider, 15 targeted simulator and 112 Grammers-enabled library tests (201 distinct, 204 passing executions including initial reruns, zero failures; two optional library subprocess fixtures ignored as standalone entries). The enhanced pre-receipt SIGKILL case tests corrupt destination rejection, retention of exact source/quota, fresh full-byte reconciliation of the same message, deferred cleanup with active reader, stable lock identity, exactly-once quota release and verified cache rehydration without another publication. Rustfmt, shell syntax and Git diff checks passed. No production recovery change, migration, live account, actual environment, commit/push, branch or worktree. Local acceptance does not close the four outstanding task-level live/host criteria (.08A.06, .08B.06/.07, .08C.07).

---

## Phase 9 — Proxy Monitoring and Network Diagnostics

**Priority:** P0/P1.

Preserve and improve the original multi-layer proxy diagnostics.

### ROXI-09A — Proxy management and diagnostics

**Task priority:** P0/P1.

**Implementation:** Operator CLI candidate — all 18 implementation checklist items covered; fixed extended HTTPS/DNS/DoH and host network observations added · **Validation:** Local parser, SOCKS5, positive/negative TLS/HTTPS/DoH and isolated PostgreSQL tests passed; live QA pending · **Release:** Not ready

**Dependencies:** ROXI-03D–03E; Phase 05 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: see docs/PROXY-MANAGEMENT.md. 50 library + 5 database + 4 proxy-registry tests passed on Laravel Rust 0.1.6; strict Clippy both builds. New additive migration verified in isolated databases and applied to the development database; no live probe or scheduler deployment. Probe evidence and scheduling foundation also advances ROXI-09B. Fixed DC2 only. Extended increment: 53 library + 5 database + 5 registry tests passed. Additive extended evidence schema; fixed SOCKS5h TLS HEAD destinations, local destination DNS, bounded DoH response validation, kernel gateway ping and namespace TCP counter deltas. Explicit --extended mode; scheduled probes stay lightweight. Positive local TLS fixture blocker resolved 2026-12-06; live HTTPS/DoH/ICMP, authenticated Telegram API, administrative browser UI, other DCs and existing transfer-specific release gates remain open.

Implement:

- [x] **ROXI-09A.01** Proxy CRUD.
- [x] **ROXI-09A.02** Proxy authentication.
- [x] **ROXI-09A.03** Assign up to ten enabled profiles in priority order from a Telegram card.
- [x] **ROXI-09A.04** Proxy status.
- [x] **ROXI-09A.05** Connection-specific attempts and pre-dispatch fallback, verified with loopback SOCKS5 and HTTP CONNECT fixtures.
- [x] **ROXI-09A.06** Probe history.
- [x] **ROXI-09A.07** Probe scheduling.
- [x] **ROXI-09A.08** Administrative diagnostics (trusted CLI + authenticated browser `ProxyManagerSection.tsx` & `/account/proxies/{id}/diagnostics`).

Support diagnostic layers where relevant:

- [x] **ROXI-09A.09** Local proxy listener TCP connectivity.
- [x] **ROXI-09A.10** SOCKS5 handshake.
- [x] **ROXI-09A.11** Telegram DC connectivity (fixed DC2 SOCKS CONNECT; live validation pending).
- [x] **ROXI-09A.12** MTProto protocol-level response (unauthenticated nonce-validated resPQ; local fixture).
- [x] **ROXI-09A.13** Telegram API connectivity (unauthenticated Bot API HTTPS path validated with local TLS fixture; authenticated RPC/live QA pending).
- [x] **ROXI-09A.14** Fixed external HTTPS destinations (strict TLS/no redirect verified with local SOCKS5 fixture; live QA pending).
- [x] **ROXI-09A.15** DNS resolution (proxy-host and explicit local destination lookup; live QA pending).
- [x] **ROXI-09A.16** DNS-over-HTTPS (fixed A query; local TLS/IP SAN, media type and bounded response validation passed; live QA pending).
- [x] **ROXI-09A.17** Local gateway availability (kernel IPv4 route and bounded ICMP candidate; live QA pending).
- [x] **ROXI-09A.18** TCP retransmission diagnostics where available (host namespace deltas, not proxy-path attribution).

**2026-12-06 local TLS acceptance:** Four new loopback SOCKS5/TLS tests, seven extended tests total, 79 default library, 10 PostgreSQL proxy registry and 116 Grammers-enabled library tests passed; zero failures (126 distinct tests, 212 passing executions including reruns; subprocess fixtures ignored in standalone runs). Regression PID 251420 exited 0; rustfmt and diff checks passed. The test CA is ephemeral and scoped to the fixture client only; no external traffic or system trust changes. See [PROXY-MANAGEMENT.md](PROXY-MANAGEMENT.md). Live service reachability and authenticated RPC remain unverified.

### ROXI-09B — Probe evidence and scheduling

**Task priority:** P0/P1.

**Implementation:** Durable run admission, recovery, grouped evidence and observed availability · **Validation:** Local PostgreSQL/loopback and real same-host process-crash/scheduler tests passed · **Release:** Not ready

**Dependencies:** ROXI-03D–03E; Phase 05 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: docs/PROBE-EVIDENCE.md. PostgreSQL admission gate (max two global admitted runs, one per route), 60s execution deadline, 90s claim, 5m cooldown, 300 complete terminal groups, current-revision observed reachability in retained 24h window. New run history and availability CLI. Interrupted/configuration/superseded evidence is unknown, not downtime. 53 library + 5 database + 10 proxy registry tests passed; strict Clippy both builds. Local cancellation and two concurrent loopback runs tested in the original increment; actual process-kill and local scheduler callback acceptance completed on 2026-12-06. Multi-host, live network, deployed scheduler and full application regression remain open. ROXI-09A local positive TLS gate validated; live/API/UI gates remain open.

Use native Laravel Ticks, Scheduler, Queues, Cache, and Events where appropriate.

Record:

- [x] **ROXI-09B.01** Probe timestamps.
- [x] **ROXI-09B.02** Duration.
- [x] **ROXI-09B.03** Result.
- [x] **ROXI-09B.04** Failure classification.
- [x] **ROXI-09B.05** Destination.
- [x] **ROXI-09B.06** Route identity.
- [x] **ROXI-09B.07** Recent availability history.

Do not expose proxy passwords, account authorization keys, or sensitive routing credentials.

A successful connectivity probe must not be treated as proof of sustained transfer throughput.

**2026-12-06 — ROXI-09B local crash acceptance:** `scripts/qa-crash-local.sh --proxy-probe` exercises actual independent application processes and committed isolated PostgreSQL state. Actual SIGKILL, two global admissions, duplicate route rejection with one free slot, scheduler recovery after fixture lease expiry, unchanged cooldown and measured availability, unknown interrupted evidence, owner-scoped history, valid late resPQ rejection and successor token preservation all passed. PID 276326 compile failure (missing fixture import) corrected; PID 276754 initial case passed; PID 278130 exited 0 after two strengthened cases, 10 registry and 116 Grammers library tests. 127 distinct top-level tests, 129 passing executions, zero final failures; six successful child invocations and three intentional SIGKILLs. Rustfmt/shell syntax/diff checks passed. See [PROBE-EVIDENCE.md](PROBE-EVIDENCE.md). No production algorithm, migration, real account, actual environment, branch, worktree or commit/push changed. Deadlines advanced only in private DB; actual live scheduler deployment/multi-host/MTProto validation remains pending.

### Phase 9 local acceptance

**Validation:** PASS — local operator CLI, proxy diagnostics, durable scheduling and scoped security review. **Release:** Not ready. See [PHASE-09-ACCEPTANCE.md](PHASE-09-ACCEPTANCE.md).

2026-12-06 — Fixed two security gaps: Reqwest can accept a malformed proxy authority that its hyper-util matcher silently drops, permitting potential direct fallback; the client now requires an exact matching SOCKS5h intercept and credential bytes before construction. The pinned private route directory is revalidated at each read before file open and after reading. Added old-revision/foreign-owner ciphertext and CLI stdout/stderr redaction regressions. PID 296846 exited 0: 5 database, 12 registry, 1 private-cluster crash, 81 default library and 118 Grammers library tests passed (217 top-level executions, overlapping configurations; zero final failures; standalone subprocess fixtures ignored). Two successful child invocations and one intentional SIGKILL. Rustfmt, shell syntax and diff checks passed. Reproduce with scripts/qa-phase-09-local.sh. The new direct hyper-util dependency uses the existing locked version. No live network, actual environment, development migration, deployment, commit/push, branch or worktree change. Phase 23 full security review, live authenticated RPC/network, multi-host and deployed scheduler, administrative browser UI, operational egress and third-party logging audit remain release gates. Continue independent Phase 10 work.

---

## Phase 10 — Core File Manager

**Priority:** P0/P1.

Implement complete feature parity with the original file manager.

### ROXI-10A — Files and folders

**Task priority:** P0/P1.

**Implementation:** PostgreSQL catalog, owner-scoped metadata/bulk/purge APIs and interactive React/Inertia file manager · **Validation:** Authenticated Chromium-to-application E2E with private PostgreSQL and Telegram simulator passed; prior local backend/frontend tests passed · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** ROXI-10A.04 earlier split browser/backend evidence is recorded in [Stream D](parallel/STREAM-D.md). The single authenticated browser-to-application E2E is now accepted locally; see [FILE-MANAGER-E2E.md](FILE-MANAGER-E2E.md). Live Grammers/provider, deployed worker and production release gates remain open.

- [x] **ROXI-10A.01** Virtual nested folders (64-level bounded hierarchy; application cycle guard).
- [x] **ROXI-10A.02** Folder creation (owner-scoped POST and active sibling uniqueness).
- [x] **ROXI-10A.03** File listing (durable catalog and per-folder cursor API; React list and browser fixture validated).
- [x] **ROXI-10A.04** File upload (production-built React file input completes TUS creation, PATCH and resume against a loopback TUS fixture; owner-scoped Laravel HTTP-to-local-provider-simulator test passes. Live Grammers upload remains pending).
- [x] **ROXI-10A.05** File download (verified remote cache and HTTP GET/HEAD/ranges passed with simulator; Chromium confirms the prepared file download completes with the current catalog name and exact payload bytes. Live Grammers remains pending).
- [x] **ROXI-10A.06** Rename (file/folder metadata only).
- [x] **ROXI-10A.07** Move (file/folder metadata; owner/cycle/depth checks).
- [x] **ROXI-10A.08** Copy (same-owner file copy references immutable object; bounded recursive directory copy via bulk API).
- [x] **ROXI-10A.09** Bulk operations (atomic owner-scoped Move/Copy/Trash/Restore API; bounded recursive directory copy; multi-selection UI and folder picker connected).
- [x] **ROXI-10A.10** Trash (global and per-parent soft-delete views, active-parent visibility, original location, independent cursors, bulk restore and confirmed purge; local PostgreSQL/simulator and Chromium fixture accepted).
- [x] **ROXI-10A.11** Restore (including subtree and name-conflict checks).
- [x] **ROXI-10A.12** Permanent deletion (atomic catalog purge, last-reference fence, explicit Telegram deletion/absence settlement and local cache/spool reclamation tested; typed browser confirmation and read-only receipt view implemented; live QA and automatic destructive worker policy remain open).
- [x] **ROXI-10A.13** Breadcrumbs (bounded API and React breadcrumb navigation).
- [x] **ROXI-10A.14** Folder navigation (React/Inertia breadcrumbs, parent and folder links; local Chromium fixture passed).
- [x] **ROXI-10A.15** File selection (typed IDs, row/checkbox selection).
- [x] **ROXI-10A.16** Multi-selection (Ctrl/Command, Shift range, loaded-only cap 100 and bulk toolbar).
- [x] **ROXI-10A.17** Context menus (right-click, action button, keyboard invocation).
- [x] **ROXI-10A.18** Drag and drop (internal catalog move to folder/breadcrumb with confirmation; external files and populated folder trees queue through existing TUS with relative directories, bounded to 100 files, 1,000 entries and 32 levels; empty directories are skipped).
- [x] **ROXI-10A.19** Keyboard shortcuts (selection, navigation, rename, trash and confirmed purge; browser fixture tested).

2026-12-04: initial owner-scoped GET /files/verified projection of committed verified Telegram transfers. Fixed limit 50 and descending ID cursor use existing (user_id,state,id) index; decimal strings avoid JS precision loss; no remote locator/session identifiers in response, no-store, safe display-only filenames. Real HTTP-to-simulator test proves invisibility before completion, visibility after SHA-256 verification, guest/other-owner isolation and cursor behavior. Dedicated catalog tables, virtual folders, metadata editing, UI and download are not yet implemented. See docs/FILE-CATALOG.md.

2026-12-04: applied forward migration 2026_12_04_040000_create_file_catalog to roxi_storage; backfilled six matching verified transfers, no legacy rows imported. Native models and policies, owner-composite FKs, per-owner transaction locking, bounded recursion/depth, root/per-folder cursor, atomic verification/catalog INSERT, metadata-only rename/move/trash/restore, breadcrumb path. Five catalog tests, two simulator tests (including injected INSERT conflict and no-republish reconciliation), five DB tests passed. File IDs still equal transfer IDs; file duplicate names allowed, case-sensitive unique active sibling directories. Browser navigation/upload-to-folder, copy/blob identity separation, global trash, permanent deletion, download and multi-connection stress remain open. See docs/FILE-CATALOG.md. No commit.

2026-12-04: storage_objects migration preserves six existing file IDs and content references; independent identity for new file entries and same-owner copy. Atomic folder selection via Roxifile-Directory header and verified completion into that folder. Retained-source attachment streaming validates every part, supports GET/HEAD/206/416, 503 after cleanup. Real local simulator integration passed folder placement/owner checks, MIME, copy, range and corruption tests. React/Inertia Files/Index initial page, six catalog tests and TS/build passed; remote retrieval, browser upload/visual validation, folder copy, bulk, sharing and permanent deletion remain open. See docs/FILE-CATALOG.md. No commit.

2026-12-04: file manager Prepare download and durable status polling, shared verified remote cache across Copy entries. Download after spool cleanup proven using local TCP simulator; see docs/REMOTE-DOWNLOAD.md.

2026-12-04: atomic POST /files/bulk for mixed files and folders; 100 selected roots, 256 created entries per recursive copy, no overwrite, owner/policy checks and rollback under existing owner lock. Ten catalog tests and one targeted local simulator test passed; immutable-object copies did not republish. See docs/BULK-OPERATIONS.md. Multi-selection/toolbar/browser QA, concurrent upload snapshot semantics, idempotency and high-contention performance remain open. No schema change.

2026-12-04: bounded permanent catalog purge POST /files/purge, explicit confirmation, owner/reference fences and pending-provider-deletion listing. Last-reference intent is atomic, includes trashed references, prevents new reference/read/cache admission, protects unsettled upload targets, and preserves remote content and transfer receipts. 27 local tests passed; see docs/PERMANENT-DELETION.md. No live deletion or quota reclamation claimed. Provider settlement and local physical reclamation remain open; ROXI-10A.12 and ROXI-04B.08 stay unchecked.

2026-12-04: explicit telegram:settle-deletion worker (dispatch or read-only reconciliation), frozen locator, 180s claim, 30s RPC deadlines, one application dispatch, exact message absence required, no destructive retry, stable spool reader exclusion, verified-only reclamation and audit tombstone. 54 library + 5 database + 12 catalog + 6 targeted simulator tests passed (77). See docs/PERMANENT-DELETION.md. No live destructive test, process-kill/multi-host evidence, account-wide deletion pacing, automatic destructive scheduler, browser UI or full regression; release remains not ready.

2026-12-04: interactive File Manager, typed-ID bounded selection, mixed bulk toolbar, folder picker, context menus, internal drag/drop confirmation, keyboard shortcuts, English/Persian RTL and read-only deletion receipts. Seven frontend tests, application/test typecheck, targeted lint (0 warnings/errors), production build and Chromium production-asset mock API smoke passed. See docs/FILE-MANAGER-INTERACTION.md. No Rust/schema change; real authenticated E2E, physical gesture/cross-browser/visual QA, global trash and live remote download remain open. No commit.

2026-12-06: Global Trash local acceptance completed. Explicit trash_scope=all preserves existing per-parent endpoints; only actionable deleted roots with visible parents, original parent location, separate 50-entry file/folder cursors, existing mixed restore and confirmed purge. New partial indexes verified in isolated test DB; development migration pending. 14 catalog tests + 1 verified provider-simulator test + 40 frontend tests passed; typecheck, targeted lint/format, production build and Chromium mock-API browser smoke passed. See [GLOBAL-TRASH.md](GLOBAL-TRASH.md). Live provider, authenticated browser-to-app E2E and production-scale query performance remain open. No commit.

2026-12-06 — ROXI-10A Final Local Acceptance: actual Chromium login and production assets, actual Laravel HTTP process with isolated environment, private migrated PostgreSQL and loopback Telegram simulator. Browser-originated TUS upload (3 parts, 1 publication, exact SHA-256), source retirement, browser-triggered remote cache, exact saved bytes/name, rename/copy/move, mixed global trash/restore, guest/foreign denial, explicit purge and pending receipt, then controlled provider deletion/absence and cache reclamation (1 delete, zero reserved bytes). PID 346263 harness selector failure corrected; PID 347784 and PID 349222 passed full E2E, latter after fresh asset build with all 14 catalog tests, targeted lint/format and static checks. 15 distinct top-level tests, 16 successful executions, zero final failures. Reproduce with npm run build and scripts/qa-crash-local.sh --file-manager-e2e. See [FILE-MANAGER-E2E.md](FILE-MANAGER-E2E.md). Local acceptance PASS; release not ready (real provider, deployed scheduler/queue, production scale, cross-browser and independent security audit). No production algorithm or development migration changed. Continue ROXI-10B metadata acceptance.

### ROXI-10B — Metadata

**Task priority:** P0/P1.

**Implementation:** Verified metadata projection, owner-scoped custom JSONB metadata with revision and Properties UI, synchronized catalog revision/tags · **Validation:** Authenticated Chromium-to-application E2E and independent PostgreSQL contention passed · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [FILE-PROPERTIES.md](FILE-PROPERTIES.md) — local acceptance 2026-12-06; live provider, richer parity, encryption and independent audit pending. No commit.

- [x] **ROXI-10B.01** Filename (original verified entry name and independent editable display name).
- [x] **ROXI-10B.02** MIME type (conservative verified-byte signature or unknown fallback).
- [x] **ROXI-10B.03** Size (verified bytes, immutable object, decimal string).
- [x] **ROXI-10B.04** Extension (bounded suffix from display name, independent of MIME).
- [x] **ROXI-10B.05** Timestamps (file creation/update and content verification).
- [x] **ROXI-10B.06** Storage provider (Telegram projection).
- [x] **ROXI-10B.07** Storage connection (redacted registry ID, kind and state; not live health).
- [x] **ROXI-10B.08** Content checksum (verified immutable SHA-256).
- [x] **ROXI-10B.09** Encryption status (not_managed for current pipeline; Phase 14 encryption implementation remains open).
- [x] **ROXI-10B.10** Custom metadata (bounded per-entry JSONB map, revision-fenced replacement, independent copy snapshot).
- [x] **ROXI-10B.11** File properties (owner-scoped API and English/Persian React dialog; authenticated E2E and mock API browser smoke).

2026-12-04: immutable storage object plus independent file metadata, content-signature MIME verified after remote SHA-256, extension, size, timestamps and Telegram provider. Old six objects retain existing catalog name and unknown MIME. Storage connection UI, encryption state, custom metadata and full properties remain pending. See docs/FILE-CATALOG.md.

2026-12-04: GET properties, PATCH revision-fenced bounded metadata, redacted storage connection state, explicit not_managed encryption status, independent metadata snapshots on copies, EN/FA properties dialog. 18 backend tests, seven frontend tests, strict Clippy both builds, typecheck/lint/build and extended Chromium fixture passed. See docs/FILE-PROPERTIES.md. Phase 14 encryption, live authenticated E2E and full regression remain open. No commit.

2026-12-06 — ROXI-10B Final Local Acceptance: fixed stale loaded catalog revision/tags after Properties GET/reload/save. Extended actual Chromium/Laravel/private PostgreSQL/simulator E2E validates redacted verified properties, exact SHA-256, binary MIME fallback, UTF-8 limits, real conflict/reload, independent copy snapshot, immediate bulk set, atomic stale rejection, bulk remove and trashed read-only properties. PID 380240 exit 0: TypeScript, production build and E2E (12.89 s). PID 381520 exit 0: independent pool revision race (one winner), three targeted simulator regressions (including recognized signature MIME), 14 catalog + 40 frontend tests, existing Chromium fixture and targeted lint/format/static checks. 59 distinct top-level tests, zero final failures, plus mock browser smoke. See FILE-PROPERTIES.md. Local PASS; no live provider/deployed worker, full encryption, dedicated tag filters or independent audit claimed. No migration or commit. Continue ROXI-10C.06 document-format scope and preview acceptance.

### ROXI-10C — Preview

**Task priority:** P0/P1.

**Implementation:** Verified inline media, bounded text, dedicated PDF.js canvas and six bounded Office/OpenDocument formats · **Validation:** Authenticated local media/PDF/text and document E2E, core lifecycle and targeted regressions passed · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: docs/FILE-PREVIEW.md; 76 backend + 7 frontend tests, strict Clippy both builds, typecheck/lint/build and loopback Chromium PNG/WAV/MP4/text and PDF sandbox-element checks passed. Stream A: actual PDF rendering/navigation/zoom and inert DOCX/ODT fixtures passed; see docs/parallel/STREAM-A.md. Other document formats, authenticated E2E and full security/regression remain open. PDF.js pinned; no commit.

Support existing preview capabilities for:

- [x] **ROXI-10C.01** Images (signature JPEG/PNG/GIF/WebP/AVIF, bounded size; Chromium PNG fixture decoded).
- [x] **ROXI-10C.02** Audio (ID3 MP3, FLAC/WAV/Ogg native controls; WAV fixture loaded).
- [x] **ROXI-10C.03** Video (MP4 Range streaming, native controls; synthetic MP4 metadata loaded).
- [x] **ROXI-10C.04** PDF (bounded dedicated-worker canvas viewer; two-page Chromium rendering/navigation/zoom passed; release audit pending).
- [x] **ROXI-10C.05** Text (bounded UTF-8 JSON, inert React rendering; HTML/script-shaped text tested).
- [x] **ROXI-10C.06** Supported document formats (bounded DOCX/ODT text, XLSX/ODS cell values, PPTX/ODP slide text; actual authenticated document E2E accepted locally; rich rendering and legacy binary compatibility excluded from local scope).

Implement safe HTTP response headers and MIME handling.

Prevent unsafe active content from executing in the application's trusted origin.

2026-12-06 — ROXI-10C.06 local acceptance: six bounded document formats, one ZIP index, exact member allowlist, namespace/body checks, CRC and bounded decompression, 32 parts/8 MiB cumulative XML, depth/output/node limits and macro/script/entity rejection. PHP reference has no Office renderer; Rust text/value extraction extends it. PID 406729: real authenticated document E2E 15 synthetic fixtures (6 rendered, 9 rejected), core file/metadata E2E, 41 frontend tests, TypeScript, build and expanded Chromium mock smoke passed. PID 411602: lint/format/static checks exit 0 after correcting fixture Node types and documenting sanitizer regex. See FILE-PREVIEW.md. 6/6 local checklist, not Production release. No external viewer, new dependency or migration. Live provider, full authenticated media/PDF/text E2E, legacy codecs, rich Office fidelity, cross-browser and independent security/resource audit remain open. No commit. Next: ROXI-10C final media/PDF/text acceptance.

2026-12-06 — ROXI-10C Final Local Acceptance: real authenticated Chromium/Laravel/private PostgreSQL/simulator media E2E, seven files (five rendered, two rejected), native WAV/H.264 MP4 play/pause/seek and HTTP 206, exact cross-part/closed/open/suffix ranges, invalid 416, actual PDF page pixels/zoom, inert text, MIME and response headers, owner checks. Retired MP4 source returns expected 503 without cache admission; explicit Prepare preview then controlled remote-cache fill and playback. PID 421874 passed; PID 423191 exit 0: fresh build, three authenticated E2E suites, three backend preview regressions, 41 frontend tests (47 distinct passing top-level tests), Chromium fixture and static checks. See [FILE-PREVIEW.md](FILE-PREVIEW.md). Local PASS; no production logic/dependencies/migration changed. WebM/other codec coverage, live Telegram, deployed workers, network/scale, cross-browser and independent security/resource audit remain release gates. Continue ROXI-10D.05 encryption restrictions with dependency gates respected. No commit.

### ROXI-10D — File operations

**Task priority:** P0/P1.

**Implementation:** Partial local candidate · **Validation:** Local browser, isolated PostgreSQL/simulator and two-connection race passed · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Stream A audit and implementation: docs/parallel/STREAM-A.md; no commit; dependency gates and release regression pending.

Ensure operations preserve:

- [x] **ROXI-10D.01** Ownership (owner isolation and immutable owner constraints tested).
- [x] **ROXI-10D.02** Authorization (guest/foreign/hidden/trashed checks tested; sharing/encryption gates remain).
- [x] **ROXI-10D.03** Folder hierarchy (bounded depth, cycle prevention, opposing concurrent moves and rollback tested).
- [x] **ROXI-10D.04** Storage identity (immutable DB guards, shared-reference copy and deletion receipt regression passed).
- [ ] **ROXI-10D.05** Encryption restrictions (ordinary-catalog admission fence implemented and locally tested for both protected staging modes; full encrypted-file operations/key-domain policy blocked on Phase 14 and sharing dependencies).
- [ ] **ROXI-10D.06** Sharing restrictions (owner-only source/destination, mixed-selection, version, receipt and reference boundaries locally accepted; actual grants/workspace ACLs, revocation and recipient copy remain Phase 15 dependent).
- [x] **ROXI-10D.07** Metadata consistency (independent snapshots, revision fences, atomic bulk changes and concurrent write test passed).
- [x] **ROXI-10D.08** Quota accounting (per-owner durable bound-transfer admission, unique-object/version/reference accounting, independent temporary budget, verified reclamation and owner-only logical usage report locally accepted; per-connection caps, administration, full protected/sharing and production gates pending).

Use transactions and workflows where appropriate.

2026-12-06 — ROXI-10D.05 partial local acceptance: generated eligibility markers and composite PostgreSQL FK prevent protected transfer materialization as an ordinary storage object and reverse registration of referenced transfers. Normal completion explicitly excludes protected_header. Both contents/contents_and_metadata modes exercised; registered and checksum-verified staging rejected by ordinary catalog APIs/DB, listings and search empty, cancellation/cleanup preserved. PID 441962: 31 TUS + 14 catalog + 1 metadata simulator + 1 protected restart + 1 authenticated ordinary File Manager E2E = 48 distinct passes, zero failures, one unrelated opt-in Redis test ignored; fmt/diff passed. See PROTECTED-UPLOADS.md. No production migration or release claim. Full protected catalog/key-domain operations remain Phase 14 dependent. Next: ROXI-10D.06 sharing restrictions (respect dependency gates).

2026-12-06 — ROXI-10D.06 partial local acceptance: read-only PHP share/workspace/recipient-copy audit and two-owner isolated simulator test with equal SHA-256, independent verified objects. Foreign reads/cache controls, mixed roots/destinations, versions/metadata/purge, receipt replay/cutover, TUS placement and direct cross-owner references rejected; no new publication/deletion, quota or metadata change from denied requests. Same-owner alias and own download succeed. PID 473779 fixture spool mismatch corrected; PID 475467 passed. PID 476245 exit 0: 14 catalog + 7 simulator + 1 independent connection contention + 1 private search discovery = 23 distinct passes, zero final failures, fmt/diff passed. See [SHARING-BOUNDARY.md](SHARING-BOUNDARY.md). No production algorithm/schema change. Actual share grants, ACL/revocation and recipient save require Phase 15 (encrypted Phase 14); .06 remains partial. Next: ROXI-10D.08 quota accounting.

2026-12-06 — ROXI-10D.08 local acceptance: migration 2026_12_06_000006_storage_quota_accounting, owner-persisted 10 GiB initial configurable cap, PostgreSQL binding admission/charge view, private GET /files/quota with decimal durable/logical totals. Ordinary/protected HTTP 507 rolls back reservation; aliases/versions do not double charge; independent equal bytes charge separately; trash/purge retain until verified reclamation, cancellation until safe cleanup, cache/repair independent. PID 511717 initial fixture compile error (CacheTick) corrected; PID 512467 passed lifecycle and two-pool race; PID 515539 exit 0: 32 TUS + 17 spool + 34 provider + 14 catalog + 11 simulator + 3 private cluster/restart/browser = 111 distinct passes, zero final failures, one unrelated opt-in Redis ignored; static checks passed. See [STORAGE-QUOTA.md](STORAGE-QUOTA.md). 6/8 local checklist; .05/.06 remain dependent on Phases 14/15. No development migration or commit. Next: ROXI-10E local advanced-file-feature acceptance (versioning, favorites, duplicate detection, OPFS, reconciliation and recovery); release gates remain open.

### ROXI-10E — Advanced file features

**Task priority:** P0/P1.

**Implementation:** Partial local candidate · **Validation:** Local browser, isolated PostgreSQL/simulator and two-connection race passed · **Release:** Not ready

**Dependencies:** Phases 02, 04–08 (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Stream A audit and implementation: docs/parallel/STREAM-A.md; no commit; dependency gates and release regression pending.

Implemented additionally: recent additions, dedicated bounded description and basic comma-separated labels on revision-fenced custom metadata; normalized taxonomy and exact-tag queries belong to Phase 12. See Stream A evidence.

Implement or retain roadmap coverage for:

- [x] **ROXI-10E.01** File versioning (immutable snapshots, revision-fenced append/restore, historical reference/deletion protection, pinned current streaming and EN/FA history UI; 79 backend, 15 frontend and two Chromium fixture tests passed; retention, live QA and dependent feature gates open; see docs/FILE-VERSIONING.md).
- [x] **ROXI-10E.02** Duplicate detection (visible owner-scoped verified SHA-256 + size, including logical copies; no deduplication).
- [x] **ROXI-10E.03** Favorites (owner-scoped marker and global view; browser and simulator passed).
- [x] **ROXI-10E.04** Stars (same personal marker as favorites; browser and simulator passed).
- [x] **ROXI-10E.05** Pins (local candidate: version-bound OPFS pin/unpin, verified local export, account budgets and Web Locks; Chromium OPFS and disconnected Blob tests passed; restart, cross-tab/account, Firefox and release security gates open; see docs/OFFLINE-STORAGE.md).
- [x] **ROXI-10E.06** Bulk metadata updates (bounded revision-fenced set/remove, atomic rollback, browser and PostgreSQL passed).
- [x] **ROXI-10E.07** Storage reconciliation (local catalog, bounded remote and locked physical/ledger audits, opt-in durable history, deduplicated incidents and conservative manual recovery policy; 17 isolated tests passed; live provider, further concurrency/fault and performance release gates open; see docs/STORAGE-RECONCILIATION.md).
- [x] **ROXI-10E.08** File recovery (local candidate: trash/version restore, verified missing/corrupt-source reconstruction, quota-accounted quarantine, explicit retention/release, offline abandoned-repair settlement and generation-fenced repeat repairs; 14 generation/regression tests passed; prior isolated filesystem SIGKILL passed; full transaction crash, multihost and live QA remain release gates; deployment backup/restore belongs to ROXI-26E; see docs/FILE-RECOVERY.md).

---

## Phase 11 — Transfer Manager UI

**Priority:** P0/P1.

Reimplement the existing transfer manager in React.

Preserve all completed and planned FILE-10E functionality.

### ROXI-11A — Transfer panel

**Task priority:** P0/P1.

**Implementation:** Partial candidate · **Validation:** Targeted tests passed; release gates pending · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md). Uncommitted shared-checkout work; remaining validation and limitations documented there.

- [x] **ROXI-11A.01** Compact interface.
- [x] **ROXI-11A.02** Collapsible panel.
- [x] **ROXI-11A.03** Responsive layout.
- [x] **ROXI-11A.04** Desktop and mobile support.
- [x] **ROXI-11A.05** Light and dark themes.
- [x] **ROXI-11A.06** Persian and English.
- [x] **ROXI-11A.07** RTL and LTR.

Separate:

- [x] **ROXI-11A.08** Active transfers.
- [x] **ROXI-11A.09** Queued transfers.
- [x] **ROXI-11A.10** Completed transfers.
- [x] **ROXI-11A.11** Failed transfers.
- [x] **ROXI-11A.12** Cancelled transfers.

### ROXI-11B — Dual progress monitoring

**Task priority:** P0/P1.

**Implementation:** Partial candidate · **Validation:** Targeted tests passed; release gates pending · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md). Uncommitted shared-checkout work; remaining validation and limitations documented there.

Display independently:

- [x] **ROXI-11B.01** Browser upload progress.
- [x] **ROXI-11B.02** Telegram upload progress.
- [x] **ROXI-11B.03** Browser upload speed (Chromium fixture verifies positive observed ingress throughput).
- [x] **ROXI-11B.04** Telegram upload speed (Chromium fixture verifies positive observed Telegram-confirmed throughput).
- [x] **ROXI-11B.05** Confirmed bytes.
- [x] **ROXI-11B.06** Backlog size.
- [x] **ROXI-11B.07** ETA (separate ingress and forwarding estimates appear after two positive snapshot intervals; bounded synthetic browser fixture).
- [x] **ROXI-11B.08** Retry countdown (Chromium fixture confirms the displayed retry seconds decrease on refresh).
- [x] **ROXI-11B.09** Active part count.
- [x] **ROXI-11B.10** Configured concurrency.
- [x] **ROXI-11B.11** Effective concurrency (upload/download local implementation, development migrations, controlled benchmarks and Chromium validated; live successful Telegram round-trip remains blocked by proxy timeout).
- [x] **ROXI-11B.12** Transfer state.
- [x] **ROXI-11B.13** Verification state.
- [x] **ROXI-11B.14** Browser download stage telemetry: design and validate a bounded, owner-scoped measured download path that reports real browser-received bytes where supported, with honest native-download fallback, no fake completion, no unbounded memory buffering, and exact cancellation/retry semantics. Use existing DualProgress second layer when actual measurements exist; do not infer browser receipt from server/cache completion. UI foundation already implemented in ROXI-UX-07.

2026-12-06 — ROXI-11B.11 local completion: real upload worker admission observation in transfers/services/engine/durable/pipeline/monitoring.rs, using the existing GET /transfers/status owner-scoped projection and compact bilingual Transfer Details component. Configured width remains the persisted transfer window; worker cap, adaptive target, requested width, granted intermediate connection/account/DC/global permits and actual admitted parts are distinct. A capacity rejection records zero effective width and the actual limiting scope; a scope not reached is null. Effective width is the last observed batch size, not instantaneous RPC count; unacknowledged current-lease claims remain separately measured, including zero. Adaptive reasons come from actual controller input/feedback and permit acquisition. Experimental music pressure, disabled/fixed mode, active cap 2 and at-risk cap 1 are reported from worker decisions, and drained batch goodput is calculated from durably acknowledged bytes and elapsed dispatch time, not inferred music-caused speed loss. Observations are bounded best-effort PostgreSQL row updates with 250ms timeouts, current generation/fence/owner guards and a 60-second status freshness bound; stale/absent data stays unavailable, terminal uploads are excluded, no history or private provider credentials added. No dispatch limit, adaptive decision algorithm, authorization, retry or lease semantics intentionally changed. Upload engine only: download cache does not use this multipart adaptive policy and receives no invented concurrency metrics.

Evidence: final cargo check with grammers-client passed; transfer_status 1/1; effective_concurrency_reports_real_admission_and_expires 1/1 (owner isolation, fixed/adaptive, actual admission, four grants, measured bytes, stale/generation rejection); private Redis playback pressure fixture 1/1 (actual cap 2 then 1, ACK bytes, expiry and outage); adaptive controller unit tests 12/12; disposable PostgreSQL cross-process global/account/connection/DC tests 4/4 (real zero admission and limiting reason, isolation and SIGKILL recovery), total 19 passing Rust tests. First Account assertion incorrectly required the account reason to be first despite an earlier partial connection grant; changed the test to check reason membership and reran all remaining scope tests successfully. TypeScript, scoped Vite Plus lint (zero warnings/errors), 60/60 frontend tests, production build and full Chromium transfer-manager fixture passed (PID 1061366; verifies new effective/adaptive/music/scope and measured-batch fields plus existing upload/download, recovery, RTL and theme behavior). Rust evidence /tmp/roxifile-11b11-final-rust.log (initial assertion failure recorded) and /tmp/roxifile-11b11-scoped-rerun.log (account/connection/DC pass); frontend evidence /tmp/roxifile-11b11-final-frontend.log. Migration 2026_12_06_000007_upload_concurrency_observation verified by isolated test databases; local roxi_storage migrate:status confirms pending, along with older unrelated migrations; no development or production migration applied. No live Telegram, causal music A/B benchmark, monitoring overhead benchmark or full release suite; no commit/push.


2026-12-06 — ROXI-11B.11 follow-up: Download cache now persists bounded owner/object/fence-guarded actual read batch width, configured worker width, dispatched/drained state and measured contiguous committed-byte goodput (60-second freshness; paused, cancelled, stale or absent observations unavailable). Transfer Manager shows read width, remaining-chunk reduction and honest not-applicable multipart upload claims, adaptive/music and scoped upload permits. Shared ROXIFILE_TRANSFER_CONCURRENCY_MONITORING defaults true and gates best-effort writes only, not admission. Added 000008 download observation migration. Previous 21 pending migrations (including 000007) applied to local roxi_storage in batch 23 after backup and checking zero live leases; 000008 applied in batch 24 after separate backup. Backups retained privately under ~/.local/state/roxifile-qa-backups/. No production DB touched.
Evidence: /tmp/roxifile-11b11-follow-bench.log: 12/12 focused executions passed (three engine/API regressions, six monitoring AB trials, three music trials). Upload monitoring fixed width 4, 8 MiB, simulator 25 ms delay: enabled 1578.096/1436.641/1777.504 ms, mean 1597.414 ms, aggregate 5.008 MiB/s; disabled 1786.759/1525.233/1993.447 ms, mean 1768.480 ms, aggregate 4.524 MiB/s. No added latency observed in this small sample; variability precludes claiming a speedup or a general overhead bound. Music: actual Redis feedback with 50 ms simulator, 2 MiB per state, three trials each: idle 634.228/594.324/741.966 ms (mean 656.839, aggregate 3.045 MiB/s, width 2); active 465.373/840.804/611.476 ms (mean 639.218, aggregate 3.129 MiB/s, width 2); at risk 863.648/823.092/1037.434 ms (mean 908.058, aggregate 2.203 MiB/s, width 1). Observed at-risk goodput reduction 27.67% relative to idle; active and idle both admitted width 2, no established active slowdown. Synthetic pressure, fixed order, small sample; not an actual audio playback quality or universal internet-speed measurement. Additional controlled AB acceptance: /tmp/roxifile-11b11-download-overhead.log, six successful executions, each with a fresh 8 MiB upload, verified publication, retirement of only the simulator fixture, four cache-read batches at width 4, full-cache SHA-256 verification, and presence/absence of actual observations as configured. Upload repeat: ON 1264.321/1200.463/1329.547 ms (mean 1264.777, aggregate 6.325 MiB/s); OFF 1217.636/1086.051/1280.730 ms (mean 1194.806, aggregate 6.696 MiB/s); observed elapsed change +5.86%. Download cache: ON 2304.797/2440.771/2099.695 ms (mean 2281.754, aggregate 3.506 MiB/s); OFF 2313.196/2682.717/2407.606 ms (mean 2467.840, aggregate 3.242 MiB/s); observed elapsed change -7.54%. Small sample, no general overhead bound or causal speedup; both engines now measured.
Frontend /tmp/roxifile-11b11-follow-frontend.log: typecheck, scoped lint 0 warnings/errors, 60/60 tests, production build and Chromium (PID 1108223) passed including download concurrency details and existing transfer behavior. Grammers-enabled build PID 1107703 exit 0; domain layout, fmt and diff checks passed.
Live QA: initial attempt rejected by persisted spool root identity mismatch before creating a transfer. Local Btrfs device number changed 56 to 54 with unchanged inode 18732755; no assumption of identity based on inode alone. One-off supervised local QA-only recovery under PostgreSQL exclusive table locks, no other client connection, zero active leases/caches/repairs/deletion requests, exact six completed QA objects and no other data files: exclusive locks on all 92 existing lock files, verified private ownership/modes/no symlinks, 23 acknowledged part hashes and all six complete object SHA-256 values (11,534,353 bytes), compared exact old budget identity and limits, changed only root_identity 56:18732755 -> 54:18732755 atomically. No file deleted, no general root guard bypass, no other DB or user. This does not implement general disaster-recovery root rebinding.
New bounded local CLI telegram:roxi-bench USER SESSION --confirm --verify-cache publishes one 2 MiB synthetic fixture, validates upload observations, retires only that fresh verified fixture source, rebuilds its cache from Telegram with width 4, verifies full SHA-256 and real download observations. It preserves all existing objects and remote messages. Actual run /tmp/roxifile-11b11-follow-live-qa-rebound.log PID 1115147 exit 1: authorized QA session 1, DC4, transfer 7; both ingress chunks committed (2097152 bytes), four genuine part RPC starts within 8 ms; all four timed out at about 30 s. Persisted effective=4 with all four permit scopes granted 4; measured_batch acknowledged_bytes=0, elapsed_ms=30051, bytes_per_second=0. DB state paused, retry_class proxy, retained source, four unresolved unacknowledged claims, no ingress/worker/session lease, session remains authorized. No publication or cache rebuild; do not replay unresolved claims or bypass QA eligibility. An independent subsequent real read-only telegram:audit-storage 1 1 [configured API ID] 1 --full on the same configured proxy passed: PID 1133137 exit 0 (11.62 s), ContentMatches for previously verified QA object 1, no repair, no upload/deletion. This establishes live read/full digest verification, not the new download-cache concurrency path. Live successful new round-trip remains open pending supervised proxy recovery and ambiguity resolution. No commit/push.

2026-12-06 — ROXI-11B.14 local completion: measured browser delivery from the existing ready, owner-scoped object-pinned Transfer Manager download row. Explicit Download with progress invokes a supported secure-context Save File Picker directly from the user gesture, then rechecks authenticated owner using GET /files/offline-owner; streams the existing GET /files/{id}/download?object={object_id} attachment into a writable file with backpressure (no whole-file Blob/ArrayBuffer or persisted handles). Exact decimal-string identity and byte length, HTTP 200 attachment, octet-stream, Content-Length and identity encoding are checked; redirects, short/excess body, permission/disk/close failures fail closed. Browser bytes are counted after writes; shared DualProgress light layer remains confirmed Telegram cache and dark layer measures actual browser bytes. Saved state requires full byte count, fresh owner recheck and successful writable close. Cancellation before commit aborts reader/writer; retry is explicit from byte zero. One active measured download per tab, at most 20 in-memory records, no cross-tab file-handle persistence; cleared/aborted on owner changes, authorization failure, logout/offline scope invalidation, pagehide and shell teardown. Scope change during the already-started final close cannot roll back the committed destination; no success published for an invalidated owner. Existing native download link and File Manager/preview native attachment links remain unchanged and untracked; unsupported browsers retain the native path. No new Rust endpoints/schema or changes to transfer engine. No arbitrary-size browser memory buffering; actual resource usage/large-file benchmarks and native OS chooser across platforms remain release QA.

Evidence: TypeScript, scoped Vite Plus lint (zero warnings/errors), 50/50 frontend tests including six added measured-download tests, and production build passed (PID 679981, exit 0). Dedicated built-asset Chromium fixture PID 681678 exit 0 (62.92s): real Chromium OPFS writable stream using a mocked OS picker, staged real HTTP response, verified 100% first and 50% second overlapping fills, picker cancel with zero attachment requests, cancelled write preserving existing destination, retry from zero with exact saved content, owner mismatch before close, scope invalidation, existing upload/recovery/notifications/theme/RTL regression. Screenshot /tmp/roxifile-download-dual-progress-681678.png (measured 50%). Full production file-manager fixture PID 684483 exit 0 (25.69s): existing native browser download bytes/filename, catalog, search, account, OPFS, preview and RTL regression. Initial full regression exposed asynchronous selection/context-menu test timing; wait for enabled Move action added; rerun passed. OS save dialog itself and live Telegram/network throughput were not exercised; Firefox/native downloads intentionally report no second-stage telemetry. No commit/push.

### ROXI-11C — Transfer controls

**Task priority:** P0/P1.

**Implementation:** Partial candidate · **Validation:** Targeted tests passed; release gates pending · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md). Uncommitted shared-checkout work; remaining validation and limitations documented there.

Support:

- [x] **ROXI-11C.01** Pause.
- [x] **ROXI-11C.02** Resume.
- [x] **ROXI-11C.03** Cancel.
- [x] **ROXI-11C.04** Retry (failed browser ingress can be retried after transient transport/status exhaustion on the same TUS URL, only when the source fingerprint still matches and the server transfer remains active; authorization, protocol, identity, expired and terminal server failures are excluded).
- [x] **ROXI-11C.05** Queue management.
- [x] **ROXI-11C.06** Safe cancellation outcomes.
- [x] **ROXI-11C.07** Manual recovery.
- [x] **ROXI-11C.08** Transfer details (owner-scoped transfer ID, browser client ID, source fingerprint, destination directory ID and retry class in an expandable per-transfer disclosure).
- [x] **ROXI-11C.09** Completed transfer history (owner-scoped 50-row keyset pages for completed TUS uploads, ordered by verified completion time, with a lazy load-more UI).

Distinguish pausing browser ingress from stopping downstream Telegram transfer work.

Expose only actions that the backend can safely perform.

### ROXI-11D — Real-time updates

**Task priority:** P0/P1.

**Implementation:** Partial candidate · **Validation:** Targeted tests passed; release gates pending · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md). Uncommitted shared-checkout work; remaining validation and limitations documented there.

Use native Laravel broadcasting and Reverb when suitable.

Use Laravel Echo in React.

Coalesce high-frequency progress events.

Do not broadcast an event for every tiny byte range.

Implement reconnect and state resynchronization.

The WebSocket channel must not be the authoritative transfer state.

Use authenticated snapshots to recover after disconnect.

### ROXI-11E — Notifications

**Task priority:** P0/P1.

**Implementation:** Partial candidate · **Validation:** Targeted tests passed; release gates pending · **Release:** Not ready

**Dependencies:** Phases 05–08; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md). Uncommitted shared-checkout work; remaining validation and limitations documented there.

- [x] **ROXI-11E.01** Completion notifications (verified completion creates in-app and opted-in browser notifications).
- [x] **ROXI-11E.02** Failure notifications (failure creates in-app and opted-in browser notifications).
- [x] **ROXI-11E.03** Retry status (entering retry state creates one in-app and opted-in browser notice, deduplicated by transfer/state).
- [x] **ROXI-11E.04** Browser notifications where permitted (explicit opt-in, browser permission, owner-scoped preference, hidden-tab delivery).
- [x] **ROXI-11E.05** Notification deduplication (Chromium fixture confirms completion and failure transitions each notify once).

---

## Phase 12 — Tags, Smart Folders and Search

**Priority:** P1.

Preserve existing advanced organization features.

### ROXI-12A — Tags

**Task priority:** P1.

**Implementation:** Candidate complete (Tag Explorer UI + owner-scoped tag API/search rules + file/folder/music/playlist tags) · **Validation:** Rust integration tests + production Chromium suite pass; release benchmarks/live checks pending · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000001_create_discovery_tags.rs`, `database/migrations/2026_12_07_000005_create_media_library.rs`, `database/migrations/2026_12_07_000006_create_media_playlists.rs`, `src/domains/discovery/dto/tags.rs`, `src/domains/discovery/dto/search.rs`, `src/domains/discovery/actions/tags.rs`, `src/domains/discovery/http/handlers/tags.rs`, `src/domains/discovery/queries/search.sql`, `src/domains/media/actions/{library.rs,playlists.rs}`, `src/routes/web.rs`, `resources/js/pages/Tags/Index.tsx`, `resources/js/pages/Search/Index.tsx`, `resources/js/components/search/ConditionEditor.tsx`, `tests/discovery_tags.rs`, `tests/media_library.rs`, `tests/media_playlists.rs`, `tests/frontend/file-manager-browser.mjs`. Verified `cargo test --locked --offline --test discovery_tags` (4/4), `cargo test --locked --offline --test media_library` (2/2), `cargo test --locked --offline --test media_playlists` (3/3), `cargo test --locked --offline --test file_catalog` (14/14), `npm run types:check`, `npm run test:frontend` (81/81), `npm run build`, `npm run test:browser`, `bash scripts/check-domain-layout.sh`, `cargo fmt --all --check`, and `cargo clippy --locked --offline --all-targets -- -D warnings`. Release benchmarks and live checks remain open.

- [x] **ROXI-12A.01** File tags (owner-scoped labels are visible on verified file rows and in properties; assignment remains the revision-fenced metadata editor).
- [x] **ROXI-12A.02** Folder tags.
- [x] **ROXI-12A.03** Music tags.
- [x] **ROXI-12A.04** Playlist tags.
- [x] **ROXI-12A.05** Tag categories.
- [x] **ROXI-12A.06** Tag hierarchy.
- [x] **ROXI-12A.07** Aliases.
- [x] **ROXI-12A.08** Tag merging.
- [x] **ROXI-12A.09** Bulk assignment.
- [x] **ROXI-12A.10** Bulk removal.
- [x] **ROXI-12A.11** Tag Explorer.
- [x] **ROXI-12A.12** Duplicate cleanup.
- [x] **ROXI-12A.13** AND/OR/NOT matching.

### ROXI-12B — Smart folders

**Task priority:** P1.

**Implementation:** Candidate complete (saved views, smart folders, nested AND/OR/NOT builder, metadata/tag/date/size/storage filters) · **Validation:** Targeted private PostgreSQL, TypeScript, and Chromium browser checks pass; live/release gates pending · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream C evidence and contracts](parallel/STREAM-C.md), `resources/js/components/search/ConditionEditor.tsx`, `resources/js/pages/Search/Index.tsx`, `tests/discovery_tags.rs`, and `tests/frontend/file-manager-browser.mjs`. PostgreSQL-native owner-scoped queries plus `Condition::Tag` (`Has tag` / `Does not have tag`) and advanced tag filter controls verified locally; release review pending.

- [x] **ROXI-12B.01** Saved conditions.
- [x] **ROXI-12B.02** Dynamic folder contents.
- [x] **ROXI-12B.03** Advanced query builder.
- [x] **ROXI-12B.04** Reusable saved searches.
- [x] **ROXI-12B.05** Nested conditions.
- [x] **ROXI-12B.06** Metadata filters.
- [x] **ROXI-12B.07** Tag filters.
- [x] **ROXI-12B.08** Date filters.
- [x] **ROXI-12B.09** File size filters.
- [x] **ROXI-12B.10** Storage filters.

### ROXI-12C — Search

**Task priority:** P1.

**Implementation:** In progress (candidate) · **Validation:** Targeted private PostgreSQL / TypeScript passed; browser and release gates pending · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream C evidence and contracts](parallel/STREAM-C.md). PostgreSQL-native owner-scoped candidate; isolated integration and query plans recorded. No shared DB migration or commit; tags, browser and release review pending.

Prefer native Laravel Search where appropriate.

Use PostgreSQL capabilities for:

- [x] **ROXI-12C.01** Filename search.
- [x] **ROXI-12C.02** Fuzzy search.
- [x] **ROXI-12C.03** Trigram indexing.
- [x] **ROXI-12C.04** Full-text search.
- [x] **ROXI-12C.05** Metadata filtering.
- [x] **ROXI-12C.06** Tag queries.
- [x] **ROXI-12C.07** Music search.

Use pgvector for semantic search when implemented.

Avoid introducing a separate search service without measured need.

### ROXI-12D — Protected metadata

**Task priority:** P1.

**Implementation:** Candidate complete for search boundaries (SQL fence + `stripProtectedPredicatesForServer` + client-side `protected-metadata-search`; Phase 14 encrypted catalog/key UI remains open) · **Validation:** Rust + TypeScript unit tests pass · **Release:** Not ready

**Dependencies:** Phase 10; ROXI-17D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/discovery/queries/search.sql`, `tests/protected_metadata_discovery.rs`, `resources/js/lib/protected-metadata-search.ts`, `tests/frontend/protected-metadata-search.test.ts`. Verified server search fence rejects encrypted promotion and leaks zero protected filenames/metadata/tags, `encryption: "encrypted"` fails closed with 422, and client-side search preserves normalized text, range, metadata, and AND/OR/NOT tag semantics. Phase 14 end-to-end client key derivation and protected catalog view remain open.

Ensure encrypted metadata is not exposed through server-side indexing, search, logs, or analytics.

Preserve client-side search semantics for metadata that the server is not authorized to decrypt.

---

## Phase 13 — Offline Storage and Browser Filesystem

**Priority:** P1.

Reuse existing framework-independent TypeScript modules whenever safe and practical.

Do not rewrite tested browser infrastructure solely because the UI is changing from Vue to React.

### ROXI-13A — Browser storage architecture

**Task priority:** P1.

**Implementation:** Package 1 wired (`offline-pins`, `offline-files`, `offline-storage-arch`, `StorageSettings` unified prefs + real `Clear on sign-out`, OPFS primary with automatic IndexedDB fallback, `OfflineCatalogStore`) · **Validation:** Unit tests + Chromium production checks pass; Firefox/multi-browser E2E open · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/offline-pins.ts`, `resources/js/lib/offline-storage-arch.ts`, `resources/js/components/account/StorageSettings.tsx`, `tests/frontend/offline-storage-arch.test.ts`. Verified capability matrix across Chromium/Firefox/insecure environments, account-scoped catalog isolation, mixed driver routing, and preference driver availability enforcement. Multi-browser Firefox E2E and browser-restart acceptance gates remain open.

Support:

- [x] **ROXI-13A.01** OPFS (initial account/version-bound offline pin driver, real Chromium fixture passed; see docs/OFFLINE-STORAGE.md).
- [x] **ROXI-13A.02** IndexedDB.
- [x] **ROXI-13A.03** File System Access API.
- [x] **ROXI-13A.04** Browser storage capability detection (secure context, OPFS writable stream, IndexedDB, File System Access picker, quota estimate/persist, Web Locks and WebCrypto checks; unsupported-browser fallback unit-tested).
- [x] **ROXI-13A.05** Local filesystem drivers.
- [x] **ROXI-13A.06** Mixed storage drivers.
- [x] **ROXI-13A.07** Offline catalogs.
- [x] **ROXI-13A.08** Storage preferences.

### ROXI-13B — Offline file operations

**Task priority:** P1.

**Implementation:** Package 1 wired for Files (`offline-files`, single-click auto-prepare `OfflinePins`, dedicated `/offline` manager with direct verified preview, Files row badges); Package 2 Music/Gallery offline UI and restart E2E remain open · **Validation:** Unit + OPFS Chromium checks pass; restart E2E open · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/offline-pins.ts`, `resources/js/lib/offline-storage-arch.ts`, `resources/js/lib/media-player-engine.ts`, `resources/js/lib/tus-offline-recovery.ts`, `tests/frontend/offline-storage-arch.test.ts`, `tests/frontend/tus-offline-recovery.test.ts`, `tests/frontend/media-player-engine.test.ts`. Verified per-version pin/unpin, export SHA-256 verification, offline audio SHA-256 caching/playback resolution, budget admission, and selective sync planner; offline shell and restart gates remain open.

- [x] **ROXI-13B.01** Download for offline access (bounded version-pinned attachment stream into OPFS, exact hash verification; Chromium fixture passed).
- [x] **ROXI-13B.02** Offline file availability (authenticated `/offline` manager + zero-PII static `/offline-shell` + direct verified offline preview & disconnected Blob export implemented; persistent browser-restart validation pending).
- [x] **ROXI-13B.03** Offline media playback.
- [x] **ROXI-13B.04** File verification (incremental SHA-256 at pin and export; identity/hash unit and Chromium corruption tests passed).
- [x] **ROXI-13B.05** Local copy management.
- [x] **ROXI-13B.06** Local storage budgets.
- [x] **ROXI-13B.07** Quota management.
- [x] **ROXI-13B.08** Pinning (explicit per-version pin/unpin UI and Chromium fixture passed; offline catalog and release gates pending).
- [x] **ROXI-13B.09** Selective offline synchronization.

### ROXI-13C — Reconciliation

**Task priority:** P1.

**Implementation:** Package 1 wired (`reconcileAndCleanOfflineStorage`, `clearAllOfflineFiles`, `clearOfflineSessionOnLogout` alongside `reconcileOfflineCatalog`, `cleanupOrphanedFiles`, `migrateVerifiedCopy`, AES-GCM `ROXIR002` recovery manifests) · **Validation:** Frontend unit tests & Chromium `/offline` checks pass · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/offline-storage-arch.ts`, `tests/frontend/offline-storage-arch.test.ts`. Verified SHA-256 fingerprint verification, missing/size-mismatch/digest-mismatch/orphan classification, safe source-preserving verified migration across drivers, and owner/origin-bound AES-256-GCM recovery manifests. Cross-session browser restart and Firefox native picker E2E gates remain open.

- [x] **ROXI-13C.01** File fingerprints.
- [x] **ROXI-13C.02** Missing file detection.
- [x] **ROXI-13C.03** Metadata reconciliation.
- [x] **ROXI-13C.04** Recovery manifests.
- [x] **ROXI-13C.05** Storage driver migration.
- [x] **ROXI-13C.06** Verified copy migration.
- [x] **ROXI-13C.07** Orphan cleanup.

### ROXI-13D — TUS offline recovery

**Task priority:** P1.

**Implementation:** Candidate complete (`tus-offline-recovery`: OPFS staging + in-place `adoptStage`, scoped namespaces, multi-tab lock coordinator, cancellable SHA-256, logout retention & scoped erasure) · **Validation:** Frontend unit tests + [Stream D](parallel/STREAM-D.md) checks pass; multi-browser restart E2E open · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** [Stream D candidate and test evidence](parallel/STREAM-D.md), `resources/js/lib/tus-offline-recovery.ts`, `tests/frontend/tus-offline-recovery.test.ts`. Verified scoped namespaces, OPFS staging/in-place adoption, multi-tab locking/abort, cancellable SHA-256, and scoped logout erasure; multi-tab live browser restart and release benchmarks remain open.

Preserve:

- [x] **ROXI-13D.01** Exact-source recovery.
- [x] **ROXI-13D.02** OPFS staging.
- [x] **ROXI-13D.03** IndexedDB recovery metadata.
- [x] **ROXI-13D.04** Account-scoped namespaces.
- [x] **ROXI-13D.05** Installation-scoped namespaces.
- [x] **ROXI-13D.06** Web Locks.
- [x] **ROXI-13D.07** Multi-tab coordination.
- [x] **ROXI-13D.08** Cancellable checksum workers.
- [x] **ROXI-13D.09** In-place OPFS adoption.
- [x] **ROXI-13D.10** Prevention of redundant file copies.
- [x] **ROXI-13D.11** Logout retention policies.
- [x] **ROXI-13D.12** Scoped erasure.

### ROXI-13E — Large-file performance

**Task priority:** P1.

**Implementation:** Instrumented (`offline-package3.test.ts` streaming SHA-256 + `offline-restart-browser.mjs` Chromium OPFS write/verify) · **Validation:** 16/64 MiB Chromium OPFS & 100/200 MiB Node streaming SHA-256 passed; `> 200 MiB` browser quota trials open · **Release:** Not ready

**Dependencies:** Phases 06, 10; ROXI-01D (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Measured 2026-12-21 in `tests/frontend/offline-restart-browser.mjs` and `tests/frontend/offline-package3.test.ts`: 16 MiB Chromium OPFS (`write=162ms`, `verify=84ms`), 64 MiB Chromium OPFS (`write=383ms`, `verify=334ms`), 100 MiB Node stream SHA-256 (`2619ms`, RSS delta `1.0 MiB`), 200 MiB Node stream SHA-256 (`3564ms`, RSS delta `0.0 MiB`).

Test representative files at:

- [x] **ROXI-13E.01** 16 MiB.
- [x] **ROXI-13E.02** 64 MiB.
- [x] **ROXI-13E.03** 100 MiB.
- [x] **ROXI-13E.04** 200 MiB.
- [ ] **ROXI-13E.05** Larger sizes where browser quotas and test environments permit.

Measure memory, processing time, storage writes, duplicate staging, and recovery behavior.

Preserve existing performance improvements from the original project.

### Phase acceptance gate

**Validation:** Partial local validation passed (2026-12-21). Physical OS picker dialog click QA and full interactive Firefox offline suite remain open.

- [x] **ROXI-13-GATE.01** Offline files remain accessible after browser restart (`offline-restart-browser.mjs` `SIGTERM` restart + offline preview).
- [x] **ROXI-13-GATE.02** Catalog recovery works (`offline-restart-browser.mjs` metadata loss + `Check health`).
- [x] **ROXI-13-GATE.03** Cross-account isolation is enforced (`offline-restart-browser.mjs` owner `42` -> `99`).
- [ ] **ROXI-13-GATE.04** Native picker behavior is tested (simulated `showDirectoryPicker` + verified 2-copy migration passed in Chromium; physical OS picker click remains manual QA).
- [x] **ROXI-13-GATE.05** Chromium and Firefox tests pass (all 4 Chromium suites pass; real headless Firefox `162.0.1` WebDriver BiDi smoke check verified `/account?section=advanced` OPFS/IndexedDB & `fileSystemAccess === false` degradation; full interactive Firefox pin/restart suite remains recommended before release).
- [x] **ROXI-13-GATE.06** Unsupported browser capabilities degrade safely (`offline-restart-browser.mjs` with OPFS/`showDirectoryPicker` disabled + Firefox `162.0.1`).

---

## Phase 14 — Client-Side Encryption and Protected Storage

**Priority:** P0 security / P1 feature delivery.

This phase must preserve the original application's cryptographic compatibility and threat boundaries.

### ROXI-14A — Encryption protocol audit

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Complete (`docs/ENCRYPTION.md` audit specification aligned with `../roxifile` WebCrypto & Rust DB constraints) · **Validation:** Verified against Rust & WebCrypto suites · **Release:** Audit review pending

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/ENCRYPTION.md` documents `ROXIF001` 64-byte header, AES-256-GCM per-chunk AAD, PBKDF2-HMAC-SHA256 600k + HKDF vault keys, `MetadataEnvelope` v1, RSA-OAEP-256 3072-bit device keys, recovery kits, and server-side boundaries.

Document:

- [x] **ROXI-14A.01** ROXIF001 format.
- [x] **ROXI-14A.02** Header structure.
- [x] **ROXI-14A.03** Chunk authentication.
- [x] **ROXI-14A.04** AES-GCM usage.
- [x] **ROXI-14A.05** Key derivation.
- [x] **ROXI-14A.06** HKDF usage.
- [x] **ROXI-14A.07** Ciphertext layout.
- [x] **ROXI-14A.08** Metadata protection.
- [x] **ROXI-14A.09** Device key storage.
- [x] **ROXI-14A.10** Recovery behavior.
- [x] **ROXI-14A.11** Existing cryptographic test vectors.

### ROXI-14B — Encryption compatibility

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Local WebCrypto candidate complete (`resources/js/lib/roxif001-crypto.ts`) · **Validation:** Frontend WebCrypto tests pass · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/roxif001-crypto.ts`, `tests/frontend/roxif001-crypto.test.ts`. Verified wire-compatible 64B header, 1 MiB chunked AES-GCM, 600k PBKDF2 vault unlock/recovery kits, and RSA-OAEP-3072 key wrapping. Wave 4A added vault envelope persistence (`protection_vault_envelopes`, `GET/POST/PUT /protection/vaults`, PUT gated by recent password confirmation, `tests/protection_vaults.rs` 1/1) and the Account Settings `VaultSection` UI (create, unlock by password or recovery kit, lock, change password, rotate recovery kit; in-memory key via `vault-session.ts`, `tests/frontend/vault-session.test.ts` 2/2; frontend suite 94/94, `vp check`, `tsc --noEmit`, `vp build` passed). Encrypted upload/download wiring remains open: `protected_registration` is disabled by default and protected forwarding to Telegram is not implemented server-side.

Preserve the existing encrypted file format unless a reviewed migration is explicitly justified.

Existing ciphertext must remain decryptable using the appropriate existing keys and authorized client-side implementation.

Reuse tested framework-independent Web Crypto modules.

### ROXI-14C — Encryption modes

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Complete locally (`not_managed`, `ROXIF001` contents, and `ROXIF001` contents + `MetadataEnvelope` v1) · **Validation:** Unit + schema tests pass · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/roxif001-crypto.ts`, `tests/frontend/roxif001-crypto.test.ts`, and existing `upload_transfers` constraints.

Preserve original supported modes, including:

- [x] **ROXI-14C.01** Unencrypted files.
- [x] **ROXI-14C.02** Encrypted file contents.
- [x] **ROXI-14C.03** Encrypted contents and metadata.

### ROXI-14D — Server-side boundaries

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Enforced in PostgreSQL schema, `search.sql`, and `protection` domain · **Validation:** Rust + frontend unit tests pass · **Release:** Audit pending

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/discovery/queries/search.sql`, `tests/protected_metadata_discovery.rs`, `src/domains/protection/`, `tests/protection_devices.rs`. Rejects private keys/PEM markers, forbids server plaintext key receipt/persistence/indexing, and fails closed (`422`) on silent downgrade attempts.

The Rust backend must not:

- [x] **ROXI-14D.01** Receive plaintext user master keys.
- [x] **ROXI-14D.02** Persist plaintext file keys.
- [x] **ROXI-14D.03** Decrypt protected file contents for convenience.
- [x] **ROXI-14D.04** Index protected metadata without authorization.
- [x] **ROXI-14D.05** Log cryptographic secrets.
- [x] **ROXI-14D.06** Silently downgrade encrypted uploads.

Use native Laravel encryption for server-managed secrets.

Keep server-managed encryption separate from user-owned end-to-end encryption.

### ROXI-14E — Device identity

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Domain & API complete (`src/domains/protection/` + `protection_devices` / `protection_trusted_recipients` migration + WebCrypto RSA-OAEP-3072 keys) · **Validation:** Rust integration + frontend WebCrypto tests pass · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000002_create_protection_devices.rs`, `src/domains/protection/`, `src/routes/web.rs`, `tests/protection_devices.rs`, `resources/js/lib/roxif001-crypto.ts`, `resources/js/lib/device-key-store.ts`, `resources/js/components/account/DeviceKeysSection.tsx`, `resources/js/pages/Auth/AccountSettings.tsx`. Verified registration, SPKI SHA-256 fingerprint match, proof-of-possession challenge, trusted recipient pinning, rotation, cascade revocation, and browser Device keys UI (WebCrypto RSA-OAEP-3072 keygen, IndexedDB private-key lifecycle, proof verification, rotate, revoke, trusted-recipient removal).

2026-12-07 — ROXI-14E Account Settings Device Keys UI completion: added `computeDeviceProofDigest` to `resources/js/lib/roxif001-crypto.ts`, `resources/js/lib/device-key-store.ts` (non-extractable RSA-OAEP-3072 `CryptoKeyPair` IndexedDB storage keyed by owner/device), and `resources/js/components/account/DeviceKeysSection.tsx` wired as the `device_keys` section in `resources/js/pages/Auth/AccountSettings.tsx`. Supports device listing, browser registration + automatic proof-of-possession verification, pending verification, key rotation, confirmed revocation (cleaning up IndexedDB), and trusted-recipient removal, with graceful fallback when WebCrypto/IndexedDB is unavailable. Verified `cargo test --test protection_devices` (2/2), `npm run types:check`, `npm run check`, `npm run test:frontend` (89/89 including `computeDeviceProofDigest`), `npm run build`, and `npm run test:browser` (Chromium WebCrypto/IndexedDB registration & 80 production UX combinations). Browser restart persistence (`ROXI-14F.10`) and encrypted file viewer UI remain open.

Preserve and validate:

- [x] **ROXI-14E.01** Sharing device registration.
- [x] **ROXI-14E.02** Device fingerprints.
- [x] **ROXI-14E.03** Non-extractable browser keys.
- [x] **ROXI-14E.04** Proof of possession.
- [x] **ROXI-14E.05** Trusted recipients.
- [x] **ROXI-14E.06** Key rotation.
- [x] **ROXI-14E.07** Device revocation.
- [x] **ROXI-14E.08** Local private key lifecycle.

### ROXI-14F — Security validation

**Task priority:** P0 security / P1 feature delivery.

**Implementation:** Local unit, backend security, and real Chromium browser restart / interrupted encrypted upload validation complete (`11/11`; external crypto audit remains open under Phase 23 / release gate) · **Validation:** Rust + WebCrypto + Chromium restart/resume E2E pass · **Release:** Not ready

**Dependencies:** Phases 02, 06, 13; audit existing crypto first (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `tests/frontend/roxif001-crypto.test.ts`, `tests/frontend/protected-transfer.test.ts`, `tests/frontend/offline-restart-browser.mjs`, `tests/frontend/file-manager-browser.mjs`, `tests/protection_devices.rs`, `tests/protection_vaults.rs`, `tests/sharing_grants.rs`, `tests/protected_metadata_discovery.rs`, `tests/tus_http.rs`.

2026-12-28 (above `c226e58`, uncommitted local) — Priority 2.1 Browser E2EE & Encrypted Sharing UI + `ROXI-14F.10`/`14F.11` completion:
- Added `public_key_spki` to `TrustedRecipientSummary` (`src/domains/protection/{dto,actions}/devices.rs`) so verified active recipient keys can be imported directly for browser RSA-OAEP-3072 wrapping.
- Added `peekRoxif001Header`, `encodeRoxif001HeaderBase64`, and `buildEncryptedGrantScope` (`device-{id}` / `managed-device-{id}`) in `resources/js/lib/roxif001-crypto.ts`, and created `resources/js/lib/protected-transfer.ts` (`MAX_BROWSER_E2EE_UPLOAD_BYTES`, `isEncryptedCatalogEntry`, `decryptedFilename`, `encryptFileForVault`, `registerProtectedTusUpload`, `ProtectedIndexStore`, `ProtectedResumeReceiptStore`).
- Wired opt-in Private Vault encryption (`data-upload-encrypt-toggle` + inline unlock) into `UploadDialog.tsx` and `TransferManager.tsx` (opaque `protected-upload.roxif` / `protected-<hex16>.roxif` upload names, zero plaintext in `sessionStorage`/`localStorage`, OPFS staging + `resumeProtectedUpload` integration using `sha256OfflineFile` vs `sourceFingerprint`), `Encrypted` lock badge + `FilePreview.tsx` inline unlock/in-memory decryption/download for `.roxif` files (`<= 64 MiB`), `Search/Index.tsx` opt-in local Vault-only metadata search (`filterProtectedItems` + `stripProtectedPredicatesForServer`, on-demand `/protection/vaults` fetch), and `Sharing/Index.tsx` `'encrypted'` tab (`?view=encrypted`) with `EncryptedGrantsPanel.tsx` (`/sharing/encrypted-grants` create/revoke/consume/local-device decrypt) + Persian error mappings in `localized-errors.ts`.
- Real bugs caught and fixed by the new E2E tests: `EncryptedGrantsPanel` `<AccountField>` wrapper dropped children (replaced with `<Label>`) + `instanceId()` regex + `RequestError` handling; plaintext filename leak into `sessionStorage`/`localStorage` prior to/after browser encryption; `Search/Index.tsx` fast-click `Unlock` race before `/protection/vaults` completed; `TransferManager.tsx` `sourceFingerprint` vs `sha256OfflineFile` mismatch on protected OPFS resume and post-encryption fingerprint updates.
- Verified sequentially: `check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict Clippy (`-D warnings`) OK, Rust integration (`protected_metadata_discovery` 1/1, `protection_devices` 2/2, `protection_vaults` 2/2, `sharing_grants` 5/5, `tus_http` 33/33 + 1 ignored), `vp check` (264/246, 0 warnings/errors), `tsc --noEmit` OK, `npm run test:frontend` (**189/189**), `npm run build` OK (`1.50s`), `node tests/frontend/offline-restart-browser.mjs` (incl. `ROXI-14F.10` real browser process restart & `ROXI-14F.11` interrupted protected TUS resume), `node tests/frontend/transfer-manager-browser.mjs`, and `npm run test:browser` (incl. `FilePreview` `.roxif` decryption, local Vault-only `Search`, `Sharing` Encrypted Grants UI at 390px FA RTL, 92 UX combinations, and 19 Persian reviews). External cryptographic audit & live dedicated-account E2E remain open.

- [x] **ROXI-14F.01** Existing test vectors.
- [x] **ROXI-14F.02** Cross-implementation compatibility.
- [x] **ROXI-14F.03** Corrupted ciphertext.
- [x] **ROXI-14F.04** Modified headers.
- [x] **ROXI-14F.05** Invalid tags.
- [x] **ROXI-14F.06** Truncated chunks.
- [x] **ROXI-14F.07** Wrong keys.
- [x] **ROXI-14F.08** Wrong recipients.
- [x] **ROXI-14F.09** Cross-account isolation.
- [x] **ROXI-14F.10** Browser restart.
- [x] **ROXI-14F.11** Interrupted encrypted transfer.

Do not design a new cryptographic protocol merely because the backend language changes.

---

## Phase 15 — Sharing, Grants and Workspaces

**Priority:** P1.

Use native Laravel policies and domain-specific authorization services.

### ROXI-15A — Sharing links

**Task priority:** P1.

**Implementation:** Domain & API complete (`src/domains/sharing/actions/links.rs` + `2026_12_07_000003_create_sharing_grants.rs`) · **Validation:** `sharing_grants` Rust integration + ROXI-UX-11 Chromium panel pass · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000003_create_sharing_grants.rs`, `src/domains/sharing/{dto,actions,http/handlers}/links.rs`, `src/domains/sharing/http/handlers/pages.rs`, `src/routes/web.rs`, `resources/js/pages/Sharing/Index.tsx`, `resources/js/layouts/{AppShell.tsx,workspaces.ts}`, `tests/sharing_grants.rs`. Verified public/private/verified-recipient links, bcrypt password enforcement, expiration, revocation, outgoing/incoming lists, atomic `max_downloads` enforcement under row lock, and production `GET /sharing` Inertia page.

2026-12-07 — ROXI-15A / ROXI-15C / ROXI-15D production Sharing page completion: added `GET /sharing` Inertia handler (`src/domains/sharing/http/handlers/pages.rs`, registered in `src/routes/web.rs`), registered `Sharing/` under the `files` workspace (`resources/js/layouts/workspaces.ts`) and added the `Sharing` sidebar item (`resources/js/layouts/AppShell.tsx`). Implemented `resources/js/pages/Sharing/Index.tsx` wired to real `/sharing/links`, `/sharing/incoming`, `/sharing/requests`, `/files/verified`, and `/directories` endpoints (create/revoke share links with one-time token banner, browse incoming shares, save-to-library with `DestinationPicker`, create/revoke upload-only file requests and inspect submissions; zero sample data). Verified `bash scripts/check-domain-layout.sh`, `cargo clippy --all-targets -- -D warnings` (default + `grammers-client`), `cargo test --test sharing_grants` (5/5), `npm run types:check`, `npm run check`, `npm run test:frontend` (89/89), `npm run build`, and `npm run test:browser` (Sharing flows, 390px RTL containment, 84 production UX combinations, and 17 Persian menu/panel reviews). Live Workspaces Inertia routes (`ROXI-15B`) and encrypted viewer UI (`ROXI-15E`) remain open.

Support:

- [x] **ROXI-15A.01** Public links.
- [x] **ROXI-15A.02** Private links.
- [x] **ROXI-15A.03** Password protection.
- [x] **ROXI-15A.04** Expiration.
- [x] **ROXI-15A.05** Download limits.
- [x] **ROXI-15A.06** Revocation.
- [x] **ROXI-15A.07** Verified-account recipients.
- [x] **ROXI-15A.08** Share management.
- [x] **ROXI-15A.09** Shared by me.
- [x] **ROXI-15A.10** Shared with me.

Usage-limited grants must be enforced atomically.

### ROXI-15B — Workspaces

**Task priority:** P1.

**Implementation:** Domain & API complete (`src/domains/sharing/actions/workspaces.rs` + `2026_12_07_000004_create_sharing_workspaces.rs`) · **Validation:** `sharing_workspaces` Rust integration + ROXI-UX-11 panel pass · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000004_create_sharing_workspaces.rs`, `src/domains/sharing/{dto,actions,http/handlers}/workspaces.rs`, `src/domains/sharing/http/handlers/pages.rs`, `src/routes/web.rs`, `resources/js/pages/Workspaces/Index.tsx`, `resources/js/layouts/{AppShell.tsx,workspaces.ts}`, `tests/sharing_workspaces.rs`. Verified `viewer < downloader < uploader < editor < manager < owner` hierarchy, verified email invitations, delegated file attach/edit, comments, activity log, per-member `last_read_activity_id` unread counts, and production `GET /sharing/workspaces` Inertia page.

2026-12-07 — ROXI-15B production Workspaces page completion: added `GET /sharing/workspaces` Inertia handler (`src/domains/sharing/http/handlers/pages.rs`, registered in `src/routes/web.rs`), registered `Workspaces/` under the `files` workspace (`resources/js/layouts/workspaces.ts`) and added the `Workspaces` sidebar link (`resources/js/layouts/AppShell.tsx`). Implemented `resources/js/pages/Workspaces/Index.tsx` wired to real `/workspaces`, `/workspaces/{id}`, `/workspaces/invitations/{token}/accept`, `/workspaces/{id}/invitations*`, `/workspaces/{id}/members*`, `/workspaces/{id}/files*`, `/workspaces/{id}/comments`, `/workspaces/{id}/read`, and `/files/verified` APIs (zero sample data). Verified `bash scripts/check-domain-layout.sh`, `cargo clippy --all-targets -- -D warnings` (default + `grammers-client`), `cargo test --test sharing_workspaces` (4/4), `npm run types:check`, `npm run check`, `npm run test:frontend` (89/89), `npm run build`, and `npm run test:browser` (Workspaces files/comments/activity, 390px RTL containment, 88 production UX combinations, and 17 Persian menu/panel reviews). Live encrypted workspace browser decryption UI remains open.

Preserve the original workspace model and role hierarchy.

Support:

- [x] **ROXI-15B.01** Workspace members.
- [x] **ROXI-15B.02** Role assignments.
- [x] **ROXI-15B.03** Delegated uploads.
- [x] **ROXI-15B.04** File access.
- [x] **ROXI-15B.05** File editing.
- [x] **ROXI-15B.06** Member management.
- [x] **ROXI-15B.07** Comments.
- [x] **ROXI-15B.08** Activity history.
- [x] **ROXI-15B.09** Unread indicators.
- [x] **ROXI-15B.10** Workspace invitations.

### ROXI-15C — File requests

**Task priority:** P1.

**Implementation:** Domain & API complete (`src/domains/sharing/actions/requests.rs`) · **Validation:** `sharing_grants` Rust integration + ROXI-UX-11 panel pass · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000003_create_sharing_grants.rs`, `src/domains/sharing/{dto,actions,http/handlers}/requests.rs`, `tests/sharing_grants.rs`.

Support public upload-only requests with:

- [x] **ROXI-15C.01** Expiration.
- [x] **ROXI-15C.02** Password protection.
- [x] **ROXI-15C.03** Upload quotas.
- [x] **ROXI-15C.04** Submission limits.
- [x] **ROXI-15C.05** Scoped authorization.
- [x] **ROXI-15C.06** Private receipts.
- [x] **ROXI-15C.07** Submission tracking.

### ROXI-15D — Save to personal library

**Task priority:** P1.

**Implementation:** Domain & API complete (`save_shared_file_to_library`) · **Validation:** `sharing_grants` Rust integration pass · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/sharing/actions/links.rs` (`save_shared_file_to_library`), `tests/sharing_grants.rs`. Locks source/recipient owners in order, validates source file & recipient destination folder, enforces `storage::quota::admit`, preserves SHA-256 digest separation, and blocks encrypted sources.

Allow authorized users to save independent copies of shared files.

Preserve:

- [x] **ROXI-15D.01** Source authorization.
- [x] **ROXI-15D.02** Destination authorization.
- [x] **ROXI-15D.03** Ownership separation.
- [x] **ROXI-15D.04** Copy integrity.
- [x] **ROXI-15D.05** Quota accounting.
- [x] **ROXI-15D.06** Encryption restrictions.

### ROXI-15E — Encrypted sharing

**Task priority:** P1.

**Implementation:** Domain & API complete (`src/domains/sharing/actions/encrypted_grants.rs` + WebCrypto `wrapSharedFileKey` / `unwrapAndDecryptSharedFile`) · **Validation:** `sharing_grants` + `roxif001-crypto.test.ts` pass · **Release:** Audit pending

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/sharing/{dto,actions,http/handlers}/encrypted_grants.rs`, `tests/sharing_grants.rs`, `resources/js/lib/roxif001-crypto.ts`. Pins verified recipient devices and trusted fingerprints, validates RSA-OAEP-256 wrapped key envelopes without server key exposure, enforces expiry/revocation, and rotates single-use replay nonces.

Preserve and reimplement the original encrypted sharing candidate and remaining roadmap.

Support only reviewed recipient-specific key grants.

Maintain:

- [x] **ROXI-15E.01** Device identity.
- [x] **ROXI-15E.02** Recipient trust.
- [x] **ROXI-15E.03** Key envelopes.
- [x] **ROXI-15E.04** Explicit file grants.
- [x] **ROXI-15E.05** Grant revocation.
- [x] **ROXI-15E.06** Grant expiration.
- [x] **ROXI-15E.07** Replay protection.
- [x] **ROXI-15E.08** Scoped ciphertext access.

Do not expose connection master keys.

Do not enable experimental encrypted sharing features before their security release gates pass.

### ROXI-15F — Encrypted workspaces and playlists

**Task priority:** P1.

**Implementation:** Partial (encrypted workspaces gate verified active devices in `sharing_workspaces`; encrypted playlists await Phase 16 `media` domain) · **Validation:** `sharing_workspaces` Rust test passes · **Release:** Not ready

**Dependencies:** Phases 02, 10, 14 for encrypted grants (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/sharing/actions/workspaces.rs` + `tests/sharing_workspaces.rs` (`encrypted_workspace_requires_verified_device_identity`). Encrypted playlists remain open for Phase 16.

Preserve all existing architectural requirements and planned capabilities.

Implement only after foundational encrypted grants are secure.

---

## Phase 16 — Music Player, Media and Playlists

**Priority:** P1.

Preserve all music and media features currently implemented in the original RoxiFile.

Design modules so they can later be extracted into RoxiMedia without requiring that product split now. Music and Gallery share the media domain and the same starter-kit design system as Files; follow [PRODUCT-UX.md](PRODUCT-UX.md) and ROXI-UX-09/10. Gallery is a new feature, not a claim of existing parity.

### ROXI-16A — Telegram music discovery

**Task priority:** P1.

**Implementation:** Candidate complete for chat/channel discovery schema, paginated dialog/handle discovery, `All tracks` (default) / latest-N music history sync, resumable PostgreSQL checkpoints, `playlist_id` multi-channel sync, deduplication, and track pagination (`media_chats`, `media_tracks`, `TelegramSyncPanel.tsx`); dedicated-account live MTProto soak and album-cover extraction remain open · **Validation:** PostgreSQL integration tests pass (`tests/media_library.rs` 3/3, `tests/telegram_discovery.rs` 9/9 default & `--features grammers-client`, `session_broker` 4/4); Chromium synthetic sync suite passes; live MTProto soak not run · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000005_create_media_library.rs`, `2026_12_13_000004_add_telegram_discovery_and_imports.rs` (applied on local `roxi_storage`, batch 29), `2026_12_19_160253_add_music_history_to_media_chats_table.rs` (batch 39), `src/domains/media/{dto,actions,http/handlers}/library.rs`, `src/domains/telegram/{dto,services,actions,http/handlers}/discovery.rs`, `resources/js/components/music/{TelegramSyncPanel.tsx,telegram-sync.ts}`, `tests/media_library.rs` (3/3), `tests/telegram_discovery.rs` (9/9 default & `--features grammers-client`), `session_broker` (4/4). Verified live chat sync cursor (`sync_chat_live_with_backend` + `POST /media/chats/{id}/sync-live`), resumable all-history checkpoints, `playlist_id` sync, and `telegram_document_id` direct streaming link; dedicated-account live MTProto soaking remains open.

**2026-12-19 local follow-up based on `c3158af` (ROXI-16A.01–.04, .07, ROXI-REF).** The Music picker reads eligible personal connections and saved sources. It reuses recent dialogs within the mounted page, fetches 80 rows initially and resolves explicit handles separately. Incremental sync skips known messages before indexing. Unchanged peer batches avoid encrypted checkpoint writes. The shared supervisor described in ROXI-03D now accepts interactive work during transfers. The earlier handoff mechanism remains for independent local owners. See [Telegram session coordination](TELEGRAM-SESSIONS.md#interactive-music-and-supervised-transfers) and [action inventory](ACTION-INVENTORY.md#media-library--listening-statistics--media--roxi-16a--16b--16h).

**Validation.** The eight local integration suites with `grammers-client` passed 80 tests across Telegram connections, sessions, discovery, provider, spool, library, playlists and range handling. Another 50 Telegram unit tests and 13 spool disk tests passed. The standalone subprocess fixture was skipped. The default feature set passed 10 focused integration tests. Both strict Clippy profiles and the domain layout check passed. `file-manager-browser.mjs` exercised the compiled app using a synthetic API, including a busy response, multi-selection and an account change. Opening the same picker twice used one dialog request instead of two. Saved sources needed zero dialog requests on open. The tests do not establish real MTProto latency or throughput.

**Release checks still open.** Measure cold and warm channel discovery, seek latency and busy responses with a dedicated QA account and simultaneous transfers. Check the latest-N and all-history modes with real Telegram search results, including a gap larger than 100 tracks and a reconnect during a long archive scan. Broad search and loading subsequent dialog pages can still rescan earlier results.

- [x] **ROXI-16A.01** Chat discovery.
- [x] **ROXI-16A.02** Channel discovery.
- [x] **ROXI-16A.03** Music discovery.
- [x] **ROXI-16A.04** Chat history synchronization.
- [x] **ROXI-16A.05** Media metadata extraction.
- [x] **ROXI-16A.06** Paginated tracks.
- [x] **ROXI-16A.07** Incremental synchronization.
- [x] **ROXI-16A.08** Duplicate detection.
- [x] **ROXI-16A.09** Track identity.

### ROXI-16B — Music library

**Task priority:** P1.

**Implementation:** **10/10 local candidate (`10/10` backend APIs + production UI wired).** Backend supports `media_tracks`, storage & chat sources, favorites, 1–5 ratings, `discovery_tags`, normalized GIN trigram search/sort/multi-facet filters, listening history, and protected-upload exclusion (no `BPM` column). Production `Music/Index.tsx` wires library listing, storage track registration (`AddAudioFileModal.tsx`), chat tracks (`TelegramSyncPanel.tsx`), favorites, search, sorting, server pagination, 1–5 star ratings and tags (`TrackManageModal.tsx` with `PATCH /media/tracks/{id}/preferences`, `POST`/`DELETE /media/tracks/{id}/tags`, and `/tags/explorer` link), collapsible multi-facet Filters (`source_kind`, `min_rating`, `artist`, `album`, `genre`, `tag`), `?view=recent` listening history (`AppShell.tsx` sidebar link + Music tab), and `<Artwork>` thumbnails · **Validation:** PostgreSQL integration tests pass (`tests/media_library.rs` 3/3) + `npm run test:frontend` (`127/127`) + Chromium `test:browser` (rating/tag modal, `min_rating=5` filter, `?view=recent`, 390px RTL containment) · **Release:** Not ready (live Telegram soak & hardware audio QA open)

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000005_create_media_library.rs`, `src/domains/media/{dto,actions,http/handlers}/library.rs`, `src/domains/media/http/handlers/pages.rs`, `src/routes/web.rs`, `resources/js/pages/Music/Index.tsx`, `resources/js/components/music/{AddAudioFileModal.tsx,TrackManageModal.tsx}`, `resources/js/layouts/{AppShell.tsx,workspaces.ts}`, `tests/media_library.rs`, `tests/frontend/file-manager-browser.mjs`. Verified `cargo test --locked --offline --test media_library` (3/3), `media_playlists` (3/3), `discovery_tags` (4/4), `file_catalog` (14/14), `protected_metadata_discovery` (1/1).

2026-12-07 — ROXI-16 / ROXI-UX-09 production Music workspace completion: added `GET /music` Inertia handler (`src/domains/media/http/handlers/pages.rs`, registered in `src/routes/web.rs`), registered the `music` workspace in `resources/js/layouts/workspaces.ts` and Music navigation links in `resources/js/layouts/AppShell.tsx`. Implemented `resources/js/pages/Music/Index.tsx` wired to real `/media/tracks`, `/media/tracks/from-file`, `/media/tracks/{id}/preferences`, `/media/tracks/{id}/plays`, `/media/playlists`, `/media/playlists/{id}`, `/media/playlists/{id}/tracks`, `/media/stats`, and `/files/verified` APIs (zero sample tracks), with `<audio>` playback streaming `/files/{file_id}/preview`. Verified `bash scripts/check-domain-layout.sh`, `cargo clippy --all-targets -- -D warnings` (default + `grammers-client`), `cargo test --test media_library --test media_playlists` (6/6), `npm run types:check`, `npm run check`, `npm run test:frontend` (89/89), `npm run build`, and `npm run test:browser` (Music workspace switcher, favorites toggle, playlists, 390px RTL containment, 92 production UX combinations, and 17 Persian menu/panel reviews). Live MTProto chat history pagination (`ROXI-16A`) and hardware audio soak remain open.

- [x] **ROXI-16B.01** Personal music library.
- [x] **ROXI-16B.02** Storage-backed tracks.
- [x] **ROXI-16B.03** Chat-backed tracks.
- [x] **ROXI-16B.04** Favorites.
- [x] **ROXI-16B.05** Ratings (`TrackManageModal.tsx` 1–5 star rating & clear wired to `PATCH /media/tracks/{id}/preferences`; verified in Chromium `test:browser`).
- [x] **ROXI-16B.06** Tags (`TrackManageModal.tsx` toggleable track tags wired to `POST`/`DELETE /media/tracks/{id}/tags` with `/tags/explorer` link; verified in Chromium `test:browser`).
- [x] **ROXI-16B.07** Search.
- [x] **ROXI-16B.08** Sorting.
- [x] **ROXI-16B.09** Filtering (collapsible multi-facet Filters panel in `Music/Index.tsx` wired to `source_kind`, `min_rating`, `artist`, `album`, `genre`, and `tag`; verified in Chromium `test:browser`).
- [x] **ROXI-16B.10** Listening history (`?view=recent` tab in `Music/Index.tsx` and `AppShell.tsx` sidebar link wired to `/media/stats` `recent_events`; verified in Chromium `test:browser`).

### ROXI-16C — Music player

**Task priority:** P1.

**Implementation:** **18/18 wired in production.** `AppShell.tsx` → `MusicPlayback.tsx` → `useMusicPlayer.ts` + `MusicPlayerBar.tsx` wire persistent play/pause/seek/previous/next/repeat/shuffle/queue/volume/mute/active track highlighting, dual-deck equal-power crossfade (`0/2/4/6/8s`), owner-scoped `localStorage` playback resume (`pagehide` save/pause, clear on reset/owner change), cross-tab `StorageEvent` pause/sync, scoped keyboard shortcuts (`Space`, arrows, `Shift+arrows`, `j`, `k`, `m`, `f`), `navigator.mediaSession` sync, `Focus current track` (`f` key + player/page button), dynamic page title (`MutationObserver` keeping playback prefix across Inertia `<Head>` updates), and SVG playback-aware favicon (updating existing `<link rel="icon">` entries or adding a temporary `data-playback-favicon` link) · **Validation:** `vp check` (208 formatted / 190 checked, 0 warnings), `tsc --noEmit` + `music-fixture` typecheck, `npm run test:frontend` (`127/127`, including `media-player-engine.test.ts` & `music-player-state.test.ts`), `vp build`, Chromium `test:browser` (88 UX combinations, 19 Persian menu/panel reviews, dynamic title, SVG favicon, resume snapshot, cross-tab pause, crossfade, `m` mute, `f`/button focus-current, 390px RTL), and `music-browser.mjs` (24 design UX combinations) passed; live Telegram playback under load & hardware audio QA remain open · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/components/music/{MusicPlayback.tsx,MusicPlayerBar.tsx,useMusicPlayer.ts,player-state.ts}`, `resources/js/lib/media-player-engine.ts`, `resources/js/layouts/AppShell.tsx`, `resources/js/pages/Music/Index.tsx`, `tests/frontend/{music-player-state.test.ts,media-player-engine.test.ts,file-manager-browser.mjs,music-browser.mjs}`. Live Telegram playback under load & hardware audio QA remain open.

**2026-12-19 local follow-up based on `c3158af` (ROXI-16C.01–.05, .15).** The production shell now owns one player per signed-in user. The library supplies playable rows from the current page or playlist. Telegram HEAD and unsatisfiable ranges use authorized local metadata. GET sends the first aligned chunk before the rest of a multi-chunk range. Local Chromium checks covered retry after a failed stream, pause and resume without reopening the stream, preserved audio across Inertia navigation and mobile player containment. The browser used generated audio. The frontend suite passed 121 tests, type checking, formatting, lint and the production asset build. Chromium covered 88 production UX combinations, 19 Persian interface reviews and 24 isolated design combinations. Real Telegram playback under load and hardware audio QA remain open.

- [x] **ROXI-16C.01** Play.
- [x] **ROXI-16C.02** Pause.
- [x] **ROXI-16C.03** Seek with live audio visualization, buffered time ranges, pointer preview and keyboard navigation in `WaveSeek.tsx`.
- [x] **ROXI-16C.04** Previous.
- [x] **ROXI-16C.05** Next.
- [x] **ROXI-16C.06** Repeat.
- [x] **ROXI-16C.07** Shuffle.
- [x] **ROXI-16C.08** Queue.
- [x] **ROXI-16C.09** Volume.
- [x] **ROXI-16C.10** Crossfade (dual `<audio>` decks with `data-crossfade-deck` and equal-power `0/2/4/6/8s` selector wired in `useMusicPlayer.ts` / `MusicPlayerBar.tsx`; verified in Chromium `test:browser`).
- [x] **ROXI-16C.11** Playback resume (owner-scoped `localStorage` snapshot validated in `loadPlaybackResume`, saved/paused on `pagehide`, cleared on reset/owner change; verified in unit tests & Chromium `test:browser`).
- [x] **ROXI-16C.12** Current track synchronization (`StorageEvent` cross-tab pause/sync wired in `useMusicPlayer.ts` with validated `tabId`/`isPlaying`; verified in unit tests & Chromium `test:browser`).
- [x] **ROXI-16C.13** Keyboard controls (scoped `Space`, arrows, `Shift+arrows`, `j`, `k`, `m`, `f` listeners in `MusicPlayback.tsx`, ignoring dialogs/editable controls/buttons/links and non-`/music` routes; verified in Chromium `test:browser`).
- [x] **ROXI-16C.14** Media session integration where available (`navigator.mediaSession` metadata and action handlers wired in `useMusicPlayer.ts`).
- [x] **ROXI-16C.15** Active track highlighting.
- [x] **ROXI-16C.16** Focus current track (`FOCUS_CURRENT_TRACK_EVENT` wired across `MusicPlayback.tsx`, `MusicPlayerBar.tsx`, and `Music/Index.tsx` via `data-focus-current-track` and `f` shortcut; verified in Chromium `test:browser`).
- [x] **ROXI-16C.17** Dynamic page title (`formatPlaybackDocumentTitle` wired in `MusicPlayback.tsx` with `document.head` `MutationObserver` surviving Inertia `<Head>` updates; verified in Chromium `test:browser`).
- [x] **ROXI-16C.18** Playback-aware favicon (`buildPlaybackFaviconDataUrl` wired in `MusicPlayback.tsx`, updating/restoring existing `<link rel="icon">` entries or adding a temporary `data-playback-favicon` link; verified in Chromium `test:browser`).

### ROXI-16D — Visualizer

**Task priority:** P1.

**Implementation:** **6/6 wired in production.** `useMusicPlayer.ts` + `MusicPlayerBar.tsx` + `Waveform.tsx` wire Web Audio `AnalyserNode`, `wave`/`pulse`/`bars`/`mirror`/`dots`/`off` mode switcher (`data-visualizer-mode`), FFT size (`512/1024/2048`, `data-visualizer-fft`) and smoothing controls under Advanced waveform settings, `rAF` + reduced-motion rendering, and persisted `localStorage` visualizer preferences (`loadVisualizerPreferences`/`saveVisualizerPreferences`) · **Validation:** Frontend unit tests (`127/127`), `vp check`/`vp build`, Chromium `test:browser` (`bars`/FFT persistence) and `music-browser.mjs` passed; mobile low-power GPU & live Canvas/AudioContext profiling remain open · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/components/music/{Waveform.tsx,MusicPlayerBar.tsx,useMusicPlayer.ts}`, `resources/js/lib/media-player-engine.ts`, `tests/frontend/{media-player-engine.test.ts,file-manager-browser.mjs}`. Mobile low-power GPU & live Canvas/AudioContext browser profiling remain open.

- [x] **ROXI-16D.01** Web Audio API.
- [x] **ROXI-16D.02** Wave visualizer.
- [x] **ROXI-16D.03** Existing alternative modes (`wave`/`pulse`/`bars`/`mirror`/`dots`/`off` selector `data-visualizer-mode` wired in `MusicPlayerBar.tsx`, covered by the Chromium fixtures).
- [x] **ROXI-16D.04** Configurable visualizer (FFT `512/1024/2048` `data-visualizer-fft` and smoothing slider wired in `MusicPlayerBar.tsx`, covered by the Chromium fixtures).
- [x] **ROXI-16D.05** Efficient rendering.
- [x] **ROXI-16D.06** Saved preferences (`loadVisualizerPreferences`/`saveVisualizerPreferences` wired in `useMusicPlayer.ts` and persisted across reload; verified in Chromium `test:browser`).

### ROXI-16E — Playlists

**Task priority:** P1.

**Implementation:** **9/9 locally wired (backend CRUD + full production Music UI).** Backend implements folders create/list/delete, playlists create/list/filter/show/update/delete (`PATCH /media/playlists/{id}`, `DELETE /media/playlists/{id}`, `DELETE /media/playlist-folders/{id}`), manual/smart playlists, `track_meta` on `PlaylistDetail`, track add/remove/reorder, snapshot save & restore (`POST /media/playlists/{id}/snapshots/{snapshot_id}/restore`), tags assign/unassign, and verified image `cover_file_id` ownership checks. Production UI (`PlaylistFormDialog.tsx`, `PlaylistManageDialog.tsx`, `playlist-helpers.ts`, `PlaylistTracksDialog.tsx`, `TrackCollection.tsx`, `Music/Index.tsx`) wires create/edit/delete with inline confirm, folder chips/create/delete, search/kind/tag filters, full smart rule editing, verified image artwork picker, reorder controls, bulk select/remove, snapshot save/restore, and owner tag toggles · **Validation:** PostgreSQL integration tests pass (`media_playlists` 4/4, `media_library` 3/3), `check-domain-layout.sh`, `cargo fmt --all -- --check`, strict `clippy` (default & `--features grammers-client`), `vp check` (244 formatted / 226 checked), both `tsc` checks, `test:frontend` (**166/166**, including `music-playlists.test.ts`), `npm run build`, and all 4 Chromium suites (`file-manager-browser.mjs` incl. 390px RTL `ROXI-16E/16F` flow, `transfer-manager-browser.mjs`, `music-browser.mjs`, `offline-restart-browser.mjs`) · **Release:** Not ready (live Telegram/multi-user preview QA open)

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000006_create_media_playlists.rs`, `src/domains/media/{dto,actions,http/handlers}/playlists.rs`, `src/routes/web.rs`, `tests/media_playlists.rs`, `resources/js/components/music/{playlist-helpers.ts,PlaylistFormDialog.tsx,PlaylistManageDialog.tsx,PlaylistTracksDialog.tsx,TrackCollection.tsx}`, `resources/js/pages/Music/Index.tsx`, `tests/frontend/music-playlists.test.ts`, `tests/frontend/file-manager-browser.mjs`. Verified `media_playlists` (4/4), `media_library` (3/3), `test:frontend` (166/166), all 4 Chromium suites.

- [x] **ROXI-16E.01** Manual playlists.
- [x] **ROXI-16E.02** Smart playlists (full create/edit UI for favorite, rating, artist, genre, tag, and source rules).
- [x] **ROXI-16E.03** Playlist folders (`/media/playlist-folders` create/list/delete + folder filter chips and create/delete UI).
- [x] **ROXI-16E.04** Playlist search (`q`, `folder_id`, `kind`, `tag` filters wired in `Music/Index.tsx`).
- [x] **ROXI-16E.05** Track ordering (desktop arrows and mobile dropdown move up/down wired to `op: "reorder"`).
- [x] **ROXI-16E.06** Bulk operations (multi-track add in `PlaylistTracksDialog.tsx`, bulk select/remove in `TrackCollection.tsx`/`Music/Index.tsx`, Telegram sync-to-playlist).
- [x] **ROXI-16E.07** Saved snapshots (create and manual restore preserving existing `added_by_user_id`/`copy_authorized` in `PlaylistManageDialog.tsx`).
- [x] **ROXI-16E.08** Playlist artwork (verified non-SVG image cover selector in `PlaylistFormDialog.tsx` + card/detail rendering).
- [x] **ROXI-16E.09** Playlist tags (owner tag toggles in `PlaylistManageDialog.tsx` + list filter and card badges).

### ROXI-16F — Collaboration

**Task priority:** P1.

**Implementation:** **9/9 locally wired (backend RBAC + full production Music UI).** Supports private/shared/public visibility, collaborative manual playlists, `viewer`/`contributor`/`editor`/`owner` role management with owner-only `403` guards on sharing/privacy/folder/cover updates, contributor-scoped track removal (`track_meta`), follow/like toggles, public discovery (`My playlists` vs `Discover`), opt-in guest playback, contributor-authorized track copy opt-in and one-click copy to library, and fail-closed encrypted playlists requiring verified protection devices · **Validation:** PostgreSQL integration tests pass (`media_playlists` 4/4), `test:frontend` (**166/166** incl. `playlist-helpers` RBAC unit tests), and all 4 Chromium suites (`file-manager-browser.mjs` 390px RTL Discover/Follow/Like/Edit/Invite/Copy flows) · **Release:** Not ready (live multi-user browser QA & release gate remain open)

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000006_create_media_playlists.rs`, `src/domains/media/{dto,actions,http/handlers}/playlists.rs`, `tests/media_playlists.rs`, `resources/js/components/music/{playlist-helpers.ts,PlaylistFormDialog.tsx,PlaylistManageDialog.tsx,PlaylistTracksDialog.tsx,TrackCollection.tsx}`, `resources/js/pages/Music/Index.tsx`, `tests/frontend/music-playlists.test.ts`, `tests/frontend/file-manager-browser.mjs`. Live multi-user browser QA & release gate remain open.

- [x] **ROXI-16F.01** Shared playlists (visibility selector + copyable link in `PlaylistFormDialog.tsx`/`PlaylistManageDialog.tsx`).
- [x] **ROXI-16F.02** Collaborative playlists (manual-only collaborative switch + `PlaylistTracksDialog.tsx` inclusion).
- [x] **ROXI-16F.03** Member roles (`viewer`/`contributor`/`editor` invite, role change, and removal in `PlaylistManageDialog.tsx`).
- [x] **ROXI-16F.04** Contributor permissions (`track_meta`-driven UI gating + server-side RBAC enforcement).
- [x] **ROXI-16F.05** Follow (detail toggle + live count + card badges).
- [x] **ROXI-16F.06** Like (detail toggle + live count + card badges).
- [x] **ROXI-16F.07** Public discovery (`Discover` mode querying `/media/playlists/discover`).
- [x] **ROXI-16F.08** Opt-in guest playback (owner toggle constrained to public non-encrypted playlists + backend enforcement).
- [x] **ROXI-16F.09** Contributor-authorized track copying (opt-in checkbox on add + `Copy to my library` action gated by `copy_authorized`).

### ROXI-16G — Offline music

**Task priority:** P1.

**Implementation:** **6/6 locally wired (shipped in Packages 2 & 3: `0848aa1`, `46c8b05`; budget wired to `getConfiguredOfflineBudget()`).** Isolated `roxifile-offline-music-v1` store (`resources/js/lib/offline-music.ts`) with `OfflineMusicStore` metadata & `mergePlaylistIds`, `503` storage auto-prepare, sequential playlist download with progress/cancel, transparent `blob:` playback & `[data-playing-offline]` badge in `useMusicPlayer.ts`/`MusicPlayerBar.tsx`, `/music?view=offline` workspace & `Save playlist offline` in `Music/Index.tsx`/`TrackCollection.tsx`, configurable offline budget tier display, and logout music erasure · **Validation:** Frontend unit tests pass (`media-player-engine.test.ts` & `offline-package3.test.ts` within `166/166`), Chromium `file-manager-browser.mjs` (Package 2 Offline Music save/play/remove) & `offline-restart-browser.mjs` · **Release:** Not ready (live Telegram hardware soak open)

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `0848aa1`, `46c8b05`, `resources/js/lib/offline-music.ts`, `resources/js/lib/media-player-engine.ts`, `resources/js/components/music/{useMusicPlayer.ts,MusicPlayerBar.tsx,TrackCollection.tsx}`, `resources/js/pages/Music/Index.tsx`. Live Telegram/hardware soak open.

- [x] **ROXI-16G.01** Offline track download (`downloadTrackForOffline` wired in `TrackCollection.tsx`/`Music/Index.tsx`).
- [x] **ROXI-16G.02** Per-track progress (spinner/progress percent and playlist sequential progress with cancel).
- [x] **ROXI-16G.03** Offline playlist playback (`downloadPlaylistForOffline` + transparent `blob:` playback in `useMusicPlayer.ts`).
- [x] **ROXI-16G.04** Cached chat music (chat-sourced tracks supported via `503` auto-prepare and `telegram_document_id` streaming).
- [x] **ROXI-16G.05** Storage management (`/music?view=offline` search, configured budget meter from `getConfiguredOfflineBudget()`, clear-all confirmation, and logout erasure).
- [x] **ROXI-16G.06** Exact file verification (incremental SHA-256 verification and strict owner isolation on `roxifile-offline-music-v1`).

### ROXI-16H — Listening statistics

**Task priority:** P1.

**Implementation:** **6/6 locally wired.** Backend records plays/duration/completed/skipped/shared events and returns summary + `top_tracks` (top 10) + `recent_events` (last 20) (no period filters or artist/genre/tag rollups). Production `MusicPlayback.tsx` sends playlist-attributed (`/media/playlists/{pid}/tracks/{tid}/plays` vs `/media/tracks/{tid}/plays`), skip (`pos >= 3s && pos < 85%`), and completion reports, and `Music/Index.tsx` `?view=stats` renders 6 KPIs (`total_plays`, `unique_tracks_played`, `total_listened_seconds`, `completion_rate_pct`, `completed_plays`/`skipped_plays`, `shared_plays`), `top_tracks`, and `recent_events` · **Validation:** PostgreSQL integration tests pass (`tests/media_library.rs` 3/3, `tests/media_playlists.rs` 3/3) + Chromium `test:browser` (`?view=stats`, `?view=recent`, play/playlist-play reporting) · **Release:** Not ready (period filters, artist/genre/tag rollups, and live Telegram/hardware soak open)

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000005_create_media_library.rs`, `database/migrations/2026_12_07_000006_create_media_playlists.rs`, `src/domains/media/{dto,actions,http/handlers}/{library.rs,playlists.rs}`, `resources/js/components/music/MusicPlayback.tsx`, `resources/js/pages/Music/Index.tsx`, `tests/media_library.rs`, `tests/media_playlists.rs`, `tests/frontend/file-manager-browser.mjs`. Verified shared playlist playback attribution and owner stats aggregation.

- [x] **ROXI-16H.01** Play counts.
- [x] **ROXI-16H.02** Actual listening duration.
- [x] **ROXI-16H.03** Unique tracks.
- [x] **ROXI-16H.04** Dashboard statistics (`Music/Index.tsx` `?view=stats` renders 6 KPIs, `top_tracks`, and `recent_events`; no period filters or artist/genre/tag rollups; verified in Chromium `test:browser`).
- [x] **ROXI-16H.05** Shared playback statistics (`MusicPlayback.tsx` calls `POST /media/playlists/{id}/tracks/{track_id}/plays` when playing from a playlist and `?view=stats` displays `shared_plays`; verified in Chromium `test:browser`).
- [x] **ROXI-16H.06** Future completion and skip analytics (`useMusicPlayer.ts`/`MusicPlayback.tsx` report completion and skip events `pos >= 3s && pos < 85%`, and `?view=stats` displays `completed_plays`/`skipped_plays`; verified in Chromium `test:browser`).

### ROXI-16I — Media streaming

**Task priority:** P1.

**Implementation:** Candidate complete for verified HTTP Range streaming (`HEAD`, `206 Partial Content`, `416`, seek/suffix ranges, bounded buffers, backpressure, cancellation, concurrent playback) and `/telegram/documents/{id}/stream` Range recovery with automatic PostgreSQL `file_reference` refresh (`ROXI-16I.08`); live MTProto large-stream soak and client-side encrypted playback remain open · **Validation:** PostgreSQL integration tests pass (`tests/media_streaming_range.rs` 1/1, `tests/telegram_discovery.rs` 10/10 default & `--features grammers-client`, `session_broker` 4/4, `tests/telegram_simulator.rs` QoS/range tests); live Telegram MTProto streaming open · **Release:** Not ready

**Dependencies:** Phases 03, 07, 10, 13; Phase 15 for collaboration (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/transfers/http/handlers/download.rs`, `src/domains/transfers/actions/download.rs`, `src/domains/telegram/{services,actions,http/handlers}/discovery.rs`, `tests/media_streaming_range.rs`, `tests/telegram_discovery.rs`, `tests/telegram_simulator.rs`. Verified `HEAD` (`Accept-Ranges`), `206` byte/mid-seek/suffix ranges, `416`, `401`/`404` access checks, concurrent playback reads, and automatic `FILE_REFERENCE_EXPIRED` -> `get_messages_by_id` refresh -> PostgreSQL persistence -> retry cycle. Live MTProto audio-stream soak remains open.

**2026-12-19 local follow-up on `d20da98` (ROXI-16C, ROXI-16I and ROXI-REF).** [Playback after reconnect](TELEGRAM-SESSIONS.md#playback-after-reconnect) keeps the indexed document bound to the same account. The player checks local authorization only after a failed Telegram stream and links to the existing connection when sign-in is needed. The pending-session regression in `tests/telegram_discovery.rs` covers GET and HEAD, owner isolation, a separate migration conflict and a simulated 206 read after authorization. Five focused PostgreSQL suites passed with Grammers (30 tests) and with default features (26 tests, run serially after concurrent test schema setup exhausted PostgreSQL shared memory).

**Local UI verification.** The production asset build, typecheck, lint, 127 frontend tests, domain layout, formatting and scoped Grammers Clippy passed. Chromium verified the sign-in link, focus on the pending card, retry during a busy response and successful synthetic audio without a second media download for diagnosis. The browser suite passed 88 UX combinations and 19 Persian menu and panel checks. Live Telegram login, playback and release verification remain open.

Implement:

- [x] **ROXI-16I.01** HTTP Range requests.
- [x] **ROXI-16I.02** Partial content responses.
- [x] **ROXI-16I.03** Seek support.
- [x] **ROXI-16I.04** Bounded streaming buffers.
- [x] **ROXI-16I.05** Backpressure.
- [x] **ROXI-16I.06** Cancellation.
- [x] **ROXI-16I.07** Concurrent playback.
- [x] **ROXI-16I.08** Telegram file reference recovery (`read_chunk_with_reference_recovery` + `/telegram/documents/{id}/stream` Range recovery & DB persistence verified in `telegram_discovery` 10/10 default & `grammers-client`; live MTProto soak open).

Encrypted media must be decrypted only within authorized client-side boundaries.

---

## Phase 17 — Frontend Architecture and Complete React Migration

**Priority:** Continuous across all phases.

Use the original Vue application as a visual and behavioral reference.

Do not introduce an entirely different UX without justification.

### ROXI-17A — Design system

**Task priority:** Continuous across all phases.

**Implementation:** Candidate complete (`shadcn/ui` rust-react / `@ui-sdk/react`, Tailwind CSS, Lucide icons, semantic CSS variable tokens, accessible focus/RTL interaction verified across 72 Chromium UX combinations) · **Validation:** `vp check` + `vp build` + Chromium `npm run test:browser` pass · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/PRODUCT-UX.md`, `docs/UX-AUDIT.md`, `resources/js/`, `tests/frontend/file-manager-browser.mjs`, `npm run test:browser` (72 UX combinations + 17 Persian RTL menu/panel reviews passed).

Build a consistent design system using:

- [x] **ROXI-17A.01** shadcn/ui.
- [x] **ROXI-17A.02** Tailwind CSS.
- [x] **ROXI-17A.03** Lucide.
- [x] **ROXI-17A.04** Semantic design tokens.
- [x] **ROXI-17A.05** CSS variables.
- [x] **ROXI-17A.06** Accessible interaction patterns.

Preserve the compact desktop-application feeling of RoxiFile.

Avoid oversized cards, excessive whitespace, unnecessary headings, and decorative components that reduce information density.

### ROXI-17B — Application layout

**Task priority:** Continuous across all phases.

**Implementation:** Candidate complete for core persistent shell, desktop resizable sidebar (`panel-resize.ts` + `AppShell.tsx` separator/drag/keyboard + `localStorage` persistence), responsive mobile drawer, navigation, dialogs/menus, shortcuts, compact transfer UI, and player baseline (`ROXI-UX-03..12`) · **Validation:** `npm run types:check`, `npm run check`, `npm run test:frontend` (`111/111` including `panel-resize.test.ts`), `npm run build`, and Chromium `npm run test:browser` (`[data-testid="sidebar-resizer"]` resize & persistence, **96** UX combinations + **17** Persian RTL reviews) passed · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Persistent `AppShell` with desktop `panel-resize.ts` handle, responsive mobile drawer, non-overlay transfer slot, context menus, popovers, dialogs, toolbars, keyboard shortcuts, and player bar verified in Chromium (`ROXI-UX-03..12` + `file-manager-browser.mjs`); Firefox/Safari QA remains open.

- [x] **ROXI-17B.01** Sidebar.
- [x] **ROXI-17B.02** Top navigation.
- [x] **ROXI-17B.03** Main content.
- [x] **ROXI-17B.04** Resizable panels where justified (`resources/js/lib/panel-resize.ts`, `AppShell.tsx` desktop `role="separator"` drag/keyboard resizer + `localStorage` persistence; verified in `panel-resize.test.ts` & Chromium E2E).
- [x] **ROXI-17B.05** Responsive mobile layout.
- [x] **ROXI-17B.06** Persistent player.
- [x] **ROXI-17B.07** Compact transfer manager.
- [x] **ROXI-17B.08** Context menus.
- [x] **ROXI-17B.09** Popovers.
- [x] **ROXI-17B.10** Dialogs.
- [x] **ROXI-17B.11** Toolbars.
- [x] **ROXI-17B.12** Keyboard shortcuts.

Ensure file lists and playlist lists do not overlap the persistent media player.

### ROXI-17C — State architecture

**Task priority:** Continuous across all phases.

**Implementation:** Feature-local Inertia/React state and framework-independent TypeScript modules in `resources/js/lib/` implemented (`file-selection`, `catalog-clipboard`, `ui-preferences`, `tus-client`/`tus-offline-recovery`, `media-player-engine`, `offline-storage-arch`, `roxif001-crypto`, `components/sharing`) · **Validation:** `npm run types:check`, `npm run test:frontend` (`111/111` including `catalog-clipboard.test.ts`), and Chromium `npm run test:browser` (`Ctrl+C`/`Ctrl+X`/`Ctrl+V` & clipboard bar across folders) passed · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** See `resources/js/lib/` (`catalog-clipboard.ts` + `Files/Index.tsx` + `AppShell.tsx` sign-out clear), `tests/frontend/*.test.ts` (`111/111`), and `tests/frontend/file-manager-browser.mjs`.

Prefer React/Inertia and feature-local state. Adopt Zustand only if a measured or concrete cross-component state need warrants it.

Possible state boundaries:

- [x] **ROXI-17C.01** File selection (`file-selection.ts`).
- [x] **ROXI-17C.02** File manager preferences (`ui-preferences.ts`, `catalog-ui.ts`).
- [x] **ROXI-17C.03** Transfer UI (`tus-client.ts`, `tus-offline-recovery.ts`, `TransferManager`).
- [x] **ROXI-17C.04** Music player (`media-player-engine.ts`).
- [x] **ROXI-17C.05** Playback queue (`media-player-engine.ts` & `music-player-state.test.ts`).
- [x] **ROXI-17C.06** Offline status (`offline-pins.ts`, `offline-storage-arch.ts`).
- [x] **ROXI-17C.07** Clipboard (`resources/js/lib/catalog-clipboard.ts` owner-scoped Copy/Cut/Paste across folders via `POST /files/bulk`, `sessionStorage` sync, `Ctrl/⌘+C/X/V`, clipboard bar in `Files/Index.tsx`, sign-out clear in `AppShell.tsx`; verified in `catalog-clipboard.test.ts` & Chromium E2E).
- [x] **ROXI-17C.08** Connection status (Account Settings & Admin/Telegram status inventory).
- [x] **ROXI-17C.09** Encryption UI (`roxif001-crypto.ts` client crypto engine; protected UI wiring baseline).
- [x] **ROXI-17C.10** Workspace UI (`components/sharing/` & `sharing-state.test.ts`).

Do not place every application concern into global stores.

Keep transport engines, encryption modules, and offline-storage engines independent of React where practical.

Use Inertia for ordinary page data and navigation.

Use TanStack Query only where independently managed API server state is genuinely needed.

Avoid duplicate authoritative state between Inertia, Zustand, and TanStack Query.

### ROXI-17D — Large lists

**Task priority:** Continuous across all phases.

**Implementation:** Local candidate complete (`@tanstack/react-table` v9 `useTable`, `@tanstack/react-virtual` `useVirtualizer` at `>= 100` rows, server-side pagination `per_page` 1..=200 & `page`, keyset/cursor pagination, configurable `25/50/100/200` page sizes + `PaginationBar` go-to-page controls in Files & Music, bounded selection, and atomic bulk actions) · **Validation:** `file_catalog` (14/14), `discovery_tags` (4/4), `api_v1_and_webhooks` (3/3), `observability_and_caching` (3/3), `media_library` (3/3), `npm run test:frontend` (100/100 including `large-list-pagination.test.ts`), and `npm run test:browser` (150-file virtualization + page-size/go-to-page E2E) passed · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `package.json`, `src/domains/catalog/{dto,actions}/listing.rs`, `src/domains/media/dto/library.rs`, `resources/js/lib/catalog-ui.ts`, `resources/js/components/ui/PaginationBar.tsx`, `resources/js/pages/{Files,Music}/Index.tsx`, `tests/frontend/large-list-pagination.test.ts`, `tests/frontend/file-manager-browser.mjs`, `tests/observability_and_caching.rs`. Sustained 10k-row memory/FPS benchmarks remain open.

Use:

- [x] **ROXI-17D.01** TanStack Table (`@tanstack/react-table` v9 `useTable` wired in `resources/js/pages/Files/Index.tsx`).
- [x] **ROXI-17D.02** TanStack Virtual (`@tanstack/react-virtual` `useVirtualizer` active when `>= 100` rows, verified in Chromium E2E with 150 files).
- [x] **ROXI-17D.03** Server-side pagination.
- [x] **ROXI-17D.04** Cursor pagination where appropriate.
- [x] **ROXI-17D.05** Efficient selection.
- [x] **ROXI-17D.06** Bulk actions.
- [x] **ROXI-17D.07** Configurable page sizes (`25/50/100/200` selector persisted in `localStorage` in Files + `PaginationBar` in Music; backend validated `1..=200`).
- [x] **ROXI-17D.08** Go-to-page controls (`PaginationBar` numeric page jump + Prev/Next + `?page=...` server query).

Measure unnecessary renders and memory consumption.

### ROXI-17E — Localization

**Task priority:** Continuous across all phases.

**Implementation:** Local UI localization complete across EN/FA & RTL/LTR including validation/server error localization (`localized-errors.ts` + `RequestError`/`errorLabel` + auth/account forms), transfer status, file metadata, and locale date/number formatting · **Validation:** `npm run test:frontend` (`111/111` including `localized-errors.test.ts`) and `npm run test:browser` (Persian `/account/password` validation alert, **96** UX combinations + **17** Persian RTL menu/panel reviews) passed · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/UX-AUDIT.md`, `resources/js/lib/localized-errors.ts`, `resources/js/lib/catalog-ui.ts`, `resources/js/components/account/{AccountFields,SocialAuthSection}.tsx`, `resources/js/pages/Auth/AccountForm.tsx`, `tests/frontend/localized-errors.test.ts`, `tests/frontend/{file-manager-browser,ux-audit-browser}.mjs`. Unmapped custom third-party/provider diagnostic strings still fall back to concise status messages or sanitized pass-through.

Preserve:

- [x] **ROXI-17E.01** English.
- [x] **ROXI-17E.02** Persian.
- [x] **ROXI-17E.03** RTL.
- [x] **ROXI-17E.04** LTR.
- [x] **ROXI-17E.05** Localized validation (`localized-errors.ts` Laravel Rust rule & auth/domain validation map wired across `AccountFields.tsx`, `AccountForm.tsx`, and `SocialAuthSection.tsx`; verified in `localized-errors.test.ts` & Chromium `/account` E2E).
- [x] **ROXI-17E.06** Localized errors (`RequestError` JSON `{ message, errors }` extraction + `localizeServerError` / `errorLabel` HTTP 400–507 & technical-error redaction in `catalog-ui.ts` & `localized-errors.ts`; verified in `localized-errors.test.ts` & Chromium E2E).
- [x] **ROXI-17E.07** Localized transfer status.
- [x] **ROXI-17E.08** Localized file metadata.
- [x] **ROXI-17E.09** Appropriate date and number formatting.

Test shadcn dialogs, menus, popovers, portals, and tooltips in RTL.

### ROXI-17F — Accessibility

**Task priority:** Continuous across all phases.

**Implementation:** Local candidate complete (`a11y.ts` focus/menu/WCAG contrast utilities, `AppShell.tsx` polite route announcer & mobile drawer `aria-modal`, `Files/Index.tsx` modal `aria-modal`/`aria-labelledby` & vertical menu arrow/`Home`/`End`/`Escape` navigation, `Gallery/Index.tsx` viewer `Tab`/Shift+`Tab` focus trap, initial focus, `Escape` focus restore & RTL arrow keys, reduced-motion CSS/WebGL, semantic tokens passing 13-pair WCAG AA matrix) · **Validation:** `npm run test:frontend` (**115/115** including `a11y.test.ts` & `reduced-motion.test.ts`) and Chromium `npm run test:browser` (route announcer, modal `aria-labelledby`, menu `End`/`Home`/`Escape`, gallery viewer focus restore, **96** UX combinations across 13 semantic contrast pairs & AXTree focusable-name checks + **17** Persian RTL checks) passed; manual NVDA/VoiceOver assistive-tech & external WCAG certification remain open · **Release:** Not ready

**Dependencies:** ROXI-01D; ongoing with feature phases (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `resources/js/lib/a11y.ts`, `resources/js/layouts/AppShell.tsx`, `resources/js/pages/{Files,Gallery}/Index.tsx`, `resources/css/app.css`, `tests/frontend/a11y.test.ts`, `tests/frontend/reduced-motion.test.ts`, `tests/frontend/{file-manager-browser,ux-audit-browser}.mjs`. Manual screen-reader / assistive-tech walkthrough & external WCAG certification remain release gates.

- [x] **ROXI-17F.01** Keyboard navigation (`Files/Index.tsx` catalog & context-menu arrow/`Home`/`End`/`Escape`/`Tab` handling, `Gallery/Index.tsx` RTL/LTR viewer shortcuts, `AppShell.tsx` skip-to-content & keyboard sidebar resizer).
- [x] **ROXI-17F.02** Focus management (`a11y.ts` `nextMenuFocusIndex`/`nextTrappedFocusIndex`, `Gallery/Index.tsx` viewer focus trap + trigger restoration on close, `Files/Index.tsx` `Modal` focus return, `AppShell.tsx` mobile drawer trigger restoration).
- [x] **ROXI-17F.03** Accessible dialogs (`aria-modal="true"` + `aria-labelledby` heading linkage on `AppShell.tsx` mobile drawer, `Files/Index.tsx` `Modal` `<dialog>`, and `Gallery/Index.tsx` viewer `[role="dialog"]` + `Escape`/cancel dismissal).
- [x] **ROXI-17F.04** Accessible menus (`Files/Index.tsx` `[role="menu"]` / `[role="menuitem"]` vertical keyboard navigation + `AppShell`/`Files` `@ui-sdk` dropdown menus verified in `runMenuUXAudit`).
- [x] **ROXI-17F.05** Appropriate ARIA usage (`role="status"` / `aria-live="polite"`, `role="separator"`, `aria-modal`, `aria-labelledby`, `aria-orientation`, `aria-selected`, and `aria-current="page"` verified across `Accessibility.getFullAXTree` in 96 modes).
- [x] **ROXI-17F.06** Screen-reader labels (`[data-testid="route-announcer"]` polite route status in `AppShell.tsx`, viewer position live region in `Gallery/Index.tsx`, and zero unnamed focusable controls across `Accessibility.getFullAXTree`).
- [x] **ROXI-17F.07** Reduced-motion support (global CSS plus live WebGL preference handling; helper and Chromium tests cover switching and cleanup).
- [x] **ROXI-17F.08** Contrast requirements (`a11y.ts` WCAG 2.1 luminance helpers + `ux-audit-browser.mjs` 13 semantic pairs — text/card/popover/primary/secondary/muted/mutedSurface/accent/danger/sidebar/sidebarAccent `>= 4.5:1` and ring/input `>= 3.0:1` — verified across light/dark EN/FA).

---

## Phase 18 — Caching, Database Optimization and Concurrency

**Priority:** P0/P1.

### ROXI-18A — Native Laravel caching

**Task priority:** P0/P1.

**Implementation:** Local candidate complete (`src/observability/cache.rs` owner-scoped fail-open `get_or_load_bounded` + post-commit invalidation for `tags`, `saved_searches`, `media_chats`, `music_stats`, `storage_capabilities`, revision/fingerprint-keyed catalog & `storage::quota::usage` caching, and `ROXI-18A.07` `AdminDashboardDbStats` fingerprint + epoch cache with `update_user`/`set_user_suspension` invalidation) · **Validation:** `observability_and_caching` (**5/5** both default & `--features opentelemetry`), `distributed_consistency` (**3/3**), `file_catalog` (**14/14**), `admin_observability` (**3/3**), `discovery_tags` (**4/4**), `media_library` (**3/3**), `telegram_simulator quota` (**3/3** + 1 ignored private cluster test) under `CACHE_STORE=memory`; live Redis cluster failover benchmarks open · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/observability/cache.rs` (`catalog_epoch`, `admin_dashboard_epoch`, `get_or_load_bounded`), `src/domains/catalog/{dto,actions}/listing.rs`, `src/domains/identity/actions/administrators.rs`, `src/domains/storage/actions/quota.rs`, `tests/observability_and_caching.rs`, `tests/distributed_consistency.rs`. Never caches auth allow decisions; owner isolation enforced in keys (`roxi:v1:u{owner}:*`).

Use Laravel's native cache abstractions.

Investigate caching for:

- [x] **ROXI-18A.01** File metadata (`list_files` + `properties` cached via owner epoch & state fingerprint).
- [x] **ROXI-18A.02** Folder navigation (`list_directories` + `breadcrumbs` cached via owner epoch & state fingerprint).
- [x] **ROXI-18A.03** Storage connection capabilities.
- [x] **ROXI-18A.04** Tag metadata.
- [x] **ROXI-18A.05** Chat discovery.
- [x] **ROXI-18A.06** Music metadata.
- [x] **ROXI-18A.07** Dashboard statistics (`AdminDashboardDbStats` fingerprint + `admin_dashboard_epoch` cached via `get_or_load` in `administrators.rs`; invalidated post-commit in `update_user`/`set_user_suspension`; auth/live probes stay uncached; verified in `observability_and_caching` 5/5).
- [x] **ROXI-18A.08** Search configuration.
- [x] **ROXI-18A.09** Expensive derived values (`storage::quota::usage` 3-CTE aggregate cached via epoch + table state digest).

Use bounded and versioned caching.

Define invalidation explicitly.

Do not cache security-sensitive allow decisions without a documented consistency strategy.

### ROXI-18B — Database optimization

**Task priority:** P0/P1.

**Implementation:** Candidate complete (`database/migrations/` composite indexes, partial indexes, GIN JSONB/trigram indexes using `roxi_search_normalize`, foreign keys, constraints, transactions, and owner/row locks across all 10 domains) · **Validation:** Verified in `docs/DATA-MODEL.md` + 62 PostgreSQL integration tests across 14 suites; live query-plan release profiling open · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/DATA-MODEL.md`, `database/migrations/2026_12_*.rs`, `tests/{file_catalog,discovery_tags,media_library,media_playlists,sharing_workspaces}.rs`. Live production `EXPLAIN ANALYZE` profiling under production data scale remains open.

Inspect actual PostgreSQL query plans.

Optimize:

- [x] **ROXI-18B.01** File listings.
- [x] **ROXI-18B.02** Folder trees.
- [x] **ROXI-18B.03** Tags.
- [x] **ROXI-18B.04** Smart folders.
- [x] **ROXI-18B.05** Music pagination.
- [x] **ROXI-18B.06** Chat synchronization.
- [x] **ROXI-18B.07** Shared resources.
- [x] **ROXI-18B.08** Workspace access.
- [x] **ROXI-18B.09** Active transfers.
- [x] **ROXI-18B.10** Transfer ledgers.
- [x] **ROXI-18B.11** Proxy history.

Use appropriate:

- [x] **ROXI-18B.12** Composite indexes.
- [x] **ROXI-18B.13** Partial indexes.
- [x] **ROXI-18B.14** GIN indexes.
- [x] **ROXI-18B.15** Trigram indexes.
- [x] **ROXI-18B.16** Foreign keys.
- [x] **ROXI-18B.17** Constraints.
- [x] **ROXI-18B.18** Transactions.
- [x] **ROXI-18B.19** Row locks.

Avoid N+1 queries.

### ROXI-18C — Distributed consistency

**Task priority:** P0/P1.

**Implementation:** Local candidate complete — PostgreSQL owner/row locks, durable lease/fence tokens, monotonic ACK ledgers, atomic sharing counters, fingerprint/epoch durable-state recovery on lost invalidation/broadcast events (`ROXI-18C.07`), bounded PostgreSQL `40P01`/`40001` deadlock/serialization retry (`src/observability/db_retry.rs`, `ROXI-18C.11`), and Redis-independent recovery fallbacks implemented locally; multi-host production HA soak open · **Validation:** `tests/distributed_consistency.rs` (**3/3**), `tests/observability_and_caching.rs` (**5/5**), local PostgreSQL races (`file_catalog`, `tus_http`, `sharing_grants`, `durable_upload`), SIGKILL worker crashes, and opt-in Valkey outage tests passed · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Verified across Phase 5–10 & 15 tests (`ROXI-05E/F`, `ROXI-06E`, `ROXI-08A`, `sharing_grants`), `src/observability/db_retry.rs`, `src/domains/catalog/actions/listing.rs`, `tests/distributed_consistency.rs` (`3/3`), and `tests/observability_and_caching.rs` (`5/5`). Deployed multi-host HA cluster chaos remains open.

Test:

- [x] **ROXI-18C.01** Concurrent uploads.
- [x] **ROXI-18C.02** Concurrent quota reservation.
- [x] **ROXI-18C.03** Concurrent file operations.
- [x] **ROXI-18C.04** Concurrent sharing changes.
- [x] **ROXI-18C.05** Concurrent grant consumption.
- [x] **ROXI-18C.06** Worker crashes.
- [x] **ROXI-18C.07** Lost events (`tests/distributed_consistency.rs`: out-of-band DB commit without `bump_catalog_epoch` recovers via `owner_catalog_fingerprint`, and unbroadcast active transfer row surfaces directly via `/transfers/status`).
- [x] **ROXI-18C.08** Stale cache entries (`src/observability/cache.rs`: versioned owner keys, post-transaction commit invalidation across tags/saved searches/media/capabilities/admin, fail-open fallback; `tests/observability_and_caching.rs`).
- [x] **ROXI-18C.09** Expired locks.
- [x] **ROXI-18C.10** Redis outages (opt-in local Valkey outage & restart tests passed; deployed HA Redis open).
- [x] **ROXI-18C.11** Database deadlocks (`src/observability/db_retry.rs` `retry_on_deadlock` recovering PostgreSQL SQLSTATE `40P01` & `40001` with telemetry counter; verified in `tests/distributed_consistency.rs`).

Use durable state and explicit conflict handling.

### ROXI-18D — Resource budgets

**Task priority:** P0/P1.

**Implementation:** Local candidate complete (`src/config/budgets.rs` `ResourceBudgets`, `src/observability/budgets.rs` `InFlightPartGuard` & `evaluate_budgets`, `src/observability/cache.rs` `get_or_load_bounded` max-value-bytes guard, `SpoolStorage` bounded spool limits, `/proc/self/{status,fd}` probes, `AdminOverview` `resource_budgets` report + `/admin/metrics` Prometheus gauges) · **Validation:** `tests/distributed_consistency.rs` (**3/3**), `tests/observability_and_caching.rs` (**5/5** default & `--features opentelemetry`), `tests/admin_observability.rs` (**3/3**), and `tests/persistent_spool.rs` passed · **Release:** Not ready

**Dependencies:** Phase 01; ongoing with each domain (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/config/budgets.rs`, `src/observability/{budgets,cache,metrics}.rs`, `src/domains/identity/actions/administrators.rs`, `src/domains/transfers/services/engine/durable/spool/`, `tests/{distributed_consistency,observability_and_caching,admin_observability,persistent_spool}.rs`. Production OS cgroup/ulimit & sustained host soak remain open.

Define limits for:

- [x] **ROXI-18D.01** Active transfers (`ResourceBudgets::max_active_transfers` + `evaluate_budgets` check & Prometheus gauge).
- [x] **ROXI-18D.02** Active Telegram sessions (`ResourceBudgets::max_active_telegram_sessions` + `evaluate_budgets` check).
- [x] **ROXI-18D.03** In-flight parts (`ResourceBudgets::max_in_flight_parts` + atomic `try_acquire_in_flight_part` / `InFlightPartGuard`).
- [x] **ROXI-18D.04** Open file descriptors (`ResourceBudgets::max_open_fds` + `/proc/self/fd` `evaluate_budgets` check).
- [x] **ROXI-18D.05** Database connections (`DB_MAX_CONNECTIONS` / `ResourceBudgets::max_db_connections` configured pool limit & `evaluate_budgets` check).
- [x] **ROXI-18D.06** Pending jobs (`ResourceBudgets::max_pending_jobs` + `evaluate_budgets` check).
- [x] **ROXI-18D.07** Process memory (`ResourceBudgets::max_process_memory_bytes` + `/proc/self/status` `VmRSS` `evaluate_budgets` check).
- [x] **ROXI-18D.08** Spool usage.
- [x] **ROXI-18D.09** Cache capacity (`ResourceBudgets::{max_cache_entries, max_cache_value_bytes}` + `get_or_load_bounded` oversized-payload skip guard).

Use Rust's bounded concurrency primitives and native Laravel infrastructure.

---

## Phase 19 — Administrative Dashboard and Observability

**Priority:** P1.

Implement a comprehensive administrative dashboard.

### ROXI-19A — Administrative dashboard

**Task priority:** P1.

**Implementation:** Local candidate complete (`GET /admin/overview`, `GET /admin/audit-logs`, `PATCH /admin/users/{id}/suspension`, `/admin/users`, Redis & Reverb TCP probes `ROXI-19A.10/.11`, Spool `fstatvfs`, host CPU/RAM telemetry, Mesh counts, `resource_budgets`, `Admin/Dashboard.tsx` UI) · **Validation:** `tests/admin_observability.rs` (**3/3**), `tests/observability_and_caching.rs` (**6/6** default & `--features opentelemetry`), `tests/account_security.rs` (**23/23**), and Chromium `npm run test:browser` passed · **Release:** Not ready

**Dependencies:** Phases 03, 05, 09; ongoing telemetry (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000007_create_admin_audit_and_suspension.rs`, `src/domains/identity/actions/{administrators.rs,auth.rs}`, `src/domains/identity/http/handlers/{administrators.rs,account.rs}`, `src/observability/reverb.rs`, `resources/js/pages/Admin/Dashboard.tsx`, `tests/{admin_observability,observability_and_caching,account_security}.rs`. Verified `admin_observability` (3/3), `observability_and_caching` (6/6), & `account_security` (23/23). Live deployed multi-host Redis/Reverb/Worker soak & web role escalation intentionally withheld.

Support:

- [x] **ROXI-19A.01** User management (listing, name edit, manual verification, password-confirmed suspension & durable audit logs delivered; web role escalation & account deletion intentionally withheld).
- [x] **ROXI-19A.02** Storage connections.
- [x] **ROXI-19A.03** Telegram session status.
- [x] **ROXI-19A.04** Active transfers.
- [x] **ROXI-19A.05** Worker status (reserved job count & oldest queued job age in `/admin/overview` and `Admin/Dashboard.tsx`).
- [x] **ROXI-19A.06** Queue status.
- [x] **ROXI-19A.07** Workflow status.
- [x] **ROXI-19A.08** Proxy monitoring.
- [x] **ROXI-19A.09** Database health.
- [x] **ROXI-19A.10** Redis health (500ms TCP `PING`/`+PONG` health & latency probe against `REDIS_URL` in `/admin/overview` and `Admin/Dashboard.tsx`).
- [x] **ROXI-19A.11** Reverb connectivity (`src/observability/reverb.rs` 500ms TCP probe over `BROADCAST_CONNECTION`/`REVERB_HOST`/`REVERB_PORT`/`REVERB_SCHEME`, exposed via `/admin/overview`, `/admin/metrics` `roxifile_reverb_*`, and `Admin/Dashboard.tsx`; verified in `observability_and_caching` 6/6).
- [x] **ROXI-19A.12** Spool utilization (reserved bytes, active reservations & `fstatvfs` free/total disk probe in `/admin/overview` and `Admin/Dashboard.tsx`).
- [x] **ROXI-19A.13** Storage quotas.
- [x] **ROXI-19A.14** Transfer failures.
- [x] **ROXI-19A.15** Recent security events.

2026-12-06 — Owner-requested usability increment (ROXI-02B / ROXI-03B.04a / ROXI-19A.01): native Inertia /admin/users protected by authenticated verified administrator membership; paginated 50-row list with public account fields only, current/admin role badges, ordinary-account display-name edit and explicit manual email verification. Writes require correct current administrator password and throttle, lock and recheck actor hash/verified membership, lock target, forbid self/peer-admin updates and reject role escalation fields. Role navigation is a lazy shared server-checked capability, not authority. No web role assignment, suspension, account deletion, credential reset, private user file or Telegram session access. Structured security events only, durable audit remains open. Trusted OS operator commands user:create-admin (interactive hidden password and confirmation, native validated email and minimum 12 characters/72-byte bcrypt ceiling, atomic new verified account + membership, rejects existing email) and user:promote-admin EMAIL --verify --confirm (existing account only, idempotent and preserves existing passwords) restricted to local/test environment; no production bootstrap claim. Account Settings can create pending personal connections for verified users only; request fields cannot select a foreign owner or authorize a session; reuses pending records, local configured route only, no browser-provided proxy URI. New telegram:connect uses exclusively owner-assigned proxy and configured application credentials with terminal-only phone/OTP/2FA input and existing fenced runtime. Browser auth UI, web proxy management, QR/bot workflow and real new-account authorization still open. No legacy database, worktree or branch changes. Account security suite 23/23, TUS regression 32/32 (one opt-in private Redis test ignored), 60/60 frontend tests, TypeScript, scoped lint, production build and domain layout guard passed. No new schema migration. No commit/push.

2026-12-07 — ROXI-19A local Admin Dashboard UI completion: added `GET /admin` Inertia `Admin/Dashboard` handler (`src/domains/identity/http/handlers/administrators.rs`, registered in `src/domains/identity/http/handlers/account.rs`) rendering `AdminOverview` metric cards (health, users, Telegram sessions, storage, uploads, downloads, proxies, jobs/workflows) and `SecurityAuditEntry` audit log table (`resources/js/pages/Admin/Dashboard.tsx`) with `router.reload` refresh and Overview/Users navigation. Updated `resources/js/pages/Admin/Users.tsx` with Overview/Users navigation, `Suspended` badge, and password-confirmed Suspend/Unsuspend inline controls calling `PATCH /admin/users/{id}/suspension`, and updated `resources/js/layouts/AppShell.tsx` Administration sidebar link to `/admin`. Verified `cargo test --test admin_observability` (2/2), `cargo clippy --all-targets -- -D warnings` (default + `grammers-client`), `cargo fmt --check`, `bash scripts/check-domain-layout.sh`, `npm run types:check`, `npm run check`, `npm run test:frontend` (88/88), `npm run build`, and `npm run test:browser` (76 production UX combinations, 17 Persian menu/panel reviews, and Admin Dashboard 390px RTL check). Live Redis/Reverb/Worker/Spool UI panels and admin-wide quota/role CRUD UI remain open.

### ROXI-19B — Observability

**Task priority:** P1.

**Implementation:** Local candidate complete (`tracing` structured events + `X-Request-Id` correlation + `laravel::context` request/transfer/worker/workflow correlation & `src/observability/correlation.rs` low-cardinality `ErrorClass` classification + optional `opentelemetry` Cargo feature forwarding `laravel-rust/opentelemetry` + `src/observability/{cache,metrics,budgets,reverb}.rs` + `GET /admin/overview` + verified-admin Prometheus 0.0.4 `GET /admin/metrics`; external OTLP collector ingest remains open) · **Validation:** `cargo clippy --locked` (default, `grammers-client`, `opentelemetry`), `tests/observability_and_caching.rs` (**6/6** default & `--features opentelemetry`), `tests/admin_observability.rs` (**3/3**), `tests/distributed_consistency.rs` (**3/3**), and `tests/telegram_provider.rs` (**34/34**) passed · **Release:** Not ready

**Dependencies:** Phases 03, 05, 09; ongoing telemetry (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `Cargo.toml` (`opentelemetry` feature), `.env.example` (`OTEL_*`), `src/observability/{mod,cache,correlation,metrics,reverb}.rs`, `src/http/middleware/mod.rs`, `src/domains/transfers/services/{engine/durable/pipeline.rs,worker.rs}`, `src/domains/{catalog,storage}/workflows/`, `src/domains/identity/{actions,http/handlers}/administrators.rs`, `src/domains/identity/http/handlers/account.rs` (`GET /admin/metrics`), `tests/{observability_and_caching,admin_observability,distributed_consistency}.rs`.

Use native Laravel logging and tracing where suitable.

Support:

- [x] **ROXI-19B.01** Structured logs.
- [x] **ROXI-19B.02** Request correlation (`request_correlation_id` middleware + `laravel::context::add("request_id", ...)` in `src/http/middleware/mod.rs`, wired on web + API in `src/app.rs`, tested in `admin_observability` & `observability_and_caching`).
- [x] **ROXI-19B.03** Transfer correlation (`bind_transfer_context` & `transfer_span` in `src/observability/correlation.rs` wired into `pipeline::tick_with_decision`; verified in `observability_and_caching` 6/6 & `telegram_provider` 34/34).
- [x] **ROXI-19B.04** Workflow identifiers (`bind_workflow_context` & `workflow_span` wired into `CopyCatalogFile` & `VerifiedStorageCutover`; verified in `observability_and_caching` 6/6).
- [x] **ROXI-19B.05** Worker identifiers (sanitized `worker_identifier` + `worker_span` wired into `worker::supervise_transfers` supervisor & per-session workers; verified in `observability_and_caching` 6/6).
- [x] **ROXI-19B.06** Error classification (low-cardinality `ErrorClass` HTTP/DB/Network/RateLimit/Quota/Provider taxonomy + HTTP middleware/transfer/workflow counters + `/admin/overview` & `/admin/metrics` `roxifile_errors_total`; verified in `observability_and_caching` 6/6).
- [x] **ROXI-19B.07** OpenTelemetry where supported (optional `opentelemetry = ["laravel-rust/opentelemetry"]` in `Cargo.toml`, `.env.example` `OTEL_*`, `opentelemetry_{compiled,configured}` status in `/admin/overview` & `/admin/metrics`; verified with `--features opentelemetry` Clippy + test pass).

Metrics should include:

- [x] **ROXI-19B.08** Transfer throughput (`transfer_upload_bytes_total`, `transfer_download_bytes_total`, Prometheus counters).
- [x] **ROXI-19B.09** Upload latency (`transfer_upload_part_avg_latency_ms` & upload part timing in `pipeline.rs`).
- [x] **ROXI-19B.10** Download latency (`transfer_download_chunk_avg_latency_ms` & download chunk timing in `download_cache.rs`).
- [x] **ROXI-19B.11** Part latency (`transfer_upload_part_rpcs_total`, `transfer_upload_part_failures_total`, `transfer_upload_part_avg_latency_ms`).
- [x] **ROXI-19B.12** Retry rates (`transfer_retries_scheduled_total` in `pipeline.rs` + Prometheus `roxifile_transfer_retries_scheduled_total`).
- [x] **ROXI-19B.13** Flood waits (`telegram_flood_waits_total` & `telegram_flood_wait_seconds_total` in `flood.rs`).
- [x] **ROXI-19B.14** Proxy availability.
- [x] **ROXI-19B.15** Active sessions.
- [x] **ROXI-19B.16** Active transfers.
- [x] **ROXI-19B.17** Queue backlog.
- [x] **ROXI-19B.18** Workflow failures.
- [x] **ROXI-19B.19** Database latency.
- [x] **ROXI-19B.20** Cache hit rate (`cache_hits`, `cache_misses`, `cache_errors`, `cache_invalidations`, `cache_hit_rate_percent`, Prometheus `roxifile_cache_*`).
- [x] **ROXI-19B.21** CPU usage (`host_load_1m` parsed from `/proc/loadavg` in `AdminOverview`, `Admin/Dashboard.tsx`, verified in `tests/admin_observability.rs`).
- [x] **ROXI-19B.22** Memory usage (`host_mem_total_bytes` & `host_mem_available_bytes` + `/proc/self/status` `process_rss_bytes` & `/proc/self/fd` `process_open_fds` in `AdminOverview` & `/admin/metrics`).
- [x] **ROXI-19B.23** Disk usage (`spool_disk_total_bytes` & `spool_disk_free_bytes` via `fstatvfs` in `AdminOverview`, verified in `tests/admin_observability.rs`).

Avoid high-cardinality labels and sensitive data exposure.

Provide health, readiness, and liveness checks appropriate to each process role.


### ROXI-19C — Optional Flare integration (Laravel Rust)

**Task priority:** P3 (exploration; non-release-blocking).

**Implementation:** Evaluation complete (`ROXI-19C.01`); native OpenTelemetry + Prometheus prioritized · **Validation:** Open (`19C.02–.04` deferred unless an official `laravel-rust` Flare crate ships) · **Release:** Not ready

**Dependencies:** ROXI-19B structured logging, correlation and OpenTelemetry; stable compatible Flare SDK and reviewed external telemetry policy.
**Acceptance:** Optional, disabled by default, verified with isolated test telemetry and failure injection; core application and workers operate normally without Flare.
**Security:** Explicit operator opt-in; redact secrets, Telegram session data, proxy credentials, authorization headers, private filenames/metadata and protected content before export. Review retention, access, and external data processing before enabling.
**Performance:** Bounded asynchronous export, sampling, timeouts and memory budgets; benchmark transfer/worker overhead; exporter failures must not block requests or transfers.
**Evidence / limitations / commits:** Evaluation (2026-12-13): `laravel-rust 0.3.0` ships built-in `opentelemetry` OTLP export + `laravel::context` + structured `tracing` with no bundled first-party Flare Rust SDK; native vendor-neutral OpenTelemetry (`Cargo.toml` feature `opentelemetry`) + authenticated Prometheus `GET /admin/metrics` are adopted instead, keeping external SaaS vendor lock-in off by default.

- [x] **ROXI-19C.01** Evaluate Flare Laravel Rust SDK compatibility, capabilities, maturity and cost; compare native OpenTelemetry and self-hosted alternatives.
- [ ] **ROXI-19C.02** Add optional configuration and integration for sanitized error/panic reports, structured logs and sampled request/job traces where supported.
- [ ] **ROXI-19C.03** Instrument transfer, Telegram worker, retry/FloodWait, proxy and PostgreSQL operations with safe correlation and low-cardinality attributes.
- [ ] **ROXI-19C.04** Verify redaction, default-off behavior, exporter outage isolation, bounded overhead and documented setup/disable/rollback in an isolated environment.

Preserve native observability and vendor-neutral OpenTelemetry; do not make Flare a required dependency for deployment or change Phase 19 P1 delivery priorities.

---

## Phase 20 — REST API, PWA and External Integrations

**Priority:** P2.

Implement remaining original roadmap capabilities.

### ROXI-20A — REST API

**Task priority:** P2.

**Implementation:** Candidate complete (`api_personal_tokens` SHA-256 hashed Bearer tokens with scopes, `/account/api-tokens*`, `/api/v1/{openapi.json,files,directories,connections,transfers,search,sharing/links,workspaces}` with rate limiting & pagination) · **Validation:** PostgreSQL integration tests pass (`tests/api.rs` 1/1, `tests/api_v1_and_webhooks.rs` 2/2, `tests/account_security.rs` 23/23) · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `database/migrations/2026_12_07_000008_create_api_tokens_and_webhooks.rs`, `src/domains/identity/{dto,actions,http/handlers}/{api_tokens.rs,api_v1.rs}`, `src/routes/api.rs`, `tests/api.rs`, `tests/api_v1_and_webhooks.rs`.

- [x] **ROXI-20A.01** Versioned API.
- [x] **ROXI-20A.02** Scoped API tokens.
- [x] **ROXI-20A.03** Authentication.
- [x] **ROXI-20A.04** File operations.
- [x] **ROXI-20A.05** Folder operations.
- [x] **ROXI-20A.06** Storage connections.
- [x] **ROXI-20A.07** Transfers.
- [x] **ROXI-20A.08** Search.
- [x] **ROXI-20A.09** Sharing.
- [x] **ROXI-20A.10** Workspaces.
- [x] **ROXI-20A.11** Pagination.
- [x] **ROXI-20A.12** Consistent errors.
- [x] **ROXI-20A.13** Rate limiting.
- [x] **ROXI-20A.14** OpenAPI documentation.

### ROXI-20B — Webhooks and automation

**Task priority:** P2.

**Implementation:** Local candidate complete (`3e4aa4a`): HTTPS subscription SSRF/DNS-rebinding validation, redirect prohibition, RFC 2104 HMAC-SHA256 signing over preserved `payload_raw` bytes, `claim_due_deliveries` locking, exponential backoff retry worker (`record_delivery_result`), `webhooks:dispatch` CLI command, and `every_minute()` scheduler task; live remote endpoint soak remains open · **Validation:** PostgreSQL integration tests pass (`tests/api_v1_and_webhooks.rs` 3/3, including wire TCP HTTP signature/retry/failure verification) · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `3e4aa4a` (`database/migrations/2026_12_07_000012_add_webhook_payload_raw.rs`, `src/domains/identity/{dto,actions}/webhooks.rs`, `src/console/webhooks.rs`, `src/console/mod.rs`, `tests/api_v1_and_webhooks.rs`). Live remote HTTPS endpoint soak remains open.

- [x] **ROXI-20B.01** Transfer completion.
- [x] **ROXI-20B.02** File creation.
- [x] **ROXI-20B.03** File deletion.
- [x] **ROXI-20B.04** Sharing events.
- [x] **ROXI-20B.05** Storage events.
- [x] **ROXI-20B.06** Signed webhooks.
- [x] **ROXI-20B.07** Retry behavior (`webhooks:dispatch`, `every_minute()` schedule, `15 * 2^(attempts-1)` exponential backoff & terminal `failed` verified in `tests/api_v1_and_webhooks.rs`).
- [x] **ROXI-20B.08** Delivery history.

### ROXI-20C — PWA

**Task priority:** P2.

**Implementation:** Package 1 wired (`public/manifest.webmanifest`, `public/sw.js` `roxifile-static-v2` static-only allowlist + zero-PII `/offline-shell` navigation fallback denying private `/api/`, `/files/`, `/search`, `/sharing`, `/account` paths, `installPwaLifecycle` registered in `resources/js/app.tsx`, SW update toast & slim offline banner in `AppShell.tsx`, `OfflineCatalogStore`) · **Validation:** Rust `welcome` tests + frontend unit tests + Chromium checks pass; live installed PWA browser-restart QA open · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `public/manifest.webmanifest`, `public/sw.js`, `resources/js/lib/pwa-shell.ts`, `tests/frontend/pwa-shell.test.ts`. Browser installation & offline reload E2E remain open.

- [x] **ROXI-20C.01** Installability.
- [x] **ROXI-20C.02** Appropriate service worker integration.
- [x] **ROXI-20C.03** Offline shell.
- [x] **ROXI-20C.04** Offline catalog access.
- [x] **ROXI-20C.05** Safe cache policies.
- [x] **ROXI-20C.06** Application update handling.

Do not cache private plaintext responses insecurely.

### ROXI-20D — Desktop synchronization foundation

**Task priority:** P2.

**Implementation:** Candidate complete (`protection_devices` verified identity, SHA-256 fingerprints, `/api/v1/sync/changes` delta cursor + directory scoping + `server_revision_fenced` conflict policy, TUS resumable ingress) · **Validation:** PostgreSQL integration tests pass (`tests/api_v1_and_webhooks.rs` 2/2) · **Release:** Not ready

**Dependencies:** Phases 02, 10, 15; API before desktop agent (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/domains/catalog/{dto,actions}/sync.rs`, `src/domains/identity/http/handlers/api_v1.rs`, `tests/api_v1_and_webhooks.rs`. Native desktop client binary intentionally deferred per roadmap rule.

Prepare API contracts for future native desktop agents.

Support:

- [x] **ROXI-20D.01** Device identity.
- [x] **ROXI-20D.02** File fingerprints.
- [x] **ROXI-20D.03** Change detection.
- [x] **ROXI-20D.04** Selective synchronization.
- [x] **ROXI-20D.05** Resumable transfers.
- [x] **ROXI-20D.06** Conflict handling.

Do not build the complete desktop agent before its API and security foundations are ready.

---

## Phase 21 — Multi-Storage, Mesh and Future Capabilities

**Priority:** Mesh is active alongside Telegram. See the [current delivery order](#current-delivery-order) for shared storage and S3 scheduling.

Preserve the original future roadmap.

### ROXI-21A — Multi-storage

**Task priority:** Telegram and Mesh interoperability is active. Defer S3-specific work to the final stage.

**Implementation:** Implemented (`database/migrations/2026_12_14_000001_add_multi_storage_policies.rs`, `src/domains/storage/{dto,actions,http/handlers}/multi_provider.rs`, `src/domains/storage/{dto,actions,http/handlers}/s3.rs`, `src/domains/storage/actions/cross_provider.rs`, `src/domains/storage/services/providers.rs`) · **Validation:** `bash scripts/check-domain-layout.sh`, `cargo fmt --all --check`, strict Clippy across default/`grammers-client`/`opentelemetry`, `multi_provider_storage` (**2/2**), `cross_provider_transfers` (**2/2**), `s3_storage` (**1/1**), and `storage_mesh` (**9/9** + **1 ignored** Redis socket check) passed locally · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `2026_12_14_000001_add_multi_storage_policies.rs`, `src/domains/storage/{dto,actions,http/handlers}/multi_provider.rs`, `PATCH /storage-network/s3/{id}` (`update_policy`), `GET /storage-network/providers{,/selection,/quotas,/health,/reconciliation,/backup-manifest}`, `PUT /storage-network/providers/selection`, `POST /storage-network/providers/replicas/{id}/{verify,recover}`, and `tests/multi_provider_storage.rs`. Local loopback SigV4 S3 & Telegram simulator verified; live external S3/MTProto/physical multi-host failover soak remain open (**Release: Not ready**).

- [x] **ROXI-21A.01** Provider registration (Telegram/S3/Mesh capability registry & overview `GET /storage-network/providers` + `GET /storage-network/capabilities` with redacted credentials).
- [x] **ROXI-21A.02** Storage selection (`storage_provider_preferences` + `GET`/`PUT /storage-network/providers/selection` validating owner authorization, enabled S3, writable/available Mesh roots, and authorized Telegram sessions).
- [x] **ROXI-21A.03** Storage quotas (`s3_storage_connections.quota_bytes` + `PATCH /storage-network/s3/{id}`, HTTP `507` enforcement in `cross_provider.rs`, and unified `GET /storage-network/providers/quotas` across Telegram, S3, and Mesh).
- [x] **ROXI-21A.04** Cross-provider copy (`POST /storage-network/cross-transfers` `copy` with verified SHA-256 readback, S3 multipart streaming <= 5 MiB up to 2 GiB, and `s3_object_replicas`).
- [x] **ROXI-21A.05** Cross-provider migration (`POST /storage-network/cross-transfers` `move`/`migrate` + `/storage-network/cross-transfers/{id}/execute` + `storage:process-cross-transfers` + `VerifiedStorageCutover`).
- [x] **ROXI-21A.06** Verification (`POST /storage-network/providers/replicas/{id}/verify` executing live `HEAD`/ranged `GET` SHA-256 check up to 64 MiB and fail-closed `409` digest verification across transfers).
- [x] **ROXI-21A.07** Provider health (`GET /storage-network/providers/health` aggregating Telegram session/circuit state, S3 `enabled`/`last_probe_ok`, and Mesh device online threshold + available roots).
- [x] **ROXI-21A.08** Reconciliation (`GET /storage-network/providers/reconciliation` performing read-only audit of catalog bindings, orphaned/trashed/drifted/disabled S3 replicas, and failed/unverified/stale transfers).
- [x] **ROXI-21A.09** Backup and recovery (`GET /storage-network/providers/backup-manifest` exporting deterministic `manifest_sha256` without secrets + `POST /storage-network/providers/replicas/{id}/recover` verified S3-to-Telegram restore).

### ROXI-21B — RoxiFile Mesh

**Task priority:** Active alongside Telegram under the [current delivery order](#current-delivery-order).

**Implementation:** Partial (Control Plane `mesh_pairing_tokens` / `mesh_devices` / `mesh_shared_roots` landed in `c995b25`; Zero-Server-Bandwidth `mesh_transfers` + `mesh_signals` + `lan_addrs` + `roxifile-mesh-core` + `roxifile-mesh-agent` landed in `756d2ca`; Wave 1B–3A added browser WebRTC `MeshWebRtcSession`, `crates/roxifile-mesh-android` C-ABI `cdylib`, full Gradle/Kotlin Android app `clients/android-agent/` with SAF/WorkManager/Battery/Wi-Fi/ForegroundService & `roxifile://pair?...` deep link, hardened `systemd` unit, clipboard sharing & HTTP Range gateway; Wave 4C added `MeshRemoteFsClient` & `RemoteRootBrowser.tsx`; Wave 5 added Windows logon-task packaging `packaging/windows/install-service.ps1`, `.github/workflows/release-agents.yml`, `docs/RELEASE-PACKAGING.md`, Linux release agent tarball `dist/roxifile-mesh-agent-linux-x86_64.tar.gz` (`2.3M`), and R8 split-ABI Android release APKs under `<10 MB` (`7.4M` `arm64-v8a`, `5.7M` `armeabi-v7a`); opt-in Iroh 1.7.0 direct QUIC probe and actual Linux agent file transport now verified locally (scoped tickets, stable device keys and auto route selection); self-hosted TLS Iroh relay, QAD and relay-assisted direct discovery verified locally; durable scoped Linux QUIC checkpoints, ACK recovery, root identity pinning, expiry cleanup and reconnect verified locally; separate-host qualification, actual WAN/NAT/restricted-network acceptance, relay operational rollout, physical disk/host recovery, Windows CI runner, release keystore signing, and emulator/device APK UI test remain open; agent DataChannel responder already landed in `6e0fb08`) · **Validation:** Linux release binary (`6.4M`) & tarball (`2.3M`, SHA-256 ok), Android `cargo ndk` (`arm64-v8a` `5.5M`, `armeabi-v7a` `3.7M`), debug universal APK (`16M`) & split R8 release APKs (`7.4M` `arm64-v8a`, `5.7M` `armeabi-v7a`, SHA-256 ok), `roxifile-mesh-android` (1/1), `roxifile-mesh-core` unit (6/6) & E2E (1/1), `roxifile-mesh-agent` (1/1), `bash scripts/check-domain-layout.sh`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `tsc --noEmit`, `vp check` (166 formatted, 149 checked), `tests/frontend/*.test.ts` (95/95) & Vite build passed · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `c995b25` (Control Plane & UI), `756d2ca` (`mesh_transfers` / `mesh_signals`, `roxifile-mesh-core`, `roxifile-mesh-agent`), `f6d5dca` (`MeshWebRtcSession`, `android_ffi`, `systemd` unit, two-peer E2E test), `54f70c1` (`remote_fs.rs`), `34bed2e` (HTTP Range gateway), `f6f5d7c` (`mesh_clipboard_items`), `5c09f70` (`roxifile-mesh-android`, `clients/android-agent/`), `e9fbd2f` (S3 registry, duplicates, host telemetry), `b9e1dae` (`MeshRemoteFsClient`, `RemoteRootBrowser.tsx`), `ff5bbc2` (`packaging/windows/install-service.ps1`, `.github/workflows/release-agents.yml`, `docs/RELEASE-PACKAGING.md`), `4159325` (`compileSdk = 36`, debug APK), and split R8 release APKs (`7.4M` `arm64-v8a`, `5.7M` `armeabi-v7a`) + Linux release tarball (`2.3M`) in `dist/` (gitignored). Cross-platform Windows `.exe` CI build, keystore signing, and physical Android device / emulator UI execution remain next.

Owner-approved feature expansion (2026-12-07): **RoxiFile Storage Mesh** — expose explicitly shared local disks, external drives and mobile storage as remote storage providers in the unified file manager. Access is on demand, without mandatory full synchronization. Devices must be reachable and their agents available; offline content is available only through verified cache or replicas.

Use a separate native Rust agent, with Laravel Rust/PostgreSQL as the **Control Plane** (identity, pairing, least-privilege permissions, presence, LAN/P2P endpoint hints, transfer tickets, metadata sync and WebRTC/Iroh signaling — **0 bytes of file payload traverse the server** whenever direct LAN/P2P succeeds).

- **Device ↔ Device (LocalSend-inspired LAN-first + Iroh QUIC P2P):** Adopt LocalSend's core direct-LAN transfer logic in native Rust (local IP advertisement + optional UDP multicast LAN discovery + two-phase authenticated handshake + ephemeral X25519/ChaCha20-Poly1305 E2EE chunked streaming + resumable `.roxifile.part` + SHA-256 verification) combined with `Iroh` over QUIC/Tokio for NAT traversal/WAN P2P, falling back to a self-hostable relay or HTTPS/WSS only when UDP/direct LAN fails.
- **Browser ↔ Device:** WebRTC DataChannel coordinated via Control Plane SDP/ICE signaling (`mesh_signals`), with an authorized HTTP Range streaming gateway as fallback when direct P2P fails.
- **Providers:** Preserve Telegram and other storage providers through provider capability contracts; no mandatory central file storage.

Existing foundation checklist:

- [ ] **ROXI-21B.01** QUIC transport; evaluate Iroh and Tokio in a two-Linux-device proof of concept. **2026-12-11 local evidence:** Iroh 1.7.0 pinned as opt-in desktop feature `iroh-poc`; `examples/iroh_probe.rs` transferred 8 MiB over direct QUIC with verified SHA-256, three automated tests passed (authorized transfer, unauthorized peer, truncated stream), and two independent Linux processes exchanged the same fixture successfully on loopback with relay disabled. Follow-up ROXI-21B.01B: the actual Linux agent now supports opt-in direct QUIC file transfer, persistent per-device identity, scoped destination tickets, and control-plane automatic mode selection; real agent CLI E2E transferred 4,194,325 bytes on one host with 7,602 metadata JSON bytes and no server file payload. Durable QUIC v2 publication/recovery now passes local lost-ACK and dual-SIGKILL tests; separate-host, real WAN/relay, host-power-loss and physical disk acceptance remain open; see TESTING.md.
- [ ] **ROXI-21B.02** Peer discovery.
- [ ] **ROXI-21B.03** NAT traversal. **2026-12-11:** opt-in custom Iroh relay and QAD integrated; real two-agent TLS relay-assisted loopback transfer with deliberately stale UDP hint found a direct path (4,299,964 direct / 11,899 relay QUIC TX bytes). Distinct physical networks, actual NAT/CGNAT and roaming acceptance remain open.
- [ ] **ROXI-21B.04** Self-hostable relay fallback and authenticated HTTPS/WSS fallback evaluation for UDP-blocked networks. **2026-12-11:** separate `roxifile-mesh-relay` binary with protocol v3, explicit endpoint allowlist, TLS validation, per-client ingress rate limit and optional QAD. Forced relay-only test verified 4,194,325 file bytes, zero direct QUIC TX, 5,169,414 relay QUIC TX; untrusted CA and non-enrolled endpoint rejected. Real restricted network, operational deployment, allowlist rotation/revocation and WAN load acceptance remain open. See `docs/MESH-RELAY.md`.
- [x] **ROXI-21B.05** Device authentication (`c995b25` bearer tokens + `756d2ca` mutual HMAC-SHA256 one-time transfer ticket handshake in `roxifile-mesh-core`).
- [ ] **ROXI-21B.06** Encrypted transport (LAN `X25519` + `ChaCha20-Poly1305` E2EE & WebRTC DTLS client landed; `Iroh` QUIC WAN transport remains open). Direct QUIC uses Iroh peer authentication and the existing scoped framed E2EE transfer; local file transport tested, WAN remains open.
- [x] **ROXI-21B.07** Direct filesystem access confined to explicitly shared roots (`ConfinedRoot` canonicalize + traversal & symlink-escape defense in `crates/roxifile-mesh-core/src/confined_fs.rs` and Control Plane validation).
- [x] **ROXI-21B.08** Device registry, QR/short-lived pairing, heartbeats, online/offline and last-seen status, key rotation and immediate revocation (`c995b25` Control Plane, agent API & `tests/storage_mesh.rs`; QR UI & agent-side secure key storage remain open with native agents).
- [ ] **ROXI-21B.09** Linux Rust agent first (agent source, unprivileged systemd unit and verified historical x86_64 archive available). 2026-12-11: persisted root pin (configured/canonical path, Linux device/inode), live availability and statvfs capacity reporting; replacement directory rejected across actual agent restart; original root restored. Physical removable/NAS lifecycle, filesystem UUID/remount behavior and live release acceptance remain open.
- [ ] **ROXI-21B.10** Remote-device storage provider with paginated list/stat, ranged read, resumable write, rename/move/delete, health, capacity, and explicit capability discovery (`crates/roxifile-mesh-core/src/remote_fs.rs` RPC, `MeshRemoteFsClient` + `RemoteRootBrowser.tsx`, and live agent DataChannel responder `webrtc_responder.rs` landed; catalog write/rename UI remains open).
- [x] **ROXI-21B.11** Storage Network UI: device tiles, storage capacity, shared roots, separate read/write/delete grants, connection type (LAN/direct/relay), stale metadata and actionable offline errors; responsive RTL (`c995b25` `/storage-network` UI & AppShell navigation landed; live offline/stale transfer warnings polish with agent integration).
- [ ] **ROXI-21B.12** Device-to-device and cross-provider transfers (including Telegram): avoid central data relay where possible, durable checkpoints, integrity verification, cancellation, retry, QoS, bandwidth limits and dual-progress reporting. 2026-12-11: Linux QUIC v2 journal and 1 MiB durable checkpoints, scope-bound source digest/prefix verification, atomic no-replace publication and durable receipt; two real agent SIGKILL/restart fixture resumed 1,048,576 of 4,194,325 bytes via TLS relay. Expiry plus 24-hour grace cleanup validates ownership/lock/binding and never unlinks final files. Follow-up: bounded separate 20-ticket incoming/outgoing snapshots, in-progress-first/FIFO ordering, local round-robin single outgoing attempt per cycle, active QUIC ticket refresh/cancellation, configurable payload pacing (8 MiB/s per direction default), receiving filesystem reserve (64 MiB default), terminal ticket expiry and idempotent owner cancellation implemented. Real local forced-relay cancellation stopped after 1,048,576-byte checkpoint in 0.375 s without publication; subsequent recovery fixture and API priority/expiry/cancellation tests passed. Follow-up: rolling 30-minute scoped source lease, renewal within 5 minutes, 24-hour hard lifetime, expiry-independent journal identity, QUIC v3 protocol capability and destination-authorized PostgreSQL publication fence implemented. Cancellation and publication authorization are mutually exclusive row updates; destination reports durable receipt before encrypted ACK, matching completion replay accepted. Local API, renewed-checkpoint recovery and final publication denial tested. Follow-up: PostgreSQL serialized admission and durable transfer-row reservation for scoped QUIC, global 16/account 4/device direction 1/unordered peer 1, exact source size, fresh capacity and 64 MiB free-space floor; device + Linux st_dev volume grouping, immutable root identity, conservative terminal holds, shared-root deletion guard. Isolated API 3/3 including concurrent last global slot, account and device/peer admission, alias-root capacity and cancellation drain passed. Mesh 22/22 and local direct/relay restart recovery passed. 2026-12-13 (Telegram Track Step 4): added `storage_provider_transfers` & `s3_object_replicas`, verified `Telegram ↔ S3` bridge + staged `Telegram ↔ Mesh` / cross-account transfers + cancel lifecycle + `CrossProviderTransferPanel.tsx` (`cross_provider_transfers` 1/1 in both builds). Background workers for staged Mesh/cross-account transfers, unresolved publication with missing/changed destination or revoked destination credentials, operator resolution, same physical volume across registered device IDs, actual filesystem quotas/reservations, user priorities, dual-progress and sustained large-file qualification remain open. See the [2026-12-20 Linux Telegram copy checks](TRANSFER-ENGINE.md#telegram-and-linux-mesh-copies) for the server-assisted path and remaining release work.
- [ ] **ROXI-21B.13** Authorized browser file access and HTTP Range media streaming; bounded buffering, backpressure and playback priority (`34bed2e` Range gateway, `RemoteRootBrowser` ranged P2P chunk download, and agent `webrtc_responder.rs` DataChannel responder landed; browser `<video>`/`<audio>` streaming player hook remains open).
- [ ] **ROXI-21B.14** Offline transfer queue, reconnect/resume, idempotency, source-version fencing, disconnected drive and changed-file handling; distinguish cached metadata from available content. 2026-12-11: local QUIC lost-ACK replay, source-version mismatch and changed destination identity rejection verified; replacement root offline across restart, no data written there, original root resumed from durable offset. Expired receipt cleanup preserves the final inode and SHA-256. Physical unplug/remount, host reboot, retry/expiry control-plane lifecycle and cross-platform recovery remain open.
  - 2026-12-12: independent destination receipt reconciliation implemented and locally validated (PostgreSQL API 5/5, Mesh 29/29, two real Linux agent processes with retired ticket and receiver restart; 4,194,325 bytes and original inode preserved; no source restart or central file payload). Unacknowledged verified journals and unresolved fenced reservations are retained. See TESTING.md. Missing/changed destination, revoked destination credentials, operator resolution and distinct-host acceptance remain open.
- [ ] **ROXI-21B.15** Windows and macOS native agents (cross-platform release workflow and Windows install script present; platform runtime, service lifecycle, tray/secure updates and ARM64/NAS validation open).
- [ ] **ROXI-21B.16** P1 Low-power native Android Rust storage agent (ahead of `ROXI-04D` S3): hybrid architecture (~95% shared Rust core `roxifile-mesh-core` compiled as `cdylib` via `cargo-ndk` with size/speed release profile `opt-level = "z"`, `lto = true`, `strip = true` for `Iroh`/QUIC, LAN E2EE, WebRTC & zero-GC 64 KiB chunk streaming; ~5% thin Kotlin/Android shell via JNA/WorkManager/ForegroundService + native `DocumentsContract` SAF folder confinement (`SafStorageBridge.kt`) & `roxifile_mesh_send_staged_file` loopback-tested (`2/2`), producing R8 split APKs `7.7M` `arm64-v8a` / `5.8M` `armeabi-v7a` under `<10 MB`; live physical device E2E test & keystore release signing remain next). Must enforce strict battery and device-load budgets: zero busy-polling, Android Doze-friendly sleep when idle, on-demand wakeup and Foreground Service strictly scoped to active transfers, unmetered Wi-Fi & battery/charging floors, and bounded concurrency/RAM so the phone stays cool and battery drain stays negligible. Secondary iOS evaluation later without promising continuous iOS background availability. Physical Android 16 arm64 native regression executed via ADB on 2026-12-11 (10/10 passed) and updated 2026-12-14 on physical Android 16 (`2c2a8520`, SDK 36, `arm64-v8a`): **18/18** native ARM64 tests passed (`roxifile_mesh_android` 3/3 including v2 SAF index & photo backup policy FFI, `roxifile_mesh_core` 14/14, `two_peer_zero_server_bandwidth` 1/1), host crates **30/30**, fresh `app-arm64-v8a-debug.apk` (`13M`) installed and resumed live (`MainActivity`, PID `30828`, deep-link `roxifile://pair?...`, zero `logcat` errors); live two-device transfer via Android UI, power/Doze measurements and release keystore signing remain open.
- [x] **ROXI-21B.17** Distributed permission-aware metadata indexing/search and optional mobile photo backup (2026-12-14 Slice L local implementation: `2026_12_14_000002_create_mesh_index_and_storage_pools.rs` `mesh_indexed_entries` + `mesh_mobile_backup_policies`, `storage/{dto,actions,http/handlers}/mesh_index.rs`, `POST /api/v1/mesh/index`, `GET /api/v1/mesh/photo-backup-policy`, `GET /storage-network/index/search` hiding revoked/non-readable roots & reporting honest `content_reachable` vs offline cached metadata, `PUT/GET/DELETE /storage-network/mobile-backups`, and `tests/mesh_index_and_pools.rs` `1/1`; plus Android `roxifile_mesh_sync_index_v2` / `roxifile_mesh_photo_backup_policy_v2` FFI & Kotlin `SafStorageBridge.walkIndexedEntries` verified in host + physical Android 16 tests `2c2a8520`; live background WorkManager photo upload soak against physical server remains open).
- [x] **ROXI-21B.18** Optional storage pooling, placement policies, verified replicas and failover; no claim of offline availability without a verified accessible copy (2026-12-14 Slice L local implementation: `storage_pools` + `storage_pool_members`, `storage/{dto,actions,http/handlers}/mesh_pools.rs`, `primary_with_failover`/`most_free_space`/`redundant_mirror` placement resolution + live read failover `GET/POST/DELETE /storage-network/pools*`, `available_now: false` fail-closed guard when only offline/unverified copies exist, and `tests/mesh_index_and_pools.rs` `1/1`; multi-host production failover soak remains open).
- [ ] **ROXI-21B.19** Security boundary: device-scoped least-privilege grants, authenticated encrypted transport, replay protection, root confinement, symlink/path traversal and mount-swap defense, revocation, audit, quotas and rate limits. No arbitrary shell execution or whole-disk access by default. 2026-12-11: persisted Linux root identity checks and fd-relative janitor with openat2 beneath/no-symlinks/no-cross-mount constraints; local directory replacement, expired/locked/unknown/corrupt journal and symlink tests pass. Complete fd-relative data path and independent security acceptance remain open.
  - 2026-12-12: Linux scoped LAN receiver shares QUIC durable checkpoint, source digest, exact root/path/size, fresh ticket snapshots, admission/lease, no-replace publication fence and independent receipt handling. Destination capability 1 negotiated by heartbeat and immutable lan_scoped transfer field; old Linux destinations cannot receive new unscoped LAN jobs and transport mode cannot be switched. Legacy non-Linux LAN remains separate. Updated Android C ABI sender checks pending scope and admission before sending, preserving existing wire/ABI. Local TCP CLI direct/fence denial/expired receipt restart passed; isolated API and native tests listed in TESTING.md. Independent cryptographic LAN device identity/transcript hardening, Windows/macOS/Android inbound scoped publication, fleet/interactive pacing parity, physical cross-host/phone and independent security acceptance remain open.
  - 2026-12-13: Linux authenticated LAN v2 uses mutually pinned Ed25519 raw public keys in TLS 1.3, full encrypted inner handshake, no v1 fallback, immutable endpoint pins and proof of possession in PostgreSQL. API 7/7, native core 22/22, actual two-process local TCP direct/fence denial/expired receipt recovery and QUIC regression pass. Android v2 source integration implemented (host FFI 4/4, ARM64 cross-build and Kotlin compilation passed); independent review, trusted deployment, physical Android/cross-host and non-Linux inbound acceptance remain open.
  - 2026-12-13: Secure control plane and identity lifecycle implemented in stages: strict client origins/redirect refusal and route HTTPS guard, signed 120s process session with PostgreSQL-exclusive claims, credential retirement preserving publication holds, deliberate password-confirmed replacement enrollment with fresh grants and audit. Isolated API 9/9 + Admin 3/3 and Mesh 36/36 passed before final password-confirmed token rotation UI/test amendment. Final review and regression pending; deployed TLS proxy, active-session credential theft/attestation limitations and independent security acceptance remain open.
- [ ] **ROXI-21B.20** Evaluate shared pairing/transport/heartbeat/relay crates with Roxi Remote Commander; keep storage authorization independent from remote command execution and preserve domain-first folder-first Action/DTO/Handler boundaries.
- [ ] **ROXI-21B.21** Acceptance: isolated Linux-to-Linux direct and relayed transfers, blocked UDP, NAT/CGNAT, interruption/resume, concurrent ranged playback, checksum mismatch, revocation, cross-account denial, malicious paths, unplugged volume and offline UI; measure throughput, memory, relay overhead and QoS. Platform-specific tests required before each agent release.
- [ ] **ROXI-21B.22** *(P3 — Optional / Low Priority)* Direct client-to-Telegram zero-server-bandwidth transfer mode with automatic server fallback: allow native agents (independent `grammers-client` session on device) and later browsers (independent MTProto-over-WSS session in Web Worker) to probe direct Telegram DC reachability, upload/download file payloads directly to/from Telegram (0 server bandwidth) and commit verified metadata (`chat_id`, `message_id`, `size`, `sha256`) to the Control Plane, automatically falling back to the RoxiFile server path whenever Telegram is blocked/unreachable or no independent client session is configured. Never share the server's `auth_key` with clients (`AUTH_KEY_DUPLICATED` prevention).
- [x] **ROXI-21B.23** *(P3 — Optional / Low Priority)* Cross-device & Web Clipboard Sharing ("Send from Clipboard" style): opt-in `mesh_clipboard_items` (`2026_12_07_000017`, web & `/api/v1/mesh/clipboard` API, auto-expiring TTL, target-device scoping, UI card in `StorageNetwork/Index.tsx` & `tests/storage_mesh.rs`, zero background clipboard scraping). Client-side E2EE envelope for encrypted blobs & direct LAN clipboard push remain incremental improvements.

- [ ] **ROXI-21B.24 — Mesh Live Monitoring & Configurable QoS Policies (P1).** Control-plane admission policy and live admin snapshot implemented and locally validated 2026-12-11. PostgreSQL singleton revisioned policy, admin password confirmation, audit and atomic updates under the admission lock; 5-second visible-page polling, occupied/available/draining slots, queue, reservations, reported bytes and saturation counts. Default limits unchanged; lowering limits preserves existing reservations. API tests 6/6, frontend typecheck/lint/build and layout check passed. Agent-side bandwidth and payload throughput telemetry locally verified in .24A; priority and local adaptive arbitration implemented in .24B; account-first advisory fleet sharing and playback-aware pacing locally verified in .24C; atomic cooperative fleet grants locally implemented in .24D; hard wire-level shaping, real multi-host/WAN and physical pressure qualification, deployed admin/API UI interaction and coordinated production migration/rollout remain open. See TESTING.md.
  - 2026-12-12 local follow-up: all eight Mesh migrations applied to development `roxi_storage` in batch 26 after verified backup; 459/0/35 full Rust regression, strict all-target Clippy and Chromium Admin QoS editor/snapshot interaction passed. The browser used synthetic HTTP fixtures; deployed multi-host/WAN and production rollout remain open.

- [x] **ROXI-21B.24A — Agent-side QoS Policy Distribution & Live Throughput Telemetry (P1, local implementation).** Revisioned central per-direction 1–1024 MiB/s ceilings (default 8), Linux scoped QUIC heartbeat policy, strictest local/central cap and free-space floor, refresh per payload chunk, stale-policy fail closed; authenticated bounded agent samples, admin aggregate measured payload averages and effective cap ranges. Isolated PostgreSQL API 6/6, Mesh feature 23/23, default Agent check, strict Clippy, TypeScript/lint/build and two-process direct QUIC static and mid-transfer policy change verified. 12,582,933 bytes verified SHA-256, 39,281 metadata JSON bytes and zero control-plane file payload. Older v3 agents do not enforce the new policy until upgraded; no production migration, deployment or cross-platform release. See TESTING.md.

- [ ] **ROXI-21B.24B — Transfer Priority, Fair Scheduling & Adaptive QoS (P1).** Local implementation: persisted low/normal/high queue priority, two-minute priority aging (four minutes low to high), admitted-work-first per-device 20-ticket windows, bounded per-source attempt rounds; opt-in Linux scoped QUIC I/O-backpressure pacing and successful authorized WebRTC range-read protection, admin toggle, priority and throttle-reason metrics. API 6/6, Mesh 25/25, strict Clippy, frontend typecheck/lint/build and direct 12 MiB policy-reload regression passed. Follow-up .24C implements playback-buffer feedback and advisory account/device shares. Follow-up .24D serializes and fences cooperative grants; remaining physical network/disk pressure, utilization-aware arbitration and deployed admin/API UI interaction acceptance. No production migration/deployment. See TESTING.md.

- [x] **ROXI-21B.24C — Playback-aware QoS & Distributed Bandwidth Arbitration (P1, local implementation and validation).** Native Music page and reusable player reuse the authorized storage-preview feedback reporter and existing owner-scoped Redis pressure; Linux QUIC heartbeat receives ephemeral playback state and optional per-direction fleet share. Account-first equal share of reserved device lanes (including requesting device prospectively), runtime expiry, 50% active / 25% at-risk ceilings, admin controls and binding-reason metrics. API 7/7 including private Redis, Mesh 26/26, frontend 96/96, strict scoped Clippy, production-component Chromium browser fixture, 32 MiB browser/QUIC simultaneous test, physical Android ARM64 14/14 passed. Real browser buffer wait 3,056 ms, 2→0.5→2 MiB/s on both Agents; exact SHA-256, zero Mesh file payload in mock control plane. No hard aggregate shaper, live production HTTP/DB/browser-to-Agent end-to-end, multi-physical-host QUIC, Android QUIC or rollout. See TESTING.md.

- [x] **ROXI-21B.24D — Distributed Bandwidth Lease & Hard Budget Enforcement (P1, local cooperative payload implementation).** Durable per-device/direction PostgreSQL grants serialized with admission and policy updates. Account-first demand shares bounded by available budget, 20-second conservative server hold, 10-second client TTL from request initiation (Linux suspend-aware clock), per-process session fencing, zero grant fail-closed, scoped ticket/admission gating and bounded frame writes. Budget changes cannot invalidate outstanding holds; idle/disconnected demand releases capacity after expiry. PostgreSQL API 7/7 plus Redis 1/1, Mesh 27/27, expired-frame recovery, scoped Clippy, frontend typecheck/lint/build and two-agent playback/rate regression passed. Two accounts/three concurrent source requests 16+16+32 MiB/s under 64 MiB/s, after third source expiry 32+32; both directions checked. Remaining: distinct physical Linux peers, malicious/modified or cloned clients, network-wire-level shaping, clock/DB failover qualification, utilization-aware spare allocation and live rollout. See TESTING.md.

- [x] **ROXI-21B.14A — Durable Publication & Receipt Reconciliation (P0, local implementation and validation).** Existing publication fence and reservation bind a destination-only metadata receipt endpoint to the original ticket fingerprint, exact size/digest and enrolled root identity. Retired ticket stays retired; identical receipt replay is idempotent. Linux bounded journal scan verifies the original visible inode (or pre-marker hard link) and full digest, syncs file/parent, retries independently of the sender and retains unacknowledged verified evidence. Acknowledged journals become eligible for existing expiry cleanup; unknown publication holds capacity and prevents root deletion. UI distinguishes unknown publication from ordinary failure. Isolated PostgreSQL API 5/5, Mesh 29/29, real same-host two-process QUIC receipt failure/restart fixture (4,194,325 bytes, no retransmission, zero control-plane file payload), scoped Mesh Clippy and frontend check passed. Parent .12/.14/.19 remain open: missing/replaced file or revoked destination requires operator reconciliation, verified orphan holds may persist, large-file rehash/backoff and external physical-host qualification remain open. No production deployment. See TESTING.md.

Historical delivery order (2026-12-07), superseded by the [current delivery order](#current-delivery-order).
- **Wave 1 (P1 — Storage Mesh Core & Agents):** Shared `roxifile-mesh-core` crate, `Iroh`/QUIC two-Linux-device PoC, Linux Rust agent (`ROXI-21B.01–.10`), browser HTTP Range streaming & Telegram ↔ Mesh transfers (`ROXI-21B.12–.13`), and the low-power native Android Rust storage agent (`ROXI-21B.16`).
- **Wave 2 (P1 — Account Security & Core UX):** Encrypted Vault UI (`ROXI-14B/14C`), TOTP 2FA & Passkeys (`ROXI-02A.13/.14`), Web Telegram browser auth (`ROXI-03B`), and Admin worker/spool panels (`ROXI-19`).
- **Wave 3 (Release Validation Gates):** Live MTProto & two-device `Iroh`/NAT/relay soak, PHP-vs-Rust benchmarks (`ROXI-25`), staging/backup-restore drill (`ROXI-26`), and external security audit (`ROXI-23`).
- **Wave 4 (P2/P3 — Optional & Future):** S3-compatible object storage (`ROXI-04D`), AI organization (`ROXI-21C`), product extraction (`ROXI-21D`), optional direct client-to-Telegram zero-server-bandwidth mode (`ROXI-21B.22`), and cross-device/web E2EE clipboard sharing (`ROXI-21B.23`).

Do not implement a custom networking protocol without security review.

### ROXI-21C — AI-assisted organization

**Task priority:** P2/P3.

**Implementation:** Implemented (opt-in local Ollama `/api/embeddings` + offline lexical fallback for semantic search, content indexing, auto-tagging, media recommendations, smart organization, and scoped/rate-limited TTS API alongside Wave 3B SHA-256 duplicate detection `ROXI-21C.04`; live external Ollama model inference tuning remains optional local QA) · **Validation:** `tests/discovery_ai.rs` (2/2), `tests/discovery_duplicates.rs` (1/1), `tests/api_v1_and_webhooks.rs` (3/3), `cargo clippy --locked --all-targets -- -D warnings`, `scripts/check-domain-layout.sh`, and frontend `types:check`/`check`/`test:frontend`/`build` passed · **Release:** Not ready

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Wave 3B implemented `src/domains/discovery/{actions,dto,http/handlers}/duplicates.rs`. 2026-12-14 local completion implemented migration `2026_12_14_000003_create_ai_organization_tables.rs`, `src/domains/discovery/{dto,services,actions,http/handlers}/ai.rs`, `/ai/*` web routes, `POST /api/v1/tts` (`tts:synthesize` scope + `roxi:v1:u{owner}:tts_rl` per-user `429` limiter), and `resources/js/components/search/AiOrganizationPanel.tsx` in `Search/Index.tsx`, strictly enforcing opt-in `403` gating, SSRF base-URL checks, owner isolation, and encrypted/protected transfer boundary exclusion (`protected_header IS NOT NULL OR protected_metadata IS NOT NULL`).

Investigate native Laravel capabilities and appropriate integrations for:

- [x] **ROXI-21C.01** Semantic file search (`GET /ai/search`, cosine similarity over `file_content_indexes` + concept/keyword boost; `tests/discovery_ai.rs` 2/2).
- [x] **ROXI-21C.02** Content indexing (`POST /ai/index`, `file_content_indexes`, local Ollama `/api/embeddings` + lexical fallback, refuses/skips encrypted files; `tests/discovery_ai.rs` 2/2).
- [x] **ROXI-21C.03** Automatic tagging (`POST /ai/auto-tag`, `file_ai_suggestions`, optional create/assign in `discovery_tags`/`discovery_tag_assignments`; `tests/discovery_ai.rs` 2/2).
- [x] **ROXI-21C.04** Duplicate detection (Wave 3B: `GET /files/duplicates` SQL digest grouping & `tests/discovery_duplicates.rs` 1/1).
- [x] **ROXI-21C.05** Media recommendations (`GET /ai/recommendations/media`, owner-scoped taste/novelty scoring over `media_tracks` excluding encrypted files; `tests/discovery_ai.rs` 2/2).
- [x] **ROXI-21C.06** Smart organization (`GET /ai/organize/plan`, `POST /ai/organize/apply` using `catalog::{create_directory, bulk_edit}` on unencrypted root files; `tests/discovery_ai.rs` 2/2).
- [x] **ROXI-21C.07** Audit and preserve the existing text-to-speech API, including scoped authentication and rate limits (legacy routes/api.php -> `POST /api/v1/tts` with `tts:synthesize` Bearer scope, WAV PCM output / `?metadata=true`, and per-user cache rate limit `429`; `tests/discovery_ai.rs` 2/2).

Preserve encrypted-data boundaries.

### ROXI-21D — Product extraction readiness

**Task priority:** P2/P3.

**Implementation:** Deployed `27be199` on `Roxi` (Priority 2.4 extracted shared framework-independent workspace crate `crates/roxifile-core` with `content_type`, `exif`, `range`, and `storage_contracts`, keeping only `serde` as a dependency and enforcing zero `laravel`/`laravel-rust`/`tokio-postgres`/`redis`/`axum`/`grammers` coupling via `scripts/check-domain-layout.sh`; monolith deployment preserved with extraction boundaries documented in `docs/PRODUCT-EXTRACTION.md`) · **Validation:** `bash scripts/check-domain-layout.sh` OK, `cargo fmt --all -- --check` OK, strict `cargo clippy --locked --workspace --all-targets -- -D warnings` & `--features grammers-client` OK, `cargo test --locked -p roxifile-core` **10/10**, `tests/media_gallery.rs` **4/4**, `tests/media_streaming_range.rs` **1/1**, `tests/cross_provider_transfers.rs` **4/4**, `tests/local_volume_storage.rs` **5/5** passed · **Release:** Deployed `27be199` (no premature service split)

**Dependencies:** Phases 04, 20; Telegram stabilization; mesh requires device security (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `crates/roxifile-core/` (`src/{lib,content_type,exif,range,storage_contracts}.rs`), re-exports in `catalog/actions/entries.rs`, `media/services/exif.rs`, `transfers/services/range.rs`, and `storage/services/providers.rs`, plus boundary guidance in `docs/PRODUCT-EXTRACTION.md`.

Keep appropriate shared modules reusable by:

- [x] **ROXI-21D.01** RoxiMedia (`roxifile_core::{content_type, range, storage_contracts}` + extraction contract in `docs/PRODUCT-EXTRACTION.md`).
- [x] **ROXI-21D.02** RoxiGallery (`roxifile_core::{exif, content_type, range, storage_contracts}` + extraction contract in `docs/PRODUCT-EXTRACTION.md`).
- [x] **ROXI-21D.03** RoxiChat (`roxifile_core::{content_type, storage_contracts}` + extraction contract in `docs/PRODUCT-EXTRACTION.md`).
- [x] **ROXI-21D.04** Future RoxiTel services (`roxifile_core::{content_type, range, storage_contracts}` + extraction contract in `docs/PRODUCT-EXTRACTION.md`).

Do not prematurely split the application into independent deployments.

---

## Post-S3 Track — Trust, Privacy, Telegram Transparency & Consent Center (`ROXI-TRUST`)

**Task priority:** Post-S3 (owner scheduling decision, 2026-12-21 — queued after `ROXI-04D.03–.04` and the S3 portions of `ROXI-04A`/`ROXI-21A`).

**Implementation:** Implemented (Packages A `91d89e5`, B `2f84d33`, and C `946ccdd` all deployed live on `Roxi` at `ran=129 pending=0`) · **Validation:** Local automated checks + live `Roxi` deploy checks passed for Packages A–C (live browser QA, live Telegram QA & external crypto audit/pen-test open) · **Release:** Not ready

**Dependencies:** S3 final stage complete (per [Current delivery order](#current-delivery-order)); coordinates with `ROXI-03`, `ROXI-MTG`, `ROXI-14`, `ROXI-16`, `ROXI-20A`, `ROXI-21C`, `ROXI-23A`.
**Acceptance:** Follow [docs/TRUST-AND-PRIVACY.md](TRUST-AND-PRIVACY.md) in full. Every checklist item implemented, verified in EN/FA + RTL/LTR, and backed by automated tests (including negative tests proving `ROXIF001` Protected items, Telegram sessions, and encryption keys never leak to optional sharing, AI, or MCP paths).
**Security:** Enforce true opt-in (default OFF), granular per-purpose consent, versioned consent ledger, hard `ROXIF001` exclusion, no 2FA password persistence, and honest server-side MTProto / disconnect disclosures. Never ship dark patterns or privacy penalties.
**Performance:** Keep disclosure cards, consent reads, and access logs lightweight and owner-indexed; no background polling or heavy scans.
**Evidence / limitations / commits:** Specification created 2026-12-21 in `docs/TRUST-AND-PRIVACY.md`. Package A (`ROXI-TRUST.01–.06`, zero database migrations, committed & pushed in `91d89e5` above `f7e4c8b`, `34` files): `src/http/handlers/privacy.rs`, `src/domains/identity/{dto,actions,http/handlers}/trust.rs`, `src/domains/identity/actions/security.rs`, `src/domains/identity/http/handlers/account.rs`, `Spool::remove_deleted_account_spools`, `resources/js/lib/trust-privacy.ts`, `resources/js/pages/Privacy/Index.tsx`, `resources/js/components/account/SecurityOverviewSection.tsx`, `VaultSection.tsx`, `UploadDialog.tsx`, `TransferManager.tsx`, `FileProperties.tsx`, `Files/Index.tsx`, `Welcome.tsx`, `PublicHeader.tsx`, `AppShell.tsx`, `AccountSettings.tsx`, `docs/SELF-HOSTING.md`, `docs/SECURITY.md`. Verified locally: `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, strict Clippy workspace (`1m 48s`) + `--features grammers-client` (`1m 41s`) + `trust_and_privacy` (`1m 08s`) OK, `tests/trust_and_privacy.rs` **5/5** (`0.65s`), `tests/account_security.rs` **23/23** (`12.33s`), `tests/welcome.rs` **4/4** (`0.27s`), `npm run check` (`270` formatted / `0` warnings or errors in `251` files), `npm run types:check` OK, `npm run test:frontend` **197/197**, `npm run build` (`2.07s`). `npm run test:browser` skipped due to host CPU load (`load average: 3.02, 3.68, 3.45`). **Deployed live on `Roxi` (`91d89e5`):** release binary (`--features grammers-client`, `138M`, max `GLIBC_2.39`, SHA-256 `afc4322fdf88b47544a99db30156890af43864594ef2b4c99d09301afa87d5c6`), backup at `/opt/roxifile-releases/91d89e5/previous/`, `migrate:status` `ran=128 pending=0` (batch 12 unchanged), `spool:audit-orphans: 0`, `6/6` supervisor services `RUNNING` (`altr-tunnel` pid 47877 and `valkey-tls-proxy` pid 113 untouched), `df -h /opt`: `620G / 593G / 28G` free (`96%`), local (`127.0.0.1:8000` with `Host` header) & public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `nosniff`, `Canonical` matching origin), and `401` on `/account/security-overview` & `/account/data-export`; public asset SHA-256 hashes matched (`build/manifest.json`: `385b09f5cfd00cc1f3129dd53c0031f57cb3df112caf74f39dabd48182ac3541`, `sw.js`: `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `build/assets/app-DkckVXFh.js`: `8feba29f4c85747af3723d8381c70ed107e0d4801b77cdfe3264769a924d5035`, `build/assets/app-JaqIxP8j.css`: `4f2e646ebbca7b6d3c1ba3946272f617d307189d85890a0a4f72f1335229b7bc`). **Package B (`ROXI-TRUST.07–.10`, zero database migrations, committed & pushed in `2f84d33` above `3963584`, `26` files):** `src/domains/telegram/services/privacy.rs` (`TELEGRAM_CLIENT_DEVICE_MODEL = "RoxiFile Web"`, safe zeroizing `RedactedSecret`, deterministic `redact_log_text`), `runtime.rs` (`Runtime::connection_params` device label + log redaction), `registry.rs` (`SessionLease` redacted `Debug`), `browser_auth.rs` (`RedactedSecret` wrapping OTP/2FA/bot tokens + log redaction), `session_manager.rs` & `events.rs` (log redaction), `dto/actions/http/handlers/connections.rs` (`RemoteSignOutOutcome`, `DisconnectTelegramConnectionResult`, `telegram_session_name`, `disconnect_connection_with_remote_logout` distinguishing `user_disconnected_remote_signed_out` / `user_disconnected_local_only` / `user_disconnected` with full local snapshot erasure), `resources/js/lib/trust-privacy.ts`, `resources/js/components/telegram/TelegramTrustDisclosures.tsx`, `TelegramConnectionsSection.tsx`, `NewTelegramConnection.tsx`, `TelegramDrivesTab.tsx`, `TelegramInlineAuthForm.tsx`, `TelegramConnectionCard.tsx`, `TelegramConnectionDetailsDialog.tsx`, `Privacy/Index.tsx`, `docs/TELEGRAM-SESSIONS.md`, `docs/SECURITY.md`. Verified locally: `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, strict Clippy workspace (`1m 40s`) + `--features grammers-client` (`1m 32s`) + `trust_and_privacy` (`1m 46s`) OK, `domains::telegram::services::privacy` **2/2**, `domains::telegram::services::runtime::tests::connection_params_sets_recognizable_device_model_and_preserves_proxy` **1/1**, `tests/telegram_connection_management.rs` **5/5** (`16.71s`), `tests/telegram_connections.rs` **13/13** (`18.71s`), `tests/trust_and_privacy.rs` **6/6** default (`1.86s`) & **6/6** `--features grammers-client` (`4.77s`), `npm run check` (`271` formatted / `0` warnings or errors in `252` files), `npm run types:check` OK, `npm run test:frontend` **200/200**, `npm run build` (`1.81s`). `npm run test:browser` skipped due to host CPU load (`load average: 5.69, 3.28, 2.29`). **Deployed live on `Roxi` (`2f84d33`):** release binary (`--features grammers-client`, `138M`, max `GLIBC_2.39`, SHA-256 `8cd2ca61b6404d4aac58ba4da54a3d9295eae52587fa7f1df31b10fce9422132`), backup at `/opt/roxifile-releases/2f84d33/previous/`, `migrate:status` `ran=128 pending=0` (batch 12 unchanged), `spool:audit-orphans: 0`, `6/6` supervisor services `RUNNING` (`altr-tunnel` pid 47877 and `valkey-tls-proxy` pid 113 untouched), `df -h /opt`: `620G / 604G / 17G` free (`98%`, shared host overlay), local (`127.0.0.1:8000` with `Host` header) & public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `nosniff`, `Canonical` matching origin), and `401` on `/account/telegram-connections`, `/account/security-overview` & `/account/data-export`; public asset SHA-256 hashes matched (`build/manifest.json`: `647d811834cdd17bbd497f411c65dab249a8be04d03fd245bc693f4c0998de36`, `sw.js`: `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `build/assets/app-mPaFZz4p.js`: `c875f211e5345cce10736f3217f4897ef5baa6806379884dc78b7d0a8cb50c5d`, `build/assets/app-CA4kmGMI.css`: `b77218457707e3c665357995f0426de1340ed28e4cb7ce08555f528e8100b211`). **Package C (`ROXI-TRUST.11–.15`, migration #129 `2026_12_29_000001_create_consent_center_and_scoped_ai_mcp`, committed & pushed in `946ccdd` above `f3683a1`, `34` files):** native `tx.schema()` migration (`consent_records`, `music_taste_pseudonymous_signals`, `music_taste_aggregates`, `voluntary_file_contributions`, altered `api_personal_tokens`, `ai_mcp_access_audit_logs`), `src/domains/identity/{models,dto,actions}/consent.rs`, `src/domains/identity/http/handlers/{consent,mcp}.rs`, `src/domains/identity/{models,dto,actions}/api_tokens.rs` (`ResolvedApiToken`, isolated `standard_api` listing), `src/domains/identity/actions/trust.rs` (hard-delete cleanup across all 5 tables), `src/http/middleware/groups.rs` (`require_ai_mcp_token`), `src/domains/identity/http/handlers/account.rs` (10 `/account/consent-center*` routes), `src/routes/api.rs` (`GET /v1/mcp/files`, `POST /v1/mcp/directories`) & `api_v1::openapi`, `resources/js/lib/{trust-privacy,catalog-ui,localized-errors}.ts`, `resources/js/components/account/ConsentCenterSection.tsx`, `AccountSettings.tsx` (`?section=consent`), `Privacy/Index.tsx`, `tests/trust_and_privacy.rs` (+4 integration tests), `tests/frontend/{trust-privacy,localized-errors}.test.ts`. Verified locally: `cargo fmt --all -- --check` OK, `bash scripts/check-domain-layout.sh` OK, strict Clippy workspace (`1m 18s`) + `--features grammers-client` (`1m 19s`) OK, `tests/api_v1_and_webhooks.rs` **4/4** (`3.09s`), `tests/database.rs` **5/5** (`0.36s`), `tests/models_relationships.rs` **8/8** (`0.87s`), `tests/trust_and_privacy.rs` **10/10** default (`1.33s`) & **10/10** `--features grammers-client` (`6.59s`), `npm run check` (`272` formatted / `0` warnings or errors in `253` files), `npm run types:check` OK, `npm run test:frontend` **201/201**, `npm run build` (`7.58s`). `npm run test:browser` skipped due to host CPU load (`load average: 11.29, 8.00, 4.99`). **Deployed live on `Roxi` (`946ccdd`):** release binary (`--features grammers-client`, `139M`, max `GLIBC_2.39`, SHA-256 `c75107d76dc1b2be415d79db35a0a5e39034ab0257fe490dbaf609d06ac1d1e1`), backup at `/opt/roxifile-releases/946ccdd/previous/`, migration #129 (`2026_12_29_000001_create_consent_center_and_scoped_ai_mcp`) applied in batch 13 (`migrate:status`: `ran=129 pending=0`), `spool:audit-orphans: 0`, `6/6` RoxiFile supervisor services `RUNNING` (`altr-tunnel` pid 47877, `valkey-tls-proxy` pid 113, and `roximarket-*` untouched), `df -h /opt`: `620G / 598G / 23G` free (`97%`, shared host overlay), local (`127.0.0.1:8000` with `Host` header) & public HTTPS (`https://t-k4zdyjcy.go.altare.global`) returned `200` on `/up`, `/api/ready` (`{"status":"ready"}`), `/api/version` (`{"laravel":"0.7.0"}`), `/login`, `/privacy`, `/.well-known/security.txt` (`text/plain; charset=utf-8`, `nosniff`, `Canonical` matching origin), `/api/v1/openapi.json` (contains `"/mcp/files"` & `"/mcp/directories"`), and `401` on `/account/consent-center`, `/account/security-overview`, `/account/data-export`, `/account/telegram-connections`, & `/api/v1/mcp/files`; public asset SHA-256 hashes matched (`build/manifest.json`: `a21c114e9401834e52a29cea18c4974a90763db26f07b7f40d2c2ff9be1b8fef`, `sw.js`: `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`, `build/assets/app-CnXm9mOk.js`: `93acb5698e67454f8a79e2bf8530d17f6a55094a50b83f23cf75e0355fbc9855`, `build/assets/app-BV2GAylv.css`: `c2e92a316799900a7285ce8db92a2c05aa7cb524e177d4e6fcafbba14dfce9a0`). Live browser QA, live dedicated-account Telegram verification of `"RoxiFile Web"` / remote revocation (`ROXI-03H`, `ROXI-27A`), independent third-party crypto audit/pen-test (`ROXI-23A`, `ROXI-27A.13`), and signed desktop/mobile releases remain open release gates.

### A. File, Document & Verifiable Trust

- [x] **ROXI-TRUST.01** Distinct `Protected` (end-to-end encrypted `ROXIF001`) vs. `Standard` (server-searchable) badges across files, folders, and upload flows, plus explicit irreversible-loss disclosure for Vault password + Recovery Kit (`roxifile-recovery-v1`) (`trust-privacy.ts`, `Files/Index.tsx`, `FileProperties.tsx`, `UploadDialog.tsx`, `TransferManager.tsx`, `VaultSection.tsx`; `tests/frontend/trust-privacy.test.ts`).
- [x] **ROXI-TRUST.02** Public plain-language Security & Privacy page (EN/FA) with the honest data-boundary table (what is stored, where, and what server/admin can technically see) plus open limitations from `docs/KNOWN-LIMITATIONS.md` (`GET /privacy`, `resources/js/pages/Privacy/Index.tsx`, linked from `Welcome.tsx`, `PublicHeader.tsx`, `AppShell.tsx`).
- [x] **ROXI-TRUST.03** User-facing Account Activity & Security view: login history, active devices/sessions, connected Telegram sessions, active shares, trusted recipient fingerprints, and one-click revocation (`GET /account/security-overview`, `AccountSettings.tsx?section=activity`, `SecurityOverviewSection.tsx`, `account_password_changed` / `account_sessions_revoked` audit events).
- [x] **ROXI-TRUST.04** Complete user data export and verified hard-deletion flow (account data, files/references, and session snapshots) (`GET /account/data-export?download=1` `roxifile-account-export-v1`, `DELETE /account` throttled `3/min` with current password + `DELETE` confirmation, blocker checks for last admin / other users' managed drives & uploads / active leases, ordered FK deletes + zero-PII `account_hard_deleted` tombstone, `Spool::remove_deleted_account_spools`; `tests/trust_and_privacy.rs` **5/5**).
- [x] **ROXI-TRUST.05** Publish `/.well-known/security.txt` and responsible disclosure contact/policy (`src/http/handlers/privacy.rs::security_txt`, `docs/SECURITY.md`).
- [x] **ROXI-TRUST.06** Verifiable trust package docs & self-hosting baseline complete (`docs/SELF-HOSTING.md`, source-transparency & responsible-disclosure policy in `docs/SECURITY.md`); **open release gates:** independent third-party crypto/security audit & pen-test (`ROXI-23A`, `ROXI-27A.13`) and signed native desktop/mobile client releases.

### B. Telegram Account Connection Trust

- [x] **ROXI-TRUST.07** Tiered least-privilege connection picker presenting options from lowest to highest access: (1) Managed Telegram Quick Drive / Private Channel Drive (`ROXI-MTG`, no login credentials), (2) Personal Bot Token (`--bot`, scoped to one channel/group), (3) Personal MTProto login (`TelegramManagedTierBanner` in `TelegramTrustDisclosures.tsx`, `TelegramConnectionsSection.tsx`, `NewTelegramConnection.tsx`, `TELEGRAM_CONNECTION_TIERS` in `trust-privacy.ts`; `tests/frontend/trust-privacy.test.ts`).
- [x] **ROXI-TRUST.08** Pre-login MTProto honest disclosure card (EN/FA): server-side encryption at rest (not zero-knowledge while active), no 2FA password storage, RPC-only mode (no background chat monitoring, unsolicited messages, or contact dumping), QR login preference, secondary-account recommendation, and pairing with `ROXIF001` for sensitive files (`TelegramMtprotoDisclosureCard` in `TelegramConnectionsSection.tsx` & `TelegramInlineAuthForm.tsx`, `TELEGRAM_MTPROTO_DISCLOSURES` in `trust-privacy.ts`, `Privacy/Index.tsx`).
- [x] **ROXI-TRUST.09** Distinct Disconnect status UI separating *Remotely signed out* from *Disconnected locally (remote sign-out unconfirmed)*, recognizable session name in Telegram (`RoxiFile Web` via `Runtime::connection_params`), and explicit *Telegram → Settings → Devices → Terminate Session* verification instructions (`RemoteSignOutOutcome`, `DisconnectTelegramConnectionResult`, `disconnect_connection_with_remote_logout`, `disconnectStatusPresentation`, `TelegramDisconnectGuidance`, `TelegramConnectionCard.tsx`, `TelegramConnectionDetailsDialog.tsx`, `TelegramDrivesTab.tsx`; `tests/trust_and_privacy.rs` **6/6**).
- [x] **ROXI-TRUST.10** Auditable session/runtime privacy verification checklist (strict redaction of codes/passwords/keys/session IDs in logs; true local invalidation/deletion of encrypted session snapshots on disconnect) (`src/domains/telegram/services/privacy.rs::{RedactedSecret, redact_log_text}`, `SessionLease` redacted `Debug`, `browser_auth.rs`/`runtime.rs`/`session_manager.rs`/`events.rs`, checklist in `docs/TELEGRAM-SESSIONS.md` and `docs/SECURITY.md`; **open live gate:** confirm `"RoxiFile Web"` display & actual remote revocation on a dedicated QA Telegram account).

### C. Opt-In Consent Center, Optional Sharing, Rewards, AI & MCP

- [x] **ROXI-TRUST.11** Versioned Consent Ledger (`consent_records` migration + actions): `user_id`, `purpose_key`, `policy_version`, `state` (`granted`/`revoked`), `scope_json`, `granted_at`, `revoked_at`, and re-consent enforcement whenever a purpose's data scope expands (`database/migrations/2026_12_29_000001_create_consent_center_and_scoped_ai_mcp.rs`, `src/domains/identity/{models,dto,actions}/consent.rs`, `is_purpose_granted_for_version`, `update_consent` rejecting stale `policy_version` with `409`, `revoke_all_consents`; `tests/trust_and_privacy.rs` **10/10**).
- [x] **ROXI-TRUST.12** Settings **Consent Center** UI (EN/FA, all toggles OFF by default, never bundled into Terms of Service): independent per-purpose controls with the 4-line card (*what is shared / what is never shared / why & where / how to disable or delete*) and one-click revocation (`resources/js/components/account/ConsentCenterSection.tsx`, `resources/js/lib/trust-privacy.ts::CONSENT_PURPOSE_CARDS`, `AccountSettings.tsx?section=consent`, `Privacy/Index.tsx`, `tests/frontend/trust-privacy.test.ts`; **open live gate:** browser QA skipped under high host load).
- [x] **ROXI-TRUST.13** Pseudonymized & aggregated music-taste sharing pipeline (genre/artist/listening patterns only, decoupled from user identity, Telegram account IDs, source chats, and strictly excluding `ROXIF001` Protected tracks), plus explicit withdrawal semantics distinguishing revocable personal records from already-aggregated stats (`music_taste_pseudonymous_signals`, `music_taste_aggregates`, HMAC-SHA256 pseudonym hash via `hmac_sha256_hex`, `sync_music_taste_signals`, `withdraw_music_taste_signals`; `tests/trust_and_privacy.rs`).
- [x] **ROXI-TRUST.14** Voluntary points, ratings & badges framework for opted-in contributors (selected files/metadata only) with **zero privacy penalty**: core product features must never be gated behind data-sharing consent (`voluntary_file_contributions`, `contribute_selected_file` rejecting `ROXIF001`/`.roxif` with `422`, `remove_file_contribution`, deterministic badges `first_contributor`/`helpful_curator`/`community_guide`, `core_features_gated: false`; `tests/trust_and_privacy.rs`).
- [x] **ROXI-TRUST.15** Scoped AI & MCP access framework built on hashed, expiring, revocable tokens (`api_personal_tokens`): separate per-task vs. folder-scoped permissions, explicit model-training disclosure (default: never train without separate opt-in), pre-grant accessible-count preview, per-call access audit log, one-click revoke, and hard automated exclusion of `ROXIF001` Protected items, Telegram session snapshots, and encryption keys (`ResolvedApiToken`, `require_ai_mcp_token`, `ai_mcp_access_audit_logs`, `preview_ai_mcp_access`, `create_ai_mcp_token`, `revoke_ai_mcp_token`, `mcp_list_files`, `mcp_create_directory`, `GET /api/v1/mcp/files`, `POST /api/v1/mcp/directories`, `DELETE /account` cleanup; `tests/trust_and_privacy.rs`).

---

## Final Stage Track — Standalone Local-First Mobile App, Hybrid Cloud & Monetization (`ROXI-MOBILE`)

**Task priority:** Final Stage / Step 5 (owner scheduling decision, 2026-12-22 — queued after S3 and `ROXI-TRUST`).

**Implementation:** M1–M3 + `ROXI-MOBILE.15`–`.18` implemented; `ROXI-MOBILE.19` planned (specification in [docs/MOBILE-AND-PRODUCT.md](MOBILE-AND-PRODUCT.md)) · **Validation:** Local Rust, backend PostgreSQL, frontend, APK build, and JVM/UniFFI suites passing; `9c2a70f` (`ROXI-MOBILE.18`) deployed live on `nl-jamasb` ONLY (`ran=134 pending=0`; `Roxi`/`altare` retired per owner); live PSP/IAP credentials, signed APK upload, and multi-device / physical Android hardware QA open · **Release:** Not ready

**Dependencies:** S3 final stage and `ROXI-TRUST` complete (per [Current delivery order](#current-delivery-order)); builds on `ROXI-03`, `ROXI-MTG`, `ROXI-14`, `ROXI-15`, `ROXI-16`, `ROXI-20A/D`, `ROXI-21B.16/22`, `ROXI-21C`, and `ROXI-23A`.
**Acceptance:** Follow [docs/MOBILE-AND-PRODUCT.md](MOBILE-AND-PRODUCT.md) in full. Standalone local-first flows must operate with zero RoxiFile Web/account dependency; optional server features must cleanly disconnect back to local mode, satisfy `ROXI-TRUST` opt-in/privacy boundaries, and pass store/BYOS compliance and Phase 23 security review before release.
**Security:** Enforce independent device-local MTProto sessions (`AUTH_KEY_DUPLICATED` prevention), Android Keystore / iOS Keychain storage, wire-compatible `ROXIF001` encryption, hard exclusion of Protected items/PII from optional taste sharing, zero privacy penalties, and strict copyright/takedown guardrails on public discovery.
**Performance:** Enforce battery/Doze/memory budgets, bounded concurrency, zero busy-polling, and incremental SHA-256 verification on physical Android and iOS devices; do not promise always-on background Mesh hosting on iOS.
**Evidence / limitations / commits:** Specification created 2026-12-22 in `docs/MOBILE-AND-PRODUCT.md`; M1–M3 + `ROXI-MOBILE.15`–`.18` commits `90e8516`, `7f54a91`, `2812736`, `85aa100`, `dc061d1`, `c56d176`, `d97e634`, `166e89f`, `ac14817`, `f929cf1`, `d9c1345`, `9c2a70f` (`9c2a70f` deployed live on `nl-jamasb` ONLY, migration #134 batch `4`, `ran=134 pending=0`, Free Launch Mode active; `Roxi`/`altare` retired per owner). Live PSP/IAP credentials, signed APK upload, `ROXI-MOBILE.19`, and physical Android/iOS hardware release gates remain open.

### M1. Shared Rust Mobile Core

- [x] **ROXI-MOBILE.01** Shared `roxifile-mobile-core` crate unifying `roxifile-mesh-core`, local SQLite catalog/offline verification, and typed UniFFI (or `flutter_rust_bridge`) bindings for Android & iOS. *(M1-A committed `90e8516`; M1-B committed `7f54a91`; M2-A uncommitted adds `delete_folder`/`rename_item`/`set_item_trashed`/`delete_item` & renames `FfiError` `message` → `detail` for Kotlin compatibility; `roxifile_mobile_core.kt` `159K`, `roxifile_mobile_core.swift` `121K`, `roxifile_mobile_coreFFI.h` `50K`, and modulemap; `roxifile-mobile-core` **10/10** & JVM `UniFfiMobileCoreTest` **2/2**.)*
- [x] **ROXI-MOBILE.02** On-device independent `grammers-client` MTProto engine (personal account, bot token, private channel drives, SOCKS5/HTTP CONNECT proxy & system VPN support) with dedicated `RoxiFile Mobile` session identity stored in Android Keystore / iOS Keychain (never sharing `auth_key` with web servers). *(Committed `7f54a91`: `mtproto.rs` — `SessionKeystore`, `SealedFileKeystore` `0600` AES-256-GCM, `MobileProxyRoute`, authenticated loopback `LocalHttpConnectBridge`, `MobileSession` rejecting `"RoxiFile Web"` / foreign formats, `MobileMtprotoClient`; `mtproto_and_ffi` **5/5**; **open live gate:** real-account Telegram MTProto login on physical Android hardware.)*
- [x] **ROXI-MOBILE.03** Native Rust `ROXIF001` Vault encryption/decryption & Recovery Kit engine 100% wire-compatible with `docs/ENCRYPTION.md` and `roxif001-crypto.ts`. *(Committed `90e8516`: `crates/roxifile-mobile-core/src/vault.rs`, streaming & in-memory + `MetadataEnvelope` + zeroized `VaultKey`; bidirectional Node TS ↔ Rust interop passed for both `connection` and `managed_drive` scopes in `roxif001_interop` **1/1**.)*
- [x] **ROXI-MOBILE.04** Battery/Doze/memory budgets and incremental SHA-256 offline cache engine unified across Files, Music, and Gallery. *(Committed `90e8516`: `budget.rs` & `offline_cache.rs` — 64 KiB streaming default, Doze 180s wake interval, honest iOS `MeshBackgroundHost` block, atomic write, unpinned-only LRU eviction, disk corruption quarantine, `reconcile()`; `mobile_core` **4/4**.)*

### M2. Standalone Local-First Mobile App

- [x] **ROXI-MOBILE.05** UI stack decision gate & shell bootstrap (Flutter vs. Android-first Kotlin/Jetpack Compose + Media3 + later SwiftUI; full EN/FA + RTL/LTR; no WebView wrapper). *(Committed `2812736`: **Android-first Native — Kotlin + Jetpack Compose + Media3** in `clients/android-agent/`, Compose BOM `2024.12.01`, Material 3, Media3 `1.5.1`, `RoxiTheme` EN/FA RTL/LTR, `AndroidSecretKeystore`, `UniFfiMobileCoreGateway`, preserved Mesh P2P agent; **open live gate:** physical Android UI/RTL/TalkBack QA.)*
- [x] **ROXI-MOBILE.06** Zero-account standalone onboarding, Files browser, and direct Telegram Drive manager (personal/bot/channel drives without connecting to RoxiFile Web). *(Committed `2812736`: `OnboardingScreen.kt`, `FilesScreen.kt`, `DrivesScreen.kt`, `SettingsScreen.kt`, `RoxiAppViewModel.kt`/`RoxiAppController`, `MainActivity.kt` Compose host; **open live gate:** real-account Telegram MTProto login on physical Android hardware.)*
- [x] **ROXI-MOBILE.07** Native background Music Player (Media3/AVFoundation, lock-screen/Bluetooth controls, queue, crossfade, EQ, offline playlist cache, local channel music sync). *(Committed `85aa100`: `RoxiPlaybackService.kt` Media3 `MediaSessionService`, `RoxiMusicController.kt`, `MusicPlayerModels.kt`/`QueueNavigator`, `MusicScreen.kt` Tracks/Playlists/Queue + SAF audio folder sync + offline playlist pinning, `NowPlayingSheet.kt` with seek/shuffle/repeat/speed/crossfade/5-band EQ/ratings; `MusicGalleryVaultLogicTest` **3/3**, `UniFfiMobileCoreTest` **2/2**; **open live gate:** physical Android Bluetooth/lock-screen/EQ QA & live iOS AVFoundation later.)*
- [x] **ROXI-MOBILE.08** Gallery browser, opt-in automatic camera photo backup (to local Telegram drive or Mesh peer), and on-device `ROXIF001` Vault UX. *(Committed `85aa100`: `LocalThumbnailLoader.kt` refusing `isProtected`, `CameraBackupConfig.kt` default-OFF opt-in `WorkManager` + `CameraBackupPlanner` SHA-256 dedup, `LocalVaultStore.kt` envelope-only storage + rotated Recovery Kit persistence + zeroized session, `GalleryScreen.kt` filter/backup/lightbox, `VaultSheet.kt` + streaming Rust `vault_encrypt_file_path`/`vault_decrypt_file_path`; **open live gate:** physical Android camera backup soak & Vault UX QA.)*
- [x] **ROXI-MOBILE.09** Unified local LAN/QUIC Mesh P2P transfers & SAF confinement (evolving `clients/android-agent/` without requiring central server payload relay; honest iOS background scope). *(Committed `dc061d1`: `crates/roxifile-mobile-core/src/lan_p2p.rs` reusing `roxifile_mesh_core`, `MobileLanReceiverHandle`/`lan_detect_ip_hint`/`lan_send_file_direct` FFI, `LanTransferLinkParser.kt` `roxifile://lan`, 64 KiB SAF staging + SHA-256 cleanup, `DirectLanP2pCard` in `DrivesScreen.kt`, `AndroidManifest.xml` deep link, honest Android Doze / iOS foreground-only scope note; Rust `mtproto_and_ffi` **6/6**, JVM `ServerModeBAndLanP2pTest` **3/3**; **open live gate:** physical two-device Wi-Fi LAN transfer soak & QUIC hardware QA.)*

### M3. Optional RoxiFile Server Connect, Four-Path Sharing & Music Intelligence

- [x] **ROXI-MOBILE.10** Optional RoxiFile account sign-in over REST API v1 / scoped revocable tokens (`api_personal_tokens`) with clean sign-out back to standalone local mode. *(Committed `dc061d1`: `RoxiServerApiClient.kt` enforcing HTTPS on public hosts & `rxk_` token format with `/api/v1/{openapi.json,files,directories,connections,sharing/links,workspaces,sync/changes}` scope probe, `401` fail-closed & `403` partial-scope tracking, `SettingsScreen.kt` connect/snapshot/Refresh/Disconnect UI, `RoxiAppViewModel.kt` keystore alias erasure preserving local drives; JVM `ServerModeBAndLanP2pTest` **3/3**; **open live gate:** live `Roxi` API v1 `rxk_*` token sign-in QA.)*
- [x] **ROXI-MOBILE.11** Four-path sharing delivery layer (Public/Authorized Channel Reference, Direct Mesh P2P, opt-in Always-On Cloud Share Bridge via `ROXI-MTG`/S3 edge cache, optional independent Web session). *(Committed & deployed `c56d176`: `crates/roxifile-mobile-core/src/sharing.rs` planner + `roxifile://channel` URI builder/parser, UniFFI exports, `ShareItemSheet.kt`, `AndroidManifest.xml` `roxifile://channel` deep link, `FilesScreen.kt`/`MusicScreen.kt` entry points; Rust `mtproto_and_ffi` **8/8**, JVM `SharingWorkspacesSyncTest` **3/3**; **open live gate:** live cloud-bridge/channel-reference hardware QA.)*
- [x] **ROXI-MOBILE.12** Mobile Sharing links, File Requests, Save to Library, Workspaces RBAC/comments/activity, and verified-device E2EE encrypted share grants (`ROXI-15`). *(Committed & deployed `c56d176`: `src/domains/sharing/http/handlers/api_v1.rs` + `ALLOWED_SCOPES` `sharing:write`/`workspaces:write`, `RoxiServerApiClient.kt`, `SharingWorkspacesSheet.kt` 4-tab hub; backend `api_v1_and_webhooks` **5/5**, `sharing_grants` **5/5**, `sharing_workspaces` **5/5**, JVM `SharingWorkspacesSyncTest` **3/3**; **open live gate:** live multi-user QA.)*
- [x] **ROXI-MOBILE.13** Mobile collaborative/public playlists, follow/like/Discover, and cross-device metadata & playback-resume sync (`ROXI-16E/F`, `ROXI-20D`). *(Committed & deployed `c56d176`, migration #131 live `ran=131 pending=0`: `media_playback_sync_state`, `src/domains/media/{dto,actions}/playback_sync.rs`, `src/domains/media/http/handlers/api_v1.rs` + `media:{read,write}`/`sync:write`, SQLite `sync_cursor_state`/`remote_catalog_mirror` & `reconcile_playback_resume`, `MusicScreen.kt` `Discover` & cloud collaborative playlists, `SettingsScreen.kt` `Cross-Device Sync`; backend `api_v1_and_webhooks` **5/5**, `media_playlists` **4/4**, `trust_and_privacy` **10/10**, Rust `mtproto_and_ffi` **8/8**, JVM `SharingWorkspacesSyncTest` **3/3**; **open live gate:** live multi-device sync QA.)*
- [x] **ROXI-MOBILE.14** Three-layer Music Recommendation Engine: on-device personal mixes (zero server egress), `ROXI-TRUST.13` Consent-Center opt-in pseudonymized collaborative filtering (hard `ROXIF001` & PII exclusion), and public playlist/curator graph (`ROXI-16F.07`). *(Committed & deployed `166e89f` on `Roxi` batch `16` & `nl-jamasb` batch `2`, migration #132 live `ran=132 pending=0`: `crates/roxifile-core/src/music.rs`, `crates/roxifile-mobile-core/src/{recommendations,catalog,ffi}.rs`, `database/migrations/2026_12_30_000002_create_mobile_music_taste_signals.rs`, `identity/actions/consent.rs` lock/unified count/revocation, `media/{dto,actions}/recommendations.rs` `k >= 3` threshold & protected-track exclusion, `media/http/handlers/api_v1.rs`, Android Discover mixes / Consent-gated manual `Sync Taste` & `Withdraw` / 85% completion & `<3s` skip telemetry; `roxifile-core` **10/10**, `roxifile-mobile-core` **14/14**, backend `api_v1_and_webhooks` **7/7** / `media_playlists` **4/4** / `trust_and_privacy` **10/10**, JVM `MusicRecommendationsTest` **3/3** / **20/20** total; **open live gates:** live `>=3` peers QA, physical Android QA.)*

### M4. Monetization, Growth & Store Compliance

- [x] **ROXI-MOBILE.15** Entitlements & dual-market billing architecture (Free / Plus-Pro / Workspaces + S3 Edge & AI Credit add-ons; Iran + International support across web checkout, local PSPs, signed direct APK, and store IAP). *(Committed, pushed, and deployed live as `ac14817` on `nl-jamasb` batch `3` & `Roxi` batch `17`, migration #133 live `ran=133 pending=0`: `crates/roxifile-core/src/billing.rs`, native `tx.schema()` migration #133 `2026_12_31_000001_create_billing_entitlements.rs` seeding `'workspaces'` + 20 dual-market offers, `src/config/billing.rs`, `identity/{models,dto,actions,http/handlers}/billing.rs`, `ALLOWED_SCOPES` `14 -> 16`, `trust.rs` export/hard-delete cleanup, `roxifile-mobile-core/src/billing.rs` + SQLite cache + UniFFI `227K`, Android `BuildConfig.ROXIFILE_DISTRIBUTION_CHANNEL` & `SettingsScreen` Plan & Add-ons card, Web `BillingEntitlementsSection.tsx` & `AccountSettings.tsx` `plan` tab; `roxifile-core` **13/13**, `roxifile-mobile-core` **15/15**, backend **22/22** incl. `billing_entitlements` **3/3**, `npm run test:frontend` **211/211**, `npm run check`/`types:check`/`build` OK, APK build & JVM/UniFFI **22/22** incl. `BillingEntitlementsTest` **2/2**; **open live gates:** live PSP/IAP credentials and `ROXI-MOBILE.16` enforcement gating.)*
- [x] **ROXI-MOBILE.16** Pro Music, Always-On Sharing, Sync, Managed Relay, and hosted AI/MCP feature gating with zero privacy penalty (`ROXI-TRUST.14`). *(Committed, pushed, and deployed live as `f929cf1` on `nl-jamasb` & `Roxi`, zero new migrations, `ran=133 pending=0`; defaults to Free Launch Mode `ROXIFILE_BILLING_ENFORCE_GATES=false`: `crates/roxifile-core/src/billing.rs` pure gate policy, `src/config/billing.rs` `enforce_gates`, `identity/actions/billing.rs` helpers (`402`), wired across `playlists.rs`, `links.rs`, `encrypted_grants.rs`, `workspaces.rs` (`FOR UPDATE`), `playback_sync.rs`, `catalog/actions/sync.rs`, `mesh.rs` (post-`clean_iroh` validation), `ai.rs` (credit-or-tier outside tx), and `consent.rs` (post-consent, logs `billing_gate`); `roxifile-mobile-core` additive SQLite cols + `evaluate_mobile_feature_gate` UniFFI `230K`, Android/Web **Free Launch Mode** UI; `roxifile-core` **14/14**, `roxifile-mobile-core` **15/15**, backend **46/46** (`1` ignored) incl. `billing_feature_gating` **2/2**, `npm run test:frontend` **212/212**, APK build & JVM/UniFFI **22/22**; **open live gates:** live PSP/IAP credentials when monetization starts.)*
- [x] **ROXI-MOBILE.17** Product-Led Growth surfaces: branded public playlist & file share web pages with deep-link app handoff and shareable monthly/yearly Listening Wrapped cards. *(Committed, pushed, and deployed live as `d9c1345` on `nl-jamasb` ONLY — `Roxi`/`altare` retired per owner — zero new migrations, `ran=133 pending=0`: `roxifile-core/src/music.rs` SVG/deep-link builders, `GET /app`, `GET /s/{token}` zero-leak preview, `GET /p/{id}` public non-encrypted playlist preview excluding `ROXIF001` & curator email, `GET /media/wrapped`, sandboxed `GET /media/wrapped.svg`, Bearer `GET /api/v1/media/wrapped` (`media:read`), Web `Public/{AppDownload,ShareLink,Playlist}.tsx` + `ListeningWrappedCard.tsx`, `roxifile-mobile-core` `compute_listening_wrapped` UniFFI `238K`, Android `PlgDeepLinkParser` + `MusicScreen` Wrapped dialog/`ACTION_SEND`; `roxifile-core` **16/16**, `roxifile-mobile-core` **16/16**, backend **28/28** incl. `plg_and_wrapped` **2/2**, `npm run test:frontend` **214/214**, APK build & JVM/UniFFI **24/24** incl. `PlgAndWrappedTest` **2/2**; **open live gates:** upload signed release APK built with `./clients/android-agent/build-apk.sh --release` to serve `/app` & `/clients/android/download`, and physical Android deep-link/RTL QA.)*
- [x] **ROXI-MOBILE.18** Creator & Music Curator monetization expansion: verified Curator profiles with listening analytics (`ROXI-16H`), opt-in fan support, and Paywalled Share Links / paid creator file packs for original user content. *(Committed, pushed, and deployed live as `9c2a70f` on `nl-jamasb` ONLY — `Roxi`/`altare` retired per owner — migration #134 batch `4`, `ran=134 pending=0`: `crates/roxifile-core/src/billing.rs` `7.5%`/`12%` fee math & handle/price validation, `identity/actions/billing.rs` shared helpers, `identity/actions/trust.rs` GDPR export & hard-delete cleanup, `media/{models,dto,actions,http/handlers}/curators.rs` + `subscriber_only` playlists (`402`), `sharing/{models,dto,actions,http/handlers}/creator_offers.rs` + unified `POST /api/webhooks/creator/{rail}`, password-confirmed admin verify/grant, Web `Public/{Curator,CreatorPack}.tsx` + `CuratorStudioPanel.tsx` + `CreatorOffersPanel.tsx`, `roxifile-mobile-core` fee/handle UniFFI `241K`, Android `roxifile://curator` + `MusicScreen` Verified Curators; `roxifile-core` **17/17**, `roxifile-mobile-core` **17/17**, backend **35/35** incl. `creator_curator_monetization` **2/2**, `npm run test:frontend` **217/217**, `npm run check`/`types:check`/`build` OK, APK build & JVM/UniFFI **24/24** incl. `PlgAndWrappedTest` **2/2**; **open live gates:** live PSP credentials, signed APK upload, and physical Android curator/deep-link QA.)*
- [ ] **ROXI-MOBILE.19** Compliance & release gate: strict BYOS positioning, copyright/DMCA takedown workflow & `copy_authorized` enforcement on public discovery, Telegram client ToS compliance, Google Play / App Store review readiness, and Phase 23 security review.

---

## Phase 23 — Security Review

**Priority:** P0 continuous release gate.

Maintain a threat model from the beginning.

### ROXI-23A — Threat review and security hardening

**Task priority:** P0 continuous release gate.

**Implementation:** Candidate controls implemented & internal security/threat docs created (`docs/SECURITY.md`, `docs/THREAT-MODEL.md`, `docs/KNOWN-LIMITATIONS.md`); external cryptographic & penetration audit open · **Validation:** Negative security/authorization/crypto/SSRF/replay tests pass locally (`tests/account_security.rs`, `tests/admin_observability.rs`, `tests/protection_devices.rs`, `tests/sharing_grants.rs`, `tests/sharing_workspaces.rs`, `tests/api_v1_and_webhooks.rs`, `tests/protected_metadata_discovery.rs`, `tests/frontend/roxif001-crypto.test.ts`); external audit open · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before every release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/SECURITY.md`, `docs/THREAT-MODEL.md`, `docs/ENCRYPTION.md`, `docs/KNOWN-LIMITATIONS.md`. Independent third-party security review, penetration test, and dependency CVE live audit remain open before production release.

Review:

- [x] **ROXI-23A.01** Authentication.
- [x] **ROXI-23A.02** Session management.
- [x] **ROXI-23A.03** Broken object-level authorization.
- [x] **ROXI-23A.04** Cross-user resource access.
- [x] **ROXI-23A.05** Administrative privilege escalation.
- [x] **ROXI-23A.06** Storage connection isolation.
- [x] **ROXI-23A.07** Telegram session isolation.
- [x] **ROXI-23A.08** Proxy credential security.
- [x] **ROXI-23A.09** SSRF risks.
- [x] **ROXI-23A.10** File upload abuse.
- [x] **ROXI-23A.11** Path traversal.
- [x] **ROXI-23A.12** MIME confusion.
- [x] **ROXI-23A.13** Unsafe previews.
- [x] **ROXI-23A.14** CSRF.
- [x] **ROXI-23A.15** XSS.
- [x] **ROXI-23A.16** SQL injection.
- [x] **ROXI-23A.17** Quota exhaustion.
- [x] **ROXI-23A.18** Race conditions.
- [x] **ROXI-23A.19** Lock expiry.
- [x] **ROXI-23A.20** Stale workers.
- [x] **ROXI-23A.21** Duplicate publication.
- [x] **ROXI-23A.22** Grant replay.
- [x] **ROXI-23A.23** Encryption boundaries.
- [x] **ROXI-23A.24** Browser storage isolation.
- [ ] **ROXI-23A.25** WebSocket authorization (live Reverb deployment review open).
- [x] **ROXI-23A.26** Background job authorization.
- [x] **ROXI-23A.27** API token scope.
- [x] **ROXI-23A.28** Sensitive log exposure.

Implement:

- [x] **ROXI-23A.29** Secure defaults.
- [x] **ROXI-23A.30** Fail-closed authorization.
- [x] **ROXI-23A.31** Explicit resource limits.
- [x] **ROXI-23A.32** Sensitive data redaction.
- [ ] **ROXI-23A.33** Dependency security audits — npm remediated (2026-12-28): removed unused WebGPU starter files (`resources/js/welcome/terrain.*`) and `vgpu`/`@vgpu/wgsl` deps, ran `npm audit fix` (`es-toolkit`, `semver`), verified `npm audit` = **0 vulnerabilities**, and added `npm audit --audit-level=high` + `cargo test --locked -p roxifile-core` to `.github/workflows/ci.yml`. Kept open pending RustSec `cargo-audit` execution (`cargo-audit` not installed on this workstation).
- [x] **ROXI-23A.34** Negative security tests.
- [x] **ROXI-23A.35** Cryptographic compatibility tests.
- [x] **ROXI-23A.36** Concurrency security tests.

Do not mark experimental security features production-ready without appropriate review.

---

## Phase 24 — Comprehensive Testing

**Priority:** P0 continuous.

### ROXI-24A — Rust backend tests

**Task priority:** P0 continuous.

**Implementation:** Complete locally (62 passing tests across 14 core PostgreSQL suites + simulator/spool/TUS suites) · **Validation:** 14 PostgreSQL suites (62/62) + `cargo clippy --locked --offline --all-targets -- -D warnings` pass (`docs/TESTING.md`); live opt-in Redis/Telegram tests gated · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/TESTING.md`; verified `account_security` (23), `admin_observability` (1), `api` (1), `api_v1_and_webhooks` (2), `discovery_tags` (4), `file_catalog` (14), `media_library` (2), `media_playlists` (3), `media_streaming_range` (1), `protected_metadata_discovery` (1), `protection_devices` (2), `sharing_grants` (4), `sharing_workspaces` (3), `transfer_status` (1).

- [x] **ROXI-24A.01** Unit tests.
- [x] **ROXI-24A.02** Domain state-machine tests.
- [x] **ROXI-24A.03** Native Laravel integration tests.
- [x] **ROXI-24A.04** PostgreSQL integration tests.
- [x] **ROXI-24A.05** Redis integration tests (private Unix-socket Redis outage/restart, queue loss, flood/ACK recovery, playback pressure and controlled benchmark passed on 2026-12-11; production HA remains open).
- [x] **ROXI-24A.06** Queue tests.
- [x] **ROXI-24A.07** Workflow tests.
- [x] **ROXI-24A.08** Policy tests.
- [x] **ROXI-24A.09** Transfer tests.
- [x] **ROXI-24A.10** Session lifecycle tests.
- [x] **ROXI-24A.11** Storage provider tests.
- [x] **ROXI-24A.12** Recovery tests.

### ROXI-24B — Frontend tests

**Task priority:** P0 continuous.

**Implementation:** Complete locally (88 Node unit tests + Chromium E2E across 72 UX combinations & 17 Persian RTL panels) · **Validation:** `npm run types:check`, `npm run test:frontend` (88/88), `npm run check`, `npm run build`, and `npm run test:browser` pass; Firefox/Safari E2E open · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/TESTING.md`, `tests/frontend/*.test.ts` (88/88), `tests/frontend/file-manager-browser.mjs`. Cross-browser Firefox/Safari matrix remains open.

- [x] **ROXI-24B.01** React component tests.
- [x] **ROXI-24B.02** Zustand store tests (React/state hooks & state modules tested).
- [x] **ROXI-24B.03** Browser engine tests.
- [x] **ROXI-24B.04** Encryption tests.
- [x] **ROXI-24B.05** OPFS tests.
- [x] **ROXI-24B.06** IndexedDB tests.
- [x] **ROXI-24B.07** TUS tests.
- [x] **ROXI-24B.08** Music player tests.
- [x] **ROXI-24B.09** RTL tests.
- [x] **ROXI-24B.10** Accessibility tests.
- [x] **ROXI-24B.11** Browser end-to-end tests.

### ROXI-24C — Fault injection

2026-12-20 · [Local recovery run](TRANSFER-ENGINE.md#load-and-recovery-checks-on-2026-12-20) on `d20da98` with uncommitted changes. ROXI-24C.01, .04, .05, .07, .09 and .14–.16 have additional HTTP, worker, database, same-owner concurrency and publication evidence. The fixture advances the stopped agent’s lease. It does not exercise physical power loss.

**Task priority:** P0 continuous.

**Implementation:** Complete locally (16/16) — simulator/local SIGKILL/PostgreSQL/Valkey/disk/proxy/lost-event/duplicate-event fault injection verified across Phases 5–9 and Priority 3 (`CRASH-RECOVERY.md`, `PROXY-MANAGEMENT.md`, `resources/js/lib/realtime.ts`); live MTProto multi-host chaos remains open · **Validation:** Verified locally in `ROXI-05F`, `ROXI-06E`, `ROXI-08A/B/C`, `ROXI-09B`, `tests/frontend/realtime.test.ts`, `tests/events_and_console.rs` (**7/7**), `tests/telegram_managed_ops.rs` (**3/3**), and `tests/api_v1_and_webhooks.rs` (**4/4**) · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** Recorded in `ROXI-05F` (`.01–.21`), `ROXI-06E`, `ROXI-08A/B/C`, `ROXI-09B`, and `docs/CRASH-RECOVERY.md`. Priority 3 (2026-12-28) added lost-event gap/reconnect resync + `reconcileNow()` and bounded `WorkspaceActivityCreated`/`event_id` deduplication in `realtime.ts`, verified in `tests/frontend/realtime.test.ts` (within `test:frontend` **195/195**), `tests/events_and_console.rs` (**7/7**, `lost_and_duplicate_events_reconcile_and_stay_idempotent`), and `tests/telegram_managed_ops.rs` (**3/3**). Live multi-account MTProto faults remain open.

Test:

- [x] **ROXI-24C.01** Network interruption (local TCP/simulator interruption verified; live MTProto long outage open).
- [x] **ROXI-24C.02** Actual proxy interruption (local SOCKS5 cut/switch verified in `ROXI-08B`).
- [x] **ROXI-24C.03** Browser disconnection (HTTP PATCH disconnect & Chromium offline/online emulation verified).
- [x] **ROXI-24C.04** Worker SIGKILL (real subprocess SIGKILL recovery verified in `ROXI-05E/F` & `ROXI-08A`).
- [x] **ROXI-24C.05** Process restart (real private HTTP/worker restart recovery verified).
- [x] **ROXI-24C.06** Redis restart (opt-in local Valkey restart tests verified in `ROXI-05F.12`).
- [x] **ROXI-24C.07** PostgreSQL failure (private PostgreSQL outage & reconnect verified in `ROXI-06E` & `ROXI-08A`).
- [x] **ROXI-24C.08** Disk exhaustion (injected `ENOSPC` / capacity floor & Chromium 507 recovery verified).
- [x] **ROXI-24C.09** Corrupt files (corrupt part/source quarantine & SHA-256 rejection verified).
- [x] **ROXI-24C.10** Expired Telegram parts (generation replacement & part-expiry recovery verified in simulator).
- [x] **ROXI-24C.11** Flood waits (monotone deadline & simulator FloodWait isolation verified in `ROXI-05F.04/.17`).
- [x] **ROXI-24C.12** Lost events (revision-gap & reconnect catch-up resync + `reconcileNow()` in `realtime.ts`; authoritative `/workspaces/{id}` & `/api/v1/sync/changes` reconciliation verified with absorbed broadcasts in `events_and_console.rs` 7/7 & `realtime.test.ts`).
- [x] **ROXI-24C.13** Duplicate events (bounded `WorkspaceActivityCreated`/`event_id` dedup + monotonic `TransferUpdated` revisions in `realtime.ts`; monotonic cache invalidation, unique outbox `event_key`, and webhook `event_id` dedup verified in `events_and_console.rs` 7/7, `telegram_managed_ops.rs` 3/3 & `realtime.test.ts`).
- [x] **ROXI-24C.14** Concurrent requests (multi-connection PostgreSQL races verified across catalog/TUS/sharing).
- [x] **ROXI-24C.15** Expired leases (natural DB/flock lease expiry recovery verified).
- [x] **ROXI-24C.16** Uncertain finalization (post-provider/pre-receipt crash & read-only reconciliation verified in `ROXI-08C`).

### ROXI-24D — Live Telegram testing

**Task priority:** P0 continuous.

**Implementation:** Local-only staged provider QA command and isolated user/session bootstrap · **Validation:** Real authorized session restore, small-file multipart upload, publication and full download verification passed · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: SOCKS5 DC2 TCP CONNECT passed (29 ms); no MTProto RPC. Local-only telegram:qa-prepare created dedicated user 1 and pending session 1. telegram:qa-live drives a 1 MiB + 17 byte synthetic fixture through committed TUS ingress services, real forwarding/publication and independent destination SHA-256 if authorized interactively. CLI build, help and strict Clippy passed. No live transfer yet; no authorized test account available. Browser HTTP login/TUS, true concurrency, large files and fault-injection live gates remain open. No legacy session copied. See docs/TELEGRAM-PROVIDER.md. No commit.

Use isolated authorized test accounts and destinations.

Preserve test evidence.

Do not fabricate test results.

Do not treat synthetic transport success as proof of real Telegram reliability.

2026-12-04: authorization completed locally by operator for independent Grammers session using the central Roxi account with explicit permission. Real bounded QA passed; exact transfer and hash evidence recorded in ROXI-04C and docs/TELEGRAM-PROVIDER.md. This is not a dedicated Telegram identity, only a dedicated local QA record and separate authorization. Browser HTTP/TUS, true concurrency, large files, fault injection and isolated test account gates remain open.

2026-12-13: with explicit operator permission against `user_id=1`/`session_id=1`, `telegram:roxi-discovery-qa --roundtrip` re-verified encrypted session restart (`1052–1730 ms`), live `1,048,593` B DC 4 upload + Saved Messages publication (`transfer 8`, `msg 38829`, `35.56s`) + full `GetFile` SHA-256 verification, live dialogs (`10`), Saved Messages scan (`10`), `file_reference` refresh, `GetFile` 4 KiB reads, and live `HttpConnectBridge` (`http://127.0.0.1:10808`). Larger files, concurrent multi-account stress, and isolated dedicated test-account gates remain open.

### ROXI-24E — Feature parity validation

**Task priority:** P0 continuous.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phase 00; continuous, before each milestone (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Every completed original feature must have:

- [ ] **ROXI-24E.01** A corresponding Rust implementation.
- [ ] **ROXI-24E.02** Behavioral verification.
- [ ] **ROXI-24E.03** Security verification.
- [ ] **ROXI-24E.04** Relevant integration tests.
- [ ] **ROXI-24E.05** Documented remaining limitations.

---

## Phase 25 — Performance and Stress Testing

**Priority:** P0 release gate.

Compare the Rust implementation with the original Laravel PHP + MadelineProto application.

### ROXI-25A — Benchmark fairness

**Task priority:** P0 release gate.

**Implementation:** Initial same-session ABBA Rust matrix and separately guarded PHP DC4 diagnostic · **Validation:** Four Rust staged trials, one live overlap trial, one isolated PHP 2 MiB test passed; full fairness gate open · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: See docs/PERFORMANCE-BASELINE.md. Rust staged trials share hardware, account, DC4, proxy, size, payload and part geometry. PHP diagnostic uses separate isolated account, encryption/payload, timing and potentially different proxy; do not infer cross-language performance. No commit.

Use equivalent:

- [ ] **ROXI-25A.01** Hardware.
- [ ] **ROXI-25A.02** Network conditions.
- [ ] **ROXI-25A.03** Telegram account.
- [ ] **ROXI-25A.04** Data center.
- [ ] **ROXI-25A.05** Proxy.
- [ ] **ROXI-25A.06** File sizes.
- [ ] **ROXI-25A.07** Concurrency.
- [ ] **ROXI-25A.08** Encryption settings.
- [ ] **ROXI-25A.09** Storage destination.

Repeat paired tests.

Do not infer performance improvements from unrelated network conditions.

### ROXI-25B — Measure

**Task priority:** P0 release gate.

**Implementation:** Bounded local benchmark CLI and per-RPC, ingress and publication/download phase telemetry · **Validation:** Measured five live Rust transfers, resource sample and PHP diagnostic · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: 2 MiB width 1/4/4/1: 10.515/7.303/5.796/6.996 s upload; means 8.756 vs 6.549 s; 25.2% shorter. Overlap: 4.754 s forwarding wall, 7.191 s total; full ingress committed during first MTProto RPC. Debug process peak 119204 KiB, CPU 8.012 s across matrix. PHP isolated legacy 6.985 s, TUS width4 4.995 s; not directly comparable. All Rust hashes verified. See docs/PERFORMANCE-BASELINE.md. Full release/resource/HTTP gates remain open. No commit.

- [ ] **ROXI-25B.01** CPU consumption.
- [ ] **ROXI-25B.02** Peak RSS.
- [ ] **ROXI-25B.03** Average RSS.
- [ ] **ROXI-25B.04** File upload throughput.
- [ ] **ROXI-25B.05** File download throughput.
- [ ] **ROXI-25B.06** Time to first Telegram part acknowledgement.
- [ ] **ROXI-25B.07** End-to-end transfer time.
- [ ] **ROXI-25B.08** Part latency.
- [ ] **ROXI-25B.09** TUS request latency.
- [ ] **ROXI-25B.10** Spool backlog.
- [ ] **ROXI-25B.11** Disk write volume.
- [ ] **ROXI-25B.12** Database queries.
- [ ] **ROXI-25B.13** Database pool utilization.
- [ ] **ROXI-25B.14** Redis operations.
- [ ] **ROXI-25B.15** Active sessions.
- [ ] **ROXI-25B.16** Concurrent transfer capacity.
- [ ] **ROXI-25B.17** Concurrent playback latency.
- [ ] **ROXI-25B.18** WebSocket event volume.
- [ ] **ROXI-25B.19** Browser memory.
- [ ] **ROXI-25B.20** Recovery time.

### ROXI-25C — Test scenarios

2026-12-20 · [Telegram and Mesh stress cases](TRANSFER-ENGINE.md#load-and-recovery-checks-on-2026-12-20) extend ROXI-25C.03–.09 and .12–.13 with a 50 MiB simulator rerun, concurrent playback, a 200 MiB Linux LAN transfer and agent restarts in both directions. The measurements are local. Paired live benchmarks remain open.

**Task priority:** P0 release gate.

**Implementation:** Simulator-first staged, slow-ingress, rate-limited and recovery scenarios · **Validation:** 16 local simulator cases plus prior small live smoke/benchmark · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** 2026-12-04: Small-file smoke and initial concurrency baseline only. 2/8 width and large-file/stress/fault/HTTP scenarios pending; no 200 MiB test. See docs/PERFORMANCE-BASELINE.md. No commit.

- [x] **ROXI-25C.01** Small files (initial real 1–2 MiB smoke and performance runs; larger/release matrix remains open).
- [x] **ROXI-25C.02** Medium files (11 MiB + 17 B local simulator; live/release gate pending).
- [x] **ROXI-25C.03** Large files (`52,428,817` B / `50 MiB` local simulator `local_large_50_mib`: `101` parts, width `8`, `upload_ms=12909`, `total_ms=41089`, `peak_rss_kib=84812`, `verified=true`; 200 MiB+ live MTProto/release gate open).
- [x] **ROXI-25C.04** Multiple simultaneous uploads (`telegram_feasibility_stress` concurrent multi-account uploads verified locally; live MTProto gate open).
- [x] **ROXI-25C.05** Multiple simultaneous downloads (`telegram_feasibility_stress` concurrent multi-account verified SHA-256 downloads; live MTProto gate open).
- [x] **ROXI-25C.06** Upload and download together (`telegram_feasibility_stress` simultaneous 8 MiB upload + HTTP Range `206` download; live MTProto gate open).
- [x] **ROXI-25C.07** Upload and music playback together (`telegram_feasibility_stress` simultaneous 8 MiB upload + `Playback` `/preview` Range streaming `throughput_mib_s=0.93`/`0.80`; live MTProto gate open).
- [x] **ROXI-25C.08** Multiple accounts (`telegram_feasibility_stress` isolated sessions `800001` DC 2 + `800002` DC 4 concurrent verified transfers; live MTProto multi-account gate open).
- [x] **ROXI-25C.09** Multiple proxies (`telegram_feasibility_stress` SOCKS5 + HTTP CONNECT creation, connection proxy assignment switch & recovery; live external proxy gate open).
- [x] **ROXI-25C.10** Slow Telegram (deterministic delay and shared byte-service model).
- [x] **ROXI-25C.11** Slow ingress (local staged partial/complete-part scenario).
- [x] **ROXI-25C.12** Intermittent network (`telegram_feasibility_stress` `Fault::TemporaryOnce` + `Fault::FloodOnce` local recovery with zero corrupted parts; live flaky-link QA open).
- [x] **ROXI-25C.13** Worker restart (`telegram_feasibility_stress` `worker-alpha` flood interruption -> `worker-beta` lease/fence takeover & verified publication; deployed multi-process live QA open).
- [x] **ROXI-25C.14** Adaptive concurrency (local policy/integration; live tuning not required for regression).

2026-12-04: local TCP simulator added for repeatable development measurements and controlled faults. See docs/TELEGRAM-SIMULATOR.md. Real-network benchmark repetition intentionally limited; no new live large-file transfer.

2026-12-04: simulator-first regression expanded to 16 local scenarios, disk-backed 64 MiB cap, deterministic shared byte-service budget, slow ingress, temporary failure and supervised generation reset. 50 MiB + 17 B, 101 ACKs, width 8, 4.114 s forwarding and 12.721 s forwarding/publication/verification; SHA-256 verified. No live network benchmark; broader release matrix remains open. See docs/TELEGRAM-SIMULATOR.md.

### ROXI-25D — Performance objectives

**Task priority:** P0 release gate.

**Implementation:** Planned · **Validation:** Not run · **Release:** Not ready

**Dependencies:** Phases 03, 05–08, 16, 24; baseline early (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** None recorded; pending discovery.

Establish targets from measured baselines.

Aim for:

- [ ] **ROXI-25D.01** No regression in correctness.
- [ ] **ROXI-25D.02** Bounded memory consumption.
- [ ] **ROXI-25D.03** Reduced unnecessary process overhead.
- [ ] **ROXI-25D.04** Improved concurrency.
- [ ] **ROXI-25D.05** Efficient streaming.
- [ ] **ROXI-25D.06** Reduced IPC complexity.
- [ ] **ROXI-25D.07** Competitive or improved transfer throughput.

Do not claim Rust automatically makes network transfers faster.

Do not run heavy compilation or stress testing on resource-constrained Finland or gateway servers.

Use the development machine or explicitly approved benchmark infrastructure.

---

## Phase 26 — Deployment and Operational Readiness

**Priority:** P1 release gate.

### ROXI-26A — Build

**Task priority:** P1 release gate.

**Implementation:** Documented in `docs/DEPLOYMENT.md`; locked Cargo & npm/Vite+ builds verified · **Validation:** `cargo clippy --locked --offline` + `npm run build` pass · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/DEPLOYMENT.md`, `Cargo.lock`, `package-lock.json`, `vite.config.ts`.

- [x] **ROXI-26A.01** Reproducible Rust builds (`scripts/build-release-artifacts.sh` + `Dockerfile`).
- [x] **ROXI-26A.02** Release optimization (`target/release/roxifile-rust` + `roxifile-mesh-agent` + R8 split APKs).
- [x] **ROXI-26A.03** Dependency locking.
- [x] **ROXI-26A.04** Frontend asset build.
- [x] **ROXI-26A.05** Build documentation (`docs/DEPLOYMENT.md`, `docs/RELEASE-PACKAGING.md`).
- [x] **ROXI-26A.06** Version identification (`/api/version`).

### ROXI-26B — Deployment

**Task priority:** P1 release gate.

**Implementation:** `Dockerfile`, `docker-compose.prod.yml`, `deploy/Caddyfile`, `deploy/env/roxifile.prod.env.example`, and `deploy/systemd/roxifile-*.{service,timer}` added · **Validation:** `docker compose -f docker-compose.prod.yml config --quiet`, `systemd-analyze verify`, and isolated `scripts/qa-release-ops.sh` (`100` migrations, production `/up` + `/api/ready` + `TrustHosts` `400`, Valkey outage `503`/`200` recovery) passed locally · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `Dockerfile`, `docker-compose.prod.yml`, `deploy/Caddyfile`, `deploy/systemd/*`, `deploy/env/roxifile.prod.env.example`, `scripts/qa-release-ops.sh`, `docs/DEPLOYMENT.md`, `docs/TESTING.md`. Live public Caddy TLS/domain traffic and physical staging rollout remain open.

Support:

- [x] **ROXI-26B.01** Native application binary (current optimized Linux x86_64 Grammers server built and verified using isolated 80-migration PostgreSQL/Redis smoke; see TESTING.md; actual staging deployment separate).
- [x] **ROXI-26B.02** systemd deployment (`deploy/systemd/roxifile-{web,scheduler,worker,telegram-supervisor,backup}.{service,timer}`; `systemd-analyze verify` clean; live host rollout open).
- [x] **ROXI-26B.03** Docker Compose deployment (`Dockerfile` + `docker-compose.prod.yml`; `docker compose config --quiet` verified).
- [x] **ROXI-26B.04** PostgreSQL (`roxi_storage` / `roxifile_rust` dedicated cluster & 100 migrations verified in `qa-release-ops.sh`).
- [x] **ROXI-26B.05** Redis (Valkey readiness `200`/`503` outage recovery verified in `qa-release-ops.sh`).
- [x] **ROXI-26B.06** Persistent spool volumes (`Dockerfile` `0700` spool + Compose `spool` volume + systemd `ReadWritePaths=/var/lib/roxifile/spool`).
- [ ] **ROXI-26B.07** Caddy reverse proxy (`deploy/Caddyfile` unbuffered `/tus*` & streaming config committed; live staging traffic test open).
- [ ] **ROXI-26B.08** WebSocket proxying (`deploy/Caddyfile` `/app*` passthrough configured; live Reverb load test open).
- [ ] **ROXI-26B.09** TLS (`deploy/Caddyfile` auto-TLS & HSTS configured; live ACME/domain termination open).
- [x] **ROXI-26B.10** Secure configuration (`deploy/env/roxifile.prod.env.example`, `TrustHosts` enforcement verified via `400` check in `qa-release-ops.sh`, and `SESSION_SECURE_COOKIE=true`).

Configure proxy request buffering and timeouts appropriately for TUS and streaming.

### ROXI-26C — Process supervision

**Task priority:** P1 release gate.

**Implementation:** Graceful `SIGTERM` handling verified across `serve`, `schedule:work`, and `queue:work`, paired with hardened systemd & Compose supervision definitions · **Validation:** `scripts/qa-release-ops.sh` (`SIGTERM` clean exit & restart readiness `200` on isolated PostgreSQL/Valkey) · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `deploy/systemd/roxifile-*.service`, `docker-compose.prod.yml`, `scripts/qa-release-ops.sh`, `scripts/qa-crash-local.sh`. Production systemd soak and mid-workflow staging drain remain open.

Implement:

- [x] **ROXI-26C.01** Graceful shutdown (verified `SIGTERM` exit across `serve`, `schedule:work`, `queue:work` in `qa-release-ops.sh`).
- [x] **ROXI-26C.02** Restart policies (`Restart=on-failure`, `TimeoutStopSec=30s`/`45s`, Compose `restart: unless-stopped`).
- [x] **ROXI-26C.03** Readiness checks (`GET /api/ready` + `TrustHosts`-aware healthchecks in `Dockerfile` and `docker-compose.prod.yml`).
- [x] **ROXI-26C.04** Worker supervision (`roxifile-{scheduler,worker,telegram-supervisor}.service`, `roxifile:start`, and `docker-compose.prod.yml`).
- [ ] **ROXI-26C.05** Transfer draining (durable PostgreSQL leases exist; live production mid-transfer drain soak open).
- [x] **ROXI-26C.06** Recovery after restart (verified across `qa-release-ops.sh` and `qa-crash-local.sh` SIGKILL harnesses).
- [ ] **ROXI-26C.07** Deployment-safe workflow execution (durable workflow store configured; live upgrade drain test open).

### ROXI-26D — Reverb readiness

**Task priority:** P1 release gate.

**Implementation:** Polling fallback via `GET /transfers/status` active and `BROADCAST_CONNECTION=log` documented in `docs/DEPLOYMENT.md` & `deploy/env/roxifile.prod.env.example` · **Validation:** Verified locally (`BROADCAST_CONNECTION=log` in `qa-release-ops.sh`; live WebSocket HA open) · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `src/routes/channels.rs`, `docs/DEPLOYMENT.md`, `deploy/env/roxifile.prod.env.example`, `docker-compose.prod.yml`. Upstream multi-node HA WebSocket validation remains open.

Use native Laravel Rust Reverb where suitable.

Verify whether the installed version is suitable for self-hosted production.

If the current implementation is development-only or lacks required multi-process or multi-server capabilities, document the limitation.

Retain an explicitly configured compatible broadcasting fallback if necessary.

Do not silently deploy an unsuitable development WebSocket server as production infrastructure.

### ROXI-26E — Backup and restore

**Task priority:** P1 release gate.

**Implementation:** Automated `scripts/backup-postgres.sh`, `deploy/systemd/roxifile-backup.{service,timer}`, and clean-cluster restore verification in `scripts/qa-release-ops.sh` · **Validation:** Real `pg_dump --format=custom` -> `sha256sum -c` -> fresh cluster `pg_restore` -> `migrate:status` -> `catalog:audit-storage` -> restored `serve /api/ready` `200` passed · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `scripts/backup-postgres.sh`, `deploy/systemd/roxifile-backup.{service,timer}`, `scripts/qa-release-ops.sh`, `docs/DEPLOYMENT.md`. Offsite encrypted KMS backup rotation on live staging remains open.

Provide:

- [x] **ROXI-26E.01** PostgreSQL backup guidance.
- [x] **ROXI-26E.02** Storage metadata backup.
- [x] **ROXI-26E.03** Telegram session backup where appropriate.
- [x] **ROXI-26E.04** Spool recovery guidance.
- [x] **ROXI-26E.05** Secret management.
- [x] **ROXI-26E.06** Restore verification (automated isolated clean-cluster restore verified via `scripts/qa-release-ops.sh`).

### ROXI-26F — Operations

**Task priority:** P1 release gate.

**Implementation:** Operations docs & native console commands present (`docs/DEPLOYMENT.md`, `docs/OBSERVABILITY.md`) · **Validation:** CLI/health endpoints verified locally; live systemd deployment open · **Release:** Not ready

**Dependencies:** Phases 01, 08, 19, 23–25 for release (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/DEPLOYMENT.md`, `docs/OBSERVABILITY.md`, `src/console/`.

Provide:

- [x] **ROXI-26F.01** Installation documentation.
- [x] **ROXI-26F.02** Configuration documentation.
- [x] **ROXI-26F.03** Upgrade instructions.
- [x] **ROXI-26F.04** Troubleshooting.
- [x] **ROXI-26F.05** Health commands.
- [x] **ROXI-26F.06** Transfer recovery commands.
- [x] **ROXI-26F.07** Administrative maintenance commands.

Use native Laravel console integration.

---

## Phase 27 — Final Feature Parity and Release Validation

**Priority:** Final release gate.

Review the original repository again.

### ROXI-27A — Final feature parity and release validation

**Task priority:** Final release gate.

**Implementation:** All local planned domain architectures, frontend crypto/offline/media/PWA engines, REST API v1, admin observability & documentation complete; external/live release gates remain explicitly open in `docs/KNOWN-LIMITATIONS.md` · **Validation:** Local suite passes (`62` Rust integration tests across 14 suites, `88` Node unit tests, Chromium E2E across 72 UX combinations, `clippy -D warnings`, `vp check`, `vp build`); live/external gates open · **Release:** Not ready

**Dependencies:** All applicable phases and release gates (refine task-level prerequisites during discovery).
**Acceptance:** All applicable checklist items below implemented, tested and evidenced; satisfy phase gates and the global definition of done.
**Security:** Apply relevant Phase 23 controls; fail closed at authorization/secret boundaries.
**Performance:** Apply Phase 18 budgets and Phase 25 measured baselines where relevant; N/A requires justification.
**Evidence / limitations / commits:** `docs/KNOWN-LIMITATIONS.md`, `docs/TESTING.md`, commits `917ab06`..`5a6181d` + current Slice 13 docs/reconciliation commit. Production release remains gated on live Telegram MTProto multi-account validation, independent security review/pentest, Firefox/Safari E2E, and paired hardware benchmarks.

Verify:

- [x] **ROXI-27A.01** Every original feature is represented.
- [x] **ROXI-27A.02** Every original completed feature is implemented or explicitly documented as blocked.
- [x] **ROXI-27A.03** Every experimental feature retains appropriate gates.
- [x] **ROXI-27A.04** Every planned feature is preserved in the new roadmap.
- [x] **ROXI-27A.05** Existing cryptographic compatibility is verified.
- [ ] **ROXI-27A.06** Telegram integration is verified (local simulator verified; live sustained multi-account QA open).
- [x] **ROXI-27A.07** Transfer recovery is verified.
- [x] **ROXI-27A.08** Database consistency is verified.
- [x] **ROXI-27A.09** Frontend behavior is verified.
- [x] **ROXI-27A.10** RTL is verified.
- [x] **ROXI-27A.11** Offline storage is verified.
- [x] **ROXI-27A.12** Media streaming is verified.
- [ ] **ROXI-27A.13** Security review is complete for the declared release scope (internal review documented; independent external security audit open).
- [x] **ROXI-27A.14** Deployment is reproducible.
- [ ] **ROXI-27A.15** Benchmarks are documented (initial baseline recorded; full 200 MiB+ paired comparison open).
- [x] **ROXI-27A.16** Remaining limitations are disclosed (`docs/KNOWN-LIMITATIONS.md`).

Do not declare complete feature parity if features remain missing.

Do not declare production readiness based solely on successful compilation or synthetic tests.

---

2026-12-06 owner-directed visual redesign follow-up: animated public entry with reduced-motion support, shared public header, centered authentication surface, sidebar interaction polish and clearer transfer availability wording. Lint/types, production build, 60 frontend tests, 28 production Chromium combinations and 24 isolated media/sharing combinations passed. Home desktop and Login mobile screenshots inspected. ROXI-UX-12 stays open with production integration and live acceptance requirements in UX-AUDIT.md.

2026-12-06 — ROXI-UX Persian typography and complete existing-surface review: self-hosted original IRANYekan Web Regular/Bold WOFF2, root-locale and portalled-menu inheritance, Persian heading/paragraph rhythm and consistent authentication input heights. Secondary catalog tools moved into one keyboard-accessible dropdown, mobile toolbar compacted, mixed-direction quota values corrected, neutral progress styling and localized file/folder pickers applied. Music, Gallery, Sharing and Workspace presentations now share workspace framing and headings. Frontend lint/types and production build passed. Chromium evidence: 72 production page/section combinations, 13 Persian menu/panel captures, dedicated transfer regression and 24 isolated media/sharing combinations. Actual browser font-family glyph evidence, localhost font delivery and live Home/Login/Registration visual checks recorded in UX-AUDIT.md. ROXI-UX-12 remains open for real-data production journeys and outstanding integrations. No migration, live Telegram action, commit or push.

2026-12-14 — Soft multi-palette theme system, ChoiceCard/IconBadge UX simplification & automatic Telegram channel/group creation: added three selectable soft OKLCH color themes (`Ocean Breeze`, `Emerald Grove`, `Violet Dusk`) paired with Light/Dark/System modes (`resources/css/app.css`, `resources/js/lib/{color-themes,ui-preferences}.ts`, `AppearanceControls.tsx`, `StorageSettings.tsx`), reusable `ChoiceCard`/`ChoiceCardGroup` and colorful `IconBadge` primitives applied across Shell, Welcome, Auth, Files, Account Settings, Telegram Connections, Proxy Manager, Storage Network, Search, Sharing, Workspaces, Tags, Music, Gallery, Admin Dashboard, and Transfer bar, plus owner-verified `POST /account/telegram-connections/{id}/destinations/create` (`channels::CreateChannel` for private channels/supergroups, optional atomic binding, and one-click dialog picker in `TelegramConnectionsSection.tsx`). Verification: `scripts/check-domain-layout.sh` pass, `cargo fmt --check` pass, `cargo clippy --all-targets --features grammers-client` pass, `domains::telegram::actions::connections::tests` (2/2 default & `grammers-client`), `extract_created_channel` unit test (1/1 `grammers-client`), `telegram_connections` integration tests (`5/5` default and `5/5` `--features grammers-client -- --test-threads=1` covering auth/ownership/validation/409/503 guards with mocked creator unit tests; live MTProto channel/group creation QA remains open), `npm run types:check` pass, `npm run check` (`188` files formatted, `171` linted), `npm run test:frontend` (`120/120` including `tests/frontend/ui-preferences.test.ts` WCAG checks), `npm run build` pass, `npm run test:browser` (96 UX combinations & 17 Persian reviews) pass, and `node tests/frontend/transfer-manager-browser.mjs` pass. No commit or push.

---

## ROXI-TG-DRIVES — Telegram Accounts vs. Multi-Drive Architecture & Connect-First UX

**Business Logic Separation:**
1. **Layer 1 — Telegram Accounts (`telegram_sessions`):** Identity & transport session only (personal MTProto accounts or bots, available to any verified regular or admin user). Owns authentication (phone/OTP/2FA/QR/bot), per-account proxy route assignment, session lock/release (`in_use`, `fence`, stale reclamation), and FloodWait/circuit health. No `chat_id` prompt when onboarding a personal account.
2. **Layer 2 — Telegram Drives (`telegram_drives`):** Multiple independent storage destinations under each connected Telegram account (Saved Messages, auto-created private channels/supergroups, or chats chosen from recent dialogs). Each drive carries its own display `label`, `destination_kind`, `destination_chat_id`, `quota_bytes`, `max_upload_bytes`, and `is_default` flag, while sharing its parent account's encrypted MTProto session safely.
3. **Layer 3 — Storage Network & Upload Target (`StorageNetwork` + `TransferManager`):** Every active `telegram_drives` entry is surfaced in `StorageNetwork` alongside S3 buckets and paired Mesh devices (`telegram:drive:{id}`) with a direct `Manage / Add Drive` link to `/account?tab=telegram`, and selectable as a friendly Drive target in the upload composer (`Roxifile-Telegram-Drive`).

**Checklist:**

- [x] **ROXI-TG-DRIVES.01** Forward-only `telegram_drives` schema + backfill from active `telegram_sessions` + nullable `telegram_upload_bindings.drive_id` (`database/migrations/2026_12_15_000001_create_telegram_drives.rs`; applied to local PostgreSQL: `1 migration ran`).
- [x] **ROXI-TG-DRIVES.02** Owner-scoped `telegram::actions::drives` (`list_drives`, `create_drive`, `update_drive`, `delete_drive`), `telegram::dto::drives`, `telegram::http::handlers::drives`, and `/account/telegram-drives` web routes.
- [x] **ROXI-TG-DRIVES.03** Sync `connections.rs` (`create_connection`, `create_destination_with_creator`, `list_connections`, `disconnect_connection`) with `telegram_drives` without breaking legacy single-destination callers.
- [x] **ROXI-TG-DRIVES.04** Per-drive TUS upload admission (`telegram::actions::provider::bind_drive`, `Roxifile-Telegram-Drive` header in `tus.rs` / `ingress.rs`, drive quota & max-upload enforcement).
- [x] **ROXI-TG-DRIVES.05** Connect-First Telegram UI (`TelegramConnectionsSection.tsx`): spacious `sm:max-w-2xl` modal, horizontal single-column `ChoiceCard`s, sign-in-before-drive wizard (zero `chat_id` upfront for personal accounts), "+ Add Drive" modal (auto-create private channel/group, pick from recent Telegram chats, Saved Messages, collapsible manual Chat ID), and per-account Drive list.
- [x] **ROXI-TG-DRIVES.06** Expose per-drive providers (`telegram:drive:{id}`) in `StorageNetwork` (`storage/actions/mesh.rs`, `StorageNetwork/Index.tsx`) with direct management link.
- [x] **ROXI-TG-DRIVES.07** Friendly Drive selector in `TransferManager` (`transfers/actions/status.rs`, `tus-client.ts`, `TransferManager.tsx`) preserving backwards-compatible `connections` fallback.
- [x] **ROXI-TG-DRIVES.08** Verification suite (`check-domain-layout.sh` pass, `cargo fmt --check` pass, `cargo clippy --all-targets` & `--features grammers-client` pass, `telegram_connections` 9/9, `tus_http` 32/32 [1 redis-socket ignored], `transfer_status` 1/1, `telegram_provider` 34/34, `storage_mesh` 9/9 [1 redis-socket ignored], `--lib domains::telegram` 2/2, `npm run check` 181 linted / 199 formatted, `npm run types:check` pass, `npm run test:frontend` pass, `npm run build` pass).
- [x] **ROXI-TG-DRIVES.09** Storage Network now shows compact cards with destination, connection name and status. The add flow supports existing or new connections, inline sign-in, per-connection counts and scoped destination drafts. Managed connections are excluded from the personal picker.
- [x] **ROXI-TG-DRIVES.10** Personal connections can use `private_chat` and `bot_chat` drives. The owner confirms the discovered name, numeric ID and file access. The server binds consent to the session and sender, prohibits defaults, and verifies the selected recipient at TUS creation. Existing account and drive caps are unchanged. Per-user channel limits are deferred.
- [x] **ROXI-TG-DRIVES.11** Local validation on 2026-12-22 covers both recipient types, missing or mismatched confirmation, default exclusion, manual TUS admission, simulated publication and remote audit. Frontend tests cover RTL and LTR cards, new and existing connections, switching recipients and clearing the upload selection after cancellation or queueing.
  - Local evidence includes 112 passing integration tests across nine suites, two additional managed-account tests, both opt-in private Redis tests and seven Telegram library tests. The recipient publication fixture rejects a transport for a different recipient before the publish call.
  - Frontend validation passed `npm run check`, `npm run types:check`, all 175 frontend tests, the production build, the file manager browser suite (92 UX combinations and 19 Persian menu reviews) and the transfer manager browser suite. Vite reported its existing large-chunk warning.
- [ ] **ROXI-TG-DRIVES.12** Roxi received `0a126e0` with the recipient migration in batch 3. Readiness returned 200, the public asset checks matched and the six supervised services were running. Delivery to a dedicated Telegram test chat remains unverified.
- [x] **ROXI-TG-DRIVES.13** Reconnect checks the original Telegram ID and the keyed tag of the phone returned by Telegram. A legacy connection with no verified phone uses QR. The owner can choose Change account in the sign-in dialog. Only a fresh, approved QR login on an eligible empty personal connection may replace its identity. An in-use or dependent connection keeps its account and data. A separate connection can be created from the same dialog.
  - Local evidence on 2026-12-22. The pre-fix HTTP regression reached the disabled Telegram engine (503). The fixed handler returns 409 before starting a challenge. A loopback SOCKS test accepts only the previously verified number. Synthetic approvals check the old identity, conflicting owners, preserved labels, dependency races and the new phone tag. The internal Telegram suite passed 70 tests with two subprocess fixtures ignored. The HTTP suites passed 13 connection, 7 session and 12 discovery tests with `grammers-client`, plus 13 connection and 3 session tests with default features. Run serially with `APP_ENV=testing RUST_TEST_THREADS=1` to avoid PostgreSQL shared lock exhaustion.
  - The production build, TypeScript, `npm run check`, 175 frontend tests, scoped strict Clippy, Rust formatting and the domain layout check passed. Chromium exercised the RTL switch, safe cancellation, protected connection fallback and approval with zero phone requests. The browser suite also passed 92 UX combinations and 19 Persian menu checks. The build retained the existing chunk size warning.
- [ ] **ROXI-TG-DRIVES.14** Roxi received `ff3bb20` on 2026-12-22. The only pending migration, `2026_12_22_020000_add_verified_phone_tag_to_telegram_sessions_table`, ran in batch 4 before the app and worker restart. The installed binary reported 117 applied migrations. The previous binary and asset manifest remain available for rollback.
  - The installed binary, manifest and all 73 assets matched the release build. The public login page referenced the new bundle. Public checks of the application, Storage Network, account settings and help scripts matched their local hashes. Public `/up`, `/api/ready`, `/api/version` and `/login` returned 200. All six supervised services were running.
  - Live verification is still open. Check QR approval, cancellation, two-step verification and reconnect with a dedicated test account. No Telegram login code was requested for this deployment.
- [x] **ROXI-TG-DRIVES.15** The personal sign-in dialog identifies another active connection with the same Telegram ID in the owner’s list and offers to use it. The warning links to that connection. Storage Network, account settings, onboarding and the warning share a phone group with a selectable country, fixed plus sign, editable calling code and national number. The request uses an international number. Iran defaults to +98 and accepts either national format.
  - Local validation on 2026-12-22 passed TypeScript, formatting and lint, 180 frontend tests, the production asset build, domain layout and diff checks. Chromium verified the RTL phone group, international paste over an existing number, normalization in the request body and selection of the active connection without requesting a code. The full suite passed 92 UX combinations and 19 Persian menu reviews. The build retains the large chunk warning.
  - Sign-in tests used synthetic responses. Deployment evidence and remaining live Telegram checks are tracked under .14.
- [x] **ROXI-TG-DRIVES.16** Refresh the Telegram QR and private login link using the token expiration on the existing challenge. Offer explicit clipboard copy, manual copy on permission failure and a switch to phone sign-in. A legacy connection without a phone tag accepts a code request only when the owner confirms the displayed ID. Validate known conflicts before dispatch and the Telegram identity at completion. Account changes on eligible empty connections support QR or a code with fresh authorization. This extends .13.
  - Local server validation on 2026-12-22 passed 71 Telegram library tests with two subprocess fixtures ignored, 32 HTTP tests with `grammers-client` and 16 with the default features. Scoped strict Clippy passed.
  - TypeScript, formatting and lint, 180 frontend tests, the production asset build, domain layout and diff checks passed. Chromium verified automatic rotation of a short-lived QR and its copy target, manual copy on permission denial, explicit code requests, cancellation and Persian and Arabic code digits. All 92 UX combinations and 19 Persian menu reviews passed. Vite reported the existing chunk-size warning.
- [ ] **ROXI-TG-DRIVES.17** Roxi received `b280b9f` on 2026-12-22 (`--features grammers-client` release binary SHA-256 `5c7dbf6554e23ab17c3c2b82c1bcaa1787e4b3768301a836b305fc36dbb57a1c`, `public/build/manifest.json` `be382526af7413acd433f8eebc1b2971055b455677c8771e16459d5d8a4d0edd`, `public/sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`). Migration status showed `No pending migrations found.` (through `2026_12_22_020000_add_verified_phone_tag_to_telegram_sessions_table`, batch 4). All 6/6 supervised services are `RUNNING` (`roxifile-web`, `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor` restarted; `altr-tunnel` and `valkey-tls-proxy` untouched). Local and public HTTPS `/up`, `/api/ready`, `/api/version` and `/login` returned `200`, `/login` referenced `assets/app-B4z6V7hn.js`, and public hashes matched (`app-B4z6V7hn.js` `37f87205e9fb01a8fc628f8cf6924256f7b170398a46e258ce50adeb4ce14218`, `AccountSettings-DPyUNPjx.js` `af1de83a7395d27b0a4c39a9c1afc1f12f98cfa468835f82da91a4ae1955ec3a`, `Index-C_8B5eFt.js` `0d008aadbdc7e2d207389f9072da0b2eac4c43598f835943296bb6e497de7357`, `Index-l5bDKY3X.js` `7ab6b0425c9dc51e553c2d2f2abb6c46109fe6963df798681b58f16858ccfb07`). Live dedicated-account QA against Telegram (QR rotation, clipboard copy, phone sign-in and 2FA) remains open.
- [x] **ROXI-TG-DRIVES.18** Connection details modal (`TelegramConnectionDetailsDialog.tsx`, `GET /account/telegram-connections/{id}/details`, migration `2026_12_22_030000_extend_telegram_connection_details_and_events.rs`). Stores and surfaces sanitized Telegram display name, `@username`, masked phone (raw phone never stored here), first-connected/last-authorized/disconnected timestamps, structured disconnect reason code/detail, assigned proxies and active route, chronological `telegram_connection_events` history, dependency counts and safe-delete guards blocking deletion (`409`) when `telegram_chat_documents`, `media_chats`, upload bindings, recovery receipts, vault envelopes or system messaging still reference the connection. Includes inline rename, reconnect/sign-in, change account, disconnect and safe delete from Account Settings and Storage Network, plus opt-in `?purge_synced_index=true` removal when a disconnected connection has zero uploaded files and only synced chat index entries. Also syncs `telegram_sessions.destination_*` back to remaining drives (or `saved_messages`) when drives are deleted (`drives.rs`), surfaces display name/`@username`/masked phone next to `Linked Telegram ID` (`TelegramInlineAuthForm.tsx`), and reports exact Telegram name/`@username`/ID on `IdentityMismatch` and same-owner `AccountAlreadyLinkedTo` conflicts (`registry.rs`, `connections.rs`, `localized-errors.ts`).
- [x] **ROXI-TG-DRIVES.19** Legacy/duplicate dependency consolidation (`telegram/actions/consolidation.rs`, `GET /account/telegram-connections/{id}/consolidation-preview`, `POST /account/telegram-connections/{id}/transfer-dependencies`). Previews and atomically transfers dependencies between two owner-owned connections sharing the same Telegram account ID under `catalog::lock_owner` and ascending session row locks, merging duplicate drives and deduplicating `telegram_chat_documents` while preserving `media_tracks.telegram_document_id` and `imported_file_id`. Blocks mismatched accounts/DCs, active uploads, active sharing, managed/system sessions and vault conflicts. Never auto-deletes the source connection.
- [x] **ROXI-TG-DRIVES.20** Admin user plans & per-user limit overrides (`2026_12_22_040000_create_user_plans_and_limits.rs`, `identity/actions/plans.rs`, `PlansLimitsSection.tsx`, `Admin/Users.tsx`). Seeds `standard` default (`10/20/10/5/10`), `free` (`1/3/1/0/2`) and `pro` (`5/20/10/3/10`), enforces verified-admin + current-password + peer-admin protection, shows effective usage in `[data-telegram-plan-limits]`, and enforces all 5 limits across `connections.rs`, `drives.rs`, `managed_channels.rs` (`422`) and `transfers/actions/ingress.rs` (`429` in `tus.rs` and `protected_upload.rs`).
- [x] **ROXI-TG-DRIVES.22** Per-user Telegram account authorization scoping (`2026_12_22_050000_scope_telegram_sessions_authorized_account_per_user.rs`, `registry.rs`, `account_login.rs`). Replaces global `telegram_sessions_authorized_account_idx` with `telegram_sessions_user_authorized_account_idx (user_id, telegram_account_id) WHERE state = 'authorized'` and scopes phone preflight/conflict checks strictly to the same Roxi user so two different Roxi users can connect the same Telegram account independently while keeping drives, files, playlists, music chats/tracks, shares and vaults completely isolated per user (and still rejecting duplicate active connections for the same Telegram account within one Roxi user). Keeps `account_telegram_identities` unique for Telegram Login and `managed_telegram_accounts` unique unchanged.
  - Local evidence for `.18–.20` and `.22` on 2026-12-22 (committed as `81a06be`): `scripts/check-domain-layout.sh` OK; `cargo fmt --all -- --check` OK; `cargo clippy --locked --all-targets -- -D warnings`, `--features grammers-client` (`0` warnings) and `--test telegram_connection_management` OK; default serial suites (`APP_ENV=testing RUST_TEST_THREADS=1`): `--lib domains::telegram` `14/14`, `admin_plans_limits` `2/2`, `telegram_connection_management` `5/5`, `telegram_connections` `13/13`, `telegram_discovery` `11/11`, `telegram_sessions` `3/3`; `grammers-client` serial suites: `--lib domains::telegram` `74 passed / 2 ignored`, `telegram_connection_management` `5/5`, `telegram_connections` `13/13`, `telegram_discovery` `12/12`, `telegram_sessions` `7/7`; frontend `npm run check` (`257` formatted / `239` checked, `0` errors), `npm run types:check`, `npm run test:frontend` (`181/181`) and `npm run build` (built in `1.30s`, existing >500 kB chunk warning). Earlier before `.22`, `account_security` `23/23`, `admin_observability` `3/3`, `telegram_managed_acceptance` `7/7`, `telegram_managed_accounts` `2/2`, `tus_http` `33 passed / 1 ignored` and `npm run test:browser` (`92` UX combinations + `19` Persian reviews) also passed.
- [ ] **ROXI-TG-DRIVES.21** Roxi received `81a06be` on 2026-12-22 (`--features grammers-client` release binary SHA-256 `b0bde6ed6d107f4d10561833384c3cd295518c5ae8c69be6eb3fd5f6e35461a4`, `public/build/manifest.json` `7574e7a159d31be7faf4d7cb5c7fb2f4347a6656f8e1aa8dec95d245809acc6c`, `public/sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`; rollback backup at `/opt/roxifile-releases/81a06be/previous/`). Applied 3 migrations (`2026_12_22_030000_extend_telegram_connection_details_and_events`, `2026_12_22_040000_create_user_plans_and_limits`, `2026_12_22_050000_scope_telegram_sessions_authorized_account_per_user`, batch 5; `0` pending). All 6/6 supervised services are `RUNNING` (`roxifile-web`, `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor` restarted; `altr-tunnel` and `valkey-tls-proxy` untouched). Local (with `Host: t-k4zdyjcy.go.altare.global`) and public HTTPS `/up`, `/api/ready`, `/api/version` and `/login` returned `200`, `/login` referenced `assets/app-CdT5Vi72.js`, and public JS bundle SHA-256 hashes matched local build (`app-CdT5Vi72.js` `e553c2d9c1792d6396e0d43e07dcf6d262179f02418eb5e7660d6cbe55c551c0`, `AccountSettings-CrYj8DLS.js` `e27b72899f0fea7b80aecafdee76ecc60d7869e2fedba32ee47f406e9623554b`, `Dashboard-CbRs6kKg.js` `be8ed139dad423ddf55a18f5ac86b1833cc99b883e46c6fc840d99ec70928b56`, `Users-D0aYm8iu.js` `b4fe5a416e717ea07b412b48d9ef3a24c4b22197f85bf4983dcedd992d02a859`, `TelegramConnectionDetailsDialog-DNS3bD9H.js` `88801d8ea8dc5162701e262874bc9abaa412aa3a76200c9b2bd8fbde0ffa10f6`). On 2026-12-26, Roxi was upgraded to `45c782b` (`laravel-rust 0.5.0`, `--features grammers-client`, `GLIBC_2.39 <= GLIBC_2.43`, release binary SHA-256 `82c57343076db46bc69773eed5b7d54cfe810502c1b106598a53ae6a64fda424`, `public/build/manifest.json` `f1476b22f97ff3fe2571deab8ee659a75ad80effc5d2270bf6aee8a6bb667390`, `public/sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`; rollback backup at `/opt/roxifile-releases/45c782b/previous/`). Migration status confirmed `120` ran and `No pending migrations found.` All 6/6 supervised services are `RUNNING` (`roxifile-web`, `roxifile-worker`, `roxifile-scheduler`, `roxifile-telegram-supervisor` restarted; `altr-tunnel` and `valkey-tls-proxy` untouched). Loopback (with `Host: t-k4zdyjcy.go.altare.global`) and public HTTPS `/up`, `/api/ready`, `/api/version` (`{"laravel":"0.5.0"}`) and `/login` returned `200`, `/login` referenced `assets/app-CwdgWDZu.js`, and public asset SHA-256 hashes matched local build (`app-CwdgWDZu.js` `2994992f102deef6e732fe10b594f4d9a0974cf54e7c32b8c6918e85cacf6205`, `AccountSettings-DRulvi94.js` `9f60007739ab2daa9a5e92c626feb84cffefc608656218a5dbd8c3689d790137`, `Dashboard-CvUhODxT.js` `540ce3f00e46cb17175ff4e396363a8c5fbba931b9c4732b4d50e7bdb2bf188c`, `Users-ClYkpPnv.js` `b9eeca9a72ac0673285474ebab1536a0402a08db327ee7f02fbb577d3f053332`, `TelegramConnectionDetailsDialog-CBR-B-j1.js` `be9bf6a6d3d08e8e9b1b8e79ad3471f06cb916aa3c9338c08fea556f22f8b648`, `Index-ClyUEVfd.js` `169504bf91b9ab0a33a200f8668e846a97773b482592b134678e6a180b2f12c2`, `Index-BzG_idGw.js` `be9b5e1ef6c4390095145d8f26feb9050a02d7bad1c2fda3b02fdf5076fc1c5e`, `sw.js` `79534801095241af03025a07590d0dbac9f659fb185b197ec466994de40317fb`). Local Chromium verification on `45c782b` passed `npm run check` (`259` formatted / `241` checked), `tsc --noEmit`, `npm run test:frontend` (`184/184`), `npm run build` (`1.89s`), `npm run test:browser` (`92` UX combinations + `19` Persian reviews) and `node tests/frontend/transfer-manager-browser.mjs`. Legacy `Main 8977` is intentionally left untouched per owner decision; live dedicated-account QA on Roxi (two distinct Roxi users connecting the same Telegram account with isolated playlists/files, QR rotation, clipboard copy, phone sign-in + 2FA, reconnect, recipient drives, upload/download/Music playback) remains open.

2026-12-15 — Music Telegram Sync Modal & Persistent Btrfs `f_fsid` Spool Identity: fixed reboot-induced Btrfs anonymous-device (`major == 0`) `SpoolError::Quota` mismatch on `/account/telegram-connections/{id}/dialogs` (`src/domains/transfers/services/engine/durable/spool.rs`, `retirement.rs`, `download_cache.rs`, `integrity.rs`) by persisting `fsid:<16-hex>:<ino>` and atomically upgrading matching legacy `dev:ino` `upload_spool_budget` rows while keeping strict fail-closed checks; mapped `LiveDiscoveryBackend::connect` errors to HTTP `409`/`502`/`503`/`504` (`src/domains/telegram/services/discovery.rs`), added `90s` timeouts on discovery/live-sync routes (`src/routes/web.rs`), localized new messages (`resources/js/lib/localized-errors.ts`), and redesigned Music Telegram Sync (`resources/js/components/music/TelegramSyncPanel.tsx`, `resources/js/pages/Music/Index.tsx`) into a `<dialog>` modal with auto-loaded dialogs, client + `?q=` server search, kind filters, cross-search multi-select, and sequential batch sync (plus accessible labels on `InteractiveWorkspaceShowcase.tsx` preview buttons and test alignment in `ux-audit-browser.mjs`). Verified with `spool::disk_tests` (14/14 active, 1 ignored fixture), `persistent_spool` (17/17), `tus_http` (32/32 active, 1 redis ignored), `telegram_discovery` (5/5 default & `grammers-client`), `media_library` (3/3 default & `grammers-client`), `telegram_connections` (9/9 `grammers-client`), `telegram_sessions` (7/7 `grammers-client`), `cargo clippy --all-targets --features grammers-client` (0 warnings), `npm run types:check`, `npm run check` (199 formatted / 181 checked), `npm run test:frontend` (120/120), `npm run build`, `npm run test:browser` (Music Telegram sync modal E2E + 88 UX combinations + 19 Persian menu reviews), and `node tests/frontend/transfer-manager-browser.mjs`. Live MTProto dialog fetching requires running `roxifile:start` with an authorized Telegram session and reachable proxy. No commit or push.

2026-12-15 (follow-up) — Complete Telegram Dialog Pagination, Archived Folders & `@username`/Admined Lookup: raised discovery limit to `200` (`src/domains/telegram/actions/discovery.rs`), replaced `iter_dialogs()` with direct paginated `messages::GetDialogs` over folders `0` (main) and `1` (archived) (`src/domains/telegram/services/runtime.rs`, fixing premature termination when `Dialogs::Slice < 100` and pinned-chat cursor skips), added `contacts::ResolveUsername` for `@username`/`t.me/` links, `channels::GetAdminedPublicChannels`, collectible `usernames` matching, `contacts::Search { broadcasts: true }`, session `PeerInfo` caching, `Session::peer` + `@username` live-sync fallback (`src/domains/media/actions/library.rs`), abort-safe `Load more dialogs` + `550ms` debounced search in `TelegramSyncPanel.tsx`, and `limit=200` + `@username` search in `TelegramConnectionsSection.tsx`. Verified with `runtime::tests` (`24/24` active, `1` ignored subprocess fixture), `telegram_discovery` (`5/5` default & `grammers-client`), `media_library` (`3/3` default & `grammers-client`), `telegram_connections` (`9/9` `grammers-client`), `telegram_sessions` (`7/7` `grammers-client`), `cargo clippy --all-targets --features grammers-client` (`0` warnings), `npm run check` (`199` formatted / `181` checked), `npm run types:check`, `npm run test:frontend` (`120/120`), `npm run build`, `npm run test:browser`, and `node tests/frontend/transfer-manager-browser.mjs`. No commit or push.

2026-12-26 — Laravel-Native Modernization (`ROXI-NATIVE-01`..`08`, `laravel-rust 0.5.0`): upgraded framework to `laravel-rust 0.5.0` (with optional `reverb`, `opentelemetry`, `grammers-client` features) and completed all modernization stages in [LARAVEL-NATIVE-ROADMAP.md](LARAVEL-NATIVE-ROADMAP.md): native `#[model]`/`#[join_row]`/enums/scopes/factories/policies across all domains (`01A–01B`, `02A–02D`), 95/120 migrations converted to `tx.schema()` with zero `pg_dump --schema-only` diff (`03A–03D`), reusable `MiddlewareGroup`s + `ApiTokens` guard + per-plan dynamic throttling (`04A–04C`), scheduled `#[job]` maintenance tasks + typed `#[derive(Event)]`/`#[listener]` + console smoke tests (`05A–05D`), `laravel::task` + `laravel::process::Process` + atomic `cache::increment_or_add`/`cache::lock` + `laravel::http::client` (`06A–06D`), authenticated broadcast channels + `#[event(broadcast(...))]` + `RealtimeSubscriptionClient` snapshot resync fallback + `laravel::notification` + `laravel::feature` (`07A–07D`), and starter leftover cleanup + doc parity reconciliation (`08A–08B`). See [LARAVEL-CAPABILITIES.md](LARAVEL-CAPABILITIES.md#050-modernization--2026-12-26).
