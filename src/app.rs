use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::{
    GoogleOneTapConfig, MaintenanceQueue, SpoolStorage, StorageQuota, TelegramAuth, TelegramLogin,
    TelegramSystemMessaging, TusProtocol,
};
use crate::http::middleware::{HandleInertiaRequests, example_middleware, request_correlation_id};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(|config, env| {
            config.set(SpoolStorage::from_env(env));
            config.set(StorageQuota::from_env(env));
            config.set(TusProtocol::from_env(env));
            config.set(TelegramLogin::from_env(env));
            config.set(TelegramAuth::from_env(env));
            config.set(TelegramSystemMessaging::from_env(env));
            config.set(GoogleOneTapConfig::from_env(env));
            config.set(MaintenanceQueue::from_env(env));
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
        .with_middleware(|middleware, _| {
            middleware
                .web(|web| {
                    web.append(request_correlation_id)
                        .append(inertia::middleware(HandleInertiaRequests))
                        .append(example_middleware);
                })
                .api(|api| {
                    api.append(request_correlation_id);
                });
        })
}

pub fn create() -> Application {
    configure().create()
}
