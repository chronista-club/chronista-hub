#!/usr/bin/env bash
# build-macos-app.sh — デスクトップロビー（bin `chronista-hub`）を macOS の `.app` バンドルに組んで ad-hoc 署名する。
#
# Usage:
#   bash scripts/build-macos-app.sh              # → target/release/bundle/Chronista Hub.app
#   bash scripts/build-macos-app.sh --out DIR    # → DIR/Chronista Hub.app
#
# `/Applications/Chronista Hub.app` には iPad 版（TestFlight）が入っていることがあるので、既定では
# `/Applications` に書かない。アイコン（Contents/Resources/AppIcon.icns）は
# `python3 scripts/brand_assets.py` がコミットした apps/lobby-desktop/native/assets/AppIcon.icns をそのまま使う。
set -euo pipefail

[[ "$(uname -s)" == "Darwin" ]] || { echo "error: macOS でのみ実行できる" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${REPO_ROOT}/target/release/bundle"
while [[ $# -gt 0 ]]; do
    case "$1" in
        --out) OUT_DIR="$2"; shift 2 ;;
        *) echo "error: unknown argument '$1' (supported: --out DIR)" >&2; exit 1 ;;
    esac
done

APP_NAME="Chronista Hub"
BUNDLE_ID="tech.anycreative.hub.desktop"
EXECUTABLE="chronista-hub"
ICNS="${REPO_ROOT}/apps/lobby-desktop/native/assets/AppIcon.icns"
VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "${REPO_ROOT}/Cargo.toml")"
[[ -n "${VERSION}" ]] || { echo "error: Cargo.toml から workspace version を読めない" >&2; exit 1; }
[[ -f "${ICNS}" ]] || { echo "error: ${ICNS} が無い（python3 scripts/brand_assets.py）" >&2; exit 1; }

echo "==> cargo build --release (${EXECUTABLE} ${VERSION})"
(cd "${REPO_ROOT}" && cargo build --locked --release -p chronista-hub-lobby-desktop --bin "${EXECUTABLE}")
BIN="${REPO_ROOT}/target/release/${EXECUTABLE}"

APP="${OUT_DIR}/${APP_NAME}.app"
echo "==> assembling ${APP}"
rm -rf "${APP}"
mkdir -p "${APP}/Contents/MacOS" "${APP}/Contents/Resources"
cp "${BIN}" "${APP}/Contents/MacOS/${EXECUTABLE}"
cp "${ICNS}" "${APP}/Contents/Resources/AppIcon.icns"

cat >"${APP}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>ja</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>${EXECUTABLE}</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST
plutil -lint "${APP}/Contents/Info.plist" >/dev/null

echo "==> ad-hoc codesign"
codesign --force --deep -s - "${APP}"
codesign --verify --deep --strict "${APP}"

echo "==> ${APP}"
echo "    Info.plist: $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "${APP}/Contents/Info.plist") $(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "${APP}/Contents/Info.plist")"
echo "    open \"${APP}\""
