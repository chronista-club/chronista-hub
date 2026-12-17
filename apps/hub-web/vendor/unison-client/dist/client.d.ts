/**
 * Top-level SDK facade (= Phase 3b)。
 *
 * `connect()` で `Connection` を 1 個確立し、 配下に `DatagramDispatcher` を 1 個
 * 持つ。 caller は `UnisonClient` の `openChannel` / `openDatagramChannel` から
 * channel を開設するだけでよく、 transport / dispatcher の手配線は不要。
 *
 * design `typescript-client-api.md` §4.1 の `UnisonClient` interface 実装。
 */
import type { Codec } from "./codec/codec.js";
import { type ServerIdentity } from "./channel/identity.js";
import type { ChannelMeta, ChannelPayload, DatagramChannel, DatagramChannelMeta, UnisonChannel } from "./channel/types.js";
import type { Connection, ConnectOptions, Transport } from "./transport/types.js";
/**
 * `fallbackWebsocketUrl` 指定時に WebTransport の確立を待つ既定 ms。
 *
 * UDP を遮断する network では QUIC handshake が失敗せず黙って待たされる
 * (= browser の handshake timeout まで数十秒)。 その間を待たずに WebSocket へ
 * 移るための上限。
 */
export declare const DEFAULT_WEBTRANSPORT_TIMEOUT_MS = 3000;
/** `connect()` への入力 (= `ConnectOptions` を SDK レベルに拡張) */
export interface UnisonConnectOptions extends ConnectOptions {
    /**
     * 使用する transport。 省略時は `url` の scheme で選ぶ (= `https://` →
     * WebTransport、 `ws://` / `wss://` → WebSocket Mux)。 指定した場合は
     * フォールバックしない。 test では mock transport を注入する。
     */
    transport?: Transport;
    /**
     * WebTransport が使えないときに接続する WebSocket Mux の URL
     * (= `ws://` / `wss://`)。 `url` が `https://` のときだけ効く。
     *
     * 次のどれかで WebSocket へ自動フォールバックする:
     * - 実行環境に WebTransport が無い (= iOS Safari 等)
     * - WebTransport の確立に失敗した (= UDP 遮断 等)
     * - `webTransportTimeoutMs` 内に確立しなかった
     *
     * 確立した後の失敗 (= `unison.auth` の拒否 等) はフォールバックしない。
     */
    fallbackWebsocketUrl?: string;
    /**
     * `fallbackWebsocketUrl` 指定時、 WebTransport の確立を待つ ms
     * (= default: `DEFAULT_WEBTRANSPORT_TIMEOUT_MS`)。
     */
    webTransportTimeoutMs?: number;
    /** 全 channel 共有の payload codec (= default: JsonCodec、 design §5.1) */
    codec?: Codec<ChannelPayload>;
    /**
     * identity handshake を待つか (= default: true)。 Unison server は接続直後に
     * identity stream を 1 本送る。 `false` にすると connect は handshake を待たず
     * 即 resolve する (= identity 未対応 server / 高速接続向け)。
     */
    awaitIdentity?: boolean;
    /** identity handshake の timeout ms (= default: 5000) */
    identityTimeoutMs?: number;
    /**
     * 接続直後に 1 回提示する credential (= connection-level auth、 v1.4.0)。指定すると
     * identity handshake 後に `unison.auth` で Authenticate し、 拒否 (ok=false) なら
     * connect が throw する。server が `enable_auth` 未設定なら open が reject される。
     * 設計: `design/connection-auth.md` §5.8。
     */
    credential?: Uint8Array;
}
/**
 * 確立済み connection を束ねる SDK facade。 `connect()` で生成する
 * (= caller は直接 new せず factory 経由)。
 */
export declare class UnisonClient {
    #private;
    /** @internal `connect()` から呼ぶ。 */
    constructor(connection: Connection, codec?: Codec<ChannelPayload>, identity?: ServerIdentity);
    /**
     * connect 時に受信した server identity (= 自己紹介)。
     *
     * `awaitIdentity: false` で接続した / handshake が来なかった場合は
     * `undefined`。
     */
    serverIdentity(): ServerIdentity | undefined;
    /** Connection lifecycle event の購読 (= connected / disconnected / error) */
    events(): AsyncIterable<import("./index.js").ConnectionEvent>;
    /**
     * Stream channel を開設 (= bidi stream を 1 本 open、 request/response + event)。
     *
     * open handshake (= `open` frame → server `open_ack`) を行い、 server peer が
     * stream を accept したことを確認してから resolve する。 `openTimeoutMs` 内に
     * accept されなければ reject + stream を tear down する (= no-accept signal)。
     */
    openChannel<M extends ChannelMeta>(meta: M, openTimeoutMs?: number): Promise<UnisonChannel<M>>;
    /** Datagram channel を開設 (= 共有 datagram path、 broadcast event のみ) */
    openDatagramChannel<M extends DatagramChannelMeta>(meta: M): DatagramChannel<M>;
    /**
     * credential を提示して connection を認証する (= connection-level authN、 v1.4.0)。
     *
     * `unison.auth` channel を open して `Authenticate` request を 1 回送り、 server の
     * verifier 結果を待つ。`ok=false` (= 拒否) なら throw。認証成功後は server 側が
     * この connection の principal を立てるので、 以降 open する channel は per-message
     * gate を通過できる。**他 channel を open する前に呼ぶこと** (= 未認証だと principal
     * None で app handler に gate される)。
     *
     * server が `enable_auth` 未設定なら `unison.auth` が未登録で open が reject される。
     * `connect({ credential })` は内部でこれを呼ぶ。設計: `design/connection-auth.md` §5.8。
     */
    authenticate(credential: Uint8Array): Promise<void>;
    /** Connection を閉じる (= dispatcher 停止 + 配下 channel を tear down) */
    disconnect(reason?: string): Promise<void>;
}
/**
 * 実 transport の生成口 (= test で fake を差し込むための継ぎ目)。
 *
 * @internal public API ではない。
 */
export interface TransportFactories {
    /** 実行環境に WebTransport があるか */
    webTransportAvailable(): boolean;
    webTransport(): Transport;
    webSocket(): Transport;
}
/**
 * Unison server に接続し `UnisonClient` を返す。
 *
 * - transport は `url` の scheme で選ぶ (= `https://` → WebTransport、
 *   `ws://` / `wss://` → WebSocket Mux)。 `fallbackWebsocketUrl` を渡すと
 *   WebTransport が使えない環境で WebSocket へ自動フォールバックする。
 * - library は auto-reconnect しない (= caller 責務、 design §4.1)。
 */
export declare function connect(opts: UnisonConnectOptions): Promise<UnisonClient>;
/**
 * `connect` の本体 (= transport の生成口を差し替えられる)。
 *
 * @internal test 用。 caller は `connect` を使う。
 */
export declare function connectWith(opts: UnisonConnectOptions, transports: TransportFactories): Promise<UnisonClient>;
//# sourceMappingURL=client.d.ts.map