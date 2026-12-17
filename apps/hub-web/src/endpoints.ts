import type { UnisonConfig } from "./config";

export interface UnisonEndpoints {
  url: string;
  fallbackWebsocketUrl?: string;
}

/**
 * WebTransport の URL があればそれを優先し、同じホストの `/unison`（WebSocket Mux）へ落ちる。
 * 平文 `ws://` は SDK 側で loopback に限られる（本番は https ページなので `wss://`）。
 */
export function unisonEndpoints(
  unison: UnisonConfig,
  loc: { protocol: string; host: string },
): UnisonEndpoints {
  const scheme = loc.protocol === "https:" ? "wss:" : "ws:";
  const ws = `${scheme}//${loc.host}${unison.websocketPath}`;
  return unison.webTransportUrl ? { url: unison.webTransportUrl, fallbackWebsocketUrl: ws } : { url: ws };
}
