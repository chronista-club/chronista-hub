# 02. Room / Mailbox Rust SDK

> **Status**: Active
> **Related**: [spec 02](../spec/02-rooms-and-mailbox.md)、[design 03](../design/03-room-mailbox.md)
> **対象**: `crates/chronista-hub-sdk`

## 準備

既存の `HttpPresenceClient` / `UnisonPresenceSession` はそのまま使える。
Room API は Creo ID の user JWT を必要とする。Organization 作成者は事前に個人 handle を取得する。
SDK の実サーバー統合例は `crates/chronista-hub-sdk/tests/rooms_mailbox_sdk.rs`。

## HTTP と SSE

```rust,no_run
use chronista_hub_sdk::{HttpRoomsClient, RoomStreamEvent};

# async fn example(jwt: String) -> Result<(), Box<dyn std::error::Error>> {
let hub = HttpRoomsClient::new("https://hub.chronista.club", Some(jwt))?;
let org = hub.create_organization("my-team", Some("My team")).await?;
hub.invite_organization_member(&org.handle, "@colleague", "member").await?;
// 招待された本人のクライアントで accept_organization_invite を呼ぶ。
let room = hub.create_room("Studio", Some(&org.handle)).await?;
let message = hub.send_message(&room.room_id, "次の作業", Some("agent@machine")).await?;
let mut events = hub.subscribe(&room.room_id, Some(message.seq)).await?;
while let Some(event) = events.next_event().await? {
    match event {
        RoomStreamEvent::Snapshot(s) => println!("catch-up: {}", s.messages.len()),
        RoomStreamEvent::Message(m) => println!("{}: {:?}", m.seq, m.body),
        RoomStreamEvent::MessageDeleted(m) => println!("deleted: {}", m.msg_id),
        RoomStreamEvent::Revoked { .. } => break,
    }
}
# Ok(())
# }
```

独立 Room は `create_room(name, None)`。招待・本人承認は `invite_room_member` /
`accept_room_invite`、退出は `remove_room_member(room, "me")`。
Machine の追加/除外は `add_machine` / `remove_machine`。Room 側権限に加え Machine の所有者/代理権が必要。
削除は `delete_message`。tombstone は body / target が None になり、seq を再利用しない。

## Unison と Machine のスリープ復帰

通常の `ProtocolClient` を TLS 証明書検証付きで接続・認証し、既存 `nodes.Register` を同じ接続で完了する。
Machine を Room に参加させる `add_machine` は所有者が HTTP から行う。
未検証の ID を as_machine に渡しても認可されない。

```rust,no_run
use chronista_hub_sdk::{UnisonRoomsSession, UnisonRoomSubscription, RoomStreamEvent};
use unison::ProtocolClient;

# async fn resume(client: &ProtocolClient, room_id: &str, machine_id: &str,
#                 saved_seq: u64) -> Result<(), Box<dyn std::error::Error>> {
let rooms = UnisonRoomsSession::open(client).await?;
let memberships = rooms.list_rooms().await?;
println!("accessible rooms: {}", memberships.rooms.len());
let mut cursor = saved_seq;
loop {
    let page = rooms.list_messages(room_id, cursor, 100).await?;
    for message in &page.messages {
        // 表示/処理を永続化してから cursor を保存する。再配信時は msg_id で重複排除する。
        cursor = message.seq;
    }
    if !page.has_more { break; }
}
let (snapshot, mut events) = UnisonRoomSubscription::subscribe(client, room_id, Some(cursor)).await?;
// 履歴取得と購読開始の間の新着は snapshot.messages に入る。
for message in snapshot.messages { println!("{}", message.seq); }
rooms.send_message(room_id, "復帰しました", None, Some(machine_id)).await?;
while let Some(event) = events.next_event().await? {
    if matches!(event, RoomStreamEvent::Revoked { .. }) { break; }
}
rooms.close().await?;
# Ok(())
# }
```

Machine Agent がチャットの呼びかけに自動応答する場合は、`sender_kind == SenderKind::Machine` と `deleted == true` を無視してループを防ぎ、`target` が `"agent@machine"`（在籍する全 Machine 宛て）または `"agent@<自機handle>"`（個別 Machine 宛て）に一致したメッセージに対して `send_message(room_id, reply, None, Some(machine_id))` で返信する。`nodes.Register` 済みの Machine からの投稿には Hub が自動で `senderHandle` を添える。

購読は専用チャネルを所有するため、通常の request/response と混線しない。
as_machine を省略した投稿は Human の直接/Org membership を必要とする。
Machine として削除する場合は `delete_message(room, msg_id, Some(machine_id))`。

after_seq 指定時の初回 snapshot.messages は最大200件。残りは同じ購読で message /
message_deleted イベントとして続く。snapshot が返った時点で全未読を処理したとは扱わない。
`lastSeq` はサーバーの最新採番であり、ページ末尾の cursor には使わない。
処理した各メッセージの seq を保存し、空 snapshot では既存 cursor を維持する。
`after_seq` より前の既読メッセージがオフライン中に削除されたか確認するには、対象 seq より前から再取得する。
退出・除名・Machine 除外・検証喪失・Room 削除時の revoked 後は next_event が None になる。
再接続では現在の認証と membership を使い、保存した cursor から回収する。

## 検証

```bash
cargo test --locked -p chronista-hub-server --test room_mailbox
cargo test --locked -p chronista-hub-sdk --test rooms_mailbox_sdk
bash scripts/e2e.sh
```

e2e と image smoke は `jq` を使い、再起動後の本文・target・tombstone・次の seq を検査する。

## Status log

- 2026-12-09: HTTP/SSE と Unison の SDK 利用手順を追加。
