#!/usr/bin/env bash
# Real worker SIGKILL and PostgreSQL restart using a disposable private cluster.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
run_case() (
    mkdir -p target
    root=$(mktemp -d "$PWD/target/roxifile-crash-XXXXXXXX")
    export TMPDIR="$root"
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
    local test_name="$1"
    shift
    cargo test --locked --offline "$@" --test telegram_simulator -- "$test_name" --exact --ignored --nocapture --test-threads=1
)
# Each case has a distinct persisted spool budget and private cluster.
case "${1:-}" in
    --telegram-mesh)
        cargo build --offline --locked -p roxifile-mesh-agent --features iroh-transport,iroh-relay-server --bins
        run_case telegram_mesh_restart::linux_agent_round_trip_after_interrupt --features grammers-client
        ;;
    --transfer-stress)
        for scenario in local_http_socket_ingress_overlaps_forwarding_and_enforces_backlog_from_binding \
            local_http_application_restart_preserves_ingress_and_provider_ack \
            local_http_tus_client_disconnect_preserves_committed_prefix \
            local_http_database_outage_recovers_without_server_restart \
            local_provider_ack_during_database_outage_never_replays_unknown_part \
            local_committed_worker_and_database_crash \
            local_http_patch_server_crash_recovers_upload_offset \
            local_worker_sigkill_recovers_session_and_fences_unknown_parts \
            local_publication_receipt_worker_crash_never_republishes \
            local_http_cancel_active_upload_fences_both_sides_and_releases_capacity \
            local_http_playback_capacity_survives_bulk_saturation_and_client_disconnect \
            local_host_recovery_preserves_original_storage_and_fails_closed_on_replacement; do
            run_case "$scenario" --features grammers-client
        done
        ROXI_CRASH_GLOBAL_PARTS=2 run_case local_global_concurrency_bounds_distinct_workers_and_recovers_after_sigkill --features grammers-client
        ;;
    --storage-quota) run_case local_storage_quota_concurrent_binding_admission ;;
    --media-preview-e2e) run_case file_manager_e2e::local_authenticated_media_preview_browser ;;
    --document-preview-e2e) run_case file_manager_e2e::local_authenticated_document_preview_browser ;;
    --file-manager-e2e) run_case file_manager_e2e::local_authenticated_file_manager_browser ;;
    --proxy-probe) run_case proxy_crash::local_probe_process_crash_and_late_result_fencing ;;
    --host-recovery-local) run_case local_host_recovery_preserves_original_storage_and_fails_closed_on_replacement --features grammers-client ;;
    --worker-ownership) run_case local_worker_sigkill_recovers_session_and_fences_unknown_parts --features grammers-client ;;
    --playback-capacity) run_case local_http_playback_capacity_survives_bulk_saturation_and_client_disconnect ;;
    --dc-concurrency) export ROXI_CRASH_GLOBAL_PARTS=2 ROXI_CRASH_ACCOUNT_PARTS=8 ROXI_CRASH_CONNECTION_PARTS=8 ROXI_CRASH_DC_PARTS=1; run_case local_dc_concurrency_isolates_centers_and_recovers_after_sigkill ;;
    --connection-concurrency) export ROXI_CRASH_GLOBAL_PARTS=2 ROXI_CRASH_ACCOUNT_PARTS=8 ROXI_CRASH_CONNECTION_PARTS=1; run_case local_connection_concurrency_isolates_connections_and_recovers_after_sigkill ;;
    --account-concurrency) export ROXI_CRASH_GLOBAL_PARTS=2 ROXI_CRASH_ACCOUNT_PARTS=1; run_case local_account_concurrency_isolates_accounts_and_recovers_after_sigkill ;;
    --global-concurrency) export ROXI_CRASH_GLOBAL_PARTS=2; run_case local_global_concurrency_bounds_distinct_workers_and_recovers_after_sigkill ;;
    --ack-outage) run_case local_provider_ack_during_database_outage_never_replays_unknown_part ;;
    --cancelled-upload) run_case local_http_cancel_active_upload_fences_both_sides_and_releases_capacity ;;
    --database-outage) run_case local_http_database_outage_recovers_without_server_restart ;;
    --application-restart) run_case local_http_application_restart_preserves_ingress_and_provider_ack ;;
    --full-application-restart) run_case local_http_application_restart_preserves_ingress_and_provider_ack --features grammers-client ;;
    --disconnect) run_case local_http_tus_client_disconnect_preserves_committed_prefix ;;
    --protected-resume) run_case local_protected_http_restart_resumes_only_identical_ciphertext ;;
    --overlap) run_case local_http_socket_ingress_overlaps_forwarding_and_enforces_backlog_from_binding ;;
    "") run_case local_committed_worker_and_database_crash
        run_case local_http_patch_server_crash_recovers_upload_offset
        run_case local_publication_receipt_worker_crash_never_republishes ;;
    *) echo "Usage: $0 [--telegram-mesh|--transfer-stress|--overlap|--protected-resume|--disconnect|--application-restart|--database-outage|--cancelled-upload|--ack-outage|--global-concurrency|--account-concurrency|--connection-concurrency|--dc-concurrency|--playback-capacity|--worker-ownership|--full-application-restart|--host-recovery-local|--proxy-probe|--file-manager-e2e|--document-preview-e2e|--media-preview-e2e|--storage-quota]" >&2; exit 2 ;;
esac
