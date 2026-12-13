//! Process-local transfer/Telegram latency & throughput telemetry, process
//! resource probes, and OpenTelemetry configuration status (`ROXI-18D` / `ROXI-19B`).
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

static UPLOAD_BYTES_TOTAL: AtomicU64 = AtomicU64::new(0);
static UPLOAD_PART_RPCS_TOTAL: AtomicU64 = AtomicU64::new(0);
static UPLOAD_PART_FAILURES_TOTAL: AtomicU64 = AtomicU64::new(0);
static UPLOAD_PART_LATENCY_MS_SUM: AtomicU64 = AtomicU64::new(0);

static DOWNLOAD_BYTES_TOTAL: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_CHUNKS_TOTAL: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_CHUNK_LATENCY_MS_SUM: AtomicU64 = AtomicU64::new(0);

static RETRIES_SCHEDULED_TOTAL: AtomicU64 = AtomicU64::new(0);
static FLOOD_WAITS_TOTAL: AtomicU64 = AtomicU64::new(0);
static FLOOD_WAIT_SECONDS_TOTAL: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TransferMetricsSnapshot {
    pub upload_bytes_total: u64,
    pub upload_part_rpcs_total: u64,
    pub upload_part_failures_total: u64,
    pub upload_part_avg_latency_ms: Option<f64>,
    pub download_bytes_total: u64,
    pub download_chunks_total: u64,
    pub download_chunk_avg_latency_ms: Option<f64>,
    pub retries_scheduled_total: u64,
    pub flood_waits_total: u64,
    pub flood_wait_seconds_total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ProcessResourceSnapshot {
    pub rss_bytes: Option<u64>,
    pub open_fds: Option<u64>,
}

pub fn record_upload_part(bytes: u64, latency_ms: u64, ok: bool) {
    UPLOAD_PART_RPCS_TOTAL.fetch_add(1, Ordering::Relaxed);
    UPLOAD_PART_LATENCY_MS_SUM.fetch_add(latency_ms, Ordering::Relaxed);
    if ok {
        UPLOAD_BYTES_TOTAL.fetch_add(bytes, Ordering::Relaxed);
    } else {
        UPLOAD_PART_FAILURES_TOTAL.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn record_download_chunk(bytes: u64, latency_ms: u64, ok: bool) {
    DOWNLOAD_CHUNKS_TOTAL.fetch_add(1, Ordering::Relaxed);
    DOWNLOAD_CHUNK_LATENCY_MS_SUM.fetch_add(latency_ms, Ordering::Relaxed);
    if ok {
        DOWNLOAD_BYTES_TOTAL.fetch_add(bytes, Ordering::Relaxed);
    }
}

pub fn record_retry_scheduled() {
    RETRIES_SCHEDULED_TOTAL.fetch_add(1, Ordering::Relaxed);
}

pub fn record_flood_wait(seconds: u32) {
    FLOOD_WAITS_TOTAL.fetch_add(1, Ordering::Relaxed);
    FLOOD_WAIT_SECONDS_TOTAL.fetch_add(u64::from(seconds.max(1)), Ordering::Relaxed);
}

pub fn snapshot() -> TransferMetricsSnapshot {
    let upload_rpcs = UPLOAD_PART_RPCS_TOTAL.load(Ordering::Relaxed);
    let upload_ms = UPLOAD_PART_LATENCY_MS_SUM.load(Ordering::Relaxed);
    let download_chunks = DOWNLOAD_CHUNKS_TOTAL.load(Ordering::Relaxed);
    let download_ms = DOWNLOAD_CHUNK_LATENCY_MS_SUM.load(Ordering::Relaxed);

    TransferMetricsSnapshot {
        upload_bytes_total: UPLOAD_BYTES_TOTAL.load(Ordering::Relaxed),
        upload_part_rpcs_total: upload_rpcs,
        upload_part_failures_total: UPLOAD_PART_FAILURES_TOTAL.load(Ordering::Relaxed),
        upload_part_avg_latency_ms: (upload_rpcs > 0).then(|| upload_ms as f64 / upload_rpcs as f64),
        download_bytes_total: DOWNLOAD_BYTES_TOTAL.load(Ordering::Relaxed),
        download_chunks_total: download_chunks,
        download_chunk_avg_latency_ms: (download_chunks > 0).then(|| download_ms as f64 / download_chunks as f64),
        retries_scheduled_total: RETRIES_SCHEDULED_TOTAL.load(Ordering::Relaxed),
        flood_waits_total: FLOOD_WAITS_TOTAL.load(Ordering::Relaxed),
        flood_wait_seconds_total: FLOOD_WAIT_SECONDS_TOTAL.load(Ordering::Relaxed),
    }
}

pub fn reset_metrics() {
    UPLOAD_BYTES_TOTAL.store(0, Ordering::Relaxed);
    UPLOAD_PART_RPCS_TOTAL.store(0, Ordering::Relaxed);
    UPLOAD_PART_FAILURES_TOTAL.store(0, Ordering::Relaxed);
    UPLOAD_PART_LATENCY_MS_SUM.store(0, Ordering::Relaxed);
    DOWNLOAD_BYTES_TOTAL.store(0, Ordering::Relaxed);
    DOWNLOAD_CHUNKS_TOTAL.store(0, Ordering::Relaxed);
    DOWNLOAD_CHUNK_LATENCY_MS_SUM.store(0, Ordering::Relaxed);
    RETRIES_SCHEDULED_TOTAL.store(0, Ordering::Relaxed);
    FLOOD_WAITS_TOTAL.store(0, Ordering::Relaxed);
    FLOOD_WAIT_SECONDS_TOTAL.store(0, Ordering::Relaxed);
}

pub fn probe_process_resources() -> ProcessResourceSnapshot {
    let rss_bytes = std::fs::read_to_string("/proc/self/status").ok().and_then(|status| {
        status.lines().find_map(|line| {
            let rest = line.strip_prefix("VmRSS:")?.trim();
            let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
            kib.checked_mul(1024)
        })
    });
    let open_fds = std::fs::read_dir("/proc/self/fd")
        .ok()
        .and_then(|entries| u64::try_from(entries.count()).ok())
        .map(|count| count.saturating_sub(1));
    ProcessResourceSnapshot { rss_bytes, open_fds }
}

pub fn opentelemetry_status() -> (bool, bool) {
    let compiled = cfg!(feature = "opentelemetry");
    let disabled = matches!(
        std::env::var("OTEL_SDK_DISABLED").ok().as_deref().map(str::trim),
        Some("true" | "1" | "TRUE")
    );
    let has_endpoint = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
        .ok()
        .is_some_and(|v| !v.trim().is_empty())
        || std::env::var("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
    (compiled, !disabled && has_endpoint)
}
