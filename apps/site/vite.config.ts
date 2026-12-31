import solid from '@solidjs/vite-plugin'
import { defineConfig } from 'vite'

export default defineConfig({
  base: '/',
  plugins: [solid()],
  server: {
    host: true,
    port: 13620,
    strictPort: true,
    proxy: {
      '/_creo/link': {
        target: 'ws://127.0.0.1:32000',
        ws: true,
        rewrite: () => '/link',
      },
    },
  },
})
