# 01. PresenceHub — 揮発する在席と読み取り時認可

> **Status**: Active
> **Related**: spec 01、`mem_1ChqHRE7ozQNHJTrHMJsk3`
> **対象**: `crates/chronista-hub-server/src/presence.rs`, `crates/chronista-hub-server/src/app.rs`, `crates/chronista-hub-server/src/unison_server.rs`, `crates/chronista-hub-server/src/storage.rs`, `crates/chronista-hub-server/src/hub_protocol.kdl`, `migrations/014_presence_audience.surql`, `formal/lean/`, `formal/quint/`

## Abstract

spec 01 を実装する。Presence はプロセス内の `PresenceHub`（メモリのみ）が持ち、HTTP と Unison の両方から同じ Hub を使う。可視判定は `can_view_presence` 一本で、Presence・`vp-node` の `Discover` の両方が通る。

## Architecture

```mermaid
flowchart LR
  subgraph HTTP["HTTP (app.rs)"]
    PUT["PUT /v1/presence"] --> HUB
    DEL["DELETE /v1/presence/{kind}/{id}"] --> HUB
    GET["GET /v1/presence"] --> HUB
    SSE["GET /v1/presence/events"] --> SUB
  end
  subgraph UNISON["Unison (unison_server.rs)"]
    NODES["nodes.Register / Unregister"] --> HUB
    NODES --> RELAY["RelayRegistry (猶予 0 秒)"]
    PCH["presence.Upsert / Leave / List / Subscribe"] --> HUB
    PCH --> SUB
    CONN["ConnState: verified_machines"]
    NODES --> CONN
    PCH --> CONN
  end
  HUB["PresenceHub (presence.rs)"] --> SUB["PresenceSubscription (再評価で差分)"]
  NODES --> DB[("hub_resource + audience")]
```

- `RelayRegistry` と `PresenceHub` は分ける。`nodes.Discover` の `connected` は relay できる生きた QUIC ソケットの有無（物理、猶予 0 秒、`tests/relay.rs` が依存）。在席の猶予は `PresenceHub` だけが持つ。
- `build_router(state)` / `spawn_unison(..)` は互換のため自前の Hub を作る。本番の `main.rs` は `build_router_with_presence` / `spawn_unison_with_presence` に同じ Hub を渡し、HTTP と Unison で在席を共有する。

## Data Model

### カード（HTTP / Unison 共通の JSON）

| field | 型 | 内容 |
|---|---|---|
| `kind` | `"human"` / `"machine"` / `"club-field"` | 種別 |
| `id` | string | `human` は本人の `usr_id`。他は `nd_...` / `fld_...` 等（1〜128 文字の `[A-Za-z0-9_.:-]`） |
| `owner` | string | オーナーの `usr_id`（人または団体） |
| `visibility` | `"private"` / `"shared"` / `"public"` | 既定 `private` |
| `audience` | `{ users, machines, groups }` | オーナー本人にだけ返す（共有相手の一覧は第三者に見せない） |
| `summary` | object | 種別ごとのサマリー（下表） |
| `liveness` | `"connected"` / `"grace"` | offline は一覧に出ない |
| `graceUntil` | ms（epoch） | `grace` のときだけ |
| `updatedAt` | ms（epoch） | 最後の Upsert |
| `handle` | string | `human` だけ。本人の `@handle`（`@` なし）。未取得ならキーごと無い |
| `displayName` | string | `human` だけ。本人の表示名。未設定ならキーごと無い |

| 種別 | `summary` |
|---|---|
| `human` | `app`, `statusText` |
| `machine` | `name`, `activeLanes`, `lanes[]`, `hasMachineAgent`, `endpoints[]` |
| `club-field` | `title`, `occupancy`, `performer`, `endpoint` |

未知の field は 400。文字列 256 文字・配列 32 要素まで。

`handle` / `displayName` は表示専用で、`resolve_caller` が読んだ `user` 行から Hub が詰める。クライアントが書ける `summary` に置くと他人の名前を名乗れてしまうため、カードのトップレベルに分けている。同一性と認可は `id` / `owner` で判定する。

### `Audience` の正規化

- `users`: `usr_...`（`account_type = user` の実在行）または `@handle` / `handle` → `usr_id`。
- `groups`: `usr_...` または `@handle` / `handle` で、`account_type = organization` の `usr_id`、またはアクセス権を持つ Room の `rm_...`（[design 02](./02-rooms-and-orgs.md)）。
- `machines`: `node_id` をそのまま（実在確認はしない。共有の成立は接続側の検証に任せる）。
- 重複は除く。`shared` 以外で空でない `audience` は 400（黙って捨てると共有できたと誤認させるため）。

### `hub_resource.audience`（migration 014）

`option<object>` と `audience.users` / `.machines` / `.groups`（`option<array<string>>`）。`nodes.Register` が `visibility = shared` のときだけ書く。`VP_NODE_REST_GUARD` は変えないので、未認証 REST からは `shared` の `vp-node` も見えない。

### ViewerContext

| field | HTTP | Unison |
|---|---|---|
| `usr_id` | Bearer の `sub` を `ensure_user` で解決。無ければ匿名 | 接続 principal の `sub` を `ensure_user` で解決 |
| `legacy_sub` | 生の `sub` | 同左 |
| `groups` | `orgs_of(usr_id)` の団体 `usr_id` + `room_groups` の Room ID | 同左 + 検証済み Machine が所属する Room。membership 世代または Machine 検証変更時に再取得 |
| `verified_machines` | 常に空 | この接続でオーナー検証済みの `node_id` |

`legacy_sub` は、旧版の `nodes.Register` が `hub_resource.owner` に生の `sub` を書いた行のためだけにある。オーナー判定は `owner == usr_id || owner == legacy_sub`。新しい登録は `usr_id` を書き、旧行は同じ人の再登録で `usr_id` に書き換わる。

## Implementation

### セッションと在席（`Entry::liveness_at`）

エントリは `streams`（Unison チャネル単位のセッション ID 集合）、`lease_until`（HTTP lease の期限）、`last_end`（最後の stream セッションが終わった時刻）を持つ。

```
streams が空でない or now < lease_until        → Connected
end = max(last_end, lease_until)                 // どちらも過去
now < end + grace                                → Grace { until: end + grace }
それ以外                                          → offline（None、掃除対象）
```

- **HTTP lease 規則**: `PUT /v1/presence` は lease セッション（既定 60 秒）を張る。再 PUT がハートビート。lease の期限切れは「その時刻にセッションが不意に終わった」として扱い、他に生きたセッションが無ければ猶予に入る（HTTP だけで在席するカードは最長 lease + grace で消える）。
- **明示退出**はエントリごと即削除する（猶予なし）。
- **猶予と lease の既定値**は 60 秒。`PresenceConfig { grace, lease }` で注入でき、テストは短い値や tokio の時間停止で検証する。
- 時刻は `tokio::time::Instant`。JSON の ms は Hub 作成時のアンカー（`Instant` と `SystemTime` の組）から換算し、同じ状態なら同じ値になる（購読の差分判定が揺れない）。

### 認可（`can_view_presence`）

分岐順は Lean の `canView` と同じ: public → 匿名拒否 → オーナー → private 拒否 → shared の `users` / `machines`（`verified_machines` と照合）/ `groups`。`list_visible` は毎回 `liveness_at(now)` と `can_view_presence` を両方評価し、可視性をキャッシュしない。

### オーナー検証

- `human`: `id` 省略時は本人の `usr_id`。他人の `id` や `owner` は 403。
- `machine` / `club-field`: `owner` 省略時は本人。団体を指定するなら `orgs_of` で `owner` / `admin` / `member` の membership が要る。
- `machine`: `hub_resource` の `vp-node:{id}` 行が別オーナーなら 403。
- 既にアクティブ（connected / grace）なエントリのオーナーが違えば、Upsert も退出も 403。期限切れエントリは無いものとして扱う。
- `nodes.Register` の成功（DB のオーナー条件を通った）は正なので、Hub に別オーナーの古いエントリがあっても置き換える（`upsert_authoritative`）。

### 名前の反映（`update_human_identity`）

表示名・`@handle` の変更（HTTP `PATCH /v1/me`・`PUT /v1/me/handle`、Unison `account.UpdateDisplayName` / `ClaimInitialHandle` / `ChangeHandle`）が DB で成功したら、同じ Hub の `human` カード（connected / grace）を書き換える。値が変わったときだけ版を上げ、購読者には通常の差分として `upserted` が届く。在席の更新ではないので `updatedAt` と lease は動かさない。在席していなければ何もせず、次の Upsert が `user` 行から詰め直す。

`user` 行の読み取りからカードへの書き込みまでは `PresenceHub::identity_gate`（`RwLock`）で順序づける。在席の Upsert は read、名前の変更は write を、行を読む前に取る。取らないと、変更前に行を読んだ Upsert や別の変更が後から古い名前を書き戻す。

### 購読（`PresenceSubscription`）

- Hub は変更ごとに `watch` の版を上げる。購読側は「版の変化」か「次の期限（lease 切れ・猶予切れ）」で起き、現在の可視カード一覧を作り直して、前回との差分を `upserted`（内容が変わった・新たに見えた）と `removed`（見えなくなった・消えた）で送る。
- 可視性の降格・猶予切れ・明示退出・`verified_machines` の変化は、すべてこの再評価で `removed` になる。イベント種別ごとの特別扱いは無い。
- `removed` は `{ kind, id }` だけでサマリーを含めない。

### HTTP

| method | path | 認証 | 応答 |
|---|---|---|---|
| `PUT` | `/v1/presence` | User JWT 必須 | 200 + 正規化したカード（400 / 401 / 403） |
| `DELETE` | `/v1/presence/{kind}/{id}` | User JWT 必須 | 200 `{ "removed": bool }`（403: 別オーナー） |
| `GET` | `/v1/presence?kind=` | 任意（不正な Bearer は 401） | 200 `{ "presence": [カード] }` |
| `GET` | `/v1/presence/events?kind=` | 同上 | SSE: `snapshot`（`{ presence }`）→ `upserted`（カード）/ `removed`（`{ kind, id }`） |

### Unison（protocol 0.8.0）

- `presence.Upsert` / `Leave` / `List` / `Subscribe`。カード JSON は HTTP と同じ。エラーは `nodes` と同じく `{ "error": ... }` で返す。
- `Subscribe` の応答が `snapshot`（`{ event: "snapshot", presence }`）、以降は同じチャネルに Event `upserted` / `removed` を push する。購読中も同じチャネルで他の request を受け付ける。
- チャネルごとにセッション ID を振り、チャネルが `Leave` なしで閉じたら `end_session`（猶予へ）。
- `ConnState`（接続ごと、`Weak<ConnectionContext>` で引く）が `verified_machines` を持ち、`nodes` と `presence` の両チャネルで共有する。記録するのは、認証済みで `nodes.Register` に成功した `node_id` と、`presence.Upsert` で `vp-node` 行のオーナー本人が登録した `machine` の `id`。`nodes.Unregister` で外す。
- `nodes.Register`: `visibility = shared` + `audience` を受け、`hub_resource` に保存し、`PresenceHub` に `machine`（サマリーは `name` / `endpoints`）として反映する。切断で `RelayRegistry` は即削除、`PresenceHub` は猶予。`Unregister` は両方即削除。未認証（permissive）登録はオーナーが無いので Presence に載せない。
- `relay.open`: `from` は同じ接続の `verified_machines` に限る。宛先は `Storage::node_visible_to`（`can_view_presence`）で判定し、見えない宛先は不在と同じ `offline` を返す。

## やってはいけない

- `RelayRegistry` に猶予を入れない。relay の到達性と在席の表示は別物で、`connected` は物理の真実を返す。
- HTTP のクエリ・ヘッダの `node_id` を `verified_machines` に入れない（Quint `trustClaimedMachine` / Lean `naive_claimed_machines_leak_shared` の反例そのもの）。
- 切断時点の可視性をエントリに複製して猶予中に使わない（Quint `cachedAuthzOnRead` / Lean `naive_cached_visibility_leaks_after_downgrade`）。
- `removed` にサマリーを載せない。見えなくなった相手に最後の内容を渡すことになる。
- `audience` を非オーナーに返さない。
- 既存 migration（001〜013）を書き換えない。`hub_resource` の変更は 014 以降に足す。

## Status log

- 2026-12-09: Draft（PR 1-1: formal + docs + サーバー実装）
- 2026-12-09: Active（PR #83 nightly マージ・PR 1-2 `chronista-hub-sdk` 追加）
- 2026-12-09: spec 02 の Room group と membership 世代による購読再評価を追加。送信済みイベントだけを可視状態に反映し、再評価中の未送信撤回を保持する。
- 2026-12-31 (`mem_1CiZJgGtSbVuYhRyCm7mrj`): `human` カードに `handle` / `displayName` を追加（protocol 0.19.0）し、在席中の変更を `update_human_identity` で反映。
- 2026-12-31: `v0.22.0` としてリリース出荷。
