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
Presence / Room 合計 10 モード、65 シナリオ、50 不変条件検査を要求する。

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
Rust 統合テスト、seq は下の mailbox モデルで扱う。純粋な Room アクセスの和は Lean が扱う。


## Mailbox 状態機械

`mailbox.qnt`（Related: `mem_1ChqdipcHPGHz7NodRjagE`）を同じ runner に登録する。
追加 8 モード × 9 シナリオ = 72 件、8 モード × 7 不変条件 = 56 件。
全体の合格条件は **18 モード / 137 シナリオ / 106 不変条件検査**。
既存と同じ固定 seed、samples、steps と exit code / `Invariant violated` 判定を使う。

| モード | 外す規則 | ng の不変条件（ほかは ok） |
|---|---|---|
| `mailboxCurrent` | なし | なし |
| `staleSequence` | `ATOMIC_SEQUENCE` | `inv_contiguous_sequence` |
| `inclusiveCursor` | `STRICT_AFTER_SEQ` | `inv_exact_catchup` |
| `retainedPayload` | `ERASE_DELETED` | `inv_tombstone_redacts` |
| `cachedRoomAccess` | `RECHECK_ACCESS` | `inv_no_revoked_delivery` |
| `rewindFutureCursor` | `PRESERVE_FUTURE_CURSOR` | `inv_cursor_never_rewinds` |
| `skipUnreadBatch` | `USE_BATCH_CURSOR` | `inv_no_cursor_skip` |
| `naiveMailbox` | 全部 | 上の 6 不変条件すべて |

全比較モードで `allInvariants` も ng。
`inv_contiguous_sequence` は各 Room の保存順の i 番目が seq i+1、last_seq が件数と一致することを
検査する。Prepare → 他の Append → CommitPrepared の順序で、事前 SELECT の採番競合を再現する。
`inv_exact_catchup` は cursor より大きい保存済みメッセージの昇順先頭 batch（最大 2 件）と返却列の完全一致を検査する。
削除済み行も列から落とさず、`inv_tombstone_redacts` が保存時の body/target 消去を検査する。
`inv_no_revoked_delivery` は送信時点の現在アクセスを ghost `leaked` に記録し、一度でも権限なしで
本文を返した履歴を拒否する。フラグそのものを不変条件の判定に使わない。

9 シナリオは分割回収、未来の cursor、並列採番、sleep 中の 2 件回収、cursor 復帰で重複なし、削除 seq 保持、
Human 退出/除名、World 除外、接続の World 検証喪失を具体的に通す。

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `Prepare` / `Append` / `CommitPrepared` | `storage/mailbox.rs::Storage::send_room_message` / `mailbox_transaction` の Room/Org 行直列化、認可再検査、採番と CREATE の同一トランザクション |
| `Fetch` / `cursor` | `Storage::list_room_messages` / `mailbox_snapshot` の `seq > after_seq` 昇順読取、`mailbox.rs::RoomSubscription::next_event` の復帰 cursor |
| `Delete` / `visible` | `Storage::delete_room_message` の DB body/target 消去、`storage/mailbox.rs::FIELDS` の tombstone JSON 変換 |
| `Subscribe` / `Deliver` / `LeaveOrRemove` / `ExcludeWorld` / `LoseVerification` | `mailbox.rs::RoomSubscription::next_event` / `refresh_event` の購読再認可と `unison_server.rs::serve_rooms` の接続変更通知 |

信頼境界: Room 2 個・各 4 メッセージまで・1 viewer と 1 World の有限構成で、
3000 samples × 20 steps の乱数探索を行う。全状態の網羅検証ではない。
投稿者は常に認可済みの別 actor として抽象化し、購読 viewer の権限変更と並行投稿を扱う。
投稿・削除主体の純粋認可は Lean、DB isolation/retry と実 HTTP/SSE/Unison の配送順序は
Rust 統合テストで確かめる。本文・target の null は空文字に抽象化する（Lean は Option で区別）。
権限変更そのものがネットワークを同期停止するとは仮定せず、次の Fetch/Deliver で現在の
アクセスを再確認して revoked にし、以後の購読を閉じる。OS socket の既送信バイトは対象外。

`RoomSubscription` は取得済みの未送信イベントも `room_message` で再読取し、membership 世代が
変わった場合は再評価する。Quint の Fetch/Deliver はこの再読取と出力を単一遷移へ抽象化する。
既読 seq の削除通知追跡（`deleted` ID 集合）、page limit の入力検証、watch の取りこぼし防止はモデル外で、
Rust の Room mailbox / SDK 統合テストを用いる。

`ResumeFrom(room, n)` はクライアントの復帰 cursor（0..6、現在値以上）を入力する。
保存メッセージは最大 4 件なので未来 cursor も探索に含まれる。
`highWater` は入力/配送で到達した最大 cursor の ghost 履歴で、
`inv_cursor_never_rewinds` は実 cursor がこれを下回らないことを検査する。
`Fetch` の cursor 更新は実 batch の最後の seq、空なら元の cursor に対応し、
`rewindFutureCursor` 比較モードは空 batch 時に `last_seq` で上書きする。
`futureCursorTest` は cursor 5 → seq 1 投稿 → 復帰を通す。
実装対応は `RoomSubscription::next_event` / `refresh_event` の snapshot cursor 更新である。

`Fetch` は after_seq 指定 snapshot と後続 delta batch の共通部分をモデル化する。
本番 snapshot の上限 200 件をモデル内の上限 2 件へ縮約し、4 件の蓄積で 2 batch を通す。
`skipped` は未返却 seq を cursor が飛び越えた時点を記録する ghost 履歴で、
`inv_no_cursor_skip` が一度でも起きた欠落を拒否する。
`skipUnreadBatch` は返却件数が正しくても cursor を DB 最新 last_seq へ進める誤実装を再現する。
`pagedCatchupTest` は 4 投稿 → 先頭 2 件 → 次の 2 件を確認する。
実装対応は `Storage::mailbox_snapshot` の LIMIT 200 と `RoomSubscription` の snapshot cursor。
after_seq 未指定の空 snapshot / lastSeq 初期化は Rust 統合テストで検査する。
