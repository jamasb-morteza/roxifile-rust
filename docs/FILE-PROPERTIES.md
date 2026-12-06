# File properties and custom metadata (ROXI-10B)

GET /files/{id}/properties returns an owner-scoped verified catalog projection,
including original/display name, extension, size, MIME evidence, SHA-256,
timestamps, directory, provider, connection ID/kind/registry state, encryption
status, trash state and custom metadata revision. All BIGINT values are
decimal strings. It does not expose Telegram account/message/document IDs,
provider locators, session snapshots, proxy credentials or spool paths.
Connection state is registry state, not a live health check. Authorization
and visible ancestry are checked under the existing owner-row transaction
lock. Individually trashed files can be inspected but not edited; hidden
ancestors make the file unavailable.

The current upload pipeline does not implement RoxiFile-managed content or
metadata encryption. The server reports not_managed for the existing verified
pipeline, not a claim that arbitrary input bytes are plaintext. Phase 14 must
introduce trusted encryption descriptors and protected metadata handling
before encrypted uploads are supported. The status is not client-writable.

PATCH /files/{id}/metadata replaces the complete per-entry custom metadata map:
```json
{"revision":"0","entries":[{"key":"project","value":"RoxiFile"}]}
```
Keys are unique ASCII identifiers (1–64 bytes, starting with a letter,
letters/digits/underscore/hyphen/dot thereafter). Values are strings up to
256 UTF-8 bytes, without control or bidi override/isolate characters.
At most 16 entries, maximum compact JSON size 4096 bytes; empty entries clear
the map. Database JSONB object/8192-byte constraints provide a second storage
bound; semantic validation is performed by the application. This is ordinary
server-readable metadata, not a secret store. A stale revision yields 409,
without overwriting another edit. The write and revision increment occur in
one transaction. No arbitrary storage-object attributes are writable.
File copies, including directory copies, inherit an independent metadata
snapshot and start at revision zero. Subsequent metadata changes do not affect
the original or other copies. No bytes are uploaded again.

The existing React/Inertia File Manager exposes Properties in the single-file
toolbar/context menu, an English/Persian property dialog and bounded text-field
editor. It renders values as text, warns against storing secrets, distinguishes
registry status from reachability and permits reloading after conflicts.

Validation 2026-12-04: 5 isolated PostgreSQL database tests, 12 catalog HTTP
tests and 1 targeted local simulator test passed. The new simulator test
covers redacted projection, guest/other-owner rejection, optimistic revision,
invalid/duplicate/oversized metadata, independent copy snapshot, clear,
trash/hidden-ancestor checks and no additional publication. Strict Clippy
passed with and without Grammers; frontend typecheck, seven existing unit
tests, targeted lint (zero errors/warnings), build and extended Chromium
production-asset mock API smoke passed (properties, save, conflict/reload).
No live network request, new Telegram upload or real user mutation was needed
for these tests. Authenticated browser E2E, full regression, actual encryption
and richer legacy metadata parity remain release gates.

## 2026-12-06 — Authenticated local acceptance (ROXI-10B)

The authenticated browser-to-application E2E now exercises metadata in
the same committed private PostgreSQL / real Laravel HTTP / loopback
Telegram simulator lifecycle described in FILE-MANAGER-E2E.md.

Fixed a frontend consistency defect: the Properties dialog previously
updated only its own state after GET/reload and PATCH, leaving the
loaded catalog's tags and metadata revision stale. The dialog now
reports its authoritative snapshot to the parent via a stable callback;
the matching loaded entry receives the revision and tags without a
page refresh, changing selection, or resetting pagination. This does
not bypass the backend revision fence or make other clients' edits
visible until read/reloaded.

The extended actual-browser test verifies the exact SHA-256 and size
of the uploaded binary, filename/original name/extension, unknown MIME
fallback, timestamps, redacted Telegram connection, not_managed
encryption status, and displayed properties. Persian tags and custom
fields are saved and projected in the list. Script-shaped metadata is
stored/rendered as text; the test checks it does not execute.
129 two-byte characters are rejected by the editor and server (422).
A competing HTTP write against the open dialog produces a real 409
without overwriting its metadata; reload retrieves the winning value.
A copy starts at revision zero with an independent metadata snapshot.
Editing its description and tags does not change the original. Bulk
set succeeds directly after that edit, with no intervening refresh.
A later competing HTTP write against one selected entry causes the
whole bulk update to fail, leaving the other entry/revision unchanged.
Refresh and bulk remove preserve unrelated fields and distinct tags.
Trashed entries expose read-only Properties and reject writes (404).

Validation:
- Initial fixture source had a quoting error in its selector expression;
  corrected before running the browser. No production bug inferred from
  that fixture syntax failure.
- PID 380240 exit 0: TypeScript, fresh production build and extended
  authenticated E2E (12.89 seconds), including existing upload, download,
  copy, move, global trash, purge and simulator reclamation.
- PID 381520 exit 0: independent committed PostgreSQL connection race
  (one winner at the same revision), three targeted provider-simulator
  regressions (properties/visibility/authorization, catalog identity
  and metadata, signature MIME/copy/range download), all 14 catalog
  tests, all 40 frontend tests, existing Chromium mock-API smoke,
  scoped lint/format (zero warnings/errors), Rust format and git diff.
- 59 distinct top-level tests passed (1 authenticated E2E + 4
  backend targeted/concurrency + 14 catalog + 40 frontend), plus the
  existing Chromium fixture. Zero final failures. The multiple
  assertions in a browser lifecycle are not separate test counts.

Local acceptance PASS, production release NOT READY. The E2E uses
unknown binary MIME; recognized signature MIME is separately covered
by the provider-simulator regression. The competing browser HTTP
requests are sequential on the same session; actual concurrent writes
are covered by the independent PostgreSQL pool test. Live authenticated
Telegram RPC, richer legacy metadata parity, actual protected metadata
encryption, dedicated tag filtering, cross-browser QA and independent
security/performance audit remain open. No schema/development DB or
production backend algorithm change. No commit, push, branch or worktree.
