/**
 * Datagram channel wrapper (= Phase 2c)。
 *
 * 共有 datagram path 上の virtual stream。 受信は `DatagramDispatcher` が
 * `channelId` で demux した payload を pull、 送信は `channelId` varint prefix +
 * codec-encoded payload を組み立てて `Connection.sendDatagram` に渡す。
 *
 * Rust `network/datagram_channel.rs` の `DatagramChannel` に対応する TS port。
 */
import type { Codec } from "../codec/codec.js";
import type { Connection } from "../transport/types.js";
import type { DatagramDispatcher } from "./dispatcher.js";
import type { ChannelPayload, DatagramChannel, DatagramChannelMeta, EventName, EventPayload, EventType } from "./types.js";
/**
 * `DatagramChannel` の concrete impl。 `openDatagramChannel(meta)` から構築する
 * (= caller は直接 new せず factory 経由)。
 */
export declare class DatagramChannelImpl<M extends DatagramChannelMeta> implements DatagramChannel<M> {
    #private;
    readonly name: M["name"];
    readonly channelId: M["channelId"];
    /** @internal `openDatagramChannel` から呼ぶ。 */
    constructor(meta: M, connection: Connection, dispatcher: DatagramDispatcher, codec?: Codec<ChannelPayload>);
    events(): AsyncIterableIterator<EventType<M>>;
    sendEvent<N extends EventName<M>>(_name: N, payload: EventPayload<M, N>): Promise<void>;
    close(): Promise<void>;
}
//# sourceMappingURL=datagram_channel.d.ts.map