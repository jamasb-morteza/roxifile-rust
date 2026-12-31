use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::{
    BillingConfig, ClientDownloads, GoogleOneTapConfig, LocalVolumeStorage, MaintenanceQueue, MeshSecurity,
    ResourceBudgets, SpoolStorage, StorageQuota, TelegramAuth, TelegramLogin, TelegramSystemMessaging, TusProtocol,
};
use crate::http::middleware::{HandleInertiaRequests, request_correlation_id};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(|config, env| {
            config.set(BillingConfig::from_env(env));
            config.set(SpoolStorage::from_env(env));
            config.set(LocalVolumeStorage::from_env(env));
            config.set(StorageQuota::from_env(env));
            config.set(TusProtocol::from_env(env));
            config.set(TelegramLogin::from_env(env));
            config.set(TelegramAuth::from_env(env));
            config.set(TelegramSystemMessaging::from_env(env));
            config.set(GoogleOneTapConfig::from_env(env));
            config.set(MaintenanceQueue::from_env(env));
            config.set(MeshSecurity::from_env(env));
            config.set(ClientDownloads::from_env(env));
            config.set(ResourceBudgets::from_env(env));
        })
        .with_ticks(|ticks, _| {
            use laravel::time::ToSpan;
            ticks
                .every(60.seconds(), crate::listeners::flush_transfer_maintenance_metrics)
                .name("transfer-maintenance-metrics")
                .when(|host| host.is_worker())
                .run_on_shutdown();
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["token", "code", "state"]);
            errors.respond(crate::domains::identity::http::handlers::account::preserve_protocol_unauthorized);
        })
        .with_middleware(|middleware, config| {
            // TLS termination may be trusted only at explicitly configured proxy IPs.
            if let Some(security) = config.get::<MeshSecurity>() {
                let raw = &security.trusted_proxy_ips;
                let proxies: Vec<_> = raw.split(',').map(str::trim).filter(|v| !v.is_empty()).collect();
                if !proxies.is_empty() && proxies.iter().all(|v| v.parse::<std::net::IpAddr>().is_ok()) {
                    middleware.trust_proxies(proxies);
                } else if !raw.trim().is_empty() {
                    tracing::warn!("Invalid ROXIFILE_TRUSTED_PROXY_IPS; no explicit proxies trusted.");
                }
            }
            middleware
                .web(|web| {
                    web.append(request_correlation_id)
                        .append(inertia::middleware(HandleInertiaRequests));
                })
                .api(|api| {
                    api.append(request_correlation_id);
                });
        })
}

pub fn create() -> Application {
    configure().create()
}
