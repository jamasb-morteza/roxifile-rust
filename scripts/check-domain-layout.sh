#!/usr/bin/env bash
# Domain implementation files belong to category directories, even for one file.
set -euo pipefail
cd "$(dirname "$0")/.."
failed=0
while IFS= read -r -d '' domain; do
    while IFS= read -r -d '' file; do
        printf 'Domain layout violation: %s (move implementation into its category directory)\n' "$file" >&2
        failed=1
    done < <(find "$domain" -maxdepth 1 -type f ! -name mod.rs -print0)
    if [[ -d "$domain/http" ]]; then
        while IFS= read -r -d '' file; do
            printf 'HTTP layout violation: %s (use http/handlers, http/middleware or another named category)\n' "$file" >&2
            failed=1
        done < <(find "$domain/http" -maxdepth 1 -type f ! -name mod.rs -print0)
    fi
done < <(find src/domains -mindepth 1 -maxdepth 1 -type d -print0)
if (( failed )); then exit 1; fi
printf 'Domain folder layout OK\n'
