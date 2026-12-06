# Protected uploads — ROXI-06D.01–.08

Status: experimental registration, header, size and whole-ciphertext SHA-256 verified local staging.
Both flags are disabled by default. Set ROXIFILE_TUS_PROTECTED_REGISTRATION=true
and ROXIFILE_TUS_PROTECTED_HEADER_INGRESS=true only in an isolated test
environment. Neither permits protected forwarding, publication or sharing.

## Wire registration

Authenticated, CSRF-protected POST /tus/register with Tus-Resumable: 1.0.0
and application/json; maximum body 128 KiB. Preserve the legacy
ROXIF001 JSON field names, but use the existing Rust /tus namespace:

- length: complete ciphertext byte length (JSON integer).
- connection_id: current owner-scoped authorized personal session ID.
- directory_id: optional visible owned directory ID (integer or null).
- filename: nonempty safe UTF-8 name, at most 255 bytes; opaque ASCII
  identifier [A-Za-z0-9_-], 1–128 bytes when protected_metadata exists.
- encryption_header: canonical standard base64 of exactly 64 bytes.
- expected_sha256: 64 lowercase hex characters, expected complete ciphertext SHA-256.
- protected_metadata: required for contents_and_metadata, forbidden for contents; opaque version 1 envelope with canonical
  base64 salt (32 bytes), IV (12 bytes), ciphertext (16 bytes minimum,
  bounded encoded length). Reject extra fields and non-object input.
- plaintext_mime: optional syntactically valid MIME for contents-only
  descriptor; forbidden with protected_metadata.

No query parameters, duplicate or unknown JSON fields, encoded body,
contradictory upload headers or positional arrays. No encryption keys,
vault password, plaintext source or decryption accepted by this endpoint.
Legacy URL aliases and full client interoperability are not yet provided.

ROXIF001 public header byte layout matches the existing PHP contract:
magic 0–7, opaque salt/nonce-related bytes 8–39, big-endian plaintext
length 40–47, connection ID 48–55, 1 MiB chunk size 56–59, zero reserved
60–63. Expected ciphertext length is 64 + plaintext length +
16 * max(1, ceil(plaintext length / 1048576)); an empty plaintext
requires 80 ciphertext bytes. Structural checks are not authenticated
encryption verification. The server never decrypts these bytes.

## Durable registration and fail-closed barrier

Migration 2026_12_05_090012_register_protected_ciphertext adds binary
protected_header, expected_ciphertext_sha256, protected_filename,
protected_metadata JSONB and optional protected_plaintext_mime to
upload_transfers. The ordinary tus_metadata is empty. The transaction
reserves the full declared ciphertext length, checks destination ownership,
binds the existing immutable session/account/DC and records the descriptor.
No source file is written. Return 201, relative /tus/{id} Location, offset
0 and expiry; ordinary owner-scoped HEAD returns length and offset without
the descriptor. Generic transfer status does not echo it.

Migration 090013 originally permitted incomplete protected header ingress.
090014 added the exact-size receipt; 090015 adds the full checksum receipt.
090016 adds the committed-prefix SHA-256 receipt and legacy marker.
090017 adds immutable protected admission policy and opaque envelope guards.
Nonlegacy completed local protected staging requires both size and checksum
receipts and an actual binary digest equal to the registered digest.
Existing size-only complete rows are marked protected_size_only_legacy and
remain cancellable/expirable, not certified. Registration flag alone still
rejects protected PATCH with 409. With both flags enabled, a separate protected
ingress lease admits local data, limited by the existing 16 MiB backlog.
The ordinary ingress lease excludes protected rows. Confirmed bytes remain
zero; no provider handle, publication intent or forwarding lease is permitted.
Cleanup-only leases remain possible after cancellation.

## Header validation

PATCH compares the incoming intersection with bytes 0–63 of the registered
ROXIF001 header before opening or modifying the source data file. This
supports arbitrary header splits and a PATCH containing the end of the header
and following opaque payload. Mismatch returns 460 with unchanged committed
Upload-Offset. The guarded append also reopens the existing private data file,
checks that it contains at least the committed length, and compares all
committed header bytes before reconciling its tail or writing additional
bytes. This check is required even if the new PATCH starts after the header.
Missing or corrupted committed bytes return a storage error without advancing
the offset. Protected HEAD and empty PATCH revalidate the committed header
under the stable spool lock and exact row snapshot; HEAD never truncates a
synced but uncommitted tail. Stale offsets cannot overwrite committed bytes.

Valid subsequent append reconciles an uncommitted tail against PostgreSQL.

## Exact ciphertext size

The same checked public geometry function is used at registration, guarded
append and reopen. Validate the stored header against the immutable bound
session and registered total. On final PATCH, reconcile the uncommitted tail,
write and fsync the file/directory, then check exact physical length and header.
A request extending beyond the expected total is rejected before data write.

## Whole-file ciphertext checksum

At final PATCH, under the same private spool lock, ingress fence and database
transaction, stream the exact physical file into SHA-256 using a fixed 64 KiB
buffer in blocking I/O. This covers the complete header, payload and tags,
not a concatenation of part digests. Compare with the registered expected
digest and check length/EOF. The final offset, newly completed part digests,
actual verified binary digest, size receipt and checksum receipt commit
atomically. On a definitive digest mismatch return 460, truncate and sync
only the uncommitted tail to the previous offset; never overwrite committed
bytes. If the committed prefix differs, cancel and register again.

Successful full local PATCH and completed HEAD/empty PATCH return
Roxifile-Protected-Integrity: sha256-verified. Completed HEAD/empty PATCH
require matching receipt and rehash the actual complete file without
truncating it or refreshing the receipt. Same-length corruption fails closed.
Legacy size-only staging returns 409 and must be cancelled/re-registered;
migration does not silently backfill hash evidence. Completed staging remains
queued and expirable at Upload-Expires. Existing 16 MiB experimental cap stays
in force; larger registrations cannot finish staging yet. No provider dispatch,
even with full local ingress. Ordinary TUS behavior is unchanged.

## Per-request checksums

Every protected PATCH, including an empty request body, requires
Upload-Checksum: sha256 <canonical standard base64 of the SHA-256 digest
of the exact request body>. This follows the legacy client's SHA-256 policy.
SHA-1 is not accepted for protected ingress. Missing, unsupported or
malformed checksum returns 400; a valid-format mismatch returns 460.
The existing duplicate critical header guard also rejects ambiguity.
After owner lookup, resource/flag and offset gates, verify the request
before acquiring an ingress lease or opening the spool. Checksum errors
return the observed Upload-Offset and leave committed bytes, digest ledger,
and ingress fence untouched. Whole-file verification remains a separate
final gate. Ordinary TUS still accepts optional SHA-1 or SHA-256, with
resource/offset checks now preceding checksum verification. HEAD does
not require a body checksum. Existing default-off flags and dispatch
barriers remain unchanged.

## Resume with identical ciphertext

The protected resume contract adds two application headers (not TUS extensions):

- Roxifile-Ciphertext-SHA256: lowercase 64-hex SHA-256 of the entire
  original ciphertext, as registered.
- Roxifile-Committed-SHA256: lowercase 64-hex SHA-256 of source bytes
  [0, Upload-Offset), using the SHA-256 of empty bytes at offset zero.

Both are required on every protected PATCH, including empty requests.
Identity mismatch returns 409 and malformed/missing identity returns 400,
with the observed offset. Validate after owner/resource/offset/flag gates
and before lease or spool access. Ordinary TUS rejects these headers.
Protected HEAD may supply the full source identity (not a prefix claim)
and returns the verified committed-prefix SHA-256 only on a match.
HEAD without identity still verifies storage but does not echo the prefix.
All critical duplicate headers are rejected.

Migration 090016 records the SHA-256 of all committed ciphertext bytes at
each nonzero offset. Under the stable spool lock, exact lease fence and
locked transfer row, hash actual committed prefix before tail reconciliation
or append. Reject corruption anywhere within the prefix, not merely the
64-byte header or complete provider parts. After fsync hash the exact new
prefix using a bounded 64 KiB buffer and atomically commit the offset,
prefix digest and part digests. Complete ingress still requires the separate
expected whole-file digest and receipts. HEAD/empty PATCH verify the
committed prefix without discarding any uncommitted tail. A valid append
can reconcile that tail; no rewriting committed bytes. Historical partial
rows lacking evidence and legacy size-only complete rows cannot resume;
cancel and re-register. Already verified full rows inherit the existing
whole-file receipt; no new evidence is guessed from disk contents.

The standalone TypeScript helper resumeProtectedUpload in
resources/js/lib/protected-tus-resume.ts accepts the original ciphertext
Blob and its receipt (path, length, sha256). It hashes the complete Blob
before contacting the server, validates each returned HEAD prefix against
the selected source, includes both identity headers and per-request checksum
on PATCH, reconciles lost responses through HEAD, rejects backwards offset
and requires the full verification response at completion. It does not
encrypt, decrypt, store keys or integrate with the current Transfer Manager.
Caller must provide the original ciphertext, not re-encrypt the plaintext.
A client declaration is not a proof of membership of arbitrary future bytes
in the declared digest; the server's whole-file verification remains
mandatory and no dispatch is allowed. Repeated prefix scans use bounded
memory but can grow quadratically with length; keep the existing 16 MiB
experimental cap until larger-file integrity policy and performance QA.

## Opaque protected metadata

The legacy metadata envelope is preserved exactly: version 1, canonical
base64 salt (32 bytes), IV (12 bytes), ciphertext (16–75000 bytes; encoded
length at most 100000). The legacy HKDF/AES-GCM context includes the opaque
file identity, so the server must retain that identity, not replace it.
No key, password, plaintext metadata object or extra envelope key is
accepted. The envelope's format is not authentication of its contents.

Migration 090017 stores a trusted immutable protected_upload_mode on a
personal session at creation: contents (ordinary filename/MIME, no envelope)
or contents_and_metadata (opaque ASCII identity 1–128 chars, envelope
required, plaintext MIME forbidden). NULL retains ordinary sessions.
The operator-facing telegram:session-create command (grammers-client
feature) accepts --protected-mode contents or contents_and_metadata.
Existing sessions are not converted, and bots cannot opt in. This is only
the experimental upload admission boundary, not the full Phase 14 vault,
key-domain, account migration or encryption-mode lifecycle.

Binding locks the same transfer/session rows and enforces the requested
registration kind against server policy. Ordinary TUS cannot bind to a
protected connection; protected registration cannot bind to an ordinary
one. Omitted or unexpected envelope mismatches are rejected and reservation
rolls back. Existing protected resources without trusted session policy
cannot HEAD/resume or obtain a protected ingress lease. Cancel/expiry
still works. Never silently infer policy from a request or legacy row.
SQL guards enforce the exact envelope shape and immutable descriptor
identity, metadata and MIME after registration. HEAD/PATCH reject attempts
to pass metadata/destination headers or query parameters.

The explicit authenticated GET /tus/{id}/protected-metadata returns only
filename (opaque identity), connection_id (decimal string), and the unchanged
protected_metadata envelope. It requires the registration flag, owner,
active nonexpired/nonterminated queued resource and currently authorized
matching personal session/account/DC/mode. It is private, no-store; other
users, unavailable sessions and contents-only resources cannot read it.
Generic transfer status emits only protected/metadata_protected booleans
and a synthetic display name for protected staging; no opaque identity,
envelope, plaintext name/MIME, registered digest or source fingerprint.
The normal upload connection selector excludes protected sessions.
Ordinary HEAD does not return the descriptor. No protected files are
published or indexed. Opaque metadata remains retained in the transfer
descriptor after cancel/expiry/retirement; the dedicated read becomes
unavailable. No secure-erasure or metadata retention lifecycle claim.

## Secure spool storage

Use a dedicated local persistent directory owned by the application service
UID, with exact mode 0700. Resolve the configured relative path against
the process working directory, then open every directory component by file
descriptor with no-follow and directory-only flags. No symlink components
or parent traversal. Ancestors must be owned by root or the service UID
and not writable by group/other; a root-owned sticky ancestor such as /tmp
is allowed. Do not automatically chmod existing directories or relocate
files. Operators must explicitly configure a compliant root. Persisted
database root identity still binds the reservation to the correct device
and inode. Revalidate the configured root against the retained descriptor
before reservation/transfer guard and at protected verification boundaries.

Data and lock names are generated from the reserved UUID, not user names.
Require a private regular single-link file with exact mode 0600 and service
ownership. No-follow stat precedes open; reject symlink, hardlink, FIFO,
directory or other special file. New files use exclusive creation, and a
concurrent creator triggers a fresh existing-file validation. Verify actual
descriptor versus directory entry dev/inode, including protected data/lock
after append fsync and HEAD hashing. Retain the existing database owner,
lease/fence, SHA-256 and root identity checks; no new plaintext spool.

Retirement under durable intent, exact lease/row and stable lock checks
private data, keeps descriptor through unlink, requires link count zero
and absent directory entry, fsyncs directory, and rechecks root/lock before
the cleanup receipt and reservation release. Unsafe entries defer cleanup,
retain quota and must be investigated by an operator. Confirmed absence
can reconcile an interrupted cleanup. Stable lock inode remains. Unknown
files are audit-only. Do not use recursive removal or shred claims.

This boundary assumes trusted root, service UID and local filesystem
semantics. It does not sandbox a malicious process with the same UID,
persist an immutable data/lock inode identity across every operation,
or protect from privileged rename races, prior disclosure, backups,
SSD wear-leveling or physical forensic recovery. Use encrypted storage
and deployment isolation as appropriate. Protected provider forwarding
is still blocked and the default-off flags and 16 MiB cap are unchanged.

## Boundaries and evidence

Whole-file SHA-256 proves identity against the client declaration at the
observed guarded verification boundary, not authenticated encryption,
confidentiality or key ownership. The trusted immutable staging admission
mode is not a full connection key-domain or vault policy. Envelope validation
cannot prove that submitted bytes were actually encrypted or that the
client generated an opaque random identity. No integrated browser UI,
authorized client metadata decryption, encrypted catalog/search/share or
live Telegram is claimed. Standalone client resume and guarded incomplete
prefix verification are implemented. Complete reopen checks full digest again.
Existing UI has no protected transfer workflow. Never enable these flags
in production at this stage. No descriptor mutation endpoint exists;
privileged direct SQL is not an immutable-data security boundary.

Tests: four new protected_registration_* cases in tests/tus_http.rs
cover default-disabled, exact persisted declaration, owner/foreign
destination checks, malformed and extra fields, no plaintext key fields,
quota rollback, zero-length plaintext geometry, ingress/worker/dispatch
barriers, cancellation and retirement. Process 1101600: 189 distinct
selected backend tests passed, zero failed, three ignored. Process
1108250: final stricter JSON object validation and 14 TUS tests rerun
successfully; Clippy, Cargo Check, Rustfmt and Git Diff Check passed.
No production migration applied. See ROXI-06D.02–.08 for remaining
protected ingress and storage requirements.


### .02 evidence

Two new isolated PostgreSQL/HTTP cases cover split/overlapping header
mismatch and unchanged physical bytes/offset, read-only HEAD with an
uncommitted tail, valid tail reconciliation, duplicate offsets, committed
partial and complete header corruption, missing committed bytes, final
PATCH rejection, worker/scheduler exclusion and cancellation cleanup.
Process 1144803: six protected cases passed. Process 1146690: 193 distinct
selected backend cases passed (16 TUS, 14 durable, 16 spool, 31 provider,
one transfer status, 19 simulator and 96 feature library), zero failed,
three ignored opt-in/subprocess cases; strict Clippy, Cargo Check, Rustfmt
and Git Diff Check passed. New migration tested only in test databases.
Synthetic structural header fixtures, not a real authenticated-encryption
round trip. Independent-connection protected contention and deployment
remain untested. No production enablement, no full-file completion.


### .03 evidence

Two new PostgreSQL/HTTP cases and one geometry unit test passed. Boundary
plaintext sizes 0, 1, 1048575, 1048576, 1048577 yield ciphertext lengths
80, 81, 1048655, 1048656, 1048673 bytes. Tests cover incorrect declared
length, too-long PATCH, missing final byte, recovery of uncommitted tail,
atomic size receipt, exact full staging, repeated HEAD/empty PATCH,
one-byte disk length drift in either direction, inconsistent stored geometry,
expiry and cleanup, and continued exclusion of all provider dispatch.
Process 1157085: nine focused tests passed. Process 1159126: 196 distinct
selected backend tests passed (18 TUS, 14 durable, 16 spool, 31 provider,
one transfer status, 19 simulator, 97 library), zero failed, three ignored.
Strict Clippy, Cargo Check, Rustfmt and Git Diff Check passed. New migration
tested only in isolated test DB. Test payloads are synthetic opaque bytes,
not proof of AES-GCM authentication. A size-only receipt is deliberately
not a SHA-256 verification; full local staging can contain mismatched
payload, but cannot be forwarded. No real concurrent protected HTTP/DB
connections or Telegram deployment tested. Remaining .04–.08 gates and
trusted encryption policy must be completed before release.


### .04 evidence

Two new isolated PostgreSQL/HTTP tests cover same-length wrong final bytes,
corrupted earlier committed bytes, exact tail rollback, unchanged offset and
part ledger/no receipt after mismatch, valid final retry after test-only
fixture repair, actual digest receipt, same-length post-commit corruption on
HEAD/empty PATCH, atomic receipt constraints, and legacy size-only refusal
and cleanup. Three older full-completion fixtures now register the exact digest.
Process 1177803: ten focused protected cases passed. Process 1179677:
198 distinct selected backend tests passed (20 TUS, 14 durable, 16 spool,
31 provider, one transfer status, 19 simulator, 97 library), zero failed,
three ignored. Strict Clippy, Cargo Check, Rustfmt and Git Diff Check passed.
090015 tested in isolated fresh test databases; historical shape simulated,
not an actual populated database upgrade rehearsal. No dev migration applied.
Synthetic ciphertext bytes, no authenticated AES-GCM round trip. Complete
HEAD rehash load, independent-connection contention, preexisting part-ledger
consistency and full resume identity, large-file policy and live deployment
remain QA gates. No protected provider dispatch.

### .05 evidence

One new isolated PostgreSQL/HTTP case tests missing, SHA-1, malformed,
combined and mismatching checksum, owner isolation, zero file/lease change,
preserved committed prefix and digest ledger, empty PATCH policy, and
successful final checksum receipt. Six older protected PATCH fixtures
supply valid per-request SHA-256 so the independent header/size/whole-file
tests retain their meaning. Process 1192925: 21 TUS passing, one ignored.
Process 1195005: 97 library and four selected simulator cases passing,
two ignored. Total 122 distinct selected cases, zero failed, three ignored;
strict Clippy, Cargo Check, Rustfmt and Git Diff Check passed. No new
migration/dependency; no frontend change or live provider test. Previous
198-case regression not fully rerun. Raw duplicate HTTP header lines
not newly exercised; combined-value case tested and existing guard retained.
Identical-ciphertext resume, real client integration and independent
connection/deployment gates remain pending. A client-supplied checksum
does not authenticate AES-GCM ciphertext or establish key ownership.

### .06 evidence

Two new isolated PostgreSQL/HTTP cases cover missing/mismatched identity
headers, same-header and length different source, wrong prefix, owner
isolation, unchanged lease on identity rejection, nonheader corruption
of a partial committed part, tail recovery, atomic receipt and legacy
partial refusal/cleanup. Five new Node client cases verify complete source
before network, prefix mismatch before PATCH, response loss and HEAD
reconciliation, missing final verification, and backwards offset.
Actual independent private HTTP restart test:

```bash
./scripts/qa-crash-local.sh --protected-resume
```

```text
PROTECTED_RESUME_RESULT server_signal=9 recovered_offset=77 wrong_identity_rejected=true wrong_prefix_rejected=true completed_offset=1104 sha256_verified=true
```

Process 1213603 exit 0; private Unix-socket PostgreSQL, actual HTTP server,
SIGKILL during an incomplete subsequent request, new process and session.
Process 1209945: 23 TUS, 97 feature library, four simulator passed.
Process 1217894: 14 durable, 16 spool, 31 provider, one transfer status.
Process 1208529: 33 frontend tests and TypeScript check passed. Total 187
Rust including one separate restart +33 JS =220 distinct passing, zero
failed, three opt-in/subprocess fixtures ignored in ordinary selected runs.
Strict Clippy, Cargo Check, Rustfmt, touched TS fmt/lint, Git Diff Check
and bash syntax passed. Fresh private/test migrations passed; legacy shape
simulated, no populated upgrade rehearsal or development migration.
Synthetic opaque payloads only, no authenticated AES-GCM round trip or live
Telegram. Actual independent protected restart is not simultaneous write
contention, physical power loss or real integrated browser resume QA.

### .07 evidence

Three new isolated PostgreSQL/HTTP cases cover immutable admission mode,
plain/opaque downgrade and rollback, ordinary/bot compatibility, exact
opaque envelope roundtrip with owner-only private no-store response,
generic status/HEAD redaction, metadata injection and SQL mutation refusal,
authorized-session and cancellation gates, synthetic historical unconfigured
row refusal and cleanup. Existing protected fixtures now create sessions
with explicit trusted modes. Process 1239900: three focused cases passed.
Process 1241266 exit 0: 26 TUS, 14 durable, 16 spool, 31 provider,
one transfer status, six telegram_sessions, 97 feature library, four
simulator and one private HTTP restart = 196 distinct selected backend/crash
cases passed, zero failed, three ignored in ordinary selected runs.
Actual protected restart still passes with recovered offset 77, final
1104, rejected wrong source/prefix, verified SHA-256. Strict Clippy, Cargo
Check, Rustfmt and Git Diff Check passed. Fresh test/private migration
090017 passed, no populated upgrade rehearsal or development migration.
No frontend/dependency changes, no rerun of .06 frontend tests, no live
Telegram. Synthetic opaque fixtures verify transport, not authenticated
encryption or client key/AAD ownership. Full mode management, existing
account migration, protected metadata UI/search/decryption, retention,
secure spool release, contention and large-file QA remain open.

### .08 evidence

Three new isolated tests cover unsafe ancestors and root replacement,
unsafe data/lock entries, untouched external sentinel and committed
offset, valid private file, deferred cancellation cleanup with retained
quota, restored private source, synced unlink and preserved lock inode.
Process 1254983: all three passed. Process 1260106 exit 0: 28 TUS,
14 durable, 17 spool, 31 provider, one transfer status, six sessions,
97 library, 15 selected simulator and one actual private HTTP restart:
210 distinct selected backend/crash cases passing, zero failed, three
ignored in ordinary selected runs. Restart recovered offset 77, finished
1104, rejected wrong identity/prefix and verified SHA-256. Strict Clippy,
Cargo Check, Rustfmt and Git Diff Check passed. No schema/dependency/
frontend change, no development migration or production/live traffic.
Initial edit formatting failure repaired against verified baseline
a95f3f8 (already pushed through .07). No remaining code formatting error.
All eight local candidates implemented; release still blocked by remaining
deployment, authenticated encryption, UI, cap/performance and provider gates.

## 2026-12-06 — ROXI-10D.05 ordinary catalog boundary

Protected registration and verified local ciphertext staging remain
experimental and default-off. Neither creates an ordinary Storage Object
or File. Added migration 2026_12_06_000005_fence_protected_catalog:
the transfer's stored generated eligibility marker is true exactly when
protected_header IS NULL; the ordinary storage object's generated marker
is always true. A composite foreign key (id, user_id, marker) references
the unique transfer tuple and restricts updates/deletes. Thus a registered
protected transfer cannot be inserted into storage_objects even through
an incorrect internal SQL path, and a referenced ordinary transfer cannot
later become a protected registration. This is a real PostgreSQL FK, not
an application check or cross-table CHECK. Existing owner FKs remain.
The normal verification completion UPDATE also explicitly requires
protected_header IS NULL, preserving the existing staging/dispatch guards.

All logical catalog operations reference existing ordinary Storage
Objects/Files. Search, listing, versions, copy, move, trash, restore,
properties, metadata, preview, download and purge cannot turn a protected
TUS resource into a catalog file. Transfer IDs and logical file IDs are
different namespaces; the negative tests use an empty catalog so that
there is no independently valid ordinary file with the same numeric ID.
The dedicated opaque metadata read and authenticated staging cancellation
remain separate; cancellation is not a permanent catalog deletion.

Actual tests: PID 440980 passed the new boundary test; PID 441962 exit 0,
31 TUS tests (including both new tests), 14 catalog tests, one metadata/
copy/visibility simulator regression, private real HTTP protected restart
test (SIGKILL, offset 77, wrong identity/prefix rejected, exact final
1104-byte checksum-verified staging) and ordinary authenticated browser
File Manager E2E (13.37 s). 48 distinct passing top-level tests, zero
failures, one unrelated opt-in Redis test ignored. Rust fmt and diff
checks passed. Both supported protected admission modes tested, direct
invalid storage INSERT before and after complete staging rejected by
the named FK, reverse parent registration UPDATE rejected by the same FK,
catalog reads and mutations rejected, search/list/trash/favorites empty,
no deletion receipts, staged bytes unchanged, dedicated cancellation/
cleanup succeeds. Ordinary verified publication and file lifecycle
continue to work.

Scope: this is an admission restriction, not cryptographic classification
of arbitrary uploaded bytes or full encrypted-file operations. Ordinary
uploads can contain opaque binary data. No protected catalog projection,
key-domain sharing/move/copy, authorized decryption, protected versions
or encrypted sharing is introduced. Phase 14 and sharing dependencies
remain open; ROXI-10D.05 remains partially complete, not release accepted.
Generated stored columns and additional unique index/FK may rewrite/lock
tables during migration; production-size planning and independent
concurrent-connection FK race tests remain open. No production migration,
live Telegram use, dependency, commit, push, branch or worktree.
