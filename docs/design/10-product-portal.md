# 10. 製品ポータル `hub.anycreative.tech` (`apps/site`)

> **Status**: Active（Status log 参照）
> **Related**: [spec 03](../spec/03-unison-lobby.md)、[spec 04](../spec/04-public-front-door.md)、[spec 05](../spec/05-hub-web.md)、[guide 08](../guide/08-product-portal.md)、`mem_1Cia9FmTvcNxGrjezeosV9`、`mem_1Cia9Dpb8e1DeUTYpzKAT6`
> **対象**: `apps/site/`、`scripts/site-check.sh`、`scripts/site-deploy.sh`、`scripts/brand_assets.py`、`.github/workflows/ci-site.yml`、`.github/workflows/deploy-site.yml`

## Abstract

`Chronista Hub` の未ログイン公開製品ポータル（紹介 LP・導入ガイド・App Store 審査必須のプライバシーポリシー / サポート）を `apps/site/` に構築し、既存の法人ドメイン配下の **`https://hub.anycreative.tech`**（Cloudflare Workers Static Assets `hub-portal`）から独立配信する。先行実装 `lnx.anycreative.tech` の共通ポータル骨格（`PortalSpec`）を踏襲しつつ、既定テーマを `oldschool-dark`（暖色アンバー）とすることで `lnx`（青系 `sora-dark`）と一目で識別でき、かつ Hub 本体（Web / Apple / Desktop）の外観とも一貫させる。

## Architecture

### 1. `hub.anycreative.tech`（公開ポータル）と `hub.chronista.club`（Web ロビー）の役割分担

```mermaid
flowchart LR
    Corp["anycreative.tech\n会社カタログ母艦"] -->|"Visit →"| Portal["hub.anycreative.tech\n製品ポータル (apps/site)\nLP / Guide / Privacy / Support"]
    Portal -->|"Web ロビーを開く"| WebLobby["hub.chronista.club\n実稼働 Web ロビー & 公開玄関\n(/ · /remote · /@handle)"]
    Portal -->|"App Store"| Store["App Store (iOS / iPadOS / visionOS)\nBundle ID: tech.anycreative.hub"]
    Portal -->|"Mac Desktop"| DMG["macOS メニューバー常駐版"]
```

- **`hub.anycreative.tech` (`apps/site/`)**:
  - 製品の正面玄関および App Store Connect 審査必須の 3 URL（Marketing: `/`、Privacy Policy: `/privacy`、Support: `/support`）＋ Quick Start（`/guide`）を 1 サイト・JA/EN 2 言語で完結させる。
  - 販売・署名主体 `ANYCREATIVE, K.K.`（Bundle ID `tech.anycreative.hub`）とドメインが一致する。
  - `chronista-hub-server` 単一バイナリ（Rust）からは切り離し、文言修正やストア URL 有効化をサーバー再デプロイなしで数秒で反映できるようにする。
- **`hub.chronista.club` (`apps/hub-web` + `chronista-hub-server`)**:
  - Unison 直結の実稼働 Web ロビー（`/`・`/remote`）および個人・団体の公開玄関（`/@anycreative`・`/@chronista-club`・`/@{handle}`）に専念する。

### 2. ディレクトリ構成とデータ分離

```text
apps/site/
├── cloudflare.config.ts      # Cloudflare Workers Static Assets (hub-portal -> hub.anycreative.tech)
├── wrangler.config.ts        # Wrangler bundler assetsDirectory ('./dist') 対設定
├── index.html                # FOUC 防止テーマ初期化 (既定 oldschool-dark) + OGP メタ
├── package.json              # SolidJS 2 + Vite 8 + @chronista-club/creo-ui + editor-host
├── public/                   # 公式 M3 AppIcon 由来 (icon-256.png / favicon-64.png)
├── src/
│   ├── content/
│   │   ├── schema.ts         # 製品ポータル共通の型契約 (PortalSpec)
│   │   └── hub.ts            # Chronista Hub 固有の JA/EN 文言・3 CTA 定数・Privacy / FAQ 正本
│   ├── lib/
│   │   ├── editorLink.ts     # DEV 限定の Editor Link 接続オプション算出
│   │   ├── i18n.ts           # JA / EN ロケール解決・選択ヘルパ
│   │   ├── routes.ts         # 4 ルート正規化・タイトル算出
│   │   └── theme.ts          # Creo UI 12 テーマ検証（既定 oldschool-dark）
│   ├── layout/               # CUEdgeShell + CUPageShell + Header (Web Lobby / JA・EN / Theme) + Footer
│   ├── pages/                # Home (/), Guide (/guide), Privacy (/privacy), Support (/support), NotFound
│   ├── state/                # PortalProvider (Solid 2 Context)
│   ├── styles/               # Creo UI トークン駆動スタイル (portal.css)
│   ├── App.tsx
│   └── main.tsx
└── tests/
    └── portal.test.ts        # 3 CTA 切替・Privacy 必須項目・4ルート・oldschool-dark 既定・DEV ガードの単体テスト
```

## Data Model & Invariants

1. **3 導線 CTA の 1 定数切り替え（`src/content/hub.ts`）**
   - `WEB_LOBBY_URL`（`'https://hub.chronista.club'`）は Primary CTA として常時有効化する。
   - `APP_STORE_URL: string | null`（iPhone / iPad / Apple Vision Pro）と `MAC_DMG_URL: string | null`（macOS デスクトップ版）はそれぞれ単一定数で管理し、`null` の間は `Coming Soon` バッジ付きの非活性カードとして表示、URL 設定後は UI コンポーネント無変更でアクティブなリンクに切り替わる純粋関数 `resolveDownloads` を通す。
2. **既定テーマとストレージ名前空間**
   - 既定テーマは `oldschool-dark`（`THEME_STORAGE_KEY = 'hub-portal.theme'`、`LOCALE_STORAGE_KEY = 'hub-portal.locale'`）とし、`index.html` の初期 `<html data-theme="oldschool-dark">` と揃えて初回描画の FOUC を防ぐ。
3. **App Store 審査基準を満たす実装事実ベースの Privacy 開示**
   - Creo ID（`id.creo-memories.in`）による OAuth2 + PKCE 認証、`@handle`・公開玄関（`/@handle`）・4 段階在席公開範囲（`オフ` / `自分のみ` / `指定公開` / `全体公開`）、端末センサー・ローカル OS 権限（カメラ・マイク・位置情報・連絡先・写真・Bluetooth・ローカルネットワーク）の要求ゼロ、およびデータ削除・問い合わせ窓口（`anycreative.tech/contact`）を JA / EN 両言語で明記し、`tests/portal.test.ts` で機械検査する。
4. **公開サイトからの loopback 接続抑止**
   - `@chronista-club/creo-ui-editor-host` の `link` オプションは `import.meta.env.DEV === true` のときのみ有効化し、本番ビルドでは `undefined` を返して閲覧者ブラウザが `ws://127.0.0.1:32000` へ接続試行しないことを保証する。

## やってはいけない

- 公開ビルドで `EditorHostProvider` の `link` を無条件に有効化しない（一般閲覧者のブラウザコンソールに loopback WebSocket エラーが出るため）。
- SolidJS 2.0 では `createContext` の戻り値自体がコンポーネントであるため、旧 `<Ctx.Provider>` を使わず `<Ctx value={...}>` を使う。
- `cf` CLI で Static Assets を配信する際、`cloudflare.config.ts` の `worker.assets` に `directory` を書かず、隣の `wrangler.config.ts` に `defineWranglerConfig({ assetsDirectory: './dist' })` を対で維持する。
- `crates/`（`chronista-hub-server` の `build.rs` 等）や `apps/lobby-apple/` のビルドに `apps/site/` への結合を持ち込まない。

## Status log

- 2027-01-01 (`mem_1Cia9FmTvcNxGrjezeosV9`): `lnx.anycreative.tech` 先行骨格（`mem_1Cia9Dpb8e1DeUTYpzKAT6`）から横展開し、既定テーマ `oldschool-dark`・3 CTA（Web ロビー即有効 + App Store / Mac 版 1 定数切替）・Hub 実装準拠 Privacy Policy・Cloudflare Workers (`hub-portal` → `https://hub.anycreative.tech`) CI/CD を構築して Active 化。
