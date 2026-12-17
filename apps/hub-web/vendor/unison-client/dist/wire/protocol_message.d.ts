/**
 * `ProtocolMessage` proto3 codec (= Phase 6b)。
 *
 * Rust `proto.ProtocolMessage` (= 全 channel が運ぶ wire-level message) と byte
 * 一致する hand-written codec。 `payload` は channel codec (= JSON / proto) が
 * encode した application message のバイト列。
 *
 * field map (proto.ProtocolMessage):
 *   1  uint64       id        (= Request は一意、 Event は 0 可)
 *   2  string       method    (= "Query" / "__channel:control" / "__identity" 等)
 *   3  MessageType  msg_type  (= enum)
 *   4  bytes        payload
 */
/** MessageType enum (= Rust `proto.MessageType` と同じ値) */
export declare const MSG_TYPE_REQUEST = 0;
export declare const MSG_TYPE_RESPONSE = 1;
export declare const MSG_TYPE_EVENT = 2;
export declare const MSG_TYPE_ERROR = 3;
/** MessageType の string 表現 (= 診断用、 SDK API surface) */
export type MessageTypeName = "request" | "response" | "event" | "error";
/** enum 値 → string 名 */
export declare function messageTypeName(v: number): MessageTypeName;
/** string 名 → enum 値 */
export declare function messageTypeValue(name: MessageTypeName): number;
/** `proto.ProtocolMessage` の TS 表現 */
export interface ProtocolMessage {
    /** message ID (= Request は一意、 Event は 0) */
    id: number;
    /** method 名 (= request/event 名、 または `__channel:` / `__identity` route) */
    method: string;
    /** メッセージ種別 */
    msgType: number;
    /** codec が encode した payload バイト列 */
    payload: Uint8Array;
}
/** `ProtocolMessage` を proto3 byte 列へ encode (= field 番号昇順) */
export declare function encodeProtocolMessage(m: ProtocolMessage): Uint8Array;
/** proto3 byte 列から `ProtocolMessage` を decode (= 未設定 field は default) */
export declare function decodeProtocolMessage(bytes: Uint8Array): ProtocolMessage;
//# sourceMappingURL=protocol_message.d.ts.map