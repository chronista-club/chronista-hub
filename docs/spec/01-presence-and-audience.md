# 01. Presence と Audience

> **Status**: Active
> **Related**: `mem_1ChqHRE7ozQNHJTrHMJsk3`（アクション）、`mem_1Chp6LYZAMGR9EYZiEQ2sB`（構想背景）、design 01

## Abstract

Hub が「いま誰が・どの VP machine が・どの Club field が居るか」を Presence カードとして揮発的に保持し、HTTP（REST + SSE）と Unison（`presence` チャネル）で配る。各カードは `visibility`（`private` / `shared` / `public`）と、`shared` のときの `audience`（`users` / `machines` / `groups`）を持ち、読み取りのたびに現在の値で認可する。`vp-node` 登録（`nodes.Register`）も同じ `audience` で `shared` にできる。

## Motivation

- VP machine・人・Club field の在席を Hub の一か所で見たい。従来の `nodes.Discover` の `connected` は relay できる QUIC ソケットの有無（猶予 0 秒）で、回線の瞬断で点滅する。在席の表示には切断猶予が要る。
- `visibility = shared` は spec（`resource-base.visibility`）に値だけあり、`audience` が無いため `nodes.Register` では拒否していた。共有相手を明示できないと、private か public の二択になる。
- 猶予中にキャッシュした可視性で配ると、公開範囲を狭めた直後も猶予が切れるまで漏れる。自己申告の `node_id` を machine 共有の根拠にすると、なりすましで漏れる。どちらも認可の境界なので、実装前に形式モデル（`formal/lean/`・`formal/quint/`）で規則を固定する。

## Scope

### In

- Presence カード: 種別 `human` / `machine` / `club-field`、軽量サマリー、`connected` / `grace` の在席状態
- `audience`（`users` / `machines` / `groups`）を持つ `shared` 可視性。Presence と `vp-node` 登録の両方
- HTTP: `PUT /v1/presence`、`DELETE /v1/presence/{kind}/{id}`、`GET /v1/presence`、`GET /v1/presence/events`（SSE）
- Unison: protocol `0.8.0`、channel `presence`（`Upsert` / `Leave` / `List` / `Subscribe`）、`nodes.Register` / `nodes.Discover` の `shared` 対応
- `hub_resource.audience`（migration 014）

### Out

- Presence の永続化（Hub 再起動で消え、接続側が再送する）
- 未認証 REST（`/v1/tree`・`/v1/resources`）での `shared` の `vp-node` 公開（引き続き `public` だけ）
- `groups` の役割による絞り込み（membership があれば該当）、招待・承認フロー
- クライアント（VP / Club / Web）側の実装

## Requirements

### REQ-PRESENCE-001: 可視判定

- `public` は匿名を含む全員に見える。
- `private` はオーナー本人だけに見える。
- `shared` はオーナー本人と、`audience.users` に含まれる人、`audience.machines` のいずれかを **接続でオーナー検証済み** の viewer、`audience.groups` のいずれかの団体の membership を持つ人に見える。Room ID と招待・承認・退出時の失効は [spec 02](./02-rooms-and-mailbox.md) で拡張する。
- 匿名に見えるのは `public` だけ。
- 判定は Lean の `canView`（`formal/lean/PresenceCore.lean`）と一致する。

### REQ-PRESENCE-002: 在席状態

- 接続（Unison チャネル）または HTTP lease が 1 つでも生きていれば `connected`。
- 最後のセッションが明示退出なしに終わったら、`grace`（既定 60 秒）に入り、その間は在席として配る。猶予内に再接続すれば `connected` に戻る。
- 明示退出（`DELETE` / `presence.Leave` / `nodes.Unregister`）は猶予なしで即座に消える。
- 猶予が切れたら一覧から消え、購読者には `removed` が届く。

### REQ-PRESENCE-003: 読み取り時の認可

- 猶予中を含め、配る判断は常に現在の `visibility` / `audience` で行う。公開範囲を狭めた瞬間、見えなくなった購読者には `removed`（サマリーを含まない）が届く。

### REQ-PRESENCE-004: machine なりすまし防止

- `audience.machines` による可視化は、その `node_id` を正規オーナーとして登録した Unison 接続にだけ成立する。HTTP のクエリ・ヘッダや自己申告の `node_id` は根拠にしない。

### REQ-PRESENCE-005: オーナー主権

- `human` のカードは呼び出し本人のものだけ。`machine` / `club-field` のオーナーは本人、または本人が membership（`owner` / `admin` / `member`）を持つ団体。
- `human` のカードには、Hub が本人の `@handle` と表示名（`handle` / `displayName`、未設定なら省略）を添える。表示専用で、クライアントは指定できない。在席中に変えると購読者へ届く。
- 別オーナーのアクティブなカードや、別オーナーが登録済みの `vp-node` の `node_id` への上書き・退出は拒否する。

### REQ-PRESENCE-006: 入力の上限

- サマリーの文字列は 256 文字、配列は 32 要素まで。`audience` の各リストも 32 要素まで。`id` は 128 文字までの `[A-Za-z0-9_.:-]`。
- `audience` の handle（`@handle` / `handle`）は `usr_id` に解決して保存し、存在しない・種別が違う場合は拒否する。`shared` 以外で空でない `audience` は拒否する。

## Status log

- 2026-12-09: spec 02 に Room group・招待・承認・退出による即時再評価を追加。段 1 の Org group 共有（guest を含む）は維持する。
