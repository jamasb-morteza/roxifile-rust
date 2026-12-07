# Known Limitations & Open Release Gates

Although all planned local domain architectures (`identity`, `catalog`, `storage`, `transfers`, `telegram`, `networking`, `discovery`, `protection`, `sharing`, `media`), frontend crypto/offline engines, REST API v1/webhooks, and admin audit/overview modules are implemented and tested locally, **the application is NOT cleared for production release** until the following live, external, and cross-platform gates are executed:

1. **Live Telegram MTProto Integration & Multi-Account Stress (`ROXI-03`, `ROXI-04`, `ROXI-16A/16I`)**:
   - Real MTProto file-reference refresh under streaming playback (`ROXI-16I.08`), chat history pagination against live channels (`ROXI-16A`), and sustained multi-account large-file fault injection require authorized live Telegram credentials and proxy links.
2. **External Identity & MFA Features (`ROXI-02`)**:
   - WebAuthn / Passkeys (`ROXI-02A.13`), TOTP two-factor authentication (`ROXI-02A.14`), live Google OAuth provider verification (`ROXI-02A.09`), and live SMTP delivery verification (`ROXI-02C.10`) remain open.
3. **Outbound Worker Webhook Delivery & Multi-Browser PWA QA (`ROXI-20B/20C`)**:
   - Webhook subscription SSRF guards, HMAC-SHA256 signing, and delivery logs are tested locally; live background HTTP retry delivery against external TLS endpoints remains open.
   - Multi-browser Firefox/Safari/WebKit E2E and browser-restart OPFS/PWA offline reload tests (`ROXI-13-GATE`) remain open (only headless Chromium E2E runs locally).
4. **Performance Benchmarks & Observability (`ROXI-19B`, `ROXI-25`)**:
   - OpenTelemetry exporter, CPU/RSS/disk host metrics, and paired PHP-vs-Rust same-hardware/same-network benchmarks (`200 MiB+`) remain open.
5. **Independent Security Review & Penetration Test (`ROXI-23`, `ROXI-27A.13`)**:
   - Independent cryptographic review of `ROXIF001`, device key rotation/recovery, encrypted grant consumption, and full web/API penetration testing have not yet been performed.
