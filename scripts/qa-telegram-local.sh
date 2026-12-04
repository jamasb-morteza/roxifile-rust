#!/usr/bin/env bash
# No external network or real Telegram accounts. Run serially for repeatable timing.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:---full}" in
    --full) args=() ;;
    --quick) args=(--skip local_large_50_mib) ;;
    --large) args=(local_large_50_mib --exact) ;;
    *) echo "Usage: $0 [--full|--quick|--large]" >&2; exit 2 ;;
esac
if (( $# > 1 )); then echo "Too many arguments" >&2; exit 2; fi
cargo test --locked --offline --test telegram_simulator -- --test-threads=1 --nocapture "${args[@]}"
