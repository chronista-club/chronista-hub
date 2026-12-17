#!/usr/bin/env bash
# @chronista-club/unison-client を club-unison の固定 rev からビルドして vendor/ に取り込む。
# npm の公開版に WebSocket Mux フォールバックが入るまでの橋渡し。Cargo.toml の club-unison rev と揃える。
#
#   bash apps/hub-web/scripts/vendor-unison-client.sh <rev>
set -euo pipefail

REV="${1:?usage: vendor-unison-client.sh <club-unison commit sha>}"
HERE="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

git clone -q --filter=blob:none https://github.com/chronista-club/club-unison.git "$WORK/src"
git -C "$WORK/src" checkout -q "$REV"
cd "$WORK/src/clients/typescript"
npm ci --ignore-scripts >/dev/null
npm run build >/dev/null

OUT="$HERE/vendor/unison-client"
rm -rf "$OUT"
mkdir -p "$OUT"
cp -R dist "$OUT/dist"
find "$OUT/dist" -name '*.map' -delete
cp LICENSE "$OUT/"
REV="$REV" OUT="$OUT" node -e '
const p = require("./package.json");
const short = process.env.REV.slice(0, 7);
const out = {
  name: p.name, version: `${p.version}-ws-mux.${short}`, description: p.description,
  license: p.license, type: "module", main: "./dist/index.js", module: "./dist/index.js",
  types: "./dist/index.d.ts", exports: p.exports, dependencies: p.dependencies,
  unisonSource: { repo: "https://github.com/chronista-club/club-unison.git", rev: process.env.REV, dir: "clients/typescript" },
};
require("fs").writeFileSync(process.env.OUT + "/package.json", JSON.stringify(out, null, 2) + "\n");
'
echo "vendored @chronista-club/unison-client from club-unison@$REV → $OUT"
