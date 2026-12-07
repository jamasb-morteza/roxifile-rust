# Stream B — Authentication, authorization and account security

2026-12-04 | ROXI-02 | P0 | Local candidate; release gates open.

## Architecture and implementation

Native Laravel Rust 0.1.6 Auth, Authenticated, Passwords, EmailVerification, validation, throttling and web CSRF middleware are the identity boundary. Application users and Telegram MTProto sessions remain independent. Existing User schema and resource ownership rules are preserved. No Authority dependency: the roadmap explicitly excludes it; the adjacent package was inspected read-only and currently targets a different framework version.

- src/http/handlers/account.rs: registration, login/remember, logout, reset request and token consumption, signed email verification, profile name, password update, other-session revocation and password confirmation. Routes are registered additively in routes/web.rs.
- resources/js/pages/Auth/: native Inertia form pages and account settings. Inertia history encryption and logout history clearing enabled.
- src/models/user.rs: native MustVerifyEmail and mail address support; native UserPolicy for self-view and administrator membership. The additive account_administrators table is a positive membership grant, not an implicit superuser role or a blanket bypass of ownership checks. Verified email required for administration; self-administration denied. No web role-assignment endpoint.
- src/http/handlers/google.rs: native Google OAuth redirect/state/profile flow; separate unique provider subject and user mapping in account_google_identities. Only verified provider email accepted. New accounts use an undisclosed random native-hashed password. Existing local email collisions are rejected; explicit linking is not yet available. No provider access or refresh token persisted.
- src/http/middleware/recent_password.rs: require_recent_password / is_recent, session-and-user-bound confirmation with password fingerprint and 300-second expiry. Password changes invalidate the old confirmation.
- src/app.rs: sensitive form fields excluded from flashing; preserves protocol 401 responses instead of redirecting non-browser/TUS clients to HTML login. Browser navigation may redirect to login.
- Local password hashing, session rotation, CSRF, fixed internal redirects, bounded form sizes, route throttles and session revocation use the framework. Structured registration, Google login, verification, reset, change, revocation and confirmation success-event logs contain event name and user ID only. Administrative durable auditing remains open.

## Integration contracts for A, C and D

1. Derive actor from Authenticated<User>, never a client-supplied user_id. Apply owner / relationship / grant constraints in queries before counts, pagination, search, projections or exports.
2. Use native typed policy checks and existing ownership-aware catalog functions. A guessed foreign resource ID must not reveal existence; use 404 where applicable. Permission failures on known resources may use 403. Authentication failure is distinct (401 for API/TUS).
3. For sensitive sharing, key management, trusted-device changes, administrative mutations: compose Authenticate, verified-email requirement and recent_password::require_recent_password. Confirm through POST /account/confirm-password; status endpoint GET /account/confirmation. No global verification or step-up requirement has been imposed on existing file routes during parallel development.
4. Administrator membership is not permission to read private user files or secrets. Evaluate explicit action-specific policies, verified attributes and recent confirmation; fail closed. No client role claims or generic admin bypass.
5. Future workspace/playlist/share/public grant adapters must validate resource, subject, permission, scope, expiry and revocation on the server and re-check within mutation transactions. Do not equate public link possession with unrestricted access. Relationship and grant tables are future work, not implemented permissions.
6. Telegram connection, proxy and storage credentials stay server-side; never include them in Inertia props, flash, logs or generic serialization. Background worker authority is not application user authority.

## Boundary audit (source inspection, not exhaustive penetration testing)

| Boundary | Observed protection | Remaining gate |
| --- | --- | --- |
| Files/directories | Authenticated actor, catalog owner derived from user; typed queries constrain ID and owner, native FilePolicy/DirectoryPolicy; ancestor visibility checks | Full cross-user and all new bulk/search regression coverage |
| Upload/TUS | Authenticated create/head/patch/delete; durable tus_info(owner, public_id) ownership; OPTIONS capability only | All concurrent state-transition and cross-owner tests |
| Download/preview | Authenticated actor, owner lock, file and directory visibility, owner-scoped storage object; MIME/range checks; GET status reads, POST schedules cache | Cross-user range/cache/preview regression |
| Storage objects/deletion | Catalog properties and purge constrain owner, transfer status, object ownership; provider deletion uses owner/fence | Audit all new deletion and worker entry points |
| Telegram connections | Registry info/acquire owner and session ID with lease fences; app identity independent | Authenticated user-facing routes and administrative scopes |
| Proxy registry | Owner-scoped operations and encrypted owner/id/revision envelope | Web administrative authorization; CLI remains trusted operator boundary |

## Evidence

- cargo test --locked --offline --test account_security -- --test-threads=1: 17 passed, zero failed, isolated PostgreSQL test DB. Includes three synthetic native OAuth tests: stable subject, collision rejection, unverified email rejection.
- Registration cannot self-assign administrator; explicit membership plus verified-email test; invalid/expired/single-use password-reset token; password reset revokes earlier sessions; login rotates session and CSRF tokens; remember-me opts in to a 400-day encrypted cookie and restores after session expiry, while opt-out stores no token; database-backed web-session inventory is owner-scoped and hides identifiers/payloads; password-confirmed sign-out retains the current session and rejects another device's remembered cookie; account settings list only the owner's Telegram connection kind/state/verified DC without snapshots or owner tokens; CSRF cross-site mutation rejected; login throttled; email verification bound to recipient; browser versus protocol guest responses; five-minute confirmation session binding; logout and other-session revocation.
- Initial cargo check --locked --offline --lib passed. Final test compilation passed. Individual Rust files formatted.
- Existing file_catalog (12 tests) and tus_http (5 tests) regression suites passed, including foreign IDs, ownership and protocol checks. Latest pre-OAuth global TypeScript check passed; initial unrelated PdfPreview.tsx Worker type error is no longer present. Browser flow not yet validated.
- Only synthetic users and fake mail were used. No development database migration, external credentials, commits, pushes, branches, worktrees or shared cache cleanup.

## Outstanding gates / limitations

- Full browser acceptance and production cookie/HTTPS settings; login return-to UX; one-device revocation (not offered because remember cookies share a per-user token; global password-confirmed revocation is covered); email-address change and broader profile/account settings.
- Google native sign-up/sign-in candidate passes synthetic profile tests. Live provider credentials, callback/state integration, simultaneous signup conflict UX and explicit existing-account linking remain open. Native OAuth fake bypasses real provider/state exchange; it is not live validation. Legacy email-only auto-link was deliberately not copied. MFA/TOTP, recovery codes, passkeys, suspension and credential recovery integration remain open; no custom unverified cryptographic mechanisms introduced.
- Current local mail driver is log. Non-test reset/resend reject unsupported or log mail delivery; registration remains usable but cannot deliver verification mail until secure transport configured. Native Resend/SES integration needs deployment configuration and acceptance; SMTP capability and provider verification remain open. No real email or tokens logged for testing.
- Administrative audit persistence, scoped administration actions, workspace/playlist/share/grant authorization, row-level enforcement and invalid/revoked-grant tests are open.
- No global verified-email middleware imposed on existing routes, to avoid breaking active development. Sensitive future routes must explicitly require it.
- Complete integrated cross-resource testing, distributed rate-limit verification, production deployment and phase acceptance gates remain open.

## Local operator and administrative usability (2026-12-06)

Use `./target/debug/roxifile-rust user:create-admin` (hidden password/confirmation) or `./target/debug/roxifile-rust user:promote-admin EMAIL --verify --confirm` in local development. Verified administrator membership does not grant private file or Telegram account access. The real /admin/users page allows bounded listing, name edit and manual verification of ordinary users only with current administrator password and fresh locked membership/hash checks; no peer-admin/self mutation or web privilege assignment. Account Settings supports verified-owner pending personal connection creation and local trusted proxy assignment; `telegram:connect USER SESSION` completes existing real terminal-only auth. Browser OTP/2FA and durable administrative audit are pending. 23 account security and 32 TUS tests passed (one ignored optional Redis case), 60 frontend tests and build passed.
