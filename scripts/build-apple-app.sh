#!/usr/bin/env bash
# build-apple-app.sh — Verifies & builds Chronista Hub (iOS & visionOS) via XcodeGen + UniFFI
#
# Usage:
#   bash scripts/build-apple-app.sh              # Full iOS + visionOS build, test (en/ja) & verify
#   bash scripts/build-apple-app.sh --ci         # CI mode (visionOS built automatically if xros SDK is installed)
#   bash scripts/build-apple-app.sh --skip-tests # Skip XCTest execution
#   bash scripts/build-apple-app.sh --open       # Prepares bindings, icons, Xcode project, and opens Xcode
set -euo pipefail

export PATH="$HOME/.local/share/mise/shims:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

MODE="full"
SKIP_TESTS=false
for arg in "$@"; do
    case "$arg" in
        --open) MODE="open" ;;
        --ci) MODE="ci" ;;
        --skip-tests) SKIP_TESTS=true ;;
        *)
            echo "error: Unknown argument '$arg' (supported: --open, --ci, --skip-tests)" >&2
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

# Resolve monotonically increasing CFBundleVersion (CI run number or git commit count by default).
if [[ -n "${CHRONISTA_HUB_BUILD_NUMBER:-}" ]]; then
    BUILD_NUMBER="${CHRONISTA_HUB_BUILD_NUMBER}"
elif [[ -n "${GITHUB_RUN_NUMBER:-}" ]]; then
    BUILD_NUMBER="${GITHUB_RUN_NUMBER}"
else
    BUILD_NUMBER="$(git -C "${REPO_ROOT}" rev-list --count HEAD 2>/dev/null || echo 1)"
fi
if [[ ! "${BUILD_NUMBER}" =~ ^[1-9][0-9]*$ ]]; then
    echo "error: Invalid BUILD_NUMBER='${BUILD_NUMBER}' (expected positive integer)" >&2
    exit 1
fi
echo "==> Using CFBundleVersion: ${BUILD_NUMBER}"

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
    local bundle_ver
    bundle_ver="$(/usr/libexec/PlistBuddy -c "Print :CFBundleVersion" "${plist_path}")"
    if [[ "${bundle_ver}" != "${BUILD_NUMBER}" ]]; then
        echo "error: ${label} CFBundleVersion='${bundle_ver}' (expected '${BUILD_NUMBER}')" >&2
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
    echo "==> Verified ${label} Info.plist & PrivacyInfo.xcprivacy (Bundle ID=${bundle_id}, Version=${short_ver}, Build=${bundle_ver}, NonExemptEncryption=${exempt}, Tracking=${tracking}, API=${api_type}:${api_reason})"
}

select_ios_simulator() {
    local project_yml="${1:-${APPLE_DIR}/project.yml}"
    local min_ios
    min_ios="$(python3 -c '
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
m = re.search(r"(?m)^\s*deploymentTarget:\s*\n(?:\s+#.*\n)*\s*iOS:\s*\"?(\d+(?:\.\d+)*)\"?", text)
if not m:
    sys.exit("error: deploymentTarget.iOS not found in " + sys.argv[1])
print(m.group(1))
' "${project_yml}")"
    xcrun simctl list devices available -j | python3 -c '
import json, re, sys

def parse_ver(parts):
    nums = [int(p) for p in parts if p is not None]
    while len(nums) < 3:
        nums.append(0)
    return tuple(nums[:3])

min_ver = parse_ver(sys.argv[1].split("."))
devices = json.load(sys.stdin).get("devices", {})
candidates = []
for rt, devs in devices.items():
    if not rt.startswith("com.apple.CoreSimulator.SimRuntime.iOS-"):
        continue
    suffix = rt.removeprefix("com.apple.CoreSimulator.SimRuntime.iOS-")
    m = re.match(r"^(\d+)(?:-(\d+))?(?:-(\d+))?", suffix)
    if not m:
        continue
    rt_ver = parse_ver(m.groups())
    if rt_ver < min_ver:
        continue
    is_standard = bool(re.fullmatch(r"\d+(?:-\d+)*", suffix))
    for dev in devs:
        if not dev.get("isAvailable"):
            continue
        if "iPhone" not in dev.get("name", ""):
            continue
        is_booted = dev.get("state") == "Booted"
        candidates.append((is_booted, is_standard, rt_ver, dev["udid"], dev["name"], rt))
if not candidates:
    sys.exit(1)
candidates.sort(key=lambda c: (c[0], c[1], c[2]), reverse=True)
print(candidates[0][3])
' "${min_ios}"
}

# 3. Build & verify iOS Simulator (including ChronistaHubTests compile check)
echo "==> Building ChronistaHubIOS & ChronistaHubTests (iOS Simulator)"
# Ad-hoc signing grants Simulator Keychain entitlements (avoids errSecMissingEntitlement -34018).
xcodebuild \
    -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
    -scheme ChronistaHubIOS \
    -configuration Debug \
    -destination "generic/platform=iOS Simulator" \
    -derivedDataPath "${DERIVED_DATA}" \
    ARCHS=arm64 \
    ONLY_ACTIVE_ARCH=NO \
    CODE_SIGN_IDENTITY="-" \
    CODE_SIGNING_REQUIRED=NO \
    CURRENT_PROJECT_VERSION="${BUILD_NUMBER}" \
    build-for-testing
verify_plist "${DERIVED_DATA}/Build/Products/Debug-iphonesimulator/ChronistaHub.app/Info.plist" "iOS Simulator"

echo "==> Verifying Apple String Catalog & Swift localization coverage"
bun test "${APPLE_DIR}/scripts/check-localization.test.ts"
bun "${APPLE_DIR}/scripts/check-localization.ts"

if [[ "${SKIP_TESTS}" == "false" ]]; then
    SIM_ID="$(select_ios_simulator || true)"
    if [[ -z "${SIM_ID}" ]]; then
        echo "error: No available iPhone simulator found for ChronistaHubTests" >&2
        exit 1
    fi
    echo "==> Running ChronistaHubTests on iOS Simulator (${SIM_ID}) — en/US"
    xcodebuild \
        -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
        -scheme ChronistaHubIOS \
        -destination "platform=iOS Simulator,id=${SIM_ID}" \
        -derivedDataPath "${DERIVED_DATA}" \
        -only-testing:ChronistaHubTests \
        -testLanguage en \
        -testRegion US \
        test-without-building
    echo "==> Running ChronistaHubTests on iOS Simulator (${SIM_ID}) — ja/JP"
    xcodebuild \
        -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
        -scheme ChronistaHubIOS \
        -destination "platform=iOS Simulator,id=${SIM_ID}" \
        -derivedDataPath "${DERIVED_DATA}" \
        -only-testing:ChronistaHubTests \
        -testLanguage ja \
        -testRegion JP \
        test-without-building
else
    echo "==> Skipping ChronistaHubTests (--skip-tests)"
fi

# 4. Build & verify iOS Device
echo "==> Building ChronistaHubIOS (generic/platform=iOS)"
xcodebuild \
    -project "${APPLE_DIR}/ChronistaHub.xcodeproj" \
    -scheme ChronistaHubIOS \
    -configuration Debug \
    -destination "generic/platform=iOS" \
    -derivedDataPath "${DERIVED_DATA}" \
    CODE_SIGNING_ALLOWED=NO \
    CURRENT_PROJECT_VERSION="${BUILD_NUMBER}" \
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
        CURRENT_PROJECT_VERSION="${BUILD_NUMBER}" \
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
        CURRENT_PROJECT_VERSION="${BUILD_NUMBER}" \
        build
    verify_plist "${DERIVED_DATA}/Build/Products/Debug-xros/ChronistaHub.app/Info.plist" "visionOS Device"
elif [[ "${MODE}" != "ci" ]]; then
    echo "error: xros SDK is not installed" >&2
    exit 1
else
    echo "==> Skipping ChronistaHubVision Device build (xros SDK not installed on runner)"
fi

echo "==> Apple app verification succeeded (Chronista Hub ${CARGO_VERSION})"
