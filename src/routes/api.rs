use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;
use serde_json::json;

use crate::domains::discovery::http::handlers::ai as ai_api;
use crate::domains::identity::http::handlers::{api_v1, billing as billing_api, mcp as mcp_api};
use crate::domains::media::http::handlers::api_v1 as media_api;
use crate::domains::sharing::http::handlers::api_v1 as sharing_api;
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

    route
        .post("/webhooks/billing/{rail}", billing_api::psp_webhook)
        .middleware(Throttle::per_minute(120).bucket("billing-psp-webhook"))
        .middleware(LimitBody::bytes(65536));

    route
        .post(
            "/webhooks/creator/{rail}",
            crate::domains::sharing::http::handlers::creator_offers::creator_psp_webhook,
        )
        .middleware(Throttle::per_minute(120).bucket("creator-psp-webhook"))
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
            route
                .post("/v1/sharing/links", sharing_api::create_share_link)
                .middleware(LimitBody::bytes(4096));
            route
                .delete("/v1/sharing/links/{id}", sharing_api::revoke_share_link)
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/sharing/links/{id}/save", sharing_api::save_shared_file)
                .middleware(LimitBody::bytes(2048));
            route.get("/v1/sharing/incoming", sharing_api::incoming_shares);
            route.get("/v1/sharing/requests", sharing_api::list_file_requests);
            route
                .post("/v1/sharing/requests", sharing_api::create_file_request)
                .middleware(LimitBody::bytes(4096));
            route
                .delete("/v1/sharing/requests/{id}", sharing_api::revoke_file_request)
                .middleware(LimitBody::bytes(0));
            route.get(
                "/v1/sharing/requests/{id}/submissions",
                sharing_api::list_request_submissions,
            );
            route.get("/v1/sharing/encrypted-grants", sharing_api::list_encrypted_grants);
            route
                .post("/v1/sharing/encrypted-grants", sharing_api::create_encrypted_grant)
                .middleware(LimitBody::bytes(8192));
            route
                .post(
                    "/v1/sharing/encrypted-grants/{id}/consume",
                    sharing_api::consume_encrypted_grant,
                )
                .middleware(LimitBody::bytes(1024));
            route
                .delete("/v1/sharing/encrypted-grants/{id}", sharing_api::revoke_encrypted_grant)
                .middleware(LimitBody::bytes(0));
            route.get("/v1/sharing/devices", sharing_api::list_protection_devices);
            route.get("/v1/sharing/trusted-recipients", sharing_api::list_trusted_recipients);
            route.get("/v1/workspaces", api_v1::workspaces);
            route
                .post("/v1/workspaces", sharing_api::create_workspace)
                .middleware(LimitBody::bytes(4096));
            route.get("/v1/workspaces/{id}", sharing_api::show_workspace);
            route
                .post("/v1/workspaces/{id}/invitations", sharing_api::invite_workspace_member)
                .middleware(LimitBody::bytes(2048));
            route
                .post(
                    "/v1/workspaces/invitations/{token}/accept",
                    sharing_api::accept_workspace_invitation,
                )
                .middleware(LimitBody::bytes(0));
            route
                .patch(
                    "/v1/workspaces/{id}/members/{member_id}",
                    sharing_api::update_workspace_member,
                )
                .middleware(LimitBody::bytes(1024));
            route
                .delete(
                    "/v1/workspaces/{id}/members/{member_id}",
                    sharing_api::remove_workspace_member,
                )
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/workspaces/{id}/files", sharing_api::attach_workspace_file)
                .middleware(LimitBody::bytes(1024));
            route
                .post("/v1/workspaces/{id}/comments", sharing_api::post_workspace_comment)
                .middleware(LimitBody::bytes(16384));
            route
                .post("/v1/workspaces/{id}/read", sharing_api::mark_workspace_read)
                .middleware(LimitBody::bytes(0));
            route.get("/v1/media/playlists", media_api::list_playlists);
            route
                .post("/v1/media/playlists", media_api::create_playlist)
                .middleware(LimitBody::bytes(8192));
            route.get("/v1/media/playlists/discover", media_api::discover_playlists);
            route.get("/v1/media/playlists/{id}", media_api::show_playlist);
            route
                .patch("/v1/media/playlists/{id}", media_api::update_playlist)
                .middleware(LimitBody::bytes(8192));
            route
                .delete("/v1/media/playlists/{id}", media_api::delete_playlist)
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/media/playlists/{id}/tracks", media_api::mutate_playlist_tracks)
                .middleware(LimitBody::bytes(16384));
            route
                .post("/v1/media/playlists/{id}/follow", media_api::toggle_follow)
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/media/playlists/{id}/like", media_api::toggle_like)
                .middleware(LimitBody::bytes(0));
            route
                .post("/v1/media/playlists/{id}/members", media_api::upsert_collaborator)
                .middleware(LimitBody::bytes(2048));
            route
                .delete(
                    "/v1/media/playlists/{id}/members/{member_id}",
                    media_api::remove_collaborator,
                )
                .middleware(LimitBody::bytes(0));
            route.get("/v1/media/recommendations", media_api::get_recommendations);
            route.get("/v1/media/wrapped", media_api::get_wrapped);
            route.get("/v1/media/curators", media_api::list_curators);
            route.get("/v1/media/curator/profile", media_api::get_my_curator_profile);
            route
                .put("/v1/media/curator/profile", media_api::upsert_my_curator_profile)
                .middleware(LimitBody::bytes(8192));
            route
                .post("/v1/media/curators/{handle}/support", media_api::create_curator_support)
                .middleware(LimitBody::bytes(4096));
            route.get("/v1/sharing/creator-offers", sharing_api::list_creator_offers);
            route
                .post("/v1/sharing/creator-offers", sharing_api::create_creator_offer)
                .middleware(LimitBody::bytes(8192));
            route
                .delete("/v1/sharing/creator-offers/{id}", sharing_api::deactivate_creator_offer)
                .middleware(LimitBody::bytes(0));
            route
                .post(
                    "/v1/sharing/creator-offers/{id}/checkout",
                    sharing_api::checkout_creator_offer,
                )
                .middleware(LimitBody::bytes(4096));
            route
                .post(
                    "/v1/media/recommendations/taste-signals",
                    media_api::submit_taste_signals,
                )
                .middleware(LimitBody::bytes(16384));
            route
                .delete(
                    "/v1/media/recommendations/taste-signals",
                    media_api::withdraw_taste_signals,
                )
                .middleware(LimitBody::bytes(0));
            route.get("/v1/sync/changes", api_v1::sync_changes);
            route.get("/v1/billing/entitlements", billing_api::api_entitlements);
            route.get("/v1/billing/catalog", billing_api::api_catalog);
            route
                .post("/v1/billing/checkout", billing_api::api_checkout)
                .middleware(LimitBody::bytes(4096));
            route
                .post("/v1/billing/iap/verify", billing_api::api_verify_iap)
                .middleware(LimitBody::bytes(8192));
            route
                .post("/v1/billing/subscription/cancel", billing_api::api_cancel)
                .middleware(LimitBody::bytes(256));
            route.get("/v1/sync/playback", media_api::get_playback_sync);
            route
                .put("/v1/sync/playback", media_api::upsert_playback_sync)
                .middleware(LimitBody::bytes(40960));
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
