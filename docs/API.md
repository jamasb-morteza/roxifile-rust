# RoxiFile REST API v1 & Webhooks (ROXI-20)

## Personal API Tokens (`api_personal_tokens`)

Session-authenticated endpoints (`src/domains/identity/http/handlers/api_tokens.rs`):

- `GET /account/api-tokens` — list owner tokens (prefix, scopes, timestamps; hashes never returned).
- `POST /account/api-tokens` — create token (`rxk_*`), returning the plaintext secret once and persisting only its lowercase SHA-256 hex digest.
- `DELETE /account/api-tokens/{id}` — revoke an owned token immediately.

Allowlisted scopes (14): `files:read`, `files:write`, `search:read`, `transfers:read`, `sharing:read`, `sharing:write`, `workspaces:read`, `workspaces:write`, `media:read`, `media:write`, `webhooks:write`, `sync:read`, `sync:write`, `tts:synthesize`.

## Versioned REST Endpoints (`/api/v1/*`)

Router: `src/routes/api.rs` (`Throttle::per_minute(60)` on `/v1/*` authenticated routes):

| Endpoint | Method | Required Scope | Handler |
| --- | --- | --- | --- |
| `/api/v1/openapi.json` | `GET` | Public | `api_v1::openapi` |
| `/api/v1/files` | `GET` | `files:read` | `api_v1::files` |
| `/api/v1/directories` | `GET` | `files:read` | `api_v1::directories` |
| `/api/v1/directories` | `POST` | `files:write` | `api_v1::create_directory` |
| `/api/v1/connections` | `GET` | `files:read` | `api_v1::connections` |
| `/api/v1/transfers` | `GET` | `transfers:read` | `api_v1::transfers` |
| `/api/v1/search` | `GET` | `search:read` | `api_v1::search` |
| `/api/v1/sharing/links` | `GET` / `POST` | `sharing:read` / `sharing:write` | `api_v1::sharing_links` / `sharing_api::create_share_link` |
| `/api/v1/sharing/links/{id}` | `DELETE` | `sharing:write` | `sharing_api::revoke_share_link` |
| `/api/v1/sharing/links/{id}/save` | `POST` | `sharing:write` | `sharing_api::save_shared_file` |
| `/api/v1/sharing/incoming` | `GET` | `sharing:read` | `sharing_api::incoming_shares` |
| `/api/v1/sharing/requests` | `GET` / `POST` | `sharing:read` / `sharing:write` | `sharing_api::list_file_requests` / `sharing_api::create_file_request` |
| `/api/v1/sharing/requests/{id}` | `DELETE` | `sharing:write` | `sharing_api::revoke_file_request` |
| `/api/v1/sharing/requests/{id}/submissions` | `GET` | `sharing:read` | `sharing_api::list_request_submissions` |
| `/api/v1/sharing/encrypted-grants` | `GET` / `POST` | `sharing:read` / `sharing:write` | `sharing_api::list_encrypted_grants` / `sharing_api::create_encrypted_grant` |
| `/api/v1/sharing/encrypted-grants/{id}/consume` | `POST` | `sharing:write` | `sharing_api::consume_encrypted_grant` |
| `/api/v1/sharing/encrypted-grants/{id}` | `DELETE` | `sharing:write` | `sharing_api::revoke_encrypted_grant` |
| `/api/v1/sharing/devices` | `GET` | `sharing:read` | `sharing_api::list_protection_devices` |
| `/api/v1/sharing/trusted-recipients` | `GET` | `sharing:read` | `sharing_api::list_trusted_recipients` |
| `/api/v1/workspaces` | `GET` / `POST` | `workspaces:read` / `workspaces:write` | `api_v1::workspaces` / `sharing_api::create_workspace` |
| `/api/v1/workspaces/{id}` | `GET` | `workspaces:read` | `sharing_api::show_workspace` |
| `/api/v1/workspaces/{id}/invitations` | `POST` | `workspaces:write` | `sharing_api::invite_workspace_member` |
| `/api/v1/workspaces/invitations/{token}/accept` | `POST` | `workspaces:write` | `sharing_api::accept_workspace_invitation` |
| `/api/v1/workspaces/{id}/members/{member_id}` | `PATCH` / `DELETE` | `workspaces:write` | `sharing_api::update_workspace_member` / `sharing_api::remove_workspace_member` |
| `/api/v1/workspaces/{id}/files` | `POST` | `workspaces:write` | `sharing_api::attach_workspace_file` |
| `/api/v1/workspaces/{id}/comments` | `POST` | `workspaces:write` | `sharing_api::post_workspace_comment` |
| `/api/v1/workspaces/{id}/read` | `POST` | `workspaces:write` | `sharing_api::mark_workspace_read` |
| `/api/v1/media/playlists` | `GET` / `POST` | `media:read` / `media:write` | `media_api::list_playlists` / `media_api::create_playlist` |
| `/api/v1/media/playlists/discover` | `GET` | `media:read` | `media_api::discover_playlists` |
| `/api/v1/media/playlists/{id}` | `GET` / `PATCH` / `DELETE` | `media:read` / `media:write` | `media_api::show_playlist` / `update_playlist` / `delete_playlist` |
| `/api/v1/media/playlists/{id}/tracks` | `POST` | `media:write` | `media_api::mutate_playlist_tracks` |
| `/api/v1/media/playlists/{id}/follow` | `POST` | `media:write` | `media_api::toggle_follow` |
| `/api/v1/media/playlists/{id}/like` | `POST` | `media:write` | `media_api::toggle_like` |
| `/api/v1/media/playlists/{id}/members` | `POST` | `media:write` | `media_api::upsert_collaborator` |
| `/api/v1/media/playlists/{id}/members/{member_id}` | `DELETE` | `media:write` | `media_api::remove_collaborator` |
| `/api/v1/sync/changes` | `GET` | `sync:read` | `api_v1::sync_changes` |
| `/api/v1/sync/playback` | `GET` / `PUT` | `sync:read` / `sync:write` | `media_api::get_playback_sync` / `media_api::upsert_playback_sync` |
| `/api/v1/webhooks` | `GET` | `webhooks:write` | `api_v1::list_webhooks` |
| `/api/v1/webhooks` | `POST` | `webhooks:write` | `api_v1::create_webhook` |
| `/api/v1/webhooks/{id}/test` | `POST` | `webhooks:write` | `api_v1::test_webhook` |
| `/api/v1/webhooks/{id}/deliveries` | `GET` | `webhooks:write` | `api_v1::list_deliveries` |
| `/api/v1/webhooks/{id}` | `DELETE` | `webhooks:write` | `api_v1::delete_webhook` |

Suspended users and revoked/expired Bearer tokens fail closed with `401`. Missing required scopes fail closed with `403`.

## Signed Webhooks (`webhook_subscriptions`, `webhook_deliveries`)

- Subscription URLs require `https://`, forbid credentials, and reject `localhost`, `.local`, loopback (`127.0.0.0/8`, `::1`), RFC1918 private networks, and link-local/metadata ranges (`169.254.0.0/16`, `fe80::/10`).
- Signatures compute RFC 2104 HMAC-SHA256 lowercase hex over `"{timestamp_unix}.{payload_json}"` using the per-subscription `whsec_*` secret.
- Note: External HTTP worker dispatch retries against live remote webhook endpoints remain open (see `docs/KNOWN-LIMITATIONS.md`).
