# 07. Field（`@handle~slug` 永続台帳・LIVE セッション・入場認可 `join_token`）

> **Status**: Active
> **Related**: `mem_1CiTHRU7Krd5XcPKcF4Fhx`（Creo 正本 Spec `[[hub-addressing]]`）、`mem_1CiPkjSqK3g1rKMcNpmMw1`（Conception）、`mem_1CiSTxS2qWVVG9tfz8VdWR`（2026-12-28 裁定：案 B）、`mem_1CiPkzLnMFjtEA9YExBquk`（Action F1）、`mem_1CiPkzY3WARbhovkJQ3bUe`（Action F2）、`mem_1CiPkzbEzrsoKoV8eSGufr`（Action F3）、`mem_1CiXPBtgGanDF48EEtqdZ1`（初期公開向け UI フラグ `CHRONISTA_HUB_FIELDS_UI_ENABLED`）、[spec 01](./01-presence-and-audience.md)、[spec 02](./02-rooms-and-mailbox.md)、[spec 06](./06-creo-persona.md)
> **How**: [design 09](../design/09-fields.md)、使い方は [guide 07](../guide/07-fields-sdk.md)

## Abstract

ライブ空間・会場（`club-field` サーバがホストし、`FloorBurst` / `Ladyland` / `DarkNight` / `LNX` が集う場）を
2 段フラットアドレス **`@handle~slug`** で指し、Chronista Hub に **永続台帳（箱）** と **揮発 LIVE セッション（稼働状態）** の
2 層を持たせる。箱の作成・権限管理は Hub に一本化し（案 B）、LIVE 接続時の暗黙自動作成は行わない。
入場時は `fields.Join` が現在の公開範囲・メンバーシップ・LIVE 状態を判定し、接続先 `endpoints` と
EdDSA（Ed25519）署名の短命 `join_token`（`role: performer | audience`）を発行する。`club-field` サーバは
`GET /.well-known/hub-jwks.json`（または Unison `fields.GetJwks`）で配られる公開鍵だけでオフライン検証する。

## Motivation

- ローカルの `club-field` サーバ（や将来のクラウド会場）と Hub の名義（`@handle` / `@org`）・Room・メンバー境界を結びつけたい。
- 従来の揮発 `presence`（`kind: "club-field"`）だけでは開演前・終演後に会場の箱が存在せず、入場トークンの署名発行や演者/観客ロール分離も持てなかった。
- 「箱の作成・公開範囲設定（Hub の責務）」と「空間プロセスの稼働 ON/OFF（Machine / `club-field` / LNX / Agent の責務）」を明確に分離することで、人間が Hub GUI から作るときも Agent が CLI / API からトリガーするときも一本の経路に揃える。

## Scope

- **対象（Slice F1 + F2 + F3）**:
  - `migrations/020_fields.surql`（`field` 永続台帳テーブル、`hub_signing_key` Ed25519 署名鍵テーブル）
  - Unison protocol `0.17.0` の `fields` チャネル（台帳 CRUD、LIVE `OpenSession` / `CloseSession`、`Join`、`GetJwks`）および REST `/v1/fields`・`GET /.well-known/hub-jwks.json`
  - `PresenceHub`（`kind: "club-field"`）との LIVE 可視連動（生 `endpoints` は Presence カードには出さず `Join` 通過者にのみ返す）
  - ヘッドレス `club-field` 用の Product Token スコープ（`host_field`）
  - Rust SDK（`chronista-hub-sdk`）・ロビー共通コア（`chronista-hub-lobby-core`）・Apple UniFFI（`chronista-hub-lobby-ffi`）および Lean 4 / Quint 形式検証
  - Web `GET /@<handle>~<slug>` 会場案内シェル（OGP 非漏洩）および Hub 3 面 GUI（Web / Desktop / iOS・visionOS）の `+ Field` 台帳操作・サイドバー 5 セクション構成（`Channels` UI 表記統一）
- **対象外（別 repo）**:
  - `club-field` バイナリ側の `--hub` 自動接続クライアント実装（`club-field` repo 側 CF3）

## Requirements

### 1. アドレス文法（`@handle~slug`）

- 正規形は `@<handle>~<slug>`（例: `@mako~studio`, `@anycreative~live`）。入力時の全角チルダ `〜`（U+301C）/ `～`（U+FF5E）は半角 `~` に正規化する。
- `slug` は `^[a-z0-9][a-z0-9-]{0,62}$`（1〜63 文字、小文字英数字とハイフン、先頭ハイフン不可）で、名義 `owner_user` ごとに一意。
- 名義の `@handle` が改名された場合、取り置き期間中の旧 `@old_handle~slug` での参照・`Join` は現在の名義へ解決し、応答と `join_token` の `field` クレームには現在の正規 `@new_handle~slug` を載せる。

### 2. 台帳層（案 B：明示作成のみ）

- Field 台帳は `field_id`（`fld_...`）、`owner_user`（個人または団体）、`slug`、`title`（1〜100 文字）、`description`（任意、500 文字まで）、`visibility`（`private` 既定 / `shared` / `public`）、`audience`（`{ users, machines, groups }`）、関連 `room_id`（任意、同一名義の `standard` Room のみ）、`performer_users`（追加指名演者の `usr_id`、最大 32 件）を持つ。
- **`CreateField` の `slug` 任意化と自動採番（案 2、`mem_1CiTn5p6RY5oG7LKLsMiwA`）**:
  - `CreateField` の `slug` は省略（または空文字・`null`）でき、明示指定時も先頭の `~` / `〜` / `～` を自動正規化する（`UpdateField.new_slug` も先頭チルダを吸収）。
  - `slug` 未指定時は公開範囲に応じて自動採番する：`visibility == public` かつ `title` に ASCII 英数字が含まれる場合は kebab-case 化（同一名義内で重複時は 4 文字サフィックス付与）、`private` / `shared` または日本語のみの `title` の場合はタイトルを URL に露出させないランダム ID `f-<6文字英数>` を採番する。
- **台帳の作成・更新・削除権限**:
  - 個人名義 `@user~slug`: 本人のみ。
  - 団体名義 `@org~slug`: その団体の `owner` または `admin` のみ（一般 `member` は箱の作成・削除はできず、既存の箱の LIVE ホストと演者参加ができる）。
- 台帳を削除すると、点灯中の LIVE セッションと対応する `PresenceKind::ClubField` カードも即座に消灯する。

### 3. LIVE セッション層（揮発・60 秒猶予）

- `OpenSession` で対象 `@handle~slug`（または `field_id`）に `endpoints`（最大 16 件、各要素 `{ addr, certSha256?, sni? }` またはアドレス文字列）・任意 `occupancy`・任意 `performer` を登録して LIVE 点灯させる。
- **案 B の不変条件**: 台帳に存在しない Field に対する `OpenSession` は自動作成せず `not found` で拒否する。
- **ホスト認可**:
  - User JWT: 個人名義なら本人、団体名義なら団体の active メンバー（`owner` / `admin` / `member`）。`performer_users` に指名されただけの外部ユーザーはホスト不可（エンドポイント乗っ取り防止）。
  - Product Token（`X-App-Token` / Unison app credential）: `host_field`、`host_field:@<owner_handle>`、または `host_field:@<owner_handle>~<slug>` のいずれかの scope を持つ有効トークン。
- Unison チャネルが不意に閉じた場合（または HTTP セッション lease 60 秒が満了した場合）は 60 秒の `grace` に入り、その間に再送されれば途切れず `connected` に戻る。明示的な `CloseSession` は `grace` に入らず即座に消灯する。
- LIVE 中は `PresenceHub` に `kind: "club-field"`（ID = `@handle~slug`、`title` / `occupancy` / `performer` のみ、`endpoint: None`）を投影し、既存の玄関・ロビー購読へ反映する。

### 4. 入場認可と EdDSA `join_token` / JWKS（`fields.Join`）

- **閲覧・入場アクセス認可（`canAccessField`）**:
  - `public`: 未ログイン Guest を含む全員。
  - `private`: オーナー側（個人本人、または団体 active メンバー）のみ。`performer_users` や関連 `room_id` に外部ユーザーが残っていても `private` 中は遮断する。
  - `shared`: オーナー側、`performer_users`、関連 `room_id` の active メンバー、または `audience`（`users` / 接続検証済み `machines` / 所属 `groups`）に該当する認証済みユーザー。
  - アクセス権がない相手には存在有無を漏らさず `not found` を返す。
- **`fields.Join`**:
  - アクセス権があり、かつ現在 LIVE（`connected` または期限内 `grace`）のときのみ成功する（休止中は `field is not live` で拒否）。
  - **ロール導出**: オーナー側または `performer_users` に含まれる認証済みユーザーは `"performer"`、それ以外（関連 Room の観覧メンバー、`audience` の観覧者、`public` の未ログイン Guest）は `"audience"`。
  - **`join_token`（EdDSA JWT、`club-field` `src/auth.rs` 準拠）**:
    - Header: `{ "alg": "EdDSA", "typ": "JWT", "kid": "<kid>" }`
    - Claims: `iss`（Hub issuer）、`aud: "club-field"`、`sub`（認証済みは `usr_id`、未ログイン Guest は `guest:<hex>` — `.`・空白・制御文字を含まない）、`exp`（発行から 300 秒）、`nbf`（発行時刻）、`field`（正規 `@handle~slug`）、`field_id`、`role`（`"performer"` | `"audience"`）、`handle`（認証済みユーザーの handle または `null`）、`persona`（個人の `CreoPersona` があれば `{ "display_name": name, "color": accent }`）。
  - **JWKS 配布**: `GET /.well-known/hub-jwks.json`（および Unison `fields.GetJwks`）で RFC 8037 `OKP` `Ed25519`（`use: "sig"`, `alg: "EdDSA"`, `kid`）の JWK Set を返す。

### 5. Web 会場案内（`/@handle~slug`）と 3 面 GUI

- **UI フィーチャーフラグ（`CHRONISTA_HUB_FIELDS_UI_ENABLED`、既定 `false`、`mem_1CiXPBtgGanDF48EEtqdZ1`）**:
  - `FloorBurst` ストア公開前の初期公開段階では、環境変数 **`CHRONISTA_HUB_FIELDS_UI_ENABLED`**（`"true"` または `"1"`［大文字小文字・前後空白不問］のみ有効、未設定・その他は `false`）で 3 面 UI と Web 会場案内 URL の露出を制御する。
  - **バックエンド常時稼働**: 既定 `false` の間も Unison `fields` チャネル、REST `/v1/fields*`、`GET /.well-known/hub-jwks.json`、および DB `field` / `hub_signing_key` テーブルは 100% 稼働したまま維持する。
  - **既定 `false` 時の挙動**:
    - Server / Web: `<script id="hub-cfg">` に `features: { fields: false }` を注入する。`GET /@<handle>~<slug>`（末尾 `/`・大文字・取り置き中の旧 `@old_handle~slug`・全角チルダ `〜` / `～` を含む）は `301` リダイレクトや会場 OGP を返さず即座に `404 Not Found` シェルを返す。`/@{handle}` 正面玄関では `fields.ListFields` 呼び出し・`Field` セクション・玄関エディタの Field 一覧と `+ Field` フォーム・オンライン状況内の `club-field` カード（および `showPresence` トグル説明文中の `"Field"` 表記）を出さない。
    - Desktop / Apple ロビー: 左サイドバーの `Fields` セクション（および `+ Field`）を非表示にし、`People` → `Machines` → `Channels` → `Organizations` の 4 セクションを表示する。
  - **`true` 時の挙動**: 以下の Web 会場案内 URL と 3 面 GUI（5 セクション構成）がすべて有効になる。
- **会場案内 URL（`GET /@<handle>~<slug>`、`CHRONISTA_HUB_FIELDS_UI_ENABLED=true` 時）**:
  - 全角チルダ（`〜` / `～`）、大文字混じり、末尾 `/`、または取り置き期間中の旧 `@old_handle~slug` は正規 URL `/@<handle>~<slug>` へ `301`（`Cache-Control: no-store`）で案内する。名義自体が存在しない場合のみ `404` を返す。
  - **OGP 非漏洩（zero-existence-oracle）**: 実在かつ `visibility == public` の Field だけ SSR HTML・`<title>`・`og:title` / `og:description` に会場の `title` と `description` を載せる。`private` / `shared` の Field と未登録の `slug` はどちらも同一の最小シェル（見出し `@<handle>~<slug>`・説明 `"Chronista Hub"`）を `200 OK` で返し、未認証 HTTP / OGP クローラに対して非公開会場の存在有無を一切漏らさない。クライアント起動後は Unison `fields.GetField` で閲覧権のある会場情報と LIVE 状態を描画し、LIVE 中は `fields.Join` で入場チケットを発行できる。
- **3 面 GUI（Web / Desktop / iOS・visionOS）**:
  - Web（`/@{handle}` 玄関管理・トップ・会場ページ）、Desktop（`apps/lobby-desktop`）、Apple（`apps/lobby-apple`）のすべてで `+ Field` 作成（左端固定 `~` プレフィックス付きの任意 slug 入力欄、空欄時の公開範囲連動自動採番、個人名義または管理権限を持つ `@org` 名義、公開範囲、同一名義 `standard` Channel 指定）・台帳削除・会場ページ起動を提供する。
  - ロビーの `Fields` 一覧は永続台帳 `fieldRecords` に LIVE `PresenceKind::ClubField` の稼働状態（`connected` / `grace` / `offline`、`occupancy`、`performer`）を重ねた 2 層表示とし、`fields` チャネルを持たない旧 Hub 接続時は従来の `fields`（LIVE のみ）へ自動フォールバックする。
  - ロビー左サイドバーのセクション順は上から `People` → `Machines` → `Fields` → `Channels` → `Organizations`（自己ステータスはヘッダの統合ステータスピルから開くプロフィール Popover / シートへ集約）に揃え、ユーザー向けの画面表記は `Room` / `Rooms` から `Channel` / `Channels` へ統一する（Unison チャネル名 `rooms` や既存 API フィールド名は互換維持）。

## 形式検証

- Lean 4 `formal/lean/FieldAuthzCore.lean`（16 定理、空公理）: 台帳管理境界、ホスト認可と外部演者の乗っ取り防止、Host Token スコープ、`private` の完全遮断、Guest の `audience` 固定、LIVE 必須入場、誤実装 3 種の反例。
- Quint `formal/quint/fields.qnt`（6 モード × 6 シナリオ / 6 不変条件）: 案 B 台帳必須、ホスト認可、明示 `CloseSession` の即消灯、公開範囲降格・Room 除名後の再認可、`performer` ロール厳格付与を比較モードで検査。
