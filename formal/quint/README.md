# formal/quint — Presence 状態機械モデル

`presence.qnt` は Presence エントリ 1 件（owner = `alice`）の接続ライフサイクル（接続・不意の切断・猶予・明示退出・時刻進行）と、読み取り時の認可（公開範囲の変更・machine の検証）を状態機械として書き、4 つの設計規則を 1 つずつ外した比較モードで、対応する不変条件だけが反例（`Invariant violated`）になることを確かめる。Related: `mem_1ChqHRE7ozQNHJTrHMJsk3`。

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

| モード | 外した規則 | `inv_explicit_leave_immediately_offline` | `inv_no_flap_within_grace` | `inv_downgrade_revokes_immediately` | `inv_no_unverified_machine_spoof` | `allInvariants` |
|---|---|---|---|---|---|---|
| `presenceCurrent` | なし | ok | ok | ok | ok | ok |
| `leaveEntersGrace` | `IMMEDIATE_LEAVE_CLEAR` | **ng** | ok | ok | ok | **ng** |
| `noGraceOnDisconnect` | `GRACE_ON_DISCONNECT` | ok | **ng** | ok | ok | **ng** |
| `cachedAuthzOnRead` | `LIVE_AUTHZ_ON_READ` | ok | ok | **ng** | ok | **ng** |
| `trustClaimedMachine` | `REQUIRE_VERIFIED_MACHINE` | ok | ok | ok | **ng** | **ng** |

### 設計規則と不変条件

| フラグ | 不変条件 | 内容 |
|---|---|---|
| `IMMEDIATE_LEAVE_CLEAR` | `inv_explicit_leave_immediately_offline` | 明示退出の直後は猶予に入らず `effectiveOnline = false` |
| `GRACE_ON_DISCONNECT` | `inv_no_flap_within_grace` | 不意の切断から猶予満了まで、明示退出が無ければ `effectiveOnline` が途切れない（ghost 変数 `noFlapUntil` で約束を記録） |
| `LIVE_AUTHZ_ON_READ` | `inv_downgrade_revokes_immediately` | 猶予中でも、見えているのは現在の `policy` で認可される viewer だけ（切断時点の `cached` を読まない） |
| `REQUIRE_VERIFIED_MACHINE` | `inv_no_unverified_machine_spoof` | 見えているなら、オーナーが設定した `policy`（または `cached`）を **検証済み machine だけ** で評価して説明できる |

## 実装との対応表

| モデル | 実装 |
|---|---|
| `Upsert` | HTTP `PUT /v1/presence`（`crates/chronista-hub-server/src/app.rs::put_presence` → `crates/chronista-hub-server/src/presence.rs::PresenceHub::upsert` の lease セッション）、Unison `presence.Upsert` / `nodes.Register`（`crates/chronista-hub-server/src/unison_server.rs` → `PresenceHub::upsert` の stream セッション） |
| `ReconnectWithinGrace` | 猶予中の `PresenceHub::upsert`（新しいセッションが付けば `liveness_at` は `Connected` に戻る） |
| `AbruptDisconnect` | Unison チャネルの終了（`PresenceHub::end_session`）、HTTP lease の期限切れ（`Entry::liveness_at` が lease 期限をセッション終了として扱う） |
| `ExplicitLeave` | HTTP `DELETE /v1/presence/{kind}/{id}`、Unison `presence.Leave` / `nodes.Unregister`（`PresenceHub::leave` がエントリを即削除） |
| `ChangeVisibility` | 公開範囲を変えた `PresenceHub::upsert`（エントリの `visibility` / `audience` を上書き。購読者には再評価で `removed` が飛ぶ） |
| `Tick` | 実時間。`Entry::liveness_at(now)` が `now < grace_until` を毎回評価し、`PresenceHub::sweep` と購読側の期限タイマーが期限切れを `removed` として流す |
| `RegisterVerifiedMachine` | Unison `nodes.Register`（認証済みで登録に成功した接続）／`presence.Upsert`（`vp-node` 行のオーナー本人）が接続ごとの `verified_machines` に `node_id` を記録。HTTP には対応する経路が無い |
| `matches` | `presence.rs::can_view_presence`（Lean の `canView` と同じ分岐順） |
| `readVisible` | `PresenceHub::list_visible` と購読の再評価（`PresenceSubscription`） |

## 保証の範囲と信頼境界

- モデルはエントリ 1 件・viewer 4 人・machine 2 つ・猶予 3 tick・セッション最大 2 の有限構成をランダムシミュレーション（`quint run`）で探索する。網羅的なモデル検査（Apalache / TLC）ではなく、反例が見つからないことは有限サンプル内の証拠に留まる。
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
| `enrollForeignMachine` | `ENFORCE_MACHINE_OWNER_ON_ENROLL` | `inv_only_owner_enrolls_machine` |
| `staleMembership` | `IMMEDIATE_REVOKE_ON_LEAVE` | `inv_removed_member_loses_access` |
| `unlimitedOrgCreation` | `ENFORCE_ORG_CAP_AND_HANDLE` | `inv_org_creation_respects_cap_and_handle` |

全比較モードで `allInvariants` も ng。全モード共通の 4 シナリオは承認・退出・Machine 除外・
3 個目の Org 作成を確かめる。前提フラグでなく、実際の所属・アクセス結果・追加 actor・
所有数が不変条件の検査対象。`accepted` は承認済みだった履歴を記録する ghost で、
未承認者への初回アクセスと、承認済みだった人の失効漏れを別々に検査する。
招待だけではキャッシュを更新しない。任意の pending 状態でアクセスしない純粋法則は Lean が扱う。

実装との対応:

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `CreateOrganization` | `storage/rooms.rs::Storage::create_organization`（個人行の競合検出と上限検査） |
| `Invite` / `Accept` / `LeaveOrRemove` | `Storage::invite_member` / `accept_invite` / `remove_member` |
| `EnrollMachine` / `RemoveMachine` | `Storage::change_room_machine` |
| `cachedAccess` と即時更新 | `presence.rs::PresenceHub::bump_memberships` / `refresh_memberships`、`app.rs::presence_events`、`unison_server.rs::serve_presence` |


退出後は最新 membership の再解決で失効し、招待の受信だけで権限は増えない。

信頼境界: 3 人・2 種の場・2 Machine・所有数最大 4 の有限モデルを乱数探索する。
Machine の owner 代理権は固定 ownership に抽象化する。招待取消・owner 最後の 1 人・
DB 同時書き込み・通信順序・メールボックスの seq は対象外。これらのうち PR 2-1 の境界は
Rust 統合テスト、seq は下の mailbox モデルで扱う。純粋な Room アクセスの和は Lean が扱う。


## Mailbox 状態機械

`mailbox.qnt`（Related: `mem_1ChqdipcHPGHz7NodRjagE`）を同じ runner に登録する。
追加 8 モード × 9 シナリオ = 72 件、8 モード × 7 不変条件 = 56 件。
全体の合格条件は **23 モード / 182 シナリオ / 131 不変条件検査**（下の Lobby 節の 5 モード / 45 シナリオ / 25 件を含む）。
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
Human 退出/除名、Machine 除外、接続の Machine 検証喪失を具体的に通す。

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `Prepare` / `Append` / `CommitPrepared` | `storage/mailbox.rs::Storage::send_room_message` / `mailbox_transaction` の Room/Org 行直列化、認可再検査、採番と CREATE の同一トランザクション |
| `Fetch` / `cursor` | `Storage::list_room_messages` / `mailbox_snapshot` の `seq > after_seq` 昇順読取、`mailbox.rs::RoomSubscription::next_event` の復帰 cursor |
| `Delete` / `visible` | `Storage::delete_room_message` の DB body/target 消去、`storage/mailbox.rs::FIELDS` の tombstone JSON 変換 |
| `Subscribe` / `Deliver` / `LeaveOrRemove` / `ExcludeMachine` / `LoseVerification` | `mailbox.rs::RoomSubscription::next_event` / `refresh_event` の購読再認可と `unison_server.rs::serve_rooms` の接続変更通知 |

信頼境界: Room 2 個・各 4 メッセージまで・1 viewer と 1 Machine の有限構成で、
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


## Lobby クライアント状態機械

`lobby.qnt`（Related: `mem_1ChrGL9eBVKgCicPsq64Lx`）を同じ runner に登録する。
対象は server ではなくクライアント側の `LobbyEngine`（`crates/chronista-hub-lobby-core`）で、
1 本の Unison QUIC 接続が切断・再接続をまたぐときに、DesiredPresence・Room 購読・既読 cursor・
revoked 時のローカル消去を保てるかを状態機械として書く。
追加 5 モード × 9 シナリオ = 45 件、5 モード × 5 不変条件 = 25 件。
全体の合格条件は **23 モード / 182 シナリオ / 131 不変条件検査**。

| モード | 外す規則 | ng の不変条件（ほかは ok） |
|---|---|---|
| `lobbyCurrent` | なし | なし |
| `forgetPresenceOnReconnect` | `RESTORE_DESIRED_PRESENCE` | `inv_presence_restored_after_reconnect` |
| `resetCursorOnReconnect` | `RESUME_FROM_READ_CURSOR` | `inv_read_cursor_monotonic`、`inv_exact_catchup_after_reconnect` |
| `skipGapOnReconnect` | `RECOVER_OFFLINE_GAP` | `inv_exact_catchup_after_reconnect` |
| `retainRevokedRoomCache` | `PURGE_ON_REVOKE` | `inv_revoked_room_purged` |

全比較モードで `allInvariants` も ng。`resetCursorOnReconnect` だけは 1 つの規則で 2 つの不変条件が破れる。
再接続時に `CursorStore` を読まず readSeq を 0 から作り直し after_seq = 0 で再購読すると、
cursor の巻き戻り（monotonic）と既受信分の重複（exact catch-up）が同時に起きるため。
`skipGapOnReconnect` は after_seq を server の最新 seq にする逆向きの誤実装で、cursor は前進する
（monotonic は ok）が、切断中に届いたメッセージを取りこぼす（exact catch-up だけ ng）。
欠落と重複を別モードで分けて検出する。

### 不変条件

- `inv_presence_restored_after_reconnect`: 接続中かつ再接続同期（`Sync`）済みなら、server 側 card が
  DesiredPresence（`lit` / `vis` / `summary`）と一致する。DesiredPresence が Leave（`DARK`）なら server も消えている。
  加えて、DesiredPresence と食い違う card が点いていてよいのは切断で残った旧セッションの残骸（`orphaned`）だけで、
  Leave 後に再 Set なしで再点灯しない。server card は切断で即消えず、`GraceExpire`（旧セッションの猶予満了）で消える。
- `inv_read_cursor_monotonic`: 各 Room の readSeq（`cursor`）が ghost `highWater`（到達最大値）を下回らない。
  revoked による `CursorStore::remove_room` だけが cursor と `highWater` をそろって 0 に戻す正規の消去。
- `inv_exact_catchup_after_reconnect`: 接続中かつ同期済みで購読中の Room では、ローカル buffer が
  購読開始時の cursor（ghost `base`）より大きい server の全 seq を、昇順・重複なし・欠落なしで 1 回ずつ持ち、
  cursor が server の last seq に追いついている。切断中・同期前の投稿も再購読で回収されなければならない。
  これは「再接続時の cursor より大きい seq を丁度 1 回」より強く、再接続前に受信済みの分の重複も拒否する。
- `inv_revoked_room_purged`: `revoked`（membership 喪失・除名・Room 削除）を受けた Room は、
  購読中の push でも再接続時の再購読失敗でも、同じ遷移で buffer が空・購読が閉じ・永続 cursor が消えている。
  ghost `revokedSeen` は再参加後の `Select` 成功で下ろす。

9 シナリオは、Set → 切断 → 猶予満了 → 再接続で presence 復元、Leave → 切断 → 再接続で消えたまま（2 周）、
切断中の Leave が再接続で server に届く、購読中のライブ受信、切断中 2 件の投稿 → 再接続で丁度回収と cursor、
購読中の revoked で消去、切断中の revoked を再購読で検出して消去、消去後の再参加で seq 1 から取り直し、
2 Room で片方回収・片方消去を具体的に通す。期待値はフラグで分岐し、全モードで成立する。

### 実装との対応表

| モデル | `crates/chronista-hub-lobby-core/src/` の実装 |
|---|---|
| `Disconnect` / `Reconnect` / `Sync` | `engine.rs` の actor（`Actor::link_lost` → バックオフ → `Actor::run_connection`。接続ごとに presence 再送と Room 再購読をやり直す） |
| `SetPresence` / `ClearPresence` / `desired` | `snapshot.rs::DesiredPresence`（visibility private/shared/public + summary）と `LobbyEngine::set_my_presence` / `clear_my_presence`。接続中は即 `presence.Upsert` / `presence.Leave`、再接続時は `engine.rs::Actor::restore_presence` が `DesiredPresence` があれば再 Upsert、未接続中に閉じていれば（`pending_leave`）Leave |
| `Select` / `resume` | `engine.rs::LobbyEngine::select_room` / `Actor::subscribe_room` と `UnisonRoomSubscription` の after_seq = `CursorStore::get` |
| `advance` / `cursor` / `highWater` | `cursor.rs::CursorStore::advance`（単調。小さい seq では下げない） |
| `Post`（ライブ受信） | `UnisonRoomSubscription` の `message` 受信 → `snapshot.rs::RoomBuffer::merge`（seq キーで重複排除・tombstone 置換）。cursor の前進は UI の `LobbyEngine::mark_active_room_read` → `CursorStore::advance` |
| `Revoke` / `purge` | `engine.rs::Actor::purge_room`: 購読を閉じ、Room のキャッシュを空にし、`cursor.rs::CursorStore::remove_room` を同じ処理で行ってから `LobbyEvent::RoomRevoked` |
| `GraceExpire` / `server` | hub 側 `PresenceHub` の猶予満了（`presence.qnt` の `Tick`）。クライアントからは観測のみ |

### 保証の範囲と信頼境界

- Room 2 個・各 4 メッセージまで・公開範囲 3 種 × summary 2 種の有限構成を、3000 samples × 20 steps で乱数探索する。
  全状態の網羅検証ではない。
- server 側の seq 採番の連続性・after_seq の厳密性・認可再検査は `mailbox.qnt`、presence の猶予と可視性は
  `presence.qnt` が扱う。ここでは server を「seq 1..last を正しく返し、失効を revoked で返す」相手として抽象化する。
- `Sync` は再接続後の presence 再送とすべての購読 Room の再購読を 1 遷移に縮約する。実装では Room ごとの
  再購読が順に進むが、同期完了前（`synced = false`）は不変条件の対象外にしている。
- ライブ受信と revoked push は server の送信とクライアントの受信を同じ遷移にまとめる。QUIC stream 上の再送・
  順序入れ替え、OS socket の既送信バイト、`CursorStore` のファイル書き込みの原子性・クラッシュ復旧はモデル外で、
  `crates/chronista-hub-lobby-core` の Rust テストで確かめる。
- 接続中の Room 選択解除（unselect）と既読 UI（未読数表示）は扱わない。cursor は「受信済み seq」として扱う。
  Rust の cursor は UI が `mark_active_room_read` で進める既読 seq で、受信済みだが未読の分は再接続時の
  after_seq = 既読 seq の再購読で再び届く。重複は `RoomBuffer` の seq キー統合が落とすため、buffer 上の
  「昇順・重複なし・欠落なし」はモデルと同じく成り立つ（`crates/chronista-hub-lobby-core/tests/lobby_engine.rs` の再接続段）。
- モデルは複数 Room の同時購読を扱うが、`LobbyEngine` が購読するのはアクティブ Room 1 つ。ほかの Room の失効は
  一覧の再同期（`refresh` / 再接続）で現れ、選択時の再購読が `forbidden` / `not found` なら同じ `purge_room` を通る。

## 公開玄関 状態機械（publichub.qnt）

`publichub.qnt`（Related: `mem_1Ci1F6wRHYj5EbJ6iQ2Xev`）を同じ runner に登録する。Room 1 つ（持ち主 `owner` は常にメンバー）と
viewer 4 人（未ログインの `guest` を含む）で、公開 Room の購読・非公開化・招待なし参加・投稿・1 対 1 窓口の扉の開閉を扱う。
5 モード × 7 シナリオ、5 モード × 5 不変条件 = 25 件の期待表を要求する。

| モード | 外した規則 | `inv_unpublished_no_outsider_subscription` | `inv_joined_can_post` | `inv_no_direct_open_when_closed` | `inv_only_members_post` | `allInvariants` |
|---|---|---|---|---|---|---|
| `publicHubCurrent` | なし | ok | ok | ok | ok | ok |
| `keepSubscriptionOnUnpublish` | `REVOKE_ON_UNPUBLISH` | **ng** | ok | ok | ok | **ng** |
| `joinWithoutMembership` | `JOIN_GRANTS_MEMBERSHIP` | ok | **ng** | ok | ok | **ng** |
| `ignoreDirectToggle` | `ENFORCE_DIRECT_TOGGLE` | ok | ok | **ng** | ok | **ng** |
| `postWithoutMembership` | `POST_REQUIRES_MEMBERSHIP` | ok | ok | ok | **ng** | **ng** |

| フラグ | 不変条件 | 内容 |
|---|---|---|
| `REVOKE_ON_UNPUBLISH` | `inv_unpublished_no_outsider_subscription` | 非公開の間、開いている購読はメンバーのものだけ（`is_public: true → false` で Guest・非メンバーの購読は即 `revoked`） |
| `JOIN_GRANTS_MEMBERSHIP` | `inv_joined_can_post` | `JoinPublicRoom` した人（退出していない）は投稿できる |
| `ENFORCE_DIRECT_TOGGLE` | `inv_no_direct_open_when_closed` | 扉（`allow_direct_contact`）が閉じている間に新規の 1 対 1 は開かれない（ghost `openedWhileClosed`） |
| `POST_REQUIRES_MEMBERSHIP` | `inv_only_members_post` | 公開 Room でも投稿はメンバーだけ（ghost `postedByNonMember`） |

実装との対応:

| モデル | 実装 |
|---|---|
| `Subscribe` / `canRead` | Unison `rooms.SubscribeRoom`（Guest も可）→ `mailbox.rs::RoomSubscription::open`、`storage/mailbox.rs` の `ACCESS`（読取系だけ `$public_read`） |
| `Unpublish` / `Publish` | Unison `rooms.UpdateRoom` → `rooms::ops::update_room`（Room 行の更新 + `bump_memberships`）。購読側は `RoomSubscription::next_event` の再認可で `revoked` |
| `JoinPublicRoom` | Unison `rooms.JoinPublicRoom` → `Storage::join_public_room` |
| `SendMessage` | `Storage::send_room_message`（`$public_read = false`、Human は `$active`） |
| `ToggleDirect` / `OpenDirectContact` | Unison `frontdoor.UpdateFrontDoor`（`allow_direct_contact`）/ `frontdoor.OpenDirectContact` → `Storage::open_direct_contact` |

保証範囲: Room 1 つ・有限の viewer をランダムシミュレーションで探索する。Org 経由の membership、Machine、
複数 Room 間の干渉、DB のトランザクション分離は捨象し、Rust の統合テスト（`crates/chronista-hub-sdk/tests/public_hub_sdk.rs`、
`crates/chronista-hub-server/tests/front_door.rs`）で確かめる。純粋な認可の和は Lean の `PublicHubCore` が扱う。

## Field 台帳・LIVE・Join 状態機械（fields.qnt）

`fields.qnt`（Related: `mem_1CiPkzLnMFjtEA9YExBquk`、`mem_1CiPkzY3WARbhovkJQ3bUe`）を同じ runner に登録する。
Field 1 件について、台帳明示作成（案 B）・公開範囲変更・関連 Room メンバー除名・台帳削除・LIVE セッション点灯（`OpenSession`）・不意の切断（60s grace）・明示消灯（`CloseSession`）・`JoinField`（ロール付き `join_token` 発行）を扱う。
6 モード × 6 シナリオ = 36 件、6 モード × 6 不変条件 = 36 件の期待表を要求する。

| モード | 外した規則 | `inv_live_implies_registered_ledger` | `inv_only_authorized_host_opens_session` | `inv_explicit_close_stops_join` | `inv_no_unauthorized_join_issue` | `inv_performer_token_only_for_performers` | `allInvariants` |
|---|---|---|---|---|---|---|---|
| `fieldsCurrent` | なし | ok | ok | ok | ok | ok | ok |
| `autoCreateOnOpen` | `REQUIRE_LEDGER_ON_OPEN` | **ng** | ok | ok | **ng** | ok | **ng** |
| `outsiderCanHost` | `ENFORCE_HOST_OWNER` | ok | **ng** | ok | ok | ok | **ng** |
| `closeEntersGrace` | `IMMEDIATE_CLOSE_CLEAR` | ok | ok | **ng** | ok | ok | **ng** |
| `staleAuthzOnJoin` | `LIVE_AUTHZ_ON_JOIN` | ok | ok | ok | **ng** | ok | **ng** |
| `laxPerformerRole` | `STRICT_PERFORMER_ROLE` | ok | ok | ok | ok | **ng** | **ng** |

実装との対応:

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `CreateField` / `UpdateVisibility` / `DeleteField` | `fields::ops::create_field` / `update_field` / `delete_field`（`storage/fields.rs`、削除時は `FieldLiveHub::remove` で LIVE も即消灯） |
| `OpenSession` / `AbruptDisconnect` / `CloseSession` | `fields::ops::open_session`（未登録は `NotFound`、`can_host_field` 検査）、Unison チャネル切断時の `FieldLiveHub::end_session`（60s grace）、`fields::ops::close_session`（即消灯） |
| `JoinField` | `fields::ops::join_field`（`FieldLiveHub::read_lifecycle` 共有ロック下で所属情報・現在の台帳設定・現在の LIVE 状態を読み、`PresenceHub::membership_version` が並行更新されていれば再読取してから EdDSA `join_token` を署名発行） |

保証範囲: Quint モデルは各遷移（`JoinField`・`UpdateVisibility`・`OpenSession` 等）を単一の原子的ステップとして理想化した Field 1 件・viewer 4 種・grace 2 tick の有限構成を乱数シミュレーションで探索する。Rust 実装における非同期並行実行の競合防止（SurrealQL トランザクション内の部分更新、`FieldLiveHub` RwLock と `membership_version` 再検査による古い所属/公開設定と新 LIVE 接続先の混合防止）、Ed25519 暗号署名と DB 署名鍵の永続化、handle 改名時の複数セッション引き継ぎは Quint モデル外とし、Rust 統合テスト（`crates/chronista-hub-server/tests/fields.rs`）で確かめる。
