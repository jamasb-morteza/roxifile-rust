# Threat Model

## Trust Boundaries

1. **Browser Client <-> RoxiFile HTTP/API (`src/routes/{web,api}.rs`)**: Untrusted inputs enforced via `LimitBody`, `#[laravel::input]`/`ValidRequest`, `PreventRequestForgery`, `Throttle`, and `Authenticated` / Bearer scopes. Encrypted file keys and `ROXIF001` plaintext never cross this boundary in protected mode.
2. **RoxiFile Application <-> PostgreSQL**: Authoritative durable state (`identity`, `catalog`, `storage`, `transfers`, `telegram`, `networking`, `discovery`, `protection`, `sharing`, `media`) protected by advisory/row owner locks, CHECK constraints, and FKs (`storage_objects_ordinary_transfer_fk`).
3. **RoxiFile Transfers <-> Telegram MTProto (`grammers`) & Proxies (`networking`)**: Isolated behind explicit `telegram_sessions`, proxy health/ownership FKs (`telegram_session_proxy_owner_fk`), and local spool bounds.
4. **Browser Offline Drivers (`OPFS` / `IndexedDB` / `File System Access`)**: Strict decimal BIGINT owner scoping, safe path regexes, SHA-256 verification on pin/export/media playback, and owner/origin-bound AES-256-GCM recovery manifests (`ROXIR002`).

## Key Threats & Mitigations

- **IDOR / BOLA**: Prevented via composite owner/membership scoping (`WHERE user_id = {owner}` / `sharing_workspace_members` / `media_playlist_members`) verified inside transactions.
- **Protected Metadata Leakage**: Prevented via DB FK fence (`upload_transfers.ordinary_catalog_eligible`), SQL filter in `search.sql`, server `422` refusal in `media_tracks`, and client-only evaluation in `protected-metadata-search.ts`.
- **Grant / Token / Proof Replay**: Single-use random challenge rotation in `sharing_encrypted_grants`, one-time device nonces with expiry in `protection_devices`, and SHA-256 token hashing + immediate revocation in `api_personal_tokens`.
- **SSRF**: Strictly validated `https://` URLs with loopback/private/link-local host and IP blocking on `webhook_subscriptions`; proxy URIs remain encrypted/operator-managed.
- **Residual Risks**: Live Telegram network anomalies, multi-browser WebAuthn/PWA lifecycle, and independent external security review remain open in `docs/KNOWN-LIMITATIONS.md`.
