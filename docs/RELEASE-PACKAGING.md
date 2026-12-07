# RoxiFile Cross-Platform Release & Packaging

This document describes how the RoxiFile web application server and the native **Storage Mesh Agents** for **Linux**, **Windows**, and **Android** are built, verified, and packaged.

## 1. Web Server & Control Plane (Linux)

```bash
npm ci && npm run build
cargo build --release --locked --features grammers-client
```

Pre-deployment verification gates:

```bash
bash scripts/check-domain-layout.sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -- --test-threads=4
npm run types:check && npm run check && npm run test:frontend
```

## 2. Linux Storage Mesh Agent (`x86_64-unknown-linux-gnu`)

Build the standalone agent binary:

```bash
cargo build --release --locked -p roxifile-mesh-agent
```

Pair once, then install the hardened unprivileged systemd unit at [`deploy/systemd/roxifile-mesh-agent.service`](../deploy/systemd/roxifile-mesh-agent.service):

```bash
sudo cp target/release/roxifile-mesh-agent /usr/local/bin/
roxifile-mesh-agent pair --server https://files.example.com --code "<PAIR_CODE>" --config /etc/roxifile-mesh/agent.json
sudo cp deploy/systemd/roxifile-mesh-agent.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now roxifile-mesh-agent
```

## 3. Windows Storage Mesh Agent (`x86_64-pc-windows-msvc`)

Cross-compile or build natively on Windows (`windows-latest` in CI via [`.github/workflows/release-agents.yml`](../.github/workflows/release-agents.yml)):

```powershell
cargo build --release --locked -p roxifile-mesh-agent
.\roxifile-mesh-agent.exe pair --server https://files.example.com --code "<PAIR_CODE>" --config "$env:LOCALAPPDATA\RoxiFile\agent-config.json"
.\packaging\windows\install-service.ps1 -SharedRoot "$env:USERPROFILE\RoxiFileShared"
```

Pass `-Uninstall` to `install-service.ps1` to remove the scheduled logon task cleanly.

## 4. Android Native Rust Agent (`arm64-v8a`, `armeabi-v7a`)

The Android client ([`clients/android-agent/`](../clients/android-agent/README.md)) combines ~95% Rust (`crates/roxifile-mesh-android` C-ABI `cdylib` over `roxifile-mesh-core`) with a lightweight Kotlin shell (`WorkManager`, `ForegroundService`, Storage Access Framework folder grants, and `roxifile://pair?...` deep links).

Build locally (requires Android SDK, NDK, `gradle`, and `cargo-ndk`) or via GitHub Actions (`android-agent` job in `.github/workflows/release-agents.yml`):

```bash
./clients/android-agent/build-apk.sh
```

## 5. CI / Live Hardware Boundaries

- **Verified locally on Linux:** domain layout, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, Rust unit/integration suites (`roxifile-mesh-core`, `roxifile-mesh-agent`, `roxifile-mesh-android`, web server), frontend `vp check`, `tsc --noEmit`, `tests/frontend/*.test.ts`, and Vite production build.
- **Executed on CI / dedicated hardware:** `x86_64-pc-windows-msvc` `.exe` binary builds and Android NDK `.apk` compilation + emulator/device verification when local Windows SDK, Android SDK/NDK, `adb`, or `cargo-ndk` are absent.
