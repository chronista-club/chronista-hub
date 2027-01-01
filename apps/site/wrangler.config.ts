// cf の Wrangler bundler が読む build 設定。worker 設定本体は cloudflare.config.ts。
import { defineWranglerConfig } from 'wrangler/experimental-config'

export default defineWranglerConfig({
  assetsDirectory: './dist',
})
