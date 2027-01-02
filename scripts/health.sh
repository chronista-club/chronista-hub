#!/usr/bin/env bash
# 常駐指示書（AGENTS.md / CLAUDE.md）のサイズと、主要 Markdown の参照切れを 1 秒以内に自己診断する。
# CI（rust job）とオンデマンドの両方で実行する。問題があれば非ゼロで終わる。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

fail=0
err() { echo "  ✗ $*"; fail=1; }

echo "== 常駐指示書のサイズ"
check_size() { # file limit [must-contain]
  local f=$1 limit=$2 needle=${3:-}
  if [[ ! -f $f ]]; then err "$f が無い"; return; fi
  local size
  size=$(wc -c <"$f" | tr -d ' ')
  local pct=$((size * 100 / limit))
  if ((size > limit)); then
    err "$f: ${size} / ${limit} bytes (${pct}%) — 上限超過"
  else
    echo "  ✓ $f: ${size} / ${limit} bytes (${pct}%)"
  fi
  if [[ -n $needle ]] && ! grep -qF -- "$needle" "$f"; then
    err "$f に '$needle' が無い"
  fi
}
check_size AGENTS.md 8192
check_size CLAUDE.md 512 '@AGENTS.md'

echo "== 参照切れ"
DOCS=(AGENTS.md CLAUDE.md README.md docs/spec/README.md docs/adr/README.md)
REPO_PATH_RE='^(apps/|crates/|scripts/|docs/|migrations/|\.fleetflow/|\.github/|Dockerfile$|Cargo\.toml$)'

# glob・テンプレート表記（* { <）を含むパスは、その手前までの親ディレクトリの存在で確認する。
path_exists() {
  local p=$1
  if [[ $p == *[\*\{\<]* ]]; then
    p=${p%%[\*\{\<]*}
    p=${p%/*}
    [[ -z $p ]] && return 0
    [[ -d $p ]]
  else
    [[ -e $p ]]
  fi
}

for doc in "${DOCS[@]}"; do
  [[ -f $doc ]] || { err "$doc が無い"; continue; }
  dir=$(dirname "$doc")
  n=0
  # fenced code block の中は例示なので見ない。
  body=$(awk '/^[[:space:]]*```/ { fence = !fence; next } !fence { print NR ":" $0 }' "$doc")

  # Markdown リンク [text](target)
  while IFS= read -r hit; do
    [[ -z $hit ]] && continue
    lineno=${hit%%:*}
    target=${hit#*:}
    target=${target#*](}
    target=${target%)}
    target=${target%% *}
    target=${target%%#*}
    case $target in '' | http://* | https://* | mailto:*) continue ;; esac
    n=$((n + 1))
    path_exists "$dir/$target" || err "$doc:$lineno リンク切れ → $target"
  done < <(grep -oE '^[0-9]+:|\]\([^)[:space:]]+( "[^"]*")?\)' <<<"$body" |
    awk '/^[0-9]+:$/ { ln = $0; next } { print ln substr($0, 1) }')

  # backtick 内のリポジトリパス（repo root 基準）
  while IFS= read -r hit; do
    [[ -z $hit ]] && continue
    lineno=${hit%%:*}
    span=${hit#*:}
    span=${span#\`}
    span=${span%\`}
    set -f
    for tok in $span; do
      tok=${tok%[,.:;)]}
      tok=${tok#./}
      [[ $tok =~ $REPO_PATH_RE ]] || continue
      n=$((n + 1))
      path_exists "$tok" || err "$doc:$lineno 存在しないパス → $tok"
    done
    set +f
  done < <(grep -oE '^[0-9]+:|`[^`]+`' <<<"$body" |
    awk '/^[0-9]+:$/ { ln = $0; next } { print ln $0 }')

  echo "  ✓ $doc: ${n} 件の参照を確認"
done

if ((fail)); then
  echo "health: NG"
  exit 1
fi
echo "health: OK"
