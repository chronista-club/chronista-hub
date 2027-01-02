# Spec CHANGELOG

> Format: [Keep a Changelog](https://keepachangelog.com/), versioning per [SemVer](https://semver.org) (with pre-1.0 minor-breaking allowance per ADR / G10).

## [Unreleased]

### Added

- **Track 3B（Apple `en`/`ja` ローカライズ、M-15 対応）**: `apps/lobby-apple` を `developmentLanguage: en` + 英語ソースキー + String Catalog（`ChronistaHub/Localizable.xcstrings`、全 276 エントリ・`ja: translated` 274 件・`shouldTranslate: false` 2 件・英語複数形 6 件）へ移行。在席表示（`自分のみ / 指定公開 / 全体公開`）と Field 公開範囲（`field.visibility.{private,shared,public}` → `非公開 / 限定公開 / 公開`）を分離し、`HubDisplayNames.role(_:)`・`HubThemeMode` ローカライズ・コンパイラ `.stringsdata` オラクル専任の `apps/lobby-apple/scripts/check-localization.ts`（＋ `check-localization.test.ts`）・`LocalizationTests.swift` を追加。
- **Track 4（CI / `build.rs` / テスト / Living Docs）**:
  - `.github/workflows/ci.yml`: `nightly` push で CI を実行し、`health.sh`・`brand_assets.py --check`・`SurrealDB 4.1.5 compatibility`（`moderation` を含む 21 統合テスト）および `build-apple-app.sh --ci` 経由の `ChronistaHubTests`（`en`/`ja` `test-without-building`）を追加。
  - `.github/workflows/build-images.yml`: `nightly` push でも build + smoke を実行（GHCR login / push は `main` push および `workflow_dispatch` のみに限定）。
  - `crates/chronista-hub-server/build.rs`: 共有テーマの `theme-menu.css` / `components/ThemeMenu.tsx` を監視対象に追加。`apps/lobby-desktop/native/build.rs`: `bun run build` 失敗時に古い `dist/index.html` を埋め込まず fail-closed 化。
  - `scripts/build-apple-app.sh` / `apps/lobby-apple/project.yml`: `CFBundleVersion` を `CHRONISTA_HUB_BUILD_NUMBER` → `GITHUB_RUN_NUMBER` → `git rev-list --count HEAD` で注入・検証し、`--skip-tests` 未指定時は自動選定した iPhone シミュレータで `ChronistaHubTests`（`en`/`ja`）を実行。
  - `crates/chronista-hub-server/src/unison_server.rs` / `tests/unison_ws.rs`: `build_cert_source(UnisonCert::SelfSigned, None)` が `CertSource::Provided` を返して `WebTransportServer::bind` が失敗していた不具合を修正し（`cert_out` が `None` なら `CertSource::SelfSigned` を維持）、`listen_web_transport_with_addr` と WebTransport バインド／停止・異常入力・`hub-cfg.unison.webTransportUrl` の統合テスト 3 件を追加。
  - `scripts/test-db-compat.sh` / `AGENTS.md`: 互換検証対象を SurrealDB `4.1.5` に統一し、`README.md`・`docs/spec/node-tree.kdl`・`.fleetflow/DEPLOY.md` の陳腐化記述を更新。

- **Track 3A（クライアント安全性・UX、M-8〜M-12 / M-15 一部）**: Apple / Desktop の二重送信ガードと送信中下書き保護、Channel 退出・メッセージ削除の確認ダイアログ、ローカル設定／カーソル破損時の退避・復旧と Apple 起動復旧画面、Apple Keychain（`AfterFirstUnlockThisDeviceOnly`）へのトークン移行と Windows ACL 保護、OAuth `state` 先検証、エラー文のローカライズ整理を実施。

- Unison protocol **`0.21.0`**（additive・後方互換、`STORE-2` / Guideline 1.2、migration `023_ugc_moderation.surql`・forward-only / 冪等）: UGC モデレーション基盤（利用規約同意・双方向ユーザーブロック・通報管理・軽量コンテンツフィルタ）を追加。
  - DB / Server: `user` に `terms_accepted_at` / `terms_version`、`user_block`・`abuse_report` テーブルを追加。`account.AcceptTerms` / `BlockUser` / `UnblockUser` / `ListBlockedUsers` / `ReportContent` と HTTP `/v1/me/terms`・`/v1/me/blocks`・`/v1/reports`、および `HUB_ADMIN_KEY` 保護の `GET /v1/admin/reports`・`PATCH /v1/admin/reports/{report_id}`（`deleteMessage: true` で対象発言を tombstone 化）を実装。`DELETE_ACCOUNT_SQL` で `user_block` 双方向削除と `abuse_report` 匿名化を実施。`moderation.rs` で制御/BiDi 偽装文字・Zalgo 結合文字過多・重大禁止語・`HUB_CONTENT_FILTER_WORDS`・`HUB_MESSAGE_BURST_LIMIT`（既定 20 / 10 秒）を検証し、通報受理時に本文抜きの構造化警告ログ + 任意 Webhook（`HUB_MODERATION_WEBHOOK_URL`）を発火。
  - SDK / Core / FFI: `MeProfile` に規約版フィールド、`BlockedUser`・`ReportReason`・`ReportInput`・`ReportReceipt` と各 RPC を追加。`LobbyEngine` はブロック成功時にバッファ・ロスターから即時除去し、解除時に履歴を再読込する。
  - Apple / Desktop / Web / Site: 日英利用規約 `/terms`（ゼロトレランス方針・通報/ブロック/フィルタ・24 時間以内対応）を `apps/site` に新設。全人間向けクライアントで規約同意確認・メッセージ/ユーザー通報（即時ローカル非表示＋ブロック提案）・ブロック一覧/解除導線を実装。

- Unison protocol **`0.20.0`**（additive・後方互換、`STORE-1` / Guideline 5.1.1(v)）: Hub アカウント・ユーザーデータ削除を追加（共通の Creo ID / Auth0 本体は維持）。
  - Server: `account.DeleteAccount` および HTTP `DELETE /v1/me`（`storage/account.rs`、`account.rs`、`presence.rs::remove_by_owner` / `mark_sub_deleted`、`fields.rs::remove_by_performer`）。`@handle`・表示名・`handle_reserve`（期限切れは他人の再取得済み ownerless resource に触れない）・`hub_profile`・`user_persona`・`hub_follow`・個人 `publication` / `activity_item` / `field`（所有・performer 双方の LIVE セッション含む）・個人 `hub_resource` / `vp-node` / `room_machine`・招待・所属・在席を削除し、他者共有 Room の過去発言は `sender_id = 'deleted'` / `sender_owner = NONE` へ匿名化。単独独立 Room は削除、他メンバーが残る独立 standard Room は最古残存メンバーを `owner` へ自動昇格、`direct` Room は表示名と紐づけを匿名化。Organization は他メンバーがいれば最古の `admin` → `member` へ `owner` 自動継承、単独なら配下データごと自動削除。確立済み `relay` ストリームを含む削除前接続のフェンス（`account deleted`）・`resolve_existing_caller`・`set_persona` / 個人 `create_room` / `put_publication` / `put_activity` / `invite_member` の DB 存在確認で幽霊行・孤児行を防止。再送は冪等（`alreadyDeleted: true`）。DB migration なし。
  - SDK / Core / FFI: `UnisonAccountSession::delete_account`、`LobbyEngine::delete_account`、`FileCursorStore::clear` / `FilePresencePrefStore::clear`（失敗時もメモリ状態を消去）、`AppleHubController::delete_account`（サーバー成功後のみ `EngineStopMode::AccountDeleted` で `presence.Leave` を送らず停止し、`tokens.json` / `cursors.json` / `presence-prefs.json` の全消去とエラー集約を実施してログアウト）。
  - Apple / Web / Site: Apple `DeleteAccountSheet`（`UserProfileSheet` / `OnboardingHandleView` から起動、`.interactiveDismissDisabled`、`deleted` を「退会済みユーザー」表示、Creo ID 維持・Org 自動継承/自動削除・全削除対象・Apple 解除・お問い合わせ窓口を明記、`LoggedOut` push との通知競合を解消）、Web `/settings` の 2 段階確認削除 UI（ログアウト後も完了メッセージを表示・Apple 解除手順と全削除対象を明記）、`apps/site` プライバシーポリシーの削除手順表記更新。

### Changed

- App Store 提出準備（`STORE-3` / `STORE-4` / `M-6`）: iOS / visionOS 両ターゲットに `PrivacyInfo.xcprivacy`（`NSPrivacyTracking = false`、収集データ 4 種、`NSPrivacyAccessedAPICategoryFileTimestamp` 理由コード `C617.1`）を追加し、`scripts/build-apple-app.sh` の `verify_plist` でバンドル同梱と値を検証。Apple アプリのログイン画面・オンボーディング・`⋯` メニュー・プロフィールシートからプライバシーポリシー（`https://hub.anycreative.tech/privacy`）とサポート（`https://hub.anycreative.tech/support`）へ直接遷移可能にし、ポータル `apps/site/src/content/hub.ts` に外部委託先（Auth0 / Cloudflare）・保持期間・初期在席既定・SEC-1 後の認可定義・端末別カーソル・アカウント削除案内を反映。Unison protocol・REST・DB は不変。
- v1.0 セキュリティ強化（SEC-1〜SEC-4、migration `022_room_machine_owner.surql`・forward-only / 冪等）:
  - **SEC-1**: Room の認可から `room_machine` 単体バイパスを撤去し、active な直接 / Org membership を必須化。除名・退出トランザクションで対象個人が所有する `room_machine` を連動削除（Org 所有 Machine は保持）。Machine 名義の `SendMessage` / `DeleteMessage` でも `owner_user` 一致を検証。
  - **SEC-2**: Org Room の直接 `owner` 権限に現在の Org active membership を必須化し（`cancel_invite` を含む）、`022` で孤立した Org Room 直接 `owner` 行を掃除（外部ゲスト `member` と独立 Room は保持）。Org 除名・退出時に配下 Org Room の直接 `room_member` / `room_invite` も連動削除。Room 自動削除を独立 Room の本人退出時のみに限定。
  - **SEC-3**: `nodes.Unregister`（`unregister_node_as_detailed`、`take_errors()` ベースの `retry_on_conflict` 付き）と同一トランザクションで該当 `node_id` の `room_machine` 行を削除し、`handle` 指定のみの旧互換キー `vp-node:<handle>` の `Unregister` でも解決済み `node_id` の Presence 削除と `hub.bump_memberships()` で購読を即時再評価。さらに `room_message.sender_owner` を送信時に記録し（列定義のみ・既存行は未設定）、`as_machine` の有無を問わず（HTTP `DELETE` を含む）再登録した他人による過去 Machine 発言削除を遮断（未設定の過去行は Room 管理者のみ削除可）。`022` の `owner_user` backfill は Org または `added_by` 本人のみ採用。
  - **SEC-4**: 未認証 REST 読取（`/v1/tree/*`, `/v1/resources/{id}`）に `visibility = 'public'` の全体ガードを追加（`VP_NODE_REST_GUARD` は旧 `'vp-world'` を含めて維持）。
- rotating refresh token の中断耐性を改善（`mem_1CiZg2BgRWLMh2pd48HiRa`）: `Authenticator::valid_tokens` の refresh 本体を独立タスク（single-flight・既定 30 秒 HTTP タイムアウト・`logout()` / `complete_login()` 世代ガード・`wait_for_in_flight_refresh()`）へ分離して `connect_timeout` や `LobbyEngine::shutdown()` による中断を抑止し、`RevocableTokenStore` を `chronista-hub-lobby-core` 共有の `Mutex<bool>` 版へ統一して Desktop の `AtomicBool` TOCTOU 競合を解消。`ActiveEngine::stop` で通常終了とログアウト／失効の `revoke()` を分離（Desktop は上限 5 秒・`shell.rs` 外側上限 8 秒、Apple `ChronistaHubApp` は `scenePhase == .background` で `beginBackgroundTask` + `wait_for_in_flight_refresh()`（actor 受理後の待機上限 5 秒）、`UIApplication.willTerminateNotification` で同期 `shutdown_blocking()`（呼出し側待機上限 4 秒）、`Drop` 外側上限 8 秒。上限超過・サスペンド中終了・OS 強制終了時はハングせず、Auth0 の 30 秒 leeway 超過後に再ログイン退避）し、`LobbyEvent::AuthenticationFailed` の `login_required`（JSON 省略で後方互換）で直接判定することで HTTP 429 時の `valid_tokens()` 二重再送を廃止。Unison protocol・REST・DB は不変。
- `LoopbackCallback`（Desktop および Apple の loopback 退避モード）の完了画面をブランドマーク付き自己完結静的 HTML（ダーク／ライト自動追従、成功／`?error=` 未完了の出し分け、クエリ非エコー、`Cache-Control: no-store`・`Referrer-Policy: no-referrer`・`X-Content-Type-Options: nosniff`・厳格 CSP）へ刷新し、Desktop で認証が `LoggingIn` から遷移した際にウィンドウを自動で前面フォーカス（macOS は `activateIgnoringOtherApps(true)`）するよう追加。Auth0（`anycreative.jp.auth0.com`）の `Chronista Hub` Native・`Creo ID — Chronista Hub` SPA 双方に `logo_uri`（`assets/brand/generated/app-icon.png`）を設定し、テナントの `friendly_name` を `Creo ID` へ更新（`mem_1Cia7wxbn3s3K2tphkra7W`）。Unison protocol・REST・DB は不変。
- Desktop・iPhone / iPad / visionOS の既定 OIDC `client_id` を `Vantage Point CLI`（`KF9BRED9ZVWEI7YDqbncNQ0LhX9QoUYm`）から `Chronista Hub` 専用 Auth0 Native クライアント（`mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7`、PKCE S256、`rotating` + `expiring` refresh token、`leeway: 30`、idle 30 日 / 最大 180 日）へ分離し、iOS / visionOS の既定 `custom_redirect_uri` を `tech.anycreative.hub://callback` へ切替（`CHRONISTA_HUB_REDIRECT_URI=loopback` / `none` で loopback 退避可、[spec 03](./03-unison-lobby.md)、`mem_1CiZdqVaergxZd4fhnGRR6`）。既存端末の `tokens.json` は接続・再接続時に旧 access token の残存時間が 60 秒以内になったタイミングで refresh を試み、新 `client_id` で拒否された（HTTP 408 / 429 を除く 4xx）際に保存内容を消去して一度だけ再ログインが必要になる。あわせて refresh 時の一時的な HTTP 408 / 429 では保存トークンを消去せず保持して再試行する。Unison protocol・REST・DB は不変。

### 0.22.0 — 2026-12-31

デスクトップ・iPhone / iPad / visionOS ロビーの初回ログイン導線とブランドロックアップを更新（`mem_1CiZMNgYqNjtvgYQAQDibo`）。Unison protocol・REST・DB は不変。

### Changed

- ヘッダ（`upEdge`）左端を角丸座布団なしの透過ブランドマーク（案 M3 Metaball Tetrahedron、`28×28`、全 12 テーマの `textPrimary` / `currentColor` 追従）＋ `Hub` ワードマーク（案 A）へ変更。
- Step 1 ログイン 1st View を刷新（`upEdge` 非表示、`64×64` 透過マーク、キャッチコピー、People / Machines / Channels の 3 項目、Creo ID 共通アカウント説明、単一ボタン「Creo ID で続ける」、既定本番エンドポイント `hub.chronista.club:12879` 非表示）。
- Step 2 初回 `@handle` 必須オンボーディング（`loggedIn && me != null && me.handle == nil`）を追加（スキップなし、3 単語フレーズ候補 `<= 20` 文字・ライブ URL プレビュー・厳密形式検証・任意表示名・「別のアカウントでやり直す」）。プロフィールシート／Popover の自動オープンと初回 claim フォームを撤去。
- `PkceFlow::authorize_url_with_prompt` を追加し、明示ログアウト後の次回ログインのみ `prompt=login` を付与してアカウント切替に対応。`LobbyEngine::claim_initial_handle` は `"handle already set"` / 同時競合の `"handle is taken or reserved"` 時に `get_me` で取得済み `me` を検出・反映して Step 2 行き詰まりを防ぐ。

在席カードに本人の表示名を添え、`People` 一覧と別ユーザープロフィールで生の `usr_...` が出る不具合を修正（[spec 01](./01-presence-and-audience.md)、`mem_1CiZJgGtSbVuYhRyCm7mrj`）。REST・Unison とも additive、DB migration なし。

### Added

- Unison protocol **`0.19.0`**（additive・後方互換）: `human` の Presence カードのトップレベルに表示専用の `handle` / `displayName` を追加（`presence.Upsert` / `List` / `Subscribe`、`GET /v1/presence`、`GET /v1/presence/events`、FrontDoor の `presence`）。Hub が `user` 行から添え、クライアントは指定できない（`summary` を含め 400）。未設定ならキーごと省き、`machine` / `club-field` には載せない。`id` / `owner`（`usr_id`）は同一性・認可の正本のまま。
- 在席中（猶予を含む）に表示名・`@handle` を変えると（`PATCH /v1/me`、`PUT /v1/me/handle`、`account.UpdateDisplayName` / `ClaimInitialHandle` / `ChangeHandle`）、購読者へ `upserted` を送る。
- SDK `PresenceCard`、lobby core `HumanEntry`、lobby FFI `AppleHumanEntry` に `handle` / `display_name`（旧 Hub では `None`）。

### Fixed

- Desktop・iPhone / iPad / visionOS の `People` 一覧と別ユーザープロフィールは、Channel / Organization を開いていなくても `表示名 (@handle)` → `@handle` → `表示名` → `名前未設定` の順で名前を出し、`/@<handle>` 玄関ボタンも表示する。

### 0.21.0 — 2026-12-30

初期公開向けに 3 面（Web・Desktop・iOS/visionOS）共通の `Fields` UI フィーチャーフラグ `CHRONISTA_HUB_FIELDS_UI_ENABLED`（既定 `false`）を導入し、`hub_protocol.kdl` の `rooms.GetRoom` 応答スキーマ（`slug` / `isPublic` / `kind`）を実装に合わせて明文化（[spec 07](./07-fields.md)、`mem_1CiXPBtgGanDF48EEtqdZ1`、`mem_1CiXPBZtAuLH714xSMb839`）。Unison ワイヤ動作・REST・DB は不変。

### Changed

- 環境変数 `CHRONISTA_HUB_FIELDS_UI_ENABLED`（`"true"` または `"1"` で有効化、既定 `false`）を Server / Web（`hub-cfg` の `features.fields`）、Desktop（`DesktopConfig.fields_ui_enabled` → `LobbyHostState.features.fields`）、Apple（`AppleHubConfig.fields_ui_enabled` → `AppleHubInfo.fields_ui_enabled`）に追加。既定 `false` 時は 3 面の `Fields` UI・`+ Field`・正面玄関の `club-field` 気配カードを非表示（ロビー左サイドバーは `People` → `Machines` → `Channels` → `Organizations` の 4 セクション表示）とし、Web `GET /@<handle>~<slug>`（末尾 `/`・大文字・旧 handle・全角チルダを含む）は `301` や会場 OGP を出さず即 `404 Not Found` を返す。Unison `fields` チャネル・REST `/v1/fields*`・`GET /.well-known/hub-jwks.json`・DB `field` テーブルは常時稼働のまま維持。
- `crates/chronista-hub-server/src/hub_protocol.kdl` の `rooms.GetRoom`（`returns "RoomDetail"`）に、実装（`rooms::ops::room_detail`）が既に返している `slug`・`isPublic`・`kind` フィールドを明記。

デスクトップ（`apps/lobby-desktop`）および iPhone / iPad / visionOS（`apps/lobby-apple`）ロビーのヘッダ統合ステータス・ブランドアイコン・共通骨格プロフィール Popover / シートに対応（[spec 03](./03-unison-lobby.md)、[spec 07](./07-fields.md)、`mem_1CiW4meQG11hKzDyVMjumu`、`mem_1CiWLgmjGDS2FqzRZmqXz2`）。Unison protocol・REST・DB は不変。

### Changed

- ロビーアプリ（Desktop / iOS / visionOS）のトップバー（`upEdge`）左上を文字列タイトルからブランドアイコン 1 個（案 M3 Metaball Tetrahedron、`32×32`）へ置換し、右上に接続状態と自己ステータスを統合したピル（`[2軸リングドット] @handle〔· 一言〕▾`、公開範囲の文字ラベルは視覚上省略し支援技術ラベルに保持）と `⋯` メニュー（`更新`・`ログアウト`）を配置。
- ロビー左サイドバーから常設 `ステータス` カードと手動 `app` 入力欄を撤去し、自分・別ユーザで骨格を共有するプロフィール Popover / ハーフシート（別ユーザの `/@<handle>` 玄関起動対応）へ集約。左サイドバーは `People` → `Machines` → `Fields` → `Channels` → `Organizations` の 5 セクション（各見出し先頭アイコン付き）から始まる構成に更新。

Phase 0 セキュリティ封鎖 — イベント・relay・Node 登録の主体拘束（`mem_1CiUUGikvo1rt3yH3Ju1v6`、監査 `mem_1CiU6wpZh44aDWwa29vh1c`）。DB migration `021_hub_event_publisher_checked.surql`（additive）。

### Security

- **破壊的** `POST /v1/events`: product-token 専用（user JWT は 401）。`app_id` は token の app と一致し名簿で active なこと。envelope に `actor_sub` を必須化し、`resource.handle` は本人か名義を出せる所属団体に限る。`vp-node` / `vp-world` は 400。投影は federation の行・owner 付きの行・別名義の行を変更も削除もしない。旧版が受理した未処理 event は名義を確かめられないため、適用せず dead-letter にする。
- **破壊的** Unison protocol **`0.18.0`** `relay.open`: `from` を必須化し、同じ接続で認証済みの持ち主が `Register` した `node_id` に限る。呼び出し元から見えない `private` / `shared` の宛先は、不在と同じ `offline` を返す。
- `nodes.Register`: `handle` が他人・他団体の claim 済み名義（予約名・改名後の取り置きを含む。`@name`・`name/…`・`name#…`・`name~…` の先頭も同じ）なら拒否する。hostname のような誰の名義でもないラベルは従来どおり通る。
- `CHRONISTA_HUB_FEDERATION_AUTH`: 既定を認証必須へ反転。緩和は `permissive` の明示だけ。

### 0.19.0 / 0.19.1 — 2026-12-28

Field（`@handle~slug`）永続台帳・LIVE セッション点灯・入場認可と短命 EdDSA `join_token` / JWKS 配布、および `/@handle~slug` 会場案内と 3 面 GUI に対応（[spec 07](./07-fields.md)、`mem_1CiPkjSqK3g1rKMcNpmMw1`、`mem_1CiSTxS2qWVVG9tfz8VdWR`、`mem_1CiPkzLnMFjtEA9YExBquk`、`mem_1CiPkzY3WARbhovkJQ3bUe`、`mem_1CiPkzbEzrsoKoV8eSGufr`）。

### Added

- Unison protocol **`0.17.0`**（additive、DB migration `020_fields.surql`）:
  - `fields` チャネル新設: `CreateField` / `UpdateField` / `DeleteField` / `GetField` / `ListFields`（台帳 CRUD、案 B により明示作成のみ）、`OpenSession` / `CloseSession`（LIVE 点灯と切断時 60s grace、`PresenceKind::ClubField` への `endpoint` 非露出連動、Product Token `host_field` スコープ対応）、`Join`（LIVE 中の認可通過者に `endpoints` と `club-field` 準拠の短命 EdDSA `join_token`［`role: performer | audience`、`CreoPersona` 要約付き］を発行）、`GetJwks`。
  - HTTP: `GET /.well-known/hub-jwks.json`（RFC 8037 `OKP` `Ed25519` JWK Set）、`/v1/fields`・`/v1/fields/{field}`・`/v1/fields/{field}/session`・`/v1/fields/{field}/join`。
  - DB（migration 020、forward-only・冪等）: `field` テーブル（`slug_key` `<owner_user>~<slug>` 一意）および `hub_signing_key` テーブル。
  - SDK: `chronista-hub-sdk` に `UnisonFieldsSession` / `HttpFieldsClient` と Field 型一式を追加。
  - ロビー基盤・FFI: `chronista-hub-lobby-core` に `LobbySnapshot.field_records`（台帳＋LIVE `PresenceKind::ClubField` オーバーレイ、旧 Hub 接続時の任意チャネルフォールバック）と `create_field` / `delete_field`、`chronista-hub-lobby-ffi` に `AppleFieldRecord` / `create_field` / `delete_field` / `field_venue_url`、`chronista-hub-lobby-desktop` に `CreateField` / `DeleteField` / `OpenFieldWeb` を追加。
  - Web 会場シェルと 3 面 GUI: `GET /@<handle>~<slug>`（`public` のみ OGP 展開、`private` / `shared` / 未登録 slug は存在オラクルなしの最小シェルを返す zero-existence-oracle SSR、全角チルダ・旧 handle 301 正規化）と `apps/hub-web` の `FieldVenuePage`、および Web・Desktop・iPhone / iPad / visionOS の `+ Field` 作成（前方固定 `~` プレフィックス付き任意 slug 入力・公開範囲連動の自動採番 `mem_1CiTn5p6RY5oG7LKLsMiwA`）・削除・会場リンクを追加。
  - 形式検証: `formal/lean/FieldAuthzCore.lean`（16 定理・0 axioms）および `formal/quint/fields.qnt`（6 モード比較検査）。

### Changed

- Web・Desktop・iPhone / iPad / visionOS のロビー左サイドバーを `ステータス` → `People` → `Machines` → `Fields` → `Channels` → `Organizations` の順に揃え、ユーザー向け UI 表記を `Room` / `Rooms` から `Channel` / `Channels` へ統一（Unison チャネル `rooms`・REST `/v1/rooms`・型名は後方互換のまま維持）。

Room チャットの Machine Agent 表示名解決と個別マシン `@` 宛先指定に対応（[spec 02](./02-rooms-and-mailbox.md)、`mem_1CiRN68B4vBZQ8exNaPVyi`、`mem_1CiRN8bc8K9sTKcW4HMh9X`）。

### Added

- Unison protocol **`0.16.0`**（additive・後方互換、DB migration なし）:
  - `RoomMessage.senderHandle` — `senderKind == "machine"` の発言にも `hub_resource`（`vp-node:<senderId>`）の `handle` を一括解決して添える（未登録・`Unregister` 済みは省略）。
  - `GetRoom.machineHandles`（REST `GET /v1/rooms/{room}` も同様）— Room に在籍する Machine の `{ nodeId: handle }` マップを返す（`machines` の `nd_...` 配列は認可・操作 ID の正本のまま）。
- SDK `RoomDetail.machine_handles`（`#[serde(default)]`）、lobby FFI `AppleRoomDetail.machine_handles`。
- iPhone / visionOS・Mac / Windows・Web のチャット入力欄に、全体宛て `→ Machine Agent`（`agent@machine`）に加えて在籍 Machine ごとの `→ @<handle>` チップ（`agent@<handle>`）と、本文先頭 `@<handle>` / `@<short_host>` 手打ち時の `target` 自動補完を追加（人間のメンバー `@handle` には反応しない）。

### Changed

- 3 面のチャット表示と Room 管理画面で、Machine の発言者・在籍一覧を `nd_...` 生 ID ではなく `@<handle>`（Web は `@<handle> (Machine)`）優先で表示。

新ブランドアイコン（案 M3: Metaball Tetrahedron — 正四面体の 4 頂点ノード＋中心ゴールドコア＋メタボール外枠）を `assets/brand/source.svg` の単一正本にし、デスクトップのバイナリ名を `chronista-lobby` → `chronista-hub` に改名（`mem_1CiPm7Tzsra8hWyT9EJEjC`、`mem_1CiQS6T5L4XQtXg12CjUXJ`）。Unison protocol・REST・DB は不変。

### Changed

- デスクトップ: bin `chronista-hub`（crate 名 `chronista-hub-lobby-desktop` は不変）。保存先の既定は `<OS local data dir>/chronista-hub`。ただし新ディレクトリが無く旧 `chronista-lobby` がある環境では旧ディレクトリを使い続ける（ログイン状態・テーマを失わない）。環境変数は `CHRONISTA_HUB_DESKTOP_DATA_DIR`（旧 `CHRONISTA_LOBBY_DATA_DIR` も受け付ける）。
- デスクトップ: macOS は素のバイナリ起動でも Dock / `Cmd+Tab` にブランドアイコン、Windows はウィンドウアイコンを設定。`scripts/build-macos-app.sh` で `Chronista Hub.app`（`tech.anycreative.hub.desktop`、ad-hoc 署名）を組める。
- iPhone / visionOS: AppIcon を Metaball Tetrahedron に（iOS は角丸なし・alpha 無しの 1024、visionOS は 3 層スタック）。
- Web 面: `<link rel="icon">`（32）と `<link rel="apple-touch-icon">`（180）を hash 付き `/assets/*` で配信。
- 生成は `python3 scripts/brand_assets.py`（`--check` で drift 検査）。詳細は `assets/brand/README.md`。

`world` 語彙を外し、VP の接続先を **Machine** に統一（VP Blueprint `mem_1CiNFUVpbbDWNQUouB1BRy` の `@handle → (#place) → Machine`、`mem_1CiNvuzwJF54uGC9H3WfBA`）。旧語彙の互換は持たない。

### Changed

- Unison protocol **`0.15.0`**（breaking、DB migration `019_machine_vocabulary.surql`）:
  - `presence`: `kind` は `human` / `machine` / `club-field`（`vp-world` を廃止）。サマリーは `MachineSummary`、`hasWorldAgent` → `hasMachineAgent`。`audience` は `{ users, machines, groups }`（`worlds` を廃止）。
  - `rooms`: `AddWorld` / `RemoveWorld` → `AddMachine`（returns `MachineAdded`）/ `RemoveMachine`、`GetRoom.worlds` → `machines`、`SendMessage` / `DeleteMessage` の `as_world` → `as_machine`、`senderKind` は `human` / `machine`。
  - `nodes`: `Register` / `Discover` / `Unregister` の構造と `relay` は不変（稼働中の VP がそのまま繋がる）。`audience` の key だけ `worlds` → `machines`。
- REST: `POST /v1/rooms/{room_id}/machines`・`DELETE /v1/rooms/{room_id}/machines/{node_id}`（旧 `/worlds` を廃止）。`/v1/presence` の `kind` も `machine`。
- DB（migration 019、forward-only・冪等）: `hub_resource.audience.worlds` → `audience.machines`、`room_world` → `room_machine`（行を写す。旧 table は監査・手動復旧の材料として残すが読まない）、`room_message.sender_kind` `'vp-world'` → `'machine'`（ASSERT を `['human', 'machine']` に締める）。
- 配備は「019 を当ててから新バイナリ」の順（`AUTO_MIGRATE_ENABLED=true` なら起動時に済む）。新バイナリは `audience.worlds` の残る行を読めない。旧バイナリへの rollback は想定しない。
- 未認証 REST の `VP_NODE_REST_GUARD` は旧 `type = 'vp-world'` 行を隠すため `'vp-world'` を含めたまま。
- SDK（`PresenceKind::Machine` / `MachineSummary` / `SenderKind::Machine` / `add_machine` / `remove_machine` / `as_machine`）、lobby core（`MachineEntry` / `LobbySnapshot.machines` / `audience_machines`）、lobby FFI（`AppleMachineEntry` / `AppleSenderKind::Machine`）、iPhone / visionOS・Mac / Windows・Web の表示（`Machines (N)` / `Machine Agent`、宛先 `agent@machine`）を同じ語彙に。
- 形式検証（`formal/quint`・`formal/lean`）の名前も同じ語彙に。

creo-ui 0.38.0（6 family × Light / Dark = 12 テーマ）へ更新し、3 面のテーマ切替を `downEdge` 右端へ一本化（`mem_1CiNvUrjEbsFP52twKyQFc`）。

### Changed

- テーマの保存値を `{family}-{mode}` の 18 値に拡張（family = `oldschool` / `mint` / `sora` / `contrast` / `tale` / `ichimi`、mode = `system` / `light` / `dark`）。既定 `oldschool-dark` と既存の保存値はそのまま有効。lobby FFI `normalize_apple_theme` / `allowed_apple_themes` のシグネチャは不変、許可リストだけが増える。
- iPhone / visionOS・Mac / Windows・Web のテーマ切替を、ヘッダーから画面下端 `downEdge` 右端の `[palette] スタイル · モード` に移した。`system` は OS の外観（SwiftUI `colorScheme` / `prefers-color-scheme`）に追従する。iPhone のルームチャット表示中は `downEdge` を畳む。
- Web 面（[spec 05](./05-hub-web.md)）は inline style を持たないまま（CSP `style-src 'self'`）。
- `@chronista-club/lobby-ui` を埋め込む側は、`./styles.css` に加えて `./theme-menu.css`（新しい export）も読み込む。`LobbySurface` が下端に `ThemeMenu` を描くため。

チャット・招待トレイの `usr_XXX` 生表示をやめ、`@handle` を優先表記（[spec 02](./02-rooms-and-mailbox.md)、`mem_1CiL7WrEJFEJYfaMYeZa8v`）。

### Added

- Unison protocol `0.14.0`（additive・後方互換、DB migration なし）:
  - `RoomMessage.senderHandle` — 人の発言の送信者 handle。World の発言・handle 未取得は省く。投稿・一覧・削除・SSE / Unison の snapshot と新着の全経路。
  - 招待行に `orgHandle`（Org 招待）/ `roomName`（Room 招待）/ `inviterHandle` / `inviteeHandle`、メンバー行に `memberHandle`。
  - 名前は行ごとに問い合わせず、record id 直引きの一括 query で解決（SSE / Unison の新着は一括解決済みの値を引き継ぐ）。ID は正本のまま変えない。
- SDK `RoomMessage` / `Invite` / `Member`、lobby FFI `AppleRoomMessage` / `AppleInvite` / `AppleMember` に同名の optional（`#[serde(default)]`、旧 Hub では `None`）。

### Changed

- iPhone / visionOS・Mac / Windows・Web のチャット送信者、招待トレイ、メンバー一覧を `@handle` / Room 名優先に。
  解決順は Hub の添え名 → 手元で分かる名前（自分・メンバー一覧）→ ID。参加・辞退のコマンド引数は従来どおり ID。
- hub-web の World 判定を Hub の実際の値 `senderKind = "vp-world"` に合わせた（従来は `"world"` と比べていて World 表示にならなかった）。

`@chronista-club/creo-character` の統合と見えない名前の禁止（Slice H2、[spec 06](./06-creo-persona.md)、`mem_1ChqJ1Jg7SrShK94jh4Tf3`）。

### Added

- `apps/hub-web` に `@chronista-club/creo-character@^0.1.0`。`/persona` の編集 UI を `<CreoCharacterEditor />`（4 種カタログ・気質・表情）に、
  `/@{handle}` に `persona` があれば `<CreoCharacterStage interactive />`（WebGL 不可は SVG、reduced-motion 対応）。
  creo-character の CSS は app CSS に同梱（CSP `style-src 'self'` のまま）。

### Changed

- **名前の規則**: ゼロ幅・不可視の書式文字（U+200B..=U+200F・U+2060..=U+2064・U+00AD・U+034F・U+061C・U+180E・異体字セレクタ・U+2800 点字の空白等）と
  空白だけでできた `name` / `style.name` を拒否（`must contain a visible character`）。混ざるだけ（ZWJ 合字の絵文字など）は従来どおり可。
  正本の集合は `crates/chronista-hub-server/tests/fixtures/invisible-name-chars.json`。既に保存済みの見えない名前は読み出しの再検証に落ち、
  公開玄関でも本人の `account.GetPersona` でも `null`（未設定扱い）になる。
- hub-web は保存前に名前を code point で 64 に切り直し、`style.name` を `name` に揃える（creo-character 0.1.0 の丸めの穴埋め）。

### Removed

- `apps/hub-web/src/persona/PersonaPreview.tsx`（暫定 SVG プレビュー）。

CreoPersona v1 の保存・配信と `/persona` 受け皿（[spec 06](./06-creo-persona.md)、`mem_1ChqJ1Jg7SrShK94jh4Tf3`、契約 `mem_1CiExojnWA9R9RJ65vCAfL`）。

### Added

- Unison protocol `0.13.0`: `account.GetPersona` / `SetPersona` / `DeletePersona`（認証した本人だけ）。`SetPersona` は
  fail-closed（未知キー・範囲外・16 KiB 超を拒否、`{ error: "invalid persona: …" }`）で、正規化した値を返す。
- `frontdoor.GetFrontDoor` の応答に `persona`（常に在る。未設定・団体は `null`）。トグルとは独立。
- migration `018_user_persona.surql`: `user_persona`（record id = usr_id、正規化済み JSON 文字列、16384 文字まで）。
- `GET /persona`（Web シェル、`HUB_CLIENT_ID` 未設定でも 200）と `apps/hub-web` の `/persona` 画面、`/settings` からの導線。
  `?p=` は `@chronista-club/creo-character` の `encodePersonaParam` と互換。

### Changed

- workspace の `serde_json` で `float_roundtrip` を有効に（受けた小数を 1 ULP もずらさずに返す。全チャネル・全 API に効く）。
- `node-tree.kdl` の `account` チャネルを `0.13.0` に、`frontdoor.GetFrontDoor` に `persona`。既存 RPC の形は変わらない（キーが増えるだけ）。

Hub の Web 面を Creo UI へ（[spec 05](./05-hub-web.md)、`mem_1Ci23Fpwx2Mv5W1ZM6PRsH`）。

### Added

- Unison protocol `0.12.0`: `account.ChangeHandle`（初回 claim と改名、旧 handle 100 日取り置き・改名後 30 日固定。固定中は
  `{ error, reason: "cooldown", until }`）、`account.ListPublishers`（名義と各名義の公開 URL）。
- ブラウザの Unison 入口 `GET /unison`（WebSocket Mux `unison-mux.v1`、Ping 20 秒・無通信 60 秒で切断）と任意の WebTransport
  （`HUB_WEBTRANSPORT_ADDR` / `HUB_WEBTRANSPORT_URL`）。どちらも raw QUIC と同じ `ProtocolServer`。
- `apps/hub-web`（SolidJS 2 + Creo UI）: `/`・`/start`・`/settings`・`/@{handle}#{room}` を 1 つのアプリで。`/assets/app.<hash>.*` を埋め込み配信。

### Changed

- `/`・`/start`・`/settings`・`/@{handle}` の HTML は Creo UI シェル（SSR の中身 + `hub-cfg` + 同一オリジンの JS/CSS）。
  CSP は `script-src 'self'`（`/settings` の inline script と sha256 をやめる）。`/` は `Accept: text/html` のときだけ HTML。
- `node-tree.kdl` の `account` チャネルを `0.12.0` に。既存 RPC の形は変わらない。

公開玄関（2 枚看板 `@anycreative` / `@chronista-club`）のサーバー核（[spec 04](./04-public-front-door.md)、`mem_1Ci1F6wRHYj5EbJ6iQ2Xev`）。

### Added

- Unison protocol `0.11.0`: channel `frontdoor`（`GetFrontDoor`（未ログイン可）/ `UpdateFrontDoor` / `Follow` /
  `Unfollow` / `ListFollowing` / `OpenDirectContact`）、`rooms.UpdateRoom` / `rooms.ResolveRoom`（未ログイン可）/
  `rooms.JoinPublicRoom`、`rooms.CreateRoom` の `slug` / `is_public`。
- 公開 Room の二択: 公開 standard Room は `ResolveRoom` / `ListMessages` / `SubscribeRoom` を未ログイン・非メンバーにも開く。
  投稿・削除はメンバーだけ。非公開化で Guest・非メンバーの購読は `revoked`。
- 1 対 1 窓口（`kind = direct`）: 相手の `allow_direct_contact` で開閉、当事者以外は読めない、招待・World 追加不可。
- HTTP `PUT/DELETE /v1/activities/{handle}/{item_key}`（product token、`register_publication` か `register_resource`）。
- migration `017_public_hub_front_door.surql`: `@chronista-club` を団体へ（`usr_chronistaclub0001`、`@mako` が owner）、
  `hub_profile` / `hub_follow` / `activity_item`、`room.slug` / `is_public` / `kind`（既存行は backfill）、
  2 枚看板の全セクション ON、`@anycreative#center`（公開）と Weekly Ship Log の Activity を seed。
- Rust SDK: `UnisonFrontDoorSession`、`FrontDoor` ほか、`UnisonRoomsSession::{create_room_with, update_room,
  join_public_room, resolve_room}`、`RoomRef`、`Room.{slug,is_public,kind}`。[guide 06](../guide/06-front-door-sdk.md)。
- Lean `formal/lean/PublicHubCore.lean`（26 定理、全 77 定理 0 axioms）、Quint `formal/quint/publichub.qnt`（5 モード）。

- `room_ban`（migration 017）: 管理者による Room からの除名を記録。外された人は `JoinPublicRoom` でも 1 対 1 窓口の開き直しでも
  戻れない。本人の退出は記録しない。ban 中の人を招待できるのは管理者だけで、承認で解除。

### Changed

- 団体 Room の公開化・slug 付与（`CreateRoom` / `UpdateRoom`）は団体の owner/admin だけ。Room の作成者というだけでは足りない
  （公開をやめる・slug を外すのは従来どおり Room owner も可）。
- `@chronista-club` は予約名でなくなる（`/@chronista-club` と `GET /v1/users/@chronista-club` は団体として 200）。予約名は 11 件。
- `node-tree.kdl` の Unison チャネルの `protocol-version` を `0.11.0` に。既存 RPC の形は変わらない（Room に項目が増えるだけ）。

### 0.10.0 ロビー（同じ未リリース分）

ロビーアプリの Hub 通信を Unison 1 本にする（[spec 03](./03-unison-lobby.md)、`mem_1ChrGL9eBVKgCicPsq64Lx`）。
DB migration は追加しない（既存 `001..016` で表現できる）。

### Added

- Unison protocol `0.10.0`: channel `account`（`GetMe` / `UpdateDisplayName` / `ClaimInitialHandle`）。
  初回 handle の claim だけを扱い、改名は Web `/settings` に残す。同じ handle の再送は冪等。
- `rooms` チャネルの管理 RPC（`CreateOrg` / `ListOrgs` / `GetOrg` / `InviteOrgMember` / `AcceptOrgInvite` /
  `CancelOrgInvite` / `RemoveOrgMember`、`CreateRoom` / `GetRoom` / `InviteRoomMember` / `AcceptRoomInvite` /
  `CancelRoomInvite` / `RemoveRoomMember` / `AddWorld` / `RemoveWorld`）。HTTP `/v1/orgs/*`・`/v1/rooms/*` と
  同じ実装（server `rooms::ops` / `account`）を通る。`GetRoom` は接続検証済みの在籍 World にも許す。
- Rust SDK: `UnisonAccountSession`、`MeProfile` / `ReservedHandle`、`UnisonRoomsSession` の管理 14 メソッド
  （`HttpRoomsClient` と同じシグネチャ）。
- `crates/chronista-hub-lobby-core`: Creo ID OAuth2 + PKCE（loopback / custom scheme callback、refresh、0600 の
  `FileTokenStore`）、後退しない既読カーソル（`CursorStore`）、Unison 1 本の `LobbyEngine`（自動再接続、扉の再送、
  気配 3 セクション、after_seq 再購読、revoked での即時パージ）。[design 04](../design/04-unison-lobby-core.md)、
  [guide 03](../guide/03-lobby-core.md)。
- Quint `formal/quint/lobby.qnt`（現行 + 比較 4 モード）。
- `apps/lobby-desktop`: SolidJS 2 + `@chronista-club/creo-ui` の再利用可能コンポーネント `<LobbySurface />`（`apps/lobby-desktop/ui`、単一 HTML バンドル）と macOS / Windows ネイティブデスクトップアプリ `chronista-lobby`（`apps/lobby-desktop/native`、`wry` custom protocol WebView + トレイ常駐 + OS 非依存 `LobbyBridgeHost`）。[design 05](../design/05-lobby-desktop.md)、[guide 04](../guide/04-lobby-desktop.md)。
- `crates/chronista-hub-lobby-ffi` / `apps/lobby-apple`: UniFFI Rust ブリッジ（`AppleHubController`）と iOS（iPhone / iPad Universal）・visionOS（Apple Vision Pro）ネイティブ SwiftUI + `CreoUI` アプリ `Chronista Hub`（Bundle ID `tech.anycreative.hub`、`ASWebAuthenticationSession` + フォアグラウンド loopback / custom scheme PKCE 認証）。[design 06](../design/06-lobby-apple.md)、[guide 05](../guide/05-lobby-apple.md)。

### Changed（non-breaking）

- `node-tree.kdl` の Unison チャネル `presence` / `rooms` の `protocol-version` を `0.10.0` に。既存 RPC の形は変わらない。

## [0.5.0] — 2026-12-09

### Added

- Room mailbox の連続 seq、任意 target、after_seq ページング、DB 上の本文消去を伴う tombstone。
- Room の HTTP/SSE メッセージ API と Unison protocol 0.9.0 `rooms` チャネル。
- 現在の membership と接続検証済み World による投稿/読取/削除、購読の revoked 終了。
- Rust SDK の Organization/Room/Mailbox クライアントと [guide 02](../guide/02-rooms-and-mailbox-sdk.md)。
- Lean MailboxCore と Quint mailbox の現行/比較モデル、HTTP/SSE・Unison・再起動の統合テスト。


### Added

- Organization の handle/所有上限 3 を満たす作成、招待・本人承認・退出/除名 API。
- 独立/Org Room、人の招待・承認、所有者が許可した VP World の参加/除外 API。
- `Audience.groups` の Room ID と、SSE/Unison 購読中の membership 変更による再評価。
- [spec 02](./02-rooms-and-mailbox.md)、[design 02](../design/02-rooms-and-orgs.md)、
  Lean Room 認可核・Quint Room 状態機械。Related: `mem_1ChqdipcHPGHz7NodRjagE`。

## [0.4.0] — 2026-12-09

Presence と Audience（[spec 01](./01-presence-and-audience.md)、`mem_1ChqHRE7ozQNHJTrHMJsk3`）を加えて版を切る。以前の Unreleased（名簿・handle・団体・publication）もこの版に含める。

### Removed（spec の型は変わらない）

- 旧版 snapshot `archive/`・migration guide `migrations/`・tombstone `world-tree.kdl` を撤去（git 履歴が正本）
- `meta.migration-from-prev-url` / `meta.archive-url` と、使われていなかった `codegen` block を撤去。spec と実装の対応は `implementation` block（手書き Rust + forward-only SurrealQL migration）

アプリの名簿（[ADR-009](../adr/ADR-009-product-manifest-schema.md) の段階 1、server v0.7.0）と、利用者の名簿と handle（[ADR-023](../adr/ADR-023-creo-id-hub-apps-layering.md) D3、裁定 2026-10-09「handle は必要になったときに claim する」、server v0.8.0）。

### Added

- `resource-base.audience`（`users` / `worlds` / `groups`、各 32 件まで）。`visibility = shared` の相手。`worlds` は接続でオーナー検証した `node_id` だけが該当し、自己申告は不可。`hub_resource.audience`（migration 014）
- `presence` block（揮発する在席カード、種別 `human` / `vp-world` / `club-field`、猶予 60 秒・HTTP lease 60 秒）と `api.presence`（`PUT` / `DELETE` / `GET /presence`、SSE `GET /presence/events`）
- Unison protocol `0.8.0`: channel `presence`（`Upsert` / `Leave` / `List` / `Subscribe`）
- `resource-type "publication"`（読める公開 URL の索引、ADR-024、server v0.11.0）。`/@{handle}/{slug}` → アプリの公開ページ。登録はアプリが product token（scope `register_publication`）で行う
- 団体の最初の段（ADR-013 / ADR-024）: `@anycreative`（`account_type = organization`）と `org_membership`。`GET /v1/users/@{handle}` は団体も返し、`accountType` を持つ
- `resource-type "app"` に `login_url`（ログインを始める URL。Hub の `/start` が link にする、ADR-023）
- `resource-type "user"` に `usr_id`（Hub が振る `usr_` EntId、ADR-008 の stable key）と `creo_sub`（Creo ID の `sub`、本人だけに見せる）
- `app.icon_url` を名簿に実際に入れ始めた（migration 010、server v0.9.1）。`/start` が公式アイコンとして描く。spec の型は変わらない
- `/settings` の並びを Creo ID の情報 → 変更できる項目（handle、呼び名）に（server v0.9.2、裁定 2026-10-11）。spec の型は変わらない
- handle の変更（rename、server v0.10.0、裁定 2026-10-12、ADR-002 追記）: `PUT /v1/me/handle` は handle が有れば rename。旧 handle は 100 日間本人のために取り置き（`GET /v1/users/@old` は 301 で新しい住所へ案内）、変えたあと 30 日は再変更不可。`resource-type "user"` に `handle_changed_at`、`identity-delegation.rename-policy` の数字を更新

### Changed（non-breaking — 制約の緩和）

- `nodes.Register` が `visibility = shared` と `audience` を受ける（以前は拒否）。`nodes.Discover` は audience に該当する `shared` の node も返す。未認証 REST（`/v1/tree` 等）は引き続き `public` の `vp-node` だけ
- `nodes.Register` が書く `hub_resource.owner` を生の `sub` から `usr_id` へ（spec の `resource-base.owner` どおり。旧行は同じ人の再登録で書き換わる）
- `resource-type "organization"` / `"org-membership"` の `ownership` を `creo-id` から `hub` へ（ADR-023 D3 で handle が Hub に来たため、ADR-024）
- `resource-type "app"` の `manifest_url` を必須から任意へ。段階 1 は管理 API で登録し、各アプリの well-known manifest はまだ配信されていないため。段階 2 で manifest の取得を始めたら必須に戻す
- `resource-type "user"` の `handle` を必須から任意へ。行は初回接触で作り、handle は claim するまで無い。unique は維持
- `resource-type "user"` の `email` を必須から任意へ。本物の利用者の email は Creo ID が持つ（ADR-023 D1）

## [0.3.0] — 2026-07-27

VP v0.56.0 命名エピック（PR #939 — World の 3 義分解: daemon / @machine / node）への協調追随（[ADR-021](../adr/ADR-021-node-vocabulary-coordinated-migration.md)）。 federation identity の語彙を world → node へ。 pre-1.0 minor-breaking 枠（ADR-011 / G10 allowance）。

### Changed（breaking — resource-type-rename / field-rename）

- **spec file 名**: `world-tree.kdl` → **`node-tree.kdl`**（旧 path の tombstone は ADR-021 裁定 3 で残置 → 2026-12 の docs 整理で撤去、 git 履歴参照）
- **`meta.title`**: "Chronista Hub — World Tree" → "Chronista Hub — Node Tree"
- **resource-type `vp-world`** → **`vp-node`**
- **`vp-node.slug`**: `vp/worlds/{world_id}` → `vp/nodes/{node_id}`
- **`vp-node.payload.world_id`** → **`node_id`**（EntId prefix も `wld_` → `nd_`、 ADR-021 裁定 2 — issuer は VP 側）
- **`vp-actor.payload.world_id`** → **`node_id`**（vp-node への FK）
- **`user.subtree`**: `child "vp/worlds"` → `child "vp/nodes"`
- **product `vp` の scope**: `events.publish.vp-world` / `events.delete.vp-world` → `events.publish.vp-node` / `events.delete.vp-node`（発行済み token に旧 scope は焼かれていないことを実測確認済 — ADR-021 §1）

### Added

- **`reserved-path-slug "node"`** — `"world"` の予約も継続（解放すると handle path に取られるため、 ADR-021 裁定 4）
- archive snapshot `archive/world-tree-v0.2.kdl` と migration guide `migrations/0.2-to-0.3.md`（いずれも 2026-12 に撤去、 git 履歴参照）

### 対象外（明示）

- `vp-actor.stand` の JoJo enum — VP #945 Stand 解体への追随は後継語彙が role 毎に異なるため別 migration（node 移行の範囲外）

## [0.2.0] — 2026-04-25

Phase 1 着手前の self-review (gap G1-G14) を踏まえた enrichment。 spec の約束を明示化、 silent skip 排除、 Phase 1-3 scope 整理。

### Added

- **`spec-syntax`** block — `ref` / `enum-ref` の formal 構文化 (G7)
- **`spec-lint`** block — 8 rule (dangling refs, undefined types, version bump, etc) (G7, G10)
- **`spec-versioning`** block — SemVer policy, breaking-change classifier, enum extensibility, runtime version check (G10)
- **`identity-delegation`** block — Creo ID 委譲、 rename / reclaim / canonicalization policy (G1)
- **`handle-namespace`** block — shared user / org namespace + reserved handles (G12)
- **`api`** block — REST endpoint enumeration、 cursor pagination、 RFC 7807 errors、 rate limit、 cache (G2)
- **`api-response-conventions`** block — envelope shape + ref-expansion (G8)
- **`tombstone-policy`** block — soft delete、 retention、 purge endpoint、 cascade mode (G4)
- **`gdpr`** block — right-to-be-forgotten flow、 SLA 30 日 (G4)
- **`product-manifest`** block — JSON manifest schema、 registration / deregistration / refresh policy (G6)
- **`observability`** block — health / metrics / tracing / logging / rate-limit / SLA (G13)
- **`discovery`** block — feed / search / notification / follow (G14)
- **`phase-scoping`** block — feature を Phase 1/2/3 に明示 mapping (G12, G14)
- **`auth.scope-registry`** — dotted-notation OAuth-like scope (G5)
- **`auth.user-token` / `product-token` / `app-user-token`** — token type 整理 + refresh / revocation / audience list (G9)
- **resource-type `vp-actor`** — Stand Ensemble の正式宣言 (G7)
- **resource-type `organization`** — phase=2 (G12)
- **resource-type `org-membership`** — phase=2 (G12)
- **resource-type `notification`** — phase=3 (G14)
- **resource-type `follow`** — phase=3 (G14)
- **`resource-base.deleted_at`** field — tombstone 時点 (G4)
- **`resource-base.owner.key-field="usr_id"`** — EntId stable key (G8)
- **event-schema 追加 field**: `sequence_number`, `resource_id`, `prev_event_id`, `signature`, `signature_ts`, `replay`, `deleted_at`, `deleted_reason`, `final_payload`, `kind` enum extension (G3, G4)
- **`user.payload.account_type`** enum field (`user` / `organization` / `reserved`) (G12)
- **`user.subtree`** に system slug 追加: `_org-meta`, `_members`, `_orgs`, `_inbox`, `vp/actors` (G7, G12, G14)
- **`app.payload`** 拡張: `manifest_version`, `manifest_url`, `public_key_jwks_uri`, `status` enum (G6)
- **`codegen.spec-version-pin`** + 各 target の `spec-version-constant` (G10)
- **`codegen.target "zod"`** — runtime validation schema (G10)
- **`meta.changelog-url` / `migration-from-prev-url` / `archive-url`** — spec evolution dashboard (G10)
- archive snapshot `archive/world-tree-v0.1.kdl`（2026-12 に撤去、 git 履歴参照）

### Changed

- **`resource-base.owner`** ref が `key-field="usr_id"` を明示 (G8)
- **`vp-world.payload.actors`** の `target="actor"` → `target="vp-actor"` (G7、 dangling ref 修正)
- **`user.subtree`** の `child "identity"` を **virtual subtree** に変更 (Hub は store せず Creo ID redirect、 G1, G7)
- **`fleetstage` / `gfp`** の product manifest に `events.delete.{type}` scope 追加 (v0.1 漏れ補完、 G5)
- **`creo-memories` / `vp` / `cplp` / `fleetstage` / `gfp`** の scope を **dotted notation** に refactor (`register:resource` → `events.publish.{type}`、 G5)
- **`gfp-shipment.status`** enum に `cancelled` value 追加 + extensible 化 (G5, G10)
- **`cplp-session.participants`** の ref に `key-field="usr_id"` 明示 (G8)
- **`event-schema.kind`** enum を extensible 化、 `resource.purged` / `user.gdpr_purge_requested` 追加 (G4)
- **enum 全体**: extensible default 化 (open enum convention、 G10)

### Removed

(none — v0.2 は additive のみ、 v0.1 → v0.2 は **non-breaking minor bump** 扱い)

### Migration

詳細: `migrations/0.1-to-0.2.md`（2026-12 に撤去、 git 履歴参照）

## [0.1.0] — 2026-04-24

initial draft (AC-11 完了)、 creo-memories から chronista-hub へ migrate。

archive: `archive/world-tree-v0.1.kdl`（2026-12 に撤去、 git 履歴参照）
