# formal/quint — Presence 状態機械モデル

`presence.qnt` は Presence エントリ 1 件（owner = `alice`）の接続ライフサイクル（接続・不意の切断・猶予・明示退出・時刻進行）と、読み取り時の認可（公開範囲の変更・world の検証）を状態機械として書き、4 つの設計規則を 1 つずつ外した比較モードで、対応する不変条件だけが反例（`Invariant violated`）になることを確かめる。Related: `mem_1ChqHRE7ozQNHJTrHMJsk3`。

## 実行コマンドと合格条件

```sh
bun formal/quint/check.ts
# 再現性: SEED（既定 20261209）・SAMPLES（既定 3000）・STEPS（既定 20）を環境変数で上書きできる
```

- `bunx @informalsystems/quint@0.33.1`（版固定）を使う。起動時に `--version` が `0.33.1` であることを確認する。
- 合格条件:
  1. 5 モードすべてで `quint test` の 9 シナリオが passing（期待値はフラグで分岐して書いてあり、全モードで成立する）。
  2. 5 モード × 5 不変条件 = 25 件の `quint run` が下の期待表どおり。`ok` は exit 0 かつ `No violation found`、`ng` は exit 1 かつ `Invariant violated` のみ。構文・型・実行時エラーやタイムアウトは `error` として FAIL。

### 期待表

| モード | 外した規則 | `inv_explicit_leave_immediately_offline` | `inv_no_flap_within_grace` | `inv_downgrade_revokes_immediately` | `inv_no_unverified_world_spoof` | `allInvariants` |
|---|---|---|---|---|---|---|
| `presenceCurrent` | なし | ok | ok | ok | ok | ok |
| `leaveEntersGrace` | `IMMEDIATE_LEAVE_CLEAR` | **ng** | ok | ok | ok | **ng** |
| `noGraceOnDisconnect` | `GRACE_ON_DISCONNECT` | ok | **ng** | ok | ok | **ng** |
| `cachedAuthzOnRead` | `LIVE_AUTHZ_ON_READ` | ok | ok | **ng** | ok | **ng** |
| `trustClaimedWorld` | `REQUIRE_VERIFIED_WORLD` | ok | ok | ok | **ng** | **ng** |

### 設計規則と不変条件

| フラグ | 不変条件 | 内容 |
|---|---|---|
| `IMMEDIATE_LEAVE_CLEAR` | `inv_explicit_leave_immediately_offline` | 明示退出の直後は猶予に入らず `effectiveOnline = false` |
| `GRACE_ON_DISCONNECT` | `inv_no_flap_within_grace` | 不意の切断から猶予満了まで、明示退出が無ければ `effectiveOnline` が途切れない（ghost 変数 `noFlapUntil` で約束を記録） |
| `LIVE_AUTHZ_ON_READ` | `inv_downgrade_revokes_immediately` | 猶予中でも、見えているのは現在の `policy` で認可される viewer だけ（切断時点の `cached` を読まない） |
| `REQUIRE_VERIFIED_WORLD` | `inv_no_unverified_world_spoof` | 見えているなら、オーナーが設定した `policy`（または `cached`）を **検証済み world だけ** で評価して説明できる |

## 実装との対応表

| モデル | 実装 |
|---|---|
| `Upsert` | HTTP `PUT /v1/presence`（`crates/chronista-hub-server/src/app.rs::put_presence` → `crates/chronista-hub-server/src/presence.rs::PresenceHub::upsert` の lease セッション）、Unison `presence.Upsert` / `nodes.Register`（`crates/chronista-hub-server/src/unison_server.rs` → `PresenceHub::upsert` の stream セッション） |
| `ReconnectWithinGrace` | 猶予中の `PresenceHub::upsert`（新しいセッションが付けば `liveness_at` は `Connected` に戻る） |
| `AbruptDisconnect` | Unison チャネルの終了（`PresenceHub::end_session`）、HTTP lease の期限切れ（`Entry::liveness_at` が lease 期限をセッション終了として扱う） |
| `ExplicitLeave` | HTTP `DELETE /v1/presence/{kind}/{id}`、Unison `presence.Leave` / `nodes.Unregister`（`PresenceHub::leave` がエントリを即削除） |
| `ChangeVisibility` | 公開範囲を変えた `PresenceHub::upsert`（エントリの `visibility` / `audience` を上書き。購読者には再評価で `removed` が飛ぶ） |
| `Tick` | 実時間。`Entry::liveness_at(now)` が `now < grace_until` を毎回評価し、`PresenceHub::sweep` と購読側の期限タイマーが期限切れを `removed` として流す |
| `RegisterVerifiedWorld` | Unison `nodes.Register`（認証済みで登録に成功した接続）／`presence.Upsert`（`vp-node` 行のオーナー本人）が接続ごとの `verified_worlds` に `node_id` を記録。HTTP には対応する経路が無い |
| `matches` | `presence.rs::can_view_presence`（Lean の `canView` と同じ分岐順） |
| `readVisible` | `PresenceHub::list_visible` と購読の再評価（`PresenceSubscription`） |

## 保証の範囲と信頼境界

- モデルはエントリ 1 件・viewer 4 人・world 2 つ・猶予 3 tick・セッション最大 2 の有限構成をランダムシミュレーション（`quint run`）で探索する。網羅的なモデル検査（Apalache / TLC）ではなく、反例が見つからないことは有限サンプル内の証拠に留まる。
- groups（団体 membership）による共有はこのモデルでは扱わず、Lean の `shared_exact_audience` が純粋関数として保証する。
- 複数エントリ間の干渉、`(kind, id)` のオーナー乗っ取り防止、DB 永続化（`hub_resource`）、ネットワーク上の順序・再送は捨象している。オーナー防御は Rust のテスト（`crates/chronista-hub-server/tests/presence.rs`）で確かめる。
- HTTP lease は「lease 期限 = セッション終了時刻」として `AbruptDisconnect` に写している（`docs/design/01-presence-hub.md` の lease 規則）。

## Room / Organization 状態機械

`rooms.qnt`（Related: `mem_1ChqdipcHPGHz7NodRjagE`）を同じ runner で追加検査する。
合計 10 モード、65 シナリオ、50 不変条件検査を要求する。

| モード | 外す規則 | ng になる不変条件（ほかは ok） |
|---|---|---|
| `roomsCurrent` | なし | なし |
| `inviteGrantsAccess` | `REQUIRE_INVITE_ACCEPT` | `inv_no_access_without_accept` |
| `enrollForeignWorld` | `ENFORCE_WORLD_OWNER_ON_ENROLL` | `inv_only_owner_enrolls_world` |
| `staleMembership` | `IMMEDIATE_REVOKE_ON_LEAVE` | `inv_removed_member_loses_access` |
| `unlimitedOrgCreation` | `ENFORCE_ORG_CAP_AND_HANDLE` | `inv_org_creation_respects_cap_and_handle` |

全比較モードで `allInvariants` も ng。全モード共通の 4 シナリオは承認・退出・World 除外・
3 個目の Org 作成を確かめる。前提フラグでなく、実際の所属・アクセス結果・追加 actor・
所有数が不変条件の検査対象。`accepted` は承認済みだった履歴を記録する ghost で、
未承認者への初回アクセスと、承認済みだった人の失効漏れを別々に検査する。
招待だけではキャッシュを更新しない。任意の pending 状態でアクセスしない純粋法則は Lean が扱う。

実装との対応:

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `CreateOrganization` | `storage/rooms.rs::Storage::create_organization`（個人行の競合検出と上限検査） |
| `Invite` / `Accept` / `LeaveOrRemove` | `Storage::invite_member` / `accept_invite` / `remove_member` |
| `EnrollWorld` / `RemoveWorld` | `Storage::change_room_world` |
| `cachedAccess` と即時更新 | `presence.rs::PresenceHub::bump_memberships` / `refresh_memberships`、`app.rs::presence_events`、`unison_server.rs::serve_presence` |


退出後は最新 membership の再解決で失効し、招待の受信だけで権限は増えない。

信頼境界: 3 人・2 種の場・2 World・所有数最大 4 の有限モデルを乱数探索する。
World の owner 代理権は固定 ownership に抽象化する。招待取消・owner 最後の 1 人・
DB 同時書き込み・通信順序・メールボックスの seq は対象外。これらのうち PR 2-1 の境界は
Rust 統合テスト、seq は PR 2-2 で扱う。純粋な Room アクセスの和は Lean が扱う。
