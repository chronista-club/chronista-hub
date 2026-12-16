/**
 * Server-side frame echo stub (= Phase 2e、 Phase 6b で Rust wire 互換に再構築)。
 *
 * mock bidi stream の server 端を drain し、 受信 `ProtocolMessage` typed frame を
 * Rust server と同じ規則で処理する:
 * - `__channel:{name}` (= request) → channel open probe、 `open_ack` を返す
 *   (= Phase 6c、 Rust `quic.rs::write_channel_ack` と同形)
 * - `request` → handler を呼んで `response` frame を返す
 * - `event` → `receivedEvents` に記録
 *
 * frame layout は `src/channel/frame.ts` の typed frame (= `[4B len][0x00]
 * [UnisonPacket]`) で Rust `quic.rs` と byte 一致する。
 */
import type { BidiStream, Connection } from "../transport/types.js";
import type { ServerIdentity } from "../channel/identity.js";
/** `StreamServerStub` の挙動オプション */
export interface StreamServerStubOptions {
    /**
     * open frame を受けたとき nack (= channel-not-found Error) を返すか
     * (= default: false、 つまり accept して open_ack を返す)。
     */
    rejectOpen?: boolean;
}
/** request → response payload を決める handler */
export type RequestHandler = (method: string, payload: Record<string, unknown>) => Record<string, unknown>;
/** server 側で受信した event frame */
export interface ReceivedEvent {
    method: string;
    payload: Record<string, unknown>;
}
/** 1 本の bidi stream を server として運転する stub */
export declare class StreamServerStub {
    #private;
    private readonly stream;
    private readonly handler;
    readonly receivedEvents: ReceivedEvent[];
    /** open probe で観測した channel 名 (= `__channel:` を剥がした後) */
    openedChannel: string | undefined;
    constructor(stream: BidiStream, handler?: RequestHandler, options?: StreamServerStubOptions);
    /** client へ server-push event を送る */
    pushEvent(method: string, payload: Record<string, unknown>): Promise<void>;
    /** client へ error response を送る (= 指定 request id 宛て) */
    pushError(id: number, method: string, payload: Record<string, unknown>): Promise<void>;
    close(): Promise<void>;
}
/** test 用デフォルト identity (= Rust `ServerIdentity` 形状) */
export declare const TEST_IDENTITY: ServerIdentity;
/**
 * server 側 connection から identity stream を 1 本 open し、 `__identity`
 * frame を送って finish する (= Rust `handle_connection` の identity 送出)。
 */
export declare function sendIdentity(serverConn: Connection, identity?: ServerIdentity): Promise<void>;
//# sourceMappingURL=server_stub.d.ts.map