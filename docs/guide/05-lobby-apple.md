# 05. Apple ロビー（`Chronista Hub` — iOS & visionOS）

> **Status**: Active
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[design 06](../design/06-lobby-apple.md)、[guide 03](./03-lobby-core.md)
> **対象**: `crates/chronista-hub-lobby-ffi`、`apps/lobby-apple`（Bundle ID `tech.anycreative.hub`、Team `3EQKG4B352`）

## 前提ツール

macOS 上で以下が導入されていることを確認する。

1. **Xcode**（iOS SDK および visionOS SDK 同梱）
2. **XcodeGen**（`brew install xcodegen` または `mise`）
3. **Rust Apple ターゲット**:
   ```bash
   rustup target add \
     aarch64-apple-ios \
     aarch64-apple-ios-sim \
     aarch64-apple-visionos \
     aarch64-apple-visionos-sim
   ```
4. **`CreoUI` Swift パッケージ**:
   既定では隣接チェックアウト `../creo-ui/packages/swift`（git worktree 利用時は親ディレクトリ隣の `creo-ui/packages/swift` も自動検出）を参照する。別パスを使う場合は環境変数 `CREO_UI_SWIFT_PATH` に `Package.swift` を含むディレクトリを指定する。
5. **`protoc` / `clang`**（`brew install protobuf llvm`）

## コマンドラインからの一括ビルド検証

`scripts/build-apple-app.sh` は、`Cargo.toml` と `apps/lobby-apple/project.yml` のバージョン一致検査、`CreoUI` シンボリックリンク作成、AppIcon 生成、UniFFI Swift バインディング生成、`xcodegen generate`、および iOS / visionOS（Simulator・実機向けコンパイル）と生成 `Info.plist`（`CFBundleIdentifier = tech.anycreative.hub`）の検証までを一括で行う。

```bash
bash scripts/build-apple-app.sh
```

## 実機（iPhone / iPad / Apple Vision Pro）へのビルドと転送

1. リポジトリ root で `--open` を付けて実行すると、依存リンク・アイコン・UniFFI バインディング・`ChronistaHub.xcodeproj` をすべて整えた上で Xcode を開く。
   ```bash
   ./scripts/build-apple-app.sh --open
   ```
2. Xcode 上部のスキーム選択で対象を選ぶ。
   - **iPhone / iPad**: スキーム **`ChronistaHubIOS`** を選び、接続した実機（または Simulator）を Destination に選ぶ。
   - **Apple Vision Pro**: スキーム **`ChronistaHubVision`** を選び、ペアリング済みの Apple Vision Pro（または Apple Vision Pro Simulator）を Destination に選ぶ。
3. Signing & Capabilities は `project.yml` により Team `3EQKG4B352`（Automatic Signing）・Bundle ID `tech.anycreative.hub` が設定済みのため、そのまま **Run (`Cmd+R`)** で実機へ署名・転送・起動できる。
4. 初回起動後に「**Creo ID で続ける**」をタップすると、`ASWebAuthenticationSession` シートが開く。認証が完了するとシートは自動的に閉じ、Unison（QUIC）で `hub.chronista.club:12879` へ接続される。初回ログインで `@handle` が未設定の場合は、Step 2 の専用全画面オンボーディングで `@handle`（3 単語フレーズ候補の利用も可）と任意の表示名を設定してからロビーへ進む。

## 画面の操作

ログイン後（初回 `@handle` オンボーディング完了後）のヘッダーには、左上に透過のブランドアイコンと `Hub` のロックアップが並び、右上に自分の接続状態と `@handle`（および一言ステータス）を統合したステータスピルと「Hub メニュー」（丸い三点アイコン：更新・ログアウト）が現れる。右上のステータスピルをタップすると、iPhone ではハーフシート、iPad / visionOS では吹き出し（Popover）としてプロフィール・ステータスシートが開き、公開範囲 4 択・公開先チップ・一言ステータス（「いま何してる？」＋「更新」）・表示名編集・Web `/settings` 起動を操作できる。一覧の `People` 行をタップした場合も、同じシート骨格で自分または他ユーザーの在席状況・`/@handle` 公開プロフィールへの導線を確認できる。

ロビー一覧は既定で `People`・`Machines`・`Channels`・`Organizations` の 4 セクションで構成される（スキームの Run 環境変数等で `CHRONISTA_HUB_FIELDS_UI_ENABLED=true` を設定して起動した場合は `Machines` と `Channels` の間に `Fields` が加わる）。画面右下のパレットアイコン（例「Old School · System」）をタップすると、外観モード（システム / ライト / ダーク）とテーマ（6 スタイル）を切り替えられる。「システム」は端末の外観設定に合わせて自動でライト / ダークが切り替わる。iPhone で Channel の会話を開いている間は入力欄を優先して下バーを畳む。iPhone では一覧から Channel や Machine を開き、「閉じる」で一覧に戻る。iPad / visionOS の広い画面では左に一覧、中央に会話または Machine 詳細を表示する。ログイン画面は文字を大きくした場合もスクロールして操作できる。

在席の公開範囲を選ぶ4択には、ラベルの上にドット＋外周リングのプレビューを表示する。中心は接続状態（緑＝接続中、黄＝猶予中、灰＝未接続）、外周は公開範囲（自分のみ＝細い控えめな輪、指定公開＝途切れた輪、全体公開＝連続した輪）を示す。オフは中心を消し、薄い輪だけを表示する。右上のステータスピルでは公開範囲の文字ラベルを省き、このリング形状で公開範囲を一目で判別できる。

## 開発用環境変数（Scheme Environment Variables）

ローカルで起動した `chronista-hub-server` に向けて Simulator 等から接続する場合は、Xcode の `Edit Scheme... > Run > Arguments > Environment Variables` で以下を上書きできる。

| 環境変数 | 既定値 | 用途 |
|---|---|---|
| `CHRONISTA_HUB_UNISON_ENDPOINT` | `hub.chronista.club:12879` | Hub の Unison（QUIC）接続先 `host:port` |
| `CHRONISTA_HUB_PUBLIC_URL` | `https://hub.chronista.club` | `/settings` をブラウザで開く際の基底 URL |
| `CREO_ID_ISSUER` | `https://id.creo-memories.in/` | Creo ID の OIDC issuer |
| `CREO_ID_AUDIENCE` | `https://hub.chronista.club` | OAuth2 `audience` |
| `CHRONISTA_HUB_CLIENT_ID` | `mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7` | PKCE 用の `Chronista Hub` 専用公開ネイティブ `client_id` |
| `CHRONISTA_HUB_CALLBACK_PORT` | `32800` | loopback 退避時の PKCE callback 待受ポート |
| `CHRONISTA_HUB_REDIRECT_URI` | `tech.anycreative.hub://callback` | カスタムスキーム `redirect_uri`。`loopback` または `none`（大小文字不問）を指定するとローカル loopback callback に切り替える（別の `CHRONISTA_HUB_CLIENT_ID` / `CREO_ID_ISSUER` を使う場合で `tech.anycreative.hub://callback` 未登録なら `loopback` を併用） |
| `CHRONISTA_LOBBY_DATA_DIR` | `<Application Support>/ChronistaHub` | `tokens.json`・`cursors.json`・`ui-prefs.json` の保存先上書き |
| `CHRONISTA_HUB_FIELDS_UI_ENABLED` | `false` | `true` または `1` で `SidebarView` の `Fields` セクションと `+ Field` 操作を表示 |
| `CHRONISTA_HUB_INSECURE_LOCAL_TLS` | `false` | `127.0.0.1` / `localhost` / `[::1]` 接続時のみ自己署名証明書検証を省略 |

## テスト

- **Rust UniFFI ブリッジ単体 + E2E テスト**（インプロセス Unison `chronista-hub-server` + モック OIDC サーバーで loopback / custom scheme 両経路の PKCE ログイン・Unison 操作・ログアウトを検証）:
  ```bash
  cargo test -p chronista-hub-lobby-ffi --locked
  ```
- **SwiftUI / `HubStore` 単体テスト（iOS Simulator）**:
  ```bash
  xcodebuild \
    -project apps/lobby-apple/ChronistaHub.xcodeproj \
    -scheme ChronistaHubIOS \
    -destination 'platform=iOS Simulator,name=iPhone 16' \
    test
  ```
  （手元の Simulator 名は `xcrun simctl list devices available` で確認できる。）
