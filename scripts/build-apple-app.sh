#!/usr/bin/env bash
# build-apple-app.sh — Verifies & builds Chronista Hub (iOS & visionOS) via XcodeGen + UniFFI
#
# Usage:
#   bash scripts/build-apple-app.sh          # Full iOS + visionOS Simulator & Device build verification
#   bash scripts/build-apple-app.sh --ci     # CI mode (visionOS built automatically if xros SDK is installed)
#   bash scripts/build-apple-app.sh --open   # Prepares bindings, icons, Xcode project, and opens Xcode
set -euo pipefail

export PATH="$HOME/.local/share/mise/shims:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

MODE="full"
for arg in "$@"; do
    case "$arg" in
        --open) MODE="open" ;;
        --ci) MODE="ci" ;;
        *)
            echo "error: Unknown argument '$arg' (supported: --open, --ci)" >&2
            exit 1
            ;;
    esac
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APPLE_DIR="${REPO_ROOT}/apps/lobby-apple"
DERIVED_DATA="${APPLE_DIR}/build/DerivedData"

# 1. Verify Cargo.toml workspace version == project.yml MARKETING_VERSION
CARGO_VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "${REPO_ROOT}/Cargo.toml")"
XCODE_VERSION="$(awk -F'"' '/MARKETING_VERSION:/ { print $2; exit }' "${APPLE_DIR}/project.yml")"
if [[ -z "${CARGO_VERSION}" ]] || [[ "${CARGO_VERSION}" != "${XCODE_VERSION}" ]]; then
    echo "error: Version mismatch: Cargo.toml='${CARGO_VERSION}' vs apps/lobby-apple/project.yml='${XCODE_VERSION}'" >&2
    exit 1
fi
echo "==> Verified version parity: ${CARGO_VERSION}"

# 2. Link CreoUI Swift package, generate AppIcons, generate UniFFI bindings, and run XcodeGen
bash "${APPLE_DIR}/scripts/prepare-apple-deps.sh"

# 毎回走らせる: iOS の 1024 PNG（コミット済み・brand_assets.py の生成物）は触らず、
# gitignore の visionOS 3 層スタックだけを現行の図案で描き直す（古い図案が手元に残らない）。
swift "${APPLE_DIR}/scripts/make-appicons.swift"

bash "${APPLE_DIR}/scripts/generate-bindings.sh"

echo "==> Generating ChronistaHub.xcodeproj via XcodeGen"
(cd "${APPLE_DIR}" && xcodegen generate)

if [[ "${MODE}" == "open" ]]; then
    echo "==> Opening ${APPLE_DIR}/ChronistaHub.xcodeproj in Xcode"
    open "${APPLE_DIR}/ChronistaHub.xcodeproj"
    exit 0
fi

verify_plist() {
    local plist_path="$1"
    local label="$2"
    if [[ ! -f "${plist_path}" ]]; then
        echo "error: Missing Info.plist at ${plist_path} (${label})" >&2
        exit 1
    fi
    local bundle_id
    bundle_id="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "${plist_path}")"
    if [[ "${bundle_id}" != "tech.anycreative.hub" ]]; then
        echo "error: ${label} CFBundleIdentifier='${bundle_id}' (expected 'tech.anycreative.hub')" >&2
        exit 1
    fi
    local exempt
    exempt="$(/usr/libexec/PlistBuddy -c "Print :ITSAppUsesNonExemptEncryption" "${plist_path}")"
    if [[ "${exempt}" != "false" ]]; then
        echo "error: ${label} ITSAppUsesNonExemptEncryption='${exempt}' (expected 'false')" >&2
        exit 1
    fi
    local short_ver
    short_ver="$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "${plist_path}")"
    if [[ "${short_ver}" != "${CARGO_VERSION}" ]]; then
        echo "error: ${label} CFBundleShortVersionString='${short_ver}' (expected '${CARGO_VERSION}')" >&2
        exit 1
    fi
    local dev_region
    dev_region="$(/usr/libexec/PlistBuddy -c "Print :CFBundleDevelopmentRegion" "${plist_path}")"
    if [[ "${dev_region}" != "en" ]]; then
        echo "error: ${label} CFBundleDevelopmentRegion='${dev_region}' (expected 'en')" >&2
        exit 1
    fi
    local app_dir
    app_dir="$(dirname "${plist_path}")"
    if [[ ! -f "${app_dir}/ja.lproj/Localizable.strings" ]]; then
        echo "error: Missing compiled Japanese localization at ${app_dir}/ja.lproj/Localizable.strings (${label})" >&2
        exit 1
    fi
    local privacy_path="${app_dir}/PrivacyInfo.xcprivacy"
    if [[ ! -f "${privacy_path}" ]]; then
        echo "error: Missing PrivacyInfo.xcprivacy at ${privacy_path} (${label})" >&2
        exit 1
    fi
    plutil -lint "${privacy_path}" >/dev/null
    local tracking
    tracking="$(/usr/libexec/PlistBuddy -c "Print :NSPrivacyTracking" "${privacy_path}")"
    if [[ "${tracking}" != "false" ]]; then
        echo "error: ${label} NSPrivacyTracking='${tracking}' (expected 'false')" >&2
        exit 1
    fi
    local api_type
    api_type="$(/usr/libexec/PlistBuddy -c "Print :NSPrivacyAccessedAPITypes:0:NSPrivacyAccessedAPIType" "${privacy_path}")"
    local api_reason
    api_reason="$(/usr/libexec/PlistBuddy -c "Print :NSPrivacyAccessedAPITypes:0:NSPrivacyAccessedAPITypeReasons:0" "${privacy_path}")"
    if [[ "${api_type}" != "NSPrivacyAccessedAPICategoryFileTimestamp" ]] || [[ "${api_reason}" != "C617.1" ]]; then
        echo "error: ${label} PrivacyInfo.xcprivacy FileTimestamp declaration mismatch (${api_type} / ${api_reason})" >&2
        exit 1
    fi
    echo "==> Verified ${label} Info.plist & PrivacyInfo.xcprivacy (Bundle ID=${bundle_id}, Version=${short_ver}, NonExemptEncryption=${exempt}, Tracking=${tracking}, API=${api_type}:${api_reason})"
}

# 3. Build & verify iOS Simulator (including ChronistaHubTests compile check)
echo "==> Building ChronistaHubIOS & ChronistaHubTests (iOS Simulator)"
xcodebuild \
    -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
    -scheme ChronistaHubIOS \
    -configuration Debug \
    -destination "generic/platform=iOS Simulator" \
    -derivedDataPath "${DERIVED_DATA}" \
    ARCHS=arm64 \
    ONLY_ACTIVE_ARCH=NO \
    CODE_SIGNING_ALLOWED=NO \
    build-for-testing
verify_plist "${DERIVED_DATA}/Build/Products/Debug-iphonesimulator/ChronistaHub.app/Info.plist" "iOS Simulator"

echo "==> Verifying Apple String Catalog & Swift localization coverage"
bun test "${APPLE_DIR}/scripts/check-localization.test.ts"
bun "${APPLE_DIR}/scripts/check-localization.ts"

# 4. Build & verify iOS Device
echo "==> Building ChronistaHubIOS (generic/platform=iOS)"
xcodebuild \
    -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
    -scheme ChronistaHubIOS \
    -configuration Debug \
    -destination "generic/platform=iOS" \
    -derivedDataPath "${DERIVED_DATA}" \
    CODE_SIGNING_ALLOWED=NO \
    build
verify_plist "${DERIVED_DATA}/Build/Products/Debug-iphoneos/ChronistaHub.app/Info.plist" "iOS Device"

# 5. Build & verify visionOS Simulator and visionOS Device
SDKS="$(xcodebuild -showsdks)"
if grep -q "xrsimulator" <<<"${SDKS}"; then
    echo "==> Building ChronistaHubVision (visionOS Simulator)"
    xcodebuild \
        -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
        -scheme ChronistaHubVision \
        -configuration Debug \
        -destination "generic/platform=visionOS Simulator" \
        -derivedDataPath "${DERIVED_DATA}" \
        ARCHS=arm64 \
        ONLY_ACTIVE_ARCH=NO \
        CODE_SIGNING_ALLOWED=NO \
        build
    verify_plist "${DERIVED_DATA}/Build/Products/Debug-xrsimulator/ChronistaHub.app/Info.plist" "visionOS Simulator"
elif [[ "${MODE}" != "ci" ]]; then
    echo "error: xrsimulator SDK is not installed" >&2
    exit 1
else
    echo "==> Skipping ChronistaHubVision Simulator build (xrsimulator SDK not installed on runner)"
fi

if grep -q "xros" <<<"${SDKS}"; then
    echo "==> Building ChronistaHubVision (generic/platform=visionOS)"
    xcodebuild \
        -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
        -scheme ChronistaHubVision \
        -configuration Debug \
        -destination "generic/platform=visionOS" \
        -derivedDataPath "${DERIVED_DATA}" \
        CODE_SIGNING_ALLOWED=NO \
        build
    verify_plist "${DERIVED_DATA}/Build/Products/Debug-xros/ChronistaHub.app/Info.plist" "visionOS Device"
elif [[ "${MODE}" != "ci" ]]; then
    echo "error: xros SDK is not installed" >&2
    exit 1
else
    echo "==> Skipping ChronistaHubVision Device build (xros SDK not installed on runner)"
fi

echo "==> Apple app verification succeeded (Chronista Hub ${CARGO_VERSION})"
