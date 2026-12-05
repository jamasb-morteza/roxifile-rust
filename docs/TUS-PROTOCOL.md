# Native TUS 1.0 protocol

Status: native HTTP handlers integrated with durable forwarding, local TCP Telegram simulator and verified-file read model. An authenticated Laravel HTTP request harness exercises the complete path; a real browser upload and production worker deployment remain unverified.

## Routes

All resource routes are in Laravel's stateful `web` middleware group. They require an authenticated `User` session and retain Laravel's CSRF protection. Same-origin browser requests work with the framework's `Sec-Fetch-Site` check; clients using cookies from JavaScript must follow the application's XSRF token contract. Cross-origin CORS access is not enabled for `/tus` by default.

| Method | Path | Purpose |
| --- | --- | --- |
| OPTIONS | `/tus` | Advertise protocol capabilities |
| OPTIONS | `/tus/{id}` | Advertise protocol capabilities |
| POST | `/tus` | Create an upload resource |
| HEAD | `/tus/{id}` | Read committed upload offset and length |
| PATCH | `/tus/{id}` | Append one bounded body at the exact current offset |
| DELETE | `/tus/{id}` | Logically terminate and fence the upload |

`{id}` is a PostgreSQL-generated opaque UUID. Every lookup is scoped to the authenticated owner; another user's identifier returns 404.

## TUS version and extensions

Non-OPTIONS requests must include `Tus-Resumable: 1.0.0`. Responses include `Tus-Resumable: 1.0.0`; unsupported or missing versions receive 412 with `Tus-Version: 1.0.0`.

OPTIONS currently advertises:

- `creation`
- `expiration`
- `termination`
- `checksum` with `sha1,sha256`

Creation requires a canonical nonnegative decimal `Upload-Length`. Deferred length and creation-with-upload are deliberately unsupported. The POST body must be empty. `Upload-Metadata` is optional, validated as comma-separated token/base64 pairs, size-bounded, and stored with the resource.

PATCH requires `Content-Type: application/offset+octet-stream`, a canonical decimal `Upload-Offset`, and a body of at most 1 MiB (an empty PATCH at the current offset is a no-op). The supplied offset must exactly equal the PostgreSQL committed ingress offset. A stale or concurrent offset returns 409 and the current `Upload-Offset`. If `Upload-Checksum` is supplied, `sha1 <base64>` or `sha256 <base64>` is verified before writing. Unsupported or malformed headers return 400; digest mismatches return 460 with no cursor advancement. SHA-1 is supported for protocol compatibility only; complete destination verification remains SHA-256.

Creation, HEAD and PATCH responses include `Upload-Expires` as an RFC 7231 HTTP-date while ingress is incomplete. The default lifetime is 86,400 seconds. Expired incomplete resources return 410. HEAD is read-only. Fully committed ingress remains eligible for forwarding and publication after the browser deadline. The scheduled expiry callback atomically fences up to 64 incomplete expired resources per run, requesting cancellation without unlinking or asserting remote drain. It is registered every minute; the deployment must run the scheduler.

DELETE returns 204 after logical termination. It increments the ingress fence and, for active transfer states, the worker fence. A forwarding batch whose claims committed before cancellation can finish and record exact ACKs. The next batch and publication cannot start. Cleanup waits for all claims to be resolved and the stable file lock to become available. DELETE returns 409 during publication or reconciliation.

## Durability and concurrency contract

The TUS URL maps to a `upload_transfers` row with a `tus_id`, expiry and metadata. The forward migration `2026_12_03_220000_add_tus_upload_sessions.rs` adds the independent ingress owner, expiry and monotonic ingress fence.

The browser PATCH path uses `IngressLease`; Telegram work continues to use the existing `UploadLease`. These leases never replace one another. The persistent spool's stable per-transfer `flock` serializes physical append and part-read operations, while PostgreSQL row locks serialize durable cursor updates. The worker may read a part as soon as its complete byte range is committed; it does not need to own the browser's ingress lease.

For each PATCH:

1. Authenticate and resolve the TUS UUID within the owner scope.
2. Validate protocol version, content type, offset, body bound and optional checksum.
3. Acquire a short-lived independent ingress fence.
4. Verify the lease and expected offset in a PostgreSQL transaction.
5. Append at most 1 MiB using the private spool file and stable file lock.
6. `fsync` the file and spool directory before committing the new PostgreSQL ingress offset.
7. Release only the matching ingress owner/fence and return 204 with the committed offset.

A failed or ambiguous database commit leaves the old offset authoritative. A later append truncates an uncommitted tail to that offset; missing committed bytes fail closed. The HTTP handler never advances a managed spool offset through the generic checkpoint method.

New TUS reservations are marked `verified`. After the appended spool bytes are
fsynced, each complete fixed provider-part range newly covered by the committed
ingress offset is hashed from the spool in bounded memory. Its byte range and
SHA-256 digest are inserted in the same PostgreSQL transaction as the new
offset. PATCH boundaries do not define digest boundaries, and the last short
provider part is recorded once ingress reaches the declared file length. If
the digest checkpoint or offset transaction fails, the prior offset remains
authoritative; retry reconciliation truncates the uncommitted tail before
writing again. Before a verified TUS part is claimed for forwarding, the worker
checks its range and digest and pauses a corrupted source before provider I/O.

The migration defaults existing rows to `legacy`. Their historical spool
bytes have no corresponding trusted digest ledger, so they retain the existing
resume path and do not gain retroactive corruption detection. The integrity
guarantee applies only to new TUS reservations created after this migration.

## Configuration

| Variable | Default | Meaning |
| --- | ---: | --- |
| `ROXIFILE_TUS_MAX_FILE_BYTES` | 2,097,152,000 | Conservative maximum file size for the initial 512 KiB / 4,000-part profile |
| `ROXIFILE_TUS_PART_SIZE_BYTES` | 524,288 | Provider part geometry used by the durable worker ledger |
| `ROXIFILE_TUS_PROVIDER_PART_LIMIT` | 4,000 | Maximum parts in the initial provider profile |
| `ROXIFILE_TUS_PARALLEL_PARTS` | 4 | Bounded worker window width |
| `ROXIFILE_TUS_UPLOAD_TTL_SECONDS` | 86,400 | Resource expiry |
| `ROXIFILE_TUS_MAX_METADATA_BYTES` | 8,192 | Maximum encoded metadata header size |

The configured maximum is validated against `part_size × provider_part_limit`. PATCH bodies are separately capped at the spool's 1 MiB `MAX_CHUNK`. Spool path and quota settings are documented in [TRANSFER-ENGINE.md](TRANSFER-ENGINE.md).

## Status codes

- 201: resource created, with `Location`, offset 0 and expiry.
- 204: PATCH accepted or DELETE logically terminated the resource.
- 400: malformed/missing protocol headers, metadata or unsupported checksum.
- 460: checksum mismatch; the offset remains unchanged.
- 401: unauthenticated.
- 404: unknown resource or resource not owned by the caller.
- 409: offset mismatch, active ingress lock or incompatible state.
- 410: expired or terminated resource.
- 412: unsupported TUS version.
- 413: configured maximum or PATCH body bound exceeded.
- 415: PATCH content type is not `application/offset+octet-stream`.
- 507: spool quota or free-space reservation unavailable.

## Deliberate limitations / next phase

- The bounded account worker is wired to committed parts. HTTP handler-to-simulator coverage proves early ACK before remaining ingress, but is a staged test, not simultaneous traffic over a real browser socket.
- There is no browser upload UI integration or transfer manager wiring yet.
- No cross-origin CORS policy is enabled for `/tus`.
- Deferred length, creation-with-upload, concatenation and extensions other than the advertised set are unsupported.
- Expiry and termination fence the resource before scheduled cleanup. Unresolved claims keep the source reserved for operator review. Live worker and deployment cleanup validation remain open.
- This adapter is single-host local-filesystem storage. Shared filesystems and multi-host spool coordination are not supported.
- SIGKILL/power-loss tests, independent multi-process DB connections, load tests, large-file throughput/RSS measurements and independent security review remain release gates.


## Validation evidence

- Three Laravel HTTP integration tests exercise authenticated creation, OPTIONS, HEAD, PATCH, checksum rejection/acceptance, stale offset conflicts, owner isolation, expiration and termination against isolated PostgreSQL test databases.
- Five protocol unit tests cover canonical base64, metadata, SHA-256 checksum matching, opaque UUIDs and RFC 7231 expiry dates.
- A local TCP smoke test against the actual `serve` command returned 200 for `OPTIONS /tus` with all advertised headers and 405 for unsupported `GET /tus`; the temporary server was stopped afterwards.
- The full Rust suite passed 59 tests; strict all-target Clippy, rustfmt, `git diff --check`, TypeScript type-checking and frontend byte-unit tests passed. The TUS schema migration is applied to the dedicated `roxi_storage` development database.


### Forwarding backpressure

For a Telegram-bound TUS resource, PATCH refuses ingress that would increase the contiguous-unconfirmed backlog beyond 16 MiB from the moment of immutable session binding, even before a worker creates its provider upload handle. Generic transfers with an existing provider upload handle retain the same limit. It returns 429 with Retry-After: 1 and the current Upload-Offset. Retry the same offset after a wait. Unbound resources without a provider handle remain under spool quota/free-space protection. Browser ingress remains independent of the worker retry_waiting state. See the bounded provider dispatch contract in TRANSFER-ENGINE.md. Actual account routing, scheduler and live Telegram QA remain pending.


## Telegram session selection (ROXI-04C)

Optional application header Roxifile-Telegram-Session selects an authorized personal session by its decimal application session ID at POST time. Transfer creation and immutable owner/account/home-DC binding are atomic. Foreign, pending and unsupported connection types return 404; malformed IDs and unsupported geometry return 400. This header is not a TUS extension. The worker must be explicitly started for that account; only then does durable discovery forward committed parts. The explicit worker can publish and verify a completed transfer; see TELEGRAM-PROVIDER.md and the local simulator evidence.


## Protocol hardening and HTTP integration — 2026-12-04

- Relative Location avoids using request Host as an upload destination.
- Canonical base64 uses the cached base64 crate; binary metadata is permitted.
- Ordinary TUS accepts optional SHA-1 and SHA-256 request checksums, with malformed/mismatch
  status distinction. Protected PATCH requires SHA-256 (see ROXI-06D.05 below).
  Unsupported-version responses include Tus-Resumable.
- Duplicate critical headers and non-identity content encodings are rejected.
- Expiration is restricted to incomplete ingress. The worker, publication
  preflight and finalization predicates agree on completed ingress eligibility.
- HEAD has no cancellation side effect; scheduled expiration uses a bounded
  SKIP LOCKED query and is idempotent. Cleanup/remote cancellation settlement
  remain separate gates. The scheduler itself has not been installed or started.
- TUS reservation and public identity lookup are atomic. HTTP/provider test
  applications have separate private temporary spools.

Validation: 5 HTTP tests, 11 provider integration tests and 36 default library
unit tests passed. The local_http_tus_to_verified_destination integration
test passed with real Laravel request handlers and a local TCP simulator:
first ACK before final ingress, duplicate PATCH refused, HEAD reports the
committed offset, complete source remains publishable after expiry, all three
parts and full remote hash verified. The verified-file read endpoint excludes
incomplete uploads, denies guest/other-owner visibility and supports a
bounded cursor. No live Telegram requests were needed.

## ROXI-06D.05 — Protected PATCH request checksum (2026-12-05)

For experimental protected reservations, every PATCH requires
Upload-Checksum: sha256 <canonical standard base64 of 32 digest bytes>,
computed over the exact request body (including the empty body). No SHA-1
downgrade or missing header. After owner/resource/offset and flag checks,
verification runs before the ingress lease or spool access. Missing or
malformed/unsupported checksum: 400; valid-format mismatch: 460; both
return observed Upload-Offset without advancing the fence or committed data.
Existing duplicate critical header rejection remains. Ordinary PATCH retains
optional SHA-1/SHA-256 support, with owner/resource/offset checks before the
checksum. HEAD remains bodyless. Whole-file ciphertext SHA-256 is a separate
gate and protected provider forwarding is disabled. See PROTECTED-UPLOADS.md
for the experimental contract and local validation evidence.

## ROXI-06D.06 — Identical ciphertext resume (2026-12-05)

Protected PATCH requires the exact registered full SHA-256 and exact
committed-prefix SHA-256 in Roxifile-Ciphertext-SHA256 and
Roxifile-Committed-SHA256 (64 lowercase hex characters each; SHA-256 of
empty bytes at offset zero), in addition to the .05 request-body checksum.
Protected HEAD may present the full source SHA-256 to receive the verified
prefix SHA-256 at its observed offset. No prefix disclosure without source
identity; HEAD still checks committed storage. Actual prefix bytes are
hashed under the existing spool lock and database checkpoint fence, with
receipt committed together with offset. Missing/malformed identity 400,
mismatch 409, damaged committed data fails closed. Historical partial
staging without evidence requires cancellation and new registration.
Standalone client verifies complete ciphertext before network and prefix
at every HEAD; final response must contain sha256-verified. Existing cap,
expiry and no-dispatch gates stay in force. See PROTECTED-UPLOADS.md.
