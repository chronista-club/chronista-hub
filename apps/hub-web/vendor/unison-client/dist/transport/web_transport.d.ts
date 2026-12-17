/**
 * WebTransport adapter (= Phase 2b 実装)。
 *
 * browser native WebTransport を `Transport` / `Connection` 抽象に bridge する。
 * trust mode / cert pinning は `./trust.ts`、 error 型は `./errors.ts` に分離。
 */
import type { BidiStream, Connection, ConnectionEvent, ConnectOptions, Transport, TrustMode } from "./types.js";
/**
 * `URL.hostname` が loopback か。
 *
 * `URL.hostname` は IPv6 を角括弧付きで返す (= `[::1]`) が LOOPBACK_HOSTS は
 * 括弧なし (= `::1`) で保持するため、 比較前に外側の角括弧を剥がして正規化する。
 *
 * @internal transport 間で共有する判定 (= public API ではない)。
 */
export declare function isLoopbackHost(hostname: string): boolean;
/**
 * cert pinning は loopback host にのみ許可する hard gate。
 * 非 loopback への pinning は本番想定の誤用なので throw。
 *
 * @internal export は単体テスト用 (= WebTransport 不在の node 環境では
 * `connect()` 経由でゲートに到達できないため、 gate を直接検証する)。
 */
export declare function enforceTrustGate(url: string, trust: TrustMode | undefined): void;
/** WebTransport-backed Connection の concrete impl */
export declare class WebTransportConnection implements Connection {
    #private;
    /** @internal `connect()` から呼ぶ。 caller は factory を使う。 */
    constructor(url: string, transport: WebTransport);
    /** 接続先 URL (= debug / log 用に expose) */
    get url(): string;
    openBidiStream(): Promise<BidiStream>;
    acceptBidiStream(): Promise<BidiStream | undefined>;
    sendDatagram(payload: Uint8Array): Promise<void>;
    datagrams(): AsyncIterableIterator<Uint8Array>;
    events(): AsyncIterableIterator<ConnectionEvent>;
    close(reason?: string): Promise<void>;
}
/** WebTransport `Transport` 実装 (= SDK default) */
export declare class WebTransportClient implements Transport {
    connect(opts: ConnectOptions): Promise<Connection>;
}
/**
 * WebTransport 接続を確立し `Connection` を返す。
 *
 * - WebTransport 非対応環境では `WebTransportUnsupportedError`。
 * - cert pinning は loopback host に限定 (= 非 loopback で throw)。
 * - `opts.signal` は connection 全体の kill-switch — abort で `connect()` 中断、
 *   確立後は connection + 配下 stream を tear down する。
 */
export declare function connect(url: string, opts?: ConnectOptions): Promise<Connection>;
//# sourceMappingURL=web_transport.d.ts.map