# 02. 場と郵便受け

> **Status**: Active
> **Related**: spec 01、`mem_1ChqdipcHPGHz7NodRjagE`

## Abstract

Organization と Room の active membership を共有と対話の根拠にする。
つながりを個人間の永続フレンド関係として保持せず、所属する場から導出する。

## Motivation

組織・家族・仲間など異なる場の境界を保ち、未承認招待や退出済みの人に情報を渡さない。
Room に招き入れる Machine も所有者の意思を必要とする。

## Scope

- PR 2-1: Organization 作成・招待・本人承認・退出/除名、独立/Org Room、
  人の招待・承認、Machine 追加/除外、Presence `Audience.groups` と購読失効。
- PR 2-2: Room ごとの単調増加 `seq` を持つ永続テキスト、`after_seq` による履歴・不在時取得、
  本人削除、宛先 `target`、SSE/Unison リアルタイム配信と Rust SDK。
- 対象外: フレンド表、公開実況 Room、スレッド・リアクション・添付・通話、専用 GUI、Remote MCP。

## Requirements

- 個人 handle 取得済みの人は Organization を最大 3 個所有できる。同時作成も上限を超えない。
  handle は個人と同じ名前空間・予約語・有効な rename reserve に従う。
- 招待は pending のままでは権限を与えない。本人承認だけが active membership を作る。
- Org の owner/admin が招待・除名できる。admin は owner を除名できない。
  最後の Org owner は退出・除名できない。
- Room は独立、または Org 所属。アクセスは直接 membership または所属 Org の active membership だけを根拠にする
  （検証済み Machine の在籍だけでは Room へのアクセス権を与えない。匿名は公開 standard Room の読取のみ）。
  Org Room の作成者が持つ直接 `owner` 権限も、現在の Org active membership を必須条件とする。
- Room 作成者は owner。最後の owner が退出するとき、独立 Room で直接メンバーがほかにいれば拒否し、
  本人の退出で自分だけなら Room と付随する招待・Machine・メッセージを削除する。
  Org Room の除名・退出では Org Room を自動削除せず、Org 除名・退出時は配下 Org Room の直接 membership・招待・個人所有 `room_machine` も連動削除する（Org 所有 Machine は残す）。
- 登録解除（`nodes.Unregister`）時は同じトランザクションで `room_machine` も削除し、別人が同じ `node_id` を再登録しても旧 Room 権限を引き継げない
  （`handle` 指定のみの `Unregister` は旧互換の record id `vp-node:<handle>` を対象とし、削除した `node_id` の Presence 削除と membership 世代更新を行う。同名 `handle` を持つ複数ノードの一括走査はしない）。
  `room_machine` には登録時の所有者（`owner_user`、migration 022）を保持し、Machine 名義の投稿・削除時にも所有者一致を検証する。
  Machine 発言には送信時の所有アカウント（`room_message.sender_owner`、migration 022）も記録し、`as_machine` の有無を問わず削除時の照合に使う（`sender_owner` が未設定の過去行は Room 管理者のみ削除可）。
- Machine 追加は独立 Room の owner、または Org Room の active Org メンバーが行える。
  いずれも Machine の所有者本人またはその Org の代理権を必要とする。未登録/所有者不明は拒否する。
  除外は Room owner/Org owner・admin、または Machine 所有者本人・代理人が行える。
- `Audience.groups` は Org ID/handle と Room ID を受け付ける。Room への共有設定には呼び出し手の
  現在のアクセス権が必要。退出・除名・Machine 除外後、開いている購読も最新の権限で再評価し、
  見えなくなったカードは内容を含まない `removed` として通知する。

### 表示名（protocol 0.14.0 / 0.16.0）

招待・メンバー・在籍 Machine 行は ID（`orgUser` / `roomId` / `inviterUser` / `inviteeUser` / `memberUser` / `machines` の `nd_...`）を正本のまま返し、
表示用の名前を additive な optional として添える。名前が引けないときは key ごと省く。DB migration は無い（既存の `user.handle` / `room.name` / `hub_resource` の `vp-node` `handle` から解決）。

| 行 | 添える項目 |
|---|---|
| Org 招待（`ListOrgs` / `GET /v1/orgs` の `invites`） | `orgHandle`, `inviterHandle`, `inviteeHandle` |
| Room 招待（`ListRooms` / `GET /v1/rooms` の `invites`） | `roomName`, `inviterHandle`, `inviteeHandle` |
| `GetOrg` / `GetRoom` の `members` | `memberHandle` |
| `GetOrg` / `GetRoom` の `invites` | `inviterHandle`, `inviteeHandle` |
| `GetRoom` / `GET /v1/rooms/{room}`（0.16.0） | `machineHandles`（`{ nodeId: handle }`、未登録 Machine は含めない） |

参加・辞退・除名・Machine 追加/除外のコマンドは引き続き ID を渡す。

## Mailbox

Room はテキストを永続保存し、Room ごとに 1 から連続する `seq` を割り当てる。
採番・認可・保存は同一トランザクション。失敗した投稿は seq を消費しない。
本文は trim 後 1..=4000 Unicode scalar values。任意の `target` は trim 後 1..=128 scalar values、
制御文字不可。target は `agent@machine`（在籍する全 Machine Agent 宛て）や `agent@<machine_handle>`（特定の在籍 Machine Agent 宛て）等の宛先ヒントであり、配信対象やアクセス権を変えない。

`RoomMessage` の JSON は camelCase:
`msgId`, `roomId`, `seq`, `senderKind` (`human` / `machine`), `senderId`,
`body`, `target`, `deleted`, `createdAt`, `deletedAt`。
Human の senderId は `usr_...`、Machine は所有者検証済みの `nd_...`。
表示用に、人の発言には送信者の `user.handle`（protocol 0.14.0）、Machine の発言には `hub_resource`（`vp-node:<senderId>`）の `handle`（protocol 0.16.0）を `senderHandle` として添える。
handle 未取得の人・`nodes` 未登録（または `Unregister` 済み）の Machine には付けない（key ごと省く）。tombstone にも付く（`senderId` は元から公開している）。
`senderId` が同一性・認可の正本で、`senderHandle` は表示専用。全返却経路（投稿・一覧・削除・SSE / Unison の snapshot と新着）に付き、
送信者は `user` および `hub_resource` から一括で引く（行ごとに問い合わせない。購読の新着は送出前の読み直しで引き直さず、一括解決済みの値を引き継ぐ）。旧 Hub 相手のクライアントは `senderHandle` が無い前提で ID に落とす。
削除は tombstone を残し、seq・送信者・作成時刻を維持する。
DB 本文は空文字、target は NONE に消し、JSON body/target は null、deleted は true とする。
再削除は同じ tombstone を返す。単独最後の Room owner 退出による Room 削除はメッセージも同時に消す。

| HTTP（全て user-jwt） | 応答 |
|---|---|
| `POST /v1/rooms/{room}/messages` `{body,target?}` | Human として投稿。201 + RoomMessage |
| `GET /v1/rooms/{room}/messages?after_seq=0&limit=100` | seq > after_seq の昇順。`{messages,hasMore,lastSeq}` |
| `DELETE /v1/rooms/{room}/messages/{msg_id}` | 200 + tombstone |
| `GET /v1/rooms/{room}/events?after_seq=N` | SSE snapshot、message、message_deleted、revoked |

limit は 1..=200。範囲外や不正な入力は 400、未認証は 401、現在アクセス権なしは 403、
Room/メッセージ不在は 404。lastSeq は通常 Room の最新採番でありページ末尾とは異なる（ただし呼び出し手に有効な `user_block` がある場合、非表示投稿の件数漏れと消せない未読を防ぐため可視メッセージ基準の最新 seq を返す）。
次ページは返された最後のメッセージの seq を使う。

削除は現在の Room アクセスを前提に、Human 送信者本人、Machine 発言の送信時所有アカウント（`sender_owner`、未設定の過去行は不可）に一致する人またはその Org メンバー、
Room owner、Org owner/admin が可能。一般メンバーが他人のメッセージ（同名 `node_id` を再登録・再 enroll した他人の過去 Machine 発言を含む）を消すことはできない。

SSE の初回 snapshot は `{roomId,lastSeq,messages}`。
after_seq 指定時の snapshot は未読を最大200件（削除済みは tombstone）、省略時は空 messages と現在 lastSeq。
残りの未読は同じ購読上で seq 昇順の message / message_deleted として配信する。
lastSeq は Room 最新値を示す。cursor は snapshot に含めた末尾 seq（空なら指定 after_seq）、
after_seq 未指定時だけ lastSeq とする。各バッチ間と各イベント送信前に現在権限を再検査する。
以降の `message` は新規 RoomMessage、`message_deleted` は tombstone。
通知合流後も DB から未配信分を読み直す。購読中の既存 seq の削除も通知する。
オフライン中に既読 seq が削除されたかを再確認する場合は、その seq より前の after_seq から読み直す。

Unison protocol 0.9.0 の `rooms` チャネルは認証済み user principal を必要とする。
`ListRooms` / `ListMessages` / `SubscribeRoom` は Human の直接/Org active membership（公開 standard Room の読取を除く）だけをアクセス根拠とし、
検証済み Machine の在籍だけでは許可しない。
`SendMessage` の as_machine 省略時は Human 直接/Org membership、指定時は active membership に加えて
その Machine が接続で検証済み・Room に在籍・`owner_user` が一致していることを要求する。
`DeleteMessage` の `as_machine` 省略時は Room 管理者・Human 送信者本人・Machine 発言の `sender_owner` 一致（未設定の過去行は管理者のみ）を許し、`as_machine` 指定時は元の senderKind/senderId 一致・現所有権・在籍に加えて `sender_owner` 一致（未設定の過去行は Room 管理者のみ）を要求する。

Unison の入力は snake_case（room_id、after_seq、msg_id、as_machine）、応答は HTTP と同じ camelCase。
`SubscribeRoom` は専用チャネルで snapshot 応答後、message / message_deleted Event を受け取る。
呼び出し手の双方向 `user_block` 集合が変わった場合は、cursor を巻き戻さず未送信 `pending` も捨てずに `visibility_changed` `{roomId,reason:"block_changed"}` Event を送る（クライアント側はブロック一覧と履歴を再取得して差し替える）。
HTTP/Unison とも、退出・除名・非公開化・Room 削除後は配送前に現在権限を再検査し、
`revoked` `{roomId}` を送って終了する。DB 障害時も古い権限を使わず接続を閉じる。
コミット後の購読再評価を保証し、既にソケットへ渡したデータの到着時刻は保証しない。

## Status log

- 2026-12-09: PR 2-1 の境界と PR 2-2 の範囲を定義。
- 2026-12-09: PR 2-2 の永続郵便受け、HTTP/SSE・Unison、共通 Rust SDK を Active 化。
- 2026-12-27: protocol 0.16.0 で Machine 発言の `senderHandle` と `GetRoom.machineHandles`、およびマシン単位宛先ヒント `agent@<machine_handle>` を定義（`mem_1CiRN68B4vBZQ8exNaPVyi`）。
- 2027-01-01: STORE-2（`user_block`）に伴い、ブロック集合変化時の非巻き戻し `visibility_changed` Event とブロック中の可視 `lastSeq` 契約を追記。
