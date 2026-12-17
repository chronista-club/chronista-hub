/**
 * ProtoCodec (= Phase 2d) — protobuf wire codec。
 *
 * `@bufbuild/protobuf` の `toBinary` / `fromBinary` を wrap し、 Rust server 側
 * の buffa (= proto3 互換シリアライゼーション) と byte 互換な wire を生成する。
 *
 * buf protobuf v2 は descriptor 駆動 (= `DescMessage` schema が encode/decode の
 * 起点) のため、 codec instance は 1 個の message schema に束縛される。 schema は
 * KDL → TS codegen が出力する proto descriptor で、 channel ごとに供給される
 * (= codegen 拡張、 design §5.2)。
 */
import type { DescMessage, MessageShape } from "@bufbuild/protobuf";
import { type Codec } from "./codec.js";
/**
 * 1 個の proto message schema に束縛された `Codec`。
 *
 * caller は生成コードの `DescMessage` を渡して instance を得る:
 *
 * ```typescript
 * import { MetricUpdateSchema } from "./generated/vp-protocol";
 * const codec = new ProtoCodec(MetricUpdateSchema);
 * ```
 */
export declare class ProtoCodec<Desc extends DescMessage> implements Codec<MessageShape<Desc>> {
    private readonly schema;
    readonly format: "proto";
    /** @param schema codegen 出力の proto message descriptor */
    constructor(schema: Desc);
    encode(value: MessageShape<Desc>): Uint8Array;
    decode(bytes: Uint8Array): MessageShape<Desc>;
}
//# sourceMappingURL=proto_codec.d.ts.map