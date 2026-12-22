# Trust, Privacy, Telegram Transparency & Consent Center (`ROXI-TRUST`)

Design and product specification, recorded 2026-12-21. **Scheduling:** queued for implementation **after S3** per owner decision ([ROADMAP.md — Current delivery order](ROADMAP.md#current-delivery-order)). This document defines product, UX, and engineering requirements for future agents — it does not imply these items are implemented or verified yet.

## Guiding Principle

> **Do not ask users for blind trust; make privacy verifiable and keep every optional share strictly opt-in.**
>
> *«پیش‌فرض همه چیز خصوصی است. هر زمان خودت خواستی، فقط برای قابلیت‌هایی که انتخاب می‌کنی و فقط در حد نیاز، اجازه می‌دهی — و هر لحظه می‌توانی آن اجازه را پس بگیری.»*

## 1. File & Document Trust (`ROXIF001` vs. Standard Storage)

### Honest Boundary Table

Present a plain-language table in both EN and FA (no buried legal boilerplate) grounded in [ENCRYPTION.md](ENCRYPTION.md), [SECURITY.md](SECURITY.md), and [THREAT-MODEL.md](THREAT-MODEL.md):

| Data category | Where stored | Server/admin technical visibility |
| --- | --- | --- |
| `Protected` files (`ROXIF001` contents & metadata) | Underlying storage provider (ciphertext only) + opaque DB reference | **Cannot read** contents, filename, MIME, tags, or description. Password, vault root key, and private device keys never leave the browser. |
| Standard (non-protected) files & catalog metadata | Underlying storage provider + PostgreSQL | Technically readable by the server/provider as required for server search, previews, Music indexing, and playback. |
| Vault Recovery Kit | User-held portable JSON (`roxifile-recovery-v1`) | Not held in plaintext by the server. Explicitly state: losing both password and Recovery Kit means **even RoxiFile cannot recover the files**. |
| Admin / security operations | `account_security_audit_logs` | Role-gated, current-password confirmed, logged; no direct access to client encryption keys. |
| Web application code | Delivered by the RoxiFile web server | Acknowledge the inherent web-app trust limitation; mitigate via auditable/open crypto, independent audit, and signed desktop/mobile releases over time. |

### Trust Requirements

- **Clear protection badges in UI:** Never label both modes with a single vague "secure" badge. Distinguish `Protected (end-to-end encrypted)` from `Standard (server-searchable)` directly on files, folders, and upload flows.
- **Public plain-language Security & Privacy page (EN/FA):** Summarize the boundary table, key guarantees, known limitations ([KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md)), and verifiable controls without marketing exaggeration.
- **User-facing activity & security view:** Login history, active devices/sessions, connected Telegram sessions, active share links, trusted recipient fingerprints, and one-click revocation.
- **Data ownership & exit path:** Complete export and genuine hard deletion of account data and sessions.
- **Verifiable security:** Publish `/.well-known/security.txt` and a responsible disclosure channel; evaluate open-sourcing or source-available publication of client crypto (`roxif001-crypto.ts`) and Telegram session/runtime adapters; complete the open independent cryptographic review and penetration test (`ROXI-23A`, `ROXI-27A.13`); document Self-Hosting for high-sensitivity users.
- **Operational trust:** Maintain transparent team/operator identity, strict least privilege, auditable support actions, and honest, prompt incident communication.

## 2. Telegram Account Connection Trust

### Honest Technical Reality

Per [TELEGRAM-SESSIONS.md](TELEGRAM-SESSIONS.md), persistent MTProto sessions (`telegram_sessions`) are encrypted at rest with Laravel `APP_KEY` — this is **server-side encryption at rest, not zero-knowledge**, because the server runtime must hold the session key in memory to execute Telegram RPCs on the user's behalf. Never claim the server technically cannot access a connected personal MTProto account while connected.

### Tiered Least-Privilege Connection Picker

Present the lowest-privilege option first when connecting Telegram storage:

1. **Managed Telegram (Quick Drive / Private Channel Drive — `ROXI-MTG`):** Lowest risk; requires **no phone number, OTP, or 2FA password** ([MANAGED-TELEGRAM.md](MANAGED-TELEGRAM.md)).
2. **Personal Bot Token (`--bot`):** Scoped strictly to private channels/groups where the user adds their own bot; zero access to personal chats or contacts.
3. **Personal Account Login (MTProto):** Full capabilities (Saved Messages, zero-reupload import, Music sync) — explicitly labeled with its technical access scope, recommending QR login, a **secondary account** for sensitive setups, and pairing with `ROXIF001` encryption for confidential documents.

### Pre-Login Disclosure & Disconnect UX

- **Pre-login disclosure card (EN/FA)** shown before phone/QR/2FA entry:
  - **2FA password is never stored** (used only for the active challenge).
  - **RPC-only mode:** no background chat monitoring, no unsolicited messages, no contact/chat dumping.
  - Only user-selected chats/channels and explicit actions trigger Telegram requests.
  - Clear recommendation to use a secondary account, bot, managed channel, or `ROXIF001` encryption for sensitive material.
- **Recognizable session name** in Telegram's *Settings → Devices / Active Sessions* (e.g., `RoxiFile Web`) so users can identify and terminate it independently at any time.
- **Honest Disconnect status:** Strictly distinguish *Remotely signed out* from *Disconnected locally (remote sign-out could not be confirmed)* as documented in [TELEGRAM-SESSIONS.md](TELEGRAM-SESSIONS.md). In both cases, provide clear instructions to verify/terminate via *Telegram → Settings → Devices*.
- **True invalidation/deletion:** Disconnecting removes/invalidates the encrypted session snapshot locally and halts all future Telegram requests until explicit re-authentication.
- **Auditability & Self-Hosting:** Keep secret/code/password redaction strict across logs and evaluate publishing or externally auditing `src/domains/telegram/services/{session,runtime}.rs`.

## 3. Consent Center, Optional Data Sharing, Rewards, AI & MCP

Future ecosystem features (music taste insights, user-selected file contributions, points/badges, AI features, and MCP tool integrations) must be governed by strict **privacy-by-design** controls.

### Five Non-Negotiable Rules

1. **True opt-in (default: OFF):** Every optional sharing or integration capability starts disabled and is never bundled into Terms of Service or signup consent.
2. **Granular, per-purpose consent:** Separate independent toggles — never one blanket switch:
   - *Music tastes & recommendations* (metadata such as genre/artist/listening patterns only — never audio bytes, Telegram account IDs, or source chat names).
   - *Selected file/folder contributions* (explicit item selection only — never whole-account defaults).
   - *AI processing* (per-task vs. scoped library access; explicit disclosure of whether data is ever used for model training — default: **never** without a separate opt-in).
   - *MCP / external tool connections* (scoped, expiring, revocable access — read-only vs. read/write, explicit folder/resource scope).
3. **4-line plain-language card before enabling:**
   - **What is shared** (minimum necessary data).
   - **What is *never* shared** (e.g., Telegram ID/phone, `Protected` files, keys, unrelated chats).
   - **Why & where it is used.**
   - **How to disable or delete it.**
4. **Hard `ROXIF001` Protected exclusion:** Protected files and metadata (`protected_header IS NOT NULL OR protected_metadata IS NOT NULL`) are strictly excluded from AI indexing, MCP tools, recommendations, and community sharing. Neither AI nor MCP may ever access Telegram session snapshots or encryption keys.
5. **Ethical rewards & badges (no privacy penalty):** Points, ratings, and badges thank voluntary contributors, but core product features must never be gated behind sharing consent or penalize users who keep everything private.

### Architecture Guidelines for Future Implementation

- **Consent Ledger (`consent_records`):** Track `user_id`, `purpose_key`, `policy_version`, `state` (`granted` / `revoked`), `scope_json`, `granted_at`, `revoked_at`, and immutable audit references. Expanding a purpose's data scope must **not** silently inherit prior consent — require fresh opt-in against the new `policy_version`.
- **Pseudonymization & aggregation:** Decouple music-taste signals from user identity and Telegram peer/account IDs before analytics or recommendation aggregation.
- **Withdrawal semantics:** Revoking consent stops future sharing/access immediately. Clearly distinguish personal revocable records (deleted/stopped) from already-aggregated, non-identifiable statistics.
- **MCP & AI access control:** Build on the scoped, hashed, revocable token model (`api_personal_tokens` — [SECURITY.md](SECURITY.md)), adding folder/resource scoping, expiration, pre-grant preview ("this tool can access N files"), per-call access audit logs, and one-click revocation.
- **Documentation alignment:** All future AI/MCP/sharing features must pass this specification and Phase 23 security gates before release.
