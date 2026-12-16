# 06. 公開玄関を Rust SDK から使う

> **What**: [spec 04](../spec/04-public-front-door.md) / **How**: [design 07](../design/07-public-front-door.md)

## 未ログインで玄関と公開 Room を読む

```rust
use chronista_hub_sdk::{RoomRef, UnisonFrontDoorSession, UnisonRoomSubscription, UnisonRoomsSession};

let client = unison::ProtocolClient::insecure_localhost()?; // 本番は信頼アンカーを設定する
client.connect(addr).await?;                                 // 認証なし = Guest

let door = UnisonFrontDoorSession::open(&client).await?
    .get_front_door("@anycreative", Some(20), None).await?;
// OFF のセクションは None
if let Some(activity) = &door.activity { /* activity.items, activity.next_cursor */ }

let rooms = UnisonRoomsSession::open(&client).await?;
let center = rooms.resolve_room(&RoomRef::slug("anycreative", "center")).await?;
let (snapshot, mut stream) =
    UnisonRoomSubscription::subscribe(&client, &center.room.room_id, None).await?;
// 非公開に切り替わると RoomStreamEvent::Revoked が来て終わる
```

## ログインして参加・投稿・繋がる

```rust
use chronista_hub_sdk::{FrontDoorUpdate, RoomRef, RoomUpdate};

client.connect_with_credential(addr, jwt.as_bytes()).await?;
let rooms = UnisonRoomsSession::open(&client).await?;
rooms.join_public_room(&RoomRef::slug("anycreative", "center")).await?;
rooms.send_message("rm_anycreativecenter", "はじめまして", None, None).await?;

let door = UnisonFrontDoorSession::open(&client).await?;
door.follow("anycreative").await?;
let window = door.open_direct_contact("anycreative").await?; // kind = "direct"
rooms.send_message(&window.room_id, "相談させてください", None, None).await?;

// 自分（または owner/admin の団体）の玄関を変える
door.update_front_door("me-handle", &FrontDoorUpdate {
    show_activity: Some(true),
    allow_direct_contact: Some(false), // 静かにしたいときは扉を閉める
    ..Default::default()
}).await?;
rooms.update_room(&room_id, &RoomUpdate { is_public: Some(false), ..Default::default() }).await?;
```

## アプリから Activity を投影する（HTTP）

```sh
curl -X PUT "https://hub.chronista.club/v1/activities/@anycreative/2026-12-14-ship" \
  -H "X-App-Token: $PRODUCT_TOKEN" -H 'Content-Type: application/json' \
  -d '{"actorSub":"<Creo ID sub>","title":"S2 を出荷","kind":"memory",
       "url":"https://app.creo-memories.in/r/mem_x","publishedAt":"2026-12-14T09:00:00Z"}'
# 新規 201 / 更新 200。取り下げは DELETE ...?actorSub=<sub> → 204
```
