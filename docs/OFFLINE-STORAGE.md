# Offline storage — first OPFS pinning candidate

ROXI-10E.05, ROXI-13A/B, 2026-12-04.

The React File Manager's Offline copies dialog supports explicitly preparing
the existing verified server source, pinning its current version, viewing
local versions, verifying and exporting an exact local copy, and removing
a selected copy. No new Telegram publication or server cache cleanup is
implicitly requested by local unpin. English/Persian UI and progress for
download/verification are implemented.

## Contract and limits

The independent TypeScript offline-pins module requires secure-context OPFS,
createWritable, StorageManager.estimate, Web Locks and WebCrypto. Unsupported
capabilities disable activation; there is no silent alternate storage driver.
Reuse the framework-independent incremental SHA-256 module from the legacy
application. One origin-wide Web Lock serializes cooperative pin/status/export/
unpin operations across tabs. The OPFS root is roxifile-offline-pins-v1,
with owner-DECIMAL_ID directories. Canonical filenames bind file ID, current
version, exact declared length and expected SHA-256. No locator or session
secret is persisted. Each account is limited to 128 entries and 256 MiB;
each pinned file is limited to 64 MiB. Check the browser's origin quota
estimate with 16 MiB headroom. Unknown directory entries fail closed.
These are conservative initial policies, not browser quota guarantees.

The existing authenticated version-pinned attachment route supplies a
200 response with exact Content-Length and application/octet-stream.
Write the response stream to OPFS, close the writer and hash the stored
bytes in bounded slices. Revalidate account and current download version
before reporting success. On failed/cancelled creation, remove only the
newly created copy. An interrupted browser process can leave incomplete
or unverified data; its declared size still counts toward the account budget.
There is no trusted completion marker; a present file is not a verified
verdict. Every export hashes the stored content again, refuses mismatched
size/digest and creates an octet-stream Blob for an explicit browser download.
No inline HTML is rendered. Old version pins are not automatically replaced
when a file changes. The dialog currently uses loaded catalog metadata and
canonical local version filenames, not a standalone authenticated manifest.
A currently unsupported file size can prevent access to its old pins via
this per-file dialog. A library-wide manager remains necessary.

## Account and security boundary

The server supplies the decimal owner ID on the File Manager page and
provides GET /files/offline-owner (authenticated, private/no-store). Online
operations revalidate the account; the application-local owner marker
and epoch fence in-progress activation and notify cooperating tabs on
local account changes. Existing logout links and guest account form
navigation clear the marker. In an already activated loaded view with
navigator.onLine=false, local export/unpin can proceed while that owner
marker matches. This is not an offline authentication or encryption
boundary against same-origin scripts, local browser profile access,
server-side revocation while disconnected, or restored/stale app sessions.
Local copies remain unencrypted after logout, as the UI explicitly warns
and requires confirmation before pinning. Exported files are outside app
control. Do not use this candidate on an untrusted/shared device.
Historical-copy access is intentionally local retention, not a server
authorization grant. Stronger installation identity, durable offline trust,
logout-erasure policy, signed manifests and protected storage remain open.

## Validation

17 frontend unit tests passed (including 2 new identity/incremental hash
tests). Production TypeScript/build and targeted lint passed. The full
production-asset Chromium mock-API smoke suite passed after fixture
synchronization fixes. The new OPFS sequence exercises real browser OPFS
write and byte comparison, network-disconnected verified Blob generation
(the test intercepts the anchor download and reads the Blob rather than
asserting native download completion), same-size corruption refusal,
mismatched server-account unpin refusal and successful unpin. Backend
account-security suite: 15 tests passed, including authenticated owner
identity and guest 401. Both strict Clippy configurations passed.
No live Telegram or ordinary user files, migrations, new dependencies
or actual authenticated server/browser E2E. No persistent browser restart,
Firefox, real account-switch/two-tab, quota exhaustion/eviction,
large-file performance, version-transition OPFS or full cancellation
fault test yet. Offline shell, IndexedDB catalog, media integration,
native picker, complete offline recovery manifests and TUS staging
remain distinct tasks. Local pinning implementation is a review candidate,
not release-ready offline operation.

## Package 1 update — unified engine, PWA shell & `/offline` manager (2026-12-21)

- **Unified preferences (`roxifile.offline-prefs.browser.v1`):** `loadBrowserOfflinePreferences` / `saveBrowserOfflinePreferences` in `resources/js/lib/offline-storage-arch.ts` unify `preferredDriver` (`opfs` | `indexeddb` | `local`), `logoutRetention` (`keep` | `clear`), and `deviceTrustChosen` across `StorageSettings.tsx`, `OfflinePins.tsx`, `offline-files.ts`, and logout handlers (`AppShell.tsx`, `AccountForm.tsx`).
- **OPFS primary + automatic IndexedDB fallback & unified owner activation:** `resources/js/lib/offline-files.ts` keeps the existing canonical OPFS format (`roxifile-offline-pins-v1/owner-<id>/f<id>-v<ver>-<size>-<sha256>.bin`) and automatically falls back to `createIndexedDbDriver()` when OPFS/Web Locks are unavailable (or when the user selects `indexeddb`). `activateOfflineOwnerUnified` (used by both `Files/Index.tsx` and `Offline/Index.tsx` when online) preserves the `OFFLINE_EPOCH_KEY` fence across OPFS and IndexedDB. If `local` is saved without a connected directory picker handle yet, it degrades cleanly to `opfs` then `indexeddb`.
- **Metadata catalog sync, lightweight IDB listing & health:** Every pin/remove syncs `OfflineCatalogStore` (adding optional `mimeType` and `extension` fields) and emits `roxifile:offline-pins-changed` so `Files/Index.tsx` row badges and `/offline` stay aligned. IndexedDB listing reads only keys (`list(owner)`) and parses canonical filenames without loading full blobs into RAM; full byte-length and SHA-256 verification still runs in `readVerifiedOfflineFile` and `reconcileAndCleanOfflineStorage`. Legacy OPFS pins without catalog entries still appear with safe fallback labels.
- **Single-click auto-prepare (`503`):** `ensureServerDownloadReady` checks `HEAD /files/{id}/download?version={v}` and, on HTTP `503` (uncached remote object), automatically sends `POST /files/{id}/download-status?version={v}`, returns immediately if already `ready`/`local`, or polls `GET` until ready/local with `prepare` progress reporting. HTTP `409` fails closed as a version change without enqueuing preparation.
- **Real logout erasure (awaited before navigation):** `AppShell.tsx` and verify-mode `AccountForm.tsx` await `clearOfflineSessionOnLogout(owner)` before calling `router.post('/logout')`. It always clears `OFFLINE_OWNER_KEY` synchronously and, when `logoutRetention === 'clear'`, clears `OfflineCatalogStore`, `roxifile-offline-pins-v1/owner-<owner>`, and IndexedDB entries for that owner only.
- **Authenticated `/offline`, zero-PII static `/offline-shell` & waiting SW updates:** `GET /offline` renders `Offline/Index` with `offline_owner`. `GET /offline-shell` is a public static shell containing zero CSRF tokens or user data, emitting transitive Vite `imports` and `css` as `<link rel="modulepreload">` / `<link rel="stylesheet">` (without walking `dynamicImports` or looping on cyclic imports) and `resources/js/app.tsx` as the module entry script. `public/sw.js` (`roxifile-static-v2`) precaches `/offline-shell` and its referenced build assets strictly as a network-failure navigation fallback, omits `skipWaiting()` during `install` so updated service workers enter `waiting` and trigger the user-visible refresh toast (`SKIP_WAITING` on user click), and never caches authenticated APIs, media, files, or navigation responses.

### Local validation (2026-12-21)

- `bash scripts/check-domain-layout.sh`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`: passed.
- `APP_ENV=testing cargo test --locked --lib http::handlers::offline -- --test-threads=1`: **1/1 passed**.
- `APP_ENV=testing cargo test --locked --test welcome -- --test-threads=1`: **4/4 passed** (including auth/redirect/prop checks on `/offline` and zero-PII/CSRF checks on `/offline-shell`).
- `npm run check` (`vp check`): **234** formatted / **216** checked, **0** errors/warnings.
- `npm run types:check` and `npx tsc --noEmit -p tests/frontend/music-fixture/tsconfig.json`: passed.
- `npm run test:frontend`: **152/152 passed** (including `offline-files.test.ts` covering `200`, `503` auto-prepare, queued polling, `failed`, and `409`, plus `pwa-shell.test.ts`).
- `npm run build`: passed (`2.76s`).
- Chromium suites (sequential): `file-manager-browser.mjs` passed (including `503` auto-prepare -> pin -> row badge -> `/offline` -> offline banner -> direct verified `<img>` preview -> `Check health` -> remove, **92** UX combinations, and **19** Persian/IRANYekan checks), `transfer-manager-browser.mjs` passed, and `music-browser.mjs` passed (**24** design combinations).
- Remaining open: Package 2 (Offline Music & Gallery), Package 3 (TUS OPFS staging, selective sync, Local Folder picker, `ROXI-13E` large-file benchmarks, `ROXI-13-GATE.01–.06` browser restart/Firefox/cross-account/OS picker), live deployment, and release approval.

## Package 2 update — Offline Music & Offline Gallery (2026-12-21)

- **Isolated Offline Music engine (`resources/js/lib/offline-music.ts`):** Stores audio blobs and metadata strictly under `roxifile-offline-music-v1` (OPFS `owner-<id>/` primary + IndexedDB `roxifile-offline-music-v1` fallback), completely isolated from `roxifile-offline-pins-v1` so file pin directory invariants remain intact. Enforces `64 MiB` per track and `256 MiB` per account, auto-prepares `503` storage tracks via `POST /files/{id}/download-status` + polling, streams and incrementally SHA-256 hashes both storage and Telegram chat audio, merges playlist IDs without re-downloading cached tracks, and downloads playlists sequentially to avoid Telegram `FloodWait` / `409 busy` storms.
- **Extended `OfflineMusicStore` (`resources/js/lib/media-player-engine.ts`) & logout erasure (`resources/js/lib/offline-files.ts`):** Added optional `artist`, `album`, `durationSeconds`, `sourceUrl`, and `artwork` metadata plus `mergePlaylistIds(...)`. `clearOfflineSessionOnLogout` now also clears `roxifile-offline-music-v1` (OPFS and IndexedDB) strictly for the signed-out owner when `logoutRetention === 'clear'`.
- **Transparent local playback (`useMusicPlayer.ts`, `MusicPlayback.tsx`, `MusicPlayerBar.tsx`):** Checks `readVerifiedOfflineTrackBlob` before streaming, revokes `blob:` URLs deterministically on track switch/reset/unmount, disables `watchStoragePlayback` network feedback during local playback, preserves canonical stream URLs in playback resume snapshots, and renders a compact `[data-playing-offline="true"]` emerald badge without increasing player height.
- **Offline Music & Gallery UIs (`Music/Index.tsx`, `TrackCollection.tsx`, `Gallery/Index.tsx`, `AppShell.tsx`, `CommandPalette.tsx`):** Added `/music?view=offline` (storage meter, Play all, Clear all confirmation, local search, offline track badges and actions menu, playlist `Save playlist offline` sequential download with progress/cancel) and `/gallery?view=offline` (additive backend `current_version` + `sha256` on `GalleryItemSummary` and `offline_owner` Inertia prop on `/music` and `/gallery`, offline photo/video save/remove badges & toolbar action, offline thumbnail `blob:` rendering, and verified `blob:` fullscreen viewer with emerald badge).

### Local validation (2026-12-21)

- `bash scripts/check-domain-layout.sh`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo clippy --locked --all-targets --features grammers-client -- -D warnings`: passed.
- `APP_ENV=testing cargo test --locked --test media_gallery --test media_library --test media_playlists -- --test-threads=1`: `media_gallery` **2/2**, `media_library` **3/3**, `media_playlists` **3/3** passed.
- `npm run check` (`vp check`): **236** formatted / **218** checked, **0** errors/warnings.
- `npm run types:check` and `npx tsc --noEmit -p tests/frontend/music-fixture/tsconfig.json`: passed.
- `npm run test:frontend`: **156/156 passed** (including new `tests/frontend/offline-music.test.ts` covering metadata/playlist merge, `503` storage auto-prepare, Telegram stream verification, corruption refusal, `64 MiB`/`256 MiB` limits, sequential playlist sync, and owner-scoped logout erasure).
- `npm run build`: passed (`2.74s`).
- Chromium suites (sequential): `file-manager-browser.mjs` passed (including Package 1 offline flow, Package 2 Offline Music save/offline `blob:` playback/`[data-playing-offline]` badge/390px RTL/remove, Package 2 Offline Gallery save/offline viewer `blob:` img/badge/390px RTL/remove, **92** UX combinations, and **19** Persian/IRANYekan checks), `transfer-manager-browser.mjs` passed, and `music-browser.mjs` passed (**24** design combinations).
- Remaining open: Package 3 (TUS OPFS staging, selective sync, Local Folder picker, `ROXI-13E` large-file benchmarks, `ROXI-13-GATE.01–.06`), commit/deploy of Package 2, and release approval.

### Preview deploy (`Roxi` — commit `0848aa1`, 2026-12-21)

- Committed on `main` as `0848aa1` (`feat(offline): add Offline Music and Offline Gallery workspaces and local playback`) and pushed `c224255..0848aa1`.
- Built release binary with `cargo build --release --locked --features grammers-client` (SHA-256 `a47312f21a20f40f8da07e82f6df84dd27c675fced6b487af4064ae6d5d004db`) and deployed binary + `public/build` + `public/sw.js` atomically to `Roxi`.
- All 6 `supervisord` services `RUNNING` (`roxifile-*` as `ubuntu` `uid=1000`, `herdr`/`desktop-commander` untouched); HTTPS checks on `https://t-k4zdyjcy.go.altare.global`: `/api/ready` `200`, `/login` `200`, `/music` `401`/`302`, `/gallery` `401`/`302`, `/offline-shell` `200` (`"component":"Offline/Index"`, `"offline_shell":true`, `CSRF_COUNT=0`), `/sw.js` `200`, `/build/assets/app-BIXlIxdA.css` `200`.

## Package 3 update — Local Folder, Budgets, Folder Sync, TUS OPFS Staging & Restart Gates (2026-12-21)

- **Configurable offline storage budget (`offline-storage-arch.ts`, `offline-pins.ts`, `offline-files.ts`, `offline-music.ts`, `StorageSettings.tsx`, `Offline/Index.tsx`, `OfflinePins.tsx`):** Added `budgetBytes` (default `256 MiB`, clamped `[64 MiB, 4096 MiB]`, selectable tiers `256 MB`, `512 MB`, `1 GB`, `2 GB`) to `BrowserOfflinePreferences` and enforced it across OPFS (`pin(..., budgetBytes)`), IndexedDB, Local Folder, and Offline Music.
- **Native Local Folder handle store & verified copy migration (`resources/js/lib/offline-local-folder.ts`, `offline-files.ts`, `StorageSettings.tsx`):** Persists `showDirectoryPicker` handles per owner in isolated IndexedDB `roxifile-offline-handles-v1`, degrades cleanly to browser storage when disconnected or permission-revoked (`prompt`/`denied`), shows per-driver usage via `summarizeDriverUsage`, and migrates saved copies between drivers via `migrateVerifiedCopy` (SHA-256 readback verification; source preserved on failure). Logout clears connected `local` copies only when permission is already `granted` (never prompts on sign-out).
- **Selective folder offline sync & version updates (`offline-files.ts`, `Files/Index.tsx`, `OfflinePins.tsx`):** `syncFolderForOffline` wraps `planSelectiveOfflineSync`, skips unchanged cached copies, downloads new files, pins new versions and removes superseded copies only after verification, and reports oversize (`> 64 MiB`) and budget skips. Added `Save folder offline` menu action + non-blocking progress bar with Cancel on `Files/Index.tsx` (fetching `/files/verified` up to 5 pages of `per_page=100`), plus `New version available` / `Update offline copy` in `OfflinePins.tsx`.
- **TUS OPFS upload staging & recovery (`resources/js/lib/transfer-staging.ts`, `TransferManager.tsx`):** Wired `TusStagingManager`, `TusRecoveryStore`, `MultiTabCoordinator`, and `handleLogoutOfflineStorage` on isolated OPFS root `roxifile-tus-staging-v1` (bypassing files `> 64 MiB`). User-paused uploads (`state: 'paused'`) never auto-resume on reload/restart and retain `Resume with exact file` alongside a one-click `Resume without reselecting` button. Unpaused interrupted uploads (`state: 'uploading'`) auto-hydrate and resume across `F5` reloads (`state === 'reselect'` without in-memory `File`) and full Chromium process restarts without `<input type="file">`. Completed, cancelled, terminated, expired, and orphaned stages are cleaned up automatically, and logout delegates to `clearTusStagingOnLogout`.

### Local validation (2026-12-21, uncommitted on `0848aa1`)

- `bash scripts/check-domain-layout.sh`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo clippy --locked --all-targets --features grammers-client -- -D warnings`, `git diff --check`: passed.
- `npm run check` (`vp check`): **240** formatted / **222** checked, **0** errors/warnings.
- `npm run types:check` and `npx tsc --noEmit -p tests/frontend/music-fixture/tsconfig.json`: passed.
- `npm run test:frontend`: **162/162 passed** (`fail 0`), including `tests/frontend/offline-package3.test.ts` and updated `offline-files.test.ts`.
- `npm run build`: passed (`2.97s`).
- **Large-file measurements (`ROXI-13E`):**
  - `ROXI-13E.01` (`16 MiB` Chromium OPFS): `write=162ms`, `verify=84ms` (`offline-restart-browser.mjs`).
  - `ROXI-13E.02` (`64 MiB` Chromium OPFS): `write=383ms`, `verify=334ms` (`offline-restart-browser.mjs`).
  - `ROXI-13E.03` (`100 MiB` Node streaming SHA-256, 1 MiB chunk): `2619ms`, RSS delta `1.0 MiB` (`offline-package3.test.ts`).
  - `ROXI-13E.04` (`200 MiB` Node streaming SHA-256, 1 MiB chunk): `3564ms`, RSS delta `0.0 MiB` (`offline-package3.test.ts`).
- **Browser suites (sequential):**
  - `node tests/frontend/offline-restart-browser.mjs`: passed (`ROXI-13B.09`, `ROXI-13E.01/.02`, `ROXI-13-GATE.01` persistent Chromium restart + offline preview, `ROXI-13-GATE.02` metadata-loss reconciliation, `ROXI-13-GATE.03` owner isolation, `ROXI-13D` unpaused OPFS TUS auto-resume across `SIGTERM` restart + cleanup, `ROXI-13-GATE.04` simulated `showDirectoryPicker` + verified migration of 2 copies, `ROXI-13-GATE.06` safe OPFS/`showDirectoryPicker` degradation).
  - `node tests/frontend/transfer-manager-browser.mjs`: passed (paused-upload restart + `Resume with exact file` contract preserved).
  - `node tests/frontend/file-manager-browser.mjs`: passed (incl. Package 1/2 offline E2E, **92** UX combinations, **19** Persian/IRANYekan checks).
  - `node tests/frontend/music-browser.mjs`: passed (**24** design combinations).
  - Real headless **Mozilla Firefox 162.0.1** WebDriver BiDi smoke check on `/account?section=advanced`: `hasUnsupportedNote=true`, `hasOpfs=true`, `hasIdb=true`, `hasPicker=false`, `supportedText=true`.
- **Remaining open / Release: Not ready:** Package 3 is uncommitted/undeployed; physical OS native directory-picker click QA (`ROXI-13-GATE.04`), full interactive Firefox offline pin/music/restart suite, `ROXI-13E.05` (`> 200 MiB` browser quota trials), and live server/Telegram QA remain open.
