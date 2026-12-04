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
