# File versioning — ROXI-10E.01

Local implementation candidate, 2026-12-04.

## Storage contract

Migration 2026_12_04_150007_create_file_versions creates an owner-scoped
immutable snapshot relation with a bounded sequence (1 through 100).
Existing file entries are backfilled with version 1. New uploads and
copies create version 1 automatically in the file insertion transaction.
The logical file identity (id and owner) is immutable. Its current_version
and object_id are a projection of the current immutable snapshot, not an
in-place edit of storage bytes. A deferred composite foreign key, sequential
insert/pointer triggers and immutable-version guards enforce the relation.
Direct deletion of a surviving file's versions is rejected.

The normal verified-upload flow creates a separate file. To append its
verified current object as a version of an existing logical file, select
that source file (with its expected version). Restoring an older snapshot
appends a new version referencing the original object. Both operations
are owner-scoped, active/visible ancestry checked and serialized on the
existing owner lock. The expected target and source version numbers fence
concurrent edits. The same object as the current version is rejected.
All earlier versions remain available in history. At 100 snapshots, the
operation fails closed; no automatic pruning. The target's display name,
directory, favorite and custom metadata remain independent of content
versions. A normal copy takes the current snapshot only, not its history.

GET /files/{id}/versions returns current_version, trashed state and at
most 100 descending snapshots (number, original_name, MIME, size as
decimal string, SHA-256, created_at_unix). POST to the same route accepts
either {"expected_version":1,"source_file_id":"42","source_version":1}
or {"expected_version":2,"restore_version":1}. It never accepts raw
storage locators or unverified bytes. Trashed entries can be inspected
if their ancestry is visible but cannot receive new versions.

## Reference and download safety

Current and historical references protect objects from provider deletion.
The database deletion-intent guard, catalog purge, all provider deletion
settlement stages and local/remote reconciliation consider file_versions.
Purging a logical entry cascades its history and requests provider deletion
only for distinct objects with no current or historical reference left.
The existing subtree bound remains and at most 1024 distinct version
objects may be purged in one transaction. Explicit provider settlement
remains separate. Appending or restoring a version does not upload bytes,
create storage objects or reserve extra local bytes. Retained objects
remain subject to existing spool/cache reservations; no new logical
library quota system is claimed.

Download, preview, text preview and cache control/status use a version
or object precondition. File-manager requests pin ?version=N; transfer
manager requests pin ?object=OBJECT_ID for its existing current-file
mapping. The server rejects stale pins (409) before admission under the
owner lock. For compatibility an unpinned request is accepted only for
version 1; versioned files require a pin. Existing in-flight readers retain
their immutable source. A later Range request must never silently select
different bytes. Historical versions are restored as a new current version
before downloading; direct historical streaming and independent historical
cache controls are not provided. Current-only search, duplicate detection,
properties and transfer-manager file mappings remain current-only.
An old cache may have no current-file mapping and continue under its
existing cache lifecycle.

## UI and verification

The English/Persian File Manager Versions dialog lists history and current
snapshot, supports choosing another active file from the loaded view and
restoring an earlier version with explicit confirmation, and refreshes the
catalog and transfer manager after success. No dedicated replacement TUS
workflow, cross-folder picker, per-version purge or automatic retention.

79 backend tests passed (5 database, 12 catalog and 62 simulator; four
simulator special harness tests ignored). The targeted version test uses
two verified simulator objects, stale source/target and download pins,
owner isolation, immutable-history guard, quota invariance, reconciliation
of a historical-only object, shared-reference purge and restoration. Both
strict Clippy configurations passed. Frontend typecheck, targeted lint
(0 warnings/errors), 15 unit tests, production build and both Chromium
mock-API smoke tests passed. The file-manager fixture verifies history
display, restore and refreshed download pin. A fixture refresh race was
corrected and rerun. No authenticated real-browser E2E, real Telegram
operation, actual multi-connection version race/stress or production
migration. No new dependency. Version history is local implementation
complete, not a release claim. Encryption/sharing/offline integrations
must explicitly support version identity before those features ship.
