use laravel::db;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadObservation {
    pub configured: u32,
    pub effective: u32,
    pub phase: String,
    pub committed_bytes: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub bytes_per_second: Option<u64>,
}

impl DownloadObservation {
    pub(super) fn dispatched(configured: u32, effective: u32) -> Self {
        Self {
            configured,
            effective,
            phase: "dispatched".into(),
            committed_bytes: None,
            elapsed_ms: None,
            bytes_per_second: None,
        }
    }

    pub(super) fn drained(&mut self, committed_bytes: u64, elapsed: Duration) {
        let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX).max(1);
        self.phase = "drained".into();
        self.committed_bytes = Some(committed_bytes);
        self.elapsed_ms = Some(ms);
        self.bytes_per_second = Some(committed_bytes.saturating_mul(1000) / ms);
    }
}

pub(super) async fn record(user: i64, object: i64, fence: i64, observation: &DownloadObservation) {
    if !laravel::config()
        .section::<crate::config::TusProtocol>()
        .concurrency_monitoring
    {
        return;
    }
    let Ok(payload) = serde_json::to_string(observation) else {
        return;
    };
    let result = laravel::task::timeout(Duration::from_millis(250), async {
        db::query!(
            "UPDATE download_cache SET concurrency_observation=CAST({payload} AS jsonb),
            concurrency_observed_at=clock_timestamp(),concurrency_fence={fence}
            WHERE object_id={object} AND user_id={user} AND fence={fence} AND state='queued'
            AND NOT removal_requested"
        )
        .update()
        .await
    })
    .await;
    if !matches!(result, Ok(Ok(_))) {
        tracing::debug!("Download concurrency observation unavailable");
    }
}
