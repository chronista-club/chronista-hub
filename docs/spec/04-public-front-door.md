# 04. 公開玄関（2 枚看板 `@anycreative` / `@chronista-club`）

> **Status**: Active
> **Related**: `mem_1Ci14EPqvUrKMEhcipJrEh`（裁定）、`mem_1Ci1F6wRHYj5EbJ6iQ2Xev`（Action）、`mem_1Ci13g9sf38GKriVXUjV11`（`@anycreative#center`）、[spec 02](./02-rooms-and-mailbox.md)、[spec 03](./03-unison-lobby.md)
> **How**: [design 07](../design/07-public-front-door.md)、使い方は [guide 06](../guide/06-front-door-sdk.md)

## Abstract

`hub.chronista.club/@{handle}` を名義（人・団体）の正面玄関にする。持ち主はセクションをトグルで出し入れし、
既定はミニマム（名義の看板 + 繋がるルート）。公開 Room は「表に出す / 出さない」の二択で、未ログインでも
読める。繋がるルートは Follow、公開 Room への招待なし参加、1 対 1 の声かけ窓口。活動の文章の正本は
Creo Memories に置き、Hub はアプリが投影した Activity を時系列で見せる（導出 Activity Stream）。
Unison protocol `0.11.0` と migration `017` で、WebUI（次段 S3）より先にサーバー核と Rust SDK を揃える。

## Motivation

- `anycreative.tech` は作品の展示室に徹し、コミュニティの活動・稼働状況・利用者との繋がりは Hub に流す
  （会社 `@anycreative`、倶楽部 `@chronista-club` の 2 枚看板）。
- アプリを入れなくても、ブラウザ + Creo ID だけでその場で読めて、参加できるようにする。
- 「部屋名だけ見えて会話は隠す」すりガラスは作らない。読める範囲を一言で説明できるようにする。

## Scope

- 対象: migration `017`（`@chronista-club` の団体化、`hub_profile`、`room` の `slug` / `is_public` / `kind`、
  `hub_follow`、`activity_item`、2 枚看板と `@anycreative#center` の seed）、Unison `frontdoor` チャネル、
  `rooms` の公開系 RPC、HTTP `PUT/DELETE /v1/activities/{handle}/{item_key}`、Rust SDK、Lean / Quint。
- 対象外: WebUI（S3）、WebSocket Mux（`club-unison` 側 S1）、Activity の自動投影（Creo Memories 側の実装）。
  HTML の `/@{handle}` は従来の表示のまま（団体化した `@chronista-club` も 200 になる）。

## Requirements

### 名義と玄関

- `@chronista-club` は予約名から団体（`account_type = organization`、固定 `usr_id = usr_chronistaclub0001`、
  record id = `type::record('user', usr_id)`）になる。`@mako`（`usr_K8r5vy1usBGWuXd4`）がいる環境では owner。
  他の予約名（11 件）は従来どおり not found。
- 玄関の設定は名義ごとに `bio`（500 文字まで）、`pinned_links`（10 件まで、`https://` のみ）、トグル 5 つ。
  既定は `allow_follow` / `show_public_rooms` / `allow_direct_contact` が ON、`show_presence` / `show_activity` が OFF。
  2 枚看板は全セクション ON で始める。
- `frontdoor.GetFrontDoor` は未ログインでも読める。**OFF のセクションは出力にキーごと含めない**
  （`presence` / `activity` / `publicRooms`）。`isFollowing` は未ログインなら null。
- 設定を変えられるのは本人、または団体の owner / admin。

### 公開 Room（二択）

- Room は `is_public`（既定 false）と `kind`（`standard` | `direct`）を持つ。`slug` は名義（団体 Room は団体、
  個人 Room は作成者）ごとに一意で、`@handle#slug` で指せる。
- 公開 standard Room は、未ログインを含む誰でも `ResolveRoom` / `ListMessages` / `SubscribeRoom` で読める。
  非公開 Room の読取は直接/Org の active メンバーのみ（検証済み Machine 在籍単体では不可）。
- 投稿・削除は公開でも従来どおりメンバーだけ。`JoinPublicRoom` で招待なしに参加でき、直後から投稿できる。
- `UpdateRoom` で非公開にした瞬間、未ログイン・非メンバーの購読は `revoked` で閉じる。メンバーの購読は続く。
- `direct` Room は公開にも slug にもできない。
- 団体名義の Room を公開する・slug を付けるのは団体の owner / admin だけ（作成時・更新時とも。Room の作成者というだけでは足りない）。
- 管理者に外された人は記録され（`room_ban`）、`JoinPublicRoom` でも 1 対 1 窓口の開き直しでも戻れない。
  本人の退出は記録しない。管理者の招待 → 本人の承認で解除（ban 中の人を招待できるのは管理者だけ）。
  `direct` Room は招待を受けないので、窓口から外された人は同じ窓口に戻れない（戻すなら外した側から新しく窓口を開く。キーの向きが逆なので別の Room になる）。

### 繋がるルート

- Follow は相手の `allow_follow` が要る（新規のみ）。Unfollow はいつでもできる。自分自身は不可。
- `OpenDirectContact` は相手の `allow_direct_contact` が要る（閉じると新規・再開とも拒否、既存の窓口は残る）。
  個人宛ては 2 人、団体宛ては開いた人 + 団体の active メンバーだけが読み書きできる。招待・Machine 追加は拒否。
  同じ 2 者の窓口は 1 つ（冪等）。返る Room は既存の `rooms.SendMessage` / `SubscribeRoom` とロビーアプリでそのまま使える。

### 導出 Activity Stream

- 正本は Creo Memories（またはアプリ）。アプリが product token（`register_publication` または
  `register_resource`）で `PUT /v1/activities/{handle}/{item_key}` に冪等 Upsert、`DELETE` で取り下げる。
  名義の判定は publication と同じ（`actorSub` が本人、または団体の owner/admin/member）。
- `url` はアプリの host の `https` に限る。同じ item を書き換え・削除できるのは登録したアプリだけ（他は 409）。
- `@anycreative` の Weekly Ship Log は最初の 1 件として seed する。

## 形式検証

- Lean `formal/lean/PublicHubCore.lean`（26 定理）: 二択可視性、公開でも投稿はメンバーだけ、参加後に投稿可、
  窓口トグル、当事者以外の遮断、トグル OFF のセクション不在、誤実装 5 種の反例。
- Quint `formal/quint/publichub.qnt`: 非公開化での即失効、参加後の投稿、窓口トグル、メンバーだけの投稿を、
  規則を 1 つ外すと対応する不変条件だけが壊れる比較モードで検査する。

## 検証

- `crates/chronista-hub-server/tests/front_door.rs`（Unison / HTTP / migration）、
  `crates/chronista-hub-sdk/tests/public_hub_sdk.rs`（SDK E2E、`auth_required = true` のサーバー）。
