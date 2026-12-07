# RoxiFile Client-Side Encryption Specification (`ROXIF001`)

Covers `ROXI-14A.01` through `ROXI-14A.11`, preserving full wire and key-derivation compatibility with the legacy TypeScript implementation while enforcing strict server-side boundaries in Rust.

## 1. Binary Format & Header (`ROXIF001`)

Every encrypted file begins with a 64-byte big-endian header:

| Offset | Length | Field | Validation / Notes |
| --- | --- | --- | --- |
| `0` | `8` | Magic | ASCII `ROXIF001` |
| `8` | `32` | Per-file Salt | Random 32-byte HKDF salt |
| `40` | `8` | Plaintext Size | Unsigned 64-bit big-endian (`u64`) safe JS integer `>= 0` |
| `48` | `8` | Connection ID | Unsigned 64-bit big-endian (`u64`) owning `connectionId` |
| `56` | `4` | Chunk Size | Unsigned 32-bit big-endian (`1048576` = 1 MiB) |
| `60` | `4` | Reserved Flags | Must equal `0` |

### Ciphertext Layout & Sizing
- Chunk size is fixed at `1 MiB` (`1,048,576` bytes).
- Chunk count is `max(1, ceil(plaintextSize / 1048576))` (zero-byte files emit 1 authenticated empty chunk with a 16-byte GCM tag).
- Total ciphertext length is strictly:
  `encryptedSize(N) = 64 + N + chunkCount * 16`.

## 2. Chunk Authentication (`AES-256-GCM`)

For chunk index `i` (`0 .. chunkCount - 1`):
- **Key**: `AES-256-GCM` key derived via `HKDF-SHA256(ikm = vaultSecretKey, salt = header[8..40], info = "roxifile:vault:1:{userId}:{connectionId}:contents:1")`.
- **IV (12 bytes)**: 8 zero bytes followed by big-endian `uint32(i)` at bytes `8..12`.
- **AAD (68 bytes)**: `header[0..64] || uint32be(i)`.
- **Tag length**: 128 bits (`16` bytes), appended immediately after each chunk's ciphertext.

Authenticating `header || index` binds every chunk to the file salt, declared size, owning connection, and chunk position, detecting truncation, reordering, extension, or header modification before yielding any complete output.

## 3. Vault Key Derivation & Recovery Kits

- **Password wrap**: `PBKDF2-HMAC-SHA256` with `600,000` iterations and a 16-byte random salt derives an AES-256-GCM wrapping key. A random 32-byte vault root secret is wrapped using a 12-byte IV and AAD `"roxifile:vault:1:{userId}:{connectionId}:password"`.
- **Recovery wrap**: A separate 32-byte high-entropy recovery key wraps the same 32-byte vault root secret using AAD `"roxifile:vault:1:{userId}:{connectionId}:recovery"`.
- **Vault root `CryptoKey`**: Imported as non-extractable `HKDF` base key material (`deriveKey` usage only).
- **Recovery kit (`roxifile-recovery-v1`)**: Portable JSON binding `{ format, userId, connectionId, recoverySecret, envelope }` validated strictly against exact schema and target account/connection context (`<= 16 KiB`).

## 4. Protected Metadata (`MetadataEnvelope` v1)

When `contents_and_metadata` protection is enabled, plaintext filenames, MIME types, descriptions, tags, and media details are sealed client-side before upload registration:
- Derived key: `HKDF-SHA256(ikm = vaultKey, salt = random(32), info = "roxifile:vault:1:{userId}:{connectionId}:metadata:1:{opaqueIdentity}")`.
- Cipher: `AES-256-GCM` with random 12-byte IV, 128-bit tag, and AAD `"roxifile:vault:1:{userId}:{connectionId}:metadata:1:{opaqueIdentity}"`.
- Envelope JSON (`protected_metadata`):
  `{ version: 1, salt: base64(32B), iv: base64(12B), ciphertext: base64(<=100000 chars) }`.
- Plaintext MIME column `protected_plaintext_mime` is forced `NULL` by DB constraint `protected_registration_shape`.

## 5. Sharing Device Identity & Wrapped File Keys (`ROXI-14E`)

- Devices generate a browser-local non-extractable `RSA-OAEP` key pair (`3072`-bit modulus, `SHA-256`, usages `['wrapKey', 'unwrapKey']`).
- **Fingerprint**: Lowercase 64-char hex `SHA-256` digest of canonical DER `SPKI` public key bytes, verified server-side upon device registration.
- **Proof of possession**: Server issues a single-use random `challenge_nonce` bound to `(userId, fingerprint)` with 10-minute expiration before promoting a device from `pending_proof` to `active`.
- **Per-file key wrapping**: Only the per-file `AES-GCM` content key (never the vault HKDF root key) is wrapped with the recipient's verified public key using `RSA-OAEP` with scope-bound label:
  `["roxifile:sharing:file-key:experimental:1", instance, grantId, ownerLabel, fileId, recipientId, recipientFingerprint, base64(header)]`.

## 6. Mandatory Server-Side Boundaries (`ROXI-14D`)

- The Rust backend NEVER receives plaintext vault passwords, master vault secrets, plaintext file keys, or private RSA keys.
- Protected uploads (`protected_header IS NOT NULL`) are barred at the database layer (`storage_objects_ordinary_transfer_fk`) and query layer (`search.sql`) from entering ordinary catalog search, trigram/FTS indexes, or server-side tags.
- `encryption` filter requests for server-side encrypted indexing fail closed with HTTP `422` (no silent downgrade).
- Server-managed secrets (Telegram session snapshots, app encryption keys) remain isolated under native Laravel encryption.
