# RoxiFile Low-Power Native Android Storage Agent (`ROXI-21B.16`)

This Android project pairs a thin Kotlin shell with the native Rust `cdylib` core in
[`crates/roxifile-mesh-android`](../../crates/roxifile-mesh-android) over JNA C-ABI bindings, backed by
[`crates/roxifile-mesh-core`](../../crates/roxifile-mesh-core).

## Architecture & Battery Guarantees

1. **Zero busy-polling:** `MeshPowerWorker.kt` uses Android `WorkManager` with
   `NetworkType.UNMETERED` and `setRequiresBatteryNotLow(true)` plus Doze-safe sleep intervals
   enforced in Rust (`roxifile_mesh_doze_sleep_secs`).
2. **Real Hardware Telemetry:** `DevicePowerReader.kt` checks `ConnectivityManager` unmetered Wi-Fi
   status and `BatteryManager` live percentage and charging state.
3. **Scoped Foreground Service:** `MeshTransferForegroundService.kt` launches **only** when
   `roxifile_mesh_sync_cycle` returns `active_transfers > 0`, and stops itself immediately once idle.
4. **Confined Storage Access Framework (SAF):** `MainActivity.kt` uses `OpenDocumentTree` and
   `takePersistableUriPermission` so users explicitly choose shared folders without granting
   `MANAGE_EXTERNAL_STORAGE`.
5. **Deep-link Pairing (`roxifile://pair?server=...&code=...`):** Supported directly from the Web UI.

## Building APK

```bash
chmod +x build-apk.sh
./build-apk.sh
```
