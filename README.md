# Chronista Hub

Node Tree meta-registry for the Chronista ecosystem.

## 何

`chronista.club` 上に展開する **identity + stateful resource meta-registry**。 Creo ID / 各 Chronista product (Memories / VP / CPLP / FleetStage / GFP) の state を navigable な tree として統合し、 universal URL namespace (`chronista.club/@{handle}/...`) を提供する。

## Spec

Node Tree KDL spec (v0.5.0) — [`docs/spec/node-tree.kdl`](./docs/spec/node-tree.kdl)（v0.2 まで World Tree、 ADR-021 で node 語彙へ）

詳細は [`docs/spec/README.md`](./docs/spec/README.md) 参照。

## Architecture

```
┌────────────────────────────────────────┐
│  chronista.club (Chronista Hub)        │
│  ├── /@{handle}/                        │
│  ├── /apps/{app_id}/                    │
│  ├── /node/                             │
│  └── /.well-known/                      │
└───────┬────────────────┬────────────────┘
        │ JWT verify     │ SDK (register event)
        ▼                ▼
id.creo-memories.in     各 product
(Creo ID: auth only)    (state publishers)
```

## Status

v0.22.0（v1.0 出荷前仕上げ）時点で、Server（`crates/chronista-hub-server`）・Web（`apps/hub-web`）・Portal（`apps/site`）・Desktop（`apps/lobby-desktop`）・Apple（`apps/lobby-apple`、iOS / visionOS）を通じて以下が実装済みです:

- **Node registry / federation / relay**: VP などの Unison（QUIC）＋ブラウザ向け WebSocket `/unison`（および任意設定の WebTransport `HUB_WEBTRANSPORT_ADDR` / `HUB_WEBTRANSPORT_URL`）・`relay` チャネル（`CHRONISTA_HUB_FEDERATION_AUTH` 既定 required）。
- **Identity / Handle / Front Door**: `/start`（アプリ名簿）、`/settings`（Creo ID PKCE ログイン・`@handle` 改名: 旧名 100 日取り置き・30 日 cooldown・表示名編集）、`/@{handle}`・`/@{handle}/{slug}` 公開玄関（ADR-024）、2 枚看板 `@anycreative` / `@chronista-club`。
- **Lobby / Collaboration**: Presence & Audience、Organizations & Channels（永続 Mailbox・Machine Agent 個別 `@handle` 宛先指定）、CreoPersona v1、Fields（`CHRONISTA_HUB_FIELDS_UI_ENABLED` 既定 `false`）。
- **App Store / Safety 要件**: Hub アカウント・ユーザーデータ削除（`DELETE /v1/me` / `account.DeleteAccount`、共通 Creo ID は維持）、UGC モデレーション（利用規約同意 `/terms`・双方向ブロック・通報受理・軽量コンテンツフィルタ）、Apple `PrivacyInfo.xcprivacy`・`en`/`ja` ローカライズ（`developmentLanguage: en` + `Localizable.xcstrings`）。
- **未着手（将来）**: Phase 1-5（AC-18: Memories hub-sync）。

機能ごとの契約は [`docs/spec/README.md`](docs/spec/README.md)、変更履歴は [`docs/spec/CHANGELOG.md`](docs/spec/CHANGELOG.md)、Creo ID / Hub / 各アプリの分担は [ADR-023](docs/adr/ADR-023-creo-id-hub-apps-layering.md) を参照してください。

## Server (Rust)

Hub server は **Rust + axum + SurrealDB SDK 4** で実装。live は remote DB、手元の新規 embedded DB は SurrealKV (ADR-022)。
DB は別プロセス不要の in-process embedded。 起動時 `AUTO_MIGRATE_ENABLED=true` で `migrations/*.surql` を
listen 前に適用する。

**build 要件 (system tools)**: `protoc` (club-unison の protobuf build に必須) / `clang`
(SurrealKV の旧 RocksDB 互換ライブラリの bindgen に必須) / `bun` (`chronista-hub-server` の build script が
Web 面 `apps/hub-web` を作って埋め込む。 bun が無い環境では先に作った `apps/hub-web` の `dist/` を使う)。 未導入だと build script が失敗する。

```bash
# macOS (Homebrew)
brew install protobuf llvm
# Debian / Ubuntu
sudo apt-get install -y protobuf-compiler clang
```

```bash
# build / lint / test (SurrealDB は in-process なので別プロセス不要)
cargo build
cargo clippy --all-targets
cargo test

# 起動 (本番想定: Creo ID JWKS で user-jwt を実検証)
AUTO_MIGRATE_ENABLED=true CHRONISTA_HUB_DB_PATH=./data/hub.rocksdb \
  cargo run -p chronista-hub-server

# dev 起動 (無署名 StubVerifier。 JWKS fetch を skip)
STUB_AUTH_ALLOWED=true AUTO_MIGRATE_ENABLED=true CHRONISTA_HUB_DB_PATH=./data/hub.rocksdb \
  cargo run -p chronista-hub-server

# 永続化 e2e (publish → consumer → tree read → 再起動後も残存)
bash scripts/e2e.sh
```

env (DB/migration): `CHRONISTA_HUB_PORT` (default 3000) / `SURREALDB_NAMESPACE` (default `chronista`) /
`SURREALDB_DATABASE` (default `hub`) / `CHRONISTA_HUB_DB_URL` (接続先、 ADR-022) /
`CHRONISTA_HUB_DB_PATH` (DB_URL 未設定時の embedded DB dir。新規は SurrealKV) / `AUTO_MIGRATE_ENABLED` /
`MIGRATIONS_DIR` (default `./migrations`)。

DB 接続先 (ADR-022): `CHRONISTA_HUB_DB_URL` が `surrealkv://<dir>` または旧 `rocksdb://<dir>` なら
embedded、`ws://host:port` なら remote。未設定時は `rocksdb://$CHRONISTA_HUB_DB_PATH`
(default `./data/hub.rocksdb`)。旧 URL を含め、新規 DB は SurrealKV になる。

既存の 3.x embedded DB は、この版への image 更新だけでは移行できない。旧 scratch は維持し、
コピー上での移行検証を別途行う。live の remote client 更新とは分けて扱う。

SDK 互換性は `bash scripts/test-db-compat.sh` で SurrealDB 4.1.5 の使い捨て DB に対して検証する
(Docker が必要。Podman は `CONTAINER_ENGINE=podman` を指定)。embedded debug テストは
`.cargo/config.toml` で上流同様に 24 MB のスレッドスタックを確保する。この設定は配布 image に渡さない。
アプリ自身は Tokio worker を debug 24 MB / release 10 MB で起動する。
remote の signin は `SURREALDB_USERNAME` / `SURREALDB_PASSWORD` / `SURREALDB_AUTH_LEVEL`
(`database` default / `namespace` / `root`)。

DB の見張り (ADR-022 追記、 2026-10-16): 接続は 1 本を共有し、 `CHRONISTA_HUB_DB_CHECK_SECS`
(default 10) ごとに点検する。 remote で問い合わせが通らなければ接続を作り直す。 DB に届かない要求は
503 (`Retry-After: 5`) で、 見張りをすぐ起こす。 要求は 15 秒で打ち切る (読むだけなら 503、 書くなら
504 = 結果は不明)。 `/health` は浅い確認 (200) で `db` に最後の点検結果を載せ、 `/health/deep` は DB に
届かなければ 503 / `status: degraded` (ADR-014)。

## Auth (ADR-002/010)

- **user-jwt**: Creo ID (OIDC) 発行を **JWKS で RS256 + iss + aud(list) + exp** 実検証 (`sub`→`usr_id`)。
- **product-token** (ingestion、 ADR-017): Hub 発行の opaque token (`cht_...`)。 DB には SHA-256 hash
  のみ保存、 平文は発行時一度きり。 検証は in-process DB lookup、 即時 revoke 可。
  `X-App-Token: cht_...` で events を publish する。
- **管理 API** (`HUB_ADMIN_KEY` 設定時のみ有効、 `X-Admin-Key` header):
  `POST /v1/apps/{id}/tokens` (発行) / `POST .../tokens/rotate` (30 日 overlap rotation) /
  `DELETE .../tokens/{token_id}` (即時 revoke) / `GET .../tokens` (一覧)。 未設定なら全て 404。
- **JWKS refresh**: 5 分毎 (`JWKS_REFRESH_SECS`) に background refetch。 失敗時は旧 keys 維持
  — Creo ID の鍵 rotation に再起動なしで追従。
- **dev**: `STUB_AUTH_ALLOWED=true` で無署名 StubVerifier。 `STUB_APP_TOKEN_ALLOWED=true` で
  JWKS mode でも無署名 app-token (`app:<id>:<scopes>`) を受理 (どちらも default false = fail-closed)。

env (auth): `CREO_ID_ISSUER` (default `https://id.creo-memories.in/`) /
`CREO_ID_JWKS_URL` (default `{issuer}.well-known/jwks.json`) /
`CREO_ID_AUDIENCES` (comma 区切り、 default `chronista-hub`) /
`HUB_ADMIN_KEY` (unset = 管理 API 無効) / `JWKS_REFRESH_SECS` (default 300) /
`STUB_AUTH_ALLOWED` (default false) / `STUB_APP_TOKEN_ALLOWED` (default false)。

env (federation): `CHRONISTA_HUB_FEDERATION_AUTH` (default = 認証必須)。匿名の Register / Discover を許すのは
値が `permissive` のときだけで、未設定や誤記は認証必須になる。relay の送信は permissive でも認証が要る。

env (`/settings`): `HUB_CLIENT_ID` (Auth0 の SPA application の client_id、 公開値。 unset = `/settings` は 503) /
`HUB_PUBLIC_URL` (default `https://hub.chronista.club`、 redirect_uri = `{HUB_PUBLIC_URL}/settings`) /
`HUB_LOGIN_AUDIENCE` (default `https://id.anycreative.tech`)。 secret は持たない (PKCE)。
`HUB_LOGIN_AUDIENCE` は `CREO_ID_AUDIENCES` にも入っていること (入っていないと `/v1/me` が 401 になる。
live は 2026-10-08 から入っている)。

### events publish (`POST /v1/events`)

`register_resource` scope を持つ product-token (`X-App-Token: cht_...`) で publish する。
envelope は `event_id` / `app_id` / `kind` (`resource.created|updated|deleted`) /
`idempotency` / `emitted_at` / `actor_sub` + `resource` object を必須とする (`model.rs::validate_envelope`、
`actor_sub` は `app.rs::check_publisher`)。
user JWT では publish できない。`app_id` は token の app と一致し、名簿で active なこと (403)。
`actor_sub` はアプリが本人確認した Creo ID の `sub` で、`resource.handle` は本人か、その人が名義を出せる団体の
claim 済み handle に限る (403 / 404)。`vp-node` / `vp-world` は federation 専用の予約種別 (400)。
別の名義や federation の行を指す更新・削除は、受理されても投影で拒否され dead-letter になる。
受理は **202**、 resource tree への投影は consumer が非同期で行う (publish 直後の read には現れない)。

```bash
curl -X POST http://localhost:3000/v1/events \
  -H "X-App-Token: cht_..." -H "Content-Type: application/json" \
  -d '{
    "event_id": "ev_1",
    "app_id": "creo-memories",
    "actor_sub": "<Creo ID の sub>",
    "kind": "resource.created",
    "idempotency": "idem_1",
    "emitted_at": "2026-06-13T00:00:00Z",
    "resource": {
      "id": "atlas_1",
      "type": "memories-atlas",
      "path": "/creo-memories/atlas_1",
      "handle": "mito",
      "visibility": "public",
      "payload": { "title": "My Atlas" },
      "createdAt": "2026-06-13T00:00:00Z",
      "updatedAt": "2026-06-13T00:00:00Z"
    }
  }'
# → 202 {"accepted":true,"event_id":"ev_1"}
# 投影後: GET /v1/tree/mito (or /v1/tree/@mito、@ は任意) で resource が読める
```

> TS/Bun 版 (旧実装) は branch `feat/persistence-surrealdb` に参照保存。

## Layout

単一 cargo workspace（サーバー・SDK・共通頭脳・デスクトップ / Apple アプリ）。

- `crates/chronista-hub-server` — Hub server（axum + SurrealDB SDK 4 + Unison/QUIC）。`examples/quic_probe.rs` は本番 image 同梱の死活監視
- `crates/chronista-hub-sdk` — Hub client SDK（Presence & Audience、Organization / Room / 永続 Mailbox の HTTP/SSE・Unison 共通クライアント、Unison `account` チャネル。[guide 01](docs/guide/01-presence-sdk.md) / [guide 02](docs/guide/02-rooms-and-mailbox-sdk.md)）
- `crates/chronista-hub-lobby-core` — ロビーアプリ共通の状態エンジン（Creo ID PKCE、既読カーソル、Unison 1 本の `LobbyEngine`。[spec 03](docs/spec/03-unison-lobby.md) / [guide 03](docs/guide/03-lobby-core.md)）
- `crates/chronista-hub-lobby-ffi` — iOS / visionOS 向け UniFFI Rust ブリッジ（`AppleHubController`。[design 06](docs/design/06-lobby-apple.md)）
- `apps/lobby-desktop` — Mac / Windows ネイティブデスクトップロビー（`apps/lobby-desktop/ui`: SolidJS 2 + `@chronista-club/creo-ui` の `<LobbySurface />` 単一 HTML バンドル、`apps/lobby-desktop/native`: `chronista-hub` バイナリ（旧名 `chronista-lobby`）と OS 非依存 `LobbyBridgeHost`。[design 05](docs/design/05-lobby-desktop.md) / [guide 04](docs/guide/04-lobby-desktop.md)）
- `apps/lobby-apple` — iPhone / iPad（iOS）および Apple Vision Pro（visionOS）ネイティブ SwiftUI + `CreoUI` ロビーアプリ `Chronista Hub`（Bundle ID `tech.anycreative.hub`。[design 06](docs/design/06-lobby-apple.md) / [guide 05](docs/guide/05-lobby-apple.md)）
- `assets/brand/` — ブランドアイコンの正本 `source.svg`（案 M3: Metaball Tetrahedron）と生成物（[README](assets/brand/README.md)）
- `migrations/` — SurrealQL migration（forward-only・冪等）
- `scripts/` — `e2e.sh`（再起動永続化）/ `test-db-compat.sh`（SurrealDB 4.1.5）/ `smoke-image.sh` / `build-apple-app.sh`（iOS & visionOS 検証）/ `build-macos-app.sh`（デスクトップ `Chronista Hub.app`）/ `brand_assets.py`（ブランドアイコン生成・`--check`）/ `health.sh`
- `docs/spec/` — Node Tree KDL spec・機能仕様、`docs/design/` — 実装設計、`docs/guide/` — 利用ガイド、`docs/adr/` — 設計判断の記録
- `formal/` — Lean 4 認可核モデル（`formal/lean/`）と Quint 状態機械モデル（`formal/quint/`）
- `.fleetflow/` — live / scratch の配備定義

開発規約と検証コマンドの正本は [`AGENTS.md`](./AGENTS.md)。常駐指示書のサイズと参照切れは `bash scripts/health.sh` で 1 秒以内に自己診断できる。

## Related

- Dependency: [`chronista-club/creo-id`](https://github.com/chronista-club/creo-id) — auth server (JWKS 提供元、 別 repo 維持)

## License

TBD
