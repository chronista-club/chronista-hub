/**
 * JsonCodec (= Phase 2d) — default wire codec。
 *
 * `JSON.stringify` / `JSON.parse` を `TextEncoder` / `TextDecoder` で
 * Uint8Array に橋渡しする。 Rust 側 `JsonCodec` (= serde_json) と wire 互換。
 *
 * 構造的 codec のため任意のメッセージ型を 1 instance で扱える (= schema 不要)。
 * dev/debug 用途では human-readable な wire を得られるのが利点。
 */
import { type Codec } from "./codec.js";
/**
 * JSON ベースの `Codec`。
 *
 * 全メッセージ型を構造的に扱えるため `JsonCodec.shared` を再利用すればよい
 * (= 状態を持たない)。
 */
export declare class JsonCodec<T = unknown> implements Codec<T> {
    readonly format: "json";
    /** 状態を持たない共有 instance (= 全 channel で再利用可) */
    static readonly shared: JsonCodec<unknown>;
    encode(value: T): Uint8Array;
    decode(bytes: Uint8Array): T;
}
//# sourceMappingURL=json_codec.d.ts.map