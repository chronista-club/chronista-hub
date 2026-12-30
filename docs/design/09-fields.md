# 09. Field 台帳・LIVE セッション・EdDSA `join_token`

> **Status**: Active
> **Related**: [spec 07](../spec/07-fields.md)、`mem_1CiPkjSqK3g1rKMcNpmMw1`、`mem_1CiSTxS2qWVVG9tfz8VdWR`、`mem_1CiPkzLnMFjtEA9YExBquk`、`mem_1CiPkzY3WARbhovkJQ3bUe`、`mem_1CiPkzbEzrsoKoV8eSGufr`、`mem_1CiXPBtgGanDF48EEtqdZ1`
> **対象**: `crates/chronista-hub-server/src/fields.rs`, `crates/chronista-hub-server/src/storage/fields.rs`, `crates/chronista-hub-server/src/config.rs`, `crates/chronista-hub-server/src/web.rs`, `crates/chronista-hub-server/src/profile.rs`, `crates/chronista-hub-server/src/unison_server.rs`, `crates/chronista-hub-server/src/app.rs`, `crates/chronista-hub-sdk/src/fields.rs`, `crates/chronista-hub-lobby-core`, `crates/chronista-hub-lobby-ffi`, `apps/hub-web`, `apps/lobby-desktop`, `apps/lobby-apple`, `migrations/020_fields.surql`

## Abstract

[spec 07](../spec/07-fields.md) を実装し、Chronista Hub に `@handle~slug` の永続台帳（SurrealDB `field` テーブル）、揮発 LIVE セッション管理（`FieldLiveHub` ＋ `PresenceHub` 投影）、および `club-field` がオフライン検証できる Ed25519 `join_token` 発行・JWKS 配布（`FieldSigner`）を追加する。

## Architecture

```mermaid
flowchart LR
  subgraph HOST["Machine / Host (club-field / LNX / Agent)"]
    cf["club-field server"]
  end
  subgraph HUB["Chronista Hub"]
    db[("SurrealDB\nfield / hub_signing_key")]
    live["FieldLiveHub\n(endpoints + 60s grace)"]
    pres["PresenceHub\n(kind: club-field, no IP)"]
    sig["FieldSigner\n(aws-lc-rs Ed25519)"]
  end
  subgraph CLIENT["Viewer / Performer (FloorBurst / Ladyland / DarkNight)"]
    fb["Client"]
  end

  cf -- "1. GET /.well-known/hub-jwks.json" --> sig
  cf -- "2. fields.OpenSession (@handle~slug, endpoints)" --> live
  live -- "lookup ledger (Plan B: must exist)" --> db
  live -- "sync card (endpoint=None)" --> pres
  fb -- "3. fields.Join (@handle~slug)" --> HUB
  HUB -- "endpoints + EdDSA join_token (role)" --> fb
  fb -- "4. QUIC presence.Join (join_token)" --> cf
```

- **Data / Calculations / Actions の分離**:
  - `fields.rs` 冒頭に認可の純粋計算核（`can_manage_field`、`can_host_field`、`can_access_field`、`derive_join_role`、`admit_join`）を置き、`formal/lean/FieldAuthzCore.lean` の認可判定と対応させる（`parse_field_address` の文字列正規化、および `admit_join` の拒否理由 `NotFound` / `NotLive` の区別は Rust 側の責務とし、Lean 側は `Option JoinRole` への射影として証明する）。
  - `storage/fields.rs` が SurrealDB トランザクション（台帳 CRUD と署名鍵 seed の初回アトミック初期化）を担う。
  - `fields::ops` が HTTP（`/v1/fields/*`・`/.well-known/hub-jwks.json`）と Unison `fields` チャネルの両方から呼ばれる共通 Action 層となり、`FieldLiveHub` と `PresenceHub` を同期させる。

## Data Model

### `migrations/020_fields.surql`

1. **`field` テーブル（`SCHEMAFULL`）**:
   - record id: `type::record('field', $field_id)`（`fld_<random>`）
   - `slug_key`: `"{owner_user}~{slug}"` に `UNIQUE` インデックスを張り、名義内一意性と `@handle` 改名耐性を両立する（`room.slug_key` と同じ設計）。
   - `audience`: `option<object>`（`users` / `machines` / `groups` がそれぞれ `option<array<string>>`。SurrealDB 3.3.4 / 4.0.0 両対応の `014` + `019` パターン）。
   - `room_id`: `option<string>`。新規指定・変更時のみ同一 SurrealQL トランザクション内で対象 Room が実在・`kind != 'direct'`・同一名義（`org_user ?? created_by == owner_user`）であることを検証する（`room_id` に触れない部分更新では再検証しないため、後から関連 Room が削除されても公開範囲の `private` 降格やタイトル変更は妨げられない）。
   - `performer_users`: `array<string> DEFAULT []`（上限 32 件）。

2. **`hub_signing_key` テーブル（`SCHEMAFULL`）**:
   - record id: `type::record('hub_signing_key', $slot)`（既定スロット `'join_token_ed25519'`）。
   - `kid`: `string`、`seed_b64`: `string`（32-byte Ed25519 seed の URL-safe base64 no-pad）、`created_at`: `datetime`。
   - 環境変数 `HUB_JOIN_TOKEN_KEY`（32-byte seed の base64url）が指定されていれば DB を使わずその鍵を使い、未設定時は `hub_signing_key` から読み出す（無ければ初回自動生成して保存）。これによりローカル開発や `scripts/e2e.sh` のプロセス再起動前後でも `kid` と公開鍵が維持される。

## Implementation

- **Unison `fields` チャネル（protocol `0.17.0`）と HTTP 対応**:
  - `CreateField` / `POST /v1/fields`: `{ handle?, slug?, title, description?, visibility?, audience?, room_id?, performer_users? }`（`handle` 省略時は個人の handle。`slug` 省略・空欄時は `visibility == public` かつ ASCII 英数字を含む `title` なら kebab-case［重複時は 4 文字サフィックス］、それ以外は `f-<6文字英数>` を自動採番し、明示指定時の先頭 `~` / `〜` / `～` も正規化する）。
  - `UpdateField` / `PATCH /v1/fields/{field}`: 台帳の部分更新。SurrealQL トランザクション内で最新行 `$existing` を読み出して変更フラグの立った列のみを更新するため、並行 PATCH が未指定列（`visibility` 等）を巻き戻さない。LIVE 点灯中なら `FieldLiveHub` と `PresenceHub` の可視性・タイトルも即座に更新し、`PresenceHub::bump_memberships()` で購読を再評価させる。
  - `DeleteField` / `DELETE /v1/fields/{field}`: 台帳削除と同時に `FieldLiveHub` / `PresenceHub` から即削除。`FieldLiveHub` の `RwLock` ライフサイクルゲート（`CreateField`・`UpdateField`・`DeleteField`・`OpenSession`・`CloseSession` は `lock_lifecycle` write guard、`GetField`・`ListFields`・`Join` は `read_lifecycle` read guard）に加え、ゲート内で所属情報と台帳を読み `PresenceHub::membership_version` の世代進行（`rooms::ops` の DB コミット直後にインクリメントされるプロセス内世代カウンタ）を照合して再読取することで、除名と新規台帳作成・LIVE 点灯をまたぐ古い所属の混在や削除済み台帳の LIVE 再生成を防ぐ。また団体名義 Field の `PresenceHub` 投影では `org_active:<org_usr_id>` グループを使うことで、`spec 01` の通常団体グループ共有（`guest` ロールを含む）を維持したまま、非公開団体 Field の Presence カード露出を active メンバー（`owner` / `admin` / `member`）のみに限定する。台帳由来の `@handle~slug` カードに対する直接の `presence.Leave` は拒否して `FieldLiveHub` との乖離を防ぎ、閲覧権（`can_access_field`）のない呼び出し元には変更系・セッション系でも `not found` を返して非公開 Field の存在を漏らさない。
  - `GetField` / `GET /v1/fields/{field}`: Guest-safe（`public` は未ログイン可、非公開で権限外は `not found`）。台帳情報に現在の `liveness`（`"offline"` | `"connected"` | `"grace"`）・`occupancy`・`performer` を添えて返す（生 `endpoints` は含めない。`audience` / `performerUsers` は `can_manage_field` を満たす管理者のみに返す）。
  - `ListFields` / `GET /v1/fields`: `handle` 指定時はその名義の可視 Field 一覧、省略時は呼び出し元がアクセス可能なすべての Field（`public` Field + 自分の名義 / 所属 Org 名義 + 関連 Room / `audience` / 指名演者として共有された Field）一覧を LIVE 状態付きで返す。
  - `OpenSession` / `PUT /v1/fields/{field}/session`: ホスト認可（User JWT または `host_field` scope の Product Token）を通し、`FieldLiveHub` に `endpoints`（`addr` + optional `cert_sha256` / `sni`）を登録する。名義の `@handle` 改名後に追加セッションが張られた場合も `PresenceHub::rebind_existing_card` で既存ストリーム集合を保ったまま新アドレスへ付け替える。Unison はチャネル切断で 60 秒 `grace`、HTTP は 60 秒 lease 満了で 60 秒（または lease 期限をセッション終了とした）`grace` に入る。
  - `CloseSession` / `DELETE /v1/fields/{field}/session`: ホスト認可を通し、`grace` を残さず即座に消灯する。
  - `Join` / `POST /v1/fields/{field}/join`: Guest-safe（`public` 会場のみ未ログイン可）。現在の台帳・メンバーシップ・LIVE 状態を評価し、`{ fieldId, field, title, role, endpoints, joinToken, expiresAt }` を返す。個人の `CreoPersona` が保存されていれば `persona: { display_name: name, color: style.accent }` をクレームに添える。
  - `GetJwks` / `GET /.well-known/hub-jwks.json`: `{ "keys": [{ "kty": "OKP", "crv": "Ed25519", "x": "...", "kid": "...", "use": "sig", "alg": "EdDSA" }] }`。

- **UI フィーチャーフラグ（`CHRONISTA_HUB_FIELDS_UI_ENABLED`、既定 `false`）**:
  - **Server + Web**: `Config::from_env` が `parse_fields_ui_enabled`（`"true"` または `"1"`［ASCII 大文字小文字・前後空白不問］のみ `true`）で読み、`build_router_with_features` の `axum::Extension(WebFeatures { fields })` として全 Web ハンドラに配布する（既存の `build_router` / `build_router_with_presence` は `WebFeatures::default()` = `fields: false`）。`web::cfg` は `<script id="hub-cfg">` に `"features": { "fields": <bool> }` を常に出力し、`profile::profile` と `profile_slash` は `!features.fields` のとき `has_field_tilde(&at)` を即 `web::not_found` に落として `301` や OGP を抑止する。`apps/hub-web` は `readConfig` で `features.fields === true` のみ有効と判定し、`App.tsx`（`field` ルートの `not-found` フォールバック）、`FrontDoorPage.tsx`（`ListFields` 抑止・`fields-section` 非表示・`presence-section` からの `club-field` 除外）、`DoorEditor.tsx`（`ListFields` 抑止・Field 一覧および `+ Field` 非表示・`showPresence` 説明文調整）を一括制御する。
  - **Desktop**: `DesktopConfig.fields_ui_enabled`（`CHRONISTA_HUB_FIELDS_UI_ENABLED`、既定 `false`）を `LobbyHostState.features.fields` として WebView へ push し、`<LobbySurface />` が `[data-testid="roster-fields"]` を `<Show when={hostState().features?.fields === true}>` で出し分ける。
  - **Apple**: `HubStore.resolveDefaultConfig(environment:)` が `CHRONISTA_HUB_FIELDS_UI_ENABLED` を `AppleHubConfig.fields_ui_enabled`（既定 `false`）へ反映し、`AppleHubController` が `AppleHubInfo.fields_ui_enabled` へ転写する。Swift 側は `HubStore.isFieldsUiEnabled` と `SidebarSection.visibleSections(fieldsEnabled:)` で `SidebarView` の `fieldsSection` を出し分ける。
  - **腐敗防止（Anti-bit-rot）**: `FloorBurst` ストア公開時にフラグ反転だけで安全に開放できるよう、既存の Field SSR / 3 面 UI テストは `fields = true` 設定下で全件維持し、既定 `false` の非表示・`404` テストを並走させる。

- **Web `/@handle~slug` 会場案内シェルと OGP 非漏洩（`crates/chronista-hub-server/src/profile.rs` / `apps/hub-web`、`WebFeatures.fields == true` 時）**:
  - `GET /@<handle>~<slug>` は `parse_field_address` で正規化し、非正規表記（全角チルダ `〜` / `～`、大文字、末尾 `/`）および取り置き中の旧 handle は正規 `/@<handle>~<slug>` へ `301`（`Cache-Control: no-store`）を返す。
  - 名義が実在する場合、`storage.get_field_by_owner_slug(&u.usr_id, &slug)` が `Some(f)` かつ `f.visibility == Visibility::Public` のときだけ SSR 見出し・`<title>`・OGP メタタグに `f.title` と `f.description` を埋め込む。`private` / `shared` と未登録 `slug` はどちらも同一の最小シェル（`@<handle>~<slug>` / `Chronista Hub`）を `200 OK` で返すことで、HTTP ステータスや OGP から非公開会場の存在有無を判別できない（zero-existence-oracle）。
  - ブラウザ上の `FieldVenuePage`（`apps/hub-web/src/components/FieldVenuePage.tsx`）は `hub-cfg` の `{ page: "field", handle, slug }` を受け、Unison `fields.GetField` で閲覧可能な台帳と LIVE 状態を表示し、LIVE 中は `fields.Join` で `endpoints` と `join_token` を取得する。

- **ロビー共通コア・FFI・3 面 GUI（`chronista-hub-lobby-core` / `lobby-ffi` / `lobby-desktop` / `lobby-apple`）**:
  - `LobbyEngine` は接続時に `UnisonFieldsSession::open(&client).await.ok()` で `fields` チャネルを任意オープンするため、pre-0.17.0 の旧 Hub へ繋いだ場合でも接続全体を落とさず `field_records: []` にフォールバックする。
  - `Actor::publish` は `merge_field_liveness(&s.field_records, &s.roster.fields())` で台帳行（`canonical_address`）に LIVE `PresenceKind::ClubField` カードの `Connected` / `Grace`・`grace_until`・`occupancy`・`performer` を重ね、カード消滅時は即座に `FieldLiveness::Offline` に戻す。
  - Desktop（`open_field_venue_url`）と Apple FFI（`AppleHubController::field_venue_url`）は、外部ブラウザを開く前に `canonical_address` が `@<handle>~<slug>` 形式（小文字英数字とハイフンのみ、`/`・`?`・`#`・空白・制御文字を含まない）であることを検証した上で `validate_browser_url` / `validate_external_url` を通す。

## やってはいけない

- `OpenSession` で未登録の `@handle~slug` を暗黙に自動作成する（案 B 違反・名義/公開範囲の事故原因）。
- `PresenceHub`（`kind: "club-field"`）や `GetField` / `ListFields` のレスポンスに生 `endpoints`（ローカル LAN / Tailscale IP 等）を載せる。`endpoints` は必ず `fields.Join` 認可通過後に `join_token` とセットでのみ返す。
- `join_token` の `sub` クレームに Auth0 の生 `sub`（`.` を含み得る）を入れる。`club-field` の `presence.<sub>.<rest>` スロット境界規則（`.`・空白・制御文字禁止）を守るため、必ず Hub の `usr_id`（`usr_...`）または `guest:<hex>` を使う。
- `private` 会場で `performer_users` や `room_id` 経由の外部ユーザーを通す（`private` はオーナー側以外を完全遮断する）。
- SurrealDB SDK 4 の `SCHEMAFULL` テーブルで `option<T>` 列に `serde_json::json!({ "col": None })`（`Value::Null`）をそのまま bind する（`NULL` になり `Expected none | T but found NULL` で失敗する。`IF $has_col THEN $col ELSE NONE END` で明示的に `NONE` を書く）。
- `GET /@<handle>~<slug>` の未認証 SSR / OGP で `private` / `shared` の会場タイトルを返したり、未登録 `slug` と異なる HTTP ステータス（`403` vs `404` 等）を返して非公開会場の存在オラクルを作る。
- `OpenFieldWeb` / `field_venue_url` で未検証の文字列をそのまま `public_web_url` に連結して外部ブラウザへ渡す（必ず `@handle~slug` 構文検証と外部 URL スキーム検証の両方を通す）。

## Status log

- 2026-12-28: Slice F1 + F2 初版設計（Draft）。
- 2026-12-28: Slice F3（`/@handle~slug` 会場案内シェル、LobbyEngine 2 層マージ、Web / Desktop / iOS・visionOS 3 面 GUI、5 セクション順と `Channel` 表記統一）完了に伴い Active 化。
- 2026-12-28: `v0.19.0` としてリリース出荷。
- 2026-12-28: `CreateField` の optional `slug` 自動採番（案 2：公開範囲連動）と 3 面 GUI 前方固定 `~` 入力欄を追加（`mem_1CiTn5p6RY5oG7LKLsMiwA`、`v0.19.1`）。
- 2026-12-30 (`mem_1CiXPBtgGanDF48EEtqdZ1`): 初期公開向けに 3 面（Web・Desktop・Apple）共通の UI フラグ `CHRONISTA_HUB_FIELDS_UI_ENABLED`（既定 `false`、`GET /@handle~slug` 即 `404`、Unison `fields` / REST `/v1/fields*` / JWKS は常時稼働）を追加。
- 2026-12-30: `v0.21.0` としてリリース出荷。
