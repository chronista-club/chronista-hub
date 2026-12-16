/**
 * Minimal proto3 wire encoder/decoder (= Phase 6b).
 *
 * Rust server の wire format に byte 一致させるための proto3 primitive。
 * `PacketHeader` / `ProtocolMessage` は固定 protocol message (= user schema では
 * ない) のため、 ここで手書き codec を提供する。 buffa (Rust server 側) は標準
 * proto3 implicit-presence で encode する: scalar が zero / bytes が空のとき
 * field を **skip** する。 ここでも同じ規則を厳守する (= byte 一致の要)。
 *
 * 対応 wire type:
 * - 0 (VARINT)  — uint32 / uint64 / enum
 * - 2 (LEN)     — bytes / string
 *
 * field 番号は昇順で encode する (= buffa の生成 encode が field 宣言順 = 昇順)。
 */
/** 可変長 byte buffer (= push only、 最後に 1 本の Uint8Array へ) */
export declare class ProtoWriter {
    #private;
    /** uint32 field (= zero なら skip、 proto3 implicit presence) */
    uint32(fieldNo: number, value: number): void;
    /** uint64 field (= zero なら skip)。 `value` は number か bigint */
    uint64(fieldNo: number, value: number | bigint): void;
    /** enum field (= uint32 と同じ wire、 zero なら skip) */
    enum(fieldNo: number, value: number): void;
    /** bytes field (= 空なら skip) */
    bytes(fieldNo: number, value: Uint8Array): void;
    /** string field (= 空なら skip) */
    string(fieldNo: number, value: string): void;
    /** 蓄積した byte 列を確定する */
    finish(): Uint8Array;
}
/** 1 field の decode 結果 */
interface ProtoField {
    fieldNo: number;
    wireType: number;
    /** VARINT のときの値 */
    varint?: bigint;
    /** LEN のときの byte 列 */
    bytes?: Uint8Array;
}
/**
 * proto3 byte 列を field 単位で読み出す reader。
 *
 * 未知 field は wire type に応じて skip する (= forward compat)。
 */
export declare class ProtoReader {
    #private;
    constructor(buf: Uint8Array);
    /** 残り byte があるか */
    get hasMore(): boolean;
    /** 次の field を 1 個読む (= 無ければ null) */
    next(): ProtoField | null;
}
/** LEN field の byte 列を UTF-8 string へ */
export declare function decodeProtoString(bytes: Uint8Array): string;
export {};
//# sourceMappingURL=proto.d.ts.map