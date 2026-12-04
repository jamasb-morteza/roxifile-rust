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
