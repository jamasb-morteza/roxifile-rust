use serde::Serialize;

#[derive(Serialize)]
pub(in crate::domains::transfers) struct UploadStatus {
    pub(in crate::domains::transfers) id: String,
    pub(in crate::domains::transfers) name: String,
    pub(in crate::domains::transfers) protected: bool,
    pub(in crate::domains::transfers) metadata_protected: bool,
    pub(in crate::domains::transfers) fingerprint: Option<String>,
    pub(in crate::domains::transfers) client_id: Option<String>,
    pub(in crate::domains::transfers) state: String,
    pub(in crate::domains::transfers) total_bytes: String,
    pub(in crate::domains::transfers) ingress_bytes: String,
    pub(in crate::domains::transfers) confirmed_bytes: String,
    pub(in crate::domains::transfers) verified: bool,
    pub(in crate::domains::transfers) terminated: bool,
    pub(in crate::domains::transfers) expired: bool,
    pub(in crate::domains::transfers) configured_concurrency: i32,
    pub(in crate::domains::transfers) concurrency:
        Option<crate::domains::transfers::durable::pipeline::monitoring::Observation>,
    pub(in crate::domains::transfers) concurrency_age_seconds: Option<i64>,
    pub(in crate::domains::transfers) retry_seconds: Option<i64>,
    pub(in crate::domains::transfers) retry_remaining_ms: Option<i64>,
    pub(in crate::domains::transfers) flood_remaining_ms: Option<i64>,
    pub(in crate::domains::transfers) retry_class: Option<String>,
    pub(in crate::domains::transfers) manual_retry_token: Option<String>,
    pub(in crate::domains::transfers) authentication_required: bool,
    pub(in crate::domains::transfers) dc_migration_required: bool,
    pub(in crate::domains::transfers) invalid_session: bool,
    pub(in crate::domains::transfers) active_part_claims: i64,
    pub(in crate::domains::transfers) directory: Option<String>,
}

#[derive(Serialize)]
pub(in crate::domains::transfers) struct DownloadStatus {
    pub(in crate::domains::transfers) concurrency:
        Option<crate::domains::transfers::durable::spool::download_monitoring::DownloadObservation>,
    pub(in crate::domains::transfers) concurrency_age_seconds: Option<i64>,
    pub(in crate::domains::transfers) object_id: String,
    pub(in crate::domains::transfers) file_id: Option<String>,
    pub(in crate::domains::transfers) name: String,
    pub(in crate::domains::transfers) total_bytes: String,
    pub(in crate::domains::transfers) confirmed_bytes: String,
    pub(in crate::domains::transfers) retry_seconds: Option<i64>,
    pub(in crate::domains::transfers) retry_remaining_ms: Option<i64>,
    pub(in crate::domains::transfers) flood_remaining_ms: Option<i64>,
    pub(in crate::domains::transfers) authentication_required: bool,
    pub(in crate::domains::transfers) dc_migration_required: bool,
    pub(in crate::domains::transfers) invalid_session: bool,
    pub(in crate::domains::transfers) state: String,
}

#[derive(Serialize)]
pub(in crate::domains::transfers) struct TransferStatus {
    pub(in crate::domains::transfers) owner: String,
    pub(in crate::domains::transfers) connections: Vec<String>,
    pub(in crate::domains::transfers) uploads: Vec<UploadStatus>,
    pub(in crate::domains::transfers) downloads: Vec<DownloadStatus>,
    pub(in crate::domains::transfers) truncated: bool,
}
