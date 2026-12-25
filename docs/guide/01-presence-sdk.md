# 01. Presence クライアント SDK (`chronista-hub-sdk`)

> **Status**: Active
> **Related**: [spec 01](../spec/01-presence-and-audience.md)、[design 01](../design/01-presence-hub.md)、`mem_1ChqHRE7ozQNHJTrHMJsk3`
> **対象**: `crates/chronista-hub-sdk/src/lib.rs`, `crates/chronista-hub-sdk/src/sse.rs`

## Overview

`chronista-hub-sdk` は、各アプリケーション（VP・`club-field`・Hub クライアント等）から Hub の Presence API を共通の型（`PresenceCard` / `PresenceUpsertRequest` / `Audience`）で扱うための Rust クライアントクレートである。

- **HTTP + SSE（`HttpPresenceClient`）**: `PUT /v1/presence`（lease 更新）、`DELETE /v1/presence/{kind}/{id}`（即時退出）、`GET /v1/presence`（一覧）、`GET /v1/presence/events`（SSE リアルタイム購読）。
- **Unison / QUIC（`UnisonPresenceSession` / `UnisonPresenceSubscription`）**: 既存の `unison::ProtocolClient` 接続に相乗りして `"presence"` チャネルを開く。同一接続上で `nodes.Register` した `node_id` の検証状態（`verified_machines`）がそのまま共有される。

## Prerequisites

`Cargo.toml` に `chronista-hub-sdk` を追加する。認証が必要な操作（`upsert` / `leave`、および非 public カードの閲覧）には Creo ID の User JWT を渡す。

## Usage

### 1. HTTP + SSE で在席の送信とリアルタイム購読を行う

```rust
use chronista_hub_sdk::{
    ClubFieldSummary, HttpPresenceClient, PresenceStreamEvent, PresenceUpsertRequest,
};

let client = HttpPresenceClient::new("https://hub.chronista.club", Some(user_jwt))?;

// club-field の OPEN 状態と現在人数を送信（lease セッション）
let card = client
    .upsert(
        &PresenceUpsertRequest::club_field(
            "fld_main",
            ClubFieldSummary {
                title: Some("Midnight #4".into()),
                occupancy: Some(12),
                performer: Some("@mako".into()),
                endpoint: Some("quic://field.chronista.club:9443".into()),
            },
        )
        .public(),
    )
    .await?;

// SSE で初期スナップショットと差分イベントを受信
let mut sub = client.subscribe(None).await?;
while let Some(ev) = sub.next_event().await? {
    match ev {
        PresenceStreamEvent::Snapshot(cards) => { /* 初期一覧 */ }
        PresenceStreamEvent::Upserted(card) => { /* 追加・更新・grace 遷移 */ }
        PresenceStreamEvent::Removed { kind, id } => { /* 退出・猶予満了・公開範囲外への降格 */ }
    }
}
```

### 2. Unison (QUIC) 接続上で Machine の気配と購読を扱う

```rust
use chronista_hub_sdk::{
    Audience, PresenceUpsertRequest, UnisonPresenceSession, UnisonPresenceSubscription,
    MachineSummary,
};

// 既存の認証済み ProtocolClient をそのまま渡す（verified_machines を共有）
let session = UnisonPresenceSession::open(&quic_client).await?;
session
    .upsert(
        &PresenceUpsertRequest::machine(
            "nd_studio",
            MachineSummary {
                name: Some("mako-studio".into()),
                active_lanes: Some(2),
                lanes: vec!["chronista-hub".into(), "floor-burst".into()],
                has_machine_agent: Some(true),
                endpoints: vec![],
            },
        )
        .shared_with(Audience {
            groups: vec!["@anycreative".into()],
            ..Default::default()
        }),
    )
    .await?;

// 購読は同一接続上の専用ストリームで開く（request/response との混線を防ぐ）
let (initial, mut sub) = UnisonPresenceSubscription::subscribe(&quic_client, None).await?;
```

## Troubleshooting

- **`HTTP 400: audience is only allowed with visibility 'shared'`**: `public()` / `private()` と `audience` を同時指定している。共有相手を指定するときは `shared_with(audience)` を使う。
- **`audience.machines` で共有したカードが HTTP 側で見えない**: 仕様どおり（[spec 01 REQ-PRESENCE-004](../spec/01-presence-and-audience.md)）。`machines` 指定の可視化は、該当 `node_id` を正規オーナーとして登録した Unison 接続上でのみ有効になる。
- **HTTP で `upsert` したカードが約 2 分で消える**: HTTP `PUT /v1/presence` は lease（既定 60 秒）＋ 猶予（既定 60 秒）で動作する。継続中は lease 期限内（例: 30〜45 秒ごと）に再 `upsert` し、終了時は `leave` を呼んで即時消灯させる。
