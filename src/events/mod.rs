use laravel::event::Event;

#[derive(Event)]
pub struct TransferMaintenanceCompleted {
    pub expired: u64,
    pub pruned: u64,
    pub retired: u64,
}

#[derive(Clone, Debug, Event)]
pub struct SecurityAuditRecorded {
    pub actor_user_id: Option<i64>,
    pub target_user_id: Option<i64>,
    pub event_type: String,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheInvalidationScope {
    Tags { owner: i64 },
    SavedSearches { owner: i64 },
    MediaChats { owner: i64 },
    MusicStats { owner: i64 },
    StorageCapabilities { owner: i64 },
    CatalogEpoch { owner: i64 },
    AdminDashboard,
}

#[derive(Clone, Copy, Debug, Event)]
pub struct CacheInvalidationRequested {
    pub scope: CacheInvalidationScope,
}

#[derive(Clone, Debug, Event)]
pub struct WebhookDeliveryEnqueued {
    pub delivery_id: i64,
    pub subscription_id: i64,
    pub user_id: u64,
    pub event_type: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferLifecycleStage {
    Completed,
    Cancelled,
}

impl TransferLifecycleStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, Event)]
pub struct TransferLifecycleTransitioned {
    pub transfer_id: i64,
    pub user_id: i64,
    pub stage: TransferLifecycleStage,
    pub bytes: Option<i64>,
}

#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "transfers.{transfer_id}", private = "users.{user_id}"))]
pub struct TransferUpdated {
    pub transfer_id: i64,
    pub user_id: i64,
    pub stage: String,
    pub bytes: Option<i64>,
    pub revision: i64,
}

#[derive(Clone, Debug, Event)]
#[event(broadcast(presence = "workspaces.{workspace_id}"))]
pub struct WorkspaceActivityCreated {
    pub workspace_id: i64,
    pub activity_id: i64,
    pub actor_user_id: u64,
    pub action: String,
    pub summary: String,
}

#[derive(Clone, Debug, Event)]
#[event(broadcast(private = "users.{user_id}"))]
pub struct StorageNetworkUpdated {
    pub user_id: i64,
    pub provider: String,
    pub action: String,
    pub resource_id: i64,
}
