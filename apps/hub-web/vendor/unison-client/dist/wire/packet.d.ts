/**
 * `UnisonPacket` wire layer (= Phase 6b)。
 *
 * Rust `crates/unison-protocol/src/packet/` の `[u32 BE header_len]
 * [buffa PacketHeader][payload bytes]` packet format と byte 一致する。
 *
 * ```text
 * [u32 BE header_len] [buffa-encoded PacketHeader] [payload bytes]
 * ```
 *
 * `payload` は `ProtocolMessage` を encode した buffa バイト列。 Rust 側は
 * payload ≥ 2048 byte で zstd 圧縮するが、 TS client は **常に非圧縮**で送る
 * (= `compressed_length = 0`、 wire-valid)。 受信時に圧縮 packet が来たら
 * 明示 error を投げる (= Phase 6d で zstd decode を入れるまでの正直な signal)。
 */
import { type PacketHeader } from "./packet_header.js";
/** packet header に乗せる任意設定 (= 全 field 既定、 caller が必要分のみ上書き) */
export interface PacketOptions {
    packetType?: number;
    sequenceNumber?: number;
    streamId?: number;
    messageId?: number;
    responseTo?: number;
    correlationId?: Uint8Array;
}
/**
 * `payload` (= encode 済み `ProtocolMessage` バイト列) を 1 本の UnisonPacket
 * バイト列 (= `[u32 BE header_len][PacketHeader][payload]`) へ encode する。
 *
 * 非圧縮固定: `payload_length` に実 size、 `compressed_length = 0`。
 */
export declare function encodePacket(payload: Uint8Array, opts?: PacketOptions): Uint8Array;
/** packet decode 結果 (= header + 解凍済み payload バイト列) */
export interface DecodedPacket {
    header: PacketHeader;
    payload: Uint8Array;
}
/**
 * UnisonPacket バイト列を header + payload に分解する。
 *
 * 圧縮 packet (= `compressed_length > 0` かつ COMPRESSED flag) は現状 reject
 * する (= TS 側に zstd decode が無い、 Phase 6d で対応)。
 */
export declare function decodePacket(bytes: Uint8Array): DecodedPacket;
//# sourceMappingURL=packet.d.ts.map