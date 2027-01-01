# 03. Unison ロビー

> **Status**: Active
> **Related**: [spec 01](./01-presence-and-audience.md)、[spec 02](./02-rooms-and-mailbox.md)
> **How**: [design 04](../design/04-unison-lobby-core.md) / [design 05](../design/05-lobby-desktop.md) / [design 06](../design/06-lobby-apple.md)、使い方は [guide 03](../guide/03-lobby-core.md) / [guide 04](../guide/04-lobby-desktop.md) / [guide 05](../guide/05-lobby-apple.md)

## Abstract

ロビーアプリ（デスクトップおよび iOS / visionOS）の Hub 通信を Unison（QUIC）1 本にまとめる。
HTTP を使うのは Creo ID の OAuth2 + PKCE によるトークン取得と更新だけ。
Unison protocol `0.10.0` に `account` チャネルを足し、`rooms` チャネルの管理 RPC を HTTP
`/v1/orgs/*`・`/v1/rooms/*` と同じ契約にする。その上に全 OS 共通の状態エンジン
`crates/chronista-hub-lobby-core` を置く。

## Motivation

- 常時接続のアプリが HTTP / SSE / Unison を併用すると、再接続・認証・順序の扱いが経路ごとに分かれる。
- 新規利用者がブラウザへ行かずに初回 `@handle` を取り、Organization 作成まで進めるようにする。
- スリープ復帰や回線切替のあとも、自分の扉（在席）と未読がずれないようにする。

## Scope

- 対象: Unison `account` チャネル（本人プロフィール・呼び名・初回 handle）、`rooms` の Organization 7 RPC・
  Room 管理 7 RPC、Rust SDK の型付き API、`chronista-hub-lobby-core`（PKCE 認証・既読カーソル・`LobbyEngine`）、
  デスクトップ GUI 本体（`apps/lobby-desktop` — SolidJS 2 + Creo UI 埋め込みバンドル `<LobbySurface />` と macOS / Windows ネイティブシェル `chronista-hub`（旧名 `chronista-lobby`））、
  および Apple ネイティブアプリ本体（`crates/chronista-hub-lobby-ffi` + `apps/lobby-apple` — iOS / visionOS SwiftUI + `CreoUI` アプリ `Chronista Hub`）。
- 対象外: Remote MCP `/mcp`、
  handle の改名（30 日クールダウン・100 日取り置きは Web `/settings` に委ねる）。DB migration は追加しない。

## Requirements

### Unison protocol 0.10.0

- `account` / `rooms` の全 RPC は認証済み user principal を要求する。未認証・App principal には `{ error }` を返す。
  （0.11.0 で公開 Room の読取 `ResolveRoom` / `ListMessages` / `SubscribeRoom` だけ未ログインにも開いた — [spec 04](./04-public-front-door.md)）
- `account.GetMe` は HTTP `GET /v1/me` と同じ `MeProfile`
  （`usrId` / `handle` / `displayName` / `canonicalPath` / `creoSub` / `handleChangedAt` / `reservedHandle`）を返す。
- `account.UpdateDisplayName` は `display_name`（string か null）を必須とし、trim 後の空文字を「呼び名なし」、
  80 Unicode scalar values 超を拒否する。HTTP `PATCH /v1/me` と同じ検証を通る。
- `account.ClaimInitialHandle` は handle を持たない本人だけが成功する。同じ handle の再送は変更なしで成功
  （再送に冪等）。別の handle は改名せず `handle already set; use /settings to rename` を返す。
- `account.DeleteAccount`（protocol `0.20.0`、HTTP `DELETE /v1/me` と共通、STORE-1）は Hub 側の `user` 行と紐づく個人データを削除・匿名化する（共通の Creo ID 本体は維持）。あなたが `owner` の Organization は、他メンバーがいれば最古の `admin`（いなければ最古の `member`）へ `owner` を自動継承し、他にメンバーがいなければ配下データごと自動削除する。`direct` Room は相手側の表示名・`direct_key` を匿名化し、performer として LIVE 中の Field セッションも除去する。削除前の接続からの再作成を防ぎ（`account deleted` フェンス）、読取・Leave 系は `get_user_by_sub` で幽霊行を作らない。再送は冪等（`alreadyDeleted: true`）。
- UGC モデレーション（protocol `0.21.0`、`STORE-2` / Guideline 1.2、migration `023_ugc_moderation.surql`）:
  - 利用規約同意: `account.AcceptTerms` / HTTP `POST /v1/me/terms`（`MeProfile` に `termsAcceptedAt`・`termsVersion`・`requiredTermsVersion`）。人間向けクライアント（Apple / Desktop / Web）は未同意時に同意確認を行い、既存 CLI / Machine Agent 互換のためサーバー `SendMessage` 自体は規約未同意で拒否しない。
  - 双方向ユーザーブロック: `account.BlockUser` / `UnblockUser` / `ListBlockedUsers`（HTTP `GET`/`POST /v1/me/blocks`、`DELETE /v1/me/blocks/{user}`）。双方の `hub_follow` と保留中招待を原子的に削除し、メッセージ（本人・個人所有 Machine 含む）・Presence（`removed` 通知含む）を非表示化し、`OpenDirectContact`・個人 `direct` Room 送信・`Follow`・Org/Room 招待を双方向で拒否する。ブロック相手の発言は `SubscribeRoom` を `revoked` せずにスキップする。
  - 通報・運営対応: `account.ReportContent` / HTTP `POST /v1/reports`（DB 確認済みの `message_snapshot`、自己通報拒否、重複 open 通報の冪等返却、1 時間 20 件上限）。受理時に本文抜きの構造化警告ログと任意 Webhook（`HUB_MODERATION_WEBHOOK_URL`）を発火し、`HUB_ADMIN_KEY` 保護の `GET /v1/admin/reports`・`PATCH /v1/admin/reports/{report_id}`（`deleteMessage: true` で tombstone 削除＆購読通知）で 24 時間以内に処理する。
  - 軽量コンテンツフィルタ: `HUB_CONTENT_FILTER_WORDS`・最小限の重大禁止語・制御/BiDi 偽装文字・Zalgo 結合文字過多・10 秒あたり連投上限（`HUB_MESSAGE_BURST_LIMIT`、既定 20）。
- `rooms` の既存 5 RPC（`ListRooms` / `SendMessage` / `ListMessages` / `DeleteMessage` / `SubscribeRoom`）は互換を保つ。
- 追加 RPC は HTTP と同じ認可・入力検証・トランザクションを共有し、membership を変える操作
  （Org 作成・招待承認・退出/除名・Room 作成・Machine 追加/除外）は membership 世代を進めて購読を再評価させる。
  - Organization: `CreateOrg` / `ListOrgs` / `GetOrg` / `InviteOrgMember` / `AcceptOrgInvite` /
    `CancelOrgInvite` / `RemoveOrgMember`。`GetOrg` は所属者だけ、招待一覧は owner / admin だけに返し member には空。
  - Room: `CreateRoom` / `GetRoom` / `InviteRoomMember` / `AcceptRoomInvite` / `CancelRoomInvite` /
    `RemoveRoomMember` / `AddMachine` / `RemoveMachine`。`GetRoom` は直接/Org の active member だけに許す（Machine 在籍単体では不可）。
- 未知のフィールド・未知のメソッドは拒否する。

### lobby-core

- **認証**: Creo ID（既定 issuer `https://id.creo-memories.in/`、audience `https://hub.chronista.club`、
  scope `openid profile email offline_access`）に対し S256 の PKCE を使う。callback は redirect_uri と
  scheme・host・port・path が一致し、`state` が一致したときだけ受け付ける。デスクトップは `127.0.0.1` の単発
  loopback を既定とし、Apple（iOS / visionOS、`ASWebAuthenticationSession` 併用）は custom scheme URL（`tech.anycreative.hub://callback`）を既定として、開発・テスト時は `CHRONISTA_HUB_REDIRECT_URI=loopback`（または `none`）で loopback へ退避できる。期限の手前（既定 60 秒）で refresh し、IdP が拒否したら（一時的な HTTP 408 / 429 を除く 4xx）保存トークンを消してログインからやり直す。ファイル保存は Unix で 0600、一時ファイル + rename で置き換える。
- **既読カーソル**: `(usr_id, room_id)` ごとの `last_read_seq` は後退しない。Room の権限を失ったら消す。
- **接続**: 切断を検知したら jitter 付き指数バックオフで再接続する。状態は
  `Disconnected` / `Connecting` / `Connected` / `Reconnecting { attempt }`。一時停止（`suspend`）と即時再開
  （`resume`）、停止（`shutdown`）を持つ。
- **自己気配（扉）**: 利用者が望む状態（公開範囲 `private` / `shared` / `public` とサマリ）を端末の `PresencePrefStore`（`presence-prefs.json`）に永続化し、接続中は即 Upsert、再起動・再接続のたびに再送する。未選択の初回起動時は、参加中の全 Organization / Channel（上限 32 件）への `shared`（未参加なら `private`）を既定とする。明示的に閉じた（`clear_my_presence` / `オフ`）あとは永続的に非点灯を保ち、ログアウト時の `Leave`（`leave_my_presence_for_logout`）は保存済み設定を上書きしない。あわせて `frontdoor.GetFrontDoor` の `showPresence` を参照し、各 UI のステータス編集面（プロフィール Popover / シート）内で現在の公開範囲・表示内容・`/@handle` 掲載有無をプレビューする。
- **気配ロスターと Machine 詳細**: Presence 購読の snapshot / upserted / removed を `humans` / `machines` / `fields` の 3 セクションに分け、
  更新で並びが揺れない順で保持する。再接続時は新しい snapshot で入れ替え、古いカードを残さない。あわせて `nodes.Discover` の台帳メタデータ（`handle`・QUIC Relay 直結 `connected`・`endpoints`・`registered_at`）と standard Room ごとの在籍 Machine 一覧（`room_machines`）を `LobbySnapshot` に保持し、`Machines` の行を選択した際に詳細ビュー（個別宛て `agent@<handle>` / 全体宛て `agent@machine` コピー、稼働中 Lanes、Endpoints、参加中 Channel への `→ @<handle>` 付きジャンプおよび未参加 Channel への追加）を表示できるようにする。
- **Room 郵便受け**: アクティブ Room は保存済みカーソルを `after_seq` にして購読を開き、snapshot と後続の
  catch-up / `message` / `message_deleted` を seq 昇順・重複なしで統合する。削除は同じ seq の tombstone で置き換える。
  再接続時も同じカーソルで開き直し、切断中の投稿を欠落・重複なく回収する。
- **失効**: `revoked`（購読中または再接続時の再購読で権限を失ったと分かったとき）を受けたら、同じ段で購読を閉じ、
  メッセージキャッシュと当該 Room のカーソルを消し、Room 一覧を再同期して `RoomRevoked` を通知する。
- **UI 境界**: 公開データ型は `Clone + Debug + PartialEq + Eq + Serialize + Deserialize` の値型。最新状態は
  `watch::Receiver<LobbySnapshot>`、通知は `broadcast::Receiver<LobbyEvent>` で渡す。

## Verification

- Quint `formal/quint/lobby.qnt`: 扉の復元と Leave 後の非点灯、既読カーソルの単調性と再接続後の厳密な回収、
  revoked での即時パージを、規則を 1 つずつ外した比較モードの反例とともに検査する（`formal/quint/README.md`）。
- Rust: `crates/chronista-hub-server/tests/unison_lobby.rs`（0.10.0 の RPC 契約）、
  `crates/chronista-hub-sdk/tests/unison_only_sdk.rs`（HTTP を使わない一連の流れ）、
  `crates/chronista-hub-lobby-core/tests/lobby_engine.rs`（2 つの `LobbyEngine` による E2E）、
  `crates/chronista-hub-lobby-core/tests/auth_flow.rs`（loopback callback・code 交換・refresh）、
  `apps/lobby-desktop/native/tests/bridge_e2e.rs`（`LobbyBridgeHost` による PKCE ログイン → Unison ロビー操作 → ログアウト E2E）、
  `crates/chronista-hub-lobby-ffi/tests/ffi_e2e.rs`（`AppleHubController` による loopback / custom scheme PKCE ログイン → Unison ロビー操作 → ログアウト E2E）。
- UI: `apps/lobby-desktop/ui/scripts/test-dom.mjs`（`happy-dom` での `<LobbySurface />` 操作・既読進行・tombstone・`RoomRevoked` 検証）、
  `apps/lobby-apple/ChronistaHubTests`（iOS Simulator 上での `HubStore`・`CreoUI` 6 スタイル × 外観モード 3 択（18 値）・UniFFI 結合検証）および `scripts/build-apple-app.sh`（iOS / visionOS Simulator・実機向けビルドと `Info.plist` 検証）。
