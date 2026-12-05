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
