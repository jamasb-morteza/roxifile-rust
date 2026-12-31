# RoxiFile Standalone Local-First Android App & Mesh Agent (`ROXI-MOBILE` / `ROXI-21B.16`)

This Android project pairs a native **Kotlin + Jetpack Compose + Material 3 + Media3** shell
(zero WebView, full EN/FA & RTL/LTR) with two native Rust `cdylib` cores:

- [`crates/roxifile-mobile-core`](../../crates/roxifile-mobile-core) via typed `uniffi 0.33.0`
  Kotlin bindings (`uniffi/roxifile_mobile_core/roxifile_mobile_core.kt`) — local SQLite catalog,
  unified incremental SHA-256 offline cache, `ROXIF001` Vault, battery/Doze budgets, proxy route
  validation, and on-device `grammers-client` MTProto (`RoxiFile Mobile`).
- [`crates/roxifile-mesh-android`](../../crates/roxifile-mesh-android) over JNA C-ABI bindings,
  backed by [`crates/roxifile-mesh-core`](../../crates/roxifile-mesh-core) — low-power LAN/Wi-Fi
  P2P transfers without central server payload relay.

## Architecture & Privacy Guarantees

1. **Zero-account standalone mode (Mode A):** Onboarding, local folders, Files browser, Direct
   Telegram Drive records, background Media3 playback (`RoxiPlaybackService` with lock-screen /
   Bluetooth controls, queue, crossfade & 5-band EQ), Gallery with opt-in default-OFF camera backup
   (`CameraBackupWorker`), on-device `ROXIF001` Vault (`VaultSheet` + `LocalVaultStore`), and offline
   cache reconciliation operate locally with zero RoxiFile Web dependency. Optional server link
   disconnect returns to standalone mode without wiping local drives.
2. **Hardware-backed secret sealing:** `AndroidSecretKeystore.kt` uses Android Keystore
   (`AES/GCM/NoPadding`) to seal per-drive credentials inside `noBackupFilesDir` with
   `android:allowBackup="false"`. Raw secrets are never stored in SQLite, SharedPreferences, or logs.
3. **Plaintext search isolation:** Catalog search strictly excludes `is_protected` (`ROXIF001`) rows.
4. **Zero busy-polling (Mesh P2P):** `MeshPowerWorker.kt` uses Android `WorkManager` with
   `NetworkType.UNMETERED` and `setRequiresBatteryNotLow(true)` plus Doze-safe intervals enforced in
   Rust (`roxifile_mesh_doze_sleep_secs`).
5. **Real Hardware Telemetry & Scoped Foreground Service:** `DevicePowerReader.kt` reads live
   `ConnectivityManager` and `BatteryManager` state; `MeshTransferForegroundService.kt` runs only
   when `active_transfers > 0`.
6. **Confined SAF & Deep-link Pairing:** Uses `OpenDocument` / `OpenDocumentTree` with
   `takePersistableUriPermission` (no `MANAGE_EXTERNAL_STORAGE`), handles
   `roxifile://pair?server=...&code=...` server-paired Mesh links and
   `roxifile://lan?addr=<host>:<port>&id=<transferId>&secret=<base64url>` direct encrypted LAN P2P
   transfers (staging SAF streams in 64 KiB chunks into `cacheDir/lan-send-stage` with SHA-256
   verification and `finally` cleanup; honest Android Doze / iOS foreground-only scope note).
7. **Optional Mode B Server Connect (`RoxiServerApiClient.kt`):** Standalone devices can optionally
   connect to a RoxiFile instance with a scoped, revocable `rxk_*` Bearer token over REST API v1
   (`/api/v1/{openapi.json,files,directories,connections,sharing/*,workspaces/*,media/playlists/*,sync/*}`),
   requiring `https://` for public hosts (`http://` allowed only on localhost/RFC1918/`.local`),
   failing closed on `401`, displaying granted/denied scopes on `403`, and erasing the keystore
   token alias, `sync_cursor_state`, and `remote_catalog_mirror` on non-destructive disconnect
   without wiping local drives.
8. **Four-Path Sharing Delivery, Sharing/Workspaces Hub, Discover & Cross-Device Sync (`ROXI-MOBILE.11–.13`):**
   `ShareItemSheet` recommends among Public Channel Reference (`roxifile://channel?peer=...&msg=...`),
   Direct Mesh P2P, opt-in Cloud Share Bridge, and separate Web Session while preserving `ROXIF001`
   E2EE and honest platform scope notes. `SharingWorkspacesSheet` manages links, incoming saves,
   file requests, workspaces (roles/invites/comments/unread), and E2EE grants. `MusicScreen` adds
   `Discover`, cloud collaborative playlists, follow/like toggles, and `Copy OK` indicators;
   `SettingsScreen` adds revision-fenced cross-device catalog & playback-resume sync.
9. **Music recommendations (`ROXI-MOBILE.14`):** Music → Discover computes Roxi Mix, time-of-day
   picks and forgotten favorites on the device. Playback records completions at 85% and early
   skips below three seconds. Seeking and resuming do not credit the skipped time.
   A linked account can browse public playlists with sharing off. To opt in, enable music taste
   insights in the web Consent Center and tap Sync Taste. Each manual sync replaces the account's
   mobile snapshot with up to 30 artist and recognized genre fingerprints plus play counts and
   completion rates. Fingerprints can be matched against known labels. Withdraw revokes consent
   for the account and clears personal signals. Disconnect keeps local mixes and does not revoke
   consent. See the [API contract](../../docs/API.md#mobile-music-recommendations-roxi-mobile14).
10. **Entitlements & dual-market billing (`ROXI-MOBILE.15`):** `app/build.gradle.kts` enables
    `BuildConfig.ROXIFILE_DISTRIBUTION_CHANNEL` (`-ProxifileDistributionChannel=android_direct_apk|google_play`).
    `SettingsScreen` displays the **Plan & Add-ons** card backed by `RoxiServerApiClient`
    (`/api/v1/billing/{entitlements,catalog,checkout,iap/verify,subscription/cancel}`) and Rust
    `resolve_mobile_billing_policy`, enforcing store-compliant vs. direct-APK dual-market (`iran` /
    `international`) rail rules. Entitlement snapshots are cached locally in SQLite
    (`billing_entitlement_cache`) for offline display and cleared on non-destructive Mode B
    disconnect. See the [API contract](../../docs/API.md#entitlements--dual-market-billing-roxi-mobile15).
    `ROXI-MOBILE.16` extends the cached entitlement schema additively (`hosted_ai_and_mcp`,
    `gates_enforced`), exports `evaluate_mobile_feature_gate` over UniFFI (`roxifile_mobile_core.kt`
    `230K`), and surfaces a **Free Launch Mode** badge in `SettingsScreen` whenever
    `gates_enforced` is `false`.
11. **PLG deep links & offline Listening Wrapped (`ROXI-MOBILE.17`):** `AndroidManifest.xml`
    registers `roxifile://share` and `roxifile://playlist` deep links parsed strictly by
    `PlgDeepLinkParser.kt` (exact single query parameter, no duplicate keys, strict token/ID
    validation). `roxifile-mobile-core` exports `compute_listening_wrapped` over UniFFI
    (`roxifile_mobile_core.kt` `238K`), excluding `is_protected`/`.roxif` items (with ingestion
    refusal as defense in depth) and rendering an escaped EN/FA SVG card. `MusicScreen` adds a
    Monthly/Yearly Wrapped `AlertDialog` with Android `ACTION_SEND` summary sharing. (Committed
    & deployed backend as `d9c1345` on `nl-jamasb`; JVM/UniFFI `PlgAndWrappedTest` **2/2**, **24/24** total.)
12. **Verified Curators & Creator fee FFI (`ROXI-MOBILE.18`):** `AndroidManifest.xml` registers
    `roxifile://curator` (`PlgDeepLink.Curator` in `PlgDeepLinkParser.kt` enforcing exact single
    query parameter, no duplicate keys, and reserved handle rejection). `roxifile-mobile-core`
    exports `FfiCreatorFeeBreakdown`, `calculate_mobile_creator_fee`, and
    `validate_mobile_curator_handle` over UniFFI (`roxifile_mobile_core.kt` `241K`).
    `RoxiServerApiClient.kt` adds `fetchVerifiedCurators` and `fetchMyCreatorOffers`; `MusicScreen`
    surfaces **Verified Curators** inside `Discover` (EN/FA localized). Committed & deployed
    backend as `9c2a70f` on `nl-jamasb` (`ran=134 pending=0`); JVM/UniFFI `PlgAndWrappedTest` **2/2**, **24/24** total.

## Building APKs & Running Tests

Build native Rust libraries (`arm64-v8a` & `armeabi-v7a`) for both crates, regenerate UniFFI Kotlin
bindings, and assemble APKs (`build-apk.sh` auto-selects `/usr/lib/jvm/java-21-openjdk` if
`JAVA_HOME` is unset and forwards `HTTPS_PROXY` to Gradle):

```bash
chmod +x build-apk.sh
./build-apk.sh             # debug APKs under app/build/outputs/apk/debug/
./build-apk.sh --release   # release APKs copied + checksummed under ../../dist/
```

Run JVM & real JNA/UniFFI unit tests (after `cargo build --locked -p roxifile-mobile-core`):

```bash
JAVA_HOME=/usr/lib/jvm/java-21-openjdk gradle testDebugUnitTest --no-daemon
```
