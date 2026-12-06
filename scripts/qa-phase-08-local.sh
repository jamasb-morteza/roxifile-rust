#!/usr/bin/env bash
# Phase 8 local acceptance: disposable DBs, loopback provider only.
set -euo pipefail
cd "$(dirname "$0")/.."
printf '\n=== ROXI-08: crash and settlement ===\n'
scripts/qa-crash-local.sh
scripts/qa-crash-local.sh --worker-ownership
scripts/qa-crash-local.sh --ack-outage
scripts/qa-crash-local.sh --cancelled-upload

printf '\n=== ROXI-08: durable ledger, retirement, and verification ===\n'
cargo test --locked --offline --test durable_upload -- --test-threads=1
cargo test --locked --offline --test persistent_spool -- --test-threads=1
cargo test --locked --offline --test telegram_provider -- --test-threads=1
cargo test --locked --offline --test telegram_simulator -- interrupted_telegram_ --test-threads=1
cargo test --locked --offline --test telegram_simulator -- retirement_ --test-threads=1
cargo test --locked --offline --test telegram_simulator -- cancellation_ --test-threads=1
cargo test --locked --offline --test telegram_simulator -- expired_verification_ --test-threads=1
cargo test --locked --offline --test telegram_simulator -- local_corrupt_download_refuses_completion --exact --test-threads=1
cargo test --locked --offline --test telegram_simulator -- destination_preflight --test-threads=1
cargo test --locked --offline --lib --features grammers-client -- --test-threads=1

printf '\n=== ROXI-08: static checks ===\n'
cargo fmt --all -- --check
bash -n scripts/qa-crash-local.sh scripts/qa-phase-08-local.sh
git diff --check
printf '\nPHASE08_LOCAL_ACCEPTANCE_RESULT passed=true live_mtproto=false actual_host_reboot=false\n'
