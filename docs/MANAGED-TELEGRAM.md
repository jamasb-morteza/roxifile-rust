# Managed Telegram storage · ROXI-MTG

Design decision, 2026-12-18. See ROADMAP for delivery status. The first release is opt-in and disabled by default. No public enrollment until service terms, capacity, privacy and recovery have been reviewed. Use dedicated MTProto user accounts. No bot tokens, unsolicited messages or account rotation to bypass rate limits.

## Current pilot boundary

An administrator registers an eligible account in Settings, supplies its public username and limits (including opt-in `allow_channel_drives`), then enables pairing. Registration excludes personal upload bindings, pending invites, active grants and system messaging, and registered service sessions cannot be deleted (`409 Conflict`). Pausing stops new connections and managed transfer resolution. Pausing or changing the username cancels unconfirmed Quick Drive and channel challenges in the same transaction. It does not erase existing messages or release the session for personal use.

With `grammers-client`, the minute scheduler dispatches a unique default-queue job per due service. A successful Telegram identity check is valid for 15 minutes, with refresh due after 10. For Private Channel Drives, the receiver verifies `ROXI-CH-<32hex>` proofs (`channels::GetChannels` + `channels::GetParticipant` Creator match + private broadcast check + service `post_messages && delete_messages` rights) and periodically refreshes channel rights (`15` minute cadence and on recovery requests). Missing rights transition the drive to `permission_lost` without deleting catalog files, fence queued uploads by advancing `generation`, and allow explicit recovery back to `active`. The receiver currently considers only the latest message in each of the first 100 dialogs. A later message or a busy service can hide a valid proof. A durable update cursor, replay coverage across restarts and live FloodWait tests are outstanding.

The Storage Network screen starts a ten-minute Quick Drive pairing and shows the service identity and limits before opening Telegram, and manages Private Channel Drive challenges and `permission_lost` recovery in EN/FA. Every minute the scheduler marks up to 500 overdue pairing and channel challenges expired with `SKIP LOCKED`. Acceptance still checks expiry at the consuming write. Quick Drive creates one active direct drive per beneficiary and peer; Private Channel Drives reuse the paired beneficiary identity (`allow_channel_drives` required) and enforce one live drive per managed account and channel chat ID. Reconnection creates a new grant and never retargets stale pre-outage upload reservations.

Managed upload bindings route through the dedicated `telegram_transfer_routes` view so `TUS` (`Roxifile-Managed-Drive` header), `publication`, `download`, HTTP `Range`, SHA-256 verification, beneficiary-only `search.sql` queries, and Storage Network provider descriptors keep the administrator's session owner isolated from beneficiaries and never leak admin `session_id` or `owner_user_id`. Personal upload workers exclude managed routes, and the transfer pipeline rejects unrelated transport scopes. Runtime managed transfers outside `testing` require compiling with `grammers-client` and setting `ROXIFILE_MANAGED_TRANSFERS=true`. Live dedicated-account MTProto acceptance, Inbox (`ROXI-MTG.10`), Group Drive (`ROXI-MTG.11`), Private Vault (`ROXI-MTG.12`), and the release gate (`ROXI-MTG.15`) remain open.

## Ownership and module boundaries

| Module | Responsibility |
| --- | --- |
| identity | Verified actors, live administrator role, user suspension and existing audit facilities |
| telegram | Encrypted session and exclusive runtime lease, managed account registry, peer proofs, pairing, permission refresh and remote operations |
| storage | List only the actor's eligible drives, reserve capacity and reconcile usage |
| transfers | Existing TUS, durable spool, retry, verification, publication and Range recovery |
| catalog, discovery, media | One owner-scoped file per import, Inbox classification and optional Music or Gallery projections |
| protection, sharing | Browser encryption before upload and explicit resource grants. Group membership alone grants no web access |

An administrator registers their own dedicated authorized session. Initially the registration is paused. Bind the recorded Telegram account ID to the session and administrator, recheck all three on every use. Never silently switch an existing drive to another service account. Before activation require exclusive service use, block ordinary discovery and personal exports for service sessions, verify username from Telegram, set quotas, allowed destination types and maintenance policy. Stop admission on revocation, lost role, invalid session or missing rights. Show a recovery state without deleting files.

## PostgreSQL and protocol

1. A verified user requests a short-lived challenge. Persist only a digest of a random 128-bit or stronger nonce, requesting user, service, intent, expiry, attempt count and state. Rate-limit issuance and confirmations. User sends a draft message to the service. Never ask for Telegram login credentials. Never log a draft, key or challenge.
2. The leased MTProto receiver accepts an original private message from a numeric peer. Ignore forwarded proofs, edits, outgoing messages and bot senders. Match the service and digest under row lock, transition issued → observed. Require independent in-browser confirmation by the original actor, displaying the peer. Bind confirmation to the observed peer and challenge revision. Expire or cancel stale requests. Prevent replay with conditional updates and unique live identity links across users.
3. Quick Drive targets that peer. For Channel or Group, require a second scoped challenge plus an independent Telegram check of the linked user's ownership and service rights. Anonymous posts alone prove nothing. Default to private destinations. Recheck on membership changes and before remote work.
4. Separate managed drives record beneficiary, service, peer type and numeric ID, generation, policy, quota and state. Enforce one active owner per destination and service. Use a dedicated managed binding with composite owner/drive and service/identity foreign keys. Preserve personal session ownership checks. Under consistent locks reserve user and service quota including pending uploads and persist the destination snapshot. Never accept a client-supplied peer or service session as authority.
5. The transfer engine resolves the binding server-side. Recheck actor, generation and lease before remote effects and finalization. Avoid holding SQL transactions over network I/O. Reconcile ambiguous publication via receipt before retry. Revocation increments generation, stops queued work and invalidates reads. Disconnect retains catalog metadata and never deletes Telegram messages by default. Rebinding requires fresh proof.
6. Inbox is opt-in. Persist update cursor and deduplicated receipt (service, peer type, peer ID, message ID) together. Ignore service echoes, unpaired senders and unrelated dialogs. Import by reference where supported, with owner quota and a unique catalog origin. Report missing source messages. Never claim browser-level confidentiality for media received in plaintext. Exclude protected content from indexing and automatic previews.

## Coordination, events and recovery

PostgreSQL owns all state transitions, quotas, cursors, fences and a transactional outbox with stable event IDs. Redis holds short-lived throttles, shared queue uniqueness locks and owner/drive/generation-keyed display summaries. Cache loss may increase work. It cannot authorize a read or advance a cursor.

The existing Telegram supervisor owns session I/O. After commit dispatch bounded Laravel jobs for Inbox drains keyed by drive and generation, using unique_for with an expiry and PostgreSQL receipt deduplication. A minute scheduler reclaims expired leases, expires challenges and retries due outbox batches with SKIP LOCKED. Respect FloodWait deadlines, backoff and per-service concurrency. No parallel session client per job. A daily reconciliation checks drift and inactive grants.

Internal hooks after commit include PairingObserved, DriveActivated, AccessRevoked, InboxImported and TransferVerified. Consumers deduplicate event IDs, invalidate summaries, refresh private Reverb views and write sanitized audit records. External hooks are opt-in through existing signed webhook delivery with scoped IDs only. Never broadcast session IDs, chat names, peer IDs, file contents or codes. Retry failed listeners independently.

## Acceptance

Exercise two unrelated users on one service, concurrent confirmations, duplicate updates, revoked membership, worker restart after publication, cache outage, wrong destination, quota races and expired file references. Verify hash round trips on dedicated test accounts only. Confirm that the personal login path remains isolated. Standard mode exposes content to service and chat participants. Private Vault requires browser encryption and independent key recovery review. Telegram availability is not guaranteed. Provide an export and independent backup path.
