#!/usr/bin/env bash
# Binary e2e — embedded SurrealKV に対し publish → consumer → tree read、
# さらに server 再起動後もデータが残存することを検証する (永続化の核心)。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# 親シェルの環境変数に左右されず、既定（CHRONISTA_HUB_FIELDS_UI_ENABLED 未設定 = false）を検証する。
unset CHRONISTA_HUB_FIELDS_UI_ENABLED

PORT="${PORT:-3999}"
UNISON_ADDR="${CHRONISTA_HUB_UNISON_ADDR:-[::1]:0}"
DB_DIR="$(mktemp -d)/hub.rocksdb"
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/chronista-hub-server"

PID1=""
PID2=""
cleanup() {
  [[ -z "$PID1" ]] || kill "$PID1" 2>/dev/null || true
  [[ -z "$PID2" ]] || kill "$PID2" 2>/dev/null || true
}
trap cleanup EXIT

echo "==> cargo build"
cargo build -q

wait_health() {
  for _ in $(seq 1 50); do
    curl -fs "http://127.0.0.1:$PORT/health" >/dev/null 2>&1 && return 0
    sleep 0.3
  done
  echo "server did not become healthy"; return 1
}

NOW="2026-06-11T00:00:00Z"
EVENT=$(cat <<JSON
{"event_id":"ev_e2e_1","app_id":"creo-memories","actor_sub":"events-e2e","kind":"resource.created","idempotency":"idem_e2e_1","emitted_at":"$NOW","resource":{"id":"atlas_e2e","type":"memories-atlas","path":"/creo-memories/atlas_e2e","handle":"events-e2e","visibility":"public","payload":{"title":"E2E Atlas"},"createdAt":"$NOW","updatedAt":"$NOW"}}
JSON
)

echo "==> boot #1 (auto-migrate)"
# STUB_AUTH_ALLOWED=true: e2e を hermetic に保つ (default は起動時に外部 JWKS を fetch する)。
AUTO_MIGRATE_ENABLED=true STUB_AUTH_ALLOWED=true CHRONISTA_HUB_DB_PATH="$DB_DIR" CHRONISTA_HUB_PORT="$PORT" \
  CHRONISTA_HUB_UNISON_ADDR="$UNISON_ADDR" MIGRATIONS_DIR="$ROOT/migrations" "$BIN" >/tmp/hub-rust-1.log 2>&1 &
PID1=$!
wait_health

# イベントの handle は actor_sub 本人（または所属団体）の名義に限る。
EVENTS_JWT='eyJhbGciOiJub25lIn0.eyJzdWIiOiJldmVudHMtZTJlIn0.sig'
curl -fs -X PUT "http://127.0.0.1:$PORT/v1/me/handle" -H "Authorization: Bearer $EVENTS_JWT" -H 'Content-Type: application/json' -d '{"handle":"events-e2e"}' >/dev/null

echo "==> POST /v1/events"
curl -fs -X POST "http://127.0.0.1:$PORT/v1/events" \
  -H "Content-Type: application/json" \
  -H "X-App-Token: app:creo-memories:register_resource" \
  -d "$EVENT"; echo
sleep 2

echo "==> GET /v1/tree/@events-e2e (before restart)"
BEFORE=$(curl -fs "http://127.0.0.1:$PORT/v1/tree/@events-e2e"); echo "$BEFORE"
echo "$BEFORE" | grep -q "atlas_e2e" || { echo "FAIL: resource not found before restart"; kill $PID1; exit 1; }

# Synthetic unsigned identity is accepted only by the local StubVerifier.
MAILBOX_JWT='eyJhbGciOiJub25lIn0.eyJzdWIiOiJtYWlsYm94LWUyZSJ9.sig'
AUTH="Authorization: Bearer $MAILBOX_JWT"
ROOM=$(curl -fs -X POST "http://127.0.0.1:$PORT/v1/rooms" -H "$AUTH" -H 'Content-Type: application/json' -d '{"name":"Restart mailbox"}' | jq -er '.roomId')
curl -fs -X PUT "http://127.0.0.1:$PORT/v1/me/handle" -H "$AUTH" -H 'Content-Type: application/json' -d '{"handle":"mailbox-e2e"}' >/dev/null
curl -fs -X POST "http://127.0.0.1:$PORT/v1/fields" -H "$AUTH" -H 'Content-Type: application/json' -d '{"slug":"studio","title":"E2E Field","visibility":"public"}' | jq -e '.canonicalAddress == "@mailbox-e2e~studio"' >/dev/null
JWKS_BEFORE=$(curl -fs "http://127.0.0.1:$PORT/.well-known/hub-jwks.json" | jq -er '.keys[0].kid')
MAILBOX="http://127.0.0.1:$PORT/v1/rooms/$ROOM/messages"
MSG=$(curl -fs -X POST "$MAILBOX" -H "$AUTH" -H 'Content-Type: application/json' -d '{"body":"erase","target":"agent@machine"}' | jq -er '.msgId')
curl -fs -X POST "$MAILBOX" -H "$AUTH" -H 'Content-Type: application/json' -d '{"body":"offline delivery","target":"agent@machine"}' | jq -e '.seq == 2'
curl -fs -X DELETE "$MAILBOX/$MSG" -H "$AUTH" | jq -e '.deleted and .body == null and .target == null'

kill $PID1; wait $PID1 2>/dev/null || true
PID1=""

echo "==> boot #2 (no migrate, same DB dir)"
STUB_AUTH_ALLOWED=true CHRONISTA_HUB_DB_PATH="$DB_DIR" CHRONISTA_HUB_PORT="$PORT" \
  CHRONISTA_HUB_UNISON_ADDR="$UNISON_ADDR" "$BIN" >/tmp/hub-rust-2.log 2>&1 &
PID2=$!
wait_health

echo "==> GET /v1/tree/@events-e2e (after restart — must still contain atlas_e2e)"
AFTER=$(curl -fs "http://127.0.0.1:$PORT/v1/tree/@events-e2e"); echo "$AFTER"
curl -fs "$MAILBOX?after_seq=0&limit=1" -H "$AUTH" | jq -e '.lastSeq == 2 and .hasMore and .messages[0].seq == 1 and .messages[0].deleted and .messages[0].body == null and .messages[0].target == null'
curl -fs "$MAILBOX?after_seq=1" -H "$AUTH" | jq -e '.lastSeq == 2 and (.hasMore | not) and .messages[0].body == "offline delivery" and .messages[0].target == "agent@machine"'
curl -fs -X POST "$MAILBOX" -H "$AUTH" -H 'Content-Type: application/json' -d '{"body":"after restart"}' | jq -e '.seq == 3'
curl -fs "http://127.0.0.1:$PORT/v1/fields/@mailbox-e2e~studio" | jq -e '.title == "E2E Field" and .liveness == "offline"' >/dev/null
JWKS_AFTER=$(curl -fs "http://127.0.0.1:$PORT/.well-known/hub-jwks.json" | jq -er '.keys[0].kid')
[[ "$JWKS_BEFORE" == "$JWKS_AFTER" ]] || { echo "FAIL: JWKS kid changed across restart ($JWKS_BEFORE != $JWKS_AFTER)"; exit 1; }

echo "==> Web 面: Creo UI シェルと同一オリジン資産"
PAGE=$(curl -fs -H 'Accept: text/html' "http://127.0.0.1:$PORT/@anycreative")
echo "$PAGE" | grep -q 'id="hub-cfg"' || { echo "FAIL: no hub-cfg on /@anycreative"; exit 1; }
FIELD_WEB_STATUS=$(curl -s -o /dev/null -w '%{http_code}' -H 'Accept: text/html' "http://127.0.0.1:$PORT/@mailbox-e2e~studio")
[[ "$FIELD_WEB_STATUS" == "404" ]] || { echo "FAIL: expected 404 for /@mailbox-e2e~studio when CHRONISTA_HUB_FIELDS_UI_ENABLED is unset, got $FIELD_WEB_STATUS"; exit 1; }
JS=$(echo "$PAGE" | sed -n 's/.*<script type="module" src="\([^"]*\)".*/\1/p')
curl -fs -o /dev/null "http://127.0.0.1:$PORT$JS" || { echo "FAIL: $JS"; exit 1; }
curl -fs "http://127.0.0.1:$PORT/" | jq -e '.service == "chronista-hub"' >/dev/null

if command -v bun >/dev/null 2>&1; then
  echo "==> ブラウザ用 TS SDK ⇄ /unison（Guest の玄関と公開 Room stream）"
  (cd apps/hub-web && { [[ -d node_modules ]] || bun install --frozen-lockfile >/dev/null; } && bun scripts/unison-smoke.mjs "ws://127.0.0.1:$PORT/unison")
else
  echo "==> bun が無いので TS SDK ⇄ /unison は飛ばす"
fi
kill $PID2; wait $PID2 2>/dev/null || true
PID2=""

if echo "$AFTER" | grep -q "atlas_e2e"; then
  echo "✅ E2E PASS — data persisted across restart"
else
  echo "❌ E2E FAIL — data lost on restart"; exit 1
fi
