# Verified file preview (ROXI-10C)

The authenticated GET/HEAD /files/{id}/preview endpoint shares the existing
verified retained-spool/cache reader, per-part digest validation, stable lock,
owner/visible ancestry checks, bounded read admission and single-range
streaming implementation. It never accepts a provider locator, enqueues
a transfer or serves a pending/deleted/hidden/foreign file. The ordinary
/download endpoint remains application/octet-stream attachment.

## Supported preview candidate

Inline types require signature-derived verified storage metadata, not client
upload MIME, extension, display name or arbitrary query parameter:

- JPEG, PNG, GIF, WebP and AVIF: maximum 32 MiB per file.
- MP3 (ID3 signature), FLAC, WAV and Ogg: native audio controls.
- ISO BMFF/MP4 signature: served as video/mp4 with native video controls.
  Actual codecs, duration and decode support depend on the browser;
  a signature is a format hint, not a complete file/codec validator.
- PDF: up to 32 MiB, dedicated PDF.js worker with bounded canvas rendering, page navigation and zoom. No iframe, PDF scripting, XFA or annotation execution. See Stream A evidence.
- GET /files/{id}/preview-text: up to 1 MiB of verified bytes, whole-file
  UTF-8 validation and no control characters except tab/newline/CR.
  Responds with a JSON text field, never an HTML document. React renders it
  as text in a pre element. Text-based documents, source, markup, Markdown
  and CSV can be inspected literally; no Markdown/HTML execution, rich
  formatting or spreadsheet/PPT renderer is implemented.
- DOCX and ODT: verified ZIP signature and supported extension, bounded extraction of allowlisted XML and inert text only. Maximum 8 MiB archive; no macros/relationship resolution, external viewer or formatting. Original-download fallback for other Office documents.

The inline endpoint accepts only fixed MIME types and returns nosniff,
private no-store, same-origin CORP, no-referrer, SAMEORIGIN frame policy and
CSP sandbox with default-src none, base-uri none, form-action none and
frame-ancestors self. HTML, SVG, JS, archive and other unsupported inline
types are rejected. The separate JSON text endpoint uses the same response
restrictions. MIME source must be signature for inline media. Renaming a
file never changes its verified MIME. Existing unknown metadata is not
automatically reclassified or backfilled. New verification recognizes AVIF
major brands and bounded ID3 header evidence. No server-side decoder or
transcoder executes arbitrary uploaded content.

Media reads use 200/206, Content-Length/Content-Range, HEAD and 416 handling
from the download path. Concurrent range requests may meet existing read
admission or exclusive spool lock limits and receive 503. Seek and playback
quality over a real network, codec coverage, pixel/decompression budgets and
additional PDF/font/Office compatibility and renderer security/resource audit remain release gates.

## File Manager interaction

Single-file Preview from toolbar/context menu, double-click noninteractive
file row, or Enter on a selected file. Fetch status first; if local/ready,
check the approved content type with HEAD or fetch bounded text. Otherwise
offer explicit Prepare preview using existing POST download-status, and poll
queued/retry/removing states. Preparation may download the entire object.
GET never enqueues work. Closing the dialog stops polling and removes media
elements; it does not cancel an already requested shared cache job. Media
uses browser HTTP Range streaming, not an entire-file JavaScript Blob.
Unsupported formats and failures have original-download fallback. EN/FA
strings, RTL and existing modal keyboard/busy behavior apply.

## Validation (2026-12-04)

55 library + 5 isolated PostgreSQL + 12 catalog HTTP + 4 targeted local
simulator tests passed (76 total), including new text and image evidence,
spoofed client MIME rejection, literal HTML/script JSON, binary text
rejection, 1 MiB limit, owner/trash checks, PDF header/range/HEAD checks,
missing source without automatic cache admission, verified cached range
after local retirement, and ordinary attachment regression. Strict Clippy
passed with and without Grammers.

Seven frontend tests, TypeScript, targeted lint (zero warnings/errors),
production build and Chromium production-asset loopback mock API smoke
passed. Synthetic PNG decoded, WAV and 64x64 MP4 loaded, explicit text cache
preparation and inert script-shaped text verified, PDF iframe sandbox
attribute checked (not page rendering). The browser fixture requires
Chromium, Node WebSocket and FFmpeg with libx264 to generate a tiny synthetic
video; no real user data, Telegram requests, external services or DB access
are used by the browser fixture. Two initial fixture failures (oversized
TUS PATCH and Chromium profile cleanup race) were corrected and rerun.

ROXI-10C.01/.02/.03/.05 are local implementation candidates; .04/.06 remain
open for verified PDF page display and additional supported document
rendering. Authenticated browser E2E, real media seeking, cross-browser QA,
security review, full regression and codec/legacy format parity remain
open. No migration or new Cargo/npm dependency. No commit.

## Stream A follow-up (2026-12-04)

The previous iframe-only evidence above is historical. Actual PDF page pixels, navigation and zoom, inert DOCX/ODT output, malformed documents, and the full synthetic Chromium file manager fixture now pass. PDF.js is pinned; there are no external document-viewing requests. See [STREAM-A.md](parallel/STREAM-A.md) for precise budgets, test results and remaining release gates. ROXI-10C.04 is a local implementation candidate; .06 remains partial.

## 2026-12-06 — ROXI-10C.06 document-format acceptance

The read-only PHP reference (resources/js/lib/filePreview.ts and the
Files/Index.vue preview allowlist) supports media, PDF and literal text,
not an Office document renderer. Rust extends that baseline with six
bounded document types: DOCX, ODT, XLSX, ODS, PPTX and ODP. This is
text/value extraction, not layout fidelity, an Office editor or a full
document validator. Legacy binary DOC/XLS/PPT and macro-specific
extensions have original-download fallback. Small valid UTF-8 files
may still use the existing literal text preview.

The browser uses the existing version-pinned, authenticated verified
attachment endpoint (HEAD then bounded GET, application/octet-stream,
no redirect). No new server decoder or endpoint, external conversion
service, dependency or migration. ZIP indexing occurs once; exact
allowlisted XML members only. Workbook/presentation roots and
worksheet/slide namespaces, ODF body type, ZIP local/central headers,
CRC and declared/actual decompressed size are checked. DTD/entity
declarations, encrypted/unsupported selected ZIP members, duplicate
allowlisted parts, VBA project and ODF Basic/Scripts package markers
are rejected. No XML relationships, formulas, scripts, external images
or embedded objects are resolved or executed. Render text only; control
and bidi override/isolate characters are replaced. Budgets: archive
8 MiB, 2048 central entries, 32 extracted XML parts, 2 MiB per XML,
8 MiB cumulative XML, 100000 element nodes per XML, 64 levels,
10000 output lines and 200000 UTF-16 code units; abortable fetch and
decompression, existing 15-second asynchronous deadline.
DOM parsing and extraction run on the browser main thread; deadline
is not a hard CPU watchdog for synchronous parsing.

XLSX uses conventional numbered sheet parts and shared/inline strings
and cached cell values (including an explicit no-cache formula marker).
PPTX uses numbered slide parts and DrawingML text. Numeric part order
is not guaranteed to match logical workbook/presentation order; no
relationship traversal or named sheet mapping. ODS extracts literal
cell text or cached values, not expanded repeats; ODP extracts slide
text and available names. No charts, images, comments, styles, number
formatting, formula calculation or accurate pagination. ODF and OOXML
strict/alternate package layouts and comprehensive real-world Office
compatibility remain follow-up work. UI explicitly labels this as a
text-only preview with these limitations.

### Actual evidence

- `npm run build` then `scripts/qa-crash-local.sh --document-preview-e2e`.
  New opt-in test seeds 15 synthetic ZIP/XML fixtures using actual
  authenticated TUS requests, isolated PostgreSQL and loopback Telegram
  publication/byte verification (one publication per fixture).
  Chromium logs in using the actual form and opens the real File Manager
  Preview. Six positive fixtures render exact expected text; nine
  negative fixtures reject missing shared-string index, DTD/entity,
  VBA, excessive part count, mismatched ODF type, repeated output
  amplification, excessive XML depth, ODF script package and cumulative
  XML budget. These are minimal structural fixtures, not a corpus of
  complete documents exported by Office/LibreOffice. Exact original
  download bytes, nosniff, private/no-store and attachment disposition,
  direct inline ZIP rejection (415), guest (401) and other-owner (404)
  denial are verified. No request to the synthetic external relationship
  target, no implicit cache admission, extra publication or delete
  during preview.
- PID 402000 passed initial 12-document E2E; PID 406729 passed
  strengthened 15-document E2E (15.83 s), previous complete File
  Manager/Metadata E2E (16.32 s), 41 frontend tests, TypeScript, build
  and existing expanded Chromium mock-API smoke. Two independent
  top-level authenticated E2E tests plus 41 frontend tests (43);
  15 documents are scenarios within one test, not separate test counts.
- Initial fixture issues: mock preview route recognized only old IDs
  (fixed), DOCX exact expected text omitted the second literal paragraph
  (fixed), and an attempted hardening patch failed its exact-match
  assertion before writing (corrected). Final run's targeted lint
  initially reported pre-existing Node fixture type-resolution issues
  and deliberate control-character regex warning. Added fixture-only
  Node type reference and narrowly documented sanitizer lint exception.
  PID 411602 completed with exit 0: seven changed frontend files lint
  zero warnings/errors and format passed; Rust format, shell syntax,
  Git diff passed. No runtime logic changed after final E2E run.

**ROXI-10C.06 local acceptance PASS for six bounded formats.** Phase
10C release NOT READY: full authenticated media/PDF/text browser
acceptance, codecs including legacy WebM parity, renderer/zip security
and resource audit, broad real-document compatibility, live provider
and cross-browser remain open. No live Telegram, actual development
database changes, commit, push, branch or worktree.

## 2026-12-06 — Final local media/PDF/text acceptance (ROXI-10C)

Reproduce from the repository with Node, Chromium, PostgreSQL tools
and FFmpeg with libx264:

```bash
npm run build
scripts/qa-crash-local.sh --media-preview-e2e
scripts/qa-crash-local.sh --document-preview-e2e
scripts/qa-crash-local.sh --file-manager-e2e
```

The new opt-in test shares the existing private PostgreSQL / real
Laravel server / authenticated Chromium harness. Seven synthetic files
are uploaded through actual TUS HTTP requests, published once through
the loopback simulator and verified against SHA-256 and exact bytes.
PNG, eight-second WAV, eight-second 320x240 H.264 MP4, two-page PDF
with inert JavaScript OpenAction, and script-shaped UTF-8 render in
the actual application. Malformed PDF and binary text fail safely.
Native audio and video play, pause, seek to six seconds and resume;
Chromium observes HTTP 206 responses on both media paths. This proves
seeking with the browser's available buffers; it does not assert a new
network request for every seek. PDF canvas pixels change from red to
blue on the next page, and zoom increases canvas width; no iframe.
Original-download fallback and removal of mounted media on dialog
close are verified.

The MP4 is larger than one 512 KiB part. Actual HTTP HEAD/full-body
and exact closed/open-ended/suffix ranges are verified, including a
34-byte range crossing the part boundary. Unsatisfiable, multirange
and reversed requests produce 416 and correct Content-Range. Inline
responses enforce signature MIME, nosniff, private/no-store, CORP,
referrer/frame policy and sandbox CSP. Guest 401 and foreign-owner
404 checks apply to download, inline preview and text endpoints as
tested. After verified MP4 spool retirement, GET returns the expected
503 without creating a cache request. Browser opening Preview shows
Not cached; only explicit Prepare preview admits the durable request.
The controlled worker fills cache from the simulator, then playback
and seek succeed. No second publication or provider delete occurs.

Actual results: PID 421874 passed media E2E (16.22 s). PID 423191
exit 0 after fresh build: media E2E (18.12 s), document E2E
(19.27 s; 15 fixtures), core File Manager/Metadata E2E (17.58 s),
three targeted preview backend regressions and 41 frontend tests
(47 distinct top-level tests, zero failures, plus existing Chromium
mock-API smoke). Two opt-in tests shown ignored by the later filtered
backend command had already executed successfully via their separate
harnesses. TypeScript, build, targeted lint/format (zero warnings/errors),
Rust format, shell syntax and git diff checks passed. The two preview
suites cover 22 synthetic files (11 positive, 11 negative); these are
scenarios within two tests, not 22 independent test cases. The expected
uncached 503 is logged by the application, not a test failure.

**Local Preview acceptance: PASS. Production release: NOT READY.**
Representative PNG/WAV/MP4/PDF/text and six document formats have
authenticated browser evidence; additional image/audio codecs are
not exhaustively exercised, legacy WebM parity remains open, as do
real Telegram/Grammers, deployed worker scheduling, production
network/large-media performance, broad real-document compatibility,
cross-browser QA and independent renderer/security/resource audit.
No production application logic changed in this increment. Shared
test fixtures/harness only; no dependency, migration, development DB
change, live provider, commit, push, branch or worktree. Continue
independent ROXI-10D work; encryption/sharing and quota gates remain
separate.
