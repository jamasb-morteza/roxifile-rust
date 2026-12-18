#!/usr/bin/env bash
# Isolated Release-Ops verification drill (`ROXI-26B/C/D/E`):
# - Disposable private PostgreSQL cluster & Valkey instance (never touches dev/legacy DBs)
# - Production env migration (`migrate --force` & `migrate:status`)
# - HTTP readiness, liveness, version, 404/405 JSON, Valkey 503 outage/recovery
# - Process supervision graceful SIGTERM shutdown & restart recovery (`serve`, `schedule:work`, `queue:work`)
# - Real PostgreSQL backup + checksum + fresh-DB restore + restored app readiness
# - Docker Compose & systemd unit syntax verification
set -euo pipefail

cd "$(dirname "$0")/.."
umask 077

bin="${ROXIFILE_BIN:-target/debug/roxifile-rust}"
if [[ ! -x "$bin" ]]; then
    echo "Building roxifile-rust (--features grammers-client)..."
    cargo build --locked --offline --features grammers-client
fi

if [[ ! -x "$bin" ]]; then
    echo "Executable not found at $bin" >&2
    exit 1
fi

root="$(mktemp -d /tmp/roxifile-release-ops-XXXXXXXX)"
pg_started=0
pg_restored_started=0
valkey_pid=""
web_pid=""
sched_pid=""
worker_pid=""

stop_proc() {
    local pid="$1"
    local name="$2"
    [[ -n "$pid" ]] || return 0
    if kill -0 "$pid" 2>/dev/null; then
        kill -TERM "$pid" 2>/dev/null || true
        for _ in $(seq 1 40); do
            if ! kill -0 "$pid" 2>/dev/null; then
                wait "$pid" 2>/dev/null || true
                return 0
            fi
            sleep 0.25
        done
        echo "Process $name (PID $pid) did not exit gracefully on SIGTERM within 10s" >&2
        kill -KILL "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        return 1
    fi
}

cleanup() {
    local status=$?
    stop_proc "${web_pid:-}" "serve" || true
    stop_proc "${sched_pid:-}" "schedule:work" || true
    stop_proc "${worker_pid:-}" "queue:work" || true
    web_pid=""
    sched_pid=""
    worker_pid=""
    if [[ -n "${valkey_pid:-}" ]] && kill -0 "$valkey_pid" 2>/dev/null; then
        kill -TERM "$valkey_pid" 2>/dev/null || true
        wait "$valkey_pid" 2>/dev/null || true
    fi
    if [[ "$pg_started" -eq 1 ]] && [[ -f "$root/pgdata/postmaster.pid" ]]; then
        pg_ctl -D "$root/pgdata" -m fast -w stop >/dev/null 2>&1 || true
    fi
    if [[ "$pg_restored_started" -eq 1 ]] && [[ -f "$root/pgdata-restored/postmaster.pid" ]]; then
        pg_ctl -D "$root/pgdata-restored" -m fast -w stop >/dev/null 2>&1 || true
    fi
    if [[ "$status" -eq 0 ]]; then
        rm -rf -- "$root"
    else
        echo "Failure artifacts retained in: $root" >&2
    fi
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

mkdir -m 700 "$root/pgsock" "$root/pgsock-restored" "$root/valkey" "$root/spool" "$root/backups"

init_cluster() {
    local data_dir="$1"
    local sock_dir="$2"
    local log_prefix="$3"
    initdb -D "$data_dir" \
        --username=qa_admin \
        --no-locale \
        --encoding=UTF8 \
        --auth-local=trust \
        --auth-host=scram-sha-256 \
        >"$root/${log_prefix}-initdb.log" 2>&1

    pg_ctl -D "$data_dir" -l "$root/${log_prefix}-postgres.log" -o "-h '' -k $sock_dir -p 5432" -w start >/dev/null
    psql -X -h "$sock_dir" -p 5432 -U qa_admin -d postgres -v ON_ERROR_STOP=1 \
        -c 'CREATE ROLE roxifile_rust LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE' >/dev/null
    psql -X -h "$sock_dir" -p 5432 -U qa_admin -d postgres -v ON_ERROR_STOP=1 \
        -c 'GRANT pg_read_all_settings TO roxifile_rust' >/dev/null
    createdb -h "$sock_dir" -p 5432 -U qa_admin -O roxifile_rust roxi_storage
}

init_cluster "$root/pgdata" "$root/pgsock" "primary"
pg_started=1

start_valkey() {
    valkey-server \
        --bind 127.0.0.1 \
        --port "$valkey_port" \
        --dir "$root/valkey" \
        --save "" \
        --appendonly no \
        --daemonize no \
        >"$root/valkey.log" 2>&1 &
    valkey_pid=$!
    for _ in $(seq 1 40); do
        if valkey-cli -h 127.0.0.1 -p "$valkey_port" ping 2>/dev/null | grep -q PONG; then
            return 0
        fi
        sleep 0.1
    done
    echo "Private Valkey did not respond on port $valkey_port" >&2
    exit 1
}

stop_valkey() {
    if [[ -n "$valkey_pid" ]] && kill -0 "$valkey_pid" 2>/dev/null; then
        kill -TERM "$valkey_pid"
        wait "$valkey_pid" 2>/dev/null || true
    fi
    valkey_pid=""
}

start_valkey

db_url="postgresql://roxifile_rust@localhost/roxi_storage?host=$root/pgsock&port=5432"
restored_url="postgresql://roxifile_rust@localhost/roxi_storage?host=$root/pgsock-restored&port=5432"

export APP_ENV=production
export APP_DEBUG=false
export APP_KEY="base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
export APP_URL="https://staging.example.test"
export ROXIFILE_TRUSTED_PROXY_IPS="127.0.0.1"
export DB_CONNECTION=postgres
export DB_TIME_PRECISION=6
export DB_MAX_CONNECTIONS=10
export DATABASE_URL="$db_url"
export REDIS_URL="redis://127.0.0.1:${valkey_port}"
export REDIS_DB=0
export REDIS_CACHE_DB=1
export REDIS_CACHE_CONNECTION=cache
export REDIS_CACHE_LOCK_CONNECTION=default
export REDIS_QUEUE_CONNECTION=default
export CACHE_STORE=redis
export QUEUE_CONNECTION=redis
export ROXIFILE_MAINTENANCE_QUEUE=true
export BROADCAST_CONNECTION=log
export SESSION_DRIVER=database
export SESSION_SECURE_COOKIE=true
export ROXIFILE_SPOOL_PATH="$root/spool"
export ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES=67108864
export ROXIFILE_SPOOL_USER_LIMIT_BYTES=67108864
export ROXIFILE_SPOOL_MIN_FREE_BYTES=0

echo "[1/6] Running migrate --force and verifying migrate:status..."
"$bin" migrate --force >"$root/migrate.log"
status_out="$("$bin" migrate:status)"
printf '%s\n' "$status_out" >"$root/migrate-status.log"
grep -q "2026_12_18_000008_managed_channel_drives" "$root/migrate-status.log"
if grep -qiE '[[:space:]](pending|not run)[[:space:]]*$' "$root/migrate-status.log"; then
    echo "Unexpected pending migration in migrate:status" >&2
    cat "$root/migrate-status.log" >&2
    exit 1
fi

local_curl() {
    curl --noproxy '*' -H "Host: staging.example.test" "$@"
}

start_web() {
    "$bin" serve --host 127.0.0.1 --port "$app_port" >"$root/web.log" 2>&1 &
    web_pid=$!
    for _ in $(seq 1 60); do
        if [[ "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready" || true)" == "200" ]]; then
            return 0
        fi
        sleep 0.25
    done
    echo "serve failed to become ready on port $app_port" >&2
    local_curl -i -s "http://127.0.0.1:${app_port}/api/ready" >&2 || true
    cat "$root/web.log" >&2
    exit 1
}

echo "[2/6] Verifying production HTTP health, version, errors, TrustHosts 400, and Redis outage 503/200..."
start_web
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/up")" = "200"
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/version")" = "200"
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready")" = "200"
test "$(curl --noproxy '*' -s -o /dev/null -w '%{http_code}' -H "Host: untrusted.invalid" "http://127.0.0.1:${app_port}/api/ready")" = "400"
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/__nonexistent__")" = "404"
test "$(local_curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:${app_port}/api/version")" = "405"

stop_valkey
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready")" = "503"
start_valkey
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready")" = "200"

echo "[3/6] Verifying process supervision graceful SIGTERM shutdown and recovery..."
"$bin" schedule:work >"$root/scheduler.log" 2>&1 &
sched_pid=$!
"$bin" queue:work --queue roxifile-maintenance,default --concurrency 2 >"$root/worker.log" 2>&1 &
worker_pid=$!
sleep 1.5
kill -0 "$sched_pid"
kill -0 "$worker_pid"

stop_proc "$web_pid" "serve"
web_pid=""
stop_proc "$sched_pid" "schedule:work"
sched_pid=""
stop_proc "$worker_pid" "queue:work"
worker_pid=""

start_web
stop_proc "$web_pid" "serve"
web_pid=""

echo "[4/6] Executing Backup & Restore drill (pg_dump -> sha256sum -> pg_restore -> readiness)..."
psql -X -h "$root/pgsock" -p 5432 -U roxifile_rust -d roxi_storage -v ON_ERROR_STOP=1 \
    -c "INSERT INTO users (name, email, password, created_at, updated_at) VALUES ('Ops Drill', 'ops-drill@example.test', 'hash', NOW(), NOW())" >/dev/null

archive_path="$(ROXIFILE_BACKUP_DIR="$root/backups" ROXIFILE_BACKUP_PREFIX="roxi-ops" bash scripts/backup-postgres.sh)"
(
    cd "$root/backups"
    sha256sum -c "$(basename "$archive_path").sha256" >/dev/null
)

init_cluster "$root/pgdata-restored" "$root/pgsock-restored" "restored"
pg_restored_started=1

pg_restore \
    --no-owner \
    --no-privileges \
    --exit-on-error \
    --dbname="$restored_url" \
    "$archive_path"

export DATABASE_URL="$restored_url"
restored_uid="$(psql -X -t -A -h "$root/pgsock-restored" -p 5432 -U roxifile_rust -d roxi_storage -c "SELECT id FROM users WHERE email = 'ops-drill@example.test'")"
test -n "$restored_uid"

restored_status="$("$bin" migrate:status)"
printf '%s\n' "$restored_status" >"$root/restored-migrate-status.log"
grep -q "2026_12_18_000008_managed_channel_drives" "$root/restored-migrate-status.log"
if grep -qiE '[[:space:]](pending|not run)[[:space:]]*$' "$root/restored-migrate-status.log"; then
    echo "Unexpected pending migration after restore" >&2
    exit 1
fi

"$bin" catalog:audit-storage "$restored_uid" >"$root/catalog-audit.log"

start_web
test "$(local_curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${app_port}/api/ready")" = "200"
stop_proc "$web_pid" "serve"
web_pid=""

echo "[5/6] Validating docker-compose.prod.yml..."
if command -v docker >/dev/null 2>&1; then
    docker compose -f docker-compose.prod.yml config --quiet
fi

echo "[6/6] Checking systemd unit syntax..."
if command -v systemd-analyze >/dev/null 2>&1; then
    for unit in deploy/systemd/*.service deploy/systemd/*.timer; do
        # Ignore host-absent binary/user/path warnings; fail on actual syntax/parse errors.
        out="$(systemd-analyze verify "$unit" 2>&1 || true)"
        if printf '%s\n' "$out" | grep -qiE "Unknown section|Unknown key name|Failed to parse|Assignment outside"; then
            echo "Systemd unit parse error in $unit:" >&2
            printf '%s\n' "$out" >&2
            exit 1
        fi
    done
fi

echo "PASS: Release-Ops drill complete (migrations, HTTP health/outage, graceful SIGTERM supervision, backup/restore verification, Compose & systemd)."
