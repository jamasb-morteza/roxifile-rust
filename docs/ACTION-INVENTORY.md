# Handler / DTO / Action inventory

## Laravel-native modernization (`ROXI-NATIVE-01`–`07`) · 2026-12-26

| Entry point | Domain action / module | Authorization and effects |
| --- | --- | --- |
| Middleware groups & API guard | `http/middleware/groups.rs` (`authenticated`, `verified`, `admin`, `api_bearer` via `ApiTokens`) + `http/middleware/throttle.rs` (`throttle_api_by_plan`) | Centralized session, email-verification, verified-admin, and bearer-token scope enforcement (`require_api_scope`); per-user REST API v1 throttling backed by `UserPlan` / `UserLimitOverride` (`free: 30/min`, `standard: 60/min`, `pro: 120/min`, override-scaled `10..600/min`). |
| `POST /broadcasting/auth` | `routes/channels.rs` (`private-users.{user}`, `private-transfers.{transfer}`, `presence-workspaces.{workspace}`) | Route model binding + `Authenticated<User>` + `UploadTransferPolicy::view` / `SharingWorkspacePolicy::view`; denies guests, missing targets, and retired `private-example-channel` with `403`. |
| Scheduled `#[job]` maintenance | `identity/jobs/webhooks::DispatchDueWebhooks`, `storage/jobs/maintenance::{ExpireDueMeshTransfers, ProcessPendingCrossTransfers}` | Native queueable jobs (`unique_for`, `retry_for`, `max_errors`) scheduled every minute with `.name(...)` and `.without_overlapping()`. |
| Typed events, listeners & broadcasts | `events/mod.rs` (`SecurityAuditRecorded`, `CacheInvalidationRequested`, `WebhookDeliveryEnqueued`, `TransferLifecycleTransitioned`, `TransferUpdated`, `WorkspaceActivityCreated`, `StorageNetworkUpdated`) & `listeners/mod.rs` | Structured audit/transfer/webhook observability, event-driven atomic cache invalidation (`cache::increment_or_add`, `cache::lock`), and authenticated Reverb broadcasts with `resources/js/lib/realtime.ts` snapshot resync fallback. |
| Notifications & feature flags | `notifications/mod.rs` (`SecurityAlertNotification`, `SharingAlertNotification`, `TransferAlertNotification`, `ManagedOpsAlertNotification`, `TelegramSystemChannel`, `DatabaseAlertChannel`) & `features.rs` (`music-aware-adaptive`, `managed-telegram-transfers`) | Multi-channel user/admin alerts (mail, Telegram system messaging, database audit alerts) and per-user `laravel::feature` flags testable with `notification::fake()` and `feature::fake()`. |

## Telegram and Mesh transfer engine · 2026-12-20

| Entry point | Domain action | Authorization and effects |
| --- | --- | --- |
| Cross-provider create, execute, cancel and scheduler | `storage/actions/cross_provider`, `telegram_handoff::{copy_account,append,cancel_upload,reconcile}` | Owner-scoped source visibility, immutable object and account identifiers, serialized request reuse and one durable TUS child. Cancellation stops before publication. |
| `GET /api/v1/mesh/telegram-transfers` and `POST /api/v1/mesh/telegram-transfers/{id}` | `storage/http/handlers/mesh_telegram` → `storage/actions/mesh_telegram::{pending,exchange}` | Authenticated device and session, current root identity and grants. Bounded `DeviceChunk`, `DeviceTransfer` and `DeviceAck` cover data, authorization and receipt replay. |
| Chunk admission | `storage/http/middleware/mesh_chunks::admit_mesh_chunk` → `mesh::authenticate_mesh_device` | The HTTPS chunk route isolates the client, failed authentication and device counters from API polling. The action rechecks the session, device and root grants under lock. |
| Transfer status and explicit retry | `transfers/actions/{status,retry}` → `durable/spool/manual_retry` | A verified, part-aligned prefix of an active Mesh copy or Telegram migration can resume with the current fence. The retry preserves confirmed parts and rejects unreadable, expired or ambiguous state. |
| Upload intent and verified catalog transaction | `transfers/services/engine/durable/finalization` → `storage/actions/telegram_handoff::{validate_publication,verified}` | Verify the original digest before publishing. Complete the parent only with the matching Telegram destination and verified catalog file. |
| Connection and Drive quotas | `telegram/actions/provider::bind_with_mode` and existing storage usage queries | Serialize new reservations with the owning quota row. Read the same personal transfer charges for admission, connection cards and storage summaries. |

## Telegram connection activity and recovery · 2026-12-20

| Entry point | Domain action | Authorization and effects |
| --- | --- | --- |
| `telegram/http/handlers/connection_routes::index` | `connections::connection_routes` → `ConnectionRoute` | Owner-scoped read of lease presence, recent route mode and active profile names. Private response with no caching, secrets or network probes. |
| Runtime heartbeat | `registry::heartbeat_with_routes`, `registry::check_current` | Publish tunnel observations under the current token and fence. Check ownership, revocation and DC restrictions together. |
| Browser login actions | `connections::require_pending_auth_session`, `interrupted_login_wait` | Owner, pending state, kind and challenge checks. Signal recovery only after checking the original guard identity. Keep the fence and the heartbeat delay for recovery. |
| `telegram/http/handlers/discovery::stream_document` | `discovery::DocumentRange::check_playback`, `stream_document_range` | Distinguish pending sign-in, authentication restrictions, migration and exclusive use. The explicit diagnostic HEAD checks the local supervisor. A fast busy GET may retry once before sending bytes. |

## ROXI-MTG.03–.14 · 2026-12-27

| Entry point | Domain action | Authorization and effects |
| --- | --- | --- |
| `http/handlers/managed_accounts` | `managed_accounts::{list,register,update}` with `ManagedPolicy` | Verified administrator and own eligible session (cannot be deleted while managed). Registration starts paused; supports `allow_channel_drives`, `allow_group_drives`, and `allow_inbox`. Pausing/disabling cancels pending challenges. Precognition does not persist changes. |
| `http/handlers/pairings` | `pairings::{start,status,confirm,cancel}` | Verified beneficiary. Rate-limited creation and confirmation. Revocation cascades to channel/group drives, pending challenges, and active group grants, and advances drive generations. |
| `http/handlers/managed_channels` | `managed_channels::{status,start_challenge,confirm_challenge,cancel_challenge,request_recovery,revoke_drive}` + `observe`, `record_permission_loss`, `record_rights_verified`, `record_rights_restored` | Paired beneficiary on `allow_channel_drives` service. Enforces `ROXI-CH-<32hex>` proof, Creator ownership, private broadcast channel and service post/delete admin rights. `permission_lost` pauses writes/reads while preserving files and enables recovery; revocation is terminal. Challenge creation supports `.precognitive()`. |
| `http/handlers/managed_groups` | `managed_groups::{status,start_challenge,confirm_challenge,cancel_challenge,update_drive_policy,grant_member,revoke_grant,request_recovery,revoke_drive}` + `observe`, `record_permission_loss`, `record_rights_verified`, `record_rights_restored` | Paired beneficiary on `allow_group_drives` service. Enforces non-anonymous `ROXI-GRP-<32hex>` proof, Creator ownership, private supergroup (`megagroup`), and service `delete_messages` without send restrictions. Explicit `family`/`workspace` grants (`viewer`/`uploader`/`manager`) with live workspace membership checks, manager delegation cap, self-leave, owner-only `deletion_policy` (`retain_telegram`/`delete_telegram`) and terminal revocation cascading to grants. Challenge, policy, and grant endpoints support `.precognitive()`. |
| `http/handlers/managed_inbox` | `managed_inbox::{overview,update_drive_inbox,retry_receipt}` + `load_cursor`, `persist_cursor_and_receipts`, `drain_drive`, `mark_source_missing` | Verified beneficiary owning the drive (`404` cross-user isolation, `403` when admin `allow_inbox=false` or `allow_channel_drives`/`allow_group_drives` disabled). Opt-in per drive with folder visibility check, Precognition support, per-drive media rules (`inbox_import_*`, `inbox_project_music`, `inbox_project_gallery`, `inbox_duplicate_policy` `'skip'\|'keep_both'`), deterministic classification (`image/svg+xml` and `.roxif`/`ROXIF001` excluded from media projections), Music (`media_tracks`) & Gallery (`gallery_projected` checked by `media::actions::gallery::list_gallery_items`) projections, receipt deduplication, echo/bot/protected exclusion, duplicate `document_id` detection, zero-reupload `inbox_reference` import, quota admission & retry (`quota_exceeded`, `failed`, `skipped_rule`, `skipped_duplicate`). |
| `jobs/pairing::ReceivePairings` | `pairing_receiver::{due_accounts,receive}`, `managed_inbox::{load_cursor,persist_cursor_and_receipts,due_inbox_channel_drives}`, `pairings::observe`, `managed_channels::observe`, `managed_groups::observe` | Grammers build only. Leased runtime verifies service username, maintains durable `updates.getState`/`updates.getDifference` cursor with fallback scans, collects Quick Drive, channel, and non-anonymous group proofs, scans opted-in channel inbox deltas, runs channel/group rights verification and recovery, extracts `DocumentAttribute::Audio` metadata, and dispatches `DrainManagedInbox` after commit. |
| `jobs/inbox::DrainManagedInbox` | `managed_inbox::{due_drain_drives,drain_drive}` | Unique per `(drive_id, generation)` (`unique_for = 2.minutes()`). Drains pending deduplicated inbox receipts with classification, rules, duplicate detection, and Music/Gallery projection without opening an MTProto client. |
| Minute scheduler | `pairings::expire_pending`, `managed_channels::expire_pending_challenges`, `managed_groups::expire_pending_challenges`, `jobs/inbox::schedule_inbox_drains` | Bounded, concurrent-safe expiry of issued/observed requests (`SKIP LOCKED`) and scheduled coalesced Inbox drains. No Telegram session required. |
| TUS ingress & download / `transfers::status` | `managed_uploads::{enabled,reserve,resolve,available_drives}` | Binds beneficiary (or granted Group Drive `uploader`/`manager`) TUS upload to an authorized Quick Drive, Channel Drive, or Group Drive via `Roxifile-Managed-Drive`, persists `grant_id`, enforces drive/service quotas, live workspace membership, and generation fencing, routes publication/Range download/cache, and redacts admin session IDs. Gated outside `testing` by `ROXIFILE_MANAGED_TRANSFERS=true` with `grammers-client`. |
| `catalog/actions/purge` & `telegram/actions/deletion` | `purge::purge`, `deletion::settle` | Enforces Group Drive `deletion_policy`: `retain_telegram` (default) settles purge locally (`state='verified'`, `dispatched_locator='retained:telegram_policy'`) and blocks remote deletion dispatch; `delete_telegram` queues normal pending deletion requests. |
| `storage/actions/mesh::list_storage_network` | Managed provider descriptors | Exposes owned Quick/Channel/Group Drives and explicitly granted Group Drives (`telegram:managed:{id}`, `provider_kind: "telegram_managed"`) with role-gated `can_write`/`can_delete`, capacity, and online status without leaking admin session or owner IDs. |
| `http/handlers/managed_ops` (`GET /admin/managed-telegram-accounts/ops`, `POST /admin/managed-telegram-accounts/reconcile`, `POST /admin/managed-telegram-accounts/alerts/{id}/acknowledge`, `GET /account/telegram-managed-export`) | `telegram/actions/managed_ops::{record_outbox_event,record_transfer_verified_if_managed,process_due_outbox,reconcile_all,admin_ops_overview,admin_run_reconciliation,acknowledge_alert,export_beneficiary_backup}` | `ROXI-MTG.14`: transactional outbox wired to pairing/channel/group/inbox/finalization commits, 4 independent retryable consumers (`audit`/`cache`/`broadcast`/`webhooks`), 5 signed `managed.*` webhook events via `identity::webhooks::enqueue_for_user_event`, daily reconciliation with stale workspace grant revocation and alert auto-resolution, `ManagedOpsAlertNotification` sent once per open alert, admin-only ops/reconcile/ack endpoints, and owner-scoped beneficiary JSON backup export (`?download=1`) redacting internal/admin IDs. |
| `jobs/managed_ops::{ProcessManagedOutbox,ReconcileManagedTelegram}` & `console/managed_telegram.rs` | `telegram:managed-outbox`, `telegram:managed-reconcile` | Coalesced queueable jobs and thin CLI adapters (zero business SQL) scheduled every minute (outbox) and daily (reconciliation) with `.without_overlapping()`. |

Baseline: `d270786` (pre-refactor checkpoint, 2026-12-06). This is an application use-case inventory, not a feature-completion claim. Existing domain functions may already implement the behavior. A candidate may be combined with a related use case or retained as an engine primitive after review; do not generate pass-through wrappers mechanically.

- Extracted = action has been moved from the handler into its owning domain. Validation evidence is tracked in ROADMAP.
- Pending = not yet extracted or reviewed; not necessarily an unimplemented product feature.
- Framework/session-only responses and protocol mechanics need not be separate actions. Page rendering, redirects, authorization middleware, low-level database fencing, transport part I/O, byte geometry, and browser OPFS/crypto stay in their proper layers.

## Authentication — identity — ROXI-REF-02

Baseline source: `src/http/handlers/account.rs; google.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `login` | Extracted |
| `register_user` | Extracted |
| `logout` | Extracted |
| `send_password_reset_link` | Extracted |
| `validate_password_reset_token` | Reviewed; direct native token validation retained in reset-page adapter (cache/referrer handling) |
| `reset_password` | Extracted |
| `send_email_verification` | Extracted |
| `verify_email` | Extracted |
| `ensure_telegram_bot_verification_challenge` | Implemented in `identity/actions/auth.rs`; reuses active nonce per session, returns `t.me/<bot>?start=verify_<nonce>` deep link |
| `refresh_telegram_bot_verification_challenge` | Implemented in `identity/actions/auth.rs`; rotates nonce and invalidates prior unconsumed challenges |
| `handle_telegram_bot_webhook` | Implemented in `identity/actions/auth.rs`; constant-time secret header verification, private `/start verify_<nonce>`, 1-to-1 Telegram identity check, sends 6-digit OTP via Bot API |
| `verify_telegram_bot_verification_code` | Implemented in `identity/actions/auth.rs`; normalized 6-digit OTP check with persisted attempt cap, links `account_telegram_identities`, sets `email_verified_at` |
| `authenticate_with_google` | Extracted |

## Account & Security — identity — ROXI-REF-02

Baseline source: `src/http/handlers/account.rs; recent_password.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `get_account_details` | Extracted |
| `update_profile` | Extracted |
| `change_password` | Extracted; native ValidRequest current-password proof and same actor |
| `confirm_password` | Extracted; native ValidRequest and session-bound confirmation |
| `revoke_other_sessions` | Extracted; native ValidRequest and native session lifecycle |
| `list_user_sessions` | Included in get_account_details; review independent reuse |
| `list_user_telegram_connections` | Included in get_account_details; review independent reuse |
| `get_password_confirmation_status` | Reviewed; middleware owns check, protected adapter returns 204 |
| `set_user_suspension` | Implemented in `identity/actions/administrators.rs`; password-confirmed admin suspension/unsuspension with durable audit log & login block |
| `list_audit_logs` | Implemented in `identity/actions/administrators.rs`; verified-admin bounded query over `account_security_audit_logs` |
| `admin_dashboard_overview` | Implemented in `identity/actions/administrators.rs`; verified-admin aggregated operational & security telemetry without secret exposure |
| `create_api_token` | Implemented in `identity/actions/api_tokens.rs`; generates `rxk_*` Bearer token stored as SHA-256 hash with allowlisted scopes |
| `list_api_tokens` | Implemented in `identity/actions/api_tokens.rs`; owner-scoped token summaries without secret hashes |
| `revoke_api_token` | Implemented in `identity/actions/api_tokens.rs`; owner-scoped immediate Bearer token revocation |
| `authenticate_bearer_token` | Implemented in `identity/actions/api_tokens.rs`; validates SHA-256 hash, expiration, revocation, user suspension, and required scope |
| `create_webhook` | Implemented in `identity/actions/webhooks.rs`; HTTPS-only SSRF-guarded webhook subscription with `whsec_*` signing secret |
| `list_webhooks` | Implemented in `identity/actions/webhooks.rs`; owner-scoped subscriptions without secrets |
| `enqueue_delivery` | Implemented in `identity/actions/webhooks.rs`; RFC 2104 HMAC-SHA256 signed payload queue & delivery history |
| `list_deliveries` | Implemented in `identity/actions/webhooks.rs`; owner-scoped delivery history log |
| `delete_webhook` | Implemented in `identity/actions/webhooks.rs`; owner-scoped subscription deletion |
| `delta_changes` | Implemented in `catalog/actions/sync.rs`; desktop sync cursor across files/directories with `server_revision_fenced` conflict policy |

## Files — catalog (quota: storage, offline owner: identity) — ROXI-REF-03

Baseline source: `src/http/handlers/files.rs; src/support/catalog.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `list_files` | Extracted: catalog/actions/listing.rs; normalized Listing |
| `get_file` | Reviewed: owner-scoped file lookup and native policy; internal primitive |
| `get_file_properties` | Existing owner-scoped action reviewed in REF-04; transaction and verified-object boundary retained |
| `rename_file` | Existing edit_file(Edit::Rename) relocated; no redundant wrapper |
| `move_file` | Existing edit_file(Edit::Move) relocated |
| `copy_file` | Existing atomic copy_file relocated |
| `trash_file` | Existing edit_file(Edit::Trash) relocated |
| `restore_file` | Existing edit_file(Edit::Restore) relocated |
| `permanently_delete_file` | Existing atomic purge (bulk of one) relocated |
| `set_file_favorite` | Existing owner-scoped action reviewed in REF-04; transaction and verified-object boundary retained |
| `get_storage_quota` | Storage quota::usage relocated; native error and admission preserved |
| `get_offline_owner` | Identity owner conversion reused directly; no wrapper |

## Directories — catalog — ROXI-REF-03

Baseline source: `src/http/handlers/files.rs; src/support/catalog.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `list_directories` | Extracted: catalog/actions/listing.rs |
| `get_directory_breadcrumbs` | Extracted: catalog/actions/listing.rs |
| `create_directory` | Existing atomic action relocated |
| `rename_directory` | Existing edit_directory(Edit::Rename) relocated |
| `move_directory` | Existing edit_directory(Edit::Move) relocated |
| `copy_directory` | Existing bounded copy_tree through bulk_edit relocated |
| `trash_directory` | Existing edit_directory(Edit::Trash) relocated |
| `restore_directory` | Existing edit_directory(Edit::Restore) relocated |
| `permanently_delete_directory` | Existing atomic purge (bulk of one) relocated |

## Bulk & Trash — catalog (pending provider deletion: storage) — ROXI-REF-03

Baseline source: `src/support/catalog/bulk.rs; purge.rs; files.rs handler`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `bulk_move_items` | Existing bulk_edit(BulkAction::Move) relocated |
| `bulk_copy_items` | Existing bulk_edit(BulkAction::Copy) relocated |
| `bulk_trash_items` | Existing bulk_edit(BulkAction::Trash) relocated |
| `bulk_restore_items` | Existing bulk_edit(BulkAction::Restore) relocated |
| `bulk_purge_items` | Existing atomic purge relocated; explicit HTTP confirmation retained |
| `list_trashed_items` | Included in normalized catalog listing scopes |
| `list_pending_deletions` | Existing read action relocated unchanged; storage ownership review REF-09 |

## Metadata & Versions — catalog — ROXI-REF-04

Baseline source: `src/support/catalog/properties.rs; versions.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `replace_file_metadata` | Existing properties::replace_metadata; canonical revision normalized at HTTP boundary, fenced update retained |
| `bulk_set_metadata` | Existing properties::bulk_metadata with Some(value); atomic preflight retained |
| `bulk_remove_metadata` | Existing properties::bulk_metadata with None; atomic preflight retained |
| `list_file_versions` | Existing versions::history; owner and visibility checks retained |
| `append_file_version` | Existing versions::append(Source::File); immutable verified object and source revision retained |
| `restore_file_version` | Existing versions::append(Source::Version); append-only restoration retained |
| `get_file_version` | Reviewed: version history and existing download pin admission; stream-specific pin SQL remains REF-07 |

## Search — discovery — ROXI-REF-04

Baseline source: `src/http/handlers/search.rs; src/support/search.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `search_files` | Relocated to discovery/actions/search.rs search; Definition and result DTOs in discovery/dto/search.rs |
| `list_saved_searches` | Relocated: discovery::saved |
| `create_saved_search` | Relocated: discovery::save(None); owner lock and bounded count retained |
| `update_saved_search` | Relocated: discovery::save(Some(id)); owner lock and duplicate handling retained |
| `delete_saved_search` | Relocated: discovery::delete; owner filter retained |
| `execute_saved_search` | Relocated: discovery::run_saved; stored definition and owner-bound cursor retained |

## Tags — discovery — ROXI-12A

Source: `src/domains/discovery/actions/tags.rs`, `src/domains/discovery/dto/tags.rs`, `src/domains/discovery/http/handlers/tags.rs`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `list_tags` | Implemented in `discovery/actions/tags.rs`; owner-scoped tag summaries with categories, hierarchy parents, aliases, and assignment counts |
| `create_tag` | Implemented in `discovery/actions/tags.rs`; `catalog::lock_owner`, validated `CreateTagInput`, max-depth-8 hierarchy checks, name/alias uniqueness |
| `update_tag` | Implemented in `discovery/actions/tags.rs`; `catalog::lock_owner`, `UpdateTagInput`, recursive CTE cycle/max-depth checks, collision checks |
| `delete_tag` | Implemented in `discovery/actions/tags.rs`; `catalog::lock_owner` and owner-scoped deletion |
| `add_alias` | Implemented in `discovery/actions/tags.rs`; normalized alias validation and collision checks against tag names and aliases |
| `remove_alias` | Implemented in `discovery/actions/tags.rs`; owner-scoped alias removal |
| `merge_tag` | Implemented in `discovery/actions/tags.rs`; atomic `catalog::lock_owner` merge of assignments, aliases, child reparenting, and source-name alias retention |
| `assign_tags` | Implemented in `discovery/actions/tags.rs`; bulk assignment across owned `file` and `folder` targets after owner visibility proof |
| `unassign_tags` | Implemented in `discovery/actions/tags.rs`; bulk removal across owned `file` and `folder` targets |
| `cleanup_duplicate_tags` | Implemented in `discovery/actions/tags.rs`; owner-locked case/trim normalization and duplicate consolidation |

## AI Organization & TTS — discovery — ROXI-21C

Source: `src/domains/discovery/actions/ai.rs`, `src/domains/discovery/dto/ai.rs`, `src/domains/discovery/services/ai.rs`, `src/domains/discovery/http/handlers/ai.rs`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `get_preferences` | Implemented in `discovery/actions/ai.rs`; default-off opt-in preferences in `ai_user_preferences` |
| `update_preferences` | Implemented in `discovery/actions/ai.rs`; SSRF-guarded local Ollama URL, provider & model validation |
| `index_files` | Implemented in `discovery/actions/ai.rs`; opt-in gated, excludes encrypted/protected uploads, indexes keywords & embeddings via Ollama or local lexical fallback |
| `semantic_search` | Implemented in `discovery/actions/ai.rs`; owner-scoped cosine + keyword similarity across active unencrypted catalog files |
| `auto_tag_files` | Implemented in `discovery/actions/ai.rs`; generates `file_ai_suggestions` and optionally creates/assigns `discovery_tags` on unencrypted files |
| `media_recommendations` | Implemented in `discovery/actions/ai.rs`; owner-scoped taste & novelty scoring over `media_tracks` |
| `smart_organization_plan` | Implemented in `discovery/actions/ai.rs`; dry-run root file folder placement plan excluding encrypted files |
| `apply_smart_organization` | Implemented in `discovery/actions/ai.rs`; creates missing folders via `catalog::create_directory` and moves unencrypted files via `catalog::bulk_edit` |
| `synthesize_tts` | Implemented in `discovery/actions/ai.rs`; `POST /api/v1/tts` (`tts:synthesize` Bearer scope, WAV PCM output, per-user cache rate limit `429`) |

## Device Identity & Trust — protection — ROXI-14E

Source: `src/domains/protection/actions/devices.rs`, `src/domains/protection/dto/devices.rs`, `src/domains/protection/http/handlers/devices.rs`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `list_devices` | Implemented in `protection/actions/devices.rs`; owner-scoped sharing device inventory |
| `register_device` | Implemented in `protection/actions/devices.rs`; `catalog::lock_owner`, canonical SPKI SHA-256 fingerprint verification, random challenge nonce |
| `verify_device_proof` | Implemented in `protection/actions/devices.rs`; unexpired challenge check, constant-time proof-of-possession verification, promotes to `active` |
| `rotate_device` | Implemented in `protection/actions/devices.rs`; atomic active-to-rotated transition linking `rotated_from_device_id` |
| `revoke_device` | Implemented in `protection/actions/devices.rs`; owner-locked device revocation cascading to active `protection_trusted_recipients` |
| `list_trusted_recipients` | Implemented in `protection/actions/devices.rs`; active trusted recipients joined against verified `active` recipient devices (includes `public_key_spki` for browser RSA-OAEP-3072 key wrapping) |
| `trust_recipient_device` | Implemented in `protection/actions/devices.rs`; rejects self-trust, unverified devices, and fingerprint mismatches (returns `public_key_spki`) |
| `revoke_trusted_recipient` | Implemented in `protection/actions/devices.rs`; owner-locked trusted recipient revocation |
| `list_vaults` | Implemented in `protection/actions/vaults.rs`; lists personal authorized connections (`scope: "connection"`) and owner-only usable Managed Telegram drives (`scope: "managed_drive"`, zero internal/admin IDs) |
| `create_vault` / `replace_vault` | Implemented in `protection/actions/vaults.rs`; opaque client-side wrapped envelope CRUD for personal connections (`PUT` requires recent password confirmation) |
| `create_managed_vault` / `replace_managed_vault` | Implemented in `protection/actions/vaults.rs`; `POST`/`PUT /protection/managed-vaults/{drive_id}` backed by `managed_protection_vault_envelopes` (`ROXI-MTG.12`), owner-only usable drive checks (`404` on foreign/grantee/revoked), duplicate `409`, unknown-field `422`, and `require_recent_password` on `PUT` |

## Sharing, File Requests & Encrypted Grants — sharing — ROXI-15A / 15C / 15D / 15E

Source: `src/domains/sharing/actions/{links.rs,requests.rs,encrypted_grants.rs}`, `src/domains/sharing/dto/*`, `src/domains/sharing/http/handlers/*`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `create_share_link` | Implemented in `sharing/actions/links.rs`; owner verification, bcrypt password hash, verified recipient check, SHA-256 token hash |
| `list_outgoing_shares` | Implemented in `sharing/actions/links.rs`; owner-scoped outgoing shares |
| `list_incoming_shares` | Implemented in `sharing/actions/links.rs`; recipient-scoped active shares |
| `revoke_share_link` | Implemented in `sharing/actions/links.rs`; owner-locked immediate revocation |
| `access_share_link` | Implemented in `sharing/actions/links.rs`; audience/password/expiry checks and atomic `max_downloads` enforcement under row lock |
| `save_shared_file_to_library` | Implemented in `sharing/actions/links.rs`; ordered owner locks, source/destination validation, `storage::quota::admit`, excludes encrypted sources |
| `create_file_request` | Implemented in `sharing/actions/requests.rs`; optional destination check, password hash, byte quota, submission cap |
| `list_file_requests` | Implemented in `sharing/actions/requests.rs`; owner-scoped request summaries |
| `revoke_file_request` | Implemented in `sharing/actions/requests.rs`; owner-locked request revocation |
| `list_request_submissions` | Implemented in `sharing/actions/requests.rs`; owner-scoped submission log |
| `submit_to_file_request` | Implemented in `sharing/actions/requests.rs`; locked atomic quota + submission count accounting and hashed private receipt |
| `create_encrypted_grant` | Implemented in `sharing/actions/encrypted_grants.rs`; pins verified active recipient device + trusted fingerprint, validates RSA-OAEP-256 envelope |
| `list_encrypted_grants` | Implemented in `sharing/actions/encrypted_grants.rs`; outgoing and active-device incoming encrypted grants |
| `consume_encrypted_grant` | Implemented in `sharing/actions/encrypted_grants.rs`; single-use replay-nonce check and atomic nonce rotation |
| `revoke_encrypted_grant` | Implemented in `sharing/actions/encrypted_grants.rs`; owner-locked immediate encrypted grant revocation (UI wired via `Sharing/Index.tsx?view=encrypted` & `EncryptedGrantsPanel.tsx`) |
| Browser E2EE & local metadata bridge | `resources/js/lib/{roxif001-crypto.ts,protected-transfer.ts,protected-tus-resume.ts,protected-metadata-search.ts}` wired into `UploadDialog.tsx`, `TransferManager.tsx`, `FilePreview.tsx`, `Files/Index.tsx`, `Search/Index.tsx`, and `EncryptedGrantsPanel.tsx` | Opt-in browser `.roxif` encryption (opaque filenames, zero plaintext in `sessionStorage`/`localStorage`), OPFS-backed `resumeProtectedUpload` using `sha256OfflineFile`, inline Vault unlock & in-memory decryption preview, local Vault-only search stripping server predicates, and RSA-OAEP-3072 encrypted grant create/revoke/consume/decrypt (`ROXI-14F.10`/`.11` verified locally). |
| `create_workspace` | Implemented in `sharing/actions/workspaces.rs`; creates workspace + owner membership, enforces active verified device when `encrypted = true` |
| `list_workspaces` | Implemented in `sharing/actions/workspaces.rs`; member-scoped summaries with unread activity counts |
| `get_workspace` | Implemented in `sharing/actions/workspaces.rs`; membership-gated details (members, manager invitations, items, comments, activity log) |
| `invite_member` | Implemented in `sharing/actions/workspaces.rs`; manager+ role-hierarchy check + hashed 7-day invitation token |
| `accept_invitation` | Implemented in `sharing/actions/workspaces.rs`; verified account email match and pending state check |
| `revoke_invitation` | Implemented in `sharing/actions/workspaces.rs`; manager+ pending invitation revocation |
| `update_member_role` | Implemented in `sharing/actions/workspaces.rs`; `can_manage_member` + `can_assign_role` hierarchy check |
| `remove_member` | Implemented in `sharing/actions/workspaces.rs`; manager/owner-bounded member removal |
| `attach_workspace_file` | Implemented in `sharing/actions/workspaces.rs`; uploader+ ownership check and verified-device check for encrypted workspaces |
| `edit_workspace_file` | Implemented in `sharing/actions/workspaces.rs`; editor+ display rename with activity entry |
| `post_comment` | Implemented in `sharing/actions/workspaces.rs`; member comment creation and activity logging |
| `mark_workspace_read` | Implemented in `sharing/actions/workspaces.rs`; updates `last_read_activity_id` to clear unread indicators |

## Media Library & Listening Statistics — media — ROXI-16A / 16B / 16H

Source: `src/domains/media/actions/library.rs`, `src/domains/media/dto/library.rs`, `src/domains/media/http/handlers/library.rs`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `broker_actor`, `candidates_with_owned`, `is_ready_with_owner` | Telegram actions reload the active actor and include only this supervisor’s held sessions alongside unowned transfer candidates. The session manager checks the actual lease before work |
| `receive_for_owner`, `deliver_claimed` | Managed inbox and identity messaging recheck service eligibility and use distinct permits on the same verified sender. Message delivery reloads the claimed row by ID |
| `list_discovery_connections` | `telegram/actions/discovery.rs` lists eligible personal sessions for the current owner without loading settings, drives or quota details |
| `list_session_dialogs` | `telegram/actions/discovery.rs` retains paginated search and adds an explicit single-username lookup for the Music picker |
| `sync_chat_live` and `sync_chat_live_reporting` | `media/actions/library.rs` reads all accessible music results (default in UI) or the newest N results per source in pages of at most 99 plus one lookahead result, with optional `playlist_id` attachment via `media/actions/playlists.rs` (`ensure_can_add_tracks`, `append_tracks_locked`, `append_chat_tracks_locked`). It shares one session, indexes documents idempotently and commits track changes, source checkpoint and gap-free playlist positions under the owner lock. The supervisor forwards optional `playlist_id` and page counts to the authenticated response. |
| `telegram:route-check` | `networking/actions/proxy_probe.rs::check_session_route` checks the owner's assigned proxy against the verified home DC bootstrap address without opening the Telegram session. |
| `stream_document_range` | `telegram/actions/discovery.rs` authorizes metadata and range requests and streams aligned chunks with bounded buffering and reference recovery. For a pending or disconnected personal connection, an owner-only HTTP 409 hint lets the player link to the existing sign-in card. |
| `list_chats` | Implemented in `media/actions/library.rs`; owner-scoped Telegram chat/channel music sources |
| `upsert_chat` | Implemented in `media/actions/library.rs`; owner-locked chat/channel upsert with external cursor |
| `sync_chat_tracks` | Implemented in `media/actions/library.rs`; incremental message cursor, fingerprint/track identity deduplication |
| `register_storage_track` | Implemented in `media/actions/library.rs`; owner-verified storage audio registration; fails closed on encrypted/protected uploads |
| `list_tracks` | Implemented in `media/actions/library.rs`; paginated normalized trigram search, alias-aware `discovery_tags` filter, sort modes |
| `update_track_preferences` | Implemented in `media/actions/library.rs`; favorite flag and 1–5 star ratings |
| `assign_track_tags` | Implemented in `media/actions/library.rs`; owner-verified `discovery_tag_assignments` (`target_kind = 'track'`) |
| `unassign_track_tags` | Implemented in `media/actions/library.rs`; owner-scoped track tag removal |
| `record_playback` | Implemented in `media/actions/library.rs`; appends listening events and updates play count, duration, completion/skip analytics |
| `listening_stats` | Implemented in `media/actions/library.rs`; aggregates total/unique/shared/completed/skipped metrics, top tracks, recent events |

## Playlists & Collaboration — media — ROXI-16E / 16F / 12A.04

Source: `src/domains/media/actions/playlists.rs`, `src/domains/media/dto/playlists.rs`, `src/domains/media/http/handlers/playlists.rs`.

| Use case (Rust function name) | Domain status |
| --- | --- |
| `create_folder` | Implemented in `media/actions/playlists.rs`; owner-locked playlist folder creation with uniqueness and optional parent check |
| `list_folders` | Implemented in `media/actions/playlists.rs`; owner-scoped playlist folder listing |
| `create_playlist` | Implemented in `media/actions/playlists.rs`; manual/smart playlists, verified-device gate for encrypted playlists, fails closed on public/guest encrypted flags |
| `list_playlists` | Implemented in `media/actions/playlists.rs`; member-scoped search, folder/kind filter, alias-aware `discovery_tags` (`target_kind = 'playlist'`) filter |
| `discover_public_playlists` | Implemented in `media/actions/playlists.rs`; non-encrypted public playlist discovery ordered by engagement |
| `show_playlist` | Implemented in `media/actions/playlists.rs`; dynamic smart-rule evaluation, member/guest playback/device-verification gates, collaborator & snapshot listing |
| `mutate_playlist_tracks` | Implemented in `media/actions/playlists.rs`; role-enforced bulk add/remove/reorder, rejects manual edits on smart playlists |
| `create_snapshot` | Implemented in `media/actions/playlists.rs`; owner/editor immutable track-order snapshots |
| `assign_playlist_tags` | Implemented in `media/actions/playlists.rs`; owner-verified `discovery_tag_assignments` (`target_kind = 'playlist'`) |
| `unassign_playlist_tags` | Implemented in `media/actions/playlists.rs`; owner-scoped playlist tag removal |
| `upsert_collaborator` | Implemented in `media/actions/playlists.rs`; owner-only role assignment (`viewer`/`contributor`/`editor`), requires verified active device when encrypted |
| `remove_collaborator` | Implemented in `media/actions/playlists.rs`; owner-only collaborator removal |
| `toggle_follow` | Implemented in `media/actions/playlists.rs`; idempotent playlist follow toggle for accessible playlists |
| `toggle_like` | Implemented in `media/actions/playlists.rs`; idempotent playlist like toggle for accessible playlists |
| `copy_contributor_track` | Implemented in `media/actions/playlists.rs`; copies contributor-authorized tracks as `source_kind = 'copied'` without exposing foreign storage bindings |
| `record_playlist_playback` | Implemented in `media/actions/playlists.rs`; validates manual/smart membership and guest-playback policy, credits track owner's shared playback stats |
| `ensure_can_add_tracks`, `append_tracks_locked`, `append_chat_tracks_locked` | Internal helpers in `media/actions/playlists.rs` authorizing and inserting gap-free `media_playlist_tracks` rows during Telegram sync-to-playlist; playlist update/delete actions are not yet implemented |

## TUS & Protected Uploads — transfers — ROXI-REF-06

Baseline source: `src/http/handlers/tus.rs; protected_upload.rs; durable/spool.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `create_tus_upload` | Extracted transfers/actions/ingress.rs create_tus_upload; normalized TusCreation and atomic owner lock/reservation/binding/placement |
| `get_tus_upload_status` | Reviewed: reuse durable::tus_info and owner-scoped HEAD adapter; protected prefix proof remains existing spool primitive |
| `append_tus_chunk` | Extracted transfers/actions/ingress.rs append_tus_chunk; typed conflict/gone/storage outcomes; lease acquire/append/release and offset reconciliation retained |
| `terminate_tus_upload` | Reviewed: existing durable::terminate_tus retained; HTTP phase/status and idempotent DELETE semantics unchanged |
| `register_protected_upload` | Extracted transfers/actions/ingress.rs register_protected_upload; consuming validated descriptor in dto/protected_upload.rs; atomic quota/binding/descriptor commit |
| `get_protected_upload_metadata` | Extracted owner-scoped get_protected_upload_metadata; typed opaque response; unchanged SQL and no-store header |
| `expire_incomplete_uploads` | Reviewed: existing durable::expire_incomplete_tus; scheduled job adapter review REF-09 |
| `bind_upload_destination` | Existing Telegram provider bind/bind_protected reused inside creation transactions; no extra wrapper |

## Downloads & Preview — transfers — ROXI-REF-07

Baseline source: `src/http/handlers/download.rs; durable/spool/download_cache.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `prepare_file_download` | Extracted transfers/actions/download.rs prepare_download with explicit enqueue flag; GET remains read-only |
| `open_file_download_stream` | Extracted open_download; authorized and version-pinned verified source retains bounded stream/reader guard; HTTP adapter renders range and attachment headers |
| `open_file_preview_stream` | Shared open_download with preview admission, signature MIME limits and authorized playback lane; response security headers retained |
| `get_text_preview` | Extracted get_text_preview with 1 MiB pre/post read bound and inert UTF-8 validation; HTTP renders JSON |
| `get_download_status` | Existing cache_status invoked through prepare_download without enqueue |
| `pause_download` | Extracted control_download with typed CacheAction::Pause |
| `resume_download` | Extracted control_download with typed CacheAction::Resume |
| `cancel_download` | Extracted control_download with typed CacheAction::Cancel; eviction uses same action |
| `record_playback_feedback` | Extracted record_playback_feedback; flag, rate limit, owner/version/MIME check and Redis pressure retained |

## Transfers — transfers — ROXI-REF-08

Baseline source: `src/http/handlers/transfer_*.rs; support/transfers; jobs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `get_active_transfers` | Extracted transfers/actions/status.rs get_transfer_status; typed UploadStatus/DownloadStatus/TransferStatus projections preserve existing limits; ROXI-11B.11 adds owner-scoped fresh upload and download worker concurrency observations |
| `get_transfer_history` | Extracted transfers/actions/history.rs get_transfer_history and typed history cursor/page DTOs |
| `get_transfer_progress` | Existing owner-scoped durable progress and get_transfer_status projection; dual-progress and retry/claim evidence preserved |
| `retry_transfer` | Extracted transfers/actions/retry.rs retry_transfer; existing manual_retry evidence and fence checks retained |
| `cancel_transfer` | Existing TUS termination and durable request_cancellation/settle_cancellation retained; no redundant wrapper |
| `process_upload_transfer` | Relocated services/engine/durable/pipeline.rs tick and extracted supervised session loop to services/worker.rs |
| `process_download_transfer` | Relocated existing fill_cache/fill_cache_parallel and runtime dispatch to transfers engine/worker |
| `schedule_transfer_retry` | Relocated durable::schedule_retry unchanged |
| `recover_expired_transfers` | Relocated durable/recovery.rs and worker periodic recovery; existing fences retained |
| `run_transfer_maintenance` | Extracted transfers/actions/maintenance.rs; registered transfers/jobs/maintenance.rs explicitly pins app::jobs::TransferMaintenance, dispatch fallback and fence preserved |

## Recovery — transfers — ROXI-REF-08

Baseline source: `src/support/transfers/durable/{finalization,recovery,spool}.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `finalize_upload` | Relocated durable/finalization.rs; existing Telegram publish_and_verify and atomic verified catalog materialization retained |
| `verify_destination` | Existing telegram publication::verify_existing and publish_and_verify; durable commit_verification now domain-owned |
| `reconcile_uncertain_publication` | Relocated publication_uncertain/reconcile_absent and recovery classification unchanged |
| `recover_missing_source` | Relocated Spool::recover_missing_source |
| `recover_corrupted_source` | Relocated Spool::recover_corrupted_source |
| `recover_expired_ingress` | Relocated Spool::recover_expired_ingress |
| `release_quarantined_source` | Relocated Spool::release_quarantine; private subprocess fixture selector updated |
| `settle_source_repair` | Relocated Spool::settle_repair |
| `retire_verified_spools` | Relocated request_verified_retirement/retire_spools; existing verified retirement checks |
| `audit_spool_integrity` | Relocated audit_budget/audit_local; storage audit history and operator entry points now owned by storage |
| `audit_orphaned_spools` | Relocated Spool::audit_orphans |
| `reconcile_download_cache` | Relocated reconcile_download_cache_removals and prune_download_cache; maintenance action owned by transfers |

## Telegram — telegram — ROXI-REF-05

Baseline source: `src/console/telegram.rs; src/support/telegram/{runtime,registry}.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `create_telegram_session` | Existing registry::create/create_protected relocated; operator mode selection retained |
| `get_telegram_session_status` | Existing registry::info relocated; owner-scoped status |
| `recover_telegram_session` | Existing registry::recover_stale_local relocated; original process lock and fence required |
| `request_telegram_login_code` | `Runtime::request_code` handles the pending phone challenge with the assigned route and existing identity check. |
| `registry::save_login_dc` | `telegram/actions/registry.rs` conditionally saves the encrypted pending route under the current lease. `Runtime::prepare_pending_login` permits explicit recovery of the recorded personal login redirect. Authorized sessions and automatic restoration cannot consume that redirect. |
| `submit_telegram_login_code` | Existing Runtime::submit_code relocated; challenge and attempt bounds retained |
| `submit_telegram_password` | Existing Runtime::submit_password relocated; challenge bounds retained |
| `authenticate_telegram_bot` | Existing Runtime::sign_in_bot relocated; identity proof retained |
| `logout_telegram_session` | Existing Runtime::logout relocated; native joined shutdown retained |
| `switch_telegram_proxy` | Existing Runtime::reconnect_proxy relocated; route policy owned by networking |
| `audit_telegram_storage` | Existing remote_audit and Runtime audit operations relocated; storage audit recording owned by storage |
| `settle_telegram_deletion` | Existing deletion and Runtime settlement relocated; storage-owned read-only settlement preflight and reclamation receipt; provider RPC remains Telegram-owned |

## Proxies — networking — ROXI-REF-05

Baseline source: `src/console/proxy.rs; src/support/telegram/proxy_{registry,probe}.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `create_proxy` | Relocated networking::proxy_registry::create |
| `update_proxy` | Relocated networking::proxy_registry::update |
| `configure_proxy` | Relocated networking::proxy_registry::configure |
| `delete_proxy` | Relocated networking::proxy_registry::delete |
| `web_proxies::assign_proxies_to_session` | The dedicated routing endpoint accepts ordered IDs or the legacy single assignment. Telegram connection create and edit use the same owner-checked write in their own transactions. |
| `proxy_registry::assign_many`, `assign` | Lock the session and enabled profiles in stable order, then atomically replace primary, backups and per-connection attempt limit. The CLI retains single-profile replacement. |
| `proxy_registry::optional_assigned`, `assigned` | Resolve enabled profiles from one PostgreSQL snapshot. Only an explicitly unassigned route returns `None`. The sender and connection diagnostics use `ProxyRoute::open_tunnel` before dispatch. |
| `list_proxies` | Relocated networking::proxy_registry::list; redacted status |
| `run_proxy_probe` | Relocated networking::proxy_probe::run |
| `run_extended_proxy_probe` | Relocated networking::proxy_probe::run_extended |
| `get_proxy_probe_history` | Relocated networking::proxy_probe::history |
| `get_proxy_probe_runs` | Relocated networking::proxy_probe::run_history |
| `get_proxy_availability` | Relocated networking::proxy_probe::availability |
| `run_scheduled_proxy_probes` | Relocated networking::proxy_probe::scheduled; scheduler calls owning domain directly |

## Storage & Workflows — storage (catalog copy: catalog, cache prune: transfers) — ROXI-REF-09

Baseline source: `src/console/catalog.rs; src/support/catalog; src/workflows/mod.rs`.

| Candidate use case (Rust function name) | Refactor status |
| --- | --- |
| `audit_storage` | Relocated storage/actions/reconciliation.rs audit/audit_one; bounded read-only catalog evidence |
| `record_storage_audit` | Relocated storage/actions/audit_history.rs record_catalog/record_local/record_remote; capture/finish unchanged |
| `get_storage_audit_history` | Relocated history with typed storage/dto/audit.rs HistoryRow and owner/cursor bounds |
| `list_storage_incidents` | Relocated incidents with typed Incident and bounded cursor |
| `acknowledge_storage_incident` | Relocated acknowledge; existing last-run comparison and transfer lock preserved |
| `execute_verified_storage_cutover` | Relocated storage/actions/migration.rs cutover and storage/workflows/verified_cutover.rs; atomic same-owner distinct destination evidence, immutable versions and stable receipts retained |
| `copy_catalog_file_once` | Existing catalog copy_once and catalog/workflows/copy_catalog_file.rs; stable workflow name, step and receipt unchanged |
| `prune_download_cache` | Existing transfer-engine Spool::prune_download_cache called by transfers/actions/maintenance.rs |
| `get_repair_status` | Extracted storage/actions/repair.rs and dto/repair.rs; owner, target and generation cursor preserved |
| `record_reclaimed_storage_object` | Relocated storage/actions/deletion.rs record_reclaimed, legacy Telegram alias retained |
| `check_provider_deletion_settlement` | Extracted existing CLI preflight to storage/actions/deletion.rs; actual claim and RPC remain provider-owned |

## Implemented Domain Action Modules & Remaining Future Scope

All 10 canonical domains under `src/domains/` (`identity`, `catalog`, `storage`, `transfers`, `telegram`, `networking`, `discovery`, `protection`, `sharing`, `media`) now contain live folder-first implementations spanning **91** top-level `actions/*.rs` modules (**94** including sub-modules) validated by `scripts/check-domain-layout.sh`. Including sub-modules mapped inside parent sections and later feature additions (`identity/actions/{owner,passkeys,system_messaging,totp}.rs`, `catalog/actions/{copy_workflow,entries}.rs`, `discovery/actions/{ai,duplicates}.rs`, `protection/actions/vaults.rs`, `media/actions/{gallery,gallery_albums}.rs`, `networking/actions/{proxy_probe,proxy_registry,web_proxies}.rs`, `storage/actions/{cross_provider,local_volume,multi_provider,quota,s3,s3_uploads,mesh,mesh_*}.rs`, `telegram/actions/{connections,discovery,orchestration,provider,publication,registry,remote_audit}.rs`), `ROXI-21A`, local `ROXI-21B.17/.18`, `ROXI-21C` (AI-assisted organization + TTS), `ROXI-04D.01/.02` (local volume storage), `ROXI-04D.03/.04` (local direct TUS/S3/MinIO parity), `ROXI-04E.01–.05` (future provider contracts), and `ROXI-21D` (`crates/roxifile-core` product extraction readiness) are now implemented locally.

- **Step 1 + Slice A addition (`telegram/actions/connections.rs` & `telegram/services/browser_auth.rs`):** Browser phone/OTP/2FA/bot and QR authentication flow management (`start_qr_auth` / `poll_qr_auth` with `auth::ExportLoginToken`, cross-DC `ImportLoginToken`, and `SESSION_PASSWORD_NEEDED` 2FA transition), multi-connection CRUD/default selection/destination configuration (`saved_messages` / `private_channel` / `private_group`), password-confirmed disconnect/logout, admin-gated shared connection publishing, single-use invite token lifecycle, and direct user access grants. (`runtime.rs::read_document_chunk` enforces secondary media DC bounds `1..=5`, fail-closed proxy isolation, and `FILE_MIGRATE_X` retry through the same proxied `SenderPool`; `telegram/actions/provider.rs` enforces connection `max_upload_bytes` and cumulative `quota_bytes` at TUS admission.)
- **Step 2 addition (`telegram/actions/discovery.rs`, `telegram/services/discovery.rs` & `media/actions/library.rs::sync_chat_live`):** Paginated Telegram dialog and message history scanning, owner-scoped `telegram_chat_documents` indexing with secret/reference redaction, idempotent zero-reupload catalog import (`upload_transfers` + `telegram_upload_bindings(destination='chat_import')` + `storage_objects` + `files`), incremental `media_chats` live audio sync, and HTTP Range streaming with automatic `FILE_REFERENCE_EXPIRED` PostgreSQL recovery.
- **Step 3 addition (`networking/actions/web_proxies.rs`, `networking/services/http_connect_bridge.rs` & `networking/http/handlers/proxies.rs`):** Owner-scoped proxy CRUD, secret-redacted `ProxySummary`, per-connection proxy assignment (`PATCH /account/telegram-connections/{id}/proxy`), on-demand probe & diagnostics endpoints, fail-closed `http://` HTTP CONNECT tunnel/Basic-auth negotiation (`proxy.rs`) and ephemeral loopback SOCKS5-to-HTTP-CONNECT bridge (`http_connect_bridge.rs` wired into `telegram::Runtime`).
- **Step 4 + Slice B addition (`storage/actions/cross_provider.rs`, `storage/services/providers.rs`, `storage/services/s3.rs` multipart/`get_object_range`, `storage/http/handlers/cross_provider.rs`, `src/console/spool.rs`):** Unified Telegram/S3/Mesh capability matrix (`capability_matrix()` / `capabilities_overview`), idempotent `request_id` cross-provider transfer ledger (`list_cross_transfers`, `list_s3_replicas`, `create_cross_transfer`, `cancel_cross_transfer`, `execute_cross_transfer`, `process_pending_cross_transfers`), fail-closed streaming SHA-256 readback-verified `Telegram ↔ S3` multipart bridge (`<= 5 MiB` chunks up to `2 GiB`), `S3 -> Telegram` `/files/verified` catalog materialization (`'s3_import'`), `POST /storage-network/cross-transfers/{id}/execute`, and `storage:process-cross-transfers` worker streaming `Telegram Account A -> B` TUS spool/bindings and `Telegram -> Mesh` verification.
- **Slice C addition (`telegram/actions/{provider,publication,deletion,remote_audit,orchestration}.rs`, `telegram/services/runtime.rs`, `storage/actions/{reconciliation,migration}.rs`, `transfers/actions/status.rs`, `transfers/services/engine/durable/finalization.rs`):** Immutable per-transfer `UploadDestination` (`SavedMessages`, `Channel(i64)`, `Group(i64)`) & `destination_chat_id` bindings on `telegram_upload_bindings` (`2026_12_13_000007`), authorized `Bot` (channel/group only, failing closed on `saved_messages`) & `Personal` admission, `TargetPeer` resolution (`channels::GetChannels`, `messages::GetChats`, dialog cache/fallback, `SendMedia`, `channels::{GetMessages,DeleteMessages}`), and backward-compatible locator parity (`telegram:saved_messages:{acct}:...` alongside `telegram:{channel|group}:{acct}/{chat_id}:...`) across durable finalization, download cache, remote audit, reconciliation, orchestration, and CLI `telegram:forward`.
- **Slice D addition (`telegram/services/circuit.rs`, `telegram/actions/orchestration.rs`, `transfers/services/worker.rs`, `telegram/{dto,actions,http/handlers}/connections.rs`, `identity/actions/administrators.rs`, `src/console/telegram.rs`):** PostgreSQL-backed per-session circuit breaker & durable cooldown (`closed`/`open`/`half_open`, `30s` single-failure cooldown, threshold `3` opening exponential `60s..900s` backoff, atomic single-probe `circuit_probe_token` admission, FloodWait/quarantine precedence), supervisor/orchestration integration & graceful shutdown probe release, audited `POST /account/telegram-connections/{id}/circuit/reset`, CLI `telegram:session-circuit-reset` & expanded `telegram:session-status`, `AdminOverview` circuit/cooldown counts, and EN/FA `TelegramConnectionsSection.tsx` controls.
- **UX & auto-destination addition (`telegram/actions/connections.rs` (`create_destination`, `reconnect_connection`, `delete_connection`), `telegram/dto/connections.rs`, `telegram/services/discovery.rs` (`TelegramDestinationCreator`, `LiveDestinationCreator`), `telegram/services/runtime.rs` (`create_storage_destination`), `telegram/http/handlers/connections.rs`):** Owner-verified personal-only automatic private Telegram channel/supergroup creation via `tl::functions::channels::CreateChannel`, `PostgresSession` `PeerInfo::Channel` caching, atomic optional binding to `destination_kind`/`destination_chat_id`/`destination_title`, and security audit logging via `POST /account/telegram-connections/{id}/destinations/create`.
- **Priority 2.3 Gallery albums & EXIF addition (`media/services/exif.rs`, `media/models/gallery.rs`, `media/actions/gallery_albums.rs`, `media/actions/gallery.rs::extract_item_exif`, `media/http/handlers/{gallery_albums,gallery_album_items,gallery_exif}.rs`, `catalog/actions/entries.rs::materialize_verified_with_exif`):** Pure-Rust bounded EXIF & image dimension parser (`JPEG`/`PNG`/`WebP`/`GIF`/`TIFF`, excluding SVG & protected transfers), native `GalleryAlbum`/`GalleryAlbumPolicy`/`GalleryAlbumItem`/`MediaObjectExif` models, automatic capture during verified upload finalization, owner-scoped persistent album CRUD & non-destructive item assignment (`/media/gallery/albums*`), on-demand spool EXIF extraction (`POST /media/gallery/items/{id}/exif/extract`), and `month`/`camera`/`album_id` filters on `GET /media/gallery`.
- **Priority 2.4 Local Volume, Provider Extension Contracts & Core Extraction addition (`crates/roxifile-core/`, `src/config/filesystems.rs`, `storage/services/providers.rs::StorageProviderAdapter`, `storage/{models,dto,services,actions,http/handlers}/local_volume.rs`, `docs/{STORAGE-PROVIDERS,PRODUCT-EXTRACTION}.md`):** Framework-independent `crates/roxifile-core` workspace crate (`content_type`, `exif`, `range`, `storage_contracts`; `serde`-only, guarded by `scripts/check-domain-layout.sh`) with re-exports in `catalog`, `media`, `transfers`, and `storage`; native `laravel::storage` private disk `roxifile_volume` (`LocalVolumeStorage`, default `enabled = false`), migration #126 `local_volume_objects`, `LocalVolumeObject`/`LocalVolumeObjectPolicy`, `LocalVolumeProvider` (`.roxifile-volume.json` marker check, `statvfs` space telemetry, streaming SHA-256 readback, symlink-safe byte ranges, `StorageProviderAdapter` trait), owner-scoped `/storage-network/local-volume*` routes, and `extension_points` surfaced on `/storage-network/capabilities` and `/storage-network/local-volume` with Persian error mappings in `resources/js/lib/localized-errors.ts`.
- **Priority 4.2 Direct TUS → S3/MinIO addition (`storage/actions/s3_uploads.rs`, `storage/services/s3.rs`, `storage/http/handlers/s3.rs`, `transfers/services/engine/durable/spool.rs::CommittedIngressReader`, `transfers/{actions/ingress,actions/download,dto/download,http/handlers/tus,http/handlers/download}.rs`, `catalog/actions/{entries,listing,properties,versions}.rs`, `discovery/{dto/search.rs,queries/search.sql}`):** Migration #128 `s3_upload_bindings`, `bind_tus_upload` (enforcing owner, enabled connection, `1..=2 GiB`, and combined replica + in-flight quota `507`), `finalize_s3_upload` (fenced `transferring` claim, `PutObject`/multipart streaming, independent `head_object` + ranged SHA-256 readback, fail-closed remote delete on corruption, `retry_waiting` with `retry_at`/`retry_class` backoff on transient errors, atomic completion + `materialize_verified_s3_with_exif` + `s3_object_replicas` upsert), `process_pending_s3_uploads` wired into `cross_provider::process_pending_cross_transfers`, `open_s3_object_for_download` powering post-cleanup direct S3 downloads/HEAD/Range/416/text-preview/`download-status`, RFC-3986 path/query SigV4 hardening + optional empty `key_prefix`, and unified `provider: "s3"` visibility across catalog listing, properties (secret-free), copy, versions, and search.

Any new multi-storage, AI-assisted organization, or Telegram browser/discovery action modules must follow this same folder-first architecture when implemented, without creating empty placeholder modules beforehand.

## Current implementation boundaries

ROXI-REF-01.02 moved ten previously extracted operations and their HTTP adapters into identity; 19/19 account_security tests passed after domain relocation.

- `src/domains/identity/actions/auth.rs`: eight extracted native authentication operations. HTTP-only OAuth state/verified profile retrieval remains inside the Google authentication action; do not accept caller-asserted Google verification.
- `src/domains/identity/actions/account.rs`: owner-scoped account details and profile update, including sanitized session/Telegram connection output.
- `src/domains/identity/dto/{auth,account}.rs`: internal input/output types; native validated HTTP inputs remain with their adapter or security action as appropriate. ROXI-REF-02 extracts three sensitive operations into actions/security.rs with private-field inputs and native ValidRequest; existing native current-password validation is preserved. User model/factory/policy moved together to identity/models/user.rs with public models compatibility exports; 20/20 account_security tests passed.
- identity/actions/administrators.rs owns trusted local CLI bootstrap, live verified administrator membership, bounded admin user listing and password-confirmed ordinary-user update/verification. identity/actions/connections.rs owns verified-owner pending personal connection admission and trusted local proxy assignment. Thin identity/console/administrators.rs and HTTP handlers; no adapter SQL.
- No new public cross-entry-point authorization contract is introduced by this initial slice. Native request-scoped auth capabilities remain explicit dependencies. Subsequent CLI/job callers must have their own trusted actor and authorization.

ROXI-REF-03: catalog now owns existing cohesive operations and models, listing actions and typed DTOs; storage owns quota/admission. Compatibility reexports retain existing support/catalog/model paths. Metadata/version modules were relocated unchanged, not marked REF-04 complete; storage reconciliation/audit/cutover and atomic cross-domain publication boundaries are retained pending REF-09. See ROADMAP for 19/19 targeted PostgreSQL and simulator tests.


REF-10 canonical ownership review: retired `src/support` and obsolete cross-domain aliases after migrating source and integration-test consumers. Native model/job/workflow export facades are intentional. Existing QA fixture SQL, reservation and verification are grouped in `telegram/actions/qa.rs`; operator confirmation, bounded fixture orchestration and logging remain at CLI. Adapter SQL is forbidden by the architecture guard except the readiness dependency probe. See ARCHITECTURE.md for reviewed reciprocal transaction boundaries.

## Storage Mesh admission QoS — storage (ROXI-21B.24)

| Action | Implementation |
| --- | --- |
| mesh_qos::policy | Load constrained revisioned policy for new admission under shared transaction lock |
| mesh_qos::snapshot | Verified-admin aggregate live reservation and queue metrics |
| mesh_qos::update | Password-confirmed, revision-fenced policy update and security audit in same transaction |
| mesh_admission::admit | Existing exact-size reservation with persisted concurrency and free-space policy |

DTO: storage/dto/mesh_qos.rs; adapter: storage/http/handlers/mesh_qos.rs.

ROXI-21B.24A extends storage/actions/mesh_qos.rs policy/snapshot/update with rate ceilings and fresh aggregate agent telemetry, and storage/actions/mesh.rs record_heartbeat with device-scoped sample validation and persistence. Linux QUIC runtime policy/counters live in roxifile-mesh-core/src/qos.rs, consumed by the agent and shared protocol; no payload stored by Control Plane.

ROXI-21B.24B extends storage/actions/mesh.rs create/list pending with validated priority and aging, storage/actions/mesh_qos.rs policy/snapshot/update with adaptive opt-in and reason counts; bounded source attempt selection in agent main.rs, shared lane controller in core qos.rs, protocol frame/file write observation and authorized WebRTC read protection in webrtc_responder.rs.

ROXI-21B.24C extends storage/actions/mesh_qos.rs policy/snapshot/update with fleet budget and runtime(device, policy) with owner-scoped Redis playback state and account/device lane share. Existing transfers playback service remains authoritative for ephemeral pressure; browser watchStoragePlayback reuses the existing authenticated preview feedback endpoint; mesh heartbeat returns runtime separately from the durable policy revision. Linux core qos.rs applies fresh runtime caps and reasons. No new playback endpoint or durable listening records.

ROXI-21B.24D adds storage/actions/mesh_bandwidth.rs allocate and guard_budget_change under the shared mesh_admission lock, extends mesh_qos.rs runtime and snapshot with durable bandwidth grants, mesh.rs authenticated heartbeat session and pending ticket gates, and mesh_admission.rs claim gate. Linux core qos.rs LeaseClock, per-direction lease expiry and protocol frame deadlines enforce cooperative payload grants; admin card shows held grant counts/rates and ungranted lanes.

ROXI-21B.14A adds storage/actions/mesh_receipts.rs reconcile (destination-only historical publication acknowledgement), mesh HTTP receipt handler and API route; mesh_admission retains unresolved fenced holds. Core storage_lifecycle journal receipt discovery/acknowledgement and transfer_recovery normal-completion marker are used by Linux Agent maintenance.

ROXI-21B.19 secure control plane: storage/actions/mesh_control_session.rs validates signed session possession, serializes claims and authorizes current session credentials; storage/actions/mesh_device_lifecycle.rs owns credential rotation, revocation, replacement pairing and transfer retirement. Mesh handlers and HTTPS route middleware remain adapters.

## Observability & Read-Through Metadata Caching — shared facade & domain wiring (Slice E)

| Component / Action | Implementation |
| --- | --- |
| `src/observability/cache.rs` | Fail-open owner-scoped read-through `get_or_load` and post-commit `invalidate_*` helpers over `laravel::cache`, plus atomic hit/miss/error/invalidation counters |
| `src/observability/metrics.rs` | Transfer/part latency, upload/download byte throughput, scheduled retry, FloodWait counters, `/proc/self/{status,fd}` resource probe, and `opentelemetry_status()` |
| `discovery/actions/{tags,search}.rs` | Cached `list_tags` and `saved` searches with post-transaction invalidation on every mutator |
| `media/actions/library.rs` | Cached `list_chats` and `listening_stats` with post-commit invalidation on chat sync, track registration/preferences, track tags, and playback |
| `storage/actions/{cross_provider,s3,mesh,mesh_device_lifecycle}.rs` & `telegram/actions/connections.rs` | Cached `capabilities_overview` invalidated after S3, Mesh device/root, and Telegram connection/authorization/circuit-reset mutations |
| `identity/actions/administrators.rs` & `http/handlers/{administrators,account}.rs` | Extended `AdminOverview` with cache/transfer/FloodWait/RSS/FD/OTel fields and added `GET /admin/metrics` returning authenticated Prometheus `0.0.4` text exposition |

## Large-List Pagination & Revision-Based Catalog/Quota Caching — catalog, storage & frontend (Slice F)

| Component / Action | Implementation |
| --- | --- |
| `src/observability/cache.rs` (`catalog_epoch`, `bump_catalog_epoch`, `catalog_*_key`, `storage_quota_key`) | Epoch + DB-fingerprint versioned fail-open cache keys preventing stale reads across both domain mutations and direct SQL updates |
| `catalog/dto/listing.rs` & `catalog/actions/{listing,properties,entries,bulk,purge,versions,copy_workflow}.rs` | `Page<T>` (`total`, `page`, `per_page`), validated `per_page` (`1..=200`) / `page` (`1..=100_000`) / `before+page` conflict guard, cached `list_files` / `list_directories` / `breadcrumbs` / `properties`, and post-commit `bump_catalog_epoch` |
| `storage/actions/quota.rs` (`usage`) | Cached 3-CTE quota aggregate keyed by `catalog_epoch` + table state digest |
| `resources/js/pages/Files/Index.tsx`, `resources/js/pages/Music/Index.tsx` & `resources/js/components/ui/PaginationBar.tsx` | `Files/Index.tsx` uses `@tanstack/react-table` v9 `useTable`, `@tanstack/react-virtual` `useVirtualizer` (`>= 100` rows), persistent `25/50/100/200` page-size selector, and `PaginationBar`; `Music/Index.tsx` uses `PaginationBar` for server-side `25/50/100/200` pagination and go-to-page navigation (without TanStack Table/Virtual) |

## Multi-Storage Policies, Health, Reconciliation & Backup Recovery — storage (Slice K / ROXI-21A)

| Component / Action | Implementation |
| --- | --- |
| `storage/actions/s3.rs` (`update_s3_connection_policy`) | Owner-scoped `enabled` toggle and positive optional `quota_bytes` / `clear_quota` policy update via `PATCH /storage-network/s3/{id}` with capability-cache invalidation |
| `storage/actions/cross_provider.rs` (`enforce_s3_connection_quota`, `import_s3_object_to_telegram`) | Row-locked (`FOR SHARE`) S3 `quota_bytes` `507` admission guard plus reusable verified S3-to-Telegram replica recovery/import path enforcing expected size & SHA-256 |
| `storage/actions/multi_provider.rs` (`get_storage_selection`, `update_storage_selection`, `multi_provider_quotas`, `provider_health`, `reconcile_multi_provider`, `verify_s3_replica`, `export_backup_manifest`, `recover_s3_replica`, `overview`) | Persistent `storage_provider_preferences`, multi-provider quota rollup across Telegram/S3/Mesh, live health aggregation (circuits, probes, Mesh online window), read-only replica/transfer reconciliation, live S3 `HEAD`/ranged SHA-256 replica verification, redacted `backup-manifest` with `manifest_sha256`, and idempotent verified replica recovery (`storage/http/handlers/multi_provider.rs`) |

## Distributed Metadata Index, Mobile Photo Backup & Storage Pools — storage (Slice L / ROXI-21B.17–.18)

| Component / Action | Implementation |
| --- | --- |
| `storage/actions/mesh_index.rs` (`sync_agent_index`, `search_indexed_entries`, `upsert_mobile_backup_policy`, `list_mobile_backup_policies`, `delete_mobile_backup_policy`, `agent_photo_backup_manifest`) | Confined relative-path metadata upsert/delete from authenticated Mesh agents, permission-aware catalog search excluding revoked devices and `allow_read = false` roots with honest `device_online`/`content_reachable` flags, and mobile photo backup policy + verified SHA-256 dedupe manifest (`storage/http/handlers/mesh_index.rs`) |
| `storage/actions/mesh_pools.rs` (`create_pool`, `list_pools`, `delete_pool`, `resolve_placement`, `evaluate_file_availability`) | Named multi-provider pools across Telegram/S3/Mesh, `primary_with_failover`/`most_free_space`/`redundant_mirror` write placement & `503` redundancy failure, verified copy + live accessibility matrix, and read failover refusing false offline availability (`storage/http/handlers/mesh_pools.rs`) |

## Multi-Drive Telegram Accounts & Drives — telegram & transfers (`ROXI-TG-DRIVES`)

| Component / Action | Implementation |
| --- | --- |
| `telegram/actions/account_login.rs`, `connections::start_account_change`, `registry::authorize_verified` | Check known ownership and verified phone tags before requesting a code. Require explicit confirmation of the displayed ID for legacy phone recovery. Only a fresh owner-requested account change may replace an identity through QR or a phone code. Recheck dependencies and the old identity under lock at approval. Record the verified replacement and audit event. |
| `telegram/actions/connections.rs` and `telegram/actions/drives.rs` | Identify managed connections, list personal drives by session and handle owner-scoped CRUD. Only ordinary destinations can be promoted to default, including on deletion. |
| `telegram/actions/drives.rs` (`drive_dialogs`, `create_drive`) | Opt-in dialog discovery issues a ten-minute encrypted proof for eligible people and bots. Creation rechecks the owner, session, sender, recipient, type, title, expiry and explicit confirmation under the session lock. |
| `telegram/actions/provider.rs` (`bind_drive`) and `transfers/actions/ingress.rs` | Reserve TUS uploads with quota and file-size checks. Manual drives require matching session, drive and `Roxifile-Telegram-Recipient` headers. The locked drive determines the target. |
| `storage/actions/mesh.rs` and `transfers/actions/status.rs` | List owner drives separately from service storage. Only manual drives carry a recipient ID in the upload selector. |
| `telegram/actions/orchestration.rs`, `telegram/services/runtime.rs`, `telegram/actions/publication.rs` and durable finalization | Route personal `private_chat` and `bot_chat` transfers, check the Telegram peer and bot flag before publication and verify the destination against the bound transfer. Managed `direct_user` retains its pairing and generation checks. |
| `telegram/actions/events.rs` (`mask_phone`, `sanitize_display_name`, `sanitize_username`, `record`, `list_for_session`) and `telegram/actions/connection_details.rs` (`get_connection_details`) | Persist sanitized Telegram profile metadata, masked phone numbers, connection/disconnection timestamps, structured disconnect reasons and chronological `telegram_connection_events` history (`GET /account/telegram-connections/{id}/details`). Includes `has_vault_envelopes` guard and `purge_synced_index_allowed` for disconnected connections with zero uploaded files (`DELETE /account/telegram-connections/{id}?purge_synced_index=true`). |
| `telegram/actions/registry.rs` (`SessionError::IdentityMismatch`, `SessionError::AccountAlreadyLinkedTo`) & `telegram/actions/account_login.rs` | Scope authorized session uniqueness per `(user_id, telegram_account_id)` via `2026_12_22_050000_scope_telegram_sessions_authorized_account_per_user.rs` so distinct RoxiFile users can connect the same Telegram account independently with isolated data, while rejecting duplicate active sessions within one user and reporting exact Telegram name/`@username`/ID on mismatches and same-owner conflicts. |
| `telegram/actions/consolidation.rs` (`preview_consolidation`, `transfer_dependencies`) | Owner-scoped preview (`GET /account/telegram-connections/{id}/consolidation-preview`) and atomic confirmed transfer (`POST /account/telegram-connections/{id}/transfer-dependencies`) under `catalog::lock_owner` and ascending session row locks. Migrates drives, upload bindings, indexed documents (with duplicate merging preserving `media_tracks`), media chats, preferences, backup policies, pool memberships and vault envelopes while rejecting mismatched accounts/DCs, active uploads/sharing, managed/system sessions and vault conflicts. Never auto-deletes the source connection. |
| `identity/actions/plans.rs` (`effective_limits`, `user_limits_and_usage`, `list_plans`, `create_plan`, `update_plan`, `set_default_plan`, `assign_user_limits`) & `identity/http/handlers/plans.rs` | Seeded `user_plans` (`standard` default `10/20/10/5/10`, `free`, `pro`) and `user_limit_overrides` via `GET /account/limits`, `GET/POST /admin/plans`, `PATCH /admin/plans/{id}`, `POST /admin/plans/{id}/default` and `PATCH /admin/users/{id}/limits` with verified-admin, current-password and peer-admin checks. Enforced in `connections.rs`, `drives.rs`, `managed_channels.rs` (`422`) and `transfers/actions/ingress.rs` (`429` in `tus.rs` and `protected_upload.rs`). |

## Self-Hosted Mesh Client Distribution — storage

| Component / Action | Implementation |
| --- | --- |
| `storage/dto/clients.rs` & `storage/actions/clients.rs` (`sanitize_public_origin`, `sanitize_release_base_url`, `resolve_public_origin`, `resolve_client_artifact_in`, `build_client_catalog_in`, `render_posix_install_script`, `render_windows_install_script`) | Strict origin/release-URL validation, allowlisted canonical-contained binary/APK/checksum resolution under `ROXIFILE_CLIENTS_DIR` with optional HTTPS `ROXIFILE_CLIENT_RELEASE_BASE_URL` redirect fallback, and OS-aware `install.sh`/`install.ps1` generators registering the `roxifile://` URI handler |
| `storage/http/handlers/clients.rs` (`manifest`, `install_sh`, `install_ps1`, `download`, `checksum`) | Public throttled `/clients/manifest.json`, `/clients/{platform}/install.sh`, `/clients/{platform}/install.ps1`, `/clients/{platform}/download`, and `/clients/{platform}/download.sha256` endpoints with `X-Content-Type-Options: nosniff`, plus `clients` prop passed from `storage/http/handlers/mesh.rs::page` |

## Trust, Privacy & Account Control — identity (`ROXI-TRUST.01–.15`)

Domain action module count: `95` top-level / `96` total (excluding `mod.rs`).

| Component / Action | Implementation |
| --- | --- |
| `src/http/handlers/privacy.rs` (`show`, `security_txt`) | Public `GET /privacy` (`Privacy/Index` Inertia page, EN/FA RTL/LTR) and RFC 9116 `GET /.well-known/security.txt` (`text/plain; charset=utf-8`, `nosniff`, 1h cache) |
| `identity/actions/trust.rs` (`security_overview`, `export_account_data`, `hard_delete_account`) & `identity/dto/trust.rs` | Authenticated `GET /account/security-overview` (sessions, Telegram connections, active shares, trusted recipients, protection devices, audit events, deletion blockers), secret-free `GET /account/data-export?download=1` (`roxifile-account-export-v1` + `account_data_exported` event), and password- + `DELETE`-confirmed `DELETE /account` (`3/min`, blocker checks for last admin / other users' managed drives & uploads / active leases, ordered deletes across `RESTRICT`, managed, and Package C tables, zero-PII `account_hard_deleted` tombstone, best-effort `Spool::remove_deleted_account_spools` & logout) |
| `identity/http/handlers/trust.rs` (`overview`, `export`, `destroy_account`) | Thin adapter mounted under `authenticated()` in `identity/http/handlers/account.rs` (`30/min`, `6/min`, `3/min` + `LimitBody::bytes(2048)`) |
| `identity/actions/security.rs` | Records `account_password_changed` and `account_sessions_revoked` entries in `account_security_audit_logs` |
| `transfers/services/engine/durable/spool.rs` (`remove_deleted_account_spools`) | Post-commit exclusive-locked unlinkat cleanup of `.data`/`.cache`/`.repair` spool files for deleted account keys (retaining `.lock` inodes) |
| `identity/models/consent.rs` (`ConsentRecord`, `ConsentRecordPolicy`, `VoluntaryFileContribution`, `VoluntaryFileContributionPolicy`, `AiMcpAccessAuditLog`), `identity/dto/consent.rs` & `identity/actions/consent.rs` (`is_purpose_granted_for_version`, `get_consent_center`, `update_consent`, `revoke_all_consents`, `sync_music_taste_signals`, `withdraw_music_taste_signals`, `contribute_selected_file`, `remove_file_contribution`, `preview_ai_mcp_access`, `create_ai_mcp_token`, `revoke_ai_mcp_token`, `mcp_list_files`, `mcp_create_directory`) | Versioned `consent_records` ledger with stale-version `409` re-consent enforcement and immediate cascading withdrawal cleanup, HMAC-SHA256 pseudonymized music-taste sync excluding `ROXIF001` tracks while preserving non-identifiable aggregates, zero-privacy-penalty voluntary contributions & badges (`core_features_gated: false`, `ROXIF001` rejected `422`), and scoped expiring AI/MCP tokens with pre-grant preview, folder-scope enforcement, separate `ai_model_training` opt-in, atomic `max_uses`, and allowed/denied `ai_mcp_access_audit_logs` |
| `identity/http/handlers/consent.rs` | 10 authenticated `/account/consent-center*` endpoints mounted in `identity/http/handlers/account.rs` (throttled + `LimitBody`) |
| `identity/http/handlers/mcp.rs` & `http/middleware/groups.rs` (`ResolvedApiToken`, `require_ai_mcp_token`) | Bearer-authenticated `GET /api/v1/mcp/files` and `POST /api/v1/mcp/directories` isolated from ordinary REST `api_v1` scopes (`list_api_tokens` filters to `standard_api`; AI/MCP tokens receive `403` on ordinary `/api/v1/*` routes) |

## Music Showcase («معرفی موسیقی»), Track Dossiers, Lyrics & Timestamped Comments — media (Phase 1, deployed `f57b99b`)

Current domain action module count: `94` top-level / `97` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`).

| Component / Action | Implementation |
| --- | --- |
| `media/models/dossier.rs` (`MediaTrackDossier`, `MediaTrackDossierPolicy`, `MediaTrackComment`, `MediaTrackCommentPolicy`, `MediaTrackShowcaseReaction`) & `media/dto/dossier.rs` | `#[model]`/`#[policy]` definitions (`MediaTrackDossier` keyed with `#[key] pub track_id: i64`), plus validated DTOs for headlines, liner notes, artist bios, fun facts (≤12), credits (≤20), release year (`1850..=2100`), mood, instruments, plain/LRC lyrics, showcase pagination/sort, reactions, and timestamped comments |
| `media/actions/dossier.rs` (`get_track_dossier`, `upsert_track_dossier`, `draft_track_dossier`, `list_showcase`, `upsert_showcase_reaction`, `create_track_comment`, `delete_track_comment`) | Owner-scoped private dossier CRUD, hard `422` `ROXIF001` exclusion from public showcase and AI drafting, `ai_processing` consent / AI preference gate (`403`) with Ollama JSON generation + `local_template` fallback, public `GET /media/showcase` stripping `cover_file_id` and setting `can_play: false` for non-owners, reactions syncing owner `media_tracks.{favorite,rating}`, timestamped comments, and owner/author moderation |
| `media/http/handlers/dossier.rs` (`showcase_index`, `show`, `upsert`, `draft`, `react`, `store_comment`, `destroy_comment`) | 7 authenticated endpoints mounted in `src/routes/web.rs` (`GET /media/showcase`, `GET/PUT /media/tracks/{id}/dossier`, `POST /media/tracks/{id}/dossier/draft`, `PUT /media/tracks/{id}/showcase-reaction`, `POST /media/tracks/{id}/comments`, `DELETE /media/tracks/{id}/comments/{comment_id}`) using `CreditItemPayload` (`#[laravel::input]`) |
| `media/actions/library.rs::update_track_preferences`, `media/actions/playlists.rs` & `identity/actions/trust.rs::hard_delete_account` | Keeps owner `media_track_showcase_reactions` synced inside the `update_track_preferences` transaction, extends `TrackSummary` with `has_lyrics`/`has_dossier`/`is_public_showcase`/`comment_count`, and clears `media_track_showcase_reactions`, `media_track_comments`, and `media_track_dossiers` on permanent account deletion |

## Mobile Mode B API v1 Parity, Sharing/Workspaces & Cross-Device Playback Sync — sharing, media (`ROXI-MOBILE.11–.13`, deployed `c56d176`)

Domain action module count at `c56d176`: `95` top-level / `98` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`).

| Component / Action | Implementation |
| --- | --- |
| `media/dto/playback_sync.rs` & `media/actions/playback_sync.rs` (`get_playback_sync_state`, `upsert_playback_sync_state`) | Owner-scoped cross-device playback-resume state backed by `media_playback_sync_state` (migration #131, `tx.schema()`), optimistic `expected_revision` fencing (`409` on mismatch), and canonical `ROXIF001` track exclusion (`422`, matching `media/actions/dossier.rs::is_protected_track`). Cleared in `identity/actions/trust.rs::hard_delete_account` |
| `sharing/http/handlers/api_v1.rs` | Bearer-scoped REST API v1 adapter (`#[validate(anyone)]` + `ValidRequest` + `require_api_scope`, zero adapter SQL) exposing incoming/outgoing share links, save-to-library, file requests, encrypted grants, protection devices/trusted recipients, and full workspace lifecycle under `sharing:{read,write}` & `workspaces:{read,write}` |
| `media/http/handlers/api_v1.rs` | Bearer-scoped REST API v1 adapter (`media:{read,write}`, `sync:{read,write}`) exposing owned/collaborative playlists, public Discover, track mutation, follow/like, collaborator management, and `/api/v1/sync/playback` |
| `identity/dto/api_tokens.rs` | Expands `ALLOWED_SCOPES` from `9` to `14` (`sharing:write`, `workspaces:write`, `media:read`, `media:write`, `sync:write`) |

## Mobile music recommendations — identity and media (`ROXI-MOBILE.14`)

The domain layout now contains 96 top-level action modules and 99 including nested modules, excluding `mod.rs`.

| Component | Responsibility |
| --- | --- |
| `identity/actions/consent.rs` | `lock_music_taste_consent` serializes mobile and web writes with revocation. Consent Center totals include mobile fingerprints. Revocation erases both personal datasets and consent deletion cascades to mobile rows. |
| `media/actions/recommendations.rs` and `media/dto/recommendations.rs` | `get_three_layer_recommendations` ranks eligible public playlists and relates public labels across at least three other consenting accounts. `submit_mobile_taste_signals` validates and atomically replaces a bounded snapshot. `withdraw_mobile_taste_signals` calls the existing account-wide withdrawal action. |
| `media/http/handlers/api_v1.rs` | Scoped GET, POST and DELETE handlers for [recommendations and taste signals](API.md#mobile-music-recommendations-roxi-mobile14). No raw listening history or private track metadata in the response. |

## Entitlements & dual-market billing — identity (`ROXI-MOBILE.15`)

Current domain action module count: `97` top-level / `100` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`).

| Component / Action | Implementation |
| --- | --- |
| `identity/models/billing.rs` | Native `#[model]` definitions for `billing_catalog_offers`, `billing_subscriptions`, `billing_checkout_orders`, `billing_entitlement_addons`, `billing_ai_credit_ledger`, and `billing_webhook_events` (re-exported in `identity/models/mod.rs` and `src/models/mod.rs`) |
| `identity/dto/billing.rs` & `identity/dto/api_tokens.rs` | Typed checkout, IAP verification, and admin-grant DTOs; expands `ALLOWED_SCOPES` from `14` to `16` (`billing:read`, `billing:write`) |
| `identity/actions/billing.rs` (`list_catalog_offers`, `effective_entitlements`, `billing_export_summary`, `create_checkout_order`, `process_signed_psp_webhook`, `verify_store_iap_receipt`, `consume_ai_credits`, `cancel_subscription`, `admin_grant_entitlement`) | Dual-market (`iran` IRR / `international` USD) catalog & rail filtering via `roxifile_core::billing`, lazy expiry reconciliation resetting `users.plan_id = NULL`, idempotent checkout with `409` parameter-mismatch guard, constant-time `ring::hmac::verify` PSP webhooks with dedup & tamper `422`, store IAP receipt verification with cross-user replay `409`, `402` AI-credit overdraft guard, cancellation, and password/peer-admin guarded admin grants |
| `identity/http/handlers/billing.rs` & `identity/http/handlers/account.rs` | Thin session (`/account/billing/{entitlements,catalog,checkout,subscription/cancel}`, `POST /admin/users/{id}/entitlements`), Bearer API v1 (`/api/v1/billing/*`), and signed webhook (`POST /api/webhooks/billing/{rail}`) adapters using `Section<BillingConfig>` with zero adapter SQL |
| `identity/dto/trust.rs` & `identity/actions/trust.rs` | Adds sanitized `billing` summary to GDPR data export and removes user rows across all 4 user billing tables on permanent account deletion |

## Feature gating with Free-Launch default — identity, media, sharing, catalog, storage, discovery (`ROXI-MOBILE.16`)

Domain action module count unchanged: `97` top-level / `100` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`).

| Component / Action | Implementation |
| --- | --- |
| `identity/actions/billing.rs` (`billing_gates_enforced`, `require_feature_gate`, `require_share_link_entitlement`, `require_workspace_entitlement`, `require_hosted_ai_or_consume_credit`) | Evaluates `roxifile_core::billing` feature-gate rules against `BillingConfig.enforce_gates` (`ROXIFILE_BILLING_ENFORCE_GATES`, default `false` = Free Launch Mode). When enabled, rejects unentitled requests with `402 Payment Required` while Free accounts with AI credits consume 1 credit per hosted AI operation outside DB transactions. |
| `media/actions/playlists.rs` | Gates `smart`/`collaborative`/`encrypted` playlist creation, snapshots (`create_snapshot`/`restore_snapshot`), and `upsert_collaborator` under `MusicProFeatures`. Manual personal/public playlists remain unconditionally free. |
| `sharing/actions/{links,encrypted_grants,workspaces}.rs` | Gates share links exceeding Free TTL (`7d`/none) or adding password/`max_downloads` and `create_encrypted_grant` under `AlwaysOnShareBridge`; gates encrypted workspaces and `invite_member` seat projection (`FOR UPDATE` serialized) under `WorkspacesRbacAndEncrypted`. Basic `<=7d` unpassworded share links and solo unencrypted workspaces remain free. |
| `media/actions/playback_sync.rs` & `catalog/actions/sync.rs` | Gates `upsert_playback_sync_state` and `delta_changes` under `CrossDeviceSync` (`get_playback_sync_state` remains readable). |
| `storage/actions/mesh.rs` | Gates `relay_url` heartbeats (after `clean_iroh` `422` validation) and `iroh_p2p` transfers under `ManagedWanMeshRelay`; direct LAN heartbeats (`relay_url: None`) and `lan_direct` transfers remain free. |
| `discovery/actions/ai.rs` & `identity/actions/consent.rs` | Gates `index_files`, `semantic_search`, `auto_tag_files` (after `>50` batch check), `apply_smart_organization`, and `synthesize_tts` via `require_hosted_ai_or_consume_credit`; gates `create_ai_mcp_token`, `mcp_list_files`, and `mcp_create_directory` after consent checks (logging `denied` / `billing_gate` on MCP denial). Consent Center, revocation, preferences, voluntary contributions, GDPR export, and hard delete remain unconditionally ungated (`ROXI-TRUST.14`). |

## Product-Led Growth surfaces & Listening Wrapped — storage, sharing, media (`ROXI-MOBILE.17`)

Domain action module count unchanged: `97` top-level / `100` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`). Deployed on `nl-jamasb` (`d9c1345`); zero new PostgreSQL migrations.

| Component / Action | Implementation |
| --- | --- |
| `storage/http/handlers/clients.rs` (`app_page`) | Renders public Inertia `Public/AppDownload` page at `GET /app` reusing `clients::resolve_public_origin` and `clients::build_client_catalog`. |
| `sharing/{dto,actions,http/handlers}/links.rs` (`preview_public_share`, `public_page`) | Renders branded public share preview at `GET /s/{token}` (`Throttle::per_minute(60)`), strictly redacting `display_name`, `size_bytes`, `mime_type`, and `share_id` when `password_required`, `requires_auth`, `restricted`, `revoked`, or `expired`, and emitting `roxifile://share?token=...` via `roxifile_core::music::build_share_deep_link`. |
| `media/{dto,actions,http/handlers}/playlists.rs` (`get_public_playlist_page`, `public_page`) | Renders branded public playlist preview at `GET /p/{id}` (`Throttle::per_minute(60)`) for `visibility = 'public' AND encrypted = false`, excluding `ROXIF001`/`.roxif` tracks, joining `users` only for public display name (never `email` or Telegram IDs), and emitting `roxifile://playlist?id=...`. |
| `media/{dto,actions,http/handlers}/library.rs` (`listening_wrapped`, `wrapped`, `wrapped_svg`) | Computes monthly/yearly UTC Listening Wrapped summaries and escaped 1080×1350 SVG cards (`ROXIF001`/`.roxif` excluded while returning `excluded_protected_count`), ungated under `ROXI-TRUST.14`, served at `GET /media/wrapped` and `GET /media/wrapped.svg` (`Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`, `nosniff`, `private, no-store`). |
| `media/http/handlers/api_v1.rs` (`get_wrapped`) | Bearer API v1 adapter at `GET /api/v1/media/wrapped` requiring `media:read` scope (OpenAPI entry added in `identity/http/handlers/api_v1.rs`). |

## Creator & Music Curator monetization — media, sharing, identity (`ROXI-MOBILE.18`)

Current domain action module count: `99` top-level / `102` total (excluding `mod.rs`; 3 nested under `networking/actions/proxy_probe/`). Uncommitted / not yet deployed above `63145ea`; requires migration #134 (`2026_12_31_000002_create_creator_curator_monetization.rs`) before serving.

| Component / Action | Implementation |
| --- | --- |
| `identity/actions/billing.rs` & `identity/mod.rs` | Exports shared helpers `rail_secret_configured`, `verify_signed_psp_webhook_request`, `verify_admin_actor_with_password`, `billing_sha256_hex`, `validate_billing_idempotency_key`, and `validate_billing_short_token` for reuse across creator/curator checkout and admin verification flows. |
| `identity/dto/trust.rs` & `identity/actions/trust.rs` | Adds `CreatorMonetizationExportSummary` (`creator_monetization` on `AccountDataExport`) and permanent account deletion cleanup across `sharing_creator_purchases`, `sharing_creator_offers`, `media_curator_supports`, and `media_curator_profiles`. |
| `media/models/curator.rs`, `media/dto/curators.rs`, `media/actions/curators.rs`, `media/http/handlers/curators.rs` | `MediaCuratorProfile` (`MediaCuratorProfilePolicy`), `MediaCuratorSupport`; `subscriber_only` added on `media_playlists` (`media/models/playlist.rs`). Enforces dual-market currency consistency, `default_market` match on support checkout, original-content attestation before fan support, suspended-profile lock (`403`), `ROXI-16H` analytics strictly excluding `ROXIF001`/`.roxif`, `subscriber_locked` redaction on `GET /p/{id}` (`402` on non-subscribed playlist reads), and password-confirmed `POST /admin/curators/{id}/verify`. |
| `sharing/models/creator_offers.rs`, `sharing/dto/creator_offers.rs`, `sharing/actions/creator_offers.rs`, `sharing/http/handlers/creator_offers.rs` | `SharingCreatorOffer` (`SharingCreatorOfferPolicy`), `SharingCreatorPurchase`. Enforces `original_content_attested == true` (`422`), dual-market currency consistency (`422`), live target existence (`404`), `ROXIF001`/`.roxif` rejection (`422`), `7.5%` (`750 bps`) platform fee, `payment_required` redaction on `GET /s/{token}`, `402` on `/access` and `/save`, redacted `GET /packs/{slug}`, self-purchase block (`422`), `409` idempotency mismatch, idempotent completed repeat-buy, password-confirmed `POST /admin/creator-offers/{id}/grant`, and unified HMAC-SHA256 `POST /api/webhooks/creator/{rail}` (`creator_offer.paid`, `curator_support.paid`). |
| `media/http/handlers/api_v1.rs` & `sharing/http/handlers/api_v1.rs` | Bearer-scoped REST API v1 adapters for `/api/v1/media/curators`, `/api/v1/media/curator/profile`, `/api/v1/media/curators/{handle}/support`, `/api/v1/sharing/creator-offers`, `/api/v1/sharing/creator-offers/{id}`, and `/api/v1/sharing/creator-offers/{id}/checkout` (+ OpenAPI entries in `identity/http/handlers/api_v1.rs`). |
