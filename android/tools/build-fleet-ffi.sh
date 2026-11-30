#!/usr/bin/env bash
# Builds crates/sheprd-fleet-ffi for Android ABIs into android/app/src/main/jniLibs/
# Requires Android NDK (ANDROID_NDK_HOME) and cargo-ndk (`cargo install cargo-ndk`).
set -euo pipefail

cd "$(dirname "$0")/../.."

profile="${PROFILE:-release}"
flag="--release"
if [ "$profile" != "release" ]; then
    flag=""
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
    echo "error: cargo-ndk is required (install with: cargo install cargo-ndk)" >&2
    exit 1
fi

out="android/app/src/main/jniLibs"
mkdir -p "$out"

rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android >/dev/null

cargo ndk \
    -t arm64-v8a \
    -t armeabi-v7a \
    -t x86_64 \
    -o "$out" \
    build --locked $flag -p sheprd-fleet-ffi --lib

echo "Built Android fleet FFI libraries into $out ($profile)"
