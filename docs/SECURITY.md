# Security Architecture & Controls

## Authentication, Sessions & Administration (`identity`)

- Session authentication, bcrypt password hashing (`$2y$` via `laravel::hash`), CSRF protection (`PreventRequestForgery`), rate throttling (`Throttle::per_minute`), session rotation, password confirmation, and secure cookie defaults (`HttpOnly`, `SameSite=Lax`, `Secure` derived from HTTPS `APP_URL`).
- Account suspension (`users.suspended_at`) blocks both session logins (`POST /login` -> `403`) and Bearer API tokens (`401`).
- Administrative routes (`/admin/users*`, `/admin/overview`, `/admin/audit-logs`) verify verified `account_administrators` membership under DB locks, require current password proof for mutations, forbid self/peer-admin escalation, and record durable entries in `account_security_audit_logs`.

## Client-Side Encryption (`protection`, `roxif001-crypto.ts`)

- Binary container format `ROXIF001` (`docs/ENCRYPTION.md`): 64-byte header + 1 MiB AES-256-GCM chunks with 68-byte AAD binding (`magic || chunk_index || flags`).
- Password vaults & recovery kits use 600,000-iteration PBKDF2-SHA256. Device keys use non-extractable WebCrypto RSA-OAEP (`SHA-256`, 3072-bit) with challenge/nonce proof-of-possession and trusted recipient SPKI SHA-256 pinning (`protection_devices`, `protection_trusted_recipients`).
- Protected uploads are fenced out of ordinary search (`discovery/queries/search.sql` `protected_header IS NULL AND protected_metadata IS NULL`, plus `storage_objects_ordinary_transfer_fk`), indexed music (`media::actions::library::register_storage_track` returns `422`), and public playlists (`media_playlists` CHECK constraint + verified-device collaborator checks).

## Authorization & SSRF Boundaries

- Every resource query is owner-locked/owner-scoped (`catalog::lock_owner`) or explicitly membership-gated (`sharing_workspace_members`, `media_playlist_members`, `sharing_encrypted_grants` single-use nonce consumption).
- Webhook target URLs reject non-HTTPS schemes and local/private/metadata IP ranges (`identity/dto/webhooks.rs`).
- PWA Service Worker (`public/sw.js`) caches only `/build/assets/*`, `/manifest.webmanifest`, and `/favicon.ico`, excluding all authenticated, API, TUS, search, sharing, media, and admin routes.
- Automated pre-release verification (`scripts/qa-security-audit.sh`) verifies Git tracked-file secret/keystore hygiene, `public/sw.js` exclusions, live production HTTP `TrustHosts` `400` rejection, `X-Frame-Options` / `X-Content-Type-Options` / `X-Request-Id` response headers, unauthenticated `302`/`401` gating across protected routes & Bearer endpoints, CSRF `419`/`403` enforcement, and zero debug trace/SQL leakage under `APP_DEBUG=false`.

**Notice:** Automated security tests and `scripts/qa-security-audit.sh` establish local control correctness; external cryptographic certification, dependency CVE audit, and independent third-party penetration testing remain open pre-release gates.
