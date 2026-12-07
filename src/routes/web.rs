use laravel::http::Method;
use laravel::http::middleware::{LimitBody, PreventRequestForgery};
use laravel::prelude::*;

use crate::domains::catalog::http::handlers::files;
use crate::domains::transfers::durable::spool::MAX_CHUNK;
use crate::domains::transfers::http::handlers::download;
use crate::domains::transfers::http::handlers::tus;
use crate::http::handlers::welcome;

pub fn routes(route: &mut Router) {
    crate::domains::identity::http::handlers::account::routes(route);
    route.get("/", welcome::show);
    route.get("/files", files::page);
    route.get("/storage-network", crate::domains::storage::http::handlers::mesh::page);
    route.get(
        "/storage-network/overview",
        crate::domains::storage::http::handlers::mesh::overview,
    );
    route
        .post(
            "/storage-network/pairings",
            crate::domains::storage::http::handlers::mesh::create_pairing,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .post(
            "/storage-network/devices/{id}/rotate",
            crate::domains::storage::http::handlers::mesh::rotate_device,
        )
        .middleware(LimitBody::bytes(0));
    route
        .delete(
            "/storage-network/devices/{id}",
            crate::domains::storage::http::handlers::mesh::revoke_device,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/storage-network/devices/{id}/roots",
            crate::domains::storage::http::handlers::mesh::create_root,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .patch(
            "/storage-network/devices/{id}/roots/{root_id}",
            crate::domains::storage::http::handlers::mesh::update_root,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .delete(
            "/storage-network/devices/{id}/roots/{root_id}",
            crate::domains::storage::http::handlers::mesh::delete_root,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/storage-network/devices/{id}/roots/{root_id}/stream",
        crate::domains::storage::http::handlers::mesh::stream_root_file,
    );
    route.get(
        "/storage-network/clipboard",
        crate::domains::storage::http::handlers::mesh::list_clipboard,
    );
    route
        .post(
            "/storage-network/clipboard",
            crate::domains::storage::http::handlers::mesh::create_clipboard,
        )
        .middleware(LimitBody::bytes(70000));
    route
        .delete(
            "/storage-network/clipboard/{id}",
            crate::domains::storage::http::handlers::mesh::delete_clipboard,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/storage-network/transfers",
        crate::domains::storage::http::handlers::mesh::list_transfers,
    );
    route
        .post(
            "/storage-network/transfers",
            crate::domains::storage::http::handlers::mesh::create_transfer,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .post(
            "/storage-network/transfers/{id}/cancel",
            crate::domains::storage::http::handlers::mesh::cancel_transfer,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/storage-network/signals",
        crate::domains::storage::http::handlers::mesh::poll_web_signals,
    );
    route
        .post(
            "/storage-network/signals",
            crate::domains::storage::http::handlers::mesh::send_web_signal,
        )
        .middleware(LimitBody::bytes(18432));
    route.get("/search", crate::domains::discovery::http::handlers::search::page);
    route.get(
        "/search/results",
        crate::domains::discovery::http::handlers::search::index,
    );
    route.get(
        "/search/saved",
        crate::domains::discovery::http::handlers::search::saved,
    );
    route
        .patch(
            "/search/saved/{id}",
            crate::domains::discovery::http::handlers::search::update,
        )
        .middleware(LimitBody::bytes(8192));
    route.get(
        "/search/saved/{id}/results",
        crate::domains::discovery::http::handlers::search::run_saved,
    );
    route
        .post(
            "/search/saved",
            crate::domains::discovery::http::handlers::search::store,
        )
        .middleware(LimitBody::bytes(8192));
    route
        .delete(
            "/search/saved/{id}",
            crate::domains::discovery::http::handlers::search::destroy,
        )
        .middleware(LimitBody::bytes(0));
    route.get("/tags", crate::domains::discovery::http::handlers::tags::index);
    route.get("/tags/explorer", crate::domains::discovery::http::handlers::tags::page);
    route
        .post("/tags", crate::domains::discovery::http::handlers::tags::store)
        .middleware(LimitBody::bytes(4096));
    route
        .post(
            "/tags/bulk-assign",
            crate::domains::discovery::http::handlers::tags::bulk_assign,
        )
        .middleware(LimitBody::bytes(16384));
    route
        .post(
            "/tags/bulk-unassign",
            crate::domains::discovery::http::handlers::tags::bulk_unassign,
        )
        .middleware(LimitBody::bytes(16384));
    route
        .post(
            "/tags/cleanup-duplicates",
            crate::domains::discovery::http::handlers::tags::cleanup_duplicates,
        )
        .middleware(LimitBody::bytes(0));
    route
        .patch("/tags/{id}", crate::domains::discovery::http::handlers::tags::update)
        .middleware(LimitBody::bytes(4096));
    route
        .delete("/tags/{id}", crate::domains::discovery::http::handlers::tags::destroy)
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/tags/{id}/aliases",
            crate::domains::discovery::http::handlers::tags::store_alias,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .delete(
            "/tags/{id}/aliases",
            crate::domains::discovery::http::handlers::tags::destroy_alias,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .post(
            "/tags/{id}/merge",
            crate::domains::discovery::http::handlers::tags::merge,
        )
        .middleware(LimitBody::bytes(1024));
    route.get(
        "/protection/devices",
        crate::domains::protection::http::handlers::devices::index_devices,
    );
    route
        .post(
            "/protection/devices",
            crate::domains::protection::http::handlers::devices::store_device,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .post(
            "/protection/devices/{id}/verify",
            crate::domains::protection::http::handlers::devices::verify_device,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .post(
            "/protection/devices/{id}/rotate",
            crate::domains::protection::http::handlers::devices::rotate_device,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .delete(
            "/protection/devices/{id}",
            crate::domains::protection::http::handlers::devices::destroy_device,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/protection/trusted-recipients",
        crate::domains::protection::http::handlers::devices::index_trusted_recipients,
    );
    route
        .post(
            "/protection/trusted-recipients",
            crate::domains::protection::http::handlers::devices::store_trusted_recipient,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .delete(
            "/protection/trusted-recipients/{id}",
            crate::domains::protection::http::handlers::devices::destroy_trusted_recipient,
        )
        .middleware(LimitBody::bytes(0));
    route.get("/sharing", crate::domains::sharing::http::handlers::pages::index);
    route.get(
        "/sharing/workspaces",
        crate::domains::sharing::http::handlers::pages::workspaces,
    );
    route.get(
        "/sharing/links",
        crate::domains::sharing::http::handlers::links::index_outgoing,
    );
    route.get(
        "/sharing/incoming",
        crate::domains::sharing::http::handlers::links::index_incoming,
    );
    route
        .post("/sharing/links", crate::domains::sharing::http::handlers::links::store)
        .middleware(LimitBody::bytes(4096));
    route
        .delete(
            "/sharing/links/{id}",
            crate::domains::sharing::http::handlers::links::destroy,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/sharing/links/{id}/save",
            crate::domains::sharing::http::handlers::links::save,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .post(
            "/sharing/public/links/{token}/access",
            crate::domains::sharing::http::handlers::links::access,
        )
        .middleware(LimitBody::bytes(1024));
    route.get(
        "/sharing/requests",
        crate::domains::sharing::http::handlers::requests::index,
    );
    route
        .post(
            "/sharing/requests",
            crate::domains::sharing::http::handlers::requests::store,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .delete(
            "/sharing/requests/{id}",
            crate::domains::sharing::http::handlers::requests::destroy,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/sharing/requests/{id}/submissions",
        crate::domains::sharing::http::handlers::requests::submissions,
    );
    route
        .post(
            "/sharing/public/requests/{token}/submit",
            crate::domains::sharing::http::handlers::requests::submit,
        )
        .middleware(LimitBody::bytes(4096));
    route.get(
        "/sharing/encrypted-grants",
        crate::domains::sharing::http::handlers::encrypted_grants::index,
    );
    route
        .post(
            "/sharing/encrypted-grants",
            crate::domains::sharing::http::handlers::encrypted_grants::store,
        )
        .middleware(LimitBody::bytes(8192));
    route
        .post(
            "/sharing/encrypted-grants/{id}/consume",
            crate::domains::sharing::http::handlers::encrypted_grants::consume,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .delete(
            "/sharing/encrypted-grants/{id}",
            crate::domains::sharing::http::handlers::encrypted_grants::destroy,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/workspaces",
        crate::domains::sharing::http::handlers::workspaces::index,
    );
    route
        .post(
            "/workspaces",
            crate::domains::sharing::http::handlers::workspaces::store,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .post(
            "/workspaces/invitations/{token}/accept",
            crate::domains::sharing::http::handlers::workspaces::accept,
        )
        .middleware(LimitBody::bytes(0));
    route.get(
        "/workspaces/{id}",
        crate::domains::sharing::http::handlers::workspaces::show,
    );
    route
        .post(
            "/workspaces/{id}/invitations",
            crate::domains::sharing::http::handlers::workspaces::invite,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .delete(
            "/workspaces/{id}/invitations/{invitation_id}",
            crate::domains::sharing::http::handlers::workspaces::destroy_invitation,
        )
        .middleware(LimitBody::bytes(0));
    route
        .patch(
            "/workspaces/{id}/members/{member_id}",
            crate::domains::sharing::http::handlers::workspaces::update_member,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .delete(
            "/workspaces/{id}/members/{member_id}",
            crate::domains::sharing::http::handlers::workspaces::destroy_member,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/workspaces/{id}/files",
            crate::domains::sharing::http::handlers::workspaces::attach_file,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .patch(
            "/workspaces/{id}/files/{file_id}",
            crate::domains::sharing::http::handlers::workspaces::edit_file,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .post(
            "/workspaces/{id}/comments",
            crate::domains::sharing::http::handlers::workspaces::store_comment,
        )
        .middleware(LimitBody::bytes(8192));
    route
        .post(
            "/workspaces/{id}/read",
            crate::domains::sharing::http::handlers::workspaces::mark_read,
        )
        .middleware(LimitBody::bytes(0));
    route.get("/music", crate::domains::media::http::handlers::pages::music);
    route.get("/gallery", crate::domains::media::http::handlers::pages::gallery);
    route.get("/media/gallery", crate::domains::media::http::handlers::gallery::index);
    route.get(
        "/media/chats",
        crate::domains::media::http::handlers::library::list_chats,
    );
    route
        .post(
            "/media/chats",
            crate::domains::media::http::handlers::library::upsert_chat,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .post(
            "/media/chats/{id}/sync",
            crate::domains::media::http::handlers::library::sync_chat_tracks,
        )
        .middleware(LimitBody::bytes(65536));
    route.get(
        "/media/tracks",
        crate::domains::media::http::handlers::library::list_tracks,
    );
    route
        .post(
            "/media/tracks/from-file",
            crate::domains::media::http::handlers::library::register_storage_track,
        )
        .middleware(LimitBody::bytes(4096));
    route
        .patch(
            "/media/tracks/{id}/preferences",
            crate::domains::media::http::handlers::library::update_track_preferences,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .post(
            "/media/tracks/{id}/tags",
            crate::domains::media::http::handlers::library::assign_track_tags,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .delete(
            "/media/tracks/{id}/tags",
            crate::domains::media::http::handlers::library::unassign_track_tags,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .post(
            "/media/tracks/{id}/plays",
            crate::domains::media::http::handlers::library::record_playback,
        )
        .middleware(LimitBody::bytes(1024));
    route.get(
        "/media/stats",
        crate::domains::media::http::handlers::library::listening_stats,
    );
    route.get(
        "/media/playlist-folders",
        crate::domains::media::http::handlers::playlists::list_folders,
    );
    route
        .post(
            "/media/playlist-folders",
            crate::domains::media::http::handlers::playlists::create_folder,
        )
        .middleware(LimitBody::bytes(1024));
    route.get(
        "/media/playlists",
        crate::domains::media::http::handlers::playlists::index,
    );
    route
        .post(
            "/media/playlists",
            crate::domains::media::http::handlers::playlists::store,
        )
        .middleware(LimitBody::bytes(4096));
    route.get(
        "/media/playlists/discover",
        crate::domains::media::http::handlers::playlists::discover,
    );
    route.get(
        "/media/playlists/{id}",
        crate::domains::media::http::handlers::playlists::show,
    );
    route
        .post(
            "/media/playlists/{id}/tracks",
            crate::domains::media::http::handlers::playlists::mutate_tracks,
        )
        .middleware(LimitBody::bytes(16384));
    route
        .post(
            "/media/playlists/{id}/snapshots",
            crate::domains::media::http::handlers::playlists::create_snapshot,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .post(
            "/media/playlists/{id}/tags",
            crate::domains::media::http::handlers::playlists::assign_tags,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .delete(
            "/media/playlists/{id}/tags",
            crate::domains::media::http::handlers::playlists::unassign_tags,
        )
        .middleware(LimitBody::bytes(2048));
    route
        .post(
            "/media/playlists/{id}/members",
            crate::domains::media::http::handlers::playlists::upsert_member,
        )
        .middleware(LimitBody::bytes(1024));
    route
        .delete(
            "/media/playlists/{id}/members/{member_id}",
            crate::domains::media::http::handlers::playlists::remove_member,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/media/playlists/{id}/follow",
            crate::domains::media::http::handlers::playlists::toggle_follow,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/media/playlists/{id}/like",
            crate::domains::media::http::handlers::playlists::toggle_like,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/media/playlists/{id}/tracks/{track_id}/copy",
            crate::domains::media::http::handlers::playlists::copy_track,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post(
            "/media/playlists/{id}/tracks/{track_id}/plays",
            crate::domains::media::http::handlers::playlists::record_play,
        )
        .middleware(LimitBody::bytes(1024));
    route.get("/files/verified", files::verified);
    route.get("/files/quota", files::quota);
    route.get("/files/offline-owner", files::offline_owner);
    route
        .patch("/files/bulk-metadata", files::update_bulk_metadata)
        .middleware(LimitBody::bytes(16384));
    route.get("/files/{id}/properties", files::properties);
    route.get("/files/{id}/versions", files::versions);
    route
        .post("/files/{id}/versions", files::append_version)
        .middleware(LimitBody::bytes(2048));
    route
        .patch("/files/{id}/favorite", files::update_favorite)
        .middleware(LimitBody::bytes(1024));
    route
        .patch("/files/{id}/metadata", files::update_metadata)
        .middleware(LimitBody::bytes(16384));
    route.get("/files/deletion-requests", files::pending_deletions);
    route
        .post("/files/purge", files::purge)
        .middleware(LimitBody::bytes(16384));
    route
        .post("/files/bulk", files::bulk)
        .middleware(LimitBody::bytes(16384));
    route.on(&[Method::GET, Method::HEAD], "/files/{id}/download", download::show);
    route.on(&[Method::GET, Method::HEAD], "/files/{id}/preview", download::preview);
    route.get("/files/{id}/preview-text", download::preview_text);
    route
        .post("/files/{id}/playback-feedback", download::playback_feedback)
        .middleware(LimitBody::bytes(512));
    route
        .on(
            &[Method::GET, Method::POST],
            "/files/{id}/download-status",
            download::prepare,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post("/files/{id}/copy", files::copy_file)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/files/{id}/download-status", download::control)
        .middleware(LimitBody::bytes(1024));
    route.get("/directories", files::directories);
    route.get("/directories/{id}/breadcrumbs", files::breadcrumbs);
    route
        .post("/directories", files::create_directory)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/directories/{id}", files::change_directory)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/files/{id}", files::change_file)
        .middleware(LimitBody::bytes(8192));

    // TUS stays in the stateful web group so session authentication and CSRF
    // protection remain active. PATCH bodies are bounded independently of file size.
    route.get(
        "/transfers/status",
        crate::domains::transfers::http::handlers::transfer_status::index,
    );
    route
        .post(
            "/transfers/{id}/retry",
            crate::domains::transfers::http::handlers::transfer_retry::store,
        )
        .middleware(LimitBody::bytes(1024));
    route.get(
        "/transfers/history",
        crate::domains::transfers::http::handlers::transfer_history::index,
    );
    route.options("/tus", tus::options);
    route.options("/tus/{id}", tus::options);
    route.post("/tus", tus::create).middleware(LimitBody::bytes(0));
    route
        .post(
            "/tus/register",
            crate::domains::transfers::http::handlers::protected_upload::store,
        )
        .middleware(LimitBody::bytes(128 * 1024));
    route
        .get(
            "/tus/{id}/protected-metadata",
            crate::domains::transfers::http::handlers::protected_upload::show,
        )
        .middleware(LimitBody::bytes(0));
    route
        .on(&[Method::HEAD], "/tus/{id}", tus::head)
        .middleware(LimitBody::bytes(0));
    route
        .patch("/tus/{id}", tus::patch)
        .middleware(LimitBody::bytes(MAX_CHUNK));
    route.delete("/tus/{id}", tus::delete).middleware(LimitBody::bytes(0));

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
