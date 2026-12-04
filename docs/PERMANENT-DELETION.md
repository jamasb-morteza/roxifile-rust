# Permanent catalog deletion and provider-deletion intents (ROXI-10A.12)

This increment permanently removes selected catalog rows, not their remote
content. It is intentionally not a complete provider-erasure implementation.

## HTTP contract

Stateful authenticated POST /files/purge, existing CSRF middleware, 16 KiB
body limit. Only explicitly trashed roots are eligible. Example:

```json
{
  "confirmation": "PERMANENTLY_DELETE",
  "items": [
    {"kind": "file", "id": "7"},
    {"kind": "directory", "id": "9"}
  ]
}
```

Canonical positive decimal IDs, 1–100 distinct typed roots, 256 total catalog
entries (including descendants) and a separate 256 historical upload placement
limit. A trashed directory contains the entire hidden subtree, including
individually active and trashed descendants. A hidden descendant cannot be
selected separately. Cyclic/overlapping/oversized subtrees, live roots and
unsettled upload placement are rejected; no partial success. Existing owner
policies and the owner row lock apply. A whole batch uses one transaction.
Completed or cancelled historical upload targets are detached from purged
folders; no transfer is restarted or republished. Other transfer states
(including failed/needs_review) conservatively block deletion. The directory
foreign key remains a final guard against concurrent materialization; a race
can roll back the request rather than delete newly materialized data. Dedicated
high-contention multi-connection testing is still needed.

The response contains deleted_files, deleted_directories,
objects_pending_provider_deletion, and provider_deletion_confirmed=false.
The counts describe the committed catalog change and newly created intents.
No claim of remote deletion or reclaimed physical quota is made.
GET /files/deletion-requests?after=ID lists up to 100 owner-scoped pending
objects using string IDs and byte sizes, with next_cursor. Both responses
are private, no-store. No Telegram message/account IDs, session material
or storage paths are exposed. A replay for already purged IDs returns 404.

## Reference fence and retention

Every remaining file reference counts, including copies hidden by a trashed
ancestor and files in Trash. A last-reference purge takes the storage object
row lock, deletes catalog rows and inserts one storage_object_deletion_requests
row in the same transaction. No existing unreferenced objects are swept or
automatically backfilled. The additive migration installs reciprocal
PostgreSQL triggers: file/cache reference creation cannot target an object
with a deletion request; a request cannot be created while file references
exist. Both acquire the immutable object row lock. Owner-composite foreign
keys remain in force. This fence does not defend against privileged SQL
that removes triggers or deletion-request rows.

New reads, cache preparations and cache-fill admission for a pending object
are denied. An already authorized stream may drain; in-flight read-only
cache work checks the pending flag at existing cooperative boundaries.
Ordinary LRU selection and new verified-spool retirement requests exclude
pending objects. Cleanup already requested before the purge may continue;
no new physical removal is scheduled by the purge itself. The storage object,
transfer, publication receipt and binding remain available for trusted
future reconciliation. No quota is released by recording a deletion request.

## Remaining provider deletion gate

The live Telegram deletion adapter, exact destination/receipt verification,
durable dispatch lease and intent, timeout/lost-ack reconciliation, independent
proof of absence, shared-reference revalidation, and post-verification local
cache/spool reclamation remain to be implemented. Never equate a missing
catalog row, generic GetMessages failure, or timeout with verified provider
deletion. Do not retry an uncertain destructive RPC automatically.
No automatic provider-deletion scheduler or live destructive command
is enabled. Browser confirmation and pending-request UI remain open.
ROXI-10A.12 and ROXI-04B.08 are not release-complete.

## Validation (2026-12-04)

12 catalog HTTP tests, 5 database tests and 10 targeted local simulator tests
passed (27 distinct tests). New tests: guest/foreign owner, explicit
confirmation, trash-only and duplicate checks, atomic subtree budget rejection,
unsettled upload protection, historical placement detachment, shared object
including a trashed reference, last-reference intent, trigger rejection,
existing reader drain, denial of new source/cache/retirement, owner-scoped
intent listing and no republish. Cache regression (7), retirement (1) and
folder/upload/copy/range download (1) also passed. All fixtures are isolated
and synthetic. No real Telegram deletion or physical deletion of ordinary
user data was performed. No full post-upgrade regression or browser run.

## Verified provider settlement update — 2026-12-04

The earlier provider-settlement limitation is superseded by a local-tested
explicit single-object worker. Only the operator-confirmed terminal command
`telegram:settle-deletion USER_ID SESSION_ID API_ID OBJECT_ID` may dispatch
the live deletion adapter. The optional `--reconcile` mode is read-only.
An exclusively restored personal runtime with the exact account/session/DC
and immutable binding is mandatory. The request must originate from a
last-reference purge; no sweep of unrelated Telegram messages occurs.

The additive migration adds pending/needs_review/verified/reclaimed states,
a 180-second token-fenced lease, a durable dispatch intent with the frozen
canonical message locator, acknowledgement/verification/reclamation times.
The stable spool lock drains active readers and cache batches before dispatch;
no PostgreSQL transaction spans network I/O. Before deletion, inspect the
exact Saved Messages document and match its recorded account, message ID,
document ID, DC, verified size, deterministic filename and publication caption.
Revalidate binding, authorized session and absence of references, then commit
the intent before a single DeleteMessages RPC with one message ID. Each RPC
has a 30-second timeout. A transport ACK alone is not sufficient. Only a
subsequent GetMessages response containing an exact matching MessageEmpty
from the restored account (no contradictory peer) qualifies as absence.
Any error, mismatched response or still-present message retains needs_review.
No application-level destructive retry, even after an expired lease or lost
ACK. Reconciliation checks the frozen locator and never sends DeleteMessages.
An absent message is evidence of message absence, not guaranteed provider-side
physical erasure or attribution to the dispatch. A previously absent message
without a dispatch intent is not automatically settled.

After absence, the same database transaction persists verified and requests
existing fsync/lock/lease-based spool/cache cleanup. Existing cache retry
deadlines are retained. The bounded minute scheduler marks reclaimed only
after durable spool-cleaned evidence and no remaining cache reservation.
Metadata and the tombstone are retained for audit and to prevent new references.
GET /files/deletion-requests exposes the new states, including completed
receipts; no raw provider locators or session details are returned.

Validation: 54 library, 5 database, 12 catalog HTTP and 6 targeted local TCP
simulator tests passed (77 distinct tests). New tests prove exact MessageEmpty
classification, one dispatch with lost ACK and read-only reconciliation,
expired lease recovery, ACK without absence, failed absence RPC, changed
document caption/wrong binding rejection, active reader exclusion, retained
spool and verified cache reclamation. No real Telegram deletion was performed.
The worker is an explicit CLI operation, not an automatically scheduled
destructive dispatcher. Live exact-message deletion and confirmation,
provider-side erasure/quota semantics, process-kill and multi-host concurrency,
account-wide deletion-specific FloodWait pacing, browser UI and full
post-upgrade regression remain open. No exactly-once transport guarantee.
