# Stream D — Transfer Manager, native TUS and transfer UX

## Architecture and scope

Candidate implementation on the shared checkout; no new dependencies, migrations, transfer engine, branch, worktree or commit. Legacy application is read-only. Uses the existing durable upload/forward/verify pipeline and verified download cache. The Inertia persistent TransferLayout hosts the React TransferManager on Files, Search and Account Settings; the panel owns its own polling and queue state rather than rerendering the catalog on every progress sample. File Manager refreshes only the relevant visible directory on newly observed verified publication.

- Browser client: resources/js/lib/tus-client.ts; native OPTIONS/POST/HEAD/PATCH/DELETE, 1 MiB maximum PATCH, per-chunk SHA-256, server max size, same-origin UUID resource paths, CSRF, explicit errors.
- UI: resources/js/components/transfers/TransferManager.tsx and TransferLayout.tsx. Select multiple files, drop external files, folder picker, select an authorized storage session and destination. One browser ingress at a time; Telegram concurrency remains owned by the Rust engine.
- Snapshot: GET /transfers/status, authenticated owner-scoped, private/no-store, at most 100 active-first/recent uploads and 100 cache objects; truncation indicated. Byte counts and database identifiers are decimal strings, parsed with BigInt. No session credentials or provider locators returned.

## State transitions and reconciliation

Local queue: queued -> fingerprint -> creation -> ingress -> server-owned forwarding/verification. Pause aborts browser ingress only; resume rechecks HEAD. Local metadata persists in owner-scoped sessionStorage; File objects are held only in memory. Reload requires selecting the exact original content. A versioned SHA-256 chain over each bounded block plus size detects changed content; it is not the final file SHA-256. Every resumed HEAD verifies length and metadata fingerprint, then trusts only the committed offset. A lost PATCH response or 409 re-reads HEAD before sending again; 429 honors server delay; transient failures use bounded exponential backoff (six retries without forward progress). POST is never blindly retried: a pre-recorded client nonce permits reconciliation of a unique matching server resource after ambiguous creation; otherwise needs review. This is not a server-enforced idempotency key.

Web Locks prevent concurrent local ingress for the same owner/resource; unsupported browsers fail closed. DELETE requests durable cancellation; the UI waits for persisted settlement and never implies rollback of accepted remote bytes. Expiry is distinct from cancellation. Worker retry, fencing and verification rules are unchanged.

Download cache rows are keyed by storage object, not logical file. Existing file routes authorize all controls. A representative nondeleted logical file provides access; if its ancestor is unavailable the backend can reject it, and a visible copy must be used. Failed cache retry is removal followed by a new prepare only after confirmed absence; rate-limited actions wait until retry is due. Cache verified/ready means the server can serve the bytes, not that the browser has saved them. Browser-native download cancellation/resumption/completion are not asserted.

## Synchronization and metrics

Authenticated bounded polling: 3 s active, 10 s expanded idle, 30 s collapsed idle, jitter and capped 60 s error backoff; abort stale requests, 15 s timeout, visibility and network events, Web Lock serialization across tabs. Hidden/offline pages suspend requests; each tab reconciles its own snapshot on return. No separate real-time stack. Installed Laravel Rust broadcasting/Reverb support was reviewed; Reverb is not assumed to be deployed for production.

The committed ingress and confirmed Telegram counters are independent; backlog is their nonnegative difference. Throughput derives from consecutive snapshots, with ETA only after sufficient observations. Verification is displayed as a state; aggregate completion is capped at 99% until durable verified completion. Configured width is displayed; live active-part count/effective adaptive width and verification byte counters are not persisted authoritatively and are not fabricated. In-app terminal transition notices use aria-live and bounded deduplication.

## Validation and resource evidence

- TypeScript typecheck passed after integration with the shared layout.
- Six focused native Node frontend tests passed (latest run 245 ms): bounded exact fingerprint, interrupted committed PATCH, 409/429 recovery and retry limit, wrong-source rejection and BIGINT, ambiguous POST no replay, abort and cancellation.
- Final isolated PostgreSQL HTTP test passed (owner separation, decimal committed bytes, client nonce, guest rejection; 0.18 s test time).
- Seven existing download-cache simulator regressions passed (2.54 s): shared budget, flood wait, corrupt-part refusal, resume/tail recovery, active cancellation/removal recovery, contiguous-prefix retry, parallel pause/resume and LRU.
- Existing Telegram simulator regression passed (0.77 s): early ACK while ingress active, duplicate offset rejected, complete expired ingress publishable, three parts, SHA-256 verified.
- Production asset build passed (1.06 s; main app JS 386.24 kB / gzip 120.63 kB, shared build including concurrent streams). Chromium fixture passed (10.10 s command wall time): interrupted committed PATCH, pause, reload/reselection, wrong-source rejection, verified 99% to 100%, cache ready distinction, RTL/mobile width. The fixture returns 409 on stale offsets, including Chromium transport-level replay of a lost response.
- Resource bounds by construction: Blob slices and fingerprint buffers are O(1) in file length, maximum data chunk 1 MiB; 100 queued descriptors, 100 uploads and 100 cache rows per snapshot. No whole-file arrayBuffer or duplicate local staging. The above timings are small synthetic test timings, not production throughput or peak RSS.
- No shared development DB migration, ordinary user files, or live Telegram session used.

## Remaining work / release gates

Core browser fixture and upload/download simulator regressions passed. Broader browser queue ordering, folder upload, persistent layout navigation, cache control UI and accessibility matrix remain to be tested. Production profiling (browser memory and polling/database cost), large queue pagination, cross-tab single-leader broadcast, real active-part/effective concurrency telemetry, granular verification progress, native OS notifications, and WebSocket deployment are pending. SessionStorage is tab/origin scoped and survives reload, not guaranteed tab closure; OPFS/IndexedDB, installation-specific namespace, logout retention/erasure and checksum worker offloading remain pending. Folder picker preserves nonempty relative paths; folder creation is not atomic with TUS, empty folders and recursive OS folder drop are unsupported, collisions require user intervention. Legacy resources lacking the browser fingerprint cannot be safely resumed through this UI. Download preparation can still be initiated from File Manager; existing per-file polling there remains. No release-ready claim.
