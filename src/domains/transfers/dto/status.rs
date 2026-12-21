use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct UploadStatus {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) protected: bool,
    pub(crate) metadata_protected: bool,
    pub(crate) fingerprint: Option<String>,
    pub(crate) client_id: Option<String>,
    pub(crate) state: String,
    pub(crate) total_bytes: String,
    pub(crate) ingress_bytes: String,
    pub(crate) confirmed_bytes: String,
    pub(crate) verified: bool,
    pub(crate) terminated: bool,
    pub(crate) expired: bool,
    pub(crate) configured_concurrency: i32,
    pub(crate) concurrency: Option<crate::domains::transfers::durable::pipeline::monitoring::Observation>,
    pub(crate) concurrency_age_seconds: Option<i64>,
    pub(crate) retry_seconds: Option<i64>,
    pub(crate) retry_remaining_ms: Option<i64>,
    pub(crate) flood_remaining_ms: Option<i64>,
    pub(crate) retry_class: Option<String>,
    pub(crate) manual_retry_token: Option<String>,
    pub(crate) authentication_required: bool,
    pub(crate) dc_migration_required: bool,
    pub(crate) invalid_session: bool,
    pub(crate) active_part_claims: i64,
    pub(crate) directory: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct DownloadStatus {
    pub(crate) concurrency: Option<crate::domains::transfers::durable::spool::download_monitoring::DownloadObservation>,
    pub(crate) concurrency_age_seconds: Option<i64>,
    pub(crate) object_id: String,
    pub(crate) file_id: Option<String>,
    pub(crate) name: String,
    pub(crate) total_bytes: String,
    pub(crate) confirmed_bytes: String,
    pub(crate) retry_seconds: Option<i64>,
    pub(crate) retry_remaining_ms: Option<i64>,
    pub(crate) flood_remaining_ms: Option<i64>,
    pub(crate) authentication_required: bool,
    pub(crate) dc_migration_required: bool,
    pub(crate) invalid_session: bool,
    pub(crate) state: String,
}

#[derive(Serialize)]
pub(crate) struct TransferDriveOption {
    pub(crate) id: String,
    pub(crate) session_id: String,
    pub(crate) label: String,
    pub(crate) account_label: String,
    pub(crate) destination_kind: String,
    pub(crate) destination_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) recipient_id: Option<String>,
    pub(crate) is_default: bool,
}

#[derive(Serialize)]
pub(crate) struct TransferStatus {
    pub(crate) owner: String,
    pub(crate) managed_drive: Option<crate::domains::telegram::actions::managed_uploads::ManagedDriveOption>,
    pub(crate) managed_drives: Vec<crate::domains::telegram::actions::managed_uploads::ManagedDriveOption>,
    pub(crate) connections: Vec<String>,
    pub(crate) drives: Vec<TransferDriveOption>,
    pub(crate) uploads: Vec<UploadStatus>,
    pub(crate) downloads: Vec<DownloadStatus>,
    pub(crate) truncated: bool,
}
