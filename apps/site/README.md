# Chronista Hub Product Portal (`hub.anycreative.tech`)

`Chronista Hub` の公開製品ポータル（LP・使い方ガイド・App Store 審査用プライバシーポリシー / サポート）です。実稼働する Web ロビー本体（`https://hub.chronista.club` / `apps/hub-web`）とは役割を分離し、Cloudflare Workers Static Assets（`hub-portal`）で独立配信します。

## コマンド

```bash
# ローカル開発サーバー (http://127.0.0.1:13620)
cd apps/site && bun run dev

# 単体テスト・型検査・ビルド・cf deploy --dry-run の一括検証
bash scripts/site-check.sh

# 本番 https://hub.anycreative.tech へデプロイ
bash scripts/site-deploy.sh
```

コンテンツとダウンロード / ストア定数の編集は `src/content/hub.ts` 1 ファイルで完結します。詳細は [`docs/design/10-product-portal.md`](../../docs/design/10-product-portal.md) と [`docs/guide/08-product-portal.md`](../../docs/guide/08-product-portal.md) を参照してください。
