# RoxiFile

**Your personal cloud drive, music player, photo gallery, and cross-device storage — all under your own control.**

RoxiFile turns Telegram, your home computers, S3-compatible buckets, and even your Android phone into one clean, private cloud workspace. Instead of handing your data over to third-party cloud subscriptions, you decide where your files live, how they are encrypted, and who can access them.

> **Project status:** **Pre-release (`v0.1.0-alpha`)** — core web cloud, music/gallery players, account security, and desktop/Android packaging are ready for early testing. See the [Roadmap](docs/ROADMAP.md) and [Known Limitations](docs/KNOWN-LIMITATIONS.md) for what is still in progress before `v1.0`.

---

## Why RoxiFile?

### All Your Files in One Place
- **Modern Cloud Drive:** Clean folder navigation, instant file previews (documents, PDFs, images, audio, video), trash & restore, file versions, tags, and smart folders.
- **Unbreakable Uploads & Downloads:** Large transfers pause cleanly, resume automatically after network drops, and verify integrity end-to-end.
- **Duplicate Finder:** Quickly spot identical files taking up extra space and see how much storage you can reclaim.
- **Offline Ready:** Pin important files and playlists to keep them available right inside your browser when you go offline.

### Built-in Music Player & Photo Gallery
- **Personal Music Streaming:** Stream tracks directly with persistent queue playback, playlists, live audio visualizer, and listening statistics.
- **Organized Photo & Video Timeline:** Browse your media by day, filter by album or type, and view originals in a fast lightbox.

### Turn Any Device Into Cloud Storage (Storage Mesh)
- **Connect Your Own Devices:** Pair your Linux server, Windows PC, macOS Mac, or Android phone in seconds with a pairing code or QR/deep link.
- **Direct Local Speed, Zero Server Bottleneck:** Devices on the same Wi-Fi/LAN transfer files directly to each other with end-to-end encryption — file data never passes through a middleman server.
- **Low-Power Android Companion:** Designed from the ground up with battery health in mind (Wi-Fi-only bulk transfers, Doze-friendly sleep, and strict access confined only to the folder you choose).
- **Cross-Device Clipboard:** Optionally share links or snippets across your paired devices with automatic expiration.

### Privacy & Security First
- **Zero-Knowledge Encrypted Vault:** Create an optional browser-side Vault (`ROXIF001`) with a personal recovery kit — the server never sees your vault password or keys.
- **Strong Account Protection:** Sign in with Passkeys, Authenticator TOTP 2FA, one-time recovery codes, or linked Telegram/Google accounts.
- **Flexible Sharing:** Share revocable links, create team/family workspaces, or open upload-only drop links for incoming files.

### Flexible Storage Choices
- **Telegram Storage:** Use Telegram accounts as personal or bot-backed storage with smart speed & retry management.
- **S3-Compatible Object Storage:** Connect MinIO, AWS S3, Cloudflare R2, or any SigV4-compatible bucket directly from Storage Network settings.

### Bilingual & Fast Everywhere
- Built with **English** and **Persian (فارسی)** support out of the box, complete with automatic **LTR / RTL** layouts across desktop and mobile.

---

## Supported Platforms

Every release on [**GitHub Releases**](../../releases) builds packages for:

| Platform | What's Included |
| --- | --- |
| **Web Server (`Linux x86_64`)** | Standalone `roxifile-rust` web application + prebuilt frontend assets |
| **Linux Agent (`x86_64`)** | Lightweight `roxifile-mesh-agent` + hardened `systemd` background service |
| **Windows Agent (`x86_64`)** | `roxifile-mesh-agent.exe` + one-click user startup script (no admin rights needed) |
| **macOS Agent (`Apple Silicon`)** | Native `arm64` `roxifile-mesh-agent` binary |
| **Android App (`APK`)** | Lightweight Android Storage Mesh companion powered by native Rust (`arm64-v8a` & `armeabi-v7a`) |

---

## Quick Start for Developers & Self-Hosters

RoxiFile is powered by **Rust** (`laravel-rust`), **PostgreSQL**, **Redis**, and **React + TypeScript + Tailwind CSS**.

Detailed engineering and operations guides live under `docs/`:
- [Deployment Runbook](docs/DEPLOYMENT.md) — running the web server with PostgreSQL, Redis, and systemd/Docker
- [Release & Cross-Platform Packaging](docs/RELEASE-PACKAGING.md) — building server, desktop agents, and Android APK
- [Testing Guide](docs/TESTING.md) — running Rust, frontend unit, and headless Chromium browser tests
- [Architecture](docs/ARCHITECTURE.md), [Data Model](docs/DATA-MODEL.md) & [Roadmap](docs/ROADMAP.md) — domain layout, database tables, active Telegram focus track, and task checklist
- [Storage Mesh Relay](docs/MESH-RELAY.md) — opt-in Linux self-hosted relay, LAN v2 TLS keys, and control session lifecycle
- [Legacy Data Import](docs/LEGACY-IMPORT.md) — migrating users and folders from the earlier PHP edition
- [Known Limitations](docs/KNOWN-LIMITATIONS.md) — open live Telegram, physical Mesh, benchmark, and security gates before `v1.0`
- [Agent & Contributor Rules](AGENTS.md) — repository conventions and boundaries

## License

See [LICENSE.md](LICENSE.md).
