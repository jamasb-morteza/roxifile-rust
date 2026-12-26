//! Last observed admission decision, not a reservation or an estimate of RPC activity.
use super::{MAX_BATCH, UploadId, UploadLease};
use crate::config::TusProtocol;
use laravel::db;
use serde::{Deserialize, Serialize};
use std::{num::NonZeroU32, time::Duration};

const OBSERVATION_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub struct Decision {
    pub requested: NonZeroU32,
    pub worker_cap: u32,
    pub adaptive_target: Option<u32>,
    pub reasons: Vec<&'static str>,
    pub music_pressure: &'static str,
    pub music_cap: Option<u32>,
}

impl Decision {
    pub fn fixed(requested: NonZeroU32) -> Self {
        Self {
            requested,
            worker_cap: requested.get(),
            adaptive_target: None,
            reasons: vec![],
            music_pressure: "not_applied",
            music_cap: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scope {
    pub configured: u32,
    pub granted: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasuredBatch {
    pub acknowledged_bytes: u64,
    pub elapsed_ms: u64,
    pub bytes_per_second: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub requested: u32,
    pub worker_cap: u32,
    pub effective: u32,
    pub adaptive_target: Option<u32>,
    pub reasons: Vec<String>,
    pub music_pressure: String,
    pub music_cap: Option<u32>,
    pub measured_batch: Option<MeasuredBatch>,
    pub global: Scope,
    pub account: Scope,
    pub connection: Scope,
    pub dc: Scope,
}

impl Observation {
    pub(super) fn new(decision: Decision, config: &TusProtocol) -> Self {
        let scope = |configured| Scope {
            configured,
            granted: None,
        };
        let mut reasons: Vec<String> = decision.reasons.into_iter().map(str::to_owned).collect();
        if decision.requested.get() as usize > MAX_BATCH {
            reasons.push("batch_cap".into());
        }
        Self {
            requested: decision.requested.get(),
            worker_cap: decision.worker_cap,
            effective: 0,
            adaptive_target: decision.adaptive_target,
            reasons,
            music_pressure: decision.music_pressure.into(),
            music_cap: decision.music_cap,
            measured_batch: None,
            global: scope(config.global_parallel_parts),
            account: scope(config.account_parallel_parts),
            connection: scope(config.connection_parallel_parts),
            dc: scope(config.dc_parallel_parts),
        }
    }

    pub(super) fn grant(&mut self, name: &'static str, wanted: usize, granted: usize) {
        let scope = match name {
            "connection" => &mut self.connection,
            "account" => &mut self.account,
            "dc" => &mut self.dc,
            "global" => &mut self.global,
            _ => unreachable!(),
        };
        scope.granted = Some(granted as u32);
        if granted < wanted {
            self.reasons.push(format!("{name}_capacity"));
        }
    }

    pub(super) fn admitted(&mut self, granted: usize, actual: usize) {
        self.effective = actual as u32;
        if actual < granted && !self.reasons.iter().any(|r| r == "ready_parts_or_window") {
            self.reasons.push("ready_parts_or_window".into());
        }
    }

    pub(super) fn measured(&mut self, acknowledged_bytes: u64, elapsed: Duration) {
        let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX).max(1);
        self.measured_batch = Some(MeasuredBatch {
            acknowledged_bytes,
            elapsed_ms,
            bytes_per_second: acknowledged_bytes.saturating_mul(1000) / elapsed_ms,
        });
    }
}

// Read the fence before permit acquisition; a stale waiter cannot overwrite a newer batch.
pub(super) async fn checkpoint(user: i64, id: UploadId) -> Option<(i64, i64)> {
    if !laravel::config().section::<TusProtocol>().concurrency_monitoring {
        return None;
    }
    let id = id.get();
    let row = laravel::task::timeout(OBSERVATION_TIMEOUT, async {
        db::query!("SELECT generation,fence FROM upload_transfers WHERE id={id} AND user_id={user}")
            .select_one()
            .await
    })
    .await
    .ok()?
    .ok()??;
    Some((row.try_get("generation").ok()?, row.try_get("fence").ok()?))
}

pub(super) async fn waiting(user: i64, id: UploadId, checkpoint: Option<(i64, i64)>, value: &Observation) {
    if !laravel::config().section::<TusProtocol>().concurrency_monitoring {
        return;
    }
    let Some((generation, fence)) = checkpoint else {
        return;
    };
    let id = id.get();
    let Ok(payload) = serde_json::to_string(value) else {
        return;
    };
    let result = laravel::task::timeout(OBSERVATION_TIMEOUT, async {
        db::query!(
            "UPDATE upload_transfers SET concurrency_observation=CAST({payload} AS jsonb),
        concurrency_observed_at=clock_timestamp(),concurrency_generation={generation},concurrency_fence={fence}
        WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence}
        AND lease_owner IS NULL AND state IN ('queued','transferring','retry_waiting')"
        )
        .update()
        .await
    })
    .await;
    if !matches!(result, Ok(Ok(_))) {
        tracing::debug!("Upload concurrency observation unavailable");
    }
}

pub(super) async fn leased(lease: &UploadLease, value: &Observation) {
    if !laravel::config().section::<TusProtocol>().concurrency_monitoring {
        return;
    }
    let id = lease.id.get();
    let user = lease.user_id;
    let generation = lease.generation.get() as i64;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    let Ok(payload) = serde_json::to_string(value) else {
        return;
    };
    let result = laravel::task::timeout(OBSERVATION_TIMEOUT, async {
        db::query!(
            "UPDATE upload_transfers SET concurrency_observation=CAST({payload} AS jsonb),
        concurrency_observed_at=clock_timestamp(),concurrency_generation={generation},concurrency_fence={fence}
        WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence}
        AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='transferring'"
        )
        .update()
        .await
    })
    .await;
    if !matches!(result, Ok(Ok(_))) {
        tracing::debug!("Upload concurrency observation unavailable");
    }
}
