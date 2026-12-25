# 03. lobby-core（`LobbyEngine`）

> **Status**: Active
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[design 04](../design/04-unison-lobby-core.md)
> **対象**: `crates/chronista-hub-lobby-core`

## 準備

依存は `chronista-hub-lobby-core`（内部で `chronista-hub-sdk` と `club-unison` を使う）。tokio runtime の中で使う。
接続先は Hub の Unison アドレス（`host:port`）。実サーバーでの一連の流れは
`crates/chronista-hub-lobby-core/tests/lobby_engine.rs` を参照する。

## ログイン（Creo ID + PKCE）

デスクトップは loopback で callback を受ける。

```rust,no_run
use std::sync::Arc;
use std::time::Duration;
use chronista_hub_lobby_core::auth::{Authenticator, FileTokenStore, LoopbackCallback, OidcConfig};

# async fn login() -> Result<Arc<Authenticator>, Box<dyn std::error::Error>> {
let loopback = LoopbackCallback::bind(0).await?;
let config = OidcConfig::new("lobby-desktop", loopback.redirect_uri());
let auth = Arc::new(Authenticator::new(
    config,
    Arc::new(FileTokenStore::new("/path/to/app-data/tokens.json")),
));
if auth.valid_tokens().await.is_err() {
    let flow = auth.begin_login();
    let url = flow.authorize_url()?; // ブラウザで開く
    # let _ = url;
    let callback = loopback.wait(Duration::from_secs(300)).await?;
    auth.complete_login(&flow, &callback).await?;
}
# Ok(auth)
# }
```

iOS / visionOS は `ASWebAuthenticationSession` に `authorize_url()` を渡し、返ってきた custom scheme URL を
`complete_login(&flow, &url)` にそのまま渡す。アプリが途中で終了する場合は `code_verifier()` と `state()` を保存し、
`PkceFlow::from_parts` で復元する。`Authenticator` は `AccessTokenSource` を実装しており、接続のたびに
期限前の refresh を行う。

## エンジンの起動と購読

```rust,no_run
use std::sync::Arc;
use chronista_hub_lobby_core::cursor::FileCursorStore;
use chronista_hub_lobby_core::{LobbyConfig, LobbyEngine, LobbyEvent};

# async fn run(auth: Arc<chronista_hub_lobby_core::auth::Authenticator>) -> Result<(), Box<dyn std::error::Error>> {
let config = LobbyConfig::new("hub.example:4433", auth)
    .with_cursors(Arc::new(FileCursorStore::open("/path/to/app-data/cursors.json")?));
let engine = LobbyEngine::start(config);

let mut snapshots = engine.subscribe(); // 最新の LobbySnapshot（UI へ丸ごと渡す）
let mut events = engine.events();       // 通知（RoomRevoked など）
tokio::spawn(async move {
    while snapshots.changed().await.is_ok() {
        let s = snapshots.borrow().clone();
        // WebView IPC へ serde_json::to_string(&s) / SwiftUI へ値として渡す
        # let _ = s;
    }
});
while let Ok(event) = events.recv().await {
    if let LobbyEvent::RoomRevoked { room_id } = event {
        println!("left {room_id}");
    }
}
# Ok(())
# }
```

`LobbySnapshot` の主なフィールド:

| フィールド | 内容 |
|---|---|
| `connection` | `Disconnected` / `Connecting` / `Connected` / `Reconnecting { attempt }` |
| `me` | `MeProfile`（handle 未取得なら `handle: None`） |
| `orgs` / `org_invites` / `rooms` / `room_invites` | 所属と自分宛ての招待 |
| `humans` / `machines` / `fields` | 気配の 3 セクション（並びは更新で揺れない） |
| `my_presence` | 利用者が望む自分の扉（`None` は閉じた状態） |
| `active_room` | 選択中 Room の `messages`（seq 昇順・重複なし）、`last_seq`、`read_seq`、`subscribed` |

## 初回の handle から Room まで

```rust,no_run
# async fn onboard(engine: &chronista_hub_lobby_core::LobbyEngine) -> Result<(), chronista_hub_lobby_core::LobbyError> {
use chronista_hub_lobby_core::{Audience, HumanSummary, Visibility};

if engine.snapshot().me.and_then(|m| m.handle).is_none() {
    engine.claim_initial_handle("my-handle").await?; // 改名は Web /settings
}
let org = engine.create_organization("my-team", Some("My team")).await?;
engine.invite_org_member(&org.handle, "@colleague", "member").await?;
let room = engine.create_room("Studio", Some(&org.handle)).await?;

engine
    .set_my_presence(
        HumanSummary { app: Some("lobby".into()), status_text: Some("作業中".into()) },
        Visibility::Shared,
        Some(Audience { groups: vec![room.room_id.clone()], ..Default::default() }),
    )
    .await?;

engine.select_room(Some(&room.room_id)).await?;
let sent = engine.send_message(&room.room_id, "おはよう", None).await?;
engine.mark_active_room_read(sent.seq).await?;
# Ok(())
# }
```

招待された側は `refresh()` で `org_invites` / `room_invites` を取り込み、`accept_org_invite` / `accept_room_invite` を呼ぶ。
Machine の追加/除外は `add_machine` / `remove_machine`（Machine の所有者または代理権が必要）。

## ライフサイクル

- 回線断は自動で検知し、jitter 付き指数バックオフで再接続する。再接続後は扉を再送し、選択中 Room を保存済み既読カーソルから
  開き直して未読を回収する。
- OS のバックグラウンド移行では `suspend()`、復帰で `resume()`。状態と既読カーソルは保持される。
- `clear_my_presence()` は扉を即座に閉じ、再接続しても再点灯しない。
- Room の権限を失うと `active_room` とそのカーソルが消え、`LobbyEvent::RoomRevoked` が届く。
- 終了時は `shutdown()`。自分のカードは Hub 側の猶予（既定 60 秒）で消える。
- テストや自己署名の Hub では `LobbyConfig::with_trust(TrustAnchors::Custom(..))`、
  ローカル開発では `TrustAnchors::SkipVerification`（loopback 限定）を使う。バックオフは `with_reconnect` で調整する。
