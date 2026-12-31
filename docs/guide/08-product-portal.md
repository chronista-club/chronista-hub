# 08. 製品ポータル `hub.anycreative.tech` の編集・デプロイガイド

> **Status**: Active
> **Related**: [design 10](../design/10-product-portal.md)、[spec 04](../spec/04-public-front-door.md)、[spec 05](../spec/05-hub-web.md)
> **対象**: `apps/site/`、`scripts/site-check.sh`、`scripts/site-deploy.sh`

## Overview

`Chronista Hub` の公開製品ポータル（`apps/site/`）は、法人ドメイン `anycreative.tech` 配下の **`https://hub.anycreative.tech`**（Cloudflare Workers `hub-portal`）で配信します。紹介文・3 つの導線ボタン（Web ロビー / App Store / Mac 版）・FAQ・審査用プライバシーポリシーはすべて 1 ファイル（`apps/site/src/content/hub.ts`）に分離されており、Rust サーバーの再ビルドなしで素早く改善・反映できます。

## 1. 確定 URL 一覧（App Store Connect / 外部リンク登録用）

| 用途 | 確定 URL |
|---|---|
| **Marketing URL（ポータル正面玄関）** | `https://hub.anycreative.tech/` |
| **Quick Start / 使い方ガイド** | `https://hub.anycreative.tech/guide` |
| **Privacy Policy URL（App Store 審査用）** | `https://hub.anycreative.tech/privacy` |
| **Support URL（App Store 審査用）** | `https://hub.anycreative.tech/support` |
| **実稼働 Web ロビー本体** | `https://hub.chronista.club` |
| **母艦 `anycreative.tech` 側の遷移先 (`externalUrl`)** | `https://hub.anycreative.tech` |

## 2. データの置き場（何をどこで編集するか）

| 変えたいもの | 編集ファイル |
|---|---|
| **文言・機能カード・連携アプリ・FAQ・プライバシー説明（JA / EN）** | `apps/site/src/content/hub.ts` |
| **App Store 公開 URL の有効化**（`Coming Soon` → ストアリンク） | `apps/site/src/content/hub.ts` の `APP_STORE_URL` 定数 1 箇所 |
| **Mac 版 (.dmg) 配布 URL の有効化**（`Coming Soon` → DL リンク） | `apps/site/src/content/hub.ts` の `MAC_DMG_URL` 定数 1 箇所 |
| **ポータル共通のデータ型契約** | `apps/site/src/content/schema.ts` |
| **既定テーマ・カラーファミリー定義** | `apps/site/src/lib/theme.ts`（既定 `oldschool-dark`）および `apps/site/index.html` |
| **レイアウト・余白・タイポグラフィ微調整** | `apps/site/src/styles/portal.css` |
| **OGP / `<title>` 初期値 / アイコン** | `apps/site/index.html`、`apps/site/public/` |
| **Cloudflare Workers ドメイン・配信設定** | `apps/site/cloudflare.config.ts`、`apps/site/wrangler.config.ts` |

## 3. 日常の改善・デプロイフロー

### ローカルで見た目を確認・ライブ調整する

```bash
cd apps/site && bun run dev
```

- `<http://127.0.0.1:13620>` でホットリロード起動します。
- DEV モードでは `@chronista-club/creo-ui-editor-host` が有効なため、Vantage Point の `Inspect` ペインからトークンをライブ調律できます。

### テスト・型・ビルド・Cloudflare 設定を一括検査する

```bash
bash scripts/site-check.sh
```

- `bun install --frozen-lockfile` → `bun run test` → `bun run typecheck` → `bun run build` → `bunx cf deploy --dry-run` を一気通貫で検証します。
- PR 作成時・`nightly` プッシュ時も `.github/workflows/ci-site.yml` が同じスクリプトを実行します。

### 本番 `https://hub.anycreative.tech` へデプロイする（2 経路）

1. **手元から即時反映する（初回開通・文言の素早い改善時）**
   `cf` ログイン済みの開発マシン（または `CLOUDFLARE_API_TOKEN` 環境変数付き）から 1 コマンドで反映できます：
   ```bash
   bash scripts/site-deploy.sh
   ```
   Cloudflare 上の `anycreative.tech` ゾーンに Worker `hub-portal` と Custom Domain `hub.anycreative.tech`（SSL 証明書含む）が自動構成されます。

2. **リリース合流時に自動デプロイする（GitHub Actions CD）**
   `nightly → main` のリリースが push されると、`.github/workflows/deploy-site.yml`（または手動 `workflow_dispatch`）が自動で本番デプロイします。
   - リポジトリ Settings ＞ Secrets and variables ＞ Actions に以下の 2 件を登録しておきます：
     - `CLOUDFLARE_API_TOKEN`（1Password `CreoMemories/shared-cloudflare` の `cfworker_token`）
     - `CLOUDFLARE_ACCOUNT_ID`（同 `account_id`: `b0a4144e82158f0e42d64a016bf1600c`）
