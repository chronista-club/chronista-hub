# 04. Unison lobby core

> **Status**: Active
> **Related**: [spec 03](../spec/03-unison-lobby.md)、design 01 / 02 / 03、`mem_1ChrGL9eBVKgCicPsq64Lx`
> **対象**: `crates/chronista-hub-server/src/{account.rs,rooms.rs,unison_server.rs,hub_protocol.kdl}`、
> `crates/chronista-hub-sdk/src/{account.rs,rooms.rs}`、`crates/chronista-hub-lobby-core`

## Server: 共有ロジック

`account.rs` が本人プロフィールの検証（`normalize_display_name`、`me_json`、`claim_initial_handle`）を持ち、
HTTP の `patch_me` / `claim_handle`（初回分岐）と Unison `account` チャネルの両方がこれを呼ぶ。
HTTP の改名分岐（`rename_handle`）は Unison には出さない。

`rooms::ops` が Organization / Room 管理の唯一の実装。`resolve_room_account` による相手解決、
storage のトランザクション（認可は SurrealQL 側）、membership を変える操作の直後の `PresenceHub::bump_memberships`
をここにまとめ、HTTP ハンドラは状態コードへの写像だけ、Unison は `{ error }` への写像だけを行う。
`room_detail` は Caller の直接/Org membership を先に見て、空でない検証済み Machine 集合があるときだけ
`room_groups(usr, machines)` を引く。HTTP からは空集合を渡すため挙動は変わらない。

`serve_rooms` は従来どおり 1 要求ごとに Caller を解決し直し、`verification_gate.read()` の中で `handle_rooms` を呼ぶ。
nodes / presence チャネルの Machine 検証変更（write 側）と DB トランザクションが直列化される。
`RoomsRequest` は全メソッドの引数を 1 つの `deny_unknown_fields` 構造体で受ける。
`serve_account` は接続の principal から sub を取り、`ensure_user` してから `handle_account` へ渡す。

## SDK

`UnisonAccountSession`（`get_me` / `update_display_name` / `claim_initial_handle`）を追加し、
`UnisonRoomsSession` に `HttpRoomsClient` と同名・同引数・同戻り値の 14 メソッドを足す。
戻り値の `{ inviteeUser }` などの確認応答は `HttpRoomsClient` と同じく `()` に畳む。

## LobbyEngine

```mermaid
flowchart LR
    UI["UI (WebView IPC / SwiftUI)"] -- "commands" --> Actor
    UI -- "admin RPC" --> Link
    Actor -- "watch LobbySnapshot" --> UI
    Actor -- "broadcast LobbyEvent" --> UI
    Actor -- "owns" --> Link["Link: ProtocolClient + account / rooms / presence sessions"]
    Actor -- "owns" --> Subs["presence subscription + active room subscription"]
    Actor -- "get / advance / remove_room" --> Cursor["CursorStore"]
    Actor -- "access_token" --> Tokens["AccessTokenSource (Authenticator)"]
```

- actor タスク 1 つが `Phase`（`Online` / `Waiting { at, attempt }` / `Suspended`）、接続、購読、
  `DesiredPresence`、アクティブ Room の `RoomBuffer` を持つ。状態を変えるたびに `LobbySnapshot` を `send_replace` する。
- 管理系 RPC（Org / Room / Machine / handle / 呼び名）は actor を塞がないよう、公開中の `Arc<Link>` を
  呼び出し側タスクで直接使い、終わったら `Refresh` コマンドで一覧を取り直してから戻る。
- 購読は `UnisonPresenceSubscription` と `UnisonRoomSubscription` がそれぞれ専用 stream を持つ（SDK の既存方針）。
  actor は `select!` でコマンド・2 つの購読・`ClientConnectionEvent` を待つ。どの受信も mpsc 経由で取り消し安全。

### `run_connection`

1. `AccessTokenSource::access_token`（`Authenticator` は期限前に refresh して保存）。
2. `QuicClient::builder().trust_anchors(..)` で新しい `ProtocolClient` を作り、`connect_with_credential`。
   接続イベントは connect 前に購読する。
3. `account` / `rooms` / `presence` の 3 セッションを開く。
4. `GetMe`、`ListOrgs`、`ListRooms`。
5. Presence を kind 指定なしで購読し、snapshot で `Roster` を入れ替える。
6. `restore_presence`: `DesiredPresence` があれば Upsert、無く `pending_leave` なら Leave。Hub の拒否は通知のみ。
7. 選択中の Room があれば `subscribe_room` で開き直す。権限喪失なら `purge_room`。
8. `Link` を公開し `Connected`。初回は `LobbyEvent::Connected`、以後は `Reconnected`。

全体を `connect_timeout` で打ち切り、`shutdown()` 時は即座に待機を中断する。失敗したら途中の接続を閉じ、`attempt + 1` の遅延で `Waiting` に戻す。
`AuthError` と Hub の認証拒否は `AuthenticationFailed { message, login_required }` として通知し（`AuthError::LoginRequired` のときのみ `login_required: true`、JSON では `false` を省略して後方互換）、同じバックオフで再試行する。

### 切断検知

`ClientConnectionEvent::Disconnected`、Presence 購読の終了・transport エラー、Room 購読の transport エラー、
管理 RPC 後の再同期での transport エラーを接続喪失とみなす。`link_lost` は Link を外して `disconnect` し、
購読を捨て（バッファは `subscribed = false` で保持）、`Reconnecting { attempt: 1 }` で待つ。
遅延は `min(max, initial × 2^(attempt-1))` に `1 ± jitter` を掛け、`max` で頭打ちにする。

### 扉

`set_my_presence` は `Visibility::Shared` に audience を要求し、それ以外では audience を落とす。
接続中は即 Upsert し、Hub が拒否したら元の `DesiredPresence` に戻してエラーを返す。transport エラーは
接続喪失として扱い、望む状態は保ったまま再接続時に反映する。`clear_my_presence` は明示オフ（JSON `null`）を `PresencePrefStore`（`presence-prefs.json`）に保存し、接続中なら Leave、未接続なら `pending_leave` を立てる。`leave_my_presence_for_logout` は保存済み設定を上書きせずにライブカードだけを Leave する。
`auto_default_presence` が有効なクライアント（Desktop / Apple）では、`PresencePrefStore` が未選択の初回起動時に参加中の全 Organization → standard Channel → direct Channel（上限 32 件）への `Visibility::Shared`（未参加なら `Visibility::Private`）を立てる。`front_door` チャネルを任意で開き、`sync_lists` 時に `show_presence` を `LobbySnapshot.front_door_show_presence` へ反映する。同様に `nodes` チャネル（`UnisonNodesSession`）を任意で開いて `nodes.Discover` を `LobbySnapshot.discovered_nodes` へ同期し（Machine presence の着脱時にも即時更新）、参加中 standard Room（最大 32 件）の `machines` を並列取得して `LobbySnapshot.room_machines` に載せる。

### Room

`subscribe_room` は `CursorStore::get` の値を cursor とする。バッファが空で cursor > 0 なら、
`ListMessages(after_seq = cursor - history_page, limit = history_page)` で既読の直前を表示用に読み、
`SubscribeRoom(after_seq = cursor)` を開く。cursor が 0 なら `after_seq = 0` で全履歴を流す。
`RoomBuffer` は seq をキーにした `BTreeMap` で、同じ seq は新しい内容（tombstone）で上書きする。
`last_seq` は snapshot の `lastSeq` と受信 seq の最大値。`mark_active_room_read(seq)` は実際にバッファへ届いた最大 seq（未受信時は現在の `read_seq`）で頭打ちにして
`CursorStore::advance` を呼び、200 件分割 catch-up の途中で未着 seq を既読に飛ばさない。

権限喪失の判定は、`revoked` Event のほか、購読・履歴取得が `forbidden` / `not found` /
`room subscription revoked before snapshot` で拒否された場合。`purge_room` は選択と購読とバッファを捨て、
`CursorStore::remove_room` を呼び、ローカルの Room 一覧から外してから publish し、接続中なら一覧を再同期して
`RoomRevoked` を送る。非選択中に一覧から消えた Room のカーソルも一覧再同期時に消す。revoked 以外で Room 購読が閉じた場合は接続喪失としてバックオフ再接続に乗せる。

### 認証

`PkceFlow` は verifier 64 文字・state 32 文字を unreserved 文字から作る。endpoint は Web `/settings` と同じく
issuer 相対の `authorize` / `oauth/token`。`authorize_url_with_prompt(prompt)` は明示ログアウト後のアカウント切替（`prompt=login`）で使い、空文字・`None` のときは `prompt` を付けない。`parse_callback` は純粋関数で、`error` を先に見てから `state`・`code` を確かめる。
`LoopbackCallback` は `127.0.0.1` に bind し、`/callback` 以外には 404 を返して待ち続ける。`/callback` の応答は外部通信・JavaScript なしの自己完結静的 HTML（ブランドマーク SVG・ダーク／ライト自動追従、非空 `error` クエリ時のみ未完了画面へ切替、クエリ文字列はエコーしない）に、`Cache-Control: no-store`・`Referrer-Policy: no-referrer`・`X-Content-Type-Options: nosniff`・厳格 CSP を付けて返す。要求ヘッダは 8 KiB、
1 接続 5 秒で打ち切る。`wait` を drop すると listener も閉じる。`Authenticator` は refresh を独立タスク（single-flight・`DEFAULT_HTTP_TIMEOUT` 30 秒付き）で実行し、呼び出し側の `connect_timeout` や `LobbyEngine::shutdown()` による中断で新 rotating refresh token の保存を打ち切らない（`wait_for_in_flight_refresh()` で保存・削除の完了を待機可能）。`logout()` および `complete_login()` は世代カウンタを進めて `in_flight` を切り離すため、素の `FileTokenStore` 構成でもログアウト後に旧 refresh タスクが `tokens.json` を再生成することはない。
IdP の 4xx 応答（一時的な HTTP 408 / 429 を除く）では保存トークンを消して `LoginRequired` を返し、408 / 429 では保存トークンを保持したままエラーを返す。`RevocableTokenStore`（Desktop / Apple 共通）は `Mutex<bool>` で失効確認と `load` / `save` / `clear` 全体を直列化する。終了時の待機は有界（Desktop は `REFRESH_SHUTDOWN_TIMEOUT` = 5 秒・`shell.rs` 外側上限 8 秒、Apple `ChronistaHubApp` は `scenePhase == .background` で `beginBackgroundTask` + `wait_for_in_flight_refresh()`（actor 受理後の待機上限 5 秒）・`UIApplication.willTerminateNotification` で同期 `shutdown_blocking()`（呼出し側待機上限 4 秒、actor 完了そのものは非保証）、`AppleHubController::Drop` 外側上限 8 秒）。待機上限超過・サスペンド中終了（`willTerminate` 不達）・OS 強制終了（SIGKILL / Jetsam）時はハングさせず終了し、Auth0 側の `leeway: 30` 秒を過ぎると再ログインになる。

## 信頼境界と非対象

- 管理 RPC の途中で接続が切れた場合、Hub 側で操作が完了したかはクライアントに分からない。呼び出し元へエラーを返し、
  再接続後の一覧で確かめる。
- 招待の着信など、Hub が push しない変化は `refresh` か再接続で取り込む。
- `FileTokenStore` は平文 JSON（0600）。Keychain / Credential Manager に置く場合は `TokenStore` を実装し直す。
- 自分の在席は `shutdown` では Leave しない（Hub 側の猶予に入る）。すぐ消すなら先に `clear_my_presence`。

## Status log

- 2026-12-31 (`mem_1CiZMNgYqNjtvgYQAQDibo`): `PkceFlow::authorize_url_with_prompt` を追加し、明示ログアウト後の次回ログイン時のみ `prompt=login` を付与して別アカウント切替ができるようにした（`chronista-hub-lobby-ffi` / `chronista-hub-lobby-desktop` 両対応）。また `LobbyEngine::claim_initial_handle` が `"handle already set"` または同時競合時の `"handle is taken or reserved"` を受けた際に `get_me` で取得済みの `me` を検出して更新し、別端末で取得済みの古いクライアントが Step 2 に固定されないようにした。
- 2026-12-31: `v0.22.0` としてリリース出荷。
- 2026-12-31 (`mem_1CiZdqVaergxZd4fhnGRR6`): `Authenticator::valid_tokens` が一時的な HTTP 408 / 429 で `tokens.json` を消去せず保持して再試行できるよう更新（rotating refresh token + 408/429 回帰テスト追加）。
- 2027-01-01 (`mem_1Cia7wxbn3s3K2tphkra7W`): `LoopbackCallback` の完了 HTML をブランドマーク付き自己完結カード（成功／`?error=` 出し分け、厳格 CSP・`Referrer-Policy: no-referrer`、クエリ非エコー）へ刷新。
- 2027-01-01 (`mem_1CiZg2BgRWLMh2pd48HiRa`): `Authenticator::valid_tokens` の refresh を独立タスク（single-flight + 既定 30 秒 HTTP タイムアウト + `logout()` / `complete_login()` 世代ガード + `wait_for_in_flight_refresh()`）へ分離し、`RevocableTokenStore`（`Mutex<bool>` 直列化）をコアへ集約。`LobbyEngine::shutdown` が `try_connect` / `Phase::Waiting` を即中断し、`LobbyEvent::AuthenticationFailed` に `login_required`（JSON 省略で後方互換）を追加。終了時の待機は有界（Desktop 5/8 秒、Apple `.background` 5 秒 / `willTerminate` 4 秒 / `Drop` 8 秒。超過時・OS 強制終了時は Auth0 30 秒 leeway 超過後に再ログイン退避）。
