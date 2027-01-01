# 02. Organization と Room

> **Status**: Active
> **Related**: spec 02、`mem_1ChqdipcHPGHz7NodRjagE`
> **対象**: `crates/chronista-hub-server/src/rooms.rs`, `crates/chronista-hub-server/src/storage/rooms.rs`, `crates/chronista-hub-server/src/presence.rs`, `crates/chronista-hub-server/src/unison_server.rs`, `migrations/015_orgs_and_rooms.surql`

## Architecture

User JWT を既存 verifier で認証し、`Storage` のトランザクション内で membership を検査・変更する。
Org は既存 `user`（`account_type=organization`）と `org_membership` を使う。
Room の認可は直接 membership と Org active membership の和（`room_machine` 在籍だけでは許可しない）。
Org Room の直接 `owner` 権限は現在の Org active membership を必須条件とする。
Org の `guest` は Room の active membership と Machine 代理権に含めない。
既存の Org を直接指定する Presence group 共有は、従来どおり guest も含む。

## Data Model

Migration 015 は `org_invite`、`room`、`room_member`、`room_invite`、`room_world` を追加する（`room_world` は 019 で `room_machine` へ写した。以降は `room_machine` だけを読む）。
Migration 022 は `room_machine.owner_user`（登録時の個人または Org の `usr_id`）を追加・backfill し、
`room_message.sender_owner`（送信時の所有アカウント `usr_id`）の列定義を追加する（既存の過去メッセージは未設定のまま残し、Room 管理者のみ削除可）。
また Org active membership を失った孤立 `room_member { role: 'owner' }` 行を掃除する（外部ゲスト `role = 'member'` と独立 Room は触らない）。
`room_machine.owner_user` の backfill は解決先が Org または `added_by` 本人のときのみ採用し、再登録による個人ノードの所有者上書きを防ぐ（rollout 注記: 022 より前に Presence だけで登録され `hub_resource` 行がない Org 所有 Machine は `added_by` 個人に帰属する。また 022 より前に Org を脱退済みの人の個人 `room_machine` 行は `added_by` で backfill される。active membership が必須のため権限にはならないが、`GetRoom.machines` に残り再参加時に在籍が戻る）。
`remove_member`（Org / Room）では対象個人が所有する `room_machine` を連動削除し（Org 所有 Machine は保持）、
`Org` 除名では配下 Org Room の直接 `room_member` / `room_invite` も削除する。
`unregister_node_as`（`unregister_node_as_detailed`、`take_errors()` ベースの `retry_on_conflict` 付き）は同じトランザクションで `room_machine` を削除し、
`handle` 指定のみの `Unregister` は旧互換の record id `vp-node:<handle>` を対象として（同名 handle の複数ノード一括削除は行わない）、削除時に解決済み `node_id` で Presence 削除と membership 世代更新を行い、再登録による Room 権限引き継ぎを防ぐ。
招待と active membership は別表。人間の参照は `usr_id`、Room は `rm_...`、Machine は `nd_...`。
Room ID は既存 user ID と同じ乱数 ID 生成を使い prefix を `rm_` とする。

Org 作成は個人行を、Org membership 変更は Org 行を、Room 変更は Room 行をトランザクション内で
更新する。`membership_revision` の書き込み競合で同じ対象への変更を直列化し、count/権限検査と
実書き込みの間の競合を防ぐ。Org Room では Org 行→Room 行の順に更新する。

## Implementation

- `POST /v1/orgs`: `{handle, displayName?}`。`MAX_OWNED_ORGS=3`。handle の検査、reserve、所有数、
  個人 handle を確認して Org と owner membership を同時作成する。
- `GET /v1/orgs`: `{orgs, invites}`。`GET /v1/orgs/{handle}` は所属者に Org/メンバーを返し、
  pending 招待は owner/admin のみに返す。
- `POST /v1/orgs/{handle}/invites`: `{user, role?}`。role は `member`（既定）/`admin`。
  `POST .../invites/accept` は本人の招待のみ承認する。
- `DELETE .../invites/{user}` は本人辞退または管理者取消、`DELETE .../members/{user}` は退出/除名。
  user は `usr_...` / `@handle` / `me`。
- `POST /v1/rooms`: `{name, org?}`。trim 後 1〜100 Unicode scalar values。
  Org 指定には `role_can_publish` の membership が必要。
- `GET /v1/rooms`: `{rooms, invites}`。`GET /v1/rooms/{roomId}` はアクセス可能な人に
  `{roomId, name, orgUser, createdBy, createdAt, members, machines, invites}` を返す。
- Room の invite/accept/delete は Org と同じ path 構造。招待は active メンバー、取消は
  本人または直接 owner。除名は直接 owner または Org owner/admin。
- 独立 Room の最後の owner は他の直接メンバーを残して抜けられない。本人の退出で自分だけなら Room 自体と mailbox メッセージを同一トランザクションで削除する。
  Org Room は除名・退出で自動削除しない。Org から除名・退出すると配下 Org Room の直接 membership・招待・個人所有 Machine 登録も連動削除する。
- `POST .../machines`: `{nodeId}`。Room 側許可と `hub_resource` / active Presence の owner 検査を
  両方通す。Org 代理権も現在の membership で検査する。削除は `DELETE .../machines/{nodeId}`。
- `PresenceHub` の membership 世代を変更時に進め、既存の watch 通知で購読を起こす。
  世代変更時のみ Storage から group を再取得し、SSE/Unison の `reconcile` に渡す。
  Unison 接続の verified Machines が変化した場合も再取得する。DB エラー時は古い group を使わない。

形式モデルの保証範囲は `formal/lean/README.md` / `formal/quint/README.md`。
テストは `tests/rooms.rs`。ネットワークの配送完了時刻までを同期保証するものではなく、
権限変更コミット後の次の購読再評価で古い membership を使わない。

## やってはいけない

- 永続フレンド表を追加する、招待だけで group に加える、自己申告 Machine を検証済み扱いする。
- Machine owner 検査や最後の owner 検査を事前の SELECT だけで完結させる。
- 既存 migration / ADR の本文を改変する。
- metadata group と Org の代理権を混同する。Room ID は `Caller.memberships` に混ぜない。

## Status log

- 2026-12-09: PR 2-1 の認可・同時変更・購読失効の設計。
- 2026-12-09: PR 2-2 で mailbox の削除を Room 削除へ統合。[design 03](03-room-mailbox.md) を追加。
