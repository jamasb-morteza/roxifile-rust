#!/usr/bin/env bash
# Real worker SIGKILL and PostgreSQL restart using a disposable private cluster.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
root=$(mktemp -d /tmp/roxifile-crash-XXXXXXXX)
cleanup() {
    if [[ -f "$root/db/postmaster.pid" ]]; then
        pg_ctl -D "$root/db" -m fast -w stop >/dev/null 2>&1 || {
            printf 'Temporary cluster could not be stopped; retained at %s\n' "$root" >&2
            return
        }
    fi
    rm -rf -- "$root"
}
trap cleanup EXIT
mkdir -m 700 "$root/socket"
initdb -D "$root/db" --username=qa_admin --no-locale --encoding=UTF8 --auth-local=trust --auth-host=scram-sha-256 >"$root/init.log" 2>&1
pg_ctl -D "$root/db" -l "$root/pg.log" -o "-h '' -k $root/socket -p 5432" -w start >/dev/null
psql -X -h "$root/socket" -p 5432 -U qa_admin -d postgres -v ON_ERROR_STOP=1 -c 'CREATE ROLE roxifile_rust_test LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE' >/dev/null
# Only in this disposable cluster: inspect socket/listen settings for isolation assertions.
psql -X -h "$root/socket" -p 5432 -U qa_admin -d postgres -v ON_ERROR_STOP=1 -c 'GRANT pg_read_all_settings TO roxifile_rust_test' >/dev/null
createdb -h "$root/socket" -p 5432 -U qa_admin -O roxifile_rust_test roxi_storage_test
export ROXI_CRASH_CLUSTER_ROOT="$root"
# The application test constructs its URL from this private root; it never
# reads the project's real .env or .env.testing for this harness.
cargo test --locked --offline --test telegram_simulator -- local_committed_worker_and_database_crash --exact --ignored --nocapture --test-threads=1
cargo test --locked --offline --test telegram_simulator -- local_http_patch_server_crash_recovers_upload_offset --exact --ignored --nocapture --test-threads=1
