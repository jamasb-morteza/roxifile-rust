use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::Enum;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::identity::models::user::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProbeSource {
    Manual,
    Scheduled,
    Legacy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProbeMode {
    Basic,
    Extended,
    Legacy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProbeRunState {
    Running,
    Completed,
    Interrupted,
    Superseded,
    ConfigurationError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProbeResult {
    Reachable,
    Unreachable,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProbeOutcome {
    Ok,
    Failed,
    Timeout,
    Skipped,
    AuthRejected,
}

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

impl TelegramProxy {
    pub fn active() -> Condition {
        TelegramProxy::enabled.eq(true)
    }

    pub fn scheduled_active() -> Condition {
        TelegramProxy::enabled.eq(true) & TelegramProxy::scheduled.eq(true)
    }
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

#[factory(TelegramProxy)]
pub struct TelegramProxyFactory;

impl TelegramProxyFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TelegramProxy> {
        create!(TelegramProxy {
            user: User::factory(),
            name: format!("Proxy {}", fake.unique().number::<u32>(1..999_999)),
            encrypted_route: "enc-socks5-factory-route",
        })
    }

    pub fn disabled(self) -> Self {
        self.state(|proxy, _| proxy.enabled(false))
    }
}

#[model(table = "telegram_proxy_probe_runs")]
pub struct TelegramProxyProbeRun {
    #[key]
    pub token: Uuid,
    pub proxy_id: i64,
    pub user_id: u64,
    pub revision: i64,
    pub source: ProxyProbeSource,
    pub mode: ProxyProbeMode,
    pub state: ProxyProbeRunState,
    pub result: Option<ProxyProbeResult>,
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
    pub outcome: ProxyProbeOutcome,
    pub http_status: Option<i16>,
    pub answer_count: Option<i32>,
    pub out_segments: Option<i64>,
    pub retransmitted_segments: Option<i64>,

    #[belongs_to(foreign_key = "proxy_id")]
    pub proxy: BelongsTo<TelegramProxy>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
