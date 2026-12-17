/**
 * WebSocket Mux の wire 仕様 (= frame codec と仕様定数)。
 *
 * WebSocket の Binary メッセージ 1 件 = Mux frame 1 件。 先頭 1 byte が tag:
 *
 * | tag    | 名前          | 形                                  |
 * |--------|---------------|-------------------------------------|
 * | `0x01` | `STREAM_OPEN` | `[0x01, id: u32 BE]`                |
 * | `0x02` | `STREAM_DATA` | `[0x02, id: u32 BE, ...payload]`    |
 * | `0x03` | `STREAM_FIN`  | `[0x03, id: u32 BE]`                |
 * | `0x04` | `STREAM_STOP` | `[0x04, id: u32 BE]`                |
 * | `0x05` | `DATAGRAM`    | `[0x05, ...payload]`                |
 *
 * stream id は RFC 9000 の偶奇に倣い client 開設 = 偶数、 server 開設 = 奇数。
 * Rust `crates/unison-protocol/src/network/websocket.rs` と byte 互換
 * (= 設計: `design/websocket-mux.md`)。
 */
import { UnisonTransportError } from "./errors.js";
/** handshake で合意する subprotocol (= Rust `WEBSOCKET_SUBPROTOCOL`) */
export declare const WEBSOCKET_SUBPROTOCOL = "unison-mux.v1";
/** Mux frame の tag */
export declare const MUX_TAG: {
    readonly OPEN: 1;
    readonly DATA: 2;
    readonly FIN: 3;
    readonly STOP: 4;
    readonly DATAGRAM: 5;
};
/** stream 系 frame の tag */
export type StreamTag = typeof MUX_TAG.OPEN | typeof MUX_TAG.DATA | typeof MUX_TAG.FIN | typeof MUX_TAG.STOP;
/** 受信 frame 1 件の上限 (= header 込み、 Rust `MAX_MUX_FRAME_SIZE`) */
export declare const MAX_MUX_FRAME_SIZE: number;
/** datagram payload の上限 (= Rust `MAX_DATAGRAM_SIZE`) */
export declare const MAX_DATAGRAM_SIZE: number;
/** 送信時に 1 つの `STREAM_DATA` へ詰める payload の上限 */
export declare const MAX_DATA_CHUNK: number;
/**
 * peer が同時に開いておける stream 数 (= 超過分は STOP + FIN で拒否)。
 * Unison raw QUIC の `max_concurrent_bidi_streams` (1000) と同じ。
 */
export declare const MAX_CONCURRENT_PEER_STREAMS = 1000;
/** stream 1 本あたりの未読受信バッファの上限 (= 超えたらその stream を reset) */
export declare const STREAM_RECV_BUFFER_LIMIT: number;
/**
 * 接続全体の未読受信バッファの上限 (= 超えたら接続を閉じる、 Rust と同値)。
 * stream 上限だけだと、 1000 本 × 16 MiB まで溜められてしまう。
 */
export declare const CONNECTION_RECV_BUFFER_LIMIT: number;
/** decode 済みの Mux frame */
export type MuxFrame = {
    type: "open";
    streamId: number;
} | {
    type: "data";
    streamId: number;
    payload: Uint8Array;
} | {
    type: "fin";
    streamId: number;
} | {
    type: "stop";
    streamId: number;
} | {
    type: "datagram";
    payload: Uint8Array;
};
/** peer が Mux の wire 仕様に違反した (= 接続ごと閉じる) */
export declare class MuxProtocolError extends UnisonTransportError {
    constructor(message: string);
}
/** stream 系 frame を組む */
export declare function encodeStreamFrame(tag: StreamTag, streamId: number, payload?: Uint8Array): Uint8Array<ArrayBuffer>;
/** datagram frame を組む */
export declare function encodeDatagramFrame(payload: Uint8Array): Uint8Array<ArrayBuffer>;
/**
 * 受信した Binary メッセージ 1 件を decode する。
 *
 * 空 / 上限超過 / 未知の tag / header 欠け / 余分な byte は `MuxProtocolError`。
 * `payload` は入力の view (= copy しない)。
 */
export declare function decodeMuxFrame(bytes: Uint8Array): MuxFrame;
//# sourceMappingURL=websocket_mux.d.ts.map