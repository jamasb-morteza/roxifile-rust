# RoxiFile REST API v1 & Webhooks (ROXI-20)

## Personal API Tokens (`api_personal_tokens`)

Session-authenticated endpoints (`src/domains/identity/http/handlers/api_tokens.rs`):

- `GET /account/api-tokens` — list owner tokens (prefix, scopes, timestamps; hashes never returned).
- `POST /account/api-tokens` — create token (`rxk_*`), returning the plaintext secret once and persisting only its lowercase SHA-256 hex digest.
- `DELETE /account/api-tokens/{id}` — revoke an owned token immediately.

Allowlisted scopes (16): `files:read`, `files:write`, `search:read`, `transfers:read`, `sharing:read`, `sharing:write`, `workspaces:read`, `workspaces:write`, `media:read`, `media:write`, `webhooks:write`, `sync:read`, `sync:write`, `tts:synthesize`, `billing:read`, `billing:write`.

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
| `/api/v1/media/wrapped` | `GET` | `media:read` | `media_api::get_wrapped` |
| `/api/v1/media/curators` | `GET` | `media:read` | `media_api::list_curators` |
| `/api/v1/media/curator/profile` | `GET` / `PUT` | `media:read` / `media:write` | `media_api::get_my_curator_profile` / `media_api::upsert_my_curator_profile` |
| `/api/v1/media/curators/{handle}/support` | `POST` | `billing:write` | `media_api::create_curator_support` |
| `/api/v1/sharing/creator-offers` | `GET` / `POST` | `sharing:read` / `sharing:write` | `sharing_api::list_creator_offers` / `sharing_api::create_creator_offer` |
| `/api/v1/sharing/creator-offers/{id}` | `DELETE` | `sharing:write` | `sharing_api::deactivate_creator_offer` |
| `/api/v1/sharing/creator-offers/{id}/checkout` | `POST` | `billing:write` | `sharing_api::checkout_creator_offer` |
| `/api/v1/sync/changes` | `GET` | `sync:read` | `api_v1::sync_changes` |
| `/api/v1/billing/entitlements` | `GET` | `billing:read` | `billing_api::api_entitlements` |
| `/api/v1/billing/catalog` | `GET` | `billing:read` | `billing_api::api_catalog` |
| `/api/v1/billing/checkout` | `POST` | `billing:write` | `billing_api::api_checkout` |
| `/api/v1/billing/iap/verify` | `POST` | `billing:write` | `billing_api::api_verify_iap` |
| `/api/v1/billing/subscription/cancel` | `POST` | `billing:write` | `billing_api::api_cancel` |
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

## Entitlements & dual-market billing (`ROXI-MOBILE.15`)

Apply migration `2026_12_31_000001_create_billing_entitlements` (native `tx.schema()` creating 6 billing tables, partial unique indexes, the `'workspaces'` `user_plans` row, and 20 seeded dual-market `iran` IRR / `international` USD offers) before serving this version. Responses return private, non-cacheable JSON (`Cache-Control: private, no-store`).

- **Dual-market & channel policy:** `roxifile_core::billing` enforces allowed payment rails across `web_direct`, `android_direct_apk`, and `google_play` / store channels (`iran`: Zarinpal/IDPay/Cafe Bazaar/Myket; `international`: Stripe/Paddle/Google Play/Apple IAP), integer `irr_to_toman` formatting, and tier capabilities (`free`, `plus_pro`, `workspaces`). Core privacy rights (`ROXI-TRUST.14`) remain always `true` regardless of billing tier or consent state.
- **Bearer API v1 & Web session endpoints:** `/api/v1/billing/{entitlements,catalog,checkout,iap/verify,subscription/cancel}` require `billing:read` or `billing:write` scopes. Equivalent session-authenticated web endpoints live under `/account/billing/{entitlements,catalog,checkout,subscription/cancel}`, plus password- and peer-admin-guarded `POST /admin/users/{id}/entitlements`. `effective_entitlements` lazily reconciles expired subscriptions and resets `users.plan_id = NULL`.
- **Idempotent checkout & store IAP verification:** `POST .../checkout` validates offer/market/rail/channel compatibility (`422` invalid input, `404` missing offer) and guards reused `idempotency_key` values against parameter mismatches (`409`). `POST /api/v1/billing/iap/verify` fails closed with `503` when `ROXIFILE_BILLING_IAP_VERIFICATION_SECRET` is unset, `401` on invalid signature, and `409` on cross-user transaction replay.
- **Signed PSP webhooks:** `POST /api/webhooks/billing/{rail}` (`Throttle::per_minute(120)`, `LimitBody::bytes(65536)`) verifies HMAC-SHA256 via `ring::hmac::verify` against `x-roxifile-billing-signature` (or `x-webhook-signature`), failing closed with `503` when the rail secret is unconfigured, `401` on bad signature, `422` on non-PSP rails / malformed JSON / tampered order details, and deduplicating repeated events while synchronizing `users.plan_id`. AI credit consumption returns `402` on insufficient balance.
- **Live configuration:** All `ROXIFILE_BILLING_*` credentials default to `""` (`BillingConfig` redacts secrets in `Debug`). Live PSP merchant accounts and store verification credentials remain open release gates.
- **Feature gating & Free Launch Mode (`ROXI-MOBILE.16`):** `ROXIFILE_BILLING_ENFORCE_GATES` defaults to `false` (Free Launch Mode: all cloud and Pro features are unlocked while payment gateways remain unconfigured). `/api/v1/billing/entitlements` and `/account/billing/entitlements` expose `gates_enforced` and `free_launch_mode`. When enabled (`true`), unentitled calls return `402 Payment Required` across Pro Music (`smart`/`collaborative`/`encrypted` playlists, snapshots, collaborators), Always-On Sharing (links with no expiry, `>7d` TTL, password, `max_downloads`, or encrypted share grants), Workspaces (encrypted creation and invites beyond seat limit, serialized with `FOR UPDATE`), Cross-Device Sync (`GET /api/v1/sync/changes`, `PUT /api/v1/sync/playback`), Managed WAN Mesh Relay (`relay_url` heartbeats after `422` `iroh_node_id` validation, and `iroh_p2p` transfers), and Hosted AI/MCP (Free accounts holding AI credits consume 1 credit per hosted AI call; MCP denials log `billing_gate`). Under `ROXI-TRUST.14`, local Telegram drives, on-device `ROXIF001` Vault, direct LAN Mesh P2P, manual personal/public playlists, basic `<=7d` unpassworded share links, Consent Center/revocation, AI preferences, voluntary contributions, GDPR export, and permanent account deletion remain unconditionally free and ungated.

## Branded PLG pages & Listening Wrapped (`ROXI-MOBILE.17`)

Committed and deployed live on `nl-jamasb` (`d9c1345`); zero new PostgreSQL migrations. All endpoints remain free and ungated under `ROXI-TRUST.14`.

- `GET /app` — Public Inertia page (`Public/AppDownload`) surfacing direct app downloads from the server client catalog. Direct Android APK downloads become active once a signed release APK (`./clients/android-agent/build-apk.sh --release`) is uploaded to the server.
- `GET /s/{token}` (`Throttle::per_minute(60)`) — Branded public share page (`Public/ShareLink`) with `roxifile://share?token=...` deep-link handoff. Redacts `display_name`, `size_bytes`, `mime_type`, and `share_id` before unlock or access on `password_required`, `requires_auth`, `restricted`, `revoked`, and `expired` states; unknown tokens return `404`.
- `GET /p/{id}` (`Throttle::per_minute(60)`) — Branded public playlist page (`Public/Playlist`) with `roxifile://playlist?id=...` deep-link handoff. Serves only `visibility = 'public' AND encrypted = false` playlists (`404` otherwise), strictly excludes `ROXIF001`/`.roxif` tracks, and joins `users` solely for display name (never `email` or Telegram identifiers).
- `GET /media/wrapped?period=monthly|yearly&year=YYYY&month=1..12&locale=en|fa` (web session, `401` unauthenticated) and `GET /api/v1/media/wrapped` (Bearer `media:read`, `401` unauthenticated / `403` missing scope) — Return private, non-cacheable JSON Listening Wrapped aggregates plus an escaped 1080×1350 SVG card string, strictly excluding `ROXIF001`/`.roxif` items and counting `excluded_protected_count`.
- `GET /media/wrapped.svg` (web session) — Returns the same self-contained SVG card with `Content-Type: image/svg+xml; charset=utf-8`, `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`, `X-Content-Type-Options: nosniff`, and `Cache-Control: private, no-store`.

## Creator & Music Curator Monetization (`ROXI-MOBILE.18`)

Implemented and verified locally (uncommitted / not yet deployed above `63145ea`). Apply migration #134 (`2026_12_31_000002_create_creator_curator_monetization.rs`, native `tx.schema()` + partial unique index `sharing_creator_purchases_offer_buyer_completed_uidx`) before serving this version.

- **Platform fees & market policy (`roxifile_core::billing`):** `CREATOR_PACK_PLATFORM_FEE_BPS = 750` (`7.5%` on paid creator file packs / paywalled share links) and `CURATOR_SUPPORT_PLATFORM_FEE_BPS = 1200` (`12%` on opt-in curator fan support). Enforces dual-market currency consistency (`iran => IRR`, `international => USD|EUR`), price bounds (`100_000..=500_000_000` IRR; `100..=100_000` USD cents), reserved handle rejection, and `roxifile://curator?handle=...` deep links.
- **Public branded pages (`Throttle::per_minute(60)`):**
  - `GET /c/{handle}` (`Public/Curator`) — Verified curator profile with `ROXI-16H` listening analytics strictly excluding `ROXIF001`/`.roxif` tracks, public playlists, and optional fan-support checkout.
  - `GET /packs/{slug}` (`Public/CreatorPack`) — Public paid creator pack landing page redacting owner email and raw filenames.
  - `GET /s/{token}` and `GET /p/{id}` — Extended with `payment_required` redacted pitch for paywalled shares (`402 Payment Required` on unpurchased `/access` and `/save`) and `subscriber_locked: true` (`tracks: []`) for `subscriber_only` playlists (`402` on non-subscribed `GET /media/playlists/{id}` and `GET /api/v1/media/playlists/{id}`).
- **Attestation, isolation & protection rules:** Enabling curator fan support or creating a creator offer requires `original_content_attested == true` (`422`), live non-deleted target file/directory (`404`), and rejects `ROXIF001`/`.roxif` items (`422`). Suspended curator profiles cannot re-enable monetization (`403`). Self-purchase returns `422`; idempotency parameter mismatch returns `409`; completed repeat purchases are idempotent.
- **Unified webhook & admin controls:** `POST /api/webhooks/creator/{rail}` (`Throttle::per_minute(120)`, `LimitBody::bytes(65536)`) verifies HMAC-SHA256 signatures and handles `creator_offer.paid` and `curator_support.paid`. Verification and manual grant endpoints (`POST /admin/curators/{id}/verify`, `POST /admin/creator-offers/{id}/grant`) require password-confirmed admin actors.
- **Bearer API v1 & web session routes:** Session routes live under `/media/curators`, `/media/curator/profile`, `/media/curators/{handle}/support`, `/sharing/creator-offers`, `/sharing/creator-offers/{id}`, and `/sharing/creator-offers/{id}/checkout`; matching Bearer routes are listed in the `/api/v1/*` table above. GDPR export (`creator_monetization`) and permanent account deletion include all four creator/curator tables.

## Signed Webhooks (`webhook_subscriptions`, `webhook_deliveries`)

- Subscription URLs require `https://`, forbid credentials, and reject `localhost`, `.local`, loopback (`127.0.0.0/8`, `::1`), RFC1918 private networks, and link-local/metadata ranges (`169.254.0.0/16`, `fe80::/10`).
- Signatures compute RFC 2104 HMAC-SHA256 lowercase hex over `"{timestamp_unix}.{payload_json}"` using the per-subscription `whsec_*` secret.
- Note: External HTTP worker dispatch retries against live remote webhook endpoints remain open (see `docs/KNOWN-LIMITATIONS.md`).
