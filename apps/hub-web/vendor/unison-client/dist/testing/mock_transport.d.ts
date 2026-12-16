/**
 * In-memory mock transport (= Phase 2e integration test 基盤)。
 *
 * 実 WebTransport なしで channel を E2E 駆動するための `Connection` /
 * `Transport` 実装。 2 endpoint (= client 側 / server 側) を memory pipe で繋ぐ。
 *
 * - `MockConnection.openBidiStream()` → server に paired stream を push
 * - `sendDatagram()` → server 側 datagram queue に enqueue (= 逆も同様)
 * - `events()` → connected を即発火、 `close()` で disconnected を流す
 */
import type { BidiStream, Connection, ConnectionEvent, ConnectOptions, Transport } from "../transport/types.js";
/**
 * 1 本の双方向 stream を 2 endpoint 分 (= client view / server view) 生成。
 *
 * `close()` は real `wrapBidiStream` 同様、 writable を close (= peer に EOF) し、
 * かつ自身の readable を終端する (= reader cancel 相当)。
 */
export declare function makeBidiPair(): {
    client: BidiStream;
    server: BidiStream;
};
/**
 * Memory 上の `Connection` 実装。 `MockConnection.pair()` で client/server 2 個を
 * 同時生成し、 datagram / bidi stream を互いに配送する。
 */
export declare class MockConnection implements Connection {
    #private;
    readonly remoteAddr: string;
    private constructor();
    /** client / server 1 ペアを生成 (= 互いに peer 参照) */
    static pair(): {
        client: MockConnection;
        server: MockConnection;
    };
    openBidiStream(): Promise<BidiStream>;
    /** server 側: peer が open した stream を受け取る (= test helper) */
    acceptStream(): Promise<IteratorResult<BidiStream>>;
    /** `Connection` interface 実装: peer-opened bidi stream を 1 本 accept */
    acceptBidiStream(): Promise<BidiStream | undefined>;
    sendDatagram(payload: Uint8Array): Promise<void>;
    datagrams(): AsyncIterable<Uint8Array>;
    events(): AsyncIterable<ConnectionEvent>;
    close(reason?: string): Promise<void>;
}
/** `MockConnection` を払い出す `Transport` (= `connect()` で client 側を返す) */
export declare class MockTransport implements Transport {
    #private;
    /** 次の `connect()` が払い出す pair を server 側に観測できる形で生成 */
    prepare(): {
        client: MockConnection;
        server: MockConnection;
    };
    connect(_opts: ConnectOptions): Promise<Connection>;
}
//# sourceMappingURL=mock_transport.d.ts.map