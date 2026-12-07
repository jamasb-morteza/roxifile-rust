# RoxiFile Low-Power Native Android Storage Agent (`ROXI-21B.16`)

This module pairs a thin Kotlin/Android lifecycle shell with the shared Rust core in
[`crates/roxifile-mesh-core`](../../crates/roxifile-mesh-core) via UniFFI / JNI.

## Battery & Device-Load Guarantees

1. **Zero busy-polling:** Idle status updates use Android `WorkManager` (`MeshPowerWorker.kt`) with
   `NetworkType.UNMETERED` (Wi-Fi) and `setRequiresBatteryNotLow(true)` plus Doze-compatible
   backoff driven by `AndroidMeshAgentController::recommended_doze_sleep_secs()`.
2. **Scoped Foreground Service:** `MeshTransferForegroundService.kt` starts **only** when the Control
   Plane assigns an active transfer (`should_hold_foreground_service() == true`) and immediately
   calls `stopSelf()` once the transfer queue hits zero.
3. **Confined Storage Access Framework (SAF):** Android routes user-selected shared roots through
   confined `DocumentFile` / app-scoped storage URIs matching `ConfinedRoot` rules — no
   `MANAGE_EXTERNAL_STORAGE` whole-disk permission is required by default.
4. **Zero-Server-Bandwidth Transfers:** Direct LAN (`X25519` + `ChaCha20-Poly1305` AEAD, 64 KiB
   bounded chunk buffers) and `Iroh` QUIC P2P keep Laptop ↔ Phone payloads off the central server.

## Native Cross-Compilation (cargo-ndk)

```bash
cargo ndk -t arm64-v8a -t armeabi-v7a -o app/src/main/jniLibs build -p roxifile-mesh-core --release
```
