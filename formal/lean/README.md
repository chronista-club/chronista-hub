# formal/lean — Presence / Room 認可核の構造モデル

`PresenceCore.lean` は Presence カードの可視判定（`canView`）と、猶予（grace）を含む可視オンライン判定（`visibleOnline`）を Lean 4 で書き、構造法則と反例を構成的に証明する。Related: `mem_1ChqHRE7ozQNHJTrHMJsk3`。

## 実行コマンドと合格条件

```sh
bun formal/lean/check.ts
```

- ツールチェーンは `lean-toolchain`（`leanprover/lean4:v4.36.0`）で固定。`check.ts` は `formal/lean/` を cwd にして `lean -DwarningAsError=true PresenceCore.lean` を走らせる（elan の toolchain 解決が cwd 基準のため）。
- 合格条件:
  1. コメント除去後のソースに禁止トークン（`sorry` / `admit` / `axiom` / `native_decide` / `@[implemented_by` / `@[extern` / `@[csimp` / `run_cmd` / `by_elab` / `elab` / `macro` / `initialize` / `builtin_initialize` / `unsafe` / `Classical` / `propext` / `Quot.sound`）が無い。
  2. 宣言された `theorem` と `check.ts` の `EXPECTED_THEOREMS`（Presence 19 本、Room 9 本、Mailbox 23 本）が完全一致し、各定理の直後に `#print axioms` がある。
  3. `lean` が exit 0 で、出力が各 namespace の合計 51 行の `'<namespace>.<name>' does not depend on any axioms` だけである（空公理の完全ホワイトリスト。警告・他の出力は FAIL）。

## 定理一覧

| 定理 | 主張 |
|---|---|
| `natEq_refl` / `natEq_sound` / `natEq_false_of_ne` | 構成的な Nat 等価判定 `natEq` の反射性・健全性・`≠` との対応 |
| `or_true_left` / `or_true_right` / `or_true_cases` / `or_false_intro` / `and_false_left` | Bool 演算の補助（標準補題の `propext` 依存を避けるため自前で証明） |
| `natMem_iff_mem` / `anyMem_iff` | `natMem x ys = true ↔ x ∈ ys`、`anyMem xs ys = true ↔ ∃ x, x ∈ xs ∧ x ∈ ys`（所属判定が `List.Mem` と一致） |
| `owner_always_can_view` | 認証済みオーナー本人は任意の `Visibility` で見える |
| `private_hides_from_non_owner` | `privateVis` は匿名にも `u ≠ owner` にも見えない |
| `anonymous_sees_only_public` | 匿名に見えるなら `vis = publicVis` |
| `shared_exact_audience` | `u ≠ owner` に対し、`sharedVis us ws gs` が見える ⇔ `u ∈ us ∨ (ws ∩ verifiedWorlds ≠ ∅) ∨ (gs ∩ memberGroups ≠ ∅)`（健全かつ完全） |
| `visible_online_requires_current_authz` | `visibleOnline = true` なら現在の `vis` で `canView = true`（猶予中でも読み取り時の認可が要る） |
| `grace_expires` | `t ≤ now` なら `grace t` は `effectiveOnline = false` |
| `downgrade_to_private_revokes_during_grace` | 猶予中（`now < t`、`effectiveOnline = true`、`publicVis` なら匿名にも見えていた）でも、`privateVis` へ降格した瞬間に匿名・非オーナーへの `visibleOnline` は `false` |
| `naive_claimed_worlds_leak_shared` | 反例: 自己申告 `claimedWorlds` を信じる誤実装では、`verifiedWorlds = []` の非オーナーに `sharedVis [] [w] []` が見える（正しい `canView` では見えない） |
| `naive_cached_visibility_leaks_after_downgrade` | 反例: 切断時点の `publicVis` を猶予中キャッシュする誤実装では、`privateVis` 降格後も非オーナーに見える（正しい `visibleOnline` では見えない） |

## 実装との対応表

| モデル | 実装 |
|---|---|
| `Visibility` | `crates/chronista-hub-server/src/model.rs` の `Visibility` ＋ `crates/chronista-hub-server/src/presence.rs` の `Audience`（`users` / `worlds` / `groups`） |
| `Viewer.anonymous` / `Viewer.authenticated` | `presence.rs` の `ViewerContext`（`usr_id: None` が匿名。`verified_worlds` は Unison 接続でオーナー検証済みの `node_id` だけ、HTTP では常に空。`groups` は `Storage::orgs_of` の団体 `usr_id` と `Storage::room_groups` の `room_id`） |
| `canView` | `presence.rs::can_view_presence`（分岐順: public → 匿名拒否 → オーナー → private 拒否 → shared の users / worlds / groups） |
| `Liveness` / `effectiveOnline` | `presence.rs::Entry::liveness_at`（`None` が offline、`Liveness::Grace { until }` は `now < until` の間だけ返る） |
| `visibleOnline` | `presence.rs::PresenceHub::list_visible`（毎回 `liveness_at(now)` と `can_view_presence` を両方評価する。キャッシュしない） |
| `canViewTrustingClaims`（反例） | 実装しない形。HTTP `GET /v1/presence` はクエリやヘッダの `node_id` を `verified_worlds` に入れない（`app.rs::presence_viewer`） |
| `visibleOnlineCached`（反例） | 実装しない形。`PresenceHub` は可視性をエントリに 1 つだけ持ち、猶予中も現在値で判定する |

## 保証の範囲と信頼境界

- 証明するのは「可視判定の純粋関数」と「猶予を含む判定の合成」の法則まで。ID は `Nat` に抽象化しており、文字列比較・`usr_id` 解決（`ensure_user` / handle 解決）・DB 読み出しは捨象している。
- `verified_worlds` が実際にオーナー検証済みであること（Unison 接続での登録手順）や、時刻・セッション数・lease の状態遷移はこのモデルの外で、`formal/quint/presence.qnt` が状態機械として扱う。
- Rust 実装そのものの抽出証明（Aeneas）は行っていない。モデルと実装の一致は上の対応表とユニットテスト（`presence.rs` の `tests`）で担保する。
- 静的プリフライトは主要な抜け道に対する実務防御であり、独立した kernel リプレイ検査ではない。

## Room / Organization 認可核

`RoomAuthzCore.lean`（Related: `mem_1ChqdipcHPGHz7NodRjagE`）も同じ検査で実行する。
Presence 19 本 + Room 9 本の全定理に空公理出力を要求する。共有補題は一時ディレクトリへ
コンパイルし、ソースを毎回検証する。

| 定理 | 主張 |
|---|---|
| `anonymous_never_accesses_room` | 匿名はアクセス不可 |
| `disjoint_worlds` | 共通 World が無ければ World 経由の権限なし |
| `invited_does_not_grant_room_access` | 独立 Room の未承認招待は権限なし |
| `leave_immediately_revokes_independent_room` | 直接所属の削除で独立 Room の権限失効 |
| `org_removal_revokes_org_scoped_room` | 他の経路がない Org Room の所属削除で失効 |
| `verified_world_grants_enrolled_room_access` | 検証済み World の所属はアクセスを与える |
| `foreign_world_cannot_be_enrolled` | World 所有者の代理権なしでは追加不可 |
| `naive_invite_leaks_before_accept` | 招待だけで権限を与える誤実装の反例 |
| `naive_enroll_steals_foreign_world` | 所有者検査を省く誤実装の反例 |

実装との対応:

| モデル | 実装 |
|---|---|
| `canAccessRoom` / `isActive` | `storage/rooms.rs::Storage::accessible_rooms`。直接 membership / active Org / 検証済み World の所属の和。招待表は参照しない |
| `canEnrollWorld` | `storage/rooms.rs::Storage::change_room_world` の `$enroller` と `$owns`。後者は `Caller::can_act_for` と同じ Org role 規則をトランザクション内で再確認し、legacy sub も受ける |
| 招待・退出・除名の前後 | `Storage::accept_invite` / `remove_member` と `presence.rs::refresh_memberships` |


`orgMember` は対象 Org に束縛済みの lookup。ID・DB トランザクション・通知の配送は
抽象化しており、Rust の抽出証明ではない。

## Mailbox 認可・tombstone

`MailboxCore.lean` は Room のアクセスを投稿・読取へ適用し、削除主体と tombstone を検査する。

- `world_only_cannot_post_as_human`
- `anonymous_cannot_delete_message`
- `ordinary_delete_requires_sender_or_manager`
- `world_owner_or_delegate_can_delete`
- `verified_world_alone_cannot_delete_without_as_world`
- `as_world_cannot_delete_human_message`
- `as_world_cannot_delete_other_world`
- `as_world_requires_verification`
- `matching_verified_world_can_delete`
- `anonymous_cannot_read_or_post`
- `inactive_cannot_read_or_post`
- `pending_invite_cannot_read_or_post`
- `departed_member_cannot_read_or_post`
- `unverified_world_cannot_post`
- `unenrolled_world_cannot_post`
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
| `canRead` | `storage/mailbox.rs::Storage::authorize_room` / `list_room_messages` の `mailbox_transaction` と `ACCESS`。Human 直接/Org 所属または接続の検証済み Room World |
| `canPostHuman` | `Storage::send_room_message` の `$kind = 'human'` 分岐の `$active`。verified Worlds を Human 投稿権限には含めない |
| `canPostWorld` | `Storage::send_room_message` の `worlds.contains` と同一 transaction 内 `room_world` 検査。`unison_server.rs::handle_rooms` は `ConnState::verified()` を渡す |
| `deleteMessage` / `ownedSender` | `Storage::delete_room_message`。`as_world=None` は Human ID 一致 / World owner・Org 代理権 / Room 管理者の和。`as_world=Some` は検証済み World と sender kind/ID の厳密一致 |
| `erase` / `project` | `Storage::delete_room_message` の `body = ''`, `target = NONE` と同ファイル `FIELDS` の削除済み JSON null 変換 |

`inactive_cannot_read_or_post` は direct/org のいずれも active でなく、検証済み World と
Room 所属 World の共通要素もない任意の入力を拒否する。pending・退出/除名の定理は
その具体例。World だけが除外されても Human 自身が所属していれば読取権は残る。
`world_only_cannot_post_as_human` は World 経由だけの読取権を Human 投稿へ転用できないことを示す。
削除の `access` は現在の `canAccessRoom` の結果、`manager` は現在の Room owner または
Org owner/admin の結果、`ownsWorld(w)` はその World の永続 owner / active Presence owner と
Human usr_id・legacy sub・現在 active な Org membership の照合結果を入力する。
HTTP では `asWorld=none`、Unison でも省略時は同じ経路である。指定時は管理者でも
他 World / Human のメッセージを削除できない。World 所有情報の由来・Org 代理権の再検査、
接続の verification gate と DB transaction の同期は Rust 統合テストの対象とする。

保証範囲: ID は Nat、本文は List Char、target は Option (List Char) として抽象化する。
JSON の null と DB の空文字/NONE は `project` と `erase` の別の型で表す。
DB のトランザクション分離・リトライ、JWT 検証、文字数制限、ネットワーク配送は証明対象外。
全 51 定理に 0 axioms と禁止 17 トークンのプリフライトを要求する。Rust の抽出証明ではない。
