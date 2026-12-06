# Global trash (ROXI-10A.10)

Date: 2026-12-06. Local implementation and validation completed; production
release remains subject to broader File Manager and provider gates.

## Contract

- The main Trash button opens `/files?trash=1&trash_scope=all` from any
  active folder or collection. Existing `trash=1` with or without a
  directory remains scoped to its original parent; Folder trash remains
  available in the UI. Invalid combinations (collection, directory, or
  missing trash flag with global scope) are rejected with HTTP 400.
- Both existing listing endpoints accept the explicit scope:
  `/directories?trash=1&trash_scope=all` and
  `/files/verified?trash=1&trash_scope=all`. Authenticated owner predicates
  and private/no-store response policy are unchanged. Each list has a
  separate exclusive descending decimal-ID cursor and at most 50 entries.
- Only explicitly deleted entries with a visible active parent chain
  appear, including entries at the virtual root. A deleted folder
  represents its entire hidden subtree; independently deleted descendants
  become actionable when their ancestor is restored. This prevents
  overlapping destructive selections. Existing bounded hierarchy and
  owner lock are retained. The listing traverses active directories to a
  maximum depth of 64. `original_location` is the current parent path,
  not a historical snapshot of names before later ancestor renames.
- Restore returns entries to their existing parent; conflicts remain
  atomic and fail closed. Existing mixed bulk restore (100 selected roots)
  and typed PERMANENTLY_DELETE confirmation and purge limits remain
  unchanged. Logical deletion is not provider settlement or quota release.
  No automatic empty-trash operation or background destructive policy added.
- English/Persian UI, RTL, independent folder/file pagination, original
  parent path, existing selection/actions and read-only deletion receipts.
- Forward-only migration
  `2026_12_06_000004_global_trash_indexes` adds partial owner/descending-ID
  indexes for deleted files and directories. No schema or data changes
  were applied to the development database in this increment.

## Validation

- PID 313512: initial fixture compilation failed due to borrowed temporary
  JSON values. Fixed by retaining owned cursors/JSON values.
- PID 313819 exited 0: all 14 file_catalog tests and the new verified
  file/provider-simulator test passed. Tests cover 53 directories and 53
  files across separate parents, exclusive pagination, current original
  location, guest/other-owner isolation, scoped compatibility, invalid
  filters, hidden descendants, mixed restore and confirmed purge.
  The simulator publishes once; immutable storage remains shared after
  purging copies. No Telegram requests.
- PID 315359 exited 0: application TypeScript, all 40 frontend tests,
  production asset build, and the full local Chromium mock-API smoke
  passed. Browser checks global navigation, nested paths, more-files
  pagination, hidden descendant reappearance on restore, explicit purge
  confirmation and existing interactions including mobile RTL.
- Targeted frontend lint/format: zero warnings/errors; Rust formatting
  and Git diff check run separately.

Limits: authenticated browser-to-application E2E was subsequently accepted
locally (see FILE-MANAGER-E2E.md); live Telegram verification remains pending. Large-tree query planning/performance was
not benchmarked; cursors are not snapshot isolation across requests.
Existing recursive purge limits and operational provider settlement
remain unchanged. No new branch/worktree, commit or push.
