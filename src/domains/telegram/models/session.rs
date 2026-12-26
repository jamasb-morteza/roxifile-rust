use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, BelongsToMany, Faker, HasMany, HasOne, IntoCreate, create, factory, join_row, model};
use laravel::prelude::Enum;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;
use crate::domains::networking::models::proxy::TelegramProxy;
use crate::domains::telegram::models::managed::ManagedTelegramAccount;
use crate::domains::transfers::models::transfer::UploadTransfer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramSessionKind {
    Personal,
    Bot,
}

impl TelegramSessionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Bot => "bot",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramSessionState {
    Pending,
    Authorized,
    Invalidated,
}

impl TelegramSessionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Authorized => "authorized",
            Self::Invalidated => "invalidated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramCircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramRouteMode {
    Proxy,
    Direct,
    External,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramDestinationKind {
    SavedMessages,
    Channel,
    Group,
    PrivateChat,
    BotChat,
}

impl TelegramDestinationKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SavedMessages => "saved_messages",
            Self::Channel => "channel",
            Self::Group => "group",
            Self::PrivateChat => "private_chat",
            Self::BotChat => "bot_chat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramEventSeverity {
    Info,
    Warning,
    Error,
}

impl TelegramEventSeverity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TelegramGrantKind {
    Shared,
    Invite,
}

#[model(table = "telegram_sessions")]
pub struct TelegramSession {
    pub id: i64,
    pub user_id: u64,
    pub kind: TelegramSessionKind,
    #[default]
    pub state: TelegramSessionState,
    pub telegram_account_id: Option<i64>,
    #[serde(skip)]
    pub encrypted_snapshot: Option<String>,
    #[serde(skip)]
    pub owner_token: Option<Uuid>,
    #[default]
    pub fence: i64,
    pub acquired_at: Option<Timestamp>,
    pub verified_home_dc: Option<i32>,
    pub proxy_id: Option<i64>,
    pub last_heartbeat_at: Option<Timestamp>,
    #[serde(skip)]
    pub owner_guard_identity: Option<String>,
    pub flood_until: Option<Timestamp>,
    pub authentication_required_at: Option<Timestamp>,
    pub invalid_session_at: Option<Timestamp>,
    pub dc_migration_required_at: Option<Timestamp>,
    pub migration_target_dc: Option<i32>,
    pub protected_upload_mode: Option<String>,
    #[default]
    pub label: String,
    #[default]
    pub is_default: bool,
    #[default]
    pub destination_kind: TelegramDestinationKind,
    pub destination_chat_id: Option<i64>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<i64>,
    pub max_upload_bytes: Option<i64>,
    #[default]
    pub shared_enabled: bool,
    #[default]
    pub circuit_state: TelegramCircuitState,
    #[default]
    pub circuit_failure_count: i32,
    pub circuit_opened_at: Option<Timestamp>,
    pub cooldown_until: Option<Timestamp>,
    pub cooldown_reason: Option<String>,
    #[serde(skip)]
    pub circuit_probe_token: Option<Uuid>,
    pub circuit_probe_expires_at: Option<Timestamp>,
    #[default]
    pub circuit_transitions_total: i64,
    #[default]
    pub proxy_failure_limit: i16,
    pub route_mode: Option<TelegramRouteMode>,
    // `active_proxy_ids` is a PostgreSQL ARRAY column, unsupported by laravel-rust 0.4.0 Decode.
    #[serde(skip)]
    pub verified_phone_tag: Option<String>,
    pub account_display_name: Option<String>,
    pub account_username: Option<String>,
    pub masked_phone: Option<String>,
    pub first_connected_at: Option<Timestamp>,
    pub last_authorized_at: Option<Timestamp>,
    pub disconnected_at: Option<Timestamp>,
    pub disconnect_reason_code: Option<String>,
    pub disconnect_reason_detail: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub proxy: BelongsTo<Option<TelegramProxy>>,
    #[has_many(foreign_key = "session_id")]
    pub drives: HasMany<TelegramDrive>,
    #[has_many(foreign_key = "session_id")]
    pub events: HasMany<TelegramConnectionEvent>,
    #[has_many(foreign_key = "session_id")]
    pub grants: HasMany<TelegramConnectionGrant>,
    #[has_many(foreign_key = "session_id")]
    pub invites: HasMany<TelegramConnectionInvite>,
    #[has_many(foreign_key = "session_id")]
    pub chat_documents: HasMany<TelegramChatDocument>,
    #[has_many(foreign_key = "session_id")]
    pub upload_bindings: HasMany<TelegramUploadBinding>,
    #[has_one(foreign_key = "session_id")]
    pub managed_account: HasOne<Option<ManagedTelegramAccount>>,
    #[belongs_to_many(foreign_join_key = "session_id", related_join_key = "proxy_id")]
    pub fallback_proxies: BelongsToMany<TelegramProxy, TelegramSessionProxyFallback>,
}

impl TelegramSession {
    pub fn active() -> Condition {
        TelegramSession::state.ne(TelegramSessionState::Invalidated)
    }

    pub fn authorized() -> Condition {
        TelegramSession::state.eq(TelegramSessionState::Authorized)
    }

    pub fn personal() -> Condition {
        TelegramSession::kind.eq(TelegramSessionKind::Personal)
    }

    pub fn bot() -> Condition {
        TelegramSession::kind.eq(TelegramSessionKind::Bot)
    }
}

#[join_row(table = "telegram_session_proxy_fallbacks")]
pub struct TelegramSessionProxyFallback {
    pub user_id: u64,
    pub position: i16,
}

pub struct TelegramSessionPolicy;

#[policy]
impl TelegramSessionPolicy {
    pub fn view(user: &User, session: &TelegramSession) -> bool {
        user.id == session.user_id
    }

    pub fn update(user: &User, session: &TelegramSession) -> bool {
        user.id == session.user_id
    }

    pub fn delete(user: &User, session: &TelegramSession) -> bool {
        user.id == session.user_id
    }
}

#[factory(TelegramSession)]
pub struct TelegramSessionFactory;

impl TelegramSessionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TelegramSession> {
        create!(TelegramSession {
            user: User::factory(),
            kind: TelegramSessionKind::Personal,
            label: format!("Telegram {}", fake.unique().number::<u32>(1..999_999)),
        })
    }

    pub fn authorized(self) -> Self {
        self.state(|session, fake| {
            let account_id = i64::from(fake.unique().number::<u32>(10_000..999_999));
            session
                .state(TelegramSessionState::Authorized)
                .telegram_account_id(account_id)
                .encrypted_snapshot("enc-factory-snapshot")
                .verified_home_dc(4)
                .first_connected_at(laravel::now())
                .last_authorized_at(laravel::now())
        })
    }

    pub fn bot(self) -> Self {
        self.state(|session, _| session.kind(TelegramSessionKind::Bot))
    }
}

#[model(table = "telegram_drives")]
pub struct TelegramDrive {
    pub id: i64,
    pub session_id: i64,
    pub user_id: u64,
    #[default]
    pub label: String,
    pub destination_kind: TelegramDestinationKind,
    pub destination_chat_id: Option<i64>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<i64>,
    pub max_upload_bytes: Option<i64>,
    #[default]
    pub is_default: bool,
    pub confirmed_sender_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl TelegramDrive {
    pub fn defaults() -> Condition {
        TelegramDrive::is_default.eq(true)
    }

    pub fn channels() -> Condition {
        TelegramDrive::destination_kind.eq(TelegramDestinationKind::Channel)
    }
}

pub struct TelegramDrivePolicy;

#[policy]
impl TelegramDrivePolicy {
    pub fn view(user: &User, drive: &TelegramDrive) -> bool {
        user.id == drive.user_id
    }

    pub fn update(user: &User, drive: &TelegramDrive) -> bool {
        user.id == drive.user_id
    }

    pub fn delete(user: &User, drive: &TelegramDrive) -> bool {
        user.id == drive.user_id
    }
}

#[factory(TelegramDrive)]
pub struct TelegramDriveFactory;

impl TelegramDriveFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TelegramDrive> {
        create!(TelegramDrive {
            session: TelegramSession::factory(),
            user: User::factory(),
            label: format!("Drive {}", fake.unique().number::<u32>(1..999_999)),
            destination_kind: TelegramDestinationKind::SavedMessages,
        })
    }
}

#[model(table = "telegram_connection_events")]
pub struct TelegramConnectionEvent {
    pub id: i64,
    pub session_id: i64,
    pub user_id: u64,
    pub event_kind: String,
    #[default]
    pub severity: TelegramEventSeverity,
    pub reason_code: Option<String>,
    pub summary: String,
    #[default]
    pub metadata: serde_json::Value,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "telegram_connection_grants")]
pub struct TelegramConnectionGrant {
    pub id: i64,
    pub session_id: i64,
    pub owner_user_id: u64,
    pub grantee_user_id: u64,
    pub grant_kind: TelegramGrantKind,
    pub quota_bytes: Option<i64>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "grantee_user_id")]
    pub grantee: BelongsTo<User>,
}

impl TelegramConnectionGrant {
    pub fn active() -> Condition {
        TelegramConnectionGrant::revoked_at.is_null()
    }
}

#[model(table = "telegram_connection_invites")]
pub struct TelegramConnectionInvite {
    pub id: i64,
    pub session_id: i64,
    pub owner_user_id: u64,
    pub invited_email: String,
    #[serde(skip)]
    pub token_hash: String,
    pub quota_bytes: Option<i64>,
    pub accepted_by_user_id: Option<u64>,
    pub accepted_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "accepted_by_user_id")]
    pub accepted_by: BelongsTo<Option<User>>,
}

impl TelegramConnectionInvite {
    pub fn active() -> Condition {
        TelegramConnectionInvite::revoked_at.is_null()
            & TelegramConnectionInvite::accepted_at.is_null()
            & TelegramConnectionInvite::expires_at.is_future()
    }
}

#[model(table = "telegram_chat_documents")]
pub struct TelegramChatDocument {
    pub id: i64,
    pub user_id: u64,
    pub session_id: i64,
    pub peer_kind: String,
    pub external_chat_id: String,
    #[default]
    pub chat_title: String,
    pub message_id: i32,
    pub document_id: i64,
    #[default]
    #[serde(skip)]
    pub access_hash: i64,
    #[default]
    pub dc_id: i32,
    #[default]
    #[serde(skip)]
    pub file_reference: Vec<u8>,
    pub file_reference_refreshed_at: Option<Timestamp>,
    pub filename: String,
    #[default]
    pub mime_type: String,
    #[default]
    pub size_bytes: i64,
    #[default]
    pub media_kind: String,
    #[default]
    pub title: String,
    #[default]
    pub artist: String,
    #[default]
    pub album: String,
    #[default]
    pub duration_seconds: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub message_date: Option<Timestamp>,
    #[default]
    pub caption: String,
    pub imported_file_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to(foreign_key = "imported_file_id")]
    pub imported_file: BelongsTo<Option<File>>,
}

#[model(table = "telegram_upload_bindings")]
pub struct TelegramUploadBinding {
    #[key]
    pub transfer_id: i64,
    pub user_id: u64,
    pub session_id: i64,
    pub account_id: i64,
    pub dc_id: i32,
    #[default]
    pub destination: String,
    pub destination_chat_id: Option<i64>,
    pub drive_id: Option<i64>,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "transfer_id")]
    pub transfer: BelongsTo<UploadTransfer>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
}
