/**
 * Identity handshake — server 自己紹介の受信 (= Phase 6b)。
 *
 * Unison server は接続直後に bidi stream を 1 本 open し、 そこへ
 * `__identity` の `ProtocolMessage` (= msgType event、 payload は JSON 化した
 * `ServerIdentity`) を 1 本送って stream を finish する
 * (= Rust `quic.rs::handle_connection` の identity 送出ロジック)。
 *
 * TS client は `connect()` 時にこの stream を accept し identity を読む。
 */
import type { BidiStream, Connection } from "../transport/types.js";
/** identity handshake のデフォルト timeout */
export declare const DEFAULT_IDENTITY_TIMEOUT_MS = 5000;
/** channel の方向 (= Rust `ChannelDirection`、 snake_case) */
export type ChannelDirection = "server_to_client" | "client_to_server" | "bidirectional";
/** channel の状態 (= Rust `ChannelStatus`、 snake_case) */
export type ChannelStatus = "available" | "busy" | "unavailable";
/** server が advertise する 1 channel の情報 (= Rust `ChannelInfo`) */
export interface ChannelInfo {
    name: string;
    direction: ChannelDirection;
    lifetime: string;
    status: ChannelStatus;
}
/** server の自己紹介情報 (= Rust `ServerIdentity`) */
export interface ServerIdentity {
    name: string;
    version: string;
    namespace: string;
    channels: ChannelInfo[];
    metadata: unknown;
}
/**
 * 1 本の identity stream を drain して `ServerIdentity` を返す。
 *
 * stream の最初の PROTOCOL frame を読み、 `__identity` method なら payload を
 * JSON parse する。 frame が無い / method 不一致なら reject。
 */
export declare function readIdentity(stream: BidiStream): Promise<ServerIdentity>;
/**
 * connection が server から identity stream を受けるのを待ち、 `ServerIdentity`
 * を返す。 `timeoutMs` 内に来なければ reject する。
 *
 * `connect()` の中で 1 回だけ呼ぶ (= identity stream は接続あたり 1 本)。
 */
export declare function performIdentityHandshake(connection: Connection, timeoutMs?: number): Promise<ServerIdentity>;
//# sourceMappingURL=identity.d.ts.map