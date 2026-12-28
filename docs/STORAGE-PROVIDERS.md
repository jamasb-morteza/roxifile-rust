# Storage Providers & Extension Contracts (`ROXI-04D`, `ROXI-04E`)

RoxiFile keeps catalog metadata, permissions, and transfer verification independent from any specific storage backend. Shared pure-Rust provider contracts and validators live in [`crates/roxifile-core/src/storage_contracts.rs`](../crates/roxifile-core/src/storage_contracts.rs), and the object-safe `StorageProviderAdapter` trait lives in [`src/domains/storage/services/providers.rs`](../src/domains/storage/services/providers.rs).

## Active Providers

| Provider (`provider_kind`) | Implementation | Integrity verification | Notes |
| --- | --- | --- | --- |
| `telegram` | `src/domains/telegram/` | Full remote readback SHA-256 | Primary provider (`ROXI-04C`), 2 GiB per-document ceiling |
| `s3` | `src/domains/storage/services/s3.rs` | Streaming SigV4 multipart + readback SHA-256 | Deferred S3 final stage (`ROXI-04D.03/.04`); avoid S3-to-Telegram Move until fixed |
| `mesh` | `crates/roxifile-mesh-core` + `src/domains/storage/actions/mesh*.rs` | Journaled destination receipt SHA-256 | Remote devices & LAN/QUIC P2P (`ROXI-21B`) |
| `local` | `src/domains/storage/services/local_volume.rs` | Streaming `laravel::storage::Disk` write + readback SHA-256 | Standalone private filesystem / persistent volume (`ROXI-04D.01/.02`), disabled by default |

## Local Filesystem & Persistent Volume (`ROXI-04D.01/.02`)

Configuration lives in [`src/config/filesystems.rs`](../src/config/filesystems.rs), registering the private `laravel::storage` disk `roxifile_volume` (never `.public()`) and the `LocalVolumeStorage` config section:

| Env variable | Default | Purpose |
| --- | --- | --- |
| `ROXIFILE_LOCAL_STORAGE_ENABLED` | `false` | Opt-in gate; disabled volumes return `409` on writes/reads/deletes |
| `ROXIFILE_LOCAL_STORAGE_PATH` | `storage/app/volumes/local` | Dedicated private directory or persistent mount root |
| `ROXIFILE_LOCAL_VOLUME_LABEL` | `Local Volume` | Human-readable label shown to users (host path is never exposed) |
| `ROXIFILE_LOCAL_STORAGE_MAX_BYTES` | `10737418240` (10 GiB) | Per-owner logical byte cap enforced before writes (`507` on overflow) |
| `ROXIFILE_LOCAL_STORAGE_READONLY` | `false` | Blocks writes, copies, and deletes with `409` |
| `ROXIFILE_LOCAL_STORAGE_REQUIRE_MARKER` | `false` | Fails closed (`503`) if `.roxifile-volume.json` is absent so ephemeral deploys never initialize an empty mount silently |

Security and integrity invariants:
- Every object key is validated by `validate_confined_object_key` and stored under `owners/{user_id}/{object_key}`.
- Reads canonicalize both the disk root and target path to block symlink escapes.
- Writes stream through `laravel::storage::Disk::write_stream`, compute SHA-256 during write, independently read back and verify size + SHA-256 via `read_stream`, and only then atomically promote via `move_to`.
- Only verified, non-trashed, unprotected catalog files (`protected_header IS NULL AND protected_metadata IS NULL`) may be copied onto the local volume.
- Deleting a `local_volume_objects` record removes only the local volume copy and never deletes the underlying catalog `files` or `storage_objects` entry.
- Authenticated HTTP routes under `/storage-network/local-volume*` support full (`200`), byte-range (`206`), suffix-range, and unsatisfiable-range (`416`) downloads via `roxifile_core::range::parse_byte_range`.

## Documented Future Provider Extension Points (`ROXI-04E`)

No speculative WebDAV or SFTP network clients are shipped before core Telegram storage and Mesh stabilize. Instead, `GET /storage-network/capabilities` exposes `extension_points` derived from `roxifile_core::storage_contracts::provider_extension_points()`, and config validation rules are unit-tested inside `roxifile-core`:

### WebDAV (`ROXI-04E.01`)
- **Contract:** `WebDavExtensionConfig` (`endpoint_url`, `base_path`).
- **Transport guard:** HTTPS only, no embedded URL credentials (`user:pass@`), rejects localhost/loopback/RFC1918/link-local/metadata hosts, confined `base_path`.
- **Auth model:** Encrypted-at-rest Basic or Bearer credential bound per owner.
- **Integrity contract:** Streaming `PUT` + independent `Range GET` SHA-256 readback before marking completion; delete remote temp object on mismatch.

### SFTP (`ROXI-04E.02`)
- **Contract:** `SftpExtensionConfig` (`host`, `port`, `host_key_fingerprint_sha256`, `root_path`).
- **Transport guard:** Rejects loopback/private hosts, requires `port >= 1`, mandates a pinned `SHA256:` host-key fingerprint (**no TOFU**), forbids `..` traversal in `root_path`.
- **Auth model:** Owner-scoped SSH public key or encrypted credential stored outside logs/DTOs.
- **Integrity contract:** Temporary upload + readback SHA-256 verification + atomic POSIX rename.

### Remote Devices and Mesh (`ROXI-04E.03/.04`)
- **Status:** Active (`crates/roxifile-mesh-core`, `MeshDevice`, `MeshSharedRoot`).
- **Auth & integrity:** Paired Ed25519 device identity, scoped root permissions, journaled destination receipt SHA-256, and fail-closed bandwidth/QoS admission.

### Additional Cloud Storage (`ROXI-04E.05`)
- **Contract:** `CloudStorageExtensionConfig` (`driver`, `endpoint_url`, `bucket`, `prefix`).
- **Transport guard:** Lowercase driver slug, HTTPS endpoint without credentials, SSRF-guarded host checks, bounded bucket name, confined prefix.
- **Integrity contract:** Streaming upload + independent digest readback before catalog commit.

## Adding a New Provider
1. Add its validated config struct and unit tests to `crates/roxifile-core/src/storage_contracts.rs`.
2. Add its descriptor to `capability_matrix()` and update `provider_extension_points()`.
3. Implement `StorageProviderAdapter` in `src/domains/storage/services/<provider>.rs` using bounded streaming and independent SHA-256 readback.
4. Keep owner confinement, secret redaction, protected-file boundaries, and non-destructive deletion semantics intact.
5. Add integration tests verifying `401` unauthenticated, `404` cross-owner isolation, `422` invalid config/keys, `409` readback mismatch/readonly, and `200`/`206`/`416` downloads.
