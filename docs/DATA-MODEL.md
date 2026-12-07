# PostgreSQL Data Model & Legacy Migration Strategy

PostgreSQL owns all durable state across `database/migrations/`:

| Domain | Core Tables | Key Constraints & Indexes |
| --- | --- | --- |
| `identity` | `users`, `account_administrators`, `account_google_identities`, `account_security_audit_logs`, `api_personal_tokens`, `webhook_subscriptions`, `webhook_deliveries` | Verified admin checks, unique lowercase emails, SHA-256 token hashes, `suspended_at` gate, audit index `id DESC` |
| `catalog` | `directories`, `files`, `file_versions`, `catalog_copy_receipts` | Owner-scoped parent FKs, soft-delete timestamps, `metadata_revision` fencing |
| `storage` | `storage_objects`, `storage_object_deletion_requests`, `source_repairs`, `storage_reconciliation_history`, `storage_cutover_receipts` | `storage_objects_ordinary_transfer_fk` fencing encrypted uploads out of ordinary catalog |
| `transfers` | `upload_transfers`, `download_cache` | Offset/part geometry CHECKs, protected envelope JSONB shape, retry/flood deadlines |
| `telegram` & `networking` | `telegram_sessions`, `telegram_upload_bindings`, `telegram_proxies`, `telegram_proxy_probes`, `telegram_proxy_probe_runs` | `telegram_session_proxy_owner_fk`, session lease tokens, authorized DC checks |
| `discovery` | `saved_file_searches`, `discovery_tags`, `discovery_tag_aliases`, `discovery_tag_assignments` | `roxi_search_normalize` immutable trigram GIN indexes, file/directory/track/playlist tag targets |
| `protection` | `protection_devices`, `protection_trusted_recipients` | Active/revoked states, verified SPKI SHA-256 fingerprint pinning |
| `sharing` | `sharing_links`, `sharing_file_requests`, `sharing_file_request_submissions`, `sharing_save_requests`, `sharing_encrypted_grants`, `sharing_workspaces`, `sharing_workspace_{members,invitations,items,comments,activities}` | Atomic `max_downloads`/quota CHECKs, role hierarchy, encrypted-grant nonce binding |
| `media` | `media_chats`, `media_tracks`, `media_listening_events`, `media_playlist_folders`, `media_playlists`, `media_playlist_{tracks,snapshots,members,follows,likes}` | Unique `(user_id, track_identity)`, `roxi_search_normalize` GIN trigram index, public+encrypted prohibition |

## Legacy Schema Compatibility (`ROXI-22`)

- Legacy PHP PostgreSQL data is treated strictly read-only during development.
- `ROXIF001` binary headers, 1 MiB chunk framing, `MetadataEnvelope` v1 JSON shape, and PBKDF2-600k parameters are preserved wire-compatibly (`docs/ENCRYPTION.md`).
- Legacy MadelineProto sessions are not imported directly; operators re-authorize fresh sessions via native Grammers commands (`ROXI-03G`).
