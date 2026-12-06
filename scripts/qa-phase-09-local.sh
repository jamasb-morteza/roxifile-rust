#!/usr/bin/env bash
# Phase 9 acceptance: loopback fixtures, isolated test DB and private crash cluster.
set -euo pipefail
cd "$(dirname "$0")/.."
printf '\n=== ROXI-09: registry security and database contract ===\n'
cargo test --locked --offline --test database -- --test-threads=1
cargo test --locked --offline --test proxy_registry -- --test-threads=1
printf '\n=== ROXI-09: independent process crash and scheduler recovery ===\n'
scripts/qa-crash-local.sh --proxy-probe
printf '\n=== ROXI-09: protocol, TLS, file permissions and regression ===\n'
cargo test --locked --offline --lib -- --test-threads=1
cargo test --locked --offline --lib --features grammers-client -- --test-threads=1
printf '\n=== ROXI-09: static checks ===\n'
cargo fmt --all -- --check
bash -n scripts/qa-phase-09-local.sh scripts/qa-crash-local.sh
git diff --check
printf '\nPHASE09_LOCAL_ACCEPTANCE_RESULT passed=true live_mtproto=false live_network=false deployed_scheduler=false\n'
