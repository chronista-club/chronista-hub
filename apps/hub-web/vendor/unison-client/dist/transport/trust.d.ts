/**
 * TrustMode → WebTransportOptions の変換 (= Phase 2b)。
 *
 * browser WebTransport の trust path は 2 つだけ — 標準 CA 検証 ("system") と
 * cert hash pinning ({certHash})。 後者は `serverCertificateHashes` に対応する。
 */
import type { TrustMode } from "./types.js";
/** TrustMode を WebTransport コンストラクタの options に変換する */
export declare function buildWebTransportOptions(trust: TrustMode | undefined): WebTransportOptions;
//# sourceMappingURL=trust.d.ts.map