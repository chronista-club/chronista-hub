#!/usr/bin/env bash
# 製品ポータル (apps/site -> https://hub.anycreative.tech) の単体テスト・型検査・本番ビルド・Cloudflare Workers ドライランを一括検証する。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SITE_DIR="$ROOT/apps/site"

export CF_SEND_TELEMETRY=false

cd "$SITE_DIR"
bun install --frozen-lockfile
bun run test
bun run typecheck
bun run build
bunx cf deploy --dry-run
