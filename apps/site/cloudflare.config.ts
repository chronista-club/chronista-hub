// hub.anycreative.tech — Cloudflare Workers Static Assets 設定 (ドメイン追加購入ゼロ)。
// 事前ビルド: `bun run build` → `dist/` を配信。
import { defineConfig } from 'cf/config'

export default defineConfig({
  accountId: 'b0a4144e82158f0e42d64a016bf1600c',
  worker: {
    name: 'hub-portal',
    compatibilityDate: '2026-08-01',
    domains: ['hub.anycreative.tech'],
    observability: {
      enabled: true,
    },
    assets: {
      notFoundHandling: 'single-page-application',
    },
  },
})
