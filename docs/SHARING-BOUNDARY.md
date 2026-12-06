# ROXI-10D.06 — Owner-only sharing boundary

2026-12-06. Local owner-only boundary PASS. Full sharing restrictions
remain dependent on Phase 15 (and Phase 14 for encrypted grants).
This is not a sharing implementation or production release certification.

## Read-only legacy comparison

PHP reference: routes/files.php, routes/shared-copies.php,
app/Domains/Files/Actions/AccessFileShare.php, AccessWorkspace.php,
SaveSharedFile.php. Link access checks token, authorization, scope and
permission; workspace access uses scoped roles, folder ACLs and
mutation-boundary checks. Saving shared files is a separate operation
that locks actor/source owner in stable order, rechecks source access,
reserves a destination and uses a server-created operation grant.
Do not replace these with a generic owner override. No source PHP
files or legacy database modified.

## Current Rust boundary

No public/private share links, workspace grants, delegated upload,
recipient save or encrypted grants exist yet. File and Directory
lookups are scoped to the authenticated owner before native policies;
destination and ancestor checks use that same owner. Bulk operations
prevalidate roots in the owner transaction. Storage object, directory
placement and version references retain composite ownership constraints.
Receipt replay is scoped to the owner and request ID. Verified storage
cutover checks independently authorized same-owner source/destination
and evidence; matching SHA-256 is integrity evidence, never authority.
Provider binding and TUS placement cannot use foreign owner resources.
Owner-only endpoints do not treat share-looking parameters as grants.

New test sharing_boundary_never_combines_foreign_sources_or_destinations
in tests/telegram_simulator.rs creates two actual isolated test users,
two personal simulator connections, independent verified storage objects
with equal bytes/hash and one folder each. The app-configured private
spool is used by both workers and HTTP handlers. Assertions cover:

- Foreign properties, history, GET/HEAD download, preview/text, cache
  prepare/status/control, directory listing and breadcrumbs denied.
- A guessed share token, legacy save routes and foreign TUS placement/
  connection selection cannot grant access; no transfer is created.
- Matching content does not appear as a cross-owner duplicate.
- Mixed owner/foreign bulk copy, move, trash, restore, purge and metadata
  fail without partial changes. Own source into foreign destination and
  foreign source into own destination fail.
- Foreign version source, same UUID copy receipt replay by another
  owner, and cross-owner storage cutover fail.
- Direct cross-owner file alias INSERT, placement UPDATE and version
  INSERT fail in PostgreSQL (no privileged constraint bypass tested).
- Explicit own trash/restore succeeds. Same-owner alias succeeds;
  original objects, file placement/version/metadata, receipts and
  per-owner physical reservation totals remain consistent. No provider
  deletes; one publication per independent object; own download works.

PID 473779 initial test failed its last positive HTTP download check:
fixture used a different private spool from application configuration,
so expected data was unavailable (503). Corrected fixture to use the
configured spool for both users; also added share-looking parameter,
legacy save route and TUS destination checks. PID 475467 passed.
PID 476245 exit 0: 14 catalog tests, seven selected simulator tests
(including the new boundary), one independent-connection catalog
contention test and one private search discovery test = 23 distinct
passing top-level tests, zero final failures. Rustfmt and git diff
passed. New test passed twice (24 passing executions including initial
successful rerun). No production algorithm/schema change was necessary.

## Required Phase 15 integration

Retain owner-only operations. Add explicit actor/owner/resource/action
grant context only through a dedicated sharing authorization path.
Revalidate grant scope, verified recipient, expiry, revocation and
usage limits under transaction; distinguish view/preview/download/
upload/edit/admin, and never permit implicit cross-owner references.
Check inherited and overlapping ACLs before subtree mutations and
cross-boundary movement. Independent save must authorize both source
and destination, reserve quota and verify the newly owned object;
revalidate grants at worker read/admission and define revocation races.
Do not turn protected metadata or ciphertext into ordinary files.
Pending: actual grant lifecycle, workspace permissions/ACL changes,
atomic use limits, recipient copy, encrypted sharing, revocation of
ongoing read/copy and independent security audit. Until these exist,
ROXI-10D.06 remains partial. No commit/push/branch/worktree or
development database migration.
