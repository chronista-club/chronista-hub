#!/usr/bin/env bash
# generate-bindings.sh — Generates UniFFI Swift bindings & C bridging header into ChronistaHub/Generated/
set -euo pipefail

export PATH="$HOME/.local/share/mise/shims:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APPLE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$APPLE_DIR/../.." && pwd)"
OUT_DIR="${APPLE_DIR}/ChronistaHub/Generated"

mkdir -p "${OUT_DIR}"

echo "==> Building chronista-hub-lobby-ffi host dylib & uniffi-bindgen"
(cd "${REPO_ROOT}" && cargo build --locked -p chronista-hub-lobby-ffi --lib --bin uniffi-bindgen < /dev/null)

TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"
DYLIB_PATH="${TARGET_DIR}/debug/libchronista_hub_lobby_ffi.dylib"
BINDGEN_BIN="${TARGET_DIR}/debug/uniffi-bindgen"

echo "==> Generating Swift UniFFI bindings into ${OUT_DIR}"
"${BINDGEN_BIN}" generate \
    --library "${DYLIB_PATH}" \
    --language swift \
    --out-dir "${OUT_DIR}"
