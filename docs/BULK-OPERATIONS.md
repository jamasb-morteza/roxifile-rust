# Atomic catalog bulk operations (ROXI-10A.09)

The stateful, authenticated POST /files/bulk endpoint shares the existing web
CSRF middleware and native Laravel validated input. The request body is capped
at 16 KiB, selection at 100 distinct entries, and all IDs are canonical
positive decimal strings. Example:

```json
{
  "action": "move",
  "parent_id": "42",
  "items": [
    {"kind": "file", "id": "7"},
    {"kind": "directory", "id": "9"}
  ]
}
```

Actions: move, copy, trash, restore. Move/copy accept a visible same-owner
destination or null/omitted parent_id for the virtual root. Trash/restore
require no destination and use the original location. File and directory
IDs occupy different namespaces. Duplicate typed entries are rejected.
Selection of an ancestor and its descendant is rejected, as is moving or
copying a folder into its own selected subtree. A hidden or foreign source
or destination fails without revealing another owner's metadata.

The response contains data in input order with kind, source_id and id
(all IDs strings). Move/trash/restore return 200; copy returns 201 and
independent catalog IDs. Responses use private, no-store. Invalid action,
kind, selection or duplicate returns 422; invalid canonical ID returns
400; missing/foreign/hidden entries return 404; folder conflicts, overlapping
selections, excessive depth or excessive copy size return 409. No overwrite,
implicit rename or partial success.

## Transaction contract

The whole operation uses one PostgreSQL transaction and one existing owner
row lock. Authorize every selected root and validate initial ancestry before
writing. Single and bulk mutations reuse the same transaction-internal
helpers and native File/Directory owner policies. Destination, visibility,
depth, name conflict and source verification rules are rechecked during
execution. A later error rolls back all previous changes and copies.
Trash/restore remain metadata-only; independently trashed descendants
are preserved.

Recursive directory copy discovers active children breadth-first with
bounded queries, a visited set, and the existing 64-level depth contract.
The total creation budget is 256 file and directory entries per request,
shared across all selected roots. Exceeding it aborts the transaction.
Copy excludes separately trashed entries and their descendants, and preserves
active hierarchy and display names. New file entries reference the same
verified immutable same-owner storage object; the existing transfer,
binding, digest, size and verification checks apply to every copied file.
No remote publication, download, spool modification or physical deletion
occurs. File names may repeat; active sibling folder names remain unique.
Copying a folder into the same parent conflicts with its existing name.

The owner lock coordinates existing catalog mutations; asynchronous upload
completion can materialize a new file independently. Copy discovers the
active file rows it sees during traversal; this is not a promised global
point-in-time snapshot of concurrent upload completions. A repeated copy
request may create additional file entries; there is no idempotency key.
Large asynchronous jobs and high-contention performance tests remain future
work. No schema migration was required.

## Local validation

2026-12-04: 10 catalog HTTP integration tests (6 prior + 4 new) passed.
New coverage includes mixed directory operations, preserved individual trash,
recursive copy, rollback after a later move/copy/restore conflict, guest and
foreign-owner rejection, overlapping roots, self/descendant destination,
invalid/duplicate/oversized selections and total recursive-copy budget.
One targeted local TCP simulator integration test passed: a verified upload,
mixed file/folder copy including a nested file, exclusion of a trashed file,
shared storage object, mixed trash/restore and rollback of a mixed move.
Exactly one simulated remote publication; no external Telegram requests.
Selection controls, bulk toolbar, folder picker, context menus and browser
validation are separate ROXI-10A tasks. Permanent deletion is not implemented.
