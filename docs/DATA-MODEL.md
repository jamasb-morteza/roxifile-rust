# PostgreSQL Data Model & Legacy Migration Strategy

PostgreSQL owns all durable state across **93** files in `database/migrations/` (latest `2026_12_13_000004_add_telegram_discovery_and_imports.rs`, applied cleanly on local dev `roxi_storage` batch 29, **93/93** ran, `0` pending):

| Domain | Core Tables | Key Constraints & Indexes |
| --- | --- | --- |
| `identity` | `users`, `account_administrators`, `account_google_identities`, `account_telegram_identities`, `account_telegram_login_codes`, `account_totp_factors`, `account_passkeys`, `account_passkey_challenges`, `account_security_audit_logs`, `api_personal_tokens`, `webhook_subscriptions`, `webhook_deliveries` | Verified admin checks, unique lowercase emails, SHA-256 token hashes, `suspended_at` gate, TOTP/WebAuthn factors, audit index `id DESC` |
| `catalog` | `directories`, `files`, `file_versions`, `catalog_copy_receipts`, `legacy_import_map` | Owner-scoped parent FKs, soft-delete timestamps, `metadata_revision` fencing, idempotent legacy import tracking |
| `storage` | `storage_objects`, `storage_object_deletion_requests`, `source_repairs`, `storage_reconciliation_history`, `storage_cutover_receipts`, `s3_storage_connections`, `mesh_pairing_tokens`, `mesh_devices`, `mesh_shared_roots`, `mesh_transfers`, `mesh_signals`, `mesh_clipboard_items`, `mesh_qos_policy`, `mesh_bandwidth_leases` | `storage_objects_ordinary_transfer_fk` fencing encrypted uploads out of catalog; Mesh LAN/QUIC protocol gates, Ed25519 key pins, process session hashes & serialized bandwidth lease grants |
| `transfers` | `upload_transfers`, `download_cache` | Offset/part geometry CHECKs, protected envelope JSONB shape, retry/flood deadlines |
| `telegram` & `networking` | `telegram_sessions`, `telegram_connection_invites`, `telegram_connection_grants`, `telegram_chat_documents`, `telegram_upload_bindings`, `telegram_system_messages`, `app_telegram_messaging_settings`, `telegram_proxies`, `telegram_proxy_probes`, `telegram_proxy_probe_runs` | `telegram_session_proxy_owner_fk`, `telegram_sessions_default_user_idx` (single default/user), `destination_kind`/`quota_bytes`/`max_upload_bytes` CHECKs, SHA-256 invite token uniqueness, `telegram_chat_documents` unique `(user_id, session_id, peer_kind, external_chat_id, message_id)` & `imported_file_id` FK, `telegram_upload_bindings` `saved_messages`/`chat_import` CHECK, session lease tokens, authorized DC checks, admin system messaging transport settings |
| `discovery` | `saved_file_searches`, `discovery_tags`, `discovery_tag_aliases`, `discovery_tag_assignments` | `roxi_search_normalize` immutable trigram GIN indexes, file/directory/track/playlist tag targets, owner-scoped digest duplicate scans |
| `protection` | `protection_devices`, `protection_trusted_recipients`, `protection_vault_envelopes` | Active/revoked states, verified SPKI SHA-256 fingerprint pinning, server-opaque per-connection vault ciphertexts |
| `sharing` | `sharing_links`, `sharing_file_requests`, `sharing_file_request_submissions`, `sharing_save_requests`, `sharing_encrypted_grants`, `sharing_workspaces`, `sharing_workspace_{members,invitations,items,comments,activities}` | Atomic `max_downloads`/quota CHECKs, role hierarchy, encrypted-grant nonce binding |
| `media` | `media_chats`, `media_tracks`, `media_listening_events`, `media_playlist_folders`, `media_playlists`, `media_playlist_{tracks,snapshots,members,follows,likes}` | Unique `(user_id, track_identity)`, `roxi_search_normalize` GIN trigram index, public+encrypted prohibition |

## Legacy Schema Compatibility (`ROXI-22`)

- Legacy PHP PostgreSQL data is treated strictly read-only during development; `legacy:import` supports idempotent dry-run/apply imports for users and directories via `legacy_import_map` (`docs/LEGACY-IMPORT.md`), while broader entity ETL remains open (`ROXI-22B–D`).
- `ROXIF001` binary headers, 1 MiB chunk framing, `MetadataEnvelope` v1 JSON shape, and PBKDF2-600k parameters are preserved wire-compatibly (`docs/ENCRYPTION.md`).
- Legacy MadelineProto sessions are not imported directly; operators re-authorize fresh sessions via native Grammers commands (`ROXI-03G`).
