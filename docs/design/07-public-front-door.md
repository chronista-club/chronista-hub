# 07. 公開玄関の実装

> **Status**: Active
> **What**: [spec 04](../spec/04-public-front-door.md)
> **対象**: `migrations/017_public_hub_front_door.surql`, `crates/chronista-hub-server/src/{front_door.rs,rooms.rs,unison_server.rs,hub_protocol.kdl}`, `crates/chronista-hub-server/src/storage/{front_door.rs,rooms.rs,mailbox.rs}`, `crates/chronista-hub-sdk/src/{front_door.rs,rooms.rs}`, `formal/lean/PublicHubCore.lean`, `formal/quint/publichub.qnt`

## 全体

```mermaid
flowchart LR
  G[Guest / ブラウザ] -- GetFrontDoor --> FD[frontdoor channel]
  G -- ResolveRoom / ListMessages / SubscribeRoom --> R[rooms channel]
  U[ログイン済み] -- Update/Follow/OpenDirectContact --> FD
  U -- JoinPublicRoom / UpdateRoom / SendMessage --> R
  A[アプリ product token] -- PUT/DELETE /v1/activities --> H[HTTP]
  FD --> S[(SurrealDB: hub_profile / hub_follow / activity_item / room)]
  R --> S
  H --> S
  R -. bump_memberships .-> SUB[RoomSubscription 再認可 → revoked]
```

## 読取だけ公開にする（`$public_read`）

`storage/mailbox.rs` の全操作は同じ `ROOM_CONTEXT` + `ACCESS` を通る。`ACCESS` に
`$public_access = $public_read AND is_public AND kind = 'standard'` を足し、`mailbox_transaction` は
`Mode::Read` のときだけ `$public_read = true` を bind する。

| 操作 | Mode |
|---|---|
| `authorize_room` / `list_room_messages` / `room_message` / `mailbox_snapshot` / `mailbox_changes` | Read |
| `send_room_message` / `delete_room_message` | Write |

これで「公開でも投稿・削除はメンバーだけ」が SQL の分岐ではなく引数の型で決まる（Lean `canReadRoom` と
`canPostHuman` の分離に対応）。未ログインは `Caller::guest()`（空の `usr_id`。どの membership・owner とも一致しない）
で同じ経路を通る。Unison `rooms` は `GUEST_ROOM_METHODS`（`ResolveRoom` / `ListMessages` / `SubscribeRoom`）だけ
principal 無しを受け、それ以外は従来どおり user を要求する（`auth_required` の本番でも Guest が読める）。

未ログインの読取（`Mode::Read` かつ `actor` が空）は `ROOM_CONTEXT_READ` を使い、Room 行・団体の `user` 行の
`membership_revision` を進めない。匿名の大量読取が会員の投稿や団体の membership 操作と書き込み競合しないように
するため（Moody Blues 指摘）。メンバー・ログイン済みの読取は従来どおり membership 書き込みと同じ競合境界で直列化する
（ログイン済み非メンバーの公開 Room 読取も現状はこちら。アカウントが要るので匿名より負荷を作りにくい）。

## 非公開化の即時失効

`ops::update_room` は Room 行を更新（`ROOM_CONTEXT` が `membership_revision` を進めて同じ Room の操作と直列化）
したあと `PresenceHub::bump_memberships()` を呼ぶ。`RoomSubscription::next_event` は watch で起き、
`authorize_room` を引き直す。Guest・非メンバーは `forbidden` になり `revoked` を送って終わる。
メンバーは membership 経由で通り、購読は続く。Quint `REVOKE_ON_UNPUBLISH` の実装はこの再認可。

## slug と窓口の一意性

- `slug_key = '<名義 usr_id>#<slug>'`、`direct_key = '<相手 usr_id>|<開いた人 usr_id>'` を明示的に書き、
  それぞれ単独の UNIQUE index を張る。slug の無い Room は NONE（unique index は NONE を数えない。3.3.4 は手元のサーバー、4.x は埋め込み SDK の統合テストで確認）。
  合成 index の NONE の扱いに依存しないための形。
- `kind` / `is_public` は既存行のある SCHEMAFULL table への追加なので `option<>` 型 + DEFAULT + backfill
  （SurrealDB 4 は非 option の追加に `MIGRATE EXISTING ROWS` を求め、3.3.4 はその構文を持たない）。
  読む側は `is_public ?? false` / `kind ?? 'standard'`。`direct` の公開は field ASSERT でも拒否する。
- `direct` Room には `invite_member`（Room scope）と `change_room_machine`（enroll）が `forbidden` を返す。
  当事者は「開いた人 + 相手（個人）/ 団体の active メンバー（`org_user`）」に固定される（Lean `directParty`）。

## 直列化

トグル更新・Follow・窓口開設は、どれも同じトランザクションの先頭で相手の `user` 行の
`membership_revision` を進める。`allow_follow` / `allow_direct_contact` を閉じる更新と、閉じる前の値を読んだ
新規 Follow / 窓口開設が同時に commit しない（write conflict で片方が再試行される）。

玄関設定の差分は SQL 側で現在値と合成する（`IF $p.x = NULL { x ?? 既定 } ELSE { $p.x }`）。Rust で読んでから
全項目を書き戻すと、owner と admin の同時更新で片方の差分が消えるため。

## Activity Stream

- `activity_item` の record id は `[owner_usr_id, item_key]`。HTTP は publication と同じ `check_publisher`・
  `app_url`（アプリの host）を使い、scope は `register_publication` / `register_resource` のどちらか
  （`require_app_any`）。`publishedAt` は DB の `<datetime>` に通して正規化し、解釈できなければ 400。
- 「投影したアプリだけが書き換え・削除できる」判定は UPSERT / DELETE と同じトランザクション内で行い、
  他アプリなら `rooms:conflict`（HTTP 409）。
- 一覧は `published_at DESC, item_key DESC`。cursor は直前ページ最後の `"<publishedAt>|<itemKey>"`
  （`|` は item_key に現れない）。

## 玄関の組み立て

`front_door::get_front_door` は ON のセクションだけ読みに行き、`front_door_json` が OFF のセクションを
キーごと省く（Lean `render_exact`）。Presence は `PresenceHub::list_visible(viewer)` から
`owner == usr_id` のカードだけ（viewer は Guest なら匿名、ログイン中は接続の検証済み Machine も含む）。
Human カードの owner は個人なので、団体の玄関に出るのは団体名義の `machine` / `club-field` カードだけ
（メンバー個人の気配を団体の玄関へ集約するかは S3 で決める）。

## migration 017 の冪等性

各 seed は存在確認の IF で囲む。`@chronista-club` は「予約名の行がある、または行が無い」かつ
「本物の人・団体が使っていない・取り置き中でない・固定 usr_id の行が無い」ときだけ、予約行を消して作る
（消してから作るので `user_handle_idx` と衝突しない）。

## 除名の記録と団体名義の公開（自動セキュリティレビュー指摘への対応）

- `remove_member`（Room scope）は `actor != target`（管理者による除名）のとき `room_ban` を作る。
  `join_public_room` と `open_direct_contact` の既存窓口の分岐は ban を見て `forbidden`。招待は ban 中の相手なら
  `$manager` を要求し、`accept_invite` が ban を消す。Room 削除時は ban も消す。`direct` Room は招待できないので、
  外された窓口は戻らない（新しい窓口も同じ `direct_key` なので開けない）。
- `create_room` / `update_room` は、団体 Room で `is_public = true` か slug を指定するとき `$org_role IN ['owner','admin']`
  を要求する。団体の一般 member が団体の看板（`@org#slug`、公開 stream）を名乗れないようにする。
