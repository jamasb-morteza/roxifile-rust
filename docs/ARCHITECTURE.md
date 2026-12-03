# RoxiFile Rust — architecture baseline

Status: proposed domain boundaries; implementation and technical gates tracked in ROADMAP.md. Use the existing Laravel Rust starter, not a new Axum app.

## Ownership and process roles

- HTTP: Laravel routing, auth, policy, validation, Inertia; thin handlers. Transfer ingress streams into a private spool with durable offsets.
- General queue and workflow roles: native Laravel orchestration for setup, finalization, recovery, cleanup and copies. Transfer worker: supervised, bounded Tokio tasks; no job per Telegram part without measured justification.
- PostgreSQL owns metadata, grant consumption, quotas, committed ingress offsets, generations, fencing, part acknowledgements and verified publication. Redis is ephemeral coordination/cache/queue; never a source of durable transfer truth. Spool bytes survive worker restarts until verified retirement.
- Telegram transport: Grammers candidate behind a narrow storage provider boundary, provider-specific locators opaque to file management. Session owner has a renewable lease plus durable fencing; proxy-required routes fail closed. No custom IPC unless needed.
- React/Inertia: compact file and music UI; browser-native Web Crypto, OPFS, IndexedDB and TUS client. Preserve framework-independent TypeScript where possible. Authenticated snapshots recover WebSocket progress after reconnect.

## Domain boundaries

Identity and access; storage connections and Telegram; file/folder metadata; transfer ingress and forwarding; sharing and workspaces; encryption metadata/device grants; media/playlist; search/organization; monitoring and administration. Keep a modular monolith, extract crates only when tested contracts justify it. Use native Laravel policies and authorized queries before pagination/counts. No Authority package.

## Transfer invariants

Bounded channels, buffers and per-account/global concurrency. Explicit state machines, cancellation propagation, stable part identities and generation-aware acknowledgements. Never acknowledge ingress beyond durable spool bytes. Never publish until complete ingress, current generation, destination verification and authorization checks pass. Separate committed ingress from confirmed remote parts; retries may replay uncertain operations but cannot authorize stale publication. Keep plaintext user keys outside server boundaries. Define concrete contracts and error taxonomy during phases 03–08, not before feasibility.

## Initial risks and decisions

1. Existing starter points to the same `roxifile` PostgreSQL database as PHP. No migrations or DB tests until isolated development/test databases are configured; test roles need separate ownership.
2. Local Redis 7.2.4 is not target Redis 8; existing logical databases are in use. Isolate Rust cache and queues before exercising them; prefer a dedicated instance for production.
3. Native Reverb 0.1.5 is a development server according to its installed docs. Production broadcasting choice is unresolved; retain compatible publisher interface.
4. Verify Grammers before adopting its session backend and MTProto operations. Preserve HTTP CONNECT as well as SOCKS5 where required by legacy behavior.
5. Static legacy inventory includes a dirty working tree. Source paths and original claims are not independently validated behavior; do not mark feature parity complete.

See [capability matrix](LARAVEL-CAPABILITIES.md), [source inventory](LEGACY-SOURCE-INVENTORY.md), [feature parity](FEATURE-PARITY.md) and [roadmap](ROADMAP.md).
