use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;
use serde_json::json;

use crate::domains::discovery::http::handlers::ai as ai_api;
use crate::domains::identity::http::handlers::{api_v1, mcp as mcp_api};
use crate::domains::storage::http::handlers::{mesh as mesh_api, mesh_telegram};
use crate::http::handlers::readiness;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route.get("/ready", readiness::show);

    route
        .post(
            "/webhooks/telegram-bot",
            crate::domains::identity::http::handlers::telegram::bot_webhook,
        )
        .middleware(Throttle::per_minute(120).bucket("telegram-bot-webhook"))
        .middleware(LimitBody::bytes(65536));

    route.get("/v1/openapi.json", api_v1::openapi);

    route
        .middleware(Throttle::per_minute(600).bucket(crate::http::middleware::throttle::BUCKET_API_V1_EDGE))
        .middleware(crate::http::middleware::api_bearer())
        .middleware(crate::http::middleware::throttle_api_by_plan)
        .group(|route| {
            route.get("/v1/files", api_v1::files);
            route.get("/v1/directories", api_v1::directories);
            route
                .post("/v1/directories", api_v1::create_directory)
                .middleware(LimitBody::bytes(2048));
            route.get("/v1/connections", api_v1::connections);
            route.get("/v1/transfers", api_v1::transfers);
            route.get("/v1/search", api_v1::search);
            route.get("/v1/sharing/links", api_v1::sharing_links);
            route.get("/v1/workspaces", api_v1::workspaces);
            route.get("/v1/sync/changes", api_v1::sync_changes);
            route.get("/v1/webhooks", api_v1::list_webhooks);
            route
                .post("/v1/webhooks", api_v1::create_webhook)
                .middleware(LimitBody::bytes(4096));
            route
                .post("/v1/webhooks/{id}/test", api_v1::test_webhook)
                .middleware(LimitBody::bytes(4096));
            route.get("/v1/webhooks/{id}/deliveries", api_v1::list_deliveries);
            route
                .delete("/v1/webhooks/{id}", api_v1::delete_webhook)
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/tts", ai_api::tts_synthesize)
                .middleware(Throttle::per_minute(30).bucket(crate::http::middleware::throttle::BUCKET_API_V1_TTS))
                .middleware(LimitBody::bytes(8192));
            route.get("/v1/mcp/files", mcp_api::files);
            route
                .post("/v1/mcp/directories", mcp_api::create_directory)
                .middleware(LimitBody::bytes(2048));
        });

    route
        .middleware(Throttle::per_minute(60).bucket(crate::http::middleware::throttle::BUCKET_API_V1_MESH))
        .middleware(crate::domains::storage::http::middleware::mesh_https::require_mesh_https)
        .group(|route| {
            route
                .post("/v1/mesh/pair", mesh_api::agent_pair)
                .middleware(Throttle::per_minute(5).bucket("mesh-pair"))
                .middleware(LimitBody::bytes(4096));
            route
                .post("/v1/mesh/heartbeat", mesh_api::agent_heartbeat)
                .middleware(LimitBody::bytes(16384));
            route
                .post("/v1/mesh/roots", mesh_api::agent_create_root)
                .middleware(Throttle::per_minute(15).bucket("mesh-roots"))
                .middleware(LimitBody::bytes(4096));
            route.get("/v1/mesh/telegram-transfers", mesh_telegram::index);
            route.get("/v1/mesh/identity", mesh_api::agent_identity);
            route.get("/v1/mesh/manifest", mesh_api::agent_manifest);
            route.get("/v1/mesh/transfers/pending", mesh_api::agent_pending_transfers);
            route
                .post("/v1/mesh/transfers/{id}/progress", mesh_api::agent_transfer_progress)
                .middleware(LimitBody::bytes(4096));
            route
                .post("/v1/mesh/transfers/{id}/receipt", mesh_api::agent_publication_receipt)
                .middleware(LimitBody::bytes(2048));
            route.get("/v1/mesh/signals", mesh_api::agent_poll_signals);
            route
                .post("/v1/mesh/signals", mesh_api::agent_send_signal)
                .middleware(LimitBody::bytes(18432));
            route.get("/v1/mesh/clipboard", mesh_api::agent_list_clipboard);
            route
                .post("/v1/mesh/clipboard", mesh_api::agent_create_clipboard)
                .middleware(LimitBody::bytes(70000));
            route
                .post(
                    "/v1/mesh/index",
                    crate::domains::storage::http::handlers::mesh_index::agent_sync_index,
                )
                .middleware(LimitBody::bytes(131072));
            route.get(
                "/v1/mesh/photo-backup-policy",
                crate::domains::storage::http::handlers::mesh_index::agent_photo_backup_policy,
            );
        });

    route
        .post("/v1/mesh/telegram-transfers/{id}", mesh_telegram::store)
        .middleware(crate::domains::storage::http::middleware::mesh_https::require_mesh_https)
        .middleware(Throttle::per_second(128).bucket("mesh-chunks"))
        .middleware(LimitBody::bytes(704 * 1024))
        .middleware(crate::domains::storage::http::middleware::mesh_chunks::admit_mesh_chunk);

    route.fallback(async || laravel::abort(404));
}
