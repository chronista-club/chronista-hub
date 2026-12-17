/**
 * `PacketHeader` proto3 codec (= Phase 6b)。
 *
 * Rust `crates/unison-protocol/proto/protocol.proto` の `PacketHeader` message
 * (= 固定 protocol message) と byte 一致する hand-written codec。 buffa が出力
 * する proto3 wire (= implicit presence、 zero field skip) を厳守する。
 *
 * field map (proto.PacketHeader):
 *   1  uint32  version
 *   2  uint32  packet_type
 *   3  uint32  flags
 *   4  uint32  payload_length
 *   5  uint32  compressed_length
 *   6  uint64  sequence_number
 *   7  uint64  timestamp
 *   8  uint64  stream_id
 *   9  uint64  message_id
 *   10 uint64  response_to
 *   11 bytes   correlation_id  (= UUID v7 の 16 byte raw、 空なら未設定)
 */
/** プロトコルバージョン (= Rust `UnisonPacketHeader::CURRENT_VERSION`) */
export declare const PACKET_VERSION = 1;
/** PacketType enum (= Rust `PacketType` を u8 cast した値) */
export declare const PACKET_TYPE_DATA = 0;
export declare const PACKET_TYPE_CONTROL = 1;
export declare const PACKET_TYPE_HEARTBEAT = 2;
export declare const PACKET_TYPE_HANDSHAKE = 3;
/** PacketFlags bit (= Rust `PacketFlags`) */
export declare const FLAG_COMPRESSED = 1;
/**
 * `proto.PacketHeader` の TS 表現。
 *
 * 数値 field は number で扱う (= timestamp の ns は 2^53 未満で安全に収まる)。
 * `correlationId` は 16 byte の UUID raw、 未設定なら長さ 0。
 */
export interface PacketHeader {
    version: number;
    packetType: number;
    flags: number;
    payloadLength: number;
    compressedLength: number;
    sequenceNumber: number;
    timestamp: number;
    streamId: number;
    messageId: number;
    responseTo: number;
    correlationId: Uint8Array;
}
/** default 値で `PacketHeader` を作る (= version + packet_type 以外は zero) */
export declare function newPacketHeader(packetType?: number): PacketHeader;
/** `PacketHeader` を proto3 byte 列へ encode (= field 番号昇順) */
export declare function encodePacketHeader(h: PacketHeader): Uint8Array;
/** proto3 byte 列から `PacketHeader` を decode (= 未設定 field は default) */
export declare function decodePacketHeader(bytes: Uint8Array): PacketHeader;
/** compressed フラグが立っているか */
export declare function isCompressed(h: PacketHeader): boolean;
/** payload bytes の実 size (= 圧縮時は compressed_length) */
export declare function actualPayloadSize(h: PacketHeader): number;
//# sourceMappingURL=packet_header.d.ts.map