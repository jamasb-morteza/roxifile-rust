#!/usr/bin/env bash
# Run only under the repository coordination lock. Never use development or legacy DB.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
root=$(mktemp -d /tmp/roxifile-search-XXXXXXXX)
cleanup() {
    if [[ -f "$root/db/postmaster.pid" ]]; then
        pg_ctl -D "$root/db" -m fast -w stop >/dev/null 2>&1 || { echo "Private cluster retained: $root" >&2; return; }
    fi
    rm -rf -- "$root"
}
trap cleanup EXIT
mkdir -m 700 "$root/socket"
initdb -D "$root/db" --username=qa_admin --no-locale --encoding=UTF8 --auth-local=trust --auth-host=scram-sha-256 >"$root/init.log" 2>&1
pg_ctl -D "$root/db" -l "$root/pg.log" -o "-h '' -k $root/socket -p 5432" -w start >/dev/null
psql -X -h "$root/socket" -U qa_admin -d postgres -v ON_ERROR_STOP=1 -c 'CREATE ROLE roxifile_rust_test LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE' >/dev/null
psql -X -h "$root/socket" -U qa_admin -d postgres -v ON_ERROR_STOP=1 -c 'GRANT pg_read_all_settings TO roxifile_rust_test' >/dev/null
createdb -h "$root/socket" -U qa_admin -O roxifile_rust_test roxi_storage_test
export ROXI_SEARCH_CLUSTER_ROOT="$root"
cargo test --locked --offline --test search_discovery -- --ignored --nocapture --test-threads=1
