#!/usr/bin/env bash
# 配布用 release binary を新規 embedded DB で起動し、再起動後の永続化まで確認する。
set -euo pipefail
ENGINE="${CONTAINER_ENGINE:-docker}"
IMAGE="${1:?usage: smoke-image.sh IMAGE}"
CONTAINER=""
cleanup() {
  if [[ -n "$CONTAINER" ]]; then
    "$ENGINE" logs "$CONTAINER" || true
    "$ENGINE" rm -f "$CONTAINER" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT
CONTAINER=$("$ENGINE" run -d --name "hub-image-smoke-$$" -p 127.0.0.1::3000 \
  -e STUB_AUTH_ALLOWED=true -e AUTO_MIGRATE_ENABLED=true \
  -e CHRONISTA_HUB_DB_URL=surrealkv:///tmp/hub-smoke "$IMAGE")
base_url() {
  local port
  port=$("$ENGINE" port "$CONTAINER" 3000/tcp | sed -n 's/^127\.0\.0\.1://p')
  [[ "$port" =~ ^[0-9]+$ ]]
  printf 'http://127.0.0.1:%s' "$port"
}
wait_for_health() {
  for _ in $(seq 1 30); do
    curl --silent --fail --max-time 2 "$BASE/health/deep" && return 0
    sleep 1
  done
  return 1
}
BASE=$(base_url)
wait_for_health
# イベントの handle は actor_sub 本人（または所属団体）の名義に限る。
EVENTS_JWT='eyJhbGciOiJub25lIn0.eyJzdWIiOiJldmVudHMtZTJlIn0.sig'
curl --silent --show-error --fail --max-time 5 -o /dev/null -X PUT "$BASE/v1/me/handle" \
  -H "Authorization: Bearer $EVENTS_JWT" -H 'Content-Type: application/json' -d '{"handle":"events-e2e"}'
curl --silent --show-error --fail --max-time 5 -X POST "$BASE/v1/events" \
  -H 'Content-Type: application/json' -H 'X-App-Token: app:creo-memories:register_resource' \
  --data '{"event_id":"ev_smoke_1","app_id":"creo-memories","actor_sub":"events-e2e","kind":"resource.created","idempotency":"idem_smoke_1","emitted_at":"2026-11-12T00:00:00Z","resource":{"id":"atlas_smoke","type":"memories-atlas","path":"/creo-memories/atlas_smoke","handle":"events-e2e","visibility":"public","payload":{"title":"Image smoke"},"createdAt":"2026-11-12T00:00:00Z","updatedAt":"2026-11-12T00:00:00Z"}}'
found=false
for _ in $(seq 1 30); do
  if curl --silent --fail --max-time 2 "$BASE/v1/tree/@events-e2e" | grep -q 'atlas_smoke'; then
    found=true
    break
  fi
  sleep 1
done
[[ "$found" == true ]]
MAILBOX_JWT='eyJhbGciOiJub25lIn0.eyJzdWIiOiJtYWlsYm94LWUyZSJ9.sig'
AUTH="Authorization: Bearer $MAILBOX_JWT"
ROOM=$(curl -fs -X POST "$BASE/v1/rooms" -H "$AUTH" -H 'Content-Type: application/json' -d '{"name":"Image mailbox"}' | jq -er '.roomId')
curl -fs -X POST "$BASE/v1/rooms/$ROOM/messages" -H "$AUTH" -H 'Content-Type: application/json' -d '{"body":"image restart","target":"agent@machine"}' | jq -e '.seq == 1'
"$ENGINE" restart "$CONTAINER" >/dev/null
BASE=$(base_url)
wait_for_health
curl --silent --fail --max-time 2 "$BASE/v1/tree/@events-e2e" | grep -q 'atlas_smoke'
curl -fs "$BASE/v1/rooms/$ROOM/messages?after_seq=0" -H "$AUTH" | jq -e '.lastSeq == 1 and .messages[0].body == "image restart" and .messages[0].target == "agent@machine"'
# Web 面は web-builder stage が作った dist を埋め込んでいる（シェル HTML と同一オリジンの資産）。
PAGE=$(curl -fs -H 'Accept: text/html' "$BASE/@anycreative")
grep -q 'id="hub-cfg"' <<<"$PAGE"
JS=$(sed -n 's/.*<script type="module" src="\([^"]*\)".*/\1/p' <<<"$PAGE")
[[ "$JS" == /assets/app.*.js ]]
curl -fs -o /dev/null "$BASE$JS"
echo 'Image smoke passed: health, event ingestion, tree read, restart persistence, web shell + embedded assets'
