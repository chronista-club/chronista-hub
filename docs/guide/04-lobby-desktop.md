# 04. デスクトップロビー（`chronista-hub` / `<LobbySurface />`）

> **Status**: Active
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[design 05](../design/05-lobby-desktop.md)、[guide 03](./03-lobby-core.md)
> **対象**: `apps/lobby-desktop/ui`、`apps/lobby-desktop/native`

## ビルドと起動

UI バンドル（`apps/lobby-desktop/ui/dist/index.html`）は Bun で生成し、Rust バイナリ `chronista-hub`（旧名 `chronista-lobby`）に `include_str!` で焼き込む。`PATH` に `bun` があれば `cargo build` 時に `build.rs` が自動生成するが、CI や初回ビルドでは明示的に実行できる。

```bash
# 1. UI の型検査・DOM テスト・単一 HTML ビルド
cd apps/lobby-desktop/ui
bun install --frozen-lockfile
bun run typecheck
bun test
bun run build

# 2. ネイティブバイナリの検証と起動（リポジトリ root）
cd ../../..
cargo run -p chronista-hub-lobby-desktop --bin chronista-hub -- --check-bundle
cargo run -p chronista-hub-lobby-desktop --bin chronista-hub
```

macOS と Windows ではネイティブウィンドウ（「Chronista Hub」）とトレイ（メニューバー）アイコンが起動する。ウィンドウを閉じてもトレイに常駐し、メニューの「Chronista Hub を終了」（macOS は `Cmd+Q` も可）で接続を閉じて終了する。Linux では `LobbyBridgeHost` ライブラリ・テストと `--version` / `--check-bundle` CLI が動作する。

素のバイナリ（`cargo run` / `./target/debug/chronista-hub`）で起動しても、macOS は起動時に `NSApplication.applicationIconImage` へブランドアイコン（`apps/lobby-desktop/native/assets/icon-macos.png`）を設定するので、Dock と `Cmd+Tab` にブランドアイコンが出る。Windows はウィンドウアイコンに `icon-window-64.png` を設定する。どちらも失敗時は warn ログだけで起動を続ける。

### macOS `.app` バンドル

```bash
bash scripts/build-macos-app.sh   # → target/release/bundle/Chronista Hub.app（ad-hoc 署名）
open "target/release/bundle/Chronista Hub.app"
```

`Info.plist`（`CFBundleIdentifier = tech.anycreative.hub.desktop`、`CFBundleExecutable = chronista-hub`、`CFBundleIconFile = AppIcon`、版は `Cargo.toml` の workspace version）・`Contents/MacOS/chronista-hub`・`Contents/Resources/AppIcon.icns` を組んで ad-hoc 署名する。`/Applications/Chronista Hub.app` には iPad 版（TestFlight）が入っていることがあるため、スクリプトは `/Applications` に書かない。

### ブランドアイコン

アイコンの正本は `assets/brand/source.svg`（案 M3: Metaball Tetrahedron）。デスクトップ用の `AppIcon.icns`・`icon.ico`・`icon-macos.png`・`icon-window-64.png` は `python3 scripts/brand_assets.py` が生成してコミットする（手で編集しない。詳細は `assets/brand/README.md`）。

## 環境変数とデータ保存先

| 環境変数 | 既定値 | 用途 |
|---|---|---|
| `CHRONISTA_HUB_UNISON_ENDPOINT` | `hub.chronista.club:12879` | Hub の Unison（QUIC）接続先 `host:port` |
| `CHRONISTA_HUB_PUBLIC_URL` | `https://hub.chronista.club` | `/settings`・`/@<handle>` 玄関・`/@<handle>~<slug>` 会場ページを外部ブラウザで開く際の基底 URL |
| `CREO_ID_ISSUER` | `https://id.creo-memories.in/` | Creo ID の OIDC issuer |
| `CREO_ID_AUDIENCE` | `https://hub.chronista.club` | OAuth2 `audience` |
| `CHRONISTA_HUB_CLIENT_ID` | `mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7` | PKCE 用の `Chronista Hub` 専用公開ネイティブ `client_id` |
| `CHRONISTA_HUB_CALLBACK_PORT` | `32800` | PKCE loopback callback の待受ポート（テスト時は `0` 可） |
| `CHRONISTA_HUB_DESKTOP_DATA_DIR` | `<OS local data dir>/chronista-hub` | 保存ディレクトリの明示上書き（未設定なら旧名 `CHRONISTA_LOBBY_DATA_DIR` も受け付ける） |
| `CHRONISTA_HUB_FIELDS_UI_ENABLED` | `false` | `true` または `1` で左サイドバーの `Fields` セクションと `+ Field` 操作を表示（`FloorBurst` ストア公開までの初期公開時は既定 `false`） |
| `CHRONISTA_HUB_INSECURE_LOCAL_TLS` | `false` | `127.0.0.1` / `localhost` / `[::1]` 接続時のみ自己署名証明書検証を省略 |

既定の保存ディレクトリは `<OS local data dir>/chronista-hub`。ただし `chronista-hub` がまだ無く、旧名 `chronista-lobby` のディレクトリが既にある環境では旧ディレクトリを使い続ける（改名前にログインしたトークンとテーマ設定を失わないため。中身の移動はしない）。

保存ディレクトリには以下の 3 ファイルを置く。

- `tokens.json` — OIDC トークン（Unix では permission `0600` を強制、一時ファイル + rename）
- `cursors.json` — `(usr_id, room_id)` ごとの既読 seq（単調増加、Room 失効時に削除）
- `ui-prefs.json` — 選択中の Creo UI テーマ `{スタイル}-{モード}`（既定 `oldschool-dark`。モードは `system` / `light` / `dark`、切替は画面右下のパレットアイコン）

## ローカル Hub での動作確認

手元で `chronista-hub-server` を起動して接続する場合の例:

```bash
# Terminal 1: ローカル Hub 起動
CHRONISTA_HUB_UNISON_ADDR="127.0.0.1:7879" \
STUB_AUTH_ALLOWED=true AUTO_MIGRATE_ENABLED=true CHRONISTA_HUB_DB_PATH=./data/hub.rocksdb \
  cargo run -p chronista-hub-server

# Terminal 2: ローカル Hub に向けてロビー起動
CHRONISTA_HUB_UNISON_ENDPOINT="127.0.0.1:7879" \
CHRONISTA_HUB_PUBLIC_URL="http://localhost:3000" \
CHRONISTA_HUB_INSECURE_LOCAL_TLS=true \
CHRONISTA_HUB_DESKTOP_DATA_DIR="./data/lobby-dev" \
  cargo run -p chronista-hub-lobby-desktop --bin chronista-hub
```

## 他アプリのサイドバーへの埋め込み（`<LobbySurface />`）

`<LobbySurface />` は `window.ipc` に直結せず、`LobbyBridge` アダプタだけを受け取る。`gfp-app` や `vp-app` の WebView 内に埋め込む場合は `embedded={true}` を渡すと、`document.documentElement` のテーマを書き換えずに `.lobby-surface` コンテナ単位でテーマとコンテナクエリ（幅 680px 以下で 1 カラム切替およびプロフィール Popover のボトムハーフシート適応）が効く。下端のテーマ切替（`ThemeMenu`）のスタイルは別ファイルなので、`./styles.css` に加えて `./theme-menu.css` も読み込む。

```tsx
import { LobbySurface, type LobbyBridge } from "@chronista-club/lobby-ui";
import "@chronista-club/lobby-ui/styles.css";

export function LobbySidebar(props: { bridge: LobbyBridge }) {
  return (
    <aside style="width: 360px; height: 100%;">
      <LobbySurface bridge={props.bridge} embedded={true} />
    </aside>
  );
}
```

## テスト

- UI 単体・DOM 操作テスト（`happy-dom`）: `cd apps/lobby-desktop/ui && bun test`
- Rust ブリッジ E2E（インプロセス Unison `chronista-hub-server` + モック OIDC サーバー + `LobbyBridgeHost`）:
  `cargo test -p chronista-hub-lobby-desktop`
