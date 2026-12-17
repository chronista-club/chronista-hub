/**
 * Channel stream の wire frame (= Phase 6b、 Rust server と byte 一致)。
 *
 * `UnisonChannel` (= QUIC / WebTransport bidi stream) を流れる typed frame の
 * encode/decode。 Rust `crates/unison-protocol/src/network/quic.rs` の
 * `read_typed_frame` / `write_typed_frame` と完全一致する layout:
 *
 * ```text
 * [4B BE total_len] [1B frame_type] [payload]
 * ```
 *
 * - `total_len` = frame_type (1B) + payload の合計
 * - `frame_type` = 0x00 PROTOCOL (= UnisonPacket) / 0x01 RAW (= 生 bytes)
 * - PROTOCOL frame の payload = UnisonPacket バイト列
 *   (= `[u32 BE header_len][buffa PacketHeader][buffa ProtocolMessage]`)
 *
 * 旧 Phase 2c の `[4B len][2B hdrLen][JSON header][payload]` 自家製 frame は
 * 廃止 (= Rust server と通信不能だった)。
 */
import { type PacketOptions } from "../wire/packet.js";
import { type ProtocolMessage } from "../wire/protocol_message.js";
/** frame type tag (= Rust `FRAME_TYPE_*`) */
export declare const FRAME_TYPE_PROTOCOL = 0;
export declare const FRAME_TYPE_RAW = 1;
/**
 * `ProtocolMessage` を 1 本の PROTOCOL typed frame へ encode する。
 *
 * layout: `[4B total_len][0x00][UnisonPacket]`。 `UnisonPacket` の中身は
 * `[u32 header_len][PacketHeader][ProtocolMessage]`。
 */
export declare function encodeProtocolFrame(message: ProtocolMessage, packetOpts?: PacketOptions): Uint8Array;
/** 生 byte 列を 1 本の RAW typed frame へ encode する (= `[4B len][0x01][data]`) */
export declare function encodeRawFrame(data: Uint8Array): Uint8Array;
/** typed frame の decode 結果 */
export type DecodedFrame = {
    type: "protocol";
    message: ProtocolMessage;
} | {
    type: "raw";
    data: Uint8Array;
};
/**
 * 1 本の typed frame body (= 4B length prefix を剥がした後の `[1B type][payload]`)
 * を decode する。
 */
export declare function decodeTypedFrame(body: Uint8Array): DecodedFrame;
/**
 * `ReadableStream<Uint8Array>` から typed frame body (= `[1B type][payload]`) を
 * 1 本ずつ取り出す async generator。 byte 跨ぎ chunk を内部 buffer で結合する。
 */
export declare function readFrames(readable: ReadableStream<Uint8Array>): AsyncGenerator<Uint8Array>;
//# sourceMappingURL=frame.d.ts.map