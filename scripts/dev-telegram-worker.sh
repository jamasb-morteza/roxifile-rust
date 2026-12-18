#!/usr/bin/env bash
set -euo pipefail

mode="${1:-}"
if [[ "$mode" != "supervise" && "$mode" != "sysmsg" ]]; then
    echo "Usage: bash scripts/dev-telegram-worker.sh <supervise|sysmsg>" >&2
    exit 2
fi

read_env_value() {
    local key="$1"
    local file=".env"
    [[ -f "$file" ]] || return 1
    awk -v target="$key" '
        /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
        {
            sub(/^[[:space:]]*export[[:space:]]+/, "")
            idx = index($0, "=")
            if (idx == 0) next
            k = substr($0, 1, idx - 1)
            gsub(/^[[:space:]]+|[[:space:]]+$/, "", k)
            if (k != target) next
            v = substr($0, idx + 1)
            gsub(/^[[:space:]]+|[[:space:]]+$/, "", v)
            if ((substr(v, 1, 1) == "\"" && substr(v, length(v), 1) == "\"") ||
                (substr(v, 1, 1) == "\x27" && substr(v, length(v), 1) == "\x27")) {
                v = substr(v, 2, length(v) - 2)
            } else {
                sub(/[[:space:]]+#.*$/, "", v)
                gsub(/[[:space:]]+$/, "", v)
            }
            val = v
        }
        END {
            if (val != "") print val
        }
    ' "$file"
}

idle_wait() {
    local reason="$1"
    echo "[dev-telegram-worker:${mode}] ${reason}; holding standby."
    trap 'exit 0' TERM INT
    while :; do
        sleep 60 &
        wait $! || break
    done
    exit 0
}

toggle="${ROXIFILE_DEV_TELEGRAM_WORKERS:-}"
if [[ -z "$toggle" ]]; then
    toggle="$(read_env_value ROXIFILE_DEV_TELEGRAM_WORKERS || true)"
fi
case "${toggle,,}" in
    false|0|no|off)
        idle_wait "ROXIFILE_DEV_TELEGRAM_WORKERS=${toggle} (disabled)"
        ;;
esac

api_id="${TELEGRAM_APP_ID:-}"
if [[ -z "$api_id" ]]; then
    api_id="$(read_env_value TELEGRAM_APP_ID || true)"
fi

if [[ -z "$api_id" || ! "$api_id" =~ ^[1-9][0-9]*$ ]]; then
    idle_wait "TELEGRAM_APP_ID is unset or not positive"
fi

if [[ "$mode" == "supervise" ]]; then
    exec cargo run --quiet --features grammers-client -- telegram:supervise --confirm --download --adaptive
fi

exec cargo run --quiet --features grammers-client -- telegram:system-messages-worker
