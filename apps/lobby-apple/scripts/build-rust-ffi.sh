#!/usr/bin/env bash
# build-rust-ffi.sh — Xcode Pre-Build phase: builds libchronista_hub_lobby_ffi.a for iOS / visionOS / Simulators
set -euo pipefail

export PATH="$HOME/.local/share/mise/shims:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APPLE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$APPLE_DIR/../.." && pwd)"

if [[ ! -d "${APPLE_DIR}/ChronistaHub/Assets.xcassets" ]] || [[ ! -d "${APPLE_DIR}/ChronistaHub/AssetsVision.xcassets" ]]; then
    swift "${SCRIPT_DIR}/make-appicons.swift"
fi

if [[ ! -f "${APPLE_DIR}/ChronistaHub/Generated/chronista_hub_lobby_ffi.swift" ]] || [[ ! -f "${APPLE_DIR}/ChronistaHub/Generated/chronista_hub_lobby_ffiFFI.h" ]]; then
    bash "${SCRIPT_DIR}/generate-bindings.sh"
fi

PLATFORM_KEY="${PLATFORM_NAME:-iphonesimulator}"
case "${PLATFORM_KEY}" in
    iphoneos)
        RUST_TARGET="aarch64-apple-ios"
        ;;
    iphonesimulator)
        RUST_TARGET="aarch64-apple-ios-sim"
        ;;
    xros)
        RUST_TARGET="aarch64-apple-visionos"
        ;;
    xrsimulator)
        RUST_TARGET="aarch64-apple-visionos-sim"
        ;;
    macosx)
        RUST_TARGET="aarch64-apple-darwin"
        ;;
    *)
        echo "error: Unsupported PLATFORM_NAME=${PLATFORM_KEY}" >&2
        exit 1
        ;;
esac

PROFILE_FLAG=""
PROFILE_DIR="debug"
if [[ "${CONFIGURATION:-Debug}" == "Release" ]]; then
    PROFILE_FLAG="--release"
    PROFILE_DIR="release"
fi

echo "==> Building libchronista_hub_lobby_ffi.a for ${RUST_TARGET} (${PROFILE_DIR})"
(cd "${REPO_ROOT}" && cargo build --locked -p chronista-hub-lobby-ffi --lib --no-default-features --target "${RUST_TARGET}" ${PROFILE_FLAG} < /dev/null)

TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"
mkdir -p "${BUILT_PRODUCTS_DIR}"
cp "${TARGET_DIR}/${RUST_TARGET}/${PROFILE_DIR}/libchronista_hub_lobby_ffi.a" "${BUILT_PRODUCTS_DIR}/libchronista_hub_lobby_ffi.a"
