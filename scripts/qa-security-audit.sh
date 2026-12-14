#!/usr/bin/env bash
# Pre-release Security & Control Hygiene Verification (`ROXI-23` / `ROXI-27A.13` local gate).
# Spins up disposable PostgreSQL + Valkey in /tmp and tests compiled production HTTP posture.
set -euo pipefail

cd "$(dirname "$0")/.."
umask 077

bin="${ROXIFILE_BIN:-target/release/roxifile-rust}"
if [[ ! -x "$bin" ]]; then
    echo "Release executable not found at $bin (set ROXIFILE_BIN or run build-release-artifacts.sh)" >&2
    exit 1
fi

echo "[1/3] Checking tracked files for leaked secrets, keystores, and raw private keys..."
if git ls-files | grep -qiE '(^\.env$|\.env\.prod|\.env\.staging|\.jks$|\.keystore$|\.p12$|\.key$)'; then
    echo "Tracked secret/keystore file detected in Git index!" >&2
    exit 1
fi
if git grep -nE 'BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY' -- ':(exclude)tests/' ':(exclude)scripts/qa-security-audit.sh'; then
    echo "Raw private key material detected in tracked files!" >&2
    exit 1
fi

echo "[2/3] Checking PWA Service Worker route cache boundaries..."
for path in "'/api/'" "'/tus'" "'/files/'" "'/admin'" "'/account'"; do
    grep -q "$path" public/sw.js
done
if grep -qE "STATIC_ALLOWLIST.*/(files|api|tus|admin|account)" public/sw.js; then
    echo "Sensitive route found in public/sw.js STATIC_ALLOWLIST!" >&2
    exit 1
fi

root="$(mktemp -d /tmp/roxifile-sec-audit-XXXXXXXX)"
pg_started=0
valkey_pid=""
web_pid=""

cleanup() {
    local status=$?
    if [[ -n "${web_pid:-}" ]] && kill -0 "$web_pid" 2>/dev/null; then
        kill -TERM "$web_pid" 2>/dev/null || true
        wait "$web_pid" 2>/dev/null || true
    fi
    if [[ -n "${valkey_pid:-}" ]] && kill -0 "$valkey_pid" 2>/dev/null; then
        kill -TERM "$valkey_pid" 2>/dev/null || true
        wait "$valkey_pid" 2>/dev/null || true
    fi
    if [[ "$pg_started" -eq 1 ]] && [[ -f "$root/pgdata/postmaster.pid" ]]; then
        pg_ctl -D "$root/pgdata" -m fast -w stop >/dev/null 2>&1 || true
    fi
    rm -rf -- "$root"
    return "$status"
}
trap cleanup EXIT

read -r app_port valkey_port < <(
    python3 - <<'PY'
import socket
def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]
print(free_port(), free_port())
PY
)

mkdir -m 700 "$root/pgsock" "$root/valkey" "$root/spool"
initdb -D "$root/pgdata" --username=qa_admin --no-locale --encoding=UTF8 --auth-local=trust --auth-host=scram-sha-256 >"$root/initdb.log" 2>&1
pg_ctl -D "$root/pgdata" -l "$root/pg.log" -o "-h '' -k $root/pgsock -p 5432" -w start >/dev/null
pg_started=1
psql -X -h "$root/pgsock" -p 5432 -U qa_admin -d postgres -v ON_ERROR_STOP=1 -c 'CREATE ROLE roxifile_rust LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE' >/dev/null
createdb -h "$root/pgsock" -p 5432 -U qa_admin -O roxifile_rust roxi_storage

valkey-server --bind 127.0.0.1 --port "$valkey_port" --dir "$root/valkey" --save "" --appendonly no --daemonize no >"$root/valkey.log" 2>&1 &
valkey_pid=$!
for _ in $(seq 1 40); do
    if valkey-cli -h 127.0.0.1 -p "$valkey_port" ping 2>/dev/null | grep -q PONG; then
        break
    fi
    sleep 0.1
done

export APP_ENV=production
export APP_DEBUG=false
export APP_KEY="base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
export APP_URL="https://staging.example.test"
export ROXIFILE_TRUSTED_PROXY_IPS="127.0.0.1"
export DB_CONNECTION=postgres
export DB_TIME_PRECISION=6
export DB_MAX_CONNECTIONS=10
export DATABASE_URL="postgresql://roxifile_rust@localhost/roxi_storage?host=$root/pgsock&port=5432"
export REDIS_URL="redis://127.0.0.1:${valkey_port}"
export REDIS_DB=0
export REDIS_CACHE_DB=1
export REDIS_CACHE_CONNECTION=cache
export REDIS_CACHE_LOCK_CONNECTION=default
export REDIS_QUEUE_CONNECTION=default
export CACHE_STORE=redis
export QUEUE_CONNECTION=redis
export BROADCAST_CONNECTION=log
export SESSION_DRIVER=database
export SESSION_SECURE_COOKIE=true
export ROXIFILE_SPOOL_PATH="$root/spool"
export ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES=67108864
export ROXIFILE_SPOOL_USER_LIMIT_BYTES=67108864
export ROXIFILE_SPOOL_MIN_FREE_BYTES=0

"$bin" migrate --force >"$root/migrate.log"
"$bin" serve --host 127.0.0.1 --port "$app_port" >"$root/web.log" 2>&1 &
web_pid=$!

probe() {
    curl --noproxy '*' -H "Host: staging.example.test" "$@"
}

for _ in $(seq 1 60); do
    if [[ "$(probe -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready" || true)" == "200" ]]; then
        break
    fi
    sleep 0.25
done

echo "[3/3] Verifying live production security headers, TrustHosts, CSRF, auth guards, and zero stack leaks..."
test "$(curl --noproxy '*' -s -o /dev/null -w '%{http_code}' -H "Host: untrusted.invalid" "http://127.0.0.1:${app_port}/api/ready")" = "400"

headers="$(probe -s -D - -o /dev/null "http://127.0.0.1:${app_port}/login")"
printf '%s' "$headers" | grep -qi '^x-frame-options:[[:space:]]*SAMEORIGIN'
printf '%s' "$headers" | grep -qi '^x-content-type-options:[[:space:]]*nosniff'
printf '%s' "$headers" | grep -qi '^x-request-id:'

for route in /files /account /admin/overview /admin/metrics /storage-network /ai/search; do
    code="$(probe -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}${route}")"
    case "$code" in
        302|401|403) ;;
        *)
            echo "Unexpected unauthenticated status $code for $route" >&2
            exit 1
            ;;
    esac
done

test "$(probe -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/v1/files")" = "401"
test "$(probe -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer invalid-token" "http://127.0.0.1:${app_port}/api/v1/files")" = "401"
test "$(probe -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer invalid-token" "http://127.0.0.1:${app_port}/api/v1/search")" = "401"
test "$(probe -s -o /dev/null -w '%{http_code}' -X POST -H "Authorization: Bearer invalid-token" -H "Content-Type: application/json" -d '{"text":"hi"}' "http://127.0.0.1:${app_port}/api/v1/tts")" = "401"

csrf_code="$(probe -s -o /dev/null -w '%{http_code}' -X POST -H "Content-Type: application/json" -d '{"email":"a@b.test","password":"wrong"}' "http://127.0.0.1:${app_port}/login")"
case "$csrf_code" in
    403|419) ;;
    *)
        echo "Expected 403/419 CSRF rejection on POST /login, got $csrf_code" >&2
        exit 1
        ;;
esac

err_web="$(probe -s "http://127.0.0.1:${app_port}/__nonexistent__")"
err_api="$(probe -s "http://127.0.0.1:${app_port}/api/__nonexistent__")"
if printf '%s\n%s\n' "$err_web" "$err_api" | grep -qiE 'panicked at|RUST_BACKTRACE|sqlx::|SELECT .* FROM'; then
    echo "Internal trace or SQL text leaked with APP_DEBUG=false!" >&2
    exit 1
fi

echo "PASS: Security audit verified (Git secret scan, sw.js policy, TrustHosts, headers, auth/Bearer/CSRF guards, zero debug trace leaks)."
