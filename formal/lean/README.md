# formal/lean — Presence / Room 認可核の構造モデル

`PresenceCore.lean` は Presence カードの可視判定（`canView`）と、猶予（grace）を含む可視オンライン判定（`visibleOnline`）を Lean 4 で書き、構造法則と反例を構成的に証明する。Related: `mem_1ChqHRE7ozQNHJTrHMJsk3`。

## 実行コマンドと合格条件

```sh
bun formal/lean/check.ts
```

- ツールチェーンは `lean-toolchain`（`leanprover/lean4:v4.36.0`）で固定。`check.ts` は `formal/lean/` を cwd にして `lean -DwarningAsError=true PresenceCore.lean` を走らせる（elan の toolchain 解決が cwd 基準のため）。
- 合格条件:
  1. コメント除去後のソースに禁止トークン（`sorry` / `admit` / `axiom` / `native_decide` / `@[implemented_by` / `@[extern` / `@[csimp` / `run_cmd` / `by_elab` / `elab` / `macro` / `initialize` / `builtin_initialize` / `unsafe` / `Classical` / `propext` / `Quot.sound`）が無い。
  2. 宣言された `theorem` と `check.ts` の `EXPECTED_THEOREMS`（Presence 19 本、Room 9 本、Mailbox 23 本、PublicHub 26 本）が完全一致し、各定理の直後に `#print axioms` がある。
  3. `lean` が exit 0 で、出力が各 namespace の合計 77 行の `'<namespace>.<name>' does not depend on any axioms` だけである（空公理の完全ホワイトリスト。警告・他の出力は FAIL）。

## 定理一覧

| 定理 | 主張 |
|---|---|
| `natEq_refl` / `natEq_sound` / `natEq_false_of_ne` | 構成的な Nat 等価判定 `natEq` の反射性・健全性・`≠` との対応 |
| `or_true_left` / `or_true_right` / `or_true_cases` / `or_false_intro` / `and_false_left` | Bool 演算の補助（標準補題の `propext` 依存を避けるため自前で証明） |
| `natMem_iff_mem` / `anyMem_iff` | `natMem x ys = true ↔ x ∈ ys`、`anyMem xs ys = true ↔ ∃ x, x ∈ xs ∧ x ∈ ys`（所属判定が `List.Mem` と一致） |
| `owner_always_can_view` | 認証済みオーナー本人は任意の `Visibility` で見える |
| `private_hides_from_non_owner` | `privateVis` は匿名にも `u ≠ owner` にも見えない |
| `anonymous_sees_only_public` | 匿名に見えるなら `vis = publicVis` |
| `shared_exact_audience` | `u ≠ owner` に対し、`sharedVis us ws gs` が見える ⇔ `u ∈ us ∨ (ws ∩ verifiedMachines ≠ ∅) ∨ (gs ∩ memberGroups ≠ ∅)`（健全かつ完全） |
| `visible_online_requires_current_authz` | `visibleOnline = true` なら現在の `vis` で `canView = true`（猶予中でも読み取り時の認可が要る） |
| `grace_expires` | `t ≤ now` なら `grace t` は `effectiveOnline = false` |
| `downgrade_to_private_revokes_during_grace` | 猶予中（`now < t`、`effectiveOnline = true`、`publicVis` なら匿名にも見えていた）でも、`privateVis` へ降格した瞬間に匿名・非オーナーへの `visibleOnline` は `false` |
| `naive_claimed_machines_leak_shared` | 反例: 自己申告 `claimedMachines` を信じる誤実装では、`verifiedMachines = []` の非オーナーに `sharedVis [] [w] []` が見える（正しい `canView` では見えない） |
| `naive_cached_visibility_leaks_after_downgrade` | 反例: 切断時点の `publicVis` を猶予中キャッシュする誤実装では、`privateVis` 降格後も非オーナーに見える（正しい `visibleOnline` では見えない） |

## 実装との対応表

| モデル | 実装 |
|---|---|
| `Visibility` | `crates/chronista-hub-server/src/model.rs` の `Visibility` ＋ `crates/chronista-hub-server/src/presence.rs` の `Audience`（`users` / `machines` / `groups`） |
| `Viewer.anonymous` / `Viewer.authenticated` | `presence.rs` の `ViewerContext`（`usr_id: None` が匿名。`verified_machines` は Unison 接続でオーナー検証済みの `node_id` だけ、HTTP では常に空。`groups` は `Storage::orgs_of` の団体 `usr_id` と `Storage::room_groups` の `room_id`） |
| `canView` | `presence.rs::can_view_presence`（前段にモデル外の直交プリフィルタ `user_block` を持ち、通過後の分岐順: public → 匿名拒否 → オーナー → private 拒否 → shared の users / machines / groups） |
| `Liveness` / `effectiveOnline` | `presence.rs::Entry::liveness_at`（`None` が offline、`Liveness::Grace { until }` は `now < until` の間だけ返る） |
| `visibleOnline` | `presence.rs::PresenceHub::list_visible`（毎回 `liveness_at(now)` と `can_view_presence` を両方評価する。キャッシュしない） |
| `canViewTrustingClaims`（反例） | 実装しない形。HTTP `GET /v1/presence` はクエリやヘッダの `node_id` を `verified_machines` に入れない（`app.rs::presence_viewer`） |
| `visibleOnlineCached`（反例） | 実装しない形。`PresenceHub` は可視性をエントリに 1 つだけ持ち、猶予中も現在値で判定する |

## 保証の範囲と信頼境界

- 証明するのは「可視判定の純粋関数」と「猶予を含む判定の合成」の法則まで。ID は `Nat` に抽象化しており、文字列比較・`usr_id` 解決（`ensure_user` / handle 解決）・DB 読み出しは捨象している。
- `verified_machines` が実際にオーナー検証済みであること（Unison 接続での登録手順）や、時刻・セッション数・lease の状態遷移はこのモデルの外で、`formal/quint/presence.qnt` が状態機械として扱う。
- Rust 実装そのものの抽出証明（Aeneas）は行っていない。モデルと実装の一致は上の対応表とユニットテスト（`presence.rs` の `tests`）で担保する。
- 静的プリフライトは主要な抜け道に対する実務防御であり、独立した kernel リプレイ検査ではない。

## Room / Organization 認可核

`RoomAuthzCore.lean`（Related: `mem_1ChqdipcHPGHz7NodRjagE`）も同じ検査で実行する。
Presence 19 本 + Room 9 本の全定理に空公理出力を要求する。共有補題は一時ディレクトリへ
コンパイルし、ソースを毎回検証する。

| 定理 | 主張 |
|---|---|
| `anonymous_never_accesses_room` | 匿名はアクセス不可 |
| `disjoint_machines` | 共通 Machine が無ければ Machine 経由の権限なし |
| `invited_does_not_grant_room_access` | 独立 Room の未承認招待は権限なし |
| `leave_immediately_revokes_independent_room` | 直接所属の削除で独立 Room の権限失効 |
| `org_removal_revokes_org_scoped_room` | 他の経路がない Org Room の所属削除で失効 |
| `verified_machine_grants_enrolled_room_access` | 検証済み Machine の所属はアクセスを与える |
| `foreign_machine_cannot_be_enrolled` | Machine 所有者の代理権なしでは追加不可 |
| `naive_invite_leaks_before_accept` | 招待だけで権限を与える誤実装の反例 |
| `naive_enroll_steals_foreign_machine` | 所有者検査を省く誤実装の反例 |

実装との対応:

| モデル | 実装 |
|---|---|
| `canAccessRoom` / `isActive` | `storage/rooms.rs::Storage::accessible_rooms`。直接 membership / active Org / 検証済み Machine の所属の和。招待表は参照しない |
| `canEnrollMachine` | `storage/rooms.rs::Storage::change_room_machine` の `$enroller` と `$owns`。後者は `Caller::can_act_for` と同じ Org role 規則をトランザクション内で再確認し、legacy sub も受ける |
| 招待・退出・除名の前後 | `Storage::accept_invite` / `remove_member` と `presence.rs::refresh_memberships` |


`orgMember` は対象 Org に束縛済みの lookup。ID・DB トランザクション・通知の配送は
抽象化しており、Rust の抽出証明ではない。

## Mailbox 認可・tombstone

`MailboxCore.lean` は Room のアクセスを投稿・読取へ適用し、削除主体と tombstone を検査する。

- `machine_only_cannot_post_as_human`
- `anonymous_cannot_delete_message`
- `ordinary_delete_requires_sender_or_manager`
- `machine_owner_or_delegate_can_delete`
- `verified_machine_alone_cannot_delete_without_as_machine`
- `as_machine_cannot_delete_human_message`
- `as_machine_cannot_delete_other_machine`
- `as_machine_requires_verification`
- `matching_verified_machine_can_delete`
- `anonymous_cannot_read_or_post`
- `inactive_cannot_read_or_post`
- `pending_invite_cannot_read_or_post`
- `departed_member_cannot_read_or_post`
- `unverified_machine_cannot_post`
- `unenrolled_machine_cannot_post`
- `deletion_requires_current_access`
- `foreign_human_cannot_delete`
- `sender_can_delete`
- `manager_can_delete`
- `tombstone_preserves_seq`
- `tombstone_erases_storage`
- `tombstone_hides_payload`
- `naive_deleted_flag_leaks_payload`

実装との対応:

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `canRead` | `storage/mailbox.rs::Storage::authorize_room` / `list_room_messages` の `mailbox_transaction` と `ACCESS`。Human 直接/Org 所属または接続の検証済み Room Machine |
| `canPostHuman` | `Storage::send_room_message` の `$kind = 'human'` 分岐の `$active`。verified Machines を Human 投稿権限には含めない |
| `canPostMachine` | `Storage::send_room_message` の `machines.contains` と同一 transaction 内 `room_machine` 検査。`unison_server.rs::handle_rooms` は `ConnState::verified()` を渡す |
| `deleteMessage` / `ownedSender` | `Storage::delete_room_message`。`as_machine=None` は Human ID 一致 / Machine owner・Org 代理権 / Room 管理者の和。`as_machine=Some` は検証済み Machine と sender kind/ID の厳密一致 |
| `erase` / `project` | `Storage::delete_room_message` の `body = ''`, `target = NONE` と同ファイル `FIELDS` の削除済み JSON null 変換 |

`inactive_cannot_read_or_post` は direct/org のいずれも active でなく、検証済み Machine と
Room 所属 Machine の共通要素もない任意の入力を拒否する。pending・退出/除名の定理は
その具体例。Machine だけが除外されても Human 自身が所属していれば読取権は残る。
`machine_only_cannot_post_as_human` は Machine 経由だけの読取権を Human 投稿へ転用できないことを示す。
削除の `access` は現在の `canAccessRoom` の結果、`manager` は現在の Room owner または
Org owner/admin の結果、`ownsMachine(w)` はその Machine の永続 owner / active Presence owner と
Human usr_id・legacy sub・現在 active な Org membership の照合結果を入力する。
HTTP では `asMachine=none`、Unison でも省略時は同じ経路である。指定時は管理者でも
他 Machine / Human のメッセージを削除できない。Machine 所有情報の由来・Org 代理権の再検査、
接続の verification gate と DB transaction の同期は Rust 統合テストの対象とする。

保証範囲: ID は Nat、本文は List Char、target は Option (List Char) として抽象化する。
JSON の null と DB の空文字/NONE は `project` と `erase` の別の型で表す。
DB のトランザクション分離・リトライ、JWT 検証、文字数制限、ネットワーク配送は証明対象外。
全 51 定理に 0 axioms と禁止 17 トークンのプリフライトを要求する。Rust の抽出証明ではない。
（下の PublicHubCore を加えた全 77 定理に同じ条件を課す。）

## 公開玄関（PublicHubCore）

`PublicHubCore.lean`（Related: `mem_1Ci1F6wRHYj5EbJ6iQ2Xev`）は MailboxCore の上に、公開 Room の二択可視性・
招待なし参加・1 対 1 窓口・玄関セクションのトグルを足す。全 77 定理（既存 51 + 26）に 0 axioms を要求する。

| 定理 | 主張 |
|---|---|
| `public_room_anonymous_can_read` / `public_room_non_member_can_read` | 公開 standard Room は匿名・非メンバーも読める |
| `private_room_read_is_room_access` | 非公開 Room の読取は従来の `canAccessRoom` と完全に同じ（すりガラス無し） |
| `direct_room_read_is_room_access` | `direct` Room は公開フラグに関係なく従来のアクセスだけ（公開化できない） |
| `unpublish_revokes_anonymous` / `unpublish_revokes_non_member` | 非公開へ切り替えた直後、匿名と（Machine 経由も無い）非メンバーは読めない |
| `anonymous_cannot_post_public_room` / `public_room_non_member_cannot_post` | 公開でも投稿は認証済み active メンバーだけ |
| `join_public_then_can_post` | `JoinPublicRoom` 後の membership で投稿できる |
| `join_requires_public_standard` / `anonymous_cannot_join` | 非公開・`direct` Room と匿名は招待なし参加できない |
| `direct_contact_closed_rejects_new` / `direct_contact_open_allows_other_user` / `direct_contact_rejects_self` / `anonymous_cannot_open_direct_contact` | 窓口トグル OFF は新規開設を拒否、ON なら他人は開ける、自分宛てと匿名は不可 |
| `direct_room_access_is_party` | 個人宛て窓口（2 人 membership・Machine 無し）の読取は当事者判定 `directParty` と一致 |
| `direct_room_third_party_denied` / `direct_room_anonymous_denied` | 当事者以外の第三者・匿名は窓口を読めない |
| `render_exact` / `toggle_off_section_absent` | 玄関の出力に含まれるセクション ⇔ トグル ON（OFF のセクションは出力に無い） |
| `default_render_is_minimal` | 既定トグルの出力は公開 Room の入口だけ（気配・Activity は OFF） |
| `naive_cached_public_leaks_after_unpublish` | 反例: 購読開始時の公開フラグをキャッシュすると非公開化後も匿名へ流れる |
| `naive_public_post_lets_anonymous_post` | 反例: 「読めるなら書ける」では匿名が公開 Room に投稿できる |
| `naive_direct_ignores_toggle` | 反例: 窓口トグルを見ないと扉を閉めた相手にも開く |
| `naive_render_ignores_toggle` | 反例: トグルを見ずに全セクションを出すと OFF の気配が漏れる |
| `naive_join_private_room` | 反例: 公開フラグを見ない参加は非公開 Room に入れてしまう |

実装との対応:

| モデル | 実装 |
|---|---|
| `canReadRoom` | `storage/mailbox.rs` の `ACCESS`（`$public_read AND $room.is_public = true AND kind != 'direct'` を読取系だけで足す）。`authorize_room` / `list_room_messages` / `mailbox_snapshot` / `mailbox_changes` / `room_message` が読取系 |
| `canPostHuman`（公開でも不変） | `Storage::send_room_message` / `delete_room_message` は `$public_read = false` で従来の `$active` / Machine 検査のまま |
| 非公開化の即時失効 | `rooms::ops::update_room` が Room 行を更新して `PresenceHub::bump_memberships`、`mailbox.rs::RoomSubscription::next_event` が再認可して `revoked` |
| `canJoinPublic` / `joinMember` | `Storage::join_public_room`（`is_public = true AND kind = 'standard'` を同じトランザクションで確認し `room_member` を冪等作成） |
| `canOpenDirect` | `Storage::open_direct_contact`（相手の `hub_profile.allow_direct_contact`（既定 true）と自分宛て拒否） |
| `directParty` / `partyMembers` | `kind = 'direct'` Room の membership（個人宛ては 2 人、団体宛ては開いた人 + `org_user`）。`direct` Room への招待・Machine 追加は拒否 |
| `render` / `sectionOn` | `front_door.rs::front_door_json`（OFF のセクションはキー自体を出さない） |

保証範囲: ID は Nat に抽象化し、トグル値の永続化・handle 解決・DB トランザクションは捨象する。
購読の即時失効の時間的性質は `formal/quint/publichub.qnt` が扱う。Rust の抽出証明ではない。

## Field 台帳・LIVE・Join 認可核（FieldAuthzCore）

`FieldAuthzCore.lean`（Related: `mem_1CiPkzLnMFjtEA9YExBquk`、`mem_1CiPkzY3WARbhovkJQ3bUe`）は `@handle~slug` Field の台帳管理（案 B: 明示作成のみ）・LIVE セッション点灯・閲覧/入場認可・`join_token` ロール導出をモデル化する。全 16 定理（性質 13 + 反例 3、全体合計 93 定理）に 0 axioms を要求する。

| 定理 | 主張 |
|---|---|
| `owner_can_manage_personal` | 個人 Field は本人が管理（作成・更新・削除）できる |
| `org_admin_can_manage_org_field` / `org_member_cannot_manage_org_field` | 団体 Field の台帳管理は `owner` / `admin` のみ可能で、一般 `member` や非メンバーは不可 |
| `anonymous_cannot_manage_field` / `anonymous_cannot_host_field` | 未ログインは台帳管理も LIVE セッション点灯もできない |
| `designated_performer_alone_cannot_host` | 指名演者であっても外部ユーザーは `OpenSession`（会場ホスト・エンドポイント登録）できない |
| `host_token_requires_matching_scope` | ヘッドレス Host Token は対応スコープを持つときのみホストできる |
| `private_blocks_all_outsiders` | `private` では匿名・非オーナー（指名演者や関連 Room メンバーに残っていても）をすべて遮断する |
| `anonymous_access_implies_public` | 未ログインが閲覧・入場できるのは `public` のときだけ |
| `anonymous_join_always_audience` | 未ログイン Guest のロールは常に `audience` であり `performer` は発行されない |
| `shared_room_member_gets_audience_unless_performer` | `shared` に紐づく `#room` のメンバーは入場でき、指名演者でなければ `audience` になる |
| `designated_performer_gets_performer_when_accessible` | 指名演者はアクセス可能な LIVE 会場で `performer` ロールを得る |
| `admit_join_requires_live_and_access` | `admitJoin` がトークン発行を認めるなら、必ず現在 LIVE（`connected` または期限内 `grace`）かつ `canAccessField = true` |
| `naive_private_performer_bypass_leaks` | 反例: `private` より先に `performer_users` を許可すると `private` 降格後も外部演者が入れる |
| `naive_performer_host_hijacks_session` | 反例: 指名演者に `OpenSession` を許すと外部ゲストが会場 `endpoints` を上書きできる |
| `naive_offline_join_issues_without_live` | 反例: LIVE 判定を省くと休止中の会場に対して `join_token` を発行してしまう |

実装との対応:

| モデル | `crates/chronista-hub-server/src/` の実装 |
|---|---|
| `canManageField` | `fields.rs::can_manage_field` / `storage/fields.rs`（個人は本人、団体 `@org~slug` は `owner` / `admin`） |
| `canHostField` | `fields.rs::can_host_field`（個人本人、団体 active member、または `host_field` スコープ一致の Product Token） |
| `canAccessField` | `fields.rs::can_access_field`（`public` → 全員、`private` → オーナー側のみ、`shared` → オーナー側 ∨ `performer_users` ∨ 関連 `room_id` active member ∨ `audience`） |
| `deriveJoinRole` / `admitJoin` | `fields.rs::derive_join_role` / `fields.rs::admit_join`（LIVE `connected`/`grace` かつ `canAccessField` のときのみ `endpoints` + EdDSA `join_token` を発行） |

保証範囲: ID とスコープは `Nat` に抽象化し、Ed25519 署名演算・JWT エンコード・DB トランザクションは捨象する。LIVE 猶予・案 B 台帳必須・状態変化後の `Join` 再認可は `formal/quint/fields.qnt` と Rust 統合テスト（`crates/chronista-hub-server/tests/fields.rs`）が扱う。
