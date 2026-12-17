/**
 * LEB128 varint (= Phase 2c)。
 *
 * datagram channel の `channel_id` prefix encoding。 Rust 側
 * `network/datagram_channel.rs` の `encode_varint` / `decode_varint` と wire 互換。
 * proto3 と同じ unsigned LEB128。
 */
/** u64 を表す varint の最大 byte 数 (= LEB128 で 64 bit) */
export declare const VARINT_MAX_LEN = 10;
/** `value` を LEB128 varint として encode (= 非負整数のみ) */
export declare function encodeVarint(value: number): Uint8Array;
/**
 * `bytes` 先頭から varint を読み `{ value, consumed }` を返す。
 * malformed (= 10 byte 超え / premature EOF) は `null` (= caller が drop)。
 */
export declare function decodeVarint(bytes: Uint8Array): {
    value: number;
    consumed: number;
} | null;
//# sourceMappingURL=varint.d.ts.map