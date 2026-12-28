# Product Extraction Readiness (`ROXI-21D`)

RoxiFile remains a single modular monolith deployment; no premature microservice or separate-repo split is performed. Instead, framework-independent pure-Rust primitives are extracted into the workspace crate [`crates/roxifile-core`](../crates/roxifile-core/Cargo.toml) alongside the existing [`crates/roxifile-mesh-core`](../crates/roxifile-mesh-core/Cargo.toml) crate so future products can reuse shared logic without pulling in `laravel-rust`, PostgreSQL, Redis, HTTP servers, or Telegram runtime dependencies.

## Shared Workspace Crates

| Crate | Allowed dependencies | Owned shared modules |
| --- | --- | --- |
| `crates/roxifile-core` | `serde` (derive) only — enforced by `scripts/check-domain-layout.sh` | `content_type` (`ContentType` signature detector), `exif` (bounded pure-Rust JPEG/PNG/WebP/GIF/TIFF metadata & dimensions parser), `range` (RFC 9110 single byte-range parser), `storage_contracts` (provider capabilities, extension descriptors, value objects, and SSRF/key validators) |
| `crates/roxifile-mesh-core` | Existing Mesh protocol/TLS/IO dependencies | P2P framing, pairing, rooted filesystem verification, and transfer receipt protocol |

`scripts/check-domain-layout.sh` fails CI if `crates/roxifile-core/Cargo.toml` or any `.rs` file under `crates/roxifile-core/src/` references `laravel`, `laravel-rust`, `tokio-postgres`, `redis`, `axum`, or `grammers`.

## Extraction Boundary Map

| Future product | Reusable workspace crates | Owning monolith domains (`src/domains/`) | Key coupling to decouple before standalone extraction |
| --- | --- | --- | --- |
| **RoxiMedia** (`ROXI-21D.01`) | `roxifile-core` (`content_type`, `range`, `storage_contracts`) | `media` (`library`, `playlists`), `transfers` (Range/QoS streaming) | Audio track references to `files` / `storage_objects` and `telegram_chat_documents` stream tokens |
| **RoxiGallery** (`ROXI-21D.02`) | `roxifile-core` (`exif`, `content_type`, `range`, `storage_contracts`) | `media` (`gallery`, `gallery_albums`, `media_object_exif`), `catalog` (visibility/trash) | `files` FK references and `managed_telegram_inbox_receipts.gallery_projected` flag |
| **RoxiChat** (`ROXI-21D.03`) | `roxifile-core` (`content_type`, `storage_contracts`) | `telegram` (sessions, peer/runtime coordination), `identity` (owner auth, device sessions) | Shared `telegram_sessions` ownership lease and `PostgresSession` peer cache |
| **RoxiTel** (`ROXI-21D.04`) | `roxifile-core` (`storage_contracts`), `roxifile-mesh-core` | `telegram` (MTProto runtime, proxy routing, managed drives), `networking` (proxy registry/probes) | Direct quota/catalog materialization hooks during `finalization.rs` |

## Rules for Future Extractions
- Move pure algorithms, validators, and wire DTOs into `roxifile-core` (or a dedicated pure crate) first.
- Keep `src/domains/<owner>/` as the authoritative owner of persistence, policies, and transactions inside the monolith.
- Do not split atomic cross-domain database transactions solely to achieve an acyclic crate graph.
- Keep client-side cryptography (`ROXIF001`), protected metadata fences, and owner-scoped access checks mandatory across every extracted surface.
