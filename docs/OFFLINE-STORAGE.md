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
