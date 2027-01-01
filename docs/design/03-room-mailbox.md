# 03. Room mailbox

> **Status**: Active
> **Related**: spec 02、`mem_1ChqdipcHPGHz7NodRjagE`、`mem_1CiRN68B4vBZQ8exNaPVyi`
> **対象**: `storage/mailbox.rs`, `storage/display.rs`, `mailbox.rs`, `rooms.rs`, `unison_server.rs`, `chronista-hub-sdk/src/rooms.rs`

## Architecture

投稿・削除は Org 行→Room 行の順で既存 membership 変更と直列化する。
認可、`last_seq` 更新、メッセージ作成を同じ再試行可能なトランザクションに置く。
競合と明示された失敗だけを最大32回、jitter付き待機で再試行する。失敗時のロールバックは採番も戻す。削除は seq を保存し、本文と target を DB から消去する。

読み取りも現在の membership を同一トランザクションで検査する（公開 standard Room の読取を除く）。
非公開 Room の履歴読取・投稿・削除はいずれも直接または Org の active membership を必須とし、`room_machine` 在籍単体では許可しない。
Machine 名義の投稿（`as_machine`）は active membership に加えて接続検証済み ID・Room 在籍・`room_machine.owner_user` 一致を要求する。
削除は現在アクセスに加えて、Human 発言は送信者本人または管理権、Machine 発言は送信時所有アカウント（`room_message.sender_owner`、未設定の過去行は管理者のみ）または管理権が必要（`as_machine` 指定時は現所有権と在籍も照合する）。

## Subscription

PresenceHub の watch をコミット後の通知と membership 失効通知に共用する。
購読は通知を先に登録してから snapshot を取得し、初期取得と通知登録の隙間を作らない。
DB を正本とし、新規 seq の差分と既存 seq の tombstone 変更を最大200件ずつ読み直す。
after_seq 指定時の初回 snapshot.messages も最大200件。lastSeq は通常 Room 最新採番を維持するが（呼び出し手に有効な `user_block` がある場合は可視メッセージ基準の最新 seq）、
cursor は実際の返却末尾 seq（空なら指定 after_seq）とし、201件目以降は同じ購読で昇順 delta を送る。
after_seq 未指定時のみ空 snapshot と最新 lastSeq を cursor に使う。指定 cursor を後退させない。
`blocked_peer_ids` が変化した場合は cursor を巻き戻さず `pending` も捨てずに `visibility_changed`（`{roomId, reason: "block_changed"}`）を送り、全 await 完了後に購読側の状態を確定してキャンセルによる取りこぼしを防ぐ。
この上限は Unison の wire 8 MiB / 展開後16 MiB の frame 制限に収まる。
既存 tombstone の既知集合は初回 cursor 以下だけを含め、未配信 batch のイベントを飛ばさない。
watch の通知合流はメッセージを捨てない。削除済み ID の購読内集合で削除通知の重複を防ぐ。

未送信イベントを出す直前にも DB 認可を確認し、削除されていたメッセージは最新 tombstone に置換する。
アクセス喪失時は内容を含まない revoked を送り終了する。DB エラー時は閉じる。
Unison の verified Machines 変更でも同じ検査を行う。接続の検証状態変更と投稿/読取/削除トランザクションは接続単位の read/write lock で直列化する。ソケットに書き込んだ後の転送時間は保証対象外。

## やってはいけない

- 未承認 invite や自己申告 Machine ID にアクセスを与える。
- `after_seq` の新着だけで既存 seq の削除通知も回収できると仮定する。
- 通知キューの内容を再認可せず送る、DB エラー時に古い権限へ戻す。
- SDK の購読と request/response を同一 Unison チャネルで混在させる。
- Machine の `senderHandle` を `user` 表と混同したり、行ごとに `hub_resource` を個別 query する（`vp-node:<node_id>` の record id 直引き一括 query だけを使う）。

## Status log

- 2026-12-09: PR 2-2 の採番・認可・削除・配送境界を定義。
- 2026-12-27: protocol 0.16.0 で Machine 発言の `senderHandle` と `GetRoom.machineHandles` の一括解決を追加（`mem_1CiRN8bc8K9sTKcW4HMh9X`）。
- 2027-01-01: STORE-2（`user_block`）に伴い、非巻き戻し `visibility_changed` Event とブロック中の可視 `lastSeq` を追記。
