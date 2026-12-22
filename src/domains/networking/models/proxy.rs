use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "telegram_proxies")]
pub struct TelegramProxy {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    #[serde(skip)]
    pub encrypted_route: String,
    #[default]
    pub revision: i64,
    #[default]
    pub enabled: bool,
    #[default]
    pub scheduled: bool,
    #[default]
    pub next_probe_at: Timestamp,
    pub probe_token: Option<Uuid>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "proxy_id")]
    pub probe_runs: HasMany<TelegramProxyProbeRun>,
    #[has_many(foreign_key = "proxy_id")]
    pub probes: HasMany<TelegramProxyProbe>,
}

pub struct TelegramProxyPolicy;

#[policy]
impl TelegramProxyPolicy {
    pub fn view(user: &User, proxy: &TelegramProxy) -> bool {
        user.id == proxy.user_id
    }

    pub fn update(user: &User, proxy: &TelegramProxy) -> bool {
        user.id == proxy.user_id
    }

    pub fn delete(user: &User, proxy: &TelegramProxy) -> bool {
        user.id == proxy.user_id
    }
}

#[model(table = "telegram_proxy_probe_runs")]
pub struct TelegramProxyProbeRun {
    #[key]
    pub token: Uuid,
    pub proxy_id: i64,
    pub user_id: u64,
    pub revision: i64,
    pub source: String,
    pub mode: String,
    pub state: String,
    pub result: Option<String>,
    pub failure_layer: Option<String>,
    pub failure_code: Option<String>,
    pub started_at: Timestamp,
    pub deadline_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub duration_ms: Option<i64>,

    #[belongs_to(foreign_key = "proxy_id")]
    pub proxy: BelongsTo<TelegramProxy>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "telegram_proxy_probes")]
pub struct TelegramProxyProbe {
    pub id: i64,
    pub proxy_id: i64,
    pub user_id: u64,
    pub revision: i64,
    pub probe_token: Uuid,
    pub started_at: Timestamp,
    #[default]
    pub finished_at: Timestamp,
    pub duration_ms: i64,
    pub layer: String,
    pub outcome: String,
    pub http_status: Option<i16>,
    pub answer_count: Option<i32>,
    pub out_segments: Option<i64>,
    pub retransmitted_segments: Option<i64>,

    #[belongs_to(foreign_key = "proxy_id")]
    pub proxy: BelongsTo<TelegramProxy>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
