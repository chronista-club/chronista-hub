# 05. デスクトップロビー（`apps/lobby-desktop`）

> **Status**: Active（Status log 参照）
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[spec 07](../spec/07-fields.md)、[design 04](./04-unison-lobby-core.md)、[design 06](./06-lobby-apple.md)、[guide 04](../guide/04-lobby-desktop.md)、`mem_1CiWLgmjGDS2FqzRZmqXz2`（ヘッダ統合ステータス・UserProfilePopover）、`mem_1CiXPBtgGanDF48EEtqdZ1`（`CHRONISTA_HUB_FIELDS_UI_ENABLED`）
> **対象**: `apps/lobby-desktop/ui`、`apps/lobby-desktop/native`（crate `chronista-hub-lobby-desktop`、bin `chronista-hub` — 旧名 `chronista-lobby`）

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

- **状態と通知**: `LobbyHostState` は `auth`（`loggedOut` / `loggingIn` / `loggedIn` + `error`）、`hub`（Unison 接続先と公開 Web URL）、`features`（`{ fields }` — `CHRONISTA_HUB_FIELDS_UI_ENABLED` 由来の UI 機能フラグ、既定 `false`）、`theme`（`ui-prefs.json` に原子的保存）、`snapshot`（`LobbySnapshot`）、`activeRoomDetail`（`RoomDetail`）、`orgDetails`、`roomProgress`（Room ごとの既読・最新 seq）を 1 つの値にまとめる。出力は `HostPush`（`state` / `event` / `commandResult`）の `mpsc::UnboundedReceiver` に流すため、`wry` の `evaluate_script` とヘッドレス統合テスト（`tests/bridge_e2e.rs`）が同一の `LobbyBridgeHost` を駆動する。
- **単発・キャンセル安全な PKCE ログイン**: `StartLogin` は `LoopbackCallback::bind(callback_port)`（既定 `32800`、テストは `0`）を開き、確定した `redirect_uri` と一時的な `MemoryTokenStore` で `Authenticator::begin_login()` を呼んで認可 URL を `BrowserOpener` に渡す（明示ログアウト後の次回ログイン時のみ `authorize_url_with_prompt(Some("login"))` を付与し、別アカウントへ切り替えられるようにする）。進行中の `StartLogin` 再送は二重 bind を避けるため既存の待機を維持する。`CancelLogin` は callback 待機とトークン交換の双方を含む待機タスクを中断して `LoopbackCallback` を drop し、ポートを解放して `loggedOut` に戻す。トークンの `FileTokenStore` への書き込みは actor 側で `attempt_id` の一致を確認した後にのみ行う。
- **非ブロッキング起動と失効時の降格**: 起動時に `tokens.json` が存在すれば HTTP 検証を待たずに即座に `LobbyEngine` を起動し、オフライン時でもウィンドウ表示を妨げない。接続試行時の refresh で IdP が 4xx を返して `LobbyEvent::AuthenticationFailed` が届いた場合、別タスク（タイムアウト付き）で `AuthError::LoginRequired` を確認し、失効していればトークンを消去してエンジンを止め `loggedOut` に戻す。
- **FIFO 管理 RPC ワーカー**: `ClaimInitialHandle`・`CreateOrg`・`CreateRoom`・`CreateField`・`DeleteField`・`SelectRoom`・`SendMessage` などの Unison RPC はエンジン世代ごとの単一 FIFO ワーカーチャネルに流す。`SelectRoom` と `MarkRead`（対象 `roomId` 付き）の順序逆転を防ぎつつ、actor ループ自体は塞がないため通信遅延中でも `CancelLogin`・`Logout`・スナップショット反映が即応する。
- **ログアウトと終了の区別**:
  - `Logout`: 短時間のタイムアウト付きで `leave_my_presence_for_logout()`（保存済み `presence-prefs.json` は保持）と `LobbyEngine::shutdown()` を呼び、`tokens.json` を削除する。
  - アプリ終了（メニュー Quit / `LoopDestroyed`）: タイムアウト付きで `LobbyEngine::shutdown()` のみを呼び、`tokens.json`・`cursors.json`・`presence-prefs.json` は保持する（自分のカードは Hub 側の猶予期間に入る）。

## セキュリティ境界

- **外部ブラウザ起動の URL 検証（`validate_browser_url` / `open_field_venue_url` / `open_front_door_url`）**: `BrowserOpener` を呼ぶ前に必ず `reqwest::Url` として解析し、制御文字を含む文字列を拒否した上で、`https://<host>` または `http://127.0.0.1` / `http://localhost` / `http://[::1]` だけを許可する。`file:`・`javascript:`・`data:`・外部ホストへの平文 `http:` はすべて拒否する。Field 会場ページを開く `OpenFieldWeb` は `validate_canonical_field_address` で `@<handle>~<slug>` 形式（`/`・`?`・`#`・空白・制御文字禁止）を、公開プロフィール（玄関）を開く `OpenFrontDoorWeb` は `validate_canonical_user_handle` でサーバーの `canonical_handle`（`^[a-z0-9][a-z0-9-]{0,30}$`：小文字英数字とハイフンのみ・先頭ハイフン禁止・最大 31 文字）と同じ規則を検証してから `public_web_url` に連結し、`validate_browser_url` を通す。Windows の実ブラウザ起動は `cmd.exe` の `&` 解釈を避けるため `rundll32.exe url.dll,FileProtocolHandler` を使う。
- **WebView 遷移ロックとデータ分離（`is_allowed_navigation_url` / `WebContext`）**: HTML バンドルは custom protocol `lobby`（macOS は `lobby://localhost/`、Windows は `http://lobby.localhost/`）で `/` および `/index.html` にのみ `Content-Security-Policy` 付きで配信し（他パスは `404`）、WebView2 の `NavigateToString` 2 MB 上限を回避する。`WebContext` のデータ保存先は `<data_dir>/webview` に固定する。`with_navigation_handler` は `Url::parse` で scheme・host・port を検査し、自アプリの custom protocol origin への遷移だけを許可する（`http://lobby.localhost.evil.example/` のような前方一致偽装も拒否する）。
- **スクリプト注入境界（`encode_host_push_script`）**: `evaluate_script` に渡す JSON 文字列は `U+2028`・`U+2029`・`</` をエスケープしてから `window.__LOBBY_PUSH__(...)` に渡す。

## UI とアクセシビリティ

- テーマは `@chronista-club/creo-ui` の CSS カスタムプロパティを使い、保存値は `{family}-{mode}`（6 スタイル × システム / ライト / ダークの 18 値、既定 `oldschool-dark`）。`data-theme` には解決済みの `{family}-{light|dark}` を置き、`システム` は `prefers-color-scheme` の変化に追従する。切替は下端 `downEdge` フッター右端の `ThemeMenu`（Web 面と共有）に一本化し、トップバーには置かない。
- トップバー（`upEdge` / `.lobby-topbar`）はログイン済みかつ Step 2 オンボーディング外（`loggedIn && !needsHandleOnboarding`。未ログイン時と `me != null && !me.handle` の間は非表示、初期 `me == null` 同期中および通常ロビーで表示）のみ表示する。左端には角丸座布団なしの純ベクター透過 SVG ブランドアイコン `HubBrandIcon`（`28×28px`、メタボール外枠は `currentColor` で全 12 テーマの `var(--color-text-primary)` に追従）と `Hub` ワードマーク（`aria-label="Chronista Hub"`）のロックアップ（案 A）を配置し、右端には接続状態と自分の在席を統合したステータスピル（`[2軸リングドット] @handle〔· 一言〕▾`、再接続中・未接続時は接続状態ラベルを先頭に `@handle` を併記、未保存ドラフト時はドットを付与）と `⋯` Hub メニュー（`更新`・`ログアウト`）を並べる。公開範囲の文字ラベル（指定公開・全体公開など）は 2 軸ドットのリング表現に委ねて視覚上は省略し、スクリーンリーダー向けの `aria-label` には公開範囲・接続状態・未保存有無をすべて含める。
- **2 ステップ導入（Step 1 ログイン 1st View / Step 2 `@handle` 必須オンボーディング）**:
  - Step 1（未ログイン時）は `upEdge` を隠し、透過ブランドマーク（`64×64px`）＋`Chronista Hub`＋「人とマシンと場の、息遣いのインデックス。」＋`People` / `Machines` / `Channels` の 3 項目（非表示中の Fields は出さない）＋Creo ID の共通アカウント説明＋単一ボタン「Creo ID で続ける」を表示する。既定の本番エンドポイント（`hub.chronista.club:12879`）は通常非表示とし、カスタム／ローカル接続時のみ表示する。
  - Step 2（`loggedIn && me != null && !me.handle`）は `upEdge` とワークスペースを隠し、スキップなしの専用全画面を表示する。3 単語フレーズ候補（例: `amber-cedar-fox`）を空欄 placeholder と「`@<候補>` を使う」「別の候補」チップで提示し、ライブ URL プレビュー（`hub.chronista.club/@<value>`）と形式検証・任意表示名入力・「この `@handle` で Hub をはじめる」・誤アカウント時の「別のアカウントでやり直す」（`logout`）を備える。ロビーは `@handle` ありきとし、`UserProfilePopover` 内の初回 `@handle` 取得フォームは置かない。
- 2 軸在席リングドット（`PresenceRingDot` / `.presence-ring-dot`）は中心が接続状態（`connected` 常時点灯 / `grace` 緩やかな明滅 / `offline` 減光）、外周リングが公開範囲（`off` 消灯＋薄い輪 / `private` 細い実線 / `shared` 破線 / `public` 太い連続線）を表す `20×20px` の部品で、ヘッダーピル・公開範囲ピッカー・`People` / `Machines` / `Fields` 一覧で共有する。`@media (prefers-reduced-motion: reduce)` 環境ではアニメーションを止め、`grace` の中心を中空リング（枠線のみ）にして動きなしで識別できるようにする。
- 左サイドバーは常設ステータスカードを持たず、既定（`CHRONISTA_HUB_FIELDS_UI_ENABLED=false`）では `People`（2 人シルエット）→ `Machines`（CPU）→ `Channels`（吹き出し）→ `Organizations`（円内に 2 人シルエットのチームバッジ）の 4 セクションを表示し、`CHRONISTA_HUB_FIELDS_UI_ENABLED=true`（`hostState.features.fields === true`）のときは `Machines` と `Channels` の間に `Fields`（3D キューブ）を加えた 5 セクション構成になる。各見出し先頭には 14px のベクターアイコン（`SectionIcon`）を置き、ユーザー向けの UI 表記は `Channel` / `Channels` に統一する（IPC コマンド名やプロトコル上の `roomId` は互換維持）。`Fields` セクション有効時は `+ Field` 作成（全角チルダ `〜` / `～` の正規化、個人 / 管理 `@org` 名義、公開範囲、関連 Channel 指定）・削除・会場リンクを備え、永続台帳 `snapshot.fieldRecords`（LIVE 状態オーバーレイ済み）を優先表示し、空のとき（旧 Hub 接続時など）は揮発 `snapshot.fields` にフォールバックする。
<<<<<<< HEAD
- ヘッダのステータスピルまたは `People` 行をクリックすると、自分（`showSelfProfile`）と別ユーザ（`activeOtherProfile`）でヘッダ骨格（`.lobby-avatar` イニシャル + 表示名 + `@handle` + アクション）を共有する `UserProfilePopover`（`role="dialog"`）を開く。標準ウィンドウ幅（`> 680px`）では自分モードを右上ピル直下、別ユーザモードを左カラムの右隣（`left: min(23.75rem, calc(100cqw - 23.75rem))`）に置く非モーダルのアンカー付き Popover（`aria-modal="false"`、背面への `Tab` 移動も許可、`.lobby-surface` 全体高に対する `max-height` スクロール制限付き）として開き、`@container (max-width: 680px)`（`gfp-app` / `vp-app` の 360px 埋め込みサイドバー等）ではグラバー付きモーダルボトムハーフシート（`aria-modal="true"`、背面のヘッダ・ワークスペース・フッターを `inert` 化し `Tab` / `Shift+Tab` をシート内で循環）に適応する。開いた際はダイアログ内へフォーカスを移し、閉じるボタンや `Escape`（IME 変換中 `isComposing` および WebKit の `keyCode === 229` は除外）で閉じた際は `flush()` で背面 `inert` を解除した後に元の起動要素へフォーカスを戻す。自分モードのステータス入力は一言欄（`statusDraft`）+「更新」のみとし、手動 `app` 欄は設けない（送信時は `app: null`）。初回ログインで `@handle` が未設定のときは見落としを防ぐためセッションあたり一度だけ自動で開く。別ユーザモードは在席状態と一言を表示し、Channel / Org 等から `@handle` が解決できる場合は `openFrontDoorWeb` で `/@<handle>` 公開プロフィール（玄関）を起動できる。閲覧中の別ユーザが `snapshot.humans` から離脱したとき、外側 `pointerdown`、`Escape`、またはログアウト時には自動で閉じる。
- **他人の名前**は在席カードの `displayName` / `handle`（protocol 0.19.0）から `表示名 (@handle)` → `@handle` → `表示名` → `名前未設定` の順で出し、生の `usr_...` は表示しない。`handle` が無いカード（旧 Hub）だけ、開いている Channel / Organization のメンバー情報と発言者から補う。プロフィールの見出し・イニシャル・`/@handle` 玄関ボタンも同じ解決結果を使う（`bridge.ts` の `humanIdentity` / `humanIdentityLabel` / `knownHandleForUser`）。
=======
- ヘッダのステータスピルまたは `People` 行をクリックすると、自分（`showSelfProfile`）と別ユーザ（`activeOtherProfile`）でヘッダ骨格（`.lobby-avatar` イニシャル + 表示名 + `@handle` + アクション）を共有する `UserProfilePopover`（`role="dialog"`）を開く。標準ウィンドウ幅（`> 680px`）では自分モードを右上ピル直下、別ユーザモードを左カラムの右隣（`left: min(23.75rem, calc(100cqw - 23.75rem))`）に置く非モーダルのアンカー付き Popover（`aria-modal="false"`、背面への `Tab` 移動も許可、`.lobby-surface` 全体高に対する `max-height` スクロール制限付き）として開き、`@container (max-width: 680px)`（`gfp-app` / `vp-app` の 360px 埋め込みサイドバー等）ではグラバー付きモーダルボトムハーフシート（`aria-modal="true"`、背面のヘッダ・ワークスペース・フッターを `inert` 化し `Tab` / `Shift+Tab` をシート内で循環）に適応する。開いた際はダイアログ内へフォーカスを移し、閉じるボタンや `Escape`（IME 変換中 `isComposing` および WebKit の `keyCode === 229` は除外）で閉じた際は `flush()` で背面 `inert` を解除した後に元の起動要素へフォーカスを戻す。自分モードのステータス入力は一言欄（`statusDraft`）+「更新」のみとし、手動 `app` 欄は設けない（送信時は `app: null`）。別ユーザモードは在席状態と一言を表示し、Channel / Org 等から `@handle` が解決できる場合は `openFrontDoorWeb` で `/@<handle>` 公開プロフィール（玄関）を起動できる。閲覧中の別ユーザが `snapshot.humans` から離脱したとき、外側 `pointerdown`、`Escape`、またはログアウト時には自動で閉じる。
>>>>>>> 5baa7eb (feat(lobby): ログイン1st View・初回@handle必須オンボーディング・透過Hubロックアップを追加)
- `Audience.groups` には Hub サーバーの `ViewerContext.groups` と同じ識別子（Organization は `org.usrId`、Channel は `room.roomId`）を入れる。
- アクティブ Room の表示中は、受信済みメッセージの最大 `seq` が `readSeq` を上回った時点で自動的に `markRead` を送る。
- チャット入力欄は全体宛て `→ Machine Agent`（`agent@machine`）に加え、`activeRoomDetail.machineHandles` から在籍 Machine ごとの `→ @<handle>` チップ（`agent@<handle>`）を導出する。チップ未選択でも本文先頭が在籍 Machine の `@<handle>`（または一意な short host `@<host>`）に一致すれば `resolveMessageTarget` で `target` を補完し、人間メンバーへの `@mention` には反応しない。Machine 発言者は `senderHandle` → `machineHandles` → `senderId` の順で表示する（人間メンバーとは混同しない）。左ペイン `Machines` の各行をクリックすると右メインペイン（狭幅時は単一カラム遷移）に Machine 詳細ビューを開き、`agent@<handle>` / `agent@machine` / `node_id` コピー、QUIC Relay 直結状態、稼働中 Lanes、Endpoints、参加中 Channel（クリックで `→ @<handle>` 選択済みで開く）および所有 Machine の未参加 Channel 追加を提供する。

## ウィンドウとトレイ常駐（macOS / Windows）

- ウィンドウの閉じる操作（`WindowEvent::CloseRequested`）は、トレイアイコンが有効な場合はプロセスを終了せず `window.set_visible(false)` で隠して Unison 接続と在席を維持し、トレイの初期化に失敗している環境では孤立プロセスを残さずクリーンシャットダウンして終了する。
- トレイ（メニューバー）アイコンは実行時の外部ファイル欠損を防ぐため、メモリ上で生成した 32×32 RGBA 画像を使う。メニュー項目「Hub を表示 / 隠す」で表示を切り替え、「Chronista Hub を終了」で `LobbyBridgeHost::shutdown()` を完了させてからイベントループを抜ける。
- macOS では `WKWebView` 内のコピー＆ペースト（`Cmd+C/V/X/A`）を有効にするため、`muda::PredefinedMenuItem` による標準 `Edit` メニューを `init_for_nsapp()` で登録する。
- アプリアイコンは `assets/brand/source.svg`（案 M3: Metaball Tetrahedron）から `scripts/brand_assets.py` が生成した PNG を `include_bytes!` で焼き込む（実行時に外部ファイルを読まない）。macOS は起動時に `NSApplication.setApplicationIconImage` で Dock 寸法補正版（`icon-macos.png`）を設定し、素のバイナリ起動でも Dock / `Cmd+Tab` に出す。Windows は `WindowBuilder::with_window_icon` に 64×64 版を渡す。どちらも失敗時は warn ログだけで起動を続ける。`.app` は `scripts/build-macos-app.sh` が組む（`CFBundleIconFile = AppIcon`）。

## 保存先の改名（`chronista-lobby` → `chronista-hub`）

bin 名に合わせて既定の保存先を `<OS local data dir>/chronista-hub` にした。ただし `resolve_default_data_dir` は、新ディレクトリがまだ無く旧 `chronista-lobby` がある環境では旧ディレクトリを返す。中身を移動しないのは、移動中のクラッシュで `tokens.json` を失うより旧名のまま読み続けるほうが安全なため。環境変数は `CHRONISTA_HUB_DESKTOP_DATA_DIR` を優先し、未設定なら旧 `CHRONISTA_LOBBY_DATA_DIR` を読む。

## やってはいけない

- **`<LobbySurface />` 内にインライン `style` 属性を書かない**: 埋め込み先や Web 面の厳格な CSP（`style-src 'self'`）と揃えるため、`apps/lobby-desktop/ui/scripts/test-dom.mjs` が `#root [style]` の不在を強制検査している。寸法や状態に応じた装飾は `src/index.css` のクラスと `data-*` 属性で表現する。
- **モーダル / ハーフシート表示中に `notice` バナーを背面だけに置かない**: 狭幅サイドバー（`<= 680px`）のハーフシート表示では背面トップバー直下の通知バナーがレイヤー下に隠れるため、`UserProfilePopover` 内にも `notice` を併記して表示名保存やステータス更新などのエラーが必ず伝わるようにする。

## Status log

- 2026-12-30 (`mem_1CiWLgmjGDS2FqzRZmqXz2`): Apple 版（PR #113 / `mem_1CiW4meQG11hKzDyVMjumu`）と UI 構造を揃え、`upEdge` 左上を純ベクターブランドアイコン `HubBrandIcon` 1 個へ置換し、右上に接続状態統合ステータスピル（公開範囲文字列省略・一言併記）と `⋯` Hub メニューを配置。サイドバー常設ステータスカードと手動 `app` 欄を撤去して自分・別ユーザ共通骨格の `UserProfilePopover`（広幅 Popover / `<= 680px` コンテナ ボトムハーフシート、`OpenFrontDoorWeb` 対応）へ移行し、2 軸リングドット `PresenceRingDot` と 5 セクション先頭アイコンを追加。
- 2026-12-30 (`mem_1CiXPBtgGanDF48EEtqdZ1`): `DesktopConfig.fields_ui_enabled`（環境変数 `CHRONISTA_HUB_FIELDS_UI_ENABLED`、既定 `false`）と `LobbyHostState.features.fields` を追加し、初期公開時は左サイドバーの `Fields` セクションを非表示（4 セクション構成）にできるようにした。
- 2026-12-30: `v0.21.0` としてリリース出荷。
- 2026-12-31 (`mem_1CiZJgGtSbVuYhRyCm7mrj`): `People` と別ユーザープロフィールの名前を在席カードの `displayName` / `handle` から解決し、生の `usr_...` を出さないようにした。
- 2026-12-31 (`mem_1CiZMNgYqNjtvgYQAQDibo`): `upEdge` 左端を座布団なしの透過ブランドマーク `HubBrandIcon`（`28×28px`, `currentColor`）＋ `Hub`（案 A）へ変更。Step 1 ログイン画面（3 機能紹介・Creo ID 説明・単一ボタン「Creo ID で続ける」・既定本番エンドポイント非表示）と Step 2 初回 `@handle` 必須オンボーディング（3 単語フレーズ候補・ライブ URL プレビュー・任意表示名・`prompt=login` 対応アカウント切替）を追加し、`UserProfilePopover` から初回 claim フォームと自動オープンを撤去。
- 2026-12-31: `v0.22.0` としてリリース出荷。
