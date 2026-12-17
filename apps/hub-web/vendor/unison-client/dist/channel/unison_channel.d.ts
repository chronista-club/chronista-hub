/**
 * Stream channel wrapper (= Phase 2c、 Phase 6b で Rust wire 互換に再構築)。
 *
 * QUIC / WebTransport bidi stream 上の request/response + server-pushed event。
 * 内部で 1 本の recv loop を持ち、 受信 `ProtocolMessage` を `msgType` で振り分ける:
 * - `response` / `error` → `id` 対応の pending request を resolve/reject
 * - `event` / `request` → events() の AsyncIterable queue に流す
 *
 * Rust `network/channel.rs` の `UnisonChannel` に対応する TS port。 wire は
 * `frame.ts` の typed frame (= `[4B len][0x00][UnisonPacket]`) で Rust server と
 * byte 一致する。
 *
 * ## channel open
 *
 * stream open 直後に `ProtocolMessage { method: "__channel:{name}",
 * msgType: request }` を 1 本送る (= Rust `client.rs::open_channel` と同形)。
 * Phase 6c 以降、 Rust server は同 stream へ `open_ack` (= method
 * `__channel_ack`、 open request と同 id) を返す。 `waitAccepted` はこの ack を
 * await し、 Response なら resolve / Error (= channel-not-found) なら reject /
 * timeout なら reject する (= optimistic-resolve を廃止)。
 */
import type { Codec } from "../codec/codec.js";
import type { BidiStream } from "../transport/types.js";
import type { ChannelMeta, ChannelPayload, EventName, EventPayload, EventType, RequestName, RequestType, ResponseType, UnisonChannel } from "./types.js";
/** channel open handshake のデフォルト timeout (= 後方互換のため引数に残す) */
export declare const DEFAULT_OPEN_TIMEOUT_MS = 5000;
/**
 * `UnisonChannel` の concrete impl。 `openChannel(meta)` から構築する
 * (= caller は直接 new せず factory 経由)。
 */
export declare class UnisonChannelImpl<M extends ChannelMeta> implements UnisonChannel<M> {
    #private;
    readonly name: M["name"];
    /** @internal `openChannel` から呼ぶ。 */
    constructor(meta: M, stream: BidiStream, codec?: Codec<ChannelPayload>);
    /**
     * @internal `openChannel` から呼ぶ。 `__channel:{name}` open frame を送り、
     * server の `open_ack` を await する (= Phase 6c、 real accept signal)。
     *
     * server は同 stream へ open request と同 id の `__channel_ack` frame を返す:
     * - Response → accept、 resolve する
     * - Error → nack (= channel-not-found 等)、 reject する
     *
     * `timeoutMs` 内に ack が来なければ reject する。 send 自体が失敗 / accept
     * 前に stream が終端した場合も no-accept として reject する。
     */
    waitAccepted(timeoutMs?: number): Promise<void>;
    request<N extends RequestName<M>>(name: N, payload: RequestType<M, N>): Promise<ResponseType<M, N>>;
    events(): AsyncIterableIterator<EventType<M>>;
    sendEvent<N extends EventName<M>>(name: N, payload: EventPayload<M, N>): Promise<void>;
    close(): Promise<void>;
}
//# sourceMappingURL=unison_channel.d.ts.map