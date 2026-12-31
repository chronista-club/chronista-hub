// Action: mem_1Cia9FmTvcNxGrjezeosV9

export interface EditorLinkConfig {
  app: string
  url?: string
}

/**
 * 公開サイト (hub.anycreative.tech) の閲覧者ブラウザが loopback (:32000) へ
 * WebSocket 接続を試行しないよう、DEV 環境でのみ Editor Link を有効化する。
 */
export function resolveEditorLinkOptions(
  isDev: boolean,
  protocol?: string,
  host?: string,
): EditorLinkConfig | undefined {
  if (!isDev) return undefined
  if (protocol === 'https:' && host) {
    return {
      app: 'hub-portal',
      url: `wss://${host}/_creo/link`,
    }
  }
  return { app: 'hub-portal' }
}
