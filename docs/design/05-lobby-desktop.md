# 05. デスクトップロビー（`apps/lobby-desktop`）

> **Status**: Active
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[design 04](./04-unison-lobby-core.md)、[guide 04](../guide/04-lobby-desktop.md)、`mem_1ChrPATrqUdFeRTFWak1L3`
> **対象**: `apps/lobby-desktop/ui`、`apps/lobby-desktop/native`（crate `chronista-hub-lobby-desktop`、bin `chronista-lobby`）

## 構成

デスクトップロビーは 2 層に分ける。

1. **`apps/lobby-desktop/ui`**（SolidJS 2 + `@chronista-club/creo-ui`）:
   `LobbyBridge` インターフェース越しに `LobbyHostState` を購読して描画する `<LobbySurface bridge={...} />` と、`wry` WebView 向けの既定アダプタ `createWryBridge()` を持つ。`scripts/build.mjs` が `esbuild` + `solidPlugin()` で `tokens.css`・`components.css`・`src/index.css`・IIFE バンドルを単一ファイル `dist/index.html` にインライン化する（外部ネットワーク URL は 0 件）。`<LobbySurface />` は `window.ipc` に直接依存しないため、`gfp-app` や `vp-app` のサイドバーへ同じコンポーネントを埋め込める。
2. **`apps/lobby-desktop/native`**（Rust `chronista-hub-lobby-desktop`）:
   - OS 非依存の `config.rs` / `bridge.rs`（macOS・Windows・Linux 全環境でビルド・テスト対象）
   - macOS / Windows 専用の `shell.rs`（`tao` ウィンドウ + `wry` custom protocol WebView + `tray-icon` / `muda` 常駐メニュー）

```mermaid
flowchart LR
    Surface["<LobbySurface /> (SolidJS 2 + Creo UI)"] -- "UiEnvelope JSON (window.ipc)" --> Host["LobbyBridgeHost (src/bridge.rs)"]
    Host -- "HostPush JSON (window.__LOBBY_PUSH__)" --> Surface
    Host -- "PKCE loopback + refresh" --> Auth["Authenticator + FileTokenStore (0600)"]
    Host -- "Unison QUIC 1 本" --> Engine["LobbyEngine + FileCursorStore"]
    Host -- "validate_browser_url" --> Browser["BrowserOpener (OS browser)"]
```

## OS 非依存ブリッジ（`LobbyBridgeHost`）

- **状態と通知**: `LobbyHostState` は `auth`（`loggedOut` / `loggingIn` / `loggedIn` + `error`）、`hub`（Unison 接続先と公開 Web URL）、`theme`（`ui-prefs.json` に原子的保存）、`snapshot`（`LobbySnapshot`）、`activeRoomDetail`（`RoomDetail`）、`orgDetails`、`roomProgress`（Room ごとの既読・最新 seq）を 1 つの値にまとめる。出力は `HostPush`（`state` / `event` / `commandResult`）の `mpsc::UnboundedReceiver` に流すため、`wry` の `evaluate_script` とヘッドレス統合テスト（`tests/bridge_e2e.rs`）が同一の `LobbyBridgeHost` を駆動する。
- **単発・キャンセル安全な PKCE ログイン**: `StartLogin` は `LoopbackCallback::bind(callback_port)`（既定 `32800`、テストは `0`）を開き、確定した `redirect_uri` で `Authenticator::begin_login()` を呼んで認可 URL を `BrowserOpener` に渡す。進行中の `StartLogin` 再送は二重 bind を避けるため既存の待機を維持する。`CancelLogin` は待機タスクを即座に中断して `LoopbackCallback` を drop し、ポートを解放して `loggedOut` に戻す。`attempt_id` によりキャンセル後の遅延完了は無視される。
- **起動時の自動復元と失効時の降格**: 起動時に `tokens.json` が存在すれば `Authenticator::valid_tokens()` を試み、有効または一時的な通信断なら `LobbyEngine` を起動する。IdP が 4xx で拒否して `AuthError::LoginRequired` になった場合はトークンを消去して `loggedOut` に戻す。稼働中に `LobbyEvent::AuthenticationFailed` を受けた際も同様に `LoginRequired` を確認し、失効していればエンジンを止めてログイン画面へ戻す。
- **非ブロッキング管理 RPC**: `ClaimInitialHandle`・`CreateOrg`・`CreateRoom`・`SelectRoom`・`SendMessage` などの Unison RPC は `Arc<LobbyEngine>` を複製して個別タスクで実行し、完了後に `CommandResult`（および選択中 Room の `RoomDetail` 更新）を actor に戻す。これにより通信遅延中でも `CancelLogin`・`Logout`・スナップショット反映が詰まらない。
- **ログアウトと終了の区別**:
  - `Logout`: `clear_my_presence()` で自分の在席カードを即座に閉じてから `LobbyEngine::shutdown()` を呼び、`tokens.json` を削除する。
  - アプリ終了（メニュー Quit / `LoopDestroyed`）: `LobbyEngine::shutdown()` のみを呼び、`tokens.json` と `cursors.json` は保持する（自分のカードは Hub 側の猶予期間に入る）。

## セキュリティ境界

- **外部ブラウザ起動の URL 検証（`validate_browser_url`）**: `BrowserOpener` を呼ぶ前に必ず `reqwest::Url` として解析し、制御文字を含む文字列を拒否した上で、`https://<host>` または `http://127.0.0.1` / `http://localhost` / `http://[::1]` だけを許可する。`file:`・`javascript:`・`data:`・外部ホストへの平文 `http:` はすべて拒否する。Windows の実ブラウザ起動は `cmd.exe` の `&` 解釈を避けるため `rundll32.exe url.dll,FileProtocolHandler` を使う。
- **WebView 遷移ロック（`is_allowed_navigation_url`）**: HTML バンドルは custom protocol `lobby`（macOS は `lobby://localhost/`、Windows は `http://lobby.localhost/`）から配信し、WebView2 の `NavigateToString` 2 MB 上限を回避する。`with_navigation_handler` は `Url::parse` で scheme・host・port を検査し、自アプリの custom protocol origin への遷移だけを許可する（`http://lobby.localhost.evil.example/` のような前方一致偽装も拒否する）。
- **スクリプト注入境界（`encode_host_push_script`）**: `evaluate_script` に渡す JSON 文字列は `U+2028`・`U+2029`・`</` をエスケープしてから `window.__LOBBY_PUSH__(...)` に渡す。

## UI とアクセシビリティ

- テーマは `@chronista-club/creo-ui` の CSS カスタムプロパティを使い、既定を `oldschool-dark` とする（`oldschool-light` / `mint-dark` / `sora-dark` / `contrast-dark` に切替可）。
- 気配インジケータ（`.presence-dot`）は `liveness === "connected"` を常時点灯、`liveness === "grace"` を緩やかな明滅で描き分ける。`@media (prefers-reduced-motion: reduce)` 環境ではアニメーションを止め、`grace` を中空リング（枠線のみ）にして動きなしで識別できるようにする。
- `Audience.groups` には Hub サーバーの `ViewerContext.groups` と同じ識別子（Organization は `org.usrId`、Room は `room.roomId`）を入れる。
- アクティブ Room の表示中は、受信済みメッセージの最大 `seq` が `readSeq` を上回った時点で自動的に `markRead` を送る。

## ウィンドウとトレイ常駐（macOS / Windows）

- ウィンドウの閉じる操作（`WindowEvent::CloseRequested`）はプロセスを終了せず `window.set_visible(false)` で隠し、Unison 接続と在席を維持する。
- トレイ（メニューバー）アイコンは実行時の外部ファイル欠損を防ぐため、メモリ上で生成した 32×32 RGBA 画像を使う。メニュー項目「ロビーを表示 / 隠す」で表示を切り替え、「Chronista Lobby を終了」で `LobbyBridgeHost::shutdown()` を完了させてからイベントループを抜ける。
- macOS では `WKWebView` 内のコピー＆ペースト（`Cmd+C/V/X/A`）を有効にするため、`muda::PredefinedMenuItem` による標準 `Edit` メニューを `init_for_nsapp()` で登録する。
