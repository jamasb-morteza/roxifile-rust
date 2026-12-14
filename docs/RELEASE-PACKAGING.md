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

## 5. Multi-Platform GitHub Releases

Pushing any version tag matching `v*` triggers [`.github/workflows/release-agents.yml`](../.github/workflows/release-agents.yml) to build, checksum, and publish a GitHub Release containing:

- **RoxiFile Web Server (`linux-server`):** `roxifile-server-linux-x86_64.tar.gz` (`roxifile-rust` with `grammers-client` + built Vite `public/build/` assets + `.env.example`)
- **Linux Agent (`linux-agent`):** `roxifile-mesh-agent-linux-x86_64.tar.gz` (`roxifile-mesh-agent` + `roxifile-mesh-agent.service`)
- **Windows Agent (`windows-agent`):** `roxifile-mesh-agent-windows-x86_64.zip` (`roxifile-mesh-agent.exe` + `install-service.ps1`)
- **macOS Agent (`macos-agent`):** `roxifile-mesh-agent-macos-arm64.tar.gz` (`roxifile-mesh-agent` for Apple Silicon)
- **Android Agent (`android-agent`):** sideloadable split debug APKs and R8-minified `<10 MB` release APKs (`arm64-v8a` & `armeabi-v7a`) with `.sha256` checksums

Tags containing `-alpha`, `-beta`, or `-rc` are automatically marked as GitHub **Pre-release**.

## 6. CI / Live Hardware Boundaries & 2026-12-14 Release Build Evidence

- **Local reproducible release builder & APK signing:**
  - `bash scripts/build-release-artifacts.sh` builds production Vite+ assets, compiles locked optimized `roxifile-rust` (`--features grammers-client`) and `roxifile-mesh-agent`, and packages checksummed `tar.gz` archives under `dist/`.
  - `clients/android-agent/build-apk.sh --release` builds R8-minified split APKs (`arm64-v8a` & `armeabi-v7a`) and signs & runs `apksigner verify` automatically when `ROXIFILE_ANDROID_KEYSTORE_{PATH,PASSWORD,ALIAS}` + `ROXIFILE_ANDROID_KEY_PASSWORD` are supplied (also wired into `.github/workflows/release-agents.yml` via `secrets.ANDROID_KEYSTORE_*`).
- **2026-12-14 current-HEAD release artifacts verified locally (`dist/`):**
  - `dist/roxifile-server-linux-x86_64.tar.gz` (`28M`, SHA-256 `7c6778cfa239316bedef7f74f8acfcabdd33361823d0870beb6355af3ba66629`; server binary `b7f6893eb0ee1c69ffff156511699fbe97646cb6971e80f599a0df0077c9f2e2`) — passed `ROXIFILE_BIN=target/release/roxifile-rust bash scripts/qa-release-ops.sh` and `qa-security-audit.sh`.
  - `dist/roxifile-mesh-agent-linux-x86_64.tar.gz` (`6.5M`, SHA-256 `71d767bf7c94d5783aa1615fec94437987c314521b9063525f9b0d1cd32a67fd`; agent binary `a73571b6d2c0ab6da587b4ce25bf9e9db2a38a9e73bc4847dd2d217eb7c86bf1`) — passed 200 MiB two-agent E2EE LAN transfer (`bash scripts/qa-bench-200m.sh`).
  - `dist/app-arm64-v8a-release-unsigned.apk` (`8.6M`, SHA-256 `0ea6510cf33219ca428f28791675ef24bd69810c69e7b94b8b9a91e54ec51065`) & `dist/app-armeabi-v7a-release-unsigned.apk` (`6.6M`, SHA-256 `06cda200bb32c43522fbfe4c76cda2ba236fbe3a67557cfe0267761cb9e8486d`); signing + `apksigner verify` validated with a temporary `/tmp` `keytool` keystore (deleted immediately afterward).
- **Executed on CI / dedicated hardware:** `x86_64-pc-windows-msvc` `.exe` binary builds, `aarch64-apple-darwin` macOS agent builds, permanent release keystore APK signing in GitHub secrets, and physical cross-host Mesh transfer UI runs.
