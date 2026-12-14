#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

mode="debug"
if [[ "${1:-}" == "--release" ]]; then
  mode="release"
elif [[ -n "${1:-}" ]]; then
  echo "Usage: $0 [--release]" >&2
  exit 2
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "cargo-ndk is required (install via: cargo install cargo-ndk)" >&2
  exit 1
fi
android_home="${ANDROID_HOME:-$HOME/Android/Sdk}"
if [[ ! -d "$android_home" ]]; then
  echo "Set ANDROID_HOME before building APK." >&2
  exit 1
fi
export ANDROID_HOME="$android_home"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  ndk_dir="$(ls -1d "$ANDROID_HOME/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
  if [[ -z "$ndk_dir" ]]; then
    echo "Set ANDROID_NDK_HOME before building APK." >&2
    exit 1
  fi
  export ANDROID_NDK_HOME="$ndk_dir"
fi

mkdir -p app/src/main/jniLibs
cargo ndk \
  -t arm64-v8a \
  -t armeabi-v7a \
  -o app/src/main/jniLibs \
  build --manifest-path ../../Cargo.toml -p roxifile-mesh-android --release

if [[ "$mode" == "release" ]]; then
  gradle assembleRelease --no-daemon
  mkdir -p ../../dist
  cp -f app/build/outputs/apk/release/*.apk ../../dist/
  apksigner_bin="$(find "$ANDROID_HOME/build-tools" -name apksigner 2>/dev/null | sort -V | tail -n 1 || true)"
  (
    cd ../../dist
    for apk in app-*-release*.apk; do
      [[ -f "$apk" ]] || continue
      if [[ -n "${ROXIFILE_ANDROID_KEYSTORE_PATH:-}" && -n "$apksigner_bin" ]]; then
        "$apksigner_bin" verify --verbose "$apk" >/dev/null
      fi
      sha256sum "$apk" >"${apk}.sha256"
    done
  )
  echo "Release APKs copied and checksummed under ../../dist/"
else
  gradle assembleDebug --no-daemon
  echo "APK built under app/build/outputs/apk/debug/"
fi
