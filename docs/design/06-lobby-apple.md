# 06. Apple ロビー（`apps/lobby-apple` / `crates/chronista-hub-lobby-ffi`）

> **Status**: Active（Status log 参照）
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[spec 07](../spec/07-fields.md)、[design 04](./04-unison-lobby-core.md)、[design 05](./05-lobby-desktop.md)、[guide 05](../guide/05-lobby-apple.md)、`mem_1CiW4meQG11hKzDyVMjumu`（ヘッダ統合ステータス・UserProfileSheet）、`mem_1CiXPBtgGanDF48EEtqdZ1`（`CHRONISTA_HUB_FIELDS_UI_ENABLED`）
> **対象**: `crates/chronista-hub-lobby-ffi`、`apps/lobby-apple`（アプリ名 `Chronista Hub`、Bundle ID `tech.anycreative.hub`）

## 構成

iOS（iPhone / iPad Universal）および visionOS（Apple Vision Pro）向けのネイティブロビーアプリを 2 層で構成する。

1. **`crates/chronista-hub-lobby-ffi`**（Rust UniFFI proc-macro クレート）:
   `chronista-hub-lobby-core`（`Authenticator` + `LobbyEngine` + `FileTokenStore` + `FileCursorStore`）を内包し、専用のマルチスレッド Tokio ランタイム上で駆動する。Swift 側へは `AppleHubController` オブジェクト、値型レコード・列挙型（`AppleHostState` / `AppleHostEvent` 等）、およびコールバックインターフェース `AppleHubListener` を公開する。
2. **`apps/lobby-apple`**（Swift 6 + SwiftUI + `CreoUI`）:
   XcodeGen（`apps/lobby-apple/project.yml`）をプロジェクト定義の正本とし、単一ソースツリー `ChronistaHub/` から `ChronistaHubIOS`（iOS 17.0+、iPhone / iPad）と `ChronistaHubVision`（visionOS 2.0+、ウインドウ既定 `1040×720` + `.glassBackgroundEffect()`）の 2 ターゲットを生成する。iOS 用の `Assets.xcassets`（`AppIcon.appiconset`、ルート `.vp.kdl` の Repo アイコンとしても参照）はリポジトリで管理し、`.xcodeproj`・UniFFI 生成コード・visionOS 用 `AssetsVision.xcassets` はコミットせず `scripts/build-apple-app.sh` が決定的に生成する。

```mermaid
flowchart LR
    UI["SwiftUI + CreoUI (iOS / visionOS)"] -- "async UniFFI calls" --> FFI["AppleHubController (chronista-hub-lobby-ffi)"]
    FFI -- "AppleHubListener -> AsyncStream -> @MainActor" --> UI
    FFI -- "ASWebAuthenticationSession (custom scheme / loopback)" --> Auth["Authenticator + FileTokenStore (0600)"]
    FFI -- "Unison QUIC 1 本" --> Engine["LobbyEngine + FileCursorStore"]
```

## Rust FFI ブリッジ（`AppleHubController`）

- **独立 Tokio ランタイムと Swift Concurrency の分離**: `AppleHubController` は内部に専用の `tokio::runtime::Runtime` を保持し、公開 `async fn` は actor チャネルへの送信と `oneshot::Receiver` の待機だけを行う。Swift の協調スレッドプール上で Tokio I/O やタイマーを直接実行しないため、executor 間の結合問題を生じない。`Drop` 時は既存の Tokio コンテキスト内から呼ばれた場合は別 OS スレッドへ逃がして待機せず戻り、非 Tokio スレッド上では呼び出し元で最大約 8 秒まで `Shutdown` 応答を待ってから `shutdown_timeout` を実行する（`tokio::time::timeout` は `rt.block_on(async move { ... })` 内で構築してランタイム破棄・reactor 不在パニックを防ぐ）。
- **`ASWebAuthenticationSession` とカスタム URL スキーム PKCE 認証（loopback 退避可）**:
  - 既定動作では `Chronista Hub` 専用 Auth0 Native クライアント（`mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7`、PKCE S256、refresh token `rotating` + `expiring`、`leeway: 30`、idle 30 日 / 最大 180 日）を使い、`custom_redirect_uri` の既定値 `tech.anycreative.hub://callback` を `redirect_uri` とする認可 URL を返す（明示ログアウト後の次回ログイン時のみ `authorize_url_with_prompt(Some("login"))` を付与し、別アカウントへ切り替えられるようにする）。
  - Swift 側の `HubStore` は `ASWebAuthenticationSession(callbackURLScheme:)`（`prefersEphemeralWebBrowserSession = false`）をモーダル表示して Safari の既存セッション・Passkey・Sign in with Apple を共有し、完了ハンドラを単一の受け口として `matchesCustomRedirectEndpoint` 検証後に `complete_callback_url(url)` へ渡す。`HubStore` は試行 ID（`attempt_id`）一致のもとで `auth.status != .loggingIn` への遷移を検知した瞬間に `ASWebAuthenticationSession.cancel()` を呼んでシートを自動的に閉じる。利用者がシートのキャンセルボタンを押した場合は `cancel_login_attempt(attempt_id)`（ログイン画面のキャンセル操作時は `cancel_login()`）を呼ぶ。
  - ローカル開発やテスト向けに `CHRONISTA_HUB_REDIRECT_URI=loopback`（または `none`、大小文字不問）を指定したとき、または `custom_redirect_uri: None` を渡したときは、従来どおり `127.0.0.1:32800`（テスト時は `0`）に `LoopbackCallback` を bind して認可コードを受け取る。
- **デスクトップブリッジと同等の安全不変条件**:
  - **世代別トークン書き込みフェンス（`RevocableTokenStore`）**: `chronista-hub-lobby-core` 共有の `Mutex<bool>` 版を使い、`logout()`・失効時のみ当該エンジン世代の `RevocableTokenStore` を即座に失効させてから `tokens.json` を削除するため、進行中の OIDC トークン更新レスポンスが遅延到着しても `tokens.json` が再生成されることはない。通常終了（`shutdown()`、および `AppleHubController::Drop` 外側上限 8 秒）時は失効させず `wait_for_in_flight_refresh()`（上限 5 秒）で新 rotating refresh token の保存を待つ。`ChronistaHubApp` は `UIApplication.willTerminateNotification` を購読して同期 `shutdown_blocking()`（呼出し側待機上限 4 秒。UIKit の約 5 秒 watchdog 内に収めるための上限で、actor の停止完了自体は保証しない）を呼ぶ（サスペンド中の終了では `willTerminate` は通常届かないため `.background` flush に依存。上限超過や iOS Jetsam / SIGKILL 等の強制終了時はハングせず終了し、Auth0 の 30 秒 leeway 超過後は再ログインとなる）。
  - **単発・キャンセル安全なログイン**: ログインタスク内では一時的な `MemoryTokenStore` を使い、actor ループ上で `active_login` の `attempt_id` 一致を確認した後にのみ `FileTokenStore`（Unix permission `0600`）へ永続化する。トークン交換の通信途中に `cancel_login()` が呼ばれた場合もディスクにトークンを残さない。
  - **エンジン世代別 FIFO ワーカーと `room_id` 付き既読更新**: Unison RPC は単一の FIFO キューで直列実行し、`mark_read(room_id, seq)` は実行時点のアクティブ Room が一致する場合のみカーソルを進める。Room 切替直後に旧 Room の遅延 `mark_read` が届いても新 Room の未読カーソルを誤って進めない。
  - **非ブロッキング起動復元と失効時の自動降格**: 起動時に保存済み `tokens.json` があればネットワーク応答を待たずに `LobbyEngine` を起動し、UI の初期描画を止めない。`LobbyEvent::AuthenticationFailed { login_required: true, .. }` 受信時は追加の `valid_tokens()` 再送を行わずに `token_gate` を失効させ `tokens.json` を消去し、`LoggedOut` に戻す（HTTP 408 / 429 等の `login_required: false` は通知のみ）。
  - **フォアグラウンド復帰とバックグラウンド退避（`on_foreground` / `flushInFlightRefreshForBackground`）**: iOS / visionOS の `scenePhase` が `.active` に戻った際、バックオフ待機からの即時再接続（`LobbyEngine::resume`）と一覧再同期（`LobbyEngine::refresh`）を非ブロッキングで要求する。`.background` 移行時は `beginBackgroundTask` を取得した上で `wait_for_in_flight_refresh()`（actor が要求を受理してからの待機上限 5 秒、先行 `Shutdown` 等がある場合は呼出し全体で 5 秒超あり得る。actor は止めない）を呼び、進行中の rotating refresh token 保存が凍結前に完了するよう試みる（世代 ID で古い完了・expiration 通知を無視し、`endBackgroundTask` を高々 1 回だけ呼ぶ）。

## セキュリティ境界

- **外部 URL 検証（`validate_external_url` / `check_apple_external_url` / `field_venue_url` / `HubStore.frontDoorUrl`）**: `ASWebAuthenticationSession` や外部ブラウザ（`/settings`・`/@handle` 玄関ページ・`/@handle~slug` 会場案内）に渡す URL は必ず検証し、制御文字を拒否した上で `https://<host>` または loopback（`http://127.0.0.1` / `http://localhost` / `http://[::1]`）のみを許可する。`AppleHubController::field_venue_url` は `@<handle>~<slug>` の構文を、`HubStore.frontDoorUrl` はサーバーの `canonical_handle`（`^[a-z0-9][a-z0-9-]{0,30}$`：小文字英数字とハイフンのみ・先頭ハイフン禁止・最大 31 文字）と同じ規則で `@<handle>` を検証してから基底 URL に結合し、`check_apple_external_url` を通す。
- **TLS 検証省略の loopback 限定（fail-closed）**: `insecure_local_tls` が `true` のとき、接続先 `unison_endpoint` が `127.0.0.1` / `localhost` / `[::1]` でなければ初期化自体を `InvalidConfig` エラーで拒否する。

## UI・テーマ・空間表示

### Creo 共通の空間語彙

Hub の Apple UI は `CUEdgeShell` の `upEdge`（アプリ操作）、`leftEdge`（一覧）、`center`（ログイン・会話）、`downEdge`（テーマ切替）で構成する。これは Web の `CUEdgeShell`、Rust / GPUI の `CreoEdgeShell` と同じ役割分担とする。端末ごとに独自の領域名や色体系を増やさない。

- iPhone の compact 幅では一覧と会話を `center` で切り替える。iPad / visionOS では一覧を `leftEdge` に置く。
- `upEdge` の `CreoHeader` はログイン済みかつ Step 2 オンボーディング外（`loggedIn && !needsHandleOnboarding`。未ログイン時と `me != nil && me.handle == nil` の間は非表示、初期 `me == nil` 同期中および通常ロビーで表示）のみ表示する。左端には角丸座布団なしの純ベクター透過ブランドアイコン `HubBrandIconView`（案 M3、`28×28pt`、メタボール外枠は `theme.textPrimary` で全 12 テーマ対応）と `Hub` ワードマークを組んだ `HubBrandLockupView`（`accessibilityLabel("Chronista Hub")`、案 A）を配置し、右端には統合ステータスピル `HeaderStatusPillButton` と `CreoMenu`（更新・ログアウト）を並べる。
- **2 ステップ導入（`LoginView` / `OnboardingHandleView`）**:
  - `LoginView`（未ログイン時）は `upEdge` を隠し、透過ブランドマーク（`64×64pt`）＋`Chronista Hub`＋「人とマシンと場の、息遣いのインデックス。」＋`People` / `Machines` / `Channels` の 3 項目カード（非表示中の Fields は出さない）＋Creo ID の共通アカウント説明＋単一ボタン「Creo ID で続ける」を表示する。既定の本番エンドポイント（`hub.chronista.club:12879`）は通常非表示とし、カスタム／ローカル接続時のみ表示する。
  - `OnboardingHandleView`（`loggedIn && me != nil && me.handle == nil`）は `upEdge`・`leftEdge` を隠し、スキップなしの専用全画面を表示する。3 単語フレーズ候補（例: `amber-cedar-fox`）を空欄 placeholder と「`@<候補>` を使う」「別の候補」チップで提示し、ライブ URL プレビュー（`hub.chronista.club/@<value>`）と形式検証・任意表示名入力・「この `@handle` で Hub をはじめる」・誤アカウント時の「別のアカウントでやり直す」（`logout`）を備える。
- `HeaderStatusPillButton` は `[2軸ドット] @handle〔· 一言〕▾`（再接続中・未接続時は接続状態ラベルを先頭に `@handle` を併記、未保存ドラフト時はドットを付与）を 1 行ピルで表示する。公開範囲の文字ラベル（指定公開・全体公開など）は 2 軸ドットのリング表現に委ねて視覚上は省略し、VoiceOver 用の `accessibilityValue` には公開範囲・接続状態・未保存有無をすべて含める。タップ領域は `CreoUITokens.layoutTargetTap`（44pt 以上）を保つ。
- テーマ切替は `downEdge` 右端の `HubThemeMenu`（`CreoIcon(.palette)` + `スタイル · モード`、44pt 以上のタップ領域）に一本化する。メニューは `外観モード`（システム / ライト / ダーク）と `テーマ`（6 スタイル）の 2 つの inline `Picker`（チェックと VoiceOver の選択状態を OS 標準で出す）。iPhone（compact）でルームチャットを開いている間は、下端の入力欄・キーボードと競合しないよう `downEdge` を畳む（HIG）。背景はホームインジケータ領域まで `surfaceBgSubtle` で伸ばす。
- ログインは `CreoCard` と `CreoButton` を使い、短い表示領域や Dynamic Type ではスクロールして操作へ到達できるようにする。
- 通信・認証・Room 選択の状態は引き続き `HubStore` / Rust コアが所有する。レイアウトのために第二の状態を作らない。

- **`CreoUI` 6 スタイル × 外観モード 3 択**: ローカル Swift Package `CreoUI`（`apps/lobby-apple/scripts/prepare-apple-deps.sh` が `.deps/creo-ui-swift` へリンク）の `CreoThemeFamily` 6 種（Old School / Creo / Sora / Contrast / Tale / Ichimi）× `system` / `light` / `dark` を `HubThemeSelection` として扱い、保存値 `{family}-{mode}`（18 値、既定 `oldschool-dark`）を `ui-prefs.json` に永続化する。適用は `hubTheme(_:)`（App ルートと `.sheet` / `.popover`）に集約し、`system` は `preferredColorScheme(nil)` + `colorScheme` からの light / dark 解決で OS 外観に追従、`light` / `dark` は固定テーマ + 固定の color scheme。mode で View を分岐させず environment だけを差し替える（子の `@State` を保つため）。
- **アダプティブレイアウトとセクション見出しアイコン**: `SidebarView` は常設ステータスカードを持たず、既定（`CHRONISTA_HUB_FIELDS_UI_ENABLED=false`、`AppleHubConfig.fields_ui_enabled == false`）では `People`（`person.2`）→ `Machines`（`cpu`）→ `Channels`（`bubble.left`）→ `Organizations`（`person.2.circle`）の 4 セクションから始まり、`CHRONISTA_HUB_FIELDS_UI_ENABLED=true`（`store.isFieldsUiEnabled == true`）のときは `Machines` と `Channels` の間に `Fields`（`cube.transparent`）を加えた 5 セクション（`SidebarSection.visibleSections(fieldsEnabled:)`）を表示する。Apple Vision Pro および iPad（regular width）では左カラム（一覧）と右カラム（Channel チャット / Machine 詳細）の 2 カラム分割とし、iPhone（compact width）では一覧と詳細面を単一カラムで切り替える。ユーザー向け UI 表記は Desktop・Web と揃えて `Channel` / `Channels` に統一する。visionOS ではウインドウに `.glassBackgroundEffect()` を適用し、視線とピンチ操作に適したタップ領域を確保する。
- **共通骨格の `UserProfileSheet`（シート / Popover）**: ヘッダのステータスピルまたは `People` 行をタップすると、自分（`.me`）と別ユーザ（`.other(AppleHumanEntry)`）でヘッダ骨格（`CreoAvatar` イニシャル + 表示名 + `@handle` + アクション）を共有する `UserProfileSheet` を開く。自分モードは `HeaderStatusPillButton` 起点の `.popover` に `.presentationCompactAdaptation(.sheet)` と `.presentationDetents([.medium, .large])` を組み合わせ、iPad / visionOS では吹き出し Popover、iPhone ではハーフシートとして表示する。自分モードのステータス入力は一言欄（`statusDraft`）+「更新」のみとし、手動 `app` 欄は設けない（送信時は `app: nil`）。ロビーは `@handle` ありきとし、シート内の初回 `@handle` 取得フォームと自動オープン処理は持たない。別ユーザモードは在席状態と一言を表示し、Channel / Org 等から `@handle` が解決できる場合は `/@<handle>` 公開プロフィール（玄関）を起動できる。
- **他人の名前**は在席カードの `displayName` / `handle`（protocol 0.19.0）から `表示名 (@handle)` → `@handle` → `表示名` → `名前未設定` の順で出し、生の `usr_...` は表示しない。`handle` が無いカード（旧 Hub）だけ、開いている Channel / Organization のメンバー情報と発言者から補う。プロフィールの見出し・イニシャル・`/@handle` 玄関ボタンも同じ解決結果を使う（`HumanIdentity`、`HubStore.humanIdentity(_:)` / `knownHandle(forUsrId:)`）。
- **Fields 2 層表示と台帳操作**: `SidebarView` の `Fields` セクションは `+ Field` 作成（`HubStore.normalizeFieldSlug` による全角チルダ `〜` / `～` 正規化、名義・公開範囲・関連 Channel 選択）・会場 Safari 起動・管理者削除を備え、永続台帳 `snapshot.fieldRecords`（`.connected` / `.grace` / `.offline` を `PresenceDotView` で表示）を優先し、未一致の LIVE `snapshot.fields` を併記する。
- **在席ドットの2軸表示**: `PresenceDotView` の中心は接続状態、外周リングは `AppleVisibility` を表す。`nil` は在席オフ（消灯＋薄い輪）、private は細い輪、shared は破線、public は連続線。20pt の領域を保ち、状態遷移で一覧を揺らさない。選択肢のプレビュー・ヘッダーピル・People / Machines / Fields の一覧はこの部品を共有する。ヘッダーピルは公開先選択途中の `doorPickerMode` ではなく、確定済み `snapshot.myPresence` を参照する。`UserProfileSheet` 下部には `HubStore.presenceExposure` による公開見え方サマリ（公開範囲・表示内容・`/@handle` 掲載有無・未保存ヒント）を表示する。
- **Reduce Motion 対応**: `PresenceDotView` は `@Environment(\.accessibilityReduceMotion)` を参照し、`grace`（猶予中）を通常時は緩やかな明滅、視差効果を減らす設定時はアニメーションなしの中空リングで表現する。
- **Machine Agent 宛先チップ・名前解決・Machine 詳細ビュー**: `RoomChatView` と `HubDisplayNames` は `AppleRoomDetail.machineHandles` から在籍 Machine ごとの `→ @<handle>` チップ（`agent@<handle>`）を `→ Machine Agent`（`agent@machine`）と並べて表示し、チップ未選択時は本文先頭の `@<handle>` / 一意な `@<host>` から `target` を導出する。Machine の発言者名は `senderHandle` → `machineHandles` → `senderId` の順で解決し、人間の `me` / `members` とは分離する。`SidebarView` の `Machines` 行をタップすると `MachineDetailView`（iPad / visionOS は右ペイン、iPhone は単一カラム遷移）を開き、`agent@<handle>` / `agent@machine` / `node_id` コピー、QUIC Relay 直結状態、稼働中 Lanes、Endpoints、参加中 Channel への `→ @<handle>` 付きジャンプ、所有 Machine の未参加 Channel 追加を行える。

## やってはいけない

- **`Assets.xcassets` だけに共通画像を追加しない**: `project.yml` で `ChronistaHubVision` は `Assets.xcassets` を除外して `AssetsVision.xcassets` を使うため、iOS 側カタログだけに画像を置くと visionOS で欠落する。ブランドマークのような共通図案は `HubBrandIconView` のような純ベクター SwiftUI 部品にするか、`make-appicons.swift` で両ターゲット分を生成する。
- **モーダルシート / Popover で `.hubTheme(...)` と `notice` 表示を省かない**: ハーフシート表示中は背面 `RootView` の通知バナーが隠れるため、シート内の操作（表示名保存やステータス更新など）のエラーが伝わるよう `UserProfileSheet` / `RoomDetailSheet` 内にも `notice` バナーと `.hubTheme(store.currentThemeSelection)` を適用する。

## Status log

- 2026-12-29 (`mem_1CiW4meQG11hKzDyVMjumu`): `upEdge` 左上を `HubBrandIconView`（ブランドアイコン 1 個）へ置換し、右上に接続状態と統合した `HeaderStatusPillButton`（公開範囲文字列省略・一言併記）を配置。常設ステータスカードを `SidebarView` から撤去して自分・別ユーザ共通骨格の `UserProfileSheet`（iPhone ハーフシート / iPad・visionOS Popover、手動 `app` 欄撤去）へ移行し、5 セクション見出し先頭アイコン（`person.2` / `cpu` / `cube.transparent` / `bubble.left` / `person.2.circle`）を追加。
- 2026-12-30 (`mem_1CiXPBtgGanDF48EEtqdZ1`): `AppleHubConfig.fields_ui_enabled`（環境変数 `CHRONISTA_HUB_FIELDS_UI_ENABLED`、既定 `false`）と `AppleHubInfo.fields_ui_enabled` / `SidebarSection.visibleSections(fieldsEnabled:)` を追加し、初期公開時は `SidebarView` の `Fields` セクションを非表示（4 セクション構成）にできるようにした。
- 2026-12-30: `v0.21.0` としてリリース出荷。
- 2026-12-31 (`mem_1CiZJgGtSbVuYhRyCm7mrj`): `People` と `UserProfileSheet(.other)` の名前を在席カードの `displayName` / `handle` から解決し、生の `usr_...` を出さないようにした。
- 2026-12-31 (`mem_1CiZMNgYqNjtvgYQAQDibo`): `upEdge` 左端を座布団なしの透過ブランドマーク `HubBrandIconView`（`28×28pt`, `theme.textPrimary`）＋ `Hub`（`HubBrandLockupView`, 案 A）へ変更。`LoginView`（3 機能紹介・Creo ID 説明・単一ボタン「Creo ID で続ける」・既定本番エンドポイント非表示）と `OnboardingHandleView`（初回 `@handle` 必須・3 単語フレーズ候補・ライブ URL プレビュー・任意表示名・`prompt=login` 対応アカウント切替）を追加し、`UserProfileSheet` から初回 claim フォームと `hasAutoPresentedHandleClaim` を撤去。
- 2026-12-31: `v0.22.0` としてリリース出荷。
- 2026-12-31 (`mem_1CiZdqVaergxZd4fhnGRR6`): 既定 OIDC `client_id` を `Chronista Hub` 専用 Auth0 Native クライアント（`mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7`、`rotating` + `expiring` refresh token）へ分離し、iOS / visionOS の既定 `custom_redirect_uri` を `tech.anycreative.hub://callback` へ切替（`CHRONISTA_HUB_REDIRECT_URI=loopback` / `none` で loopback 退避可）。
- 2027-01-01 (`mem_1CiZg2BgRWLMh2pd48HiRa`): `RevocableTokenStore` をコア共有版へ統合し、`EngineStopMode` で `shutdown()` / `shutdown_blocking()` / `Drop` 呼出時の待機（`REFRESH_SHUTDOWN_TIMEOUT` 5 秒、`willTerminate` 4 秒、`Drop` 外側上限 8 秒）とログアウト／失効の `revoke()` を分離。`ChronistaHubApp` に `UIApplication.willTerminateNotification` → 同期 `shutdownBlocking()` と `scenePhase == .background` → `beginBackgroundTask` + `waitForInFlightRefresh()` を配線。`AuthCheckFinished` 二重確認を廃止し `AuthenticationFailed { login_required }` で判定するよう変更。
