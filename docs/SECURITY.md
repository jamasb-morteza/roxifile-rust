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

## Verifiable Trust, Responsible Disclosure & Source Transparency (`ROXI-TRUST`)

- **Public Security & Privacy Policy:** [`/privacy`](../resources/js/pages/Privacy/Index.tsx) publishes the plain-language EN/FA data-boundary table, honest MTProto session-at-rest disclosure, and open limitations from [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).
- **Responsible Disclosure:** RFC 9116 `/.well-known/security.txt` is served directly by the web application (`src/http/handlers/privacy.rs`).
- **Self-Hosting:** High-sensitivity operators can audit and run their own instance following [SELF-HOSTING.md](SELF-HOSTING.md).
- **Core Crypto & Session Source Paths:** Client-side encryption lives in `resources/js/lib/roxif001-crypto.ts`; MTProto session encryption-at-rest and RPC-only runtime boundaries live in `src/domains/telegram/services/{session,runtime}.rs`. Evaluating open/source-available publication of these modules and signed desktop/mobile release artifacts remains tracked alongside the open independent cryptographic review and penetration test (`ROXI-23A`, `ROXI-27A.13`).
- **Telegram Transparency & Runtime Privacy (`ROXI-TRUST.07–.10`):** Tiered least-privilege connection picker (`Managed Quick Drive / Channel` → `Bot Token` → `Personal MTProto`), honest pre-login MTProto disclosure, recognizable `RoxiFile Web` device label, strict credential/log redaction (`src/domains/telegram/services/privacy.rs`), and honest remote-vs-local disconnect status with full local snapshot erasure are tracked in the [session & runtime privacy verification checklist](TELEGRAM-SESSIONS.md#session--runtime-privacy-verification-checklist-roxi-trust10).
- **Opt-In Consent Center & Scoped AI/MCP Access (`ROXI-TRUST.11–.15`):** Versioned `consent_records` ledger (re-consent enforced on policy-version bumps), OFF-by-default EN/FA Consent Center (`/account?section=consent`) with 5 independent 4-line cards and one-click revocation, HMAC-SHA256 pseudonymized music-taste sharing strictly excluding `ROXIF001` tracks (preserving non-identifiable aggregates on withdrawal), zero-privacy-penalty voluntary contributions & badges (`core_features_gated: false`), and isolated expiring AI/MCP bearer tokens (`ResolvedApiToken`, `require_ai_mcp_token`, pre-grant preview, folder scoping, separate `ai_model_training` opt-in defaulting OFF, per-call `ai_mcp_access_audit_logs`, and hard exclusion of `ROXIF001` files, Telegram sessions, and encryption keys).

## Trust, Transparency & Consent Center (`ROXI-TRUST`)

Packages A (`ROXI-TRUST.01–.06`, `91d89e5`) and B (`ROXI-TRUST.07–.10`, `2f84d33`) are deployed live on `Roxi`; Package C (`ROXI-TRUST.11–.15`) is implemented and locally verified (migration #129 `2026_12_29_000001_create_consent_center_and_scoped_ai_mcp` pending deploy). Full product requirements live in [TRUST-AND-PRIVACY.md](TRUST-AND-PRIVACY.md) and tracking in [ROADMAP.md](ROADMAP.md#post-s3-track--trust-privacy-telegram-transparency--consent-center-roxi-trust). Live browser/Telegram QA, independent third-party cryptographic review/penetration testing (`ROXI-23A`, `ROXI-27A.13`), and signed native client releases remain open release gates.

## Mobile Local-First Boundaries (`ROXI-MOBILE` — Final Stage)

Planned mobile security invariants — independent device-local MTProto sessions (`AUTH_KEY_DUPLICATED` prevention, recognizable `RoxiFile Mobile` label), Android Keystore / iOS Keychain credential storage, wire-compatible native Rust `ROXIF001` encryption, explicit four-path sharing boundaries, hard exclusion of Protected items and PII from optional taste sharing, and BYOS/copyright takedown guardrails — are specified in [MOBILE-AND-PRODUCT.md](MOBILE-AND-PRODUCT.md) and scheduled as Step 5 (after S3 and `ROXI-TRUST`) in [ROADMAP.md](ROADMAP.md#final-stage-track--standalone-local-first-mobile-app-hybrid-cloud--monetization-roxi-mobile).
