# 07. Field（`@handle~slug`）を Rust SDK / HTTP から使う

> **What**: [spec 07](../spec/07-fields.md) / **How**: [design 09](../design/09-fields.md)

## Overview

`chronista-hub-sdk` の `UnisonFieldsSession`（または HTTP `/v1/fields`）を使うと、以下の 3 ステップでローカルの `club-field` サーバと Chronista Hub を結びつけられます：

1. **箱（台帳 `@handle~slug`）を作る**（Hub 3 面 GUI の `+ Field` または SDK `create_field`）
2. **ローカル `club-field` を LIVE 点灯させる**（JWKS 取得 ＋ `open_session`）
3. **クライアント（`FloorBurst` / `Ladyland` / `DarkNight` / Web 会場ページ `/@handle~slug`）が入場する**（`join_field` で `endpoints` と `join_token` を取得）

## Prerequisites

- オーナー（または所属 Organization の `owner` / `admin`）の Creo ID User JWT（ヘッドレス運用時は `host_field` スコープ付きの Product Token）。

## Usage

### 1. 台帳を作成し LIVE セッションを開く（ホスト側）

```rust
use chronista_hub_sdk::{
    CreateFieldRequest, FieldEndpoint, OpenFieldSessionRequest, UnisonFieldsSession, Visibility,
};

let client = unison::ProtocolClient::insecure_localhost()?; // 本番は信頼アンカーを使用
client.connect_with_credential(hub_addr, owner_jwt.as_bytes()).await?;

let fields = UnisonFieldsSession::open(&client).await?;

// 1. Hub 台帳に @mako~studio を作成（既定は private、slug を空にすると private/shared は f-xxxxxx、public はタイトル由来で自動採番）
let created = fields
    .create_field(&CreateFieldRequest {
        handle: None, // 本人名義（組織なら Some("anycreative".into())）
        slug: "studio".into(), // 省略（String::new()）で自動採番も可
        title: "Mako Studio Session".into(),
        visibility: Some(Visibility::Shared),
        room_id: Some("rm_...".into()), // 同じ名義の #room メンバーにも開放
        ..Default::default()
    })
    .await?;

// 2. club-field の --jwks に渡す公開鍵を取得
let jwks = fields.get_jwks().await?;

// 3. ローカル club-field の待ち受け先を登録して LIVE 点灯（切断時は 60s grace）
let live = fields
    .open_session(&OpenFieldSessionRequest {
        field: created.canonical_address.clone(), // "@mako~studio"
        endpoints: vec![FieldEndpoint::addr("[::1]:7879")],
        occupancy: Some(1),
        performer: Some("@mako".into()),
    })
    .await?;
```

### 2. 入場して `endpoints` と `join_token` を受け取る（演者・観客側）

```rust
let client = unison::ProtocolClient::insecure_localhost()?;
// 認証済みなら connect_with_credential、public 会場への未ログイン Guest なら connect(hub_addr)
client.connect_with_credential(hub_addr, viewer_jwt.as_bytes()).await?;

let fields = UnisonFieldsSession::open(&client).await?;
let ticket = fields.join_field("@mako~studio").await?;
// ticket.endpoints -> 接続先 QUIC アドレス一覧
// ticket.join_token -> club-field の presence.Join に渡す短命 EdDSA JWT
// ticket.role -> FieldJoinRole::Performer または FieldJoinRole::Audience
```

### 3. HTTP から JWKS と台帳を使う

```sh
# club-field --jwks に渡す公開鍵セット（未認証で取得可）
curl -fs "https://hub.chronista.club/.well-known/hub-jwks.json" -o hub-jwks.json

# 入場チケットの発行（public 会場なら Authorization ヘッダ無しでも audience トークンが返る）
curl -fs -X POST "https://hub.chronista.club/v1/fields/@mako~studio/join" \
  -H "Authorization: Bearer $JWT"
```

### 4. Hub 3 面 GUI と会場 URL（`/@handle~slug`）から使う

> **初期公開時の UI フラグ**: `FloorBurst` ストア公開前の初期ローンチ構成では、環境変数 **`CHRONISTA_HUB_FIELDS_UI_ENABLED`** の既定値は `false` です。既定 `false` の間も Unison `fields` チャネル・HTTP `/v1/fields*`・`/.well-known/hub-jwks.json`（上記 §1〜§3）はそのまま利用できますが、3 面 GUI の `Fields` セクションおよび `GET /@<handle>~<slug>` 会場ページ（`404` を返す）を開くにはサーバー・各アプリに `CHRONISTA_HUB_FIELDS_UI_ENABLED=true`（または `1`）を設定してください。

- **台帳の作成・削除（`CHRONISTA_HUB_FIELDS_UI_ENABLED=true` 時）**: Web（`/@{handle}` の玄関編集）、デスクトップアプリ（`chronista-hub`）、iPhone / iPad / Apple Vision Pro アプリの `Fields` セクション右上の `+ Field` から `@handle~slug`（全角 `〜` / `～` 入力も自動で半角 `~` に正規化）を作成・削除できます。
- **Web 会場案内ページ**: `https://hub.chronista.club/@<handle>~<slug>` を開くと会場案内ページが表示されます。公開（`public`）会場のみ OGP にタイトル・説明が出力され、非公開・限定公開会場はログイン済みの閲覧権限者にのみ詳細と LIVE 入場ボタンが表示されます。
- **`chronista-hub-lobby-core` からの利用**: ロビークライアントは `LobbyEngine::create_field` / `delete_field` で台帳を操作し、`engine.snapshot().field_records` から台帳と LIVE 状態（`FieldLiveness::Offline | Connected | Grace`・`occupancy`・`performer`）がマージされた一覧を購読できます。

## Troubleshooting

- **`OpenSession` が `not found` になる**: 案 B により未登録の `@handle~slug` は自動作成されません。先に Hub GUI または `CreateField` で台帳を作成してください。
- **`Join` が `field is not live` になる**: 台帳は存在しますが、現在 `club-field` 側からの LIVE セッションが張られていません（または切断から 60 秒の猶予が満了しています）。
- **`/@handle~slug` が `404` になる / ロビーに `Fields` セクションが出ない**: サーバーまたはクライアントの `CHRONISTA_HUB_FIELDS_UI_ENABLED` が既定の `false` になっています。UI と会場案内 URL を有効にする場合は `CHRONISTA_HUB_FIELDS_UI_ENABLED=true` を設定してください。
