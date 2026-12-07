#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "cargo-ndk is required (install via: cargo install cargo-ndk)" >&2
  exit 1
fi
if [ -z "${ANDROID_HOME:-}" ] && [ -z "${ANDROID_NDK_HOME:-}" ]; then
  echo "Set ANDROID_HOME and ANDROID_NDK_HOME before building APK." >&2
  exit 1
fi

mkdir -p app/src/main/jniLibs
cargo ndk \
  -t arm64-v8a \
  -t armeabi-v7a \
  -o app/src/main/jniLibs \
  build --manifest-path ../../Cargo.toml -p roxifile-mesh-android --release

gradle assembleDebug
echo "APK built under app/build/outputs/apk/debug/"
