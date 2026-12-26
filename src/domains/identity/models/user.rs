use laravel::auth::{Authenticatable, MustVerifyEmail, RememberToken, policy};
use laravel::db::Condition;
use laravel::hash::PasswordHash;
use laravel::model::{BelongsTo, BelongsToMany, Faker, HasMany, HasOne, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::directory::Directory;
use crate::domains::catalog::models::file::File;
use crate::domains::discovery::models::ai::AiUserPreference;
use crate::domains::discovery::models::saved_search::SavedFileSearch;
use crate::domains::discovery::models::tag::DiscoveryTag;
use crate::domains::identity::models::api_token::ApiPersonalToken;
use crate::domains::identity::models::plan::{UserLimitOverride, UserPlan};
use crate::domains::identity::models::security::{
    AccountAdministrator, AccountGoogleIdentity, AccountPasskey, AccountTelegramIdentity, AccountTotpFactor,
};
use crate::domains::identity::models::webhook::WebhookSubscription;
use crate::domains::media::models::library::{MediaChat, MediaTrack};
use crate::domains::media::models::playlist::{MediaPlaylist, MediaPlaylistMember};
use crate::domains::networking::models::proxy::TelegramProxy;
use crate::domains::protection::models::device::ProtectionDevice;
use crate::domains::sharing::models::file_request::SharingFileRequest;
use crate::domains::sharing::models::link::SharingLink;
use crate::domains::sharing::models::workspace::{SharingWorkspace, SharingWorkspaceMember};
use crate::domains::storage::models::mesh::MeshDevice;
use crate::domains::storage::models::policy::{StoragePool, StorageProviderPreference, StorageQuotaLimit};
use crate::domains::storage::models::s3::S3StorageConnection;
use crate::domains::storage::models::storage_object::StorageObject;
use crate::domains::telegram::models::session::{TelegramDrive, TelegramSession};
use crate::domains::transfers::models::transfer::UploadTransfer;

#[model]
#[derive(Authenticatable, MustVerifyEmail)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub suspended_at: Option<Timestamp>,
    pub suspended_reason: Option<String>,
    pub plan_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub plan: BelongsTo<Option<UserPlan>>,
    #[has_one]
    pub limit_override: HasOne<Option<UserLimitOverride>>,
    #[has_one]
    pub administrator: HasOne<Option<AccountAdministrator>>,
    #[has_one]
    pub google_identity: HasOne<Option<AccountGoogleIdentity>>,
    #[has_one]
    pub telegram_identity: HasOne<Option<AccountTelegramIdentity>>,
    #[has_one]
    pub totp_factor: HasOne<Option<AccountTotpFactor>>,
    #[has_many]
    pub passkeys: HasMany<AccountPasskey>,
    #[has_many]
    pub api_tokens: HasMany<ApiPersonalToken>,
    #[has_many]
    pub webhook_subscriptions: HasMany<WebhookSubscription>,
    #[has_many]
    pub directories: HasMany<Directory>,
    #[has_many]
    pub files: HasMany<File>,
    #[has_many]
    pub storage_objects: HasMany<StorageObject>,
    #[has_many]
    pub tags: HasMany<DiscoveryTag>,
    #[has_many]
    pub saved_searches: HasMany<SavedFileSearch>,
    #[has_one]
    pub ai_preferences: HasOne<Option<AiUserPreference>>,
    #[has_many]
    pub protection_devices: HasMany<ProtectionDevice>,
    #[has_many(foreign_key = "owner_id")]
    pub share_links: HasMany<SharingLink>,
    #[has_many(foreign_key = "owner_id")]
    pub file_requests: HasMany<SharingFileRequest>,
    #[has_many(foreign_key = "owner_id")]
    pub owned_workspaces: HasMany<SharingWorkspace>,
    #[belongs_to_many(foreign_join_key = "user_id", related_join_key = "workspace_id")]
    pub workspaces: BelongsToMany<SharingWorkspace, SharingWorkspaceMember>,
    #[has_many]
    pub media_chats: HasMany<MediaChat>,
    #[has_many]
    pub media_tracks: HasMany<MediaTrack>,
    #[has_many(foreign_key = "owner_id")]
    pub owned_playlists: HasMany<MediaPlaylist>,
    #[belongs_to_many(foreign_join_key = "user_id", related_join_key = "playlist_id")]
    pub collaborative_playlists: BelongsToMany<MediaPlaylist, MediaPlaylistMember>,
    #[has_many]
    pub proxies: HasMany<TelegramProxy>,
    #[has_many]
    pub telegram_sessions: HasMany<TelegramSession>,
    #[has_many]
    pub telegram_drives: HasMany<TelegramDrive>,
    #[has_many]
    pub s3_connections: HasMany<S3StorageConnection>,
    #[has_many]
    pub mesh_devices: HasMany<MeshDevice>,
    #[has_many]
    pub storage_pools: HasMany<StoragePool>,
    #[has_many]
    pub upload_transfers: HasMany<UploadTransfer>,
    #[has_one]
    pub quota_limit: HasOne<Option<StorageQuotaLimit>>,
    #[has_one]
    pub storage_provider_preference: HasOne<Option<StorageProviderPreference>>,
}

impl User {
    pub fn active() -> Condition {
        User::suspended_at.is_null()
    }

    pub fn verified() -> Condition {
        User::email_verified_at.is_not_null()
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}

impl From<&User> for laravel::mail::Address {
    fn from(user: &User) -> Self {
        Self::new(&user.email).with_name(&user.name)
    }
}

impl laravel::notification::ReceivesMail for User {
    fn mail_address(&self) -> Option<laravel::mail::Address> {
        let email = self.email.trim();
        (!email.is_empty()).then(|| laravel::mail::Address::new(email).with_name(&self.name))
    }
}

impl laravel::notification::Receives<crate::notifications::TelegramSystemChannel> for User {
    fn route(&self) -> Option<u64> {
        Some(self.id)
    }
}

impl laravel::notification::Receives<crate::notifications::DatabaseAlertChannel> for User {
    fn route(&self) -> Option<u64> {
        Some(self.id)
    }
}

pub struct UserPolicy;

#[policy]
impl UserPolicy {
    pub fn view(user: &User, target: &User) -> bool {
        user.id == target.id
    }

    pub async fn administer(user: &User, target: &User) -> laravel::Result<bool> {
        if user.email_verified_at.is_none() || user.id == target.id {
            return Ok(false);
        }
        AccountAdministrator::query()
            .filter(AccountAdministrator::user_id.eq(user.id))
            .exists()
            .await
    }
}
