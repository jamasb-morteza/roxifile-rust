# Standalone Local-First Mobile App, Hybrid Cloud & Monetization (`ROXI-MOBILE`)

Design and product specification, recorded 2026-12-22. **Scheduling:** queued as the **Final Stage (Step 5)** — **after S3 and `ROXI-TRUST`** — per owner decision ([ROADMAP.md — Current delivery order](ROADMAP.md#current-delivery-order)). This document defines architecture, product, monetization, and compliance requirements for future implementation — it does not imply these items are implemented or verified yet.

## Guiding Principle

> **Run completely standalone on the user's device with zero RoxiFile Web requirement; connect optionally to the RoxiFile server only for sharing, workspaces, social playlists, cross-device sync, and opt-in intelligence.**
>
> *«اپ موبایل کاملاً مستقل و لوکال روی گوشی با درایوهای تلگرام، موسیقی، گالری، خزانه و Mesh کار می‌کند؛ اتصال به سرور فقط زمانی فعال می‌شود که خود کاربر بخواهد از اشتراک‌گذاری، فضاهای کاری، پلی‌لیست‌های اجتماعی، سینک بین دستگاه‌ها یا پیشنهاد هوشمند موسیقی استفاده کند.»*

## 1. Strategic Rationale

The standalone local-first mobile app resolves two structural bottlenecks inherent to web-only personal Telegram storage:

1. **Personal MTProto trust bottleneck:** On the web, active personal MTProto sessions (`telegram_sessions`) must be encrypted at rest server-side and decrypted in server memory to execute Telegram RPCs ([TRUST-AND-PRIVACY.md](TRUST-AND-PRIVACY.md)). On mobile, the session key **never leaves the user's device** for standalone usage, enabling verifiable local-first trust even for privacy-sensitive users.
2. **Server bandwidth, proxy & `FloodWait` unit economics:** On the web, every upload, download, and stream consumes server egress, spool disk, proxy routes, and account-level rate limits. When mobile communicates directly with Telegram DCs, marginal server bandwidth cost for free personal usage approaches **zero**, funding a generous zero-signup acquisition wedge while cloud, collaboration, sharing, and intelligence layers drive sustainable revenue.

## 2. Dual-Mode Product Architecture

### Mode A — Standalone Local-First (Zero RoxiFile Web / Account Dependency)

Users install the app and operate immediately without creating a RoxiFile account or contacting any RoxiFile server:

- **Direct on-device MTProto engine (Rust `grammers-client`):** Connects directly to personal Telegram accounts, personal bot tokens (`--bot`), and private channel drives, with built-in SOCKS5 / HTTP CONNECT proxy support and system VPN compatibility.
- **Local SQLite catalog:** Stores files, folders, tags, personal playlists, listening history, and offline cache metadata strictly on device.
- **Native background Music Player:** Native audio stacks (Media3/ExoPlayer on Android, AVFoundation on iOS) with lock-screen and Bluetooth controls, queue management, crossfade, equalizer, offline playlist cache, and direct local channel music sync.
- **Gallery & automatic camera backup:** Local media timeline with opt-in camera backup directly to a user-selected Telegram drive or paired LAN Mesh peer.
- **Native Rust `ROXIF001` Vault:** 100% wire- and key-derivation-compatible with [ENCRYPTION.md](ENCRYPTION.md) and `roxif001-crypto.ts` (including `roxifile-recovery-v1` Recovery Kits).
- **Unified Mesh P2P:** Consolidates the existing low-power Android storage agent (`clients/android-agent/`, `ROXI-21B.16`) so users can exchange files directly over Wi-Fi/LAN or QUIC with `roxifile-mesh-agent` peers without routing payload bytes through a central server.

### Mode B — Optional RoxiFile Server Connect (Opt-In Cloud & Social Layer)

When a user chooses to collaborate, publish, or synchronize, they sign in to a RoxiFile server via REST API v1 ([API.md](API.md)) using scoped, expiring, revocable Bearer tokens (`api_personal_tokens`):

- **Sharing & File Requests (`ROXI-15A/C/D/E`):** Public/private links, passwords, expiry, download limits, upload-only File Requests, Save to Library, and verified-device E2EE encrypted share grants.
- **Workspaces (`ROXI-15B/F`):** Team and family shared folders with role hierarchies (`viewer`–`owner`), delegated uploads, comments, activity history, and encrypted workspaces.
- **Social Music & Playlists (`ROXI-16E/F/H`):** Shared, collaborative, and public playlists, follow/like toggles, Discover feed, and opt-in listening statistics.
- **Cross-Device Metadata & Playback Sync (`ROXI-20D`):** Syncs folders, tags, playlists, and playback-resume state across Mobile, Web, and Desktop without uploading raw file payloads.
- **Opt-In Smart Recommendations & Intelligence (`ROXI-21C` + `ROXI-TRUST.11–.15`):** Strictly gated behind the Consent Center; never enabled by default or bundled into signup.

Signing out of Mode B cleanly returns the app to full Mode A standalone operation without wiping local Telegram drives or local personal data.

## 3. Core Technical Invariants & Four-Path Sharing Delivery

### `AUTH_KEY_DUPLICATED` Prevention (`ROXI-21B.22`)

- Mobile **MUST** create, negotiate, and persist its own independent MTProto session with a recognizable Telegram device label (e.g., `RoxiFile Mobile`).
- Store session credentials exclusively in hardware-backed/OS-private secure storage (Android Keystore / iOS Keychain), excluded from unencrypted cloud backups.
- **Never** share, export, or reuse a server-side `auth_key` on a mobile client (or vice versa), preventing `AUTH_KEY_DUPLICATED` invalidation and preserving clean per-device revocation in *Telegram → Settings → Devices*.

### Four-Path Sharing Delivery Model

When a file lives only in a user's *local* Telegram drive and the RoxiFile server holds no personal MTProto session, delivery to a recipient follows one of four explicit paths:

| Path | Best suited for | Server payload bandwidth | Requirement |
| --- | --- | --- | --- |
| **1. Public / Authorized Channel Reference** | Music tracks, public channel media, shared playlists | **Zero** (metadata/locator coordination only) | Item exists in a public or recipient-accessible channel; recipient's app streams via recipient's own Telegram session. |
| **2. Direct Mesh P2P (`ROXI-21B`)** | Large files between RoxiFile app/agent users | **Near zero** (signaling only) | Both peers have RoxiFile app/agent installed and the sender device is online (LAN direct or NAT-traversed QUIC). |
| **3. Always-On Cloud Share Bridge (Pro)** | 24/7 web links for non-Telegram or offline recipients | Metered (TTL-scoped edge storage) | Sender opts in per shared item; mobile uploads only that shared item (or its `ROXIF001` ciphertext) to Managed Telegram (`ROXI-MTG`) or S3/R2 edge cache with explicit TTL and quota. |
| **4. Optional Connected Web Session** | Users who also want full browser access to personal drives | Standard web proxy/spool rules | User explicitly completes a separate Web MTProto login (`ROXI-TRUST.07–.09`). |

### Shared Rust Core & UI Stack Decision Gate

- **Shared Rust Core (`roxifile-mobile-core`):** Consolidate `roxifile-mesh-core`, on-device `grammers-client`, `ROXIF001` cryptography, local SQLite catalog/verification, and API v1 sync into a single workspace crate. Expose typed bindings via **UniFFI** (or `flutter_rust_bridge`) rather than scaling manual JSON `extern "C"` C-ABI shims.
- **UI Stack Decision Gate (RESOLVED 2026-12-30 — owner decision):**
  - **Selected: Option B — Android-first Native (Kotlin + Jetpack Compose + Media3):** Extends the existing [clients/android-agent](../clients/android-agent/README.md) codebase (Android SDK/NDK 29/JDK/Gradle/cargo-ndk already installed) for maximum control over Doze, SAF, foreground services, and small APK footprint, consuming the typed UniFFI bindings from `crates/roxifile-mobile-core`, followed by SwiftUI on iOS over the same UniFFI core (`roxifile_mobile_core.swift` + C header/modulemap verified).
  - *Not selected:* Option A — Flutter (not installed in the current build environment).
  - *Rejected:* WebView/PWA wrappers (e.g., Capacitor/Tauri Mobile) are excluded for the flagship mobile app due to background audio reliability, large gallery performance, SAF confinement, and Doze constraints.
- **Honest iOS Background Scope:** iOS does not permit always-on arbitrary background Mesh server daemons. On iOS, scope guarantees to full Local-First client usage, native background audio playback, and foreground/charging-window backups — never promise 24/7 background Mesh hosting on iOS (aligned with `ROXI-21B.16`).

## 4. Product Positioning & Product-Led Growth (PLG) Flywheel

- **Music drives daily habit (DAU); Files, Gallery, and Vault drive retention:** Telegram users already store large audio libraries in channels and Saved Messages, while Telegram's built-in player lacks playlists, ratings, tags, offline organization, crossfade, recommendations, and structured sharing.
- **Zero-friction acquisition wedge:** Standalone mode requires zero signup and zero server trust, reducing onboarding drop-off to near zero.
- **Core viral loops:**
  1. Sync local Telegram music channels and build playlists in one flow.
  2. Share a **branded public playlist page** or monthly/yearly **Listening Wrapped** card to Telegram or social feeds.
  3. Recipients land on a clean web preview with **Open in RoxiFile / Save to My Library** deep-link handoff, install free without forced signup, and repeat the loop.
  4. The same loop applies to **branded file share download pages** and **File Requests** (photographers, educators, designers, researchers).

## 5. Monetization Architecture (Zero Privacy Penalty)

Consistent with Principle 5 of [TRUST-AND-PRIVACY.md](TRUST-AND-PRIVACY.md), core privacy, standalone local drives, and basic functionality are **never** gated behind data-sharing consent or paywalled behind dark patterns. Monetization targets convenience, always-on cloud infrastructure, collaboration, intelligence, and creator tools.

### Tier 1 — Free (Personal Local-First Acquisition Engine)

- Unlimited local Telegram drives (personal account, bot token, private channels) — near-zero marginal server cost.
- Files, Gallery, and native Music Player with base offline cache cap.
- Single local `ROXIF001` Vault and direct LAN Mesh P2P.
- Limited short-expiry branded share links (e.g., 7-day TTL) and basic public playlist sharing.

### Tier 2 — RoxiFile Plus / Pro (B2C Subscription; Dual IRR/Toman + USD/EUR)

- **Music Pro & Discovery:** Personalized mixes (*Roxi Mix*, mood/time-of-day, forgotten favorites), opt-in Taste Graph discovery & friend *Blend* playlists, smart auto-tagging and duplicate cleanup (`ROXI-21C.04`), unlimited Wi-Fi offline playlist sync, parametric EQ, advanced listening stats & Wrapped cards, and unlimited playlist snapshots.
- **Sharing Pro:** Always-On Cloud Share Bridge (`ROXI-MTG` or S3/R2 edge cache), custom expiration, passwords, download limits, branded share pages / custom domains, expanded File Requests, and E2EE encrypted share grants (`ROXI-15E`).
- **Cross-Device Sync, Automation & AI:** Instant metadata/playlist/playback-resume sync across Mobile/Web/Desktop, automated camera photo backup, multi-account drives and mirrored storage pools, managed WAN Mesh relay (`roxifile-mesh-relay`), hosted AI semantic/OCR search, and higher API/Webhook/MCP quotas.

### Tier 3 — RoxiFile Workspaces / Teams (B2B / Prosumer)

- Per-workspace or per-seat pricing for studios, content/music teams, agencies, research groups, and families.
- Role-based workspaces (`viewer`–`owner`), delegated uploads, comments, activity audit logs, and encrypted workspaces (`ROXI-15F`).
- White-label client File Request portals and pooled team storage (office NAS + S3/R2 + Managed Telegram).

### Tier 4 — Creator & Music Curator Ecosystem (Opt-In Expansion)

- **Paywalled Share Links & Creator File Packs:** Transaction fee (target 5–10%) allowing photographers, educators, designers, podcasters, and independent artists to sell their own original files, courses, presets, or albums through RoxiFile Share Links or paid Workspaces.
- **Roxi Curators:** Verified music curator profiles with audience analytics (`ROXI-16H`), follower discovery, and opt-in fan tipping / subscriber-only playlists (target 10–15% platform fee on original/authorized offerings).

### Tier 5 — Usage-Based Add-Ons

- **Hot Edge Storage Packs (S3/R2):** 50 GB–1 TB tiers for fast public share downloads, gallery previews, and verified backup replicas alongside cold Telegram storage.
- **Hosted AI Credit Packs:** OCR, semantic indexing, lyrics/text extraction, and scoped TTS API (`ROXI-21C.07`) usage for users who do not run local Ollama.

## 6. Three-Layer Privacy-Preserving Music Recommendation Engine

1. **Layer 1 — On-Device Personal Intelligence (Free, zero server egress):** Computes mixes from the user's own local library using completion rate (`>= 85%`), early skips (`< 3s`), replays, listening time-of-day, ratings, and tags. Zero bytes leave the device.
2. **Layer 2 — Opt-In Pseudonymized Collaborative Filtering (`ROXI-TRUST.13`):** Disabled by default and governed by the Consent Center. Shares only anonymized co-listening signals keyed by normalized metadata fingerprints (e.g., hashed `artist + title + duration`). Never transmits audio bytes, user identity, Telegram account/peer IDs, source chat names, or `ROXIF001` Protected tracks.
3. **Layer 3 — Public Playlist & Curator Graph (`ROXI-16F.07`):** Matches users to public community playlists and verified curators aligned with opted-in taste clusters — forming a defensible network-effect moat beyond commodity UI playback.

## 7. Legal, Platform & Store Compliance Guardrails

- **Strict BYOS & Copyright Boundary:** RoxiFile is positioned and monetized strictly as a **Bring Your Own Storage (BYOS)** personal cloud, media organizer, collaboration suite, and original-creator monetization platform — **never** as an unlicensed music streaming catalog or paid gateway to copyrighted Telegram channel media. Public discovery and curator features must enforce `copy_authorized` flags and implement copyright/DMCA report and takedown workflows.
- **Dual-Market Distribution & Billing:**
  - *International:* Standard web-linked subscriptions plus Google Play Billing / Apple App Store IAP where store policies require in-app digital purchases.
  - *Iran:* Direct signed Android APK distribution (building on existing release APK tooling in `clients/android-agent/`), local Iranian payment gateways via web checkout, and optional local store listings (Bazaar / Myket).
- **Multi-Storage Resilience:** Keep Telegram, Local/Mesh, and S3/R2 as peer storage providers in the mobile app so product value is never 100% exposed to single-provider policy changes.
- **Telegram ToS & Operational Hygiene:** Use official mobile client `api_id`/`api_hash`, honest session naming (`RoxiFile Mobile`), strict `FloodWait` backoff, zero unsolicited messaging, and zero unauthorized scraping.
