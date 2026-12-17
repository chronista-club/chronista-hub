/**
 * WebSocket Mux adapter — WebTransport が使えない環境向けの `Transport` 実装。
 *
 * 1 本の WebSocket の上に「双方向 stream + datagram」を多重化し、
 * `WebTransportConnection` と同じ `Connection` 抽象として見せる。 channel /
 * dispatcher 層は transport の違いを意識しない。
 *
 * wire 仕様は `./websocket_mux.ts` (= Rust `network/websocket.rs` と byte 互換)。
 * 設計: `design/websocket-mux.md`。
 */
import type { BidiStream, Connection, ConnectionEvent, ConnectOptions, Transport } from "./types.js";
/** stream が connection に求める操作 (= 循環参照を避けるための狭い面) */
interface MuxHost {
    /** 接続が閉じていれば、 その理由 */
    readonly closedError: Error | undefined;
    sendFrame(frame: Uint8Array<ArrayBuffer>): void;
    /** 制御 frame 用: 送れなくても throw しない (= 接続が閉じかけているなら届かなくてよい) */
    trySendFrame(frame: Uint8Array<ArrayBuffer>): void;
    waitForDrain(): Promise<void>;
    release(stream: MuxStream): void;
    /**
     * 接続全体の未読 byte 数を `delta` だけ増減する。 増やした結果が
     * `CONNECTION_RECV_BUFFER_LIMIT` を超えたら `MuxProtocolError` を投げる
     * (= 受信処理の catch で接続ごと閉じられる)。
     */
    accountReceived(delta: number): void;
}
/** Mux 上の 1 本の双方向 stream */
declare class MuxStream {
    #private;
    readonly id: number;
    readonly peerOpened: boolean;
    readonly bidi: BidiStream;
    constructor(id: number, peerOpened: boolean, host: MuxHost);
    /** 送信を終える (= 冪等、 peer へ FIN) */
    finishSending(): void;
    /**
     * 受信をやめる (= 冪等、 FIN 前なら peer へ STOP)。
     *
     * 未読は破棄し、 lock 中の reader にはエラーを返す (= EOF と区別できる。
     * Rust 側の `stop()` 後の read と同じ振る舞い)。
     */
    stopReceiving(): void;
    onData(payload: Uint8Array): void;
    onFin(): void;
    onStop(): void;
    onConnectionClosed(error: Error): void;
}
/** WebSocket Mux 上の `Connection` 実装 */
export declare class WebSocketConnection implements Connection, MuxHost {
    #private;
    /** @internal `connect()` から呼ぶ。 caller は factory を使う。 */
    constructor(url: string, ws: WebSocket);
    /** 接続先 URL (= debug / log 用に expose) */
    get url(): string;
    /** @internal */
    get closedError(): Error | undefined;
    /** @internal */
    sendFrame(frame: Uint8Array<ArrayBuffer>): void;
    /** @internal */
    trySendFrame(frame: Uint8Array<ArrayBuffer>): void;
    /** @internal */
    waitForDrain(): Promise<void>;
    /** @internal */
    accountReceived(delta: number): void;
    /** @internal */
    release(stream: MuxStream): void;
    openBidiStream(): Promise<BidiStream>;
    acceptBidiStream(): Promise<BidiStream | undefined>;
    sendDatagram(payload: Uint8Array): Promise<void>;
    datagrams(): AsyncIterableIterator<Uint8Array>;
    events(): AsyncIterableIterator<ConnectionEvent>;
    close(reason?: string): Promise<void>;
}
/** WebSocket Mux の `Transport` 実装 */
export declare class WebSocketTransport implements Transport {
    connect(opts: ConnectOptions): Promise<Connection>;
}
/**
 * WebSocket Mux 接続を確立し `Connection` を返す。
 *
 * - WebSocket 非対応環境では `WebSocketUnsupportedError`。
 * - subprotocol `unison-mux.v1` に server が合意しなければ reject。
 * - `opts.trust` の cert pinning は WebSocket では使えない (= browser の
 *   WebSocket API に相当機能が無い)。 `wss://` は常に system CA で検証される。
 * - `opts.signal` は connection 全体の kill-switch (= WebTransport と同じ)。
 */
export declare function connect(url: string, opts?: ConnectOptions): Promise<Connection>;
export {};
//# sourceMappingURL=websocket_transport.d.ts.map