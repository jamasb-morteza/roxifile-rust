# File catalog and virtual folders (ROXI-10A)

## Schema and ownership

The forward migration 2026_12_04_040000_create_file_catalog creates independent
files and directories tables in the dedicated PostgreSQL database. The native
Laravel Rust File and Directory models have owner policies; mutations first
load an owner-scoped record and invoke its policy. Composite foreign keys
bind directories to their parent owner and files to their transfer and folder
owner, preventing cross-owner parent/transfer references in PostgreSQL.

A file currently has one catalog record per verified Telegram upload; its
primary key is the original transfer ID. The transfer remains the immutable
storage identity. This preserves existing public IDs without inventing a
second independent blob identity. A future copy/sharing implementation must
separate logical file entries from immutable objects before allowing multiple
references. Do not copy transfer evidence or reuse a remote locator casually.

Migration backfill uses verified bound transfers only, with deterministic
roxifile-{id}.bin names; no legacy PHP rows are imported. Applied locally
2026-12-04: 6 catalog rows, 6 matching completed transfer sizes and digests,
0 directories. The original six transfers remain completed.

The verification commit and catalog INSERT run in the same PostgreSQL
transaction. Only bound Telegram transfers produce entries; unbound generic
transfer fixtures retain their existing contract. A failed catalog insert
rolls back the completed state. Publication reconciliation verifies the
already-observed destination instead of sending a second message.
A newly materialized file starts in the virtual root. Browser filenames
are decoded from bounded TUS metadata and validated as display text
(no separators, controls or bidi override/isolate characters; max 255 bytes).
Invalid or absent names use a deterministic fallback. File size and SHA-256
come only from independently verified evidence, not from rename input.

## Stateful authenticated endpoints

| Method | Path | Purpose |
|---|---|---|
| GET | /files/verified | Files in root or selected directory |
| GET | /directories | Child directories of root or selected directory |
| GET | /directories/{id}/breadcrumbs | Owner-scoped path from root to directory |
| POST | /directories | Create a folder |
| PATCH | /directories/{id} | Rename, move, trash or restore a folder |
| PATCH | /files/{id} | Rename, move, trash or restore a file |

List query parameters: directory (positive decimal ID, omit for root),
before (exclusive positive decimal cursor), trash (0 default or 1).
Each list returns data and next_cursor, ordered by descending ID, with at
most 50 rows. The trash view is per-parent and shows explicitly deleted
direct children; no global flattened trash browser yet. A deleted ancestor
makes the entire subtree unavailable until that ancestor is restored.
Breadcrumbs do not include a synthetic root row. Responses are private
and no-store; identifiers and byte sizes use decimal strings for BigInt.
Files are rechecked against completed transfer evidence and bound provider.
No session, Telegram account/message locator, spool path or secrets are exposed.

POST example: {"name":"Reports","parent_id":null}
PATCH examples:
- {"action":"rename","name":"New name"}
- {"action":"move","parent_id":"123"}
- {"action":"move","parent_id":null} (or omit parent_id for root)
- {"action":"trash"}
- {"action":"restore"}

For files the move parent_id becomes directory_id. Folder names are unique
among active siblings (case-sensitive, including the root); file display
names may repeat, including within a directory. Restore rejects a conflicting
active folder name instead of overwriting. Trash is metadata only; it does
not delete any remote object or spool. Moving or editing a hidden descendant
is denied. Restoring a folder preserves separately trashed descendants.

Mutations use native validated request structs and the stateful web/CSRF
middleware. Owner-scoped 404s hide unrelated resources. Directory operations
serialize on the owning users row inside a transaction, including visibility,
cycle detection and depth validation. Recursive ancestor paths are limited
to 64 folder levels; moving a subtree validates its maximum depth. List and
breadcrumb reads use the same owner lock for consistent visibility. This is
a conservative correctness-first choice; high-contention performance and
independent multi-connection race tests remain open. Direct privileged SQL
can bypass the application cycle rule; composite FKs do not prohibit every
possible cycle. No permanent deletion or remote copy implementation.

## Validation

2026-12-04: five catalog integration tests passed (nested create/rename/move,
cycle rejection and breadcrumbs, trash/restore conflicts and preserving
separately trashed children, owner boundaries and invalid inputs, depth
limit, 51-row cursor paging). The local HTTP TUS-to-TCP simulator test
published once, verified destination bytes, created exactly one file,
renamed/moved/trashed/restored it and verified unchanged publication count
and completed transfer state. A separate injected catalog INSERT conflict
proved atomic rollback of completion, retained source and successful
read-only reconciliation without republishing. Five database tests passed,
including migration count 11. No external Telegram request was performed.

## Remaining work

React/Inertia navigation, browser upload to a selected destination folder
rather than the root, original immutable metadata, MIME/extension detection,
authorized download/preview, object identity separation for copy and grants,
bulk operations, global trash listing, permanent deletion with a remote
settlement protocol, and concurrent multi-connection stress tests.

## Independent storage objects, metadata, copy and retained download — 2026-12-04

Forward migration 2026_12_04_050000_separate_storage_objects applied to roxi_storage.
All six previous file IDs and references were preserved; six storage objects
match independently verified transfer sizes and SHA-256. New file IDs are
allocated independently by PostgreSQL identity; storage object IDs remain the
source transfer IDs. Composite FK (object_id,user_id) prevents foreign-owner
references. Size, digest, verified time and original display name live on the
object. Old rows preserve their existing catalog name as original_name;
the historical browser name and content MIME cannot be reconstructed from
these records, so their MIME is unknown/application/octet-stream.

New verified objects record a conservative content-signature classification
from the actual remotely downloaded, SHA-256 verified bytes. The recognized
formats include PNG, JPEG, GIF, PDF, ZIP, WebP, Ogg, FLAC, WAV and ISO BMFF/MP4.
Unknown content uses application/octet-stream. This is a signature hint, not
a decoder, antivirus check or proof that a document is safe to preview.
Browser-supplied MIME is not trusted. Extension is derived from the current
display name, independently of the original name and immutable MIME.
File list returns original_name, extension, mime_type, mime_source,
created_at_unix, updated_at_unix alongside prior fields.

POST /tus optionally accepts Roxifile-Directory: <positive folder ID>
when an authorized Telegram storage connection is selected. Placement is
validated under the owner lock in the reservation transaction and stored
as target_directory_id. Foreign/deleted parents are rejected at creation.
If a folder is trashed after reservation, verified completion honors the
original placement; the file remains hidden until its ancestor is restored.
Folder targets are protected by composite foreign keys. Browser upload UI
is not yet wired to these headers.

POST /files/{id}/copy with {"parent_id":null,"name":"optional name"}
creates an independent same-owner entry pointing to the existing verified
object. No remote copy or upload is performed. Foreign owners, trashed sources
and hidden/foreign destinations are denied. Cross-user sharing remains
unimplemented; do not make a cross-owner object reference.

GET and HEAD /files/{id}/download stream the verified retained local
spool source. The catalog entry and ancestors must be visible to the
authenticated owner. A stable exclusive spool lock is held for the read,
and each requested part is read and hashed against its durable ACK digest
before any bytes of that part are emitted. The stream supports single
closed/open-ended/suffix byte ranges (206), unsatisfiable/multi-range
rejection (416), content length and attachment-only octet-stream/nosniff
headers. If-Range causes a full response; no ETag/conditional implementation.
Four downloads per process are admitted; the stable exclusive lock may
reject concurrent reads of the same object. After cleanup or if the local
source is missing/busy, return 503. A corrupt part aborts the stream;
no bytes from that part are delivered. Existing open streams are authorized
at start; new requests are checked again. This is NOT a complete remote
download engine. Remote retrieval, verified cache fill, cancellation/QoS
across processes and full HTTP conditional semantics remain open.

GET /files renders authenticated Files/Index using React, TypeScript,
Inertia and Tailwind. It includes root/folder navigation, breadcrumbs,
cursor paging, folder creation, per-entry rename, copy, move, trash and
restore, and retained-source download links. Same-origin JSON mutations
use the documented CSRF meta-token header. Move currently accepts a folder
ID rather than a folder picker. No browser upload/selection/bulk actions,
visual browser run, complete localization or Shadcn component system yet.
Frontend typecheck and production Vite build passed; page authorization
and component selection are covered by the native Inertia request test.

Evidence: six catalog integration tests passed. Local TCP simulator tests
passed direct upload to selected folder, foreign folder rejection with no
orphan reservation, trash-before-completion/restore visibility, genuine PDF
signature despite a false browser MIME, renamed extension independent of
MIME, same-object copy, owner isolation, full/suffix/cross-part ranges,
HEAD/416, corrupt-source stream abort, cleanup 503 and prior publication
rollback/reconciliation. No real Telegram traffic or legacy PHP change.


## Remote cache update

The later download_cache migration adds shared per-object rehydration after verified spool cleanup. The earlier retained-only limitation is superseded by the local-tested remote cache path. See REMOTE-DOWNLOAD.md for preparation, worker option, retry, quotas, HTTP and outstanding release gates.

## Bulk operations update

See [BULK-OPERATIONS.md](BULK-OPERATIONS.md) for the atomic mixed file/folder mutation API and bounded recursive same-owner directory copy. The earlier bulk and directory-copy limitations are superseded for the backend; browser controls and release validation remain open.

## Permanent catalog purge

See [PERMANENT-DELETION.md](PERMANENT-DELETION.md) for the explicit trash-only atomic purge and pending last-reference intent contract. Remote deletion and physical quota reclamation are not implemented.

The subsequent provider settlement increment in PERMANENT-DELETION.md supersedes the earlier provider-deletion limitation for the explicit local-tested operator worker. Live provider QA and automatic destructive dispatch policy remain open.

## Interactive File Manager

See [FILE-MANAGER-INTERACTION.md](FILE-MANAGER-INTERACTION.md) for connected selection/bulk operations, folder picker, context menu, keyboard and internal drag/drop, typed purge confirmation, deletion receipts and local Chromium fixture evidence. Earlier UI limitations are superseded for these interactions; authenticated E2E and live provider release gates remain open.

See [FILE-PROPERTIES.md](FILE-PROPERTIES.md) for the verified properties projection and per-entry JSONB metadata contract.

See [FILE-PREVIEW.md](FILE-PREVIEW.md) for verified inline media and text preview, shared cache admission, security headers and PDF/document rendering release limitations.

See [FILE-VERSIONING.md](FILE-VERSIONING.md) for immutable file versions, owner-scoped current projection, historical reference accounting, download version pins and retention limitations.
