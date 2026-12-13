#!/usr/bin/env bash
# Zero external network or ordinary Telegram accounts: runs Step 5 local stress, failover,
# concurrent Range streaming, and 50 MiB throughput/RSS simulator benchmarks serially.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo test --locked --offline --test telegram_feasibility_stress -- --test-threads=1 --nocapture
cargo test --locked --offline --features grammers-client --test telegram_feasibility_stress -- --test-threads=1 --nocapture
bash scripts/qa-telegram-local.sh --large
