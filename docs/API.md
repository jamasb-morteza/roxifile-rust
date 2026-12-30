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
| `/api/v1/media/recommendations` | `GET` | `media:read` | `media_api::get_recommendations` |
| `/api/v1/media/recommendations/taste-signals` | `POST` / `DELETE` | `media:write` | `media_api::submit_taste_signals` / `media_api::withdraw_taste_signals` |
| `/api/v1/sync/changes` | `GET` | `sync:read` | `api_v1::sync_changes` |
| `/api/v1/sync/playback` | `GET` / `PUT` | `sync:read` / `sync:write` | `media_api::get_playback_sync` / `media_api::upsert_playback_sync` |
| `/api/v1/webhooks` | `GET` | `webhooks:write` | `api_v1::list_webhooks` |
| `/api/v1/webhooks` | `POST` | `webhooks:write` | `api_v1::create_webhook` |
| `/api/v1/webhooks/{id}/test` | `POST` | `webhooks:write` | `api_v1::test_webhook` |
| `/api/v1/webhooks/{id}/deliveries` | `GET` | `webhooks:write` | `api_v1::list_deliveries` |
| `/api/v1/webhooks/{id}` | `DELETE` | `webhooks:write` | `api_v1::delete_webhook` |

Suspended users and revoked/expired Bearer tokens fail closed with `401`. Missing required scopes fail closed with `403`.

## Mobile music recommendations (`ROXI-MOBILE.14`)

Apply migration `2026_12_30_000002_create_mobile_music_taste_signals` before serving this version. All three operations require a scoped Bearer token and return private, non-cacheable JSON.

- `GET /api/v1/media/recommendations?limit=12` accepts a limit from 1 to 30. The response includes `taste_consent_granted`, `taste_signal_count`, `collaborative_clusters`, `curator_playlists` and `privacy_notice`. Public recommendations work with consent off. Personal matching requires a current `music_taste_insights` grant and a mobile snapshot.
- `POST /api/v1/media/recommendations/taste-signals` replaces the account's previous mobile snapshot. A request has a `signals` array of 1–50 distinct entries and a 16 KiB body limit. Each entry contains only `fingerprint_hex` (64 lowercase hexadecimal characters), `play_weight` (1–10,000) and `completion_ratio_bp` (0–10,000). The server locks and checks the current consent record before replacement. Missing consent returns `403` and invalid signals return `422`. The client checks consent before constructing the upload. A successful response contains `consent_granted` and `signal_count`.
- `DELETE /api/v1/media/recommendations/taste-signals` takes no body. It revokes the account-wide music taste purpose in the Consent Center, clears personal mobile and web signals, and returns `{"consent_granted":false,"signal_count":0}`. Historical web aggregates follow the existing retention policy. Disconnecting a device only removes its local server link.

The shared Rust function `roxifile_core::music::taste_fingerprint` normalizes whitespace and case and hashes a versioned artist or genre label. These fingerprints are pseudonymous. A server can match predictable labels and link the snapshot to the authorized account through its consent record. The mobile app sends no audio, titles, paths, raw labels, Telegram identifiers or per-track history. It excludes protected items before computing signals. The server cannot infer the source file of an arbitrary digest submitted by a third-party client.

## Signed Webhooks (`webhook_subscriptions`, `webhook_deliveries`)

- Subscription URLs require `https://`, forbid credentials, and reject `localhost`, `.local`, loopback (`127.0.0.0/8`, `::1`), RFC1918 private networks, and link-local/metadata ranges (`169.254.0.0/16`, `fe80::/10`).
- Signatures compute RFC 2104 HMAC-SHA256 lowercase hex over `"{timestamp_unix}.{payload_json}"` using the per-subscription `whsec_*` secret.
- Note: External HTTP worker dispatch retries against live remote webhook endpoints remain open (see `docs/KNOWN-LIMITATIONS.md`).
