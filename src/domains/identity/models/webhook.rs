use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "webhook_subscriptions")]
pub struct WebhookSubscription {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub target_url: String,
    pub events: serde_json::Value,
    #[serde(skip)]
    pub signing_secret: String,
    #[default]
    pub enabled: bool,
    #[default]
    pub max_retries: i16,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "subscription_id")]
    pub deliveries: HasMany<WebhookDelivery>,
}

pub struct WebhookSubscriptionPolicy;

#[policy]
impl WebhookSubscriptionPolicy {
    pub fn view(user: &User, subscription: &WebhookSubscription) -> bool {
        user.id == subscription.user_id
    }

    pub fn update(user: &User, subscription: &WebhookSubscription) -> bool {
        user.id == subscription.user_id
    }

    pub fn delete(user: &User, subscription: &WebhookSubscription) -> bool {
        user.id == subscription.user_id
    }
}

#[model(table = "webhook_deliveries")]
pub struct WebhookDelivery {
    pub id: i64,
    pub subscription_id: i64,
    pub user_id: u64,
    pub event_type: String,
    pub payload: serde_json::Value,
    #[serde(skip)]
    pub signature: String,
    pub timestamp_unix: i64,
    #[default]
    pub status: String,
    #[default]
    pub attempts: i16,
    pub last_http_status: Option<i16>,
    pub next_retry_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub payload_raw: Option<String>,

    #[belongs_to]
    pub subscription: BelongsTo<WebhookSubscription>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
