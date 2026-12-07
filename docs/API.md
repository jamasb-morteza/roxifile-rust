# RoxiFile REST API v1 & Webhooks (ROXI-20)

## Personal API Tokens (`api_personal_tokens`)

Session-authenticated endpoints (`src/domains/identity/http/handlers/api_tokens.rs`):

- `GET /account/api-tokens` — list owner tokens (prefix, scopes, timestamps; hashes never returned).
- `POST /account/api-tokens` — create token (`rxk_*`), returning the plaintext secret once and persisting only its lowercase SHA-256 hex digest.
- `DELETE /account/api-tokens/{id}` — revoke an owned token immediately.

Allowlisted scopes: `files:read`, `files:write`, `search:read`, `transfers:read`, `sharing:read`, `workspaces:read`, `webhooks:write`, `sync:read`.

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
| `/api/v1/sharing/links` | `GET` | `sharing:read` | `api_v1::sharing_links` |
| `/api/v1/workspaces` | `GET` | `workspaces:read` | `api_v1::workspaces` |
| `/api/v1/sync/changes` | `GET` | `sync:read` | `api_v1::sync_changes` |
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
