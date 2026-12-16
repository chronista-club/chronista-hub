/**
 * Phase 2b transport layer の error 階層。
 *
 * boundary error を programmatic に判定可能にする。 全 error は
 * `UnisonTransportError` を継承し、`category` フィールド (Phase 5 / UNS-15) を
 * 持つ。 caller は `if (e.category === "transport")` の形で分岐できる。
 */
import type { ErrorCategory } from "../error/category.js";
/** transport layer error の基底 */
export declare class UnisonTransportError extends Error {
    /** エラー分類 (Rust 側 `unison::ErrorCategory` と値一致) */
    readonly category: ErrorCategory;
    constructor(message: string, category: ErrorCategory, options?: ErrorOptions);
}
/** WebTransport API が実行環境に存在しない (= 非対応 browser / 旧 Node) */
export declare class WebTransportUnsupportedError extends UnisonTransportError {
    constructor();
}
/** WebSocket API が実行環境に存在しない */
export declare class WebSocketUnsupportedError extends UnisonTransportError {
    constructor();
}
/**
 * WebTransport での接続に失敗し、 WebSocket へのフォールバックも失敗した。
 *
 * 2 つの失敗を両方保持する (= どちらの経路がなぜ落ちたかを caller が見られる)。
 * `cause` は最後に試した WebSocket 側の失敗。
 */
export declare class TransportFallbackError extends UnisonTransportError {
    readonly webTransportError: unknown;
    readonly webSocketError: unknown;
    constructor(webTransportError: unknown, webSocketError: unknown);
}
//# sourceMappingURL=errors.d.ts.map