#!/usr/bin/env bash
# 製品ポータル (apps/site) を検査・ビルドして https://hub.anycreative.tech (Cloudflare Workers) へデプロイする（--dry-run 可）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SITE_DIR="$ROOT/apps/site"

export CF_SEND_TELEMETRY=false

DRY_RUN=0
for arg in "$@"; do
  if [[ "$arg" == "--dry-run" ]]; then
    DRY_RUN=1
  fi
done

cd "$SITE_DIR"
if [[ ! -d node_modules ]]; then
  bun install --frozen-lockfile
fi
bun run test
bun run typecheck
bun run build

if ((DRY_RUN)); then
  bunx cf deploy --dry-run
else
  SHA="$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || true)"
  MSG="${SHA:+chronista-hub $SHA}"
  MSG="${MSG:-manual deploy}"
  bunx cf deploy --message "$MSG" "$@"
fi
