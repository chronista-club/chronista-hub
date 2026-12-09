# 02. 場と郵便受け

> **Status**: Draft
> **Related**: spec 01、`mem_1ChqdipcHPGHz7NodRjagE`

## Abstract

Organization と Room の active membership を共有と対話の根拠にする。
つながりを個人間の永続フレンド関係として保持せず、所属する場から導出する。

## Motivation

組織・家族・仲間など異なる場の境界を保ち、未承認招待や退出済みの人に情報を渡さない。
Room に招き入れる VP World も所有者の意思を必要とする。

## Scope

- PR 2-1: Organization 作成・招待・本人承認・退出/除名、独立/Org Room、
  人の招待・承認、VP World 追加/除外、Presence `Audience.groups` と購読失効。
- PR 2-2: Room ごとの単調増加 `seq` を持つ永続テキスト、`after_seq` による履歴・不在時取得、
  本人削除、宛先 `target`、SSE/Unison リアルタイム配信と Rust SDK。
- 対象外: フレンド表、公開実況 Room、スレッド・リアクション・添付・通話、専用 GUI、Remote MCP。

## Requirements

- 個人 handle 取得済みの人は Organization を最大 3 個所有できる。同時作成も上限を超えない。
  handle は個人と同じ名前空間・予約語・有効な rename reserve に従う。
- 招待は pending のままでは権限を与えない。本人承認だけが active membership を作る。
- Org の owner/admin が招待・除名できる。admin は owner を除名できない。
  最後の Org owner は退出・除名できない。
- Room は独立、または Org 所属。直接 membership または所属 Org の active membership が
  アクセスを与える。検証済み World が Room に所属する接続にもアクセスを与える。匿名は不可。
- Room 作成者は owner。最後の owner が退出するとき、直接メンバーがほかにいれば拒否し、
  自分だけなら Room と付随する招待・World を削除する。
- World 追加は独立 Room の owner、または Org Room の active Org メンバーが行える。
  いずれも World の所有者本人またはその Org の代理権を必要とする。未登録/所有者不明は拒否する。
  除外は Room owner/Org owner・admin、または World 所有者本人・代理人が行える。
- `Audience.groups` は Org ID/handle と Room ID を受け付ける。Room への共有設定には呼び出し手の
  現在のアクセス権が必要。退出・除名・World 除外後、開いている購読も最新の権限で再評価し、
  見えなくなったカードは内容を含まない `removed` として通知する。

## Status log

- 2026-12-09: PR 2-1 の境界と PR 2-2 の範囲を定義。
