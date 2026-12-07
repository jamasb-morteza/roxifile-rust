# Testing Strategy & Verification Commands

## Architecture & Static Analysis

```bash
bash scripts/check-domain-layout.sh
cargo fmt --all --check
cargo clippy --locked --offline --all-targets -- -D warnings
npm run types:check
npm run check
npm run build
git diff --check
```

## Rust Integration Tests (PostgreSQL-backed `#[laravel::test]`)

```bash
cargo test --locked --offline --test account_security
cargo test --locked --offline --test admin_observability
cargo test --locked --offline --test api
cargo test --locked --offline --test api_v1_and_webhooks
cargo test --locked --offline --test discovery_tags
cargo test --locked --offline --test file_catalog
cargo test --locked --offline --test media_library
cargo test --locked --offline --test media_playlists
cargo test --locked --offline --test media_streaming_range
cargo test --locked --offline --test protected_metadata_discovery
cargo test --locked --offline --test protection_devices
cargo test --locked --offline --test sharing_grants
cargo test --locked --offline --test sharing_workspaces
cargo test --locked --offline --test transfer_status
```

Additional simulator, durability, and Redis opt-in suites exist in `tests/telegram_simulator.rs`, `tests/durable_upload.rs`, `tests/persistent_spool.rs`, and `tests/tus_http.rs`.

## Frontend & Chromium End-to-End Suites

```bash
npm run test:frontend   # Node WebCrypto / OPFS / TUS / Media / PWA unit suites
npm run test:browser    # Headless Chromium interaction, UX matrix, Persian RTL & E2E suites
```
