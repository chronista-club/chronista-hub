#!/usr/bin/env bash
# prepare-apple-deps.sh — Resolves local CreoUI Swift package into apps/lobby-apple/.deps/creo-ui-swift
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APPLE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$APPLE_DIR/../.." && pwd)"

resolve_creo_ui_swift() {
    if [[ -n "${CREO_UI_SWIFT_PATH:-}" ]] && [[ -f "${CREO_UI_SWIFT_PATH}/Package.swift" ]]; then
        (cd "${CREO_UI_SWIFT_PATH}" && pwd)
        return 0
    fi

    local sibling="${REPO_ROOT}/../creo-ui/packages/swift"
    if [[ -f "${sibling}/Package.swift" ]]; then
        (cd "${sibling}" && pwd)
        return 0
    fi

    if command -v git >/dev/null 2>&1; then
        local common_dir
        if common_dir="$(git -C "$REPO_ROOT" rev-parse --git-common-dir 2>/dev/null)"; then
            local common_abs
            common_abs="$(cd "$REPO_ROOT" && cd "$common_dir" && pwd)"
            local main_parent
            main_parent="$(cd "$common_abs/../.." && pwd)"
            local wt_sibling="${main_parent}/creo-ui/packages/swift"
            if [[ -f "${wt_sibling}/Package.swift" ]]; then
                (cd "${wt_sibling}" && pwd)
                return 0
            fi
        fi
    fi

    return 1
}

if ! CREO_UI_RESOLVED="$(resolve_creo_ui_swift)"; then
    echo "error: Could not locate CreoUI Swift package (Package.swift)." >&2
    echo "Checked \$CREO_UI_SWIFT_PATH, \$REPO_ROOT/../creo-ui/packages/swift, and git worktree parent ../creo-ui/packages/swift." >&2
    exit 1
fi

mkdir -p "${APPLE_DIR}/.deps"
ln -sfn "${CREO_UI_RESOLVED}" "${APPLE_DIR}/.deps/creo-ui-swift"
echo "==> Linked CreoUI Swift package: ${APPLE_DIR}/.deps/creo-ui-swift -> ${CREO_UI_RESOLVED}"
