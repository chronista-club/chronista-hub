import { A as L, J as se, k as D, c as nt, r as Lt, h as Ft, d as ie, M as rt, b as oe, C as st } from "./frame-B0ngP3cY.js";
import { F as Gn, a as Hn, P as Yn, e as zn, f as qn, g as Zn, i as Jn, j as Qn, l as tr, m as er, n as nr, o as rr, p as sr } from "./frame-B0ngP3cY.js";
const Vn = [
  "transport",
  "protocol",
  "application",
  "resource"
];
class w extends Error {
  /** エラー分類 (Rust 側 `unison::ErrorCategory` と値一致) */
  category;
  constructor(t, n, r) {
    super(t, r), this.name = new.target.name, this.category = n;
  }
}
class ae extends w {
  constructor() {
    super("WebTransport is not available in this environment", "transport");
  }
}
class ce extends w {
  constructor() {
    super("WebSocket is not available in this environment", "transport");
  }
}
class ue extends w {
  webTransportError;
  webSocketError;
  constructor(t, n) {
    super(
      `WebTransport failed (${it(t)}) and the WebSocket fallback failed too (${it(n)})`,
      "transport",
      { cause: n }
    ), this.webTransportError = t, this.webSocketError = n;
  }
}
function it(e) {
  return e instanceof Error ? e.message : String(e);
}
const ot = 64;
function he(e) {
  if (e.length !== ot)
    throw new Error(
      `certHash must be ${ot} hex chars (SHA-256); got ${e.length}`
    );
  if (!/^[0-9a-fA-F]+$/.test(e))
    throw new Error("certHash contains non-hex characters");
  const t = new Uint8Array(e.length / 2);
  for (let n = 0; n < t.length; n++)
    t[n] = Number.parseInt(e.slice(n * 2, n * 2 + 2), 16);
  return t;
}
function fe(e) {
  return e === void 0 || e === "system" ? {} : {
    serverCertificateHashes: [
      { algorithm: "sha-256", value: he(e.certHash) }
    ]
  };
}
const de = /* @__PURE__ */ new Set(["localhost", "127.0.0.1", "::1"]);
function Ot(e) {
  return de.has(e.replace(/^\[|\]$/g, ""));
}
function le(e, t) {
  if (t === void 0 || t === "system") return;
  let n;
  try {
    n = new URL(e).hostname;
  } catch {
    throw new Error(`invalid connection URL: ${e}`);
  }
  if (!Ot(n))
    throw new Error(
      `cert pinning (skip-verify) is restricted to localhost; got host "${n}"`
    );
}
function at(e) {
  return {
    readable: e.readable,
    writable: e.writable,
    async close() {
      await Promise.allSettled([
        e.readable.cancel(),
        e.writable.close()
      ]);
    }
  };
}
class me {
  #t;
  #n;
  /** events() の購読者へ流す sink 群 (= 終端 event 待ち) */
  #r = /* @__PURE__ */ new Set();
  /** 確定した終端 event (= 後発購読者へ即時 replay) */
  #e;
  /** server-opened bidi stream を 1 本ずつ取り出す reader (= lazy) */
  #s;
  /** @internal `connect()` から呼ぶ。 caller は factory を使う。 */
  constructor(t, n) {
    this.#t = t, this.#n = n, n.closed.then(() => this.#o({ type: "disconnected", reason: "closed" })).catch((r) => {
      this.#o({
        type: "error",
        error: r instanceof Error ? r : new Error(String(r))
      });
    });
  }
  /** 接続先 URL (= debug / log 用に expose) */
  get url() {
    return this.#t;
  }
  #o(t) {
    if (this.#e === void 0) {
      this.#e = t;
      for (const n of this.#r) n(t);
      this.#r.clear();
    }
  }
  async openBidiStream() {
    const t = await this.#n.createBidirectionalStream();
    return at(t);
  }
  async acceptBidiStream() {
    this.#s === void 0 && (this.#s = this.#n.incomingBidirectionalStreams.getReader());
    const { value: t, done: n } = await this.#s.read();
    if (!(n || t === void 0))
      return at(t);
  }
  async sendDatagram(t) {
    const n = this.#n.datagrams, r = n.maxDatagramSize;
    if (t.byteLength > r)
      throw new Error(
        `datagram of ${t.byteLength} bytes exceeds max size ${r}`
      );
    const s = n.writable.getWriter();
    try {
      await s.write(t);
    } finally {
      s.releaseLock();
    }
  }
  async *datagrams() {
    const t = this.#n.datagrams.readable.getReader();
    try {
      for (; ; ) {
        const { value: n, done: r } = await t.read();
        if (r) return;
        n !== void 0 && (yield n);
      }
    } finally {
      t.releaseLock();
    }
  }
  async *events() {
    if (this.#e !== void 0) {
      yield this.#e;
      return;
    }
    if (yield { type: "connected", remoteAddr: this.#t }, this.#e !== void 0) {
      yield this.#e;
      return;
    }
    yield await new Promise((n) => {
      this.#r.add(n);
    });
  }
  async close(t) {
    this.#e === void 0 && (this.#n.close(t !== void 0 ? { reason: t } : void 0), this.#o({ type: "disconnected", reason: t ?? "closed by client" }));
  }
}
class we {
  connect(t) {
    return pe(t.url, t);
  }
}
async function pe(e, t = { url: e }) {
  if (typeof WebTransport > "u")
    throw new ae();
  const { signal: n } = t;
  n?.throwIfAborted(), le(e, t.trust);
  const r = new WebTransport(e, fe(t.trust)), s = () => r.close();
  n?.addEventListener("abort", s, { once: !0 });
  try {
    await r.ready;
  } catch (i) {
    throw n?.removeEventListener("abort", s), n?.aborted === !0 && n.throwIfAborted(), i instanceof Error ? i : new Error(`WebTransport connect failed: ${String(i)}`);
  }
  return n?.aborted === !0 && (r.close(), n.throwIfAborted()), new me(e, r);
}
const B = "unison-mux.v1", l = {
  OPEN: 1,
  DATA: 2,
  FIN: 3,
  STOP: 4,
  DATAGRAM: 5
}, ct = 1024 * 1024, M = 64 * 1024, ut = 64 * 1024, be = 1e3, ge = 16 * 1024 * 1024, ht = 64 * 1024 * 1024, g = 5;
class m extends w {
  constructor(t) {
    super(`websocket mux protocol violation: ${t}`, "protocol");
  }
}
function b(e, t, n) {
  const r = n?.byteLength ?? 0, s = new Uint8Array(g + r);
  return s[0] = e, new DataView(s.buffer).setUint32(1, t, !1), n !== void 0 && s.set(n, g), s;
}
function ye(e) {
  const t = new Uint8Array(1 + e.byteLength);
  return t[0] = l.DATAGRAM, t.set(e, 1), t;
}
function Ee(e) {
  if (e.byteLength === 0) throw new m("empty frame");
  if (e.byteLength > ct)
    throw new m(
      `frame of ${e.byteLength} bytes exceeds the ${ct} byte limit`
    );
  const t = e[0];
  if (t === l.DATAGRAM)
    return { type: "datagram", payload: e.subarray(1) };
  const n = `0x${t.toString(16).padStart(2, "0")}`;
  if (t < l.OPEN || t > l.STOP)
    throw new m(`unknown frame tag ${n}`);
  if (e.byteLength < g)
    throw new m(`truncated frame (tag ${n})`);
  const r = new DataView(
    e.buffer,
    e.byteOffset,
    e.byteLength
  ).getUint32(1, !1);
  if (t === l.DATA)
    return { type: "data", streamId: r, payload: e.subarray(g) };
  if (e.byteLength !== g)
    throw new m(
      `tag ${n} must be exactly ${g} bytes`
    );
  switch (t) {
    case l.OPEN:
      return { type: "open", streamId: r };
    case l.FIN:
      return { type: "fin", streamId: r };
    default:
      return { type: "stop", streamId: r };
  }
}
const ke = 1, Ie = 1e3, Ut = 4002, Te = 123, ft = 1024 * 1024, Ne = 4, Se = 256;
class dt {
  id;
  peerOpened;
  bidi;
  #t;
  #n;
  /**
   * 未読の受信データ。 ReadableStream の内部キューには溜めず (= highWaterMark 0)、
   * reader が読みに来た分だけ渡す。 こうすると未読 byte 数を正確に数えられ、
   * stream / 接続の上限と、 読んだ分の予算の返却が byte 単位で合う。
   */
  #r = [];
  #e = 0;
  /** reader が読みに来ていて、 まだ渡せていない */
  #s = !1;
  /** peer の FIN を受けた (= 未読を渡し切ったら EOF) */
  #o = !1;
  /** 受信側が終わった (= FIN 受信 / 自分で停止 / reset / 接続断) */
  #a = !1;
  /** 送信側が終わった (= FIN 送信 / peer の STOP / 接続断) */
  #c = !1;
  #u = !1;
  constructor(t, n, r) {
    this.id = t, this.peerOpened = n, this.#t = r;
    const s = new ReadableStream(
      {
        start: (a) => {
          this.#n = a;
        },
        pull: () => {
          this.#s = !0, this.#i();
        },
        cancel: () => {
          this.#f(), this.stopReceiving();
        }
      },
      { highWaterMark: 0 }
    ), i = new WritableStream({
      write: (a) => this.#l(a),
      close: () => this.finishSending(),
      abort: () => this.finishSending()
    });
    this.bidi = {
      readable: s,
      writable: i,
      close: async () => {
        this.stopReceiving(), this.finishSending(), await Promise.allSettled([s.cancel(), i.close()]);
      }
    };
  }
  async #l(t) {
    for (let n = 0; n < t.byteLength; n += ut)
      await this.#t.waitForDrain(), this.#h(), this.#t.sendFrame(
        b(
          l.DATA,
          this.id,
          t.subarray(n, n + ut)
        )
      );
  }
  #h() {
    const t = this.#t.closedError;
    if (t !== void 0) throw t;
    if (this.#u)
      throw new Error(`websocket mux stream ${this.id} was stopped by peer`);
    if (this.#c)
      throw new Error(`websocket mux stream ${this.id} is already finished`);
  }
  /** 送信を終える (= 冪等、 peer へ FIN) */
  finishSending() {
    this.#c || (this.#c = !0, !this.#u && this.#t.closedError === void 0 && this.#t.trySendFrame(b(l.FIN, this.id)), this.#d());
  }
  /**
   * 受信をやめる (= 冪等、 FIN 前なら peer へ STOP)。
   *
   * 未読は破棄し、 lock 中の reader にはエラーを返す (= EOF と区別できる。
   * Rust 側の `stop()` 後の read と同じ振る舞い)。
   */
  stopReceiving() {
    if (!this.#a) {
      this.#a = !0, this.#f(), this.#t.closedError === void 0 && this.#t.trySendFrame(b(l.STOP, this.id));
      try {
        this.#n.error(
          new Error(`websocket mux stream ${this.id} was stopped locally`)
        );
      } catch {
      }
      this.#d();
    }
  }
  // ── peer からの frame ──
  onData(t) {
    if (!(this.#a || t.byteLength === 0)) {
      if (this.#e + t.byteLength > ge) {
        this.#a = !0, this.#f(), this.#n.error(
          new Error(
            `websocket mux stream ${this.id} reset: receive buffer limit exceeded`
          )
        ), this.#t.trySendFrame(b(l.STOP, this.id)), this.#d();
        return;
      }
      this.#r.push(t), this.#e += t.byteLength, this.#t.accountReceived(t.byteLength), this.#i();
    }
  }
  onFin() {
    this.#a || (this.#a = !0, this.#o = !0, this.#i(), this.#d());
  }
  /** reader が待っていれば、 未読の先頭 1 件 (無ければ FIN 後の EOF) を渡す */
  #i() {
    if (!this.#s) return;
    const t = this.#r.shift();
    if (t !== void 0) {
      this.#s = !1, this.#e -= t.byteLength, this.#t.accountReceived(-t.byteLength), this.#n.enqueue(t);
      return;
    }
    this.#o && (this.#s = !1, this.#n.close());
  }
  /** 未読を捨て、 接続全体の予算へ返す */
  #f() {
    this.#e > 0 && this.#t.accountReceived(-this.#e), this.#r.length = 0, this.#e = 0;
  }
  onStop() {
    this.#u = !0, this.#c = !0, this.#d();
  }
  onConnectionClosed(t) {
    this.#c = !0, !this.#a && (this.#a = !0, this.#f(), this.#n.error(t));
  }
  #d() {
    this.#a && this.#c && this.#t.release(this);
  }
}
class Ae {
  #t;
  #n;
  /** frame の振り分け先 (= 両方向とも終わった stream は消す) */
  #r = /* @__PURE__ */ new Map();
  /** 次に自分が開く id (= client は偶数) */
  #e = 0;
  /** server が次に開いてよい最小の id (= 奇数、 単調増加の検査用) */
  #s = 1;
  #o = 0;
  /** 全 stream の未読受信 byte 数 (= `CONNECTION_RECV_BUFFER_LIMIT` で打ち切る) */
  #a = 0;
  #c = new L();
  #u = new L();
  #l = /* @__PURE__ */ new Set();
  #h;
  #i;
  #f = !1;
  /** @internal `connect()` から呼ぶ。 caller は factory を使う。 */
  constructor(t, n) {
    this.#t = t, this.#n = n, n.addEventListener("message", (r) => this.#d(r)), n.addEventListener("error", () => {
      this.#f = !0;
    }), n.addEventListener("close", (r) => {
      const s = r.reason !== "" ? r.reason : `code ${r.code}`;
      if (r.wasClean && !this.#f)
        this.#m(
          { type: "disconnected", reason: s },
          new Error(`websocket closed by peer (${s})`)
        );
      else {
        const i = new w(
          `websocket closed abnormally (${s})`,
          "transport"
        );
        this.#m({ type: "error", error: i }, i);
      }
    });
  }
  /** 接続先 URL (= debug / log 用に expose) */
  get url() {
    return this.#t;
  }
  // ── MuxHost ──
  /** @internal */
  get closedError() {
    return this.#i;
  }
  /** @internal */
  sendFrame(t) {
    if (this.#i !== void 0) throw this.#i;
    if (this.#n.readyState !== ke)
      throw new w("websocket is not open", "transport");
    this.#n.send(t);
  }
  /** @internal */
  trySendFrame(t) {
    try {
      this.sendFrame(t);
    } catch {
    }
  }
  /** @internal */
  async waitForDrain() {
    for (; this.#n.bufferedAmount > ft; ) {
      if (this.#i !== void 0) throw this.#i;
      await new Promise((t) => setTimeout(t, Ne));
    }
  }
  /** @internal */
  accountReceived(t) {
    if (this.#a += t, t > 0 && this.#a > ht)
      throw new m(
        `connection receive buffer exceeded ${ht} bytes`
      );
  }
  /** @internal */
  release(t) {
    this.#r.get(t.id) === t && (this.#r.delete(t.id), t.peerOpened && this.#o--);
  }
  // ── 受信 frame の処理 ──
  #d(t) {
    if (this.#i === void 0)
      try {
        if (!(t.data instanceof ArrayBuffer))
          throw new m(
            "text messages are not part of the protocol"
          );
        this.#w(new Uint8Array(t.data));
      } catch (n) {
        this.#g(
          n instanceof m ? n : new m(String(n))
        );
      }
  }
  #w(t) {
    const n = Ee(t);
    switch (n.type) {
      case "datagram":
        n.payload.byteLength <= M && this.#u.size < Se && this.#u.push(n.payload);
        return;
      case "open":
        this.#b(n.streamId);
        return;
      case "data":
        this.#p(n.streamId)?.onData(n.payload);
        return;
      case "fin":
        this.#p(n.streamId)?.onFin();
        return;
      case "stop":
        this.#p(n.streamId)?.onStop();
        return;
    }
  }
  #b(t) {
    if (t % 2 !== 1)
      throw new m(
        `server opened stream ${t} with an even (client) id`
      );
    if (t < this.#s)
      throw new m(`server reused or reordered stream id ${t}`);
    if (this.#s = t + 2, this.#o >= be) {
      this.trySendFrame(b(l.STOP, t)), this.trySendFrame(b(l.FIN, t));
      return;
    }
    const n = new dt(t, !0, this);
    this.#r.set(t, n), this.#o++, this.#c.push(n.bidi);
  }
  /**
   * frame の宛先 stream。 終わった stream への遅着なら `undefined` (= 無視)、
   * 一度も開かれていない id なら protocol violation。
   */
  #p(t) {
    const n = this.#r.get(t);
    if (n !== void 0) return n;
    if (!(t % 2 === 1 ? t < this.#s : t < this.#e))
      throw new m(`frame for never-opened stream ${t}`);
  }
  #g(t) {
    try {
      this.#n.close(Ut, "unison mux protocol violation");
    } catch {
    }
    this.#m({ type: "error", error: t }, t);
  }
  /** 接続の終端処理 (= 1 回だけ)。 全 stream と待機を解き、 終端 event を流す */
  #m(t, n) {
    if (this.#i === void 0) {
      this.#i = n;
      for (const r of this.#r.values())
        r.onConnectionClosed(n);
      for (this.#r.clear(); this.#c.size > 0; ) this.#c.next();
      this.#c.end(), this.#u.end(), this.#h = t;
      for (const r of this.#l) r(t);
      this.#l.clear();
    }
  }
  // ── Connection ──
  async openBidiStream() {
    if (this.#i !== void 0) throw this.#i;
    const t = this.#e;
    if (t > 4294967295)
      throw new w(
        "websocket mux stream ids exhausted",
        "resource"
      );
    this.#e += 2;
    const n = new dt(t, !1, this);
    return this.#r.set(t, n), this.sendFrame(b(l.OPEN, t)), n.bidi;
  }
  async acceptBidiStream() {
    const { value: t, done: n } = await this.#c.next();
    return n ? void 0 : t;
  }
  async sendDatagram(t) {
    if (t.byteLength > M)
      throw new Error(
        `datagram of ${t.byteLength} bytes exceeds max size ${M}`
      );
    if (this.#i !== void 0) throw this.#i;
    this.#n.bufferedAmount > ft || this.sendFrame(ye(t));
  }
  async *datagrams() {
    for (; ; ) {
      const { value: t, done: n } = await this.#u.next();
      if (n) return;
      yield t;
    }
  }
  async *events() {
    if (this.#h !== void 0) {
      yield this.#h;
      return;
    }
    if (yield { type: "connected", remoteAddr: this.#t }, this.#h !== void 0) {
      yield this.#h;
      return;
    }
    yield await new Promise((n) => {
      this.#l.add(n);
    });
  }
  async close(t) {
    if (this.#i === void 0) {
      try {
        this.#n.close(Ie, _e(t ?? ""));
      } catch {
      }
      this.#m(
        { type: "disconnected", reason: t ?? "closed by client" },
        new w("connection closed by client", "transport")
      );
    }
  }
}
function _e(e) {
  return new TextEncoder().encode(e).byteLength <= Te ? e : "";
}
function Le(e) {
  let t;
  try {
    t = new URL(e);
  } catch {
    throw new Error(`invalid connection URL: ${e}`);
  }
  if (t.protocol !== "ws:" && t.protocol !== "wss:")
    throw new Error(
      `WebSocket URL must be ws:// or wss://; got "${t.protocol}"`
    );
  if (t.protocol === "ws:" && !Ot(t.hostname))
    throw new Error(
      `plaintext ws:// is restricted to localhost; use wss:// for host "${t.hostname}"`
    );
}
class Fe {
  connect(t) {
    return Oe(t.url, t);
  }
}
async function Oe(e, t = { url: e }) {
  if (typeof WebSocket > "u")
    throw new ce();
  Le(e);
  const { signal: n } = t;
  n?.throwIfAborted();
  const r = new WebSocket(e, [B]);
  r.binaryType = "arraybuffer";
  const s = await new Promise(
    (i, a) => {
      const c = () => {
        r.removeEventListener("open", u), r.removeEventListener("error", d), r.removeEventListener("close", d), n?.removeEventListener("abort", I);
      }, u = () => {
        if (c(), r.protocol !== B) {
          r.close(Ut, "subprotocol mismatch"), a(
            new w(
              `server did not agree on the "${B}" subprotocol (got "${r.protocol}")`,
              "transport"
            )
          );
          return;
        }
        i(new Ae(e, r));
      }, d = () => {
        c(), a(
          new w(
            `WebSocket connect failed: ${e}`,
            "transport"
          )
        );
      }, I = () => {
        c(), r.close(), a(n?.reason);
      };
      r.addEventListener("open", u), r.addEventListener("error", d), r.addEventListener("close", d), n?.addEventListener("abort", I, { once: !0 });
    }
  );
  return n?.addEventListener("abort", () => void s.close("aborted"), {
    once: !0
  }), s;
}
const x = se.shared, Ue = 3e4, $t = 5e3, $e = "__channel:";
class xe {
  name;
  #t;
  #n;
  #r;
  /** id → 応答待ち request */
  #e = /* @__PURE__ */ new Map();
  /** server push event の queue (= events() が配る) */
  #s = new L();
  /** recv loop の完了 promise */
  #o;
  /** open frame 送信前に stream 終端したら set される */
  #a = !1;
  #c = 1;
  #u = !1;
  /** @internal `openChannel` から呼ぶ。 */
  constructor(t, n, r = x) {
    this.name = t.name, this.#t = n, this.#n = r, this.#r = n.writable.getWriter(), this.#o = this.#l();
  }
  /**
   * @internal `openChannel` から呼ぶ。 `__channel:{name}` open frame を送り、
   * server の `open_ack` を await する (= Phase 6c、 real accept signal)。
   *
   * server は同 stream へ open request と同 id の `__channel_ack` frame を返す:
   * - Response → accept、 resolve する
   * - Error → nack (= channel-not-found 等)、 reject する
   *
   * `timeoutMs` 内に ack が来なければ reject する。 send 自体が失敗 / accept
   * 前に stream が終端した場合も no-accept として reject する。
   */
  async waitAccepted(t = $t) {
    const n = this.#c++, r = {
      id: n,
      method: `${$e}${this.name}`,
      msgType: nt,
      payload: this.#n.encode({})
    }, s = new Promise((c, u) => {
      this.#e.set(n, { resolve: c, reject: u });
    });
    try {
      await this.#r.write(D(r));
    } catch (c) {
      throw this.#e.delete(n), new Error(
        `channel "${this.name}" could not be opened (= failed to write the __channel open frame)`,
        { cause: c }
      );
    }
    if (this.#a)
      throw this.#e.delete(n), new Error(
        `channel "${this.name}" closed before it was accepted (= no server peer accepted the bidi stream)`
      );
    let i;
    const a = new Promise((c, u) => {
      i = setTimeout(() => {
        this.#e.delete(n), u(
          new Error(
            `channel "${this.name}" was not accepted within ${t}ms (= no open_ack from the server peer)`
          )
        );
      }, t);
    });
    try {
      await Promise.race([s, a]);
    } finally {
      i !== void 0 && clearTimeout(i);
    }
  }
  /** 受信 frame を msgType で振り分ける background loop */
  async #l() {
    try {
      for await (const t of Lt(this.#t.readable)) {
        let n;
        try {
          n = Ft(t);
        } catch {
          continue;
        }
        n.type !== "raw" && this.#h(n.message);
      }
    } catch {
    } finally {
      this.#a = !0, this.#w("channel closed"), this.#s.end();
    }
  }
  /** 1 個の `ProtocolMessage` を pending / events へ振り分ける */
  #h(t) {
    if (t.msgType === ie || t.msgType === rt) {
      const n = this.#e.get(t.id);
      if (n === void 0) return;
      this.#e.delete(t.id), t.msgType === rt ? n.reject(new Error(this.#d(t.payload))) : this.#i(n, t.payload);
      return;
    }
    this.#f(t.payload);
  }
  #i(t, n) {
    try {
      t.resolve(this.#n.decode(n));
    } catch (r) {
      t.reject(r instanceof Error ? r : new Error(String(r)));
    }
  }
  #f(t) {
    try {
      this.#s.push(this.#n.decode(t));
    } catch {
    }
  }
  #d(t) {
    try {
      return `channel "${this.name}" request error: ${JSON.stringify(this.#n.decode(t))}`;
    } catch {
      return `channel "${this.name}" request error`;
    }
  }
  #w(t) {
    for (const n of this.#e.values())
      n.reject(new Error(t));
    this.#e.clear();
  }
  async request(t, n) {
    if (this.#u) throw new Error(`channel "${this.name}" is closed`);
    const r = this.#c++, s = D({
      id: r,
      method: t,
      msgType: nt,
      payload: this.#n.encode(n)
    }), i = new Promise((u, d) => {
      this.#e.set(r, { resolve: u, reject: d });
    });
    let a;
    const c = new Promise((u, d) => {
      a = setTimeout(() => {
        this.#e.delete(r), d(new Error(`request "${t}" timed out`));
      }, Ue);
    });
    try {
      return await this.#r.write(s), await Promise.race([i, c]);
    } finally {
      a !== void 0 && clearTimeout(a), this.#e.delete(r);
    }
  }
  events() {
    return this.#s;
  }
  async sendEvent(t, n) {
    if (this.#u) throw new Error(`channel "${this.name}" is closed`);
    await this.#r.write(
      D({
        id: 0,
        method: t,
        msgType: oe,
        payload: this.#n.encode(n)
      })
    );
  }
  async close() {
    if (!this.#u) {
      this.#u = !0;
      try {
        this.#r.releaseLock();
      } catch {
      }
      await this.#t.close(), await this.#o;
    }
  }
}
const Re = 10;
function De(e) {
  if (!Number.isInteger(e) || e < 0)
    throw new RangeError(`varint requires a non-negative integer, got ${e}`);
  const t = [];
  let n = e;
  for (; n >= 128; )
    t.push(n & 127 | 128), n = Math.floor(n / 128);
  return t.push(n), Uint8Array.from(t);
}
function Be(e) {
  let t = 0, n = 1;
  for (let r = 0; r < Re && r < e.length; r++) {
    const s = e[r];
    if (t += (s & 127) * n, (s & 128) === 0) return { value: t, consumed: r + 1 };
    n *= 128;
  }
  return null;
}
class Me {
  name;
  channelId;
  #t;
  #n;
  #r;
  /** demux 後 payload を AsyncIterable に橋渡しする queue (= 単一消費者) */
  #e = new L();
  /** `channelId` prefix の事前計算 varint (= 送信 hot path 用) */
  #s;
  #o = !1;
  /** @internal `openDatagramChannel` から呼ぶ。 */
  constructor(t, n, r, s = x) {
    this.name = t.name, this.channelId = t.channelId, this.#t = n, this.#n = r, this.#r = s, this.#s = De(t.channelId);
    const i = {
      push: (a) => {
        try {
          this.#e.push(this.#r.decode(a));
        } catch {
        }
      },
      end: () => this.#e.end()
    };
    r.register(t.channelId, i);
  }
  events() {
    return this.#e;
  }
  async sendEvent(t, n) {
    if (this.#o) throw new Error(`datagram channel "${this.name}" is closed`);
    const r = this.#r.encode(n), s = new Uint8Array(this.#s.length + r.length);
    s.set(this.#s, 0), s.set(r, this.#s.length), await this.#t.sendDatagram(s);
  }
  close() {
    return this.#o || (this.#o = !0, this.#n.unregister(this.channelId)), Promise.resolve();
  }
}
class ve {
  #t = /* @__PURE__ */ new Map();
  /** `channelId` に sink を登録 (= 既存は replace、 旧 sink は end) */
  register(t, n) {
    this.#t.get(t)?.end(), this.#t.set(t, n);
  }
  /** `channelId` の登録解除 */
  unregister(t) {
    const n = this.#t.get(t);
    n !== void 0 && (this.#t.delete(t), n.end());
  }
  /** 登録 channel 数 (= test / debug 用) */
  get handlerCount() {
    return this.#t.size;
  }
  /**
   * 1 datagram を dispatch (= varint decode → handler lookup → push)。
   * malformed / 未登録 は silently drop (= unreliable semantics)。
   */
  dispatch(t) {
    const n = Be(t);
    if (n === null) return;
    const r = this.#t.get(n.value);
    r !== void 0 && r.push(t.subarray(n.consumed));
  }
  /** 全 handler を end して clear (= connection 終端時) */
  clear() {
    for (const t of this.#t.values()) t.end();
    this.#t.clear();
  }
}
class Pe {
  #t = new ve();
  #n;
  #r;
  #e = !1;
  constructor(t) {
    this.#n = t;
  }
  /** background drain loop を起動 (= idempotent、 初回 `register` で呼ぶ) */
  start() {
    this.#r !== void 0 || this.#e || (this.#r = this.#s());
  }
  async #s() {
    try {
      for await (const t of this.#n.datagrams()) {
        if (this.#e) break;
        this.#t.dispatch(t);
      }
    } catch {
    } finally {
      this.#t.clear();
    }
  }
  /** `channelId` に sink を登録 (= 初回で drain loop を起動) */
  register(t, n) {
    this.start(), this.#t.register(t, n);
  }
  /** `channelId` の登録解除 */
  unregister(t) {
    this.#t.unregister(t);
  }
  /** 登録 channel 数 (= test / debug 用) */
  get handlerCount() {
    return this.#t.handlerCount;
  }
  /** dispatcher を停止 (= drain loop 終了 + 全 handler clear) */
  stop() {
    this.#e = !0, this.#t.clear();
  }
}
const Ve = "unison.auth", xt = "Authenticate", Ke = {
  name: Ve,
  backend: "stream",
  from: "client",
  lifetime: "persistent",
  events: [],
  requests: {
    [xt]: {
      request: "AuthenticateRequest",
      response: "AuthResult"
    }
  }
};
function Ce(e) {
  return { credential: Array.from(e) };
}
const lt = "__identity", Rt = 5e3, Xe = new TextDecoder("utf-8", { fatal: !0 });
async function We(e) {
  for await (const t of Lt(e.readable)) {
    const n = Ft(t);
    if (n.type !== "protocol")
      throw new Error(
        `identity: expected a protocol frame, got a ${n.type} frame`
      );
    const r = n.message;
    if (r.method !== lt)
      throw new Error(
        `identity: expected method "${lt}", got "${r.method}"`
      );
    try {
      return JSON.parse(Xe.decode(r.payload));
    } catch (s) {
      throw new Error("identity: payload is not valid ServerIdentity JSON", {
        cause: s
      });
    }
  }
  throw new Error("identity: stream closed before any frame arrived");
}
async function je(e, t = Rt) {
  let n;
  const r = new Promise((i, a) => {
    n = setTimeout(() => {
      a(
        new Error(`identity handshake timed out after ${t}ms`)
      );
    }, t);
  }), s = (async () => {
    const i = await e.acceptBidiStream();
    if (i === void 0)
      throw new Error(
        "identity handshake failed: connection closed before the server opened its identity stream"
      );
    return We(i);
  })();
  try {
    return await Promise.race([s, r]);
  } finally {
    n !== void 0 && clearTimeout(n);
  }
}
function Dt(e, t) {
  return e !== null && typeof e == "object" && "$typeName" in e && typeof e.$typeName == "string" ? t === void 0 ? !0 : t.typeName === e.$typeName : !1;
}
var o;
(function(e) {
  e[e.DOUBLE = 1] = "DOUBLE", e[e.FLOAT = 2] = "FLOAT", e[e.INT64 = 3] = "INT64", e[e.UINT64 = 4] = "UINT64", e[e.INT32 = 5] = "INT32", e[e.FIXED64 = 6] = "FIXED64", e[e.FIXED32 = 7] = "FIXED32", e[e.BOOL = 8] = "BOOL", e[e.STRING = 9] = "STRING", e[e.BYTES = 12] = "BYTES", e[e.UINT32 = 13] = "UINT32", e[e.SFIXED32 = 15] = "SFIXED32", e[e.SFIXED64 = 16] = "SFIXED64", e[e.SINT32 = 17] = "SINT32", e[e.SINT64 = 18] = "SINT64";
})(o || (o = {}));
function Ge() {
  let e = 0, t = 0;
  for (let r = 0; r < 28; r += 7) {
    let s = this.buf[this.pos++];
    if (e |= (s & 127) << r, (s & 128) == 0)
      return this.assertBounds(), [e, t];
  }
  let n = this.buf[this.pos++];
  if (e |= (n & 15) << 28, t = (n & 112) >> 4, (n & 128) == 0)
    return this.assertBounds(), [e, t];
  for (let r = 3; r <= 31; r += 7) {
    let s = this.buf[this.pos++];
    if (t |= (s & 127) << r, (s & 128) == 0)
      return this.assertBounds(), [e, t];
  }
  throw new Error("invalid varint");
}
function v(e, t, n) {
  for (let i = 0; i < 28; i = i + 7) {
    const a = e >>> i, c = !(!(a >>> 7) && t == 0), u = (c ? a | 128 : a) & 255;
    if (n.push(u), !c)
      return;
  }
  const r = e >>> 28 & 15 | (t & 7) << 4, s = t >> 3 != 0;
  if (n.push((s ? r | 128 : r) & 255), !!s) {
    for (let i = 3; i < 31; i = i + 7) {
      const a = t >>> i, c = !!(a >>> 7), u = (c ? a | 128 : a) & 255;
      if (n.push(u), !c)
        return;
    }
    n.push(t >>> 31 & 1);
  }
}
const A = 4294967296;
function mt(e) {
  const t = e[0] === "-";
  t && (e = e.slice(1));
  const n = 1e6;
  let r = 0, s = 0;
  function i(a, c) {
    const u = Number(e.slice(a, c));
    s *= n, r = r * n + u, r >= A && (s = s + (r / A | 0), r = r % A);
  }
  return i(-24, -18), i(-18, -12), i(-12, -6), i(-6), t ? Mt(r, s) : j(r, s);
}
function He(e, t) {
  let n = j(e, t);
  const r = n.hi & 2147483648;
  r && (n = Mt(n.lo, n.hi));
  const s = Bt(n.lo, n.hi);
  return r ? "-" + s : s;
}
function Bt(e, t) {
  if ({ lo: e, hi: t } = Ye(e, t), t <= 2097151)
    return String(A * t + e);
  const n = e & 16777215, r = (e >>> 24 | t << 8) & 16777215, s = t >> 16 & 65535;
  let i = n + r * 6777216 + s * 6710656, a = r + s * 8147497, c = s * 2;
  const u = 1e7;
  return i >= u && (a += Math.floor(i / u), i %= u), a >= u && (c += Math.floor(a / u), a %= u), c.toString() + wt(a) + wt(i);
}
function Ye(e, t) {
  return { lo: e >>> 0, hi: t >>> 0 };
}
function j(e, t) {
  return { lo: e | 0, hi: t | 0 };
}
function Mt(e, t) {
  return t = ~t, e ? e = ~e + 1 : t += 1, j(e, t);
}
const wt = (e) => {
  const t = String(e);
  return "0000000".slice(t.length) + t;
};
function W(e, t) {
  if (e >= 0) {
    for (; e > 127; )
      t.push(e & 127 | 128), e = e >>> 7;
    t.push(e);
  } else {
    for (let n = 0; n < 9; n++)
      t.push(e & 127 | 128), e = e >> 7;
    t.push(1);
  }
}
function ze() {
  let e = this.buf[this.pos++], t = e & 127;
  if ((e & 128) == 0)
    return this.assertBounds(), t;
  if (e = this.buf[this.pos++], t |= (e & 127) << 7, (e & 128) == 0)
    return this.assertBounds(), t;
  if (e = this.buf[this.pos++], t |= (e & 127) << 14, (e & 128) == 0)
    return this.assertBounds(), t;
  if (e = this.buf[this.pos++], t |= (e & 127) << 21, (e & 128) == 0)
    return this.assertBounds(), t;
  e = this.buf[this.pos++], t |= (e & 15) << 28;
  for (let n = 5; (e & 128) !== 0 && n < 10; n++)
    e = this.buf[this.pos++];
  if ((e & 128) != 0)
    throw new Error("invalid varint");
  return this.assertBounds(), t >>> 0;
}
const f = /* @__PURE__ */ qe();
function qe() {
  const e = new DataView(new ArrayBuffer(8));
  if (typeof BigInt == "function" && typeof e.getBigInt64 == "function" && typeof e.getBigUint64 == "function" && typeof e.setBigInt64 == "function" && typeof e.setBigUint64 == "function" && (!!globalThis.Deno || typeof process != "object" || typeof process.env != "object" || process.env.BUF_BIGINT_DISABLE !== "1")) {
    const n = BigInt("-9223372036854775808"), r = BigInt("9223372036854775807"), s = BigInt("0"), i = BigInt("18446744073709551615");
    return {
      zero: BigInt(0),
      supported: !0,
      parse(a) {
        const c = typeof a == "bigint" ? a : BigInt(a);
        if (c > r || c < n)
          throw new Error(`invalid int64: ${a}`);
        return c;
      },
      uParse(a) {
        const c = typeof a == "bigint" ? a : BigInt(a);
        if (c > i || c < s)
          throw new Error(`invalid uint64: ${a}`);
        return c;
      },
      enc(a) {
        return e.setBigInt64(0, this.parse(a), !0), {
          lo: e.getInt32(0, !0),
          hi: e.getInt32(4, !0)
        };
      },
      uEnc(a) {
        return e.setBigInt64(0, this.uParse(a), !0), {
          lo: e.getInt32(0, !0),
          hi: e.getInt32(4, !0)
        };
      },
      dec(a, c) {
        return e.setInt32(0, a, !0), e.setInt32(4, c, !0), e.getBigInt64(0, !0);
      },
      uDec(a, c) {
        return e.setInt32(0, a, !0), e.setInt32(4, c, !0), e.getBigUint64(0, !0);
      }
    };
  }
  return {
    zero: "0",
    supported: !1,
    parse(n) {
      return typeof n != "string" && (n = n.toString()), pt(n), n;
    },
    uParse(n) {
      return typeof n != "string" && (n = n.toString()), bt(n), n;
    },
    enc(n) {
      return typeof n != "string" && (n = n.toString()), pt(n), mt(n);
    },
    uEnc(n) {
      return typeof n != "string" && (n = n.toString()), bt(n), mt(n);
    },
    dec(n, r) {
      return He(n, r);
    },
    uDec(n, r) {
      return Bt(n, r);
    }
  };
}
function pt(e) {
  if (!/^-?[0-9]+$/.test(e))
    throw new Error("invalid int64: " + e);
}
function bt(e) {
  if (!/^[0-9]+$/.test(e))
    throw new Error("invalid uint64: " + e);
}
function N(e, t) {
  switch (e) {
    case o.STRING:
      return "";
    case o.BOOL:
      return !1;
    case o.DOUBLE:
    case o.FLOAT:
      return 0;
    case o.INT64:
    case o.UINT64:
    case o.SFIXED64:
    case o.FIXED64:
    case o.SINT64:
      return t ? "0" : f.zero;
    case o.BYTES:
      return new Uint8Array(0);
    default:
      return 0;
  }
}
function Ze(e, t) {
  switch (e) {
    case o.BOOL:
      return t === !1;
    case o.STRING:
      return t === "";
    case o.BYTES:
      return t instanceof Uint8Array && !t.byteLength;
    default:
      return t == 0;
  }
}
const vt = 2, p = Symbol.for("reflect unsafe local");
function Je(e, t) {
  const n = e[t.localName].case;
  return n === void 0 ? n : t.fields.find((r) => r.localName === n);
}
function Qe(e, t) {
  const n = t.localName;
  if (t.oneof)
    return e[t.oneof.localName].case === n;
  if (t.presence != vt)
    return e[n] !== void 0 && Object.prototype.hasOwnProperty.call(e, n);
  switch (t.fieldKind) {
    case "list":
      return e[n].length > 0;
    case "map":
      return Object.keys(e[n]).length > 0;
    case "scalar":
      return !Ze(t.scalar, e[n]);
    case "enum":
      return e[n] !== t.enum.values[0].number;
  }
  throw new Error("message field with implicit presence");
}
function tn(e, t) {
  if (t.oneof) {
    const n = e[t.oneof.localName];
    return n.case === t.localName ? n.value : void 0;
  }
  return e[t.localName];
}
function en(e, t, n) {
  t.oneof ? e[t.oneof.localName] = {
    case: t.localName,
    value: n
  } : e[t.localName] = n;
}
function nn(e, t) {
  const n = t.localName;
  if (t.oneof) {
    const r = t.oneof.localName;
    e[r].case === n && (e[r] = { case: void 0 });
  } else if (t.presence != vt)
    delete e[n];
  else
    switch (t.fieldKind) {
      case "map":
        e[n] = {};
        break;
      case "list":
        e[n] = [];
        break;
      case "enum":
        e[n] = t.enum.values[0].number;
        break;
      case "scalar":
        e[n] = N(t.scalar, t.longAsString);
        break;
    }
}
function y(e) {
  return e !== null && typeof e == "object" && !Array.isArray(e);
}
function G(e, t) {
  var n, r, s, i;
  if (y(e) && p in e && "add" in e && "field" in e && typeof e.field == "function") {
    if (t !== void 0) {
      const a = t, c = e.field();
      return a.listKind == c.listKind && a.scalar === c.scalar && ((n = a.message) === null || n === void 0 ? void 0 : n.typeName) === ((r = c.message) === null || r === void 0 ? void 0 : r.typeName) && ((s = a.enum) === null || s === void 0 ? void 0 : s.typeName) === ((i = c.enum) === null || i === void 0 ? void 0 : i.typeName);
    }
    return !0;
  }
  return !1;
}
function H(e, t) {
  var n, r, s, i;
  if (y(e) && p in e && "has" in e && "field" in e && typeof e.field == "function") {
    if (t !== void 0) {
      const a = t, c = e.field();
      return a.mapKey === c.mapKey && a.mapKind == c.mapKind && a.scalar === c.scalar && ((n = a.message) === null || n === void 0 ? void 0 : n.typeName) === ((r = c.message) === null || r === void 0 ? void 0 : r.typeName) && ((s = a.enum) === null || s === void 0 ? void 0 : s.typeName) === ((i = c.enum) === null || i === void 0 ? void 0 : i.typeName);
    }
    return !0;
  }
  return !1;
}
function Y(e, t) {
  return y(e) && p in e && "desc" in e && y(e.desc) && e.desc.kind === "message" && (t === void 0 || e.desc.typeName == t.typeName);
}
function rn(e) {
  return Pt(e.$typeName);
}
function sn(e) {
  const t = e.fields[0];
  return Pt(e.typeName) && t !== void 0 && t.fieldKind == "scalar" && t.name == "value" && t.number == 1;
}
function Pt(e) {
  return e.startsWith("google.protobuf.") && [
    "DoubleValue",
    "FloatValue",
    "Int64Value",
    "UInt64Value",
    "Int32Value",
    "UInt32Value",
    "BoolValue",
    "StringValue",
    "BytesValue"
  ].includes(e.substring(16));
}
const on = 999, an = 998, _ = 2;
function cn(e, t) {
  return Dt(t, e) ? t : hn(e);
}
const un = Symbol(), gt = /* @__PURE__ */ new WeakMap();
function hn(e) {
  let t;
  if (fn(e)) {
    const n = gt.get(e);
    let r, s;
    if (n)
      ({ prototype: r, members: s } = n);
    else {
      r = {}, s = /* @__PURE__ */ new Set();
      for (const i of e.members)
        i.kind != "oneof" && (i.fieldKind != "scalar" && i.fieldKind != "enum" || i.presence != _ && (s.add(i), r[i.localName] = P(i)));
      gt.set(e, { prototype: r, members: s });
    }
    t = Object.create(r), t.$typeName = e.typeName;
    for (const i of e.members)
      s.has(i) || i.kind == "field" && (i.fieldKind == "message" || (i.fieldKind == "scalar" || i.fieldKind == "enum") && i.presence != _) || (t[i.localName] = P(i));
  } else {
    t = {
      $typeName: e.typeName
    };
    for (const n of e.members)
      (n.kind == "oneof" || n.presence == _) && (t[n.localName] = P(n));
  }
  return t;
}
function fn(e) {
  switch (e.file.edition) {
    case on:
      return !1;
    case an:
      return !0;
    default:
      return e.fields.some((t) => t.presence != _ && t.fieldKind != "message" && !t.oneof);
  }
}
function P(e) {
  if (e.kind == "oneof")
    return { case: void 0 };
  if (e.fieldKind == "list")
    return [];
  if (e.fieldKind == "map")
    return {};
  if (e.fieldKind == "message")
    return un;
  const t = e.getDefaultValue();
  return t !== void 0 ? e.fieldKind == "scalar" && e.longAsString ? t.toString() : t : e.fieldKind == "scalar" ? N(e.scalar, e.longAsString) : e.enum.values[0].number;
}
class E extends Error {
  constructor(t, n, r = "FieldValueInvalidError") {
    super(n), this.name = r, this.field = () => t;
  }
}
const V = Symbol.for("@bufbuild/protobuf/text-encoding");
function z() {
  if (globalThis[V] == null) {
    const e = new globalThis.TextEncoder(), t = new globalThis.TextDecoder();
    let n;
    globalThis[V] = {
      encodeUtf8(r) {
        return e.encode(r);
      },
      decodeUtf8(r, s) {
        return s ? (n === void 0 && (n = new globalThis.TextDecoder("utf-8", { fatal: !0 })), n.decode(r)) : t.decode(r);
      },
      checkUtf8(r) {
        try {
          return encodeURIComponent(r), !0;
        } catch {
          return !1;
        }
      }
    };
  }
  return globalThis[V];
}
var h;
(function(e) {
  e[e.Varint = 0] = "Varint", e[e.Bit64 = 1] = "Bit64", e[e.LengthDelimited = 2] = "LengthDelimited", e[e.StartGroup = 3] = "StartGroup", e[e.EndGroup = 4] = "EndGroup", e[e.Bit32 = 5] = "Bit32";
})(h || (h = {}));
const Vt = 34028234663852886e22, Kt = -34028234663852886e22, Ct = 4294967295, Xt = 2147483647, Wt = -2147483648;
class dn {
  constructor(t = z().encodeUtf8) {
    this.encodeUtf8 = t, this.stack = [], this.chunks = [], this.buf = [];
  }
  /**
   * Return all bytes written and reset this writer.
   */
  finish() {
    this.buf.length && (this.chunks.push(new Uint8Array(this.buf)), this.buf = []);
    let t = 0;
    for (let s = 0; s < this.chunks.length; s++)
      t += this.chunks[s].length;
    let n = new Uint8Array(t), r = 0;
    for (let s = 0; s < this.chunks.length; s++)
      n.set(this.chunks[s], r), r += this.chunks[s].length;
    return this.chunks = [], n;
  }
  /**
   * Start a new fork for length-delimited data like a message
   * or a packed repeated field.
   *
   * Must be joined later with `join()`.
   */
  fork() {
    return this.stack.push({ chunks: this.chunks, buf: this.buf }), this.chunks = [], this.buf = [], this;
  }
  /**
   * Join the last fork. Write its length and bytes, then
   * return to the previous state.
   */
  join() {
    let t = this.finish(), n = this.stack.pop();
    if (!n)
      throw new Error("invalid state, fork stack empty");
    return this.chunks = n.chunks, this.buf = n.buf, this.uint32(t.byteLength), this.raw(t);
  }
  /**
   * Writes a tag (field number and wire type).
   *
   * Equivalent to `uint32( (fieldNo << 3 | type) >>> 0 )`.
   *
   * Generated code should compute the tag ahead of time and call `uint32()`.
   */
  tag(t, n) {
    return this.uint32((t << 3 | n) >>> 0);
  }
  /**
   * Write a chunk of raw bytes.
   */
  raw(t) {
    return this.buf.length && (this.chunks.push(new Uint8Array(this.buf)), this.buf = []), this.chunks.push(t), this;
  }
  /**
   * Write a `uint32` value, an unsigned 32 bit varint.
   */
  uint32(t) {
    for (yt(t); t > 127; )
      this.buf.push(t & 127 | 128), t = t >>> 7;
    return this.buf.push(t), this;
  }
  /**
   * Write a `int32` value, a signed 32 bit varint.
   */
  int32(t) {
    return K(t), W(t, this.buf), this;
  }
  /**
   * Write a `bool` value, a varint.
   */
  bool(t) {
    return this.buf.push(t ? 1 : 0), this;
  }
  /**
   * Write a `bytes` value, length-delimited arbitrary data.
   */
  bytes(t) {
    return this.uint32(t.byteLength), this.raw(t);
  }
  /**
   * Write a `string` value, length-delimited data converted to UTF-8 text.
   */
  string(t) {
    let n = this.encodeUtf8(t);
    return this.uint32(n.byteLength), this.raw(n);
  }
  /**
   * Write a `float` value, 32-bit floating point number.
   */
  float(t) {
    mn(t);
    let n = new Uint8Array(4);
    return new DataView(n.buffer).setFloat32(0, t, !0), this.raw(n);
  }
  /**
   * Write a `double` value, a 64-bit floating point number.
   */
  double(t) {
    let n = new Uint8Array(8);
    return new DataView(n.buffer).setFloat64(0, t, !0), this.raw(n);
  }
  /**
   * Write a `fixed32` value, an unsigned, fixed-length 32-bit integer.
   */
  fixed32(t) {
    yt(t);
    let n = new Uint8Array(4);
    return new DataView(n.buffer).setUint32(0, t, !0), this.raw(n);
  }
  /**
   * Write a `sfixed32` value, a signed, fixed-length 32-bit integer.
   */
  sfixed32(t) {
    K(t);
    let n = new Uint8Array(4);
    return new DataView(n.buffer).setInt32(0, t, !0), this.raw(n);
  }
  /**
   * Write a `sint32` value, a signed, zigzag-encoded 32-bit varint.
   */
  sint32(t) {
    return K(t), t = (t << 1 ^ t >> 31) >>> 0, W(t, this.buf), this;
  }
  /**
   * Write a `sfixed64` value, a signed, fixed-length 64-bit integer.
   */
  sfixed64(t) {
    let n = new Uint8Array(8), r = new DataView(n.buffer), s = f.enc(t);
    return r.setInt32(0, s.lo, !0), r.setInt32(4, s.hi, !0), this.raw(n);
  }
  /**
   * Write a `fixed64` value, an unsigned, fixed-length 64 bit integer.
   */
  fixed64(t) {
    let n = new Uint8Array(8), r = new DataView(n.buffer), s = f.uEnc(t);
    return r.setInt32(0, s.lo, !0), r.setInt32(4, s.hi, !0), this.raw(n);
  }
  /**
   * Write a `int64` value, a signed 64-bit varint.
   */
  int64(t) {
    let n = f.enc(t);
    return v(n.lo, n.hi, this.buf), this;
  }
  /**
   * Write a `sint64` value, a signed, zig-zag-encoded 64-bit varint.
   */
  sint64(t) {
    const n = f.enc(t), r = n.hi >> 31, s = n.lo << 1 ^ r, i = (n.hi << 1 | n.lo >>> 31) ^ r;
    return v(s, i, this.buf), this;
  }
  /**
   * Write a `uint64` value, an unsigned 64-bit varint.
   */
  uint64(t) {
    const n = f.uEnc(t);
    return v(n.lo, n.hi, this.buf), this;
  }
}
class ln {
  constructor(t, n = z().decodeUtf8) {
    this.decodeUtf8 = n, this.varint64 = Ge, this.uint32 = ze, this.buf = t, this.len = t.length, this.pos = 0, this.view = new DataView(t.buffer, t.byteOffset, t.byteLength);
  }
  /**
   * Reads a tag - field number and wire type. Tags are uint32 varints; values
   * that do not fit in uint32 are rejected.
   */
  tag() {
    const t = this.pos, n = this.uint32(), r = this.pos - t;
    if (r > 5 || r == 5 && this.buf[this.pos - 1] > 15)
      throw new Error("illegal tag: varint overflows uint32");
    const s = n >>> 3, i = n & 7;
    if (s <= 0 || i > 5)
      throw new Error("illegal tag: field no " + s + " wire type " + i);
    return [s, i];
  }
  /**
   * Skip one element and return the skipped data.
   *
   * When skipping StartGroup, provide the tags field number to check for
   * matching field number in the EndGroup tag.
   */
  skip(t, n) {
    let r = this.pos;
    switch (t) {
      case h.Varint:
        for (; this.buf[this.pos++] & 128; )
          ;
        break;
      // @ts-ignore TS7029: Fallthrough case in switch -- ignore instead of expect-error for compiler settings without noFallthroughCasesInSwitch: true
      case h.Bit64:
        this.pos += 4;
      case h.Bit32:
        this.pos += 4;
        break;
      case h.LengthDelimited:
        let s = this.uint32();
        this.pos += s;
        break;
      case h.StartGroup:
        for (; ; ) {
          const [i, a] = this.tag();
          if (a === h.EndGroup) {
            if (n !== void 0 && i !== n)
              throw new Error("invalid end group tag");
            break;
          }
          this.skip(a, i);
        }
        break;
      default:
        throw new Error("cant skip wire type " + t);
    }
    return this.assertBounds(), this.buf.subarray(r, this.pos);
  }
  /**
   * Throws error if position in byte array is out of range.
   */
  assertBounds() {
    if (this.pos > this.len)
      throw new RangeError("premature EOF");
  }
  /**
   * Read a `int32` field, a signed 32 bit varint.
   */
  int32() {
    return this.uint32() | 0;
  }
  /**
   * Read a `sint32` field, a signed, zigzag-encoded 32-bit varint.
   */
  sint32() {
    let t = this.uint32();
    return t >>> 1 ^ -(t & 1);
  }
  /**
   * Read a `int64` field, a signed 64-bit varint.
   */
  int64() {
    return f.dec(...this.varint64());
  }
  /**
   * Read a `uint64` field, an unsigned 64-bit varint.
   */
  uint64() {
    return f.uDec(...this.varint64());
  }
  /**
   * Read a `sint64` field, a signed, zig-zag-encoded 64-bit varint.
   */
  sint64() {
    let [t, n] = this.varint64(), r = -(t & 1);
    return t = (t >>> 1 | (n & 1) << 31) ^ r, n = n >>> 1 ^ r, f.dec(t, n);
  }
  /**
   * Read a `bool` field, a variant.
   */
  bool() {
    let [t, n] = this.varint64();
    return t !== 0 || n !== 0;
  }
  /**
   * Read a `fixed32` field, an unsigned, fixed-length 32-bit integer.
   */
  fixed32() {
    return this.view.getUint32((this.pos += 4) - 4, !0);
  }
  /**
   * Read a `sfixed32` field, a signed, fixed-length 32-bit integer.
   */
  sfixed32() {
    return this.view.getInt32((this.pos += 4) - 4, !0);
  }
  /**
   * Read a `fixed64` field, an unsigned, fixed-length 64 bit integer.
   */
  fixed64() {
    return f.uDec(this.sfixed32(), this.sfixed32());
  }
  /**
   * Read a `fixed64` field, a signed, fixed-length 64-bit integer.
   */
  sfixed64() {
    return f.dec(this.sfixed32(), this.sfixed32());
  }
  /**
   * Read a `float` field, 32-bit floating point number.
   */
  float() {
    return this.view.getFloat32((this.pos += 4) - 4, !0);
  }
  /**
   * Read a `double` field, a 64-bit floating point number.
   */
  double() {
    return this.view.getFloat64((this.pos += 8) - 8, !0);
  }
  /**
   * Read a `bytes` field, length-delimited arbitrary data.
   */
  bytes() {
    let t = this.uint32(), n = this.pos;
    return this.pos += t, this.assertBounds(), this.buf.subarray(n, n + t);
  }
  /**
   * Read a `string` field, length-delimited data converted to UTF-8 text. If
   * `strict` is true, throw on invalid UTF-8 instead of substituting U+FFFD.
   */
  string(t) {
    return this.decodeUtf8(this.bytes(), t);
  }
}
function K(e) {
  if (typeof e == "string")
    e = Number(e);
  else if (typeof e != "number")
    throw new Error("invalid int32: " + typeof e);
  if (!Number.isInteger(e) || e > Xt || e < Wt)
    throw new Error("invalid int32: " + e);
}
function yt(e) {
  if (typeof e == "string")
    e = Number(e);
  else if (typeof e != "number")
    throw new Error("invalid uint32: " + typeof e);
  if (!Number.isInteger(e) || e > Ct || e < 0)
    throw new Error("invalid uint32: " + e);
}
function mn(e) {
  if (typeof e == "string") {
    const t = e;
    if (e = Number(e), Number.isNaN(e) && t !== "NaN")
      throw new Error("invalid float32: " + t);
  } else if (typeof e != "number")
    throw new Error("invalid float32: " + typeof e);
  if (Number.isFinite(e) && (e > Vt || e < Kt))
    throw new Error("invalid float32: " + e);
}
function wn(e, t) {
  const n = e.fieldKind == "list" ? G(t, e) : e.fieldKind == "map" ? H(t, e) : q(e, t);
  if (n === !0)
    return;
  let r;
  switch (e.fieldKind) {
    case "list":
      r = `expected ${Ht(e)}, got ${O(t)}`;
      break;
    case "map":
      r = `expected ${Yt(e)}, got ${O(t)}`;
      break;
    default:
      r = F(e, t, n);
  }
  return new E(e, r);
}
function Et(e, t, n) {
  const r = q(e, n);
  if (r !== !0)
    return new E(e, `list item #${t + 1}: ${F(e, n, r)}`);
}
function pn(e, t, n) {
  const r = jt(t, e.mapKey);
  if (r !== !0)
    return new E(e, `invalid map key: ${F({ scalar: e.mapKey }, t, r)}`);
  const s = q(e, n);
  if (s !== !0)
    return new E(e, `map entry ${O(t)}: ${F(e, n, s)}`);
}
function q(e, t) {
  return e.scalar !== void 0 ? jt(t, e.scalar) : e.enum !== void 0 ? e.enum.open ? Number.isInteger(t) : e.enum.values.some((n) => n.number === t) : Y(t, e.message);
}
function jt(e, t) {
  switch (t) {
    case o.DOUBLE:
      return typeof e == "number";
    case o.FLOAT:
      return typeof e != "number" ? !1 : Number.isNaN(e) || !Number.isFinite(e) ? !0 : e > Vt || e < Kt ? `${e.toFixed()} out of range` : !0;
    case o.INT32:
    case o.SFIXED32:
    case o.SINT32:
      return typeof e != "number" || !Number.isInteger(e) ? !1 : e > Xt || e < Wt ? `${e.toFixed()} out of range` : !0;
    case o.FIXED32:
    case o.UINT32:
      return typeof e != "number" || !Number.isInteger(e) ? !1 : e > Ct || e < 0 ? `${e.toFixed()} out of range` : !0;
    case o.BOOL:
      return typeof e == "boolean";
    case o.STRING:
      return typeof e != "string" ? !1 : z().checkUtf8(e) || "invalid UTF8";
    case o.BYTES:
      return e instanceof Uint8Array;
    case o.INT64:
    case o.SFIXED64:
    case o.SINT64:
      if (typeof e == "bigint" || typeof e == "number" || typeof e == "string" && e.length > 0)
        try {
          return f.parse(e), !0;
        } catch {
          return `${e} out of range`;
        }
      return !1;
    case o.FIXED64:
    case o.UINT64:
      if (typeof e == "bigint" || typeof e == "number" || typeof e == "string" && e.length > 0)
        try {
          return f.uParse(e), !0;
        } catch {
          return `${e} out of range`;
        }
      return !1;
  }
}
function F(e, t, n) {
  return n = typeof n == "string" ? `: ${n}` : `, got ${O(t)}`, e.scalar !== void 0 ? `expected ${bn(e.scalar)}` + n : e.enum !== void 0 ? `expected ${e.enum.toString()}` + n : `expected ${Gt(e.message)}` + n;
}
function O(e) {
  switch (typeof e) {
    case "object":
      return e === null ? "null" : e instanceof Uint8Array ? `Uint8Array(${e.length})` : Array.isArray(e) ? `Array(${e.length})` : G(e) ? Ht(e.field()) : H(e) ? Yt(e.field()) : Y(e) ? Gt(e.desc) : Dt(e) ? `message ${e.$typeName}` : "object";
    case "string":
      return e.length > 30 ? "string" : `"${e.split('"').join('\\"')}"`;
    case "boolean":
      return String(e);
    case "number":
      return String(e);
    case "bigint":
      return String(e) + "n";
    default:
      return typeof e;
  }
}
function Gt(e) {
  return `ReflectMessage (${e.typeName})`;
}
function Ht(e) {
  switch (e.listKind) {
    case "message":
      return `ReflectList (${e.message.toString()})`;
    case "enum":
      return `ReflectList (${e.enum.toString()})`;
    case "scalar":
      return `ReflectList (${o[e.scalar]})`;
  }
}
function Yt(e) {
  switch (e.mapKind) {
    case "message":
      return `ReflectMap (${o[e.mapKey]}, ${e.message.toString()})`;
    case "enum":
      return `ReflectMap (${o[e.mapKey]}, ${e.enum.toString()})`;
    case "scalar":
      return `ReflectMap (${o[e.mapKey]}, ${o[e.scalar]})`;
  }
}
function bn(e) {
  switch (e) {
    case o.STRING:
      return "string";
    case o.BOOL:
      return "boolean";
    case o.INT64:
    case o.SINT64:
    case o.SFIXED64:
      return "bigint (int64)";
    case o.UINT64:
    case o.FIXED64:
      return "bigint (uint64)";
    case o.BYTES:
      return "Uint8Array";
    case o.DOUBLE:
      return "number (float64)";
    case o.FLOAT:
      return "number (float32)";
    case o.FIXED32:
    case o.UINT32:
      return "number (uint32)";
    case o.INT32:
    case o.SFIXED32:
    case o.SINT32:
      return "number (int32)";
  }
}
function R(e, t, n = !0) {
  return new zt(e, t, n);
}
const kt = /* @__PURE__ */ new WeakMap();
class zt {
  get sortedFields() {
    const t = kt.get(this.desc);
    if (t)
      return t;
    const n = this.desc.fields.concat().sort((r, s) => r.number - s.number);
    return kt.set(this.desc, n), n;
  }
  constructor(t, n, r = !0) {
    this.lists = /* @__PURE__ */ new Map(), this.maps = /* @__PURE__ */ new Map(), this.check = r, this.desc = t, this.message = this[p] = n ?? cn(t), this.fields = t.fields, this.oneofs = t.oneofs, this.members = t.members;
  }
  findNumber(t) {
    return this._fieldsByNumber || (this._fieldsByNumber = new Map(this.desc.fields.map((n) => [n.number, n]))), this._fieldsByNumber.get(t);
  }
  oneofCase(t) {
    return T(this.message, t), Je(this.message, t);
  }
  isSet(t) {
    return T(this.message, t), Qe(this.message, t);
  }
  clear(t) {
    T(this.message, t), nn(this.message, t);
  }
  get(t) {
    T(this.message, t);
    const n = tn(this.message, t);
    switch (t.fieldKind) {
      case "list":
        let r = this.lists.get(t);
        return (!r || r[p] !== n) && this.lists.set(
          t,
          // biome-ignore lint/suspicious/noAssignInExpressions: no
          r = new gn(t, n, this.check)
        ), r;
      case "map":
        let s = this.maps.get(t);
        return (!s || s[p] !== n) && this.maps.set(
          t,
          // biome-ignore lint/suspicious/noAssignInExpressions: no
          s = new yn(t, n, this.check)
        ), s;
      case "message":
        return J(t, n, this.check);
      case "scalar":
        return n === void 0 ? N(t.scalar, !1) : Q(t, n);
      case "enum":
        return n ?? t.enum.values[0].number;
    }
  }
  set(t, n) {
    if (T(this.message, t), this.check) {
      const s = wn(t, n);
      if (s)
        throw s;
    }
    let r;
    t.fieldKind == "message" ? r = Z(t, n) : H(n) || G(n) ? r = n[p] : r = tt(t, n), en(this.message, t, r);
  }
  getUnknown() {
    return this.message.$unknown;
  }
  setUnknown(t) {
    this.message.$unknown = t;
  }
}
function T(e, t) {
  if (t.parent.typeName !== e.$typeName)
    throw new E(t, `cannot use ${t.toString()} with message ${e.$typeName}`, "ForeignFieldError");
}
class gn {
  field() {
    return this._field;
  }
  get size() {
    return this._arr.length;
  }
  constructor(t, n, r) {
    this._field = t, this._arr = this[p] = n, this.check = r;
  }
  get(t) {
    const n = this._arr[t];
    return n === void 0 ? void 0 : C(this._field, n, this.check);
  }
  set(t, n) {
    if (t < 0 || t >= this._arr.length)
      throw new E(this._field, `list item #${t + 1}: out of range`);
    if (this.check) {
      const r = Et(this._field, t, n);
      if (r)
        throw r;
    }
    this._arr[t] = It(this._field, n);
  }
  add(t) {
    if (this.check) {
      const n = Et(this._field, this._arr.length, t);
      if (n)
        throw n;
    }
    this._arr.push(It(this._field, t));
  }
  clear() {
    this._arr.splice(0, this._arr.length);
  }
  [Symbol.iterator]() {
    return this.values();
  }
  keys() {
    return this._arr.keys();
  }
  *values() {
    for (const t of this._arr)
      yield C(this._field, t, this.check);
  }
  *entries() {
    for (let t = 0; t < this._arr.length; t++)
      yield [t, C(this._field, this._arr[t], this.check)];
  }
}
class yn {
  constructor(t, n, r = !0) {
    this.obj = this[p] = n ?? {}, this.check = r, this._field = t;
  }
  field() {
    return this._field;
  }
  set(t, n) {
    if (this.check) {
      const r = pn(this._field, t, n);
      if (r)
        throw r;
    }
    return this.obj[S(t)] = En(this._field, n), this;
  }
  delete(t) {
    const n = S(t), r = Object.prototype.hasOwnProperty.call(this.obj, n);
    return r && delete this.obj[n], r;
  }
  clear() {
    for (const t of Object.keys(this.obj))
      delete this.obj[t];
  }
  get(t) {
    let n = this.obj[S(t)];
    return n !== void 0 && (n = X(this._field, n, this.check)), n;
  }
  has(t) {
    return Object.prototype.hasOwnProperty.call(this.obj, S(t));
  }
  *keys() {
    for (const t of Object.keys(this.obj))
      yield Tt(t, this._field.mapKey);
  }
  *entries() {
    for (const t of Object.entries(this.obj))
      yield [
        Tt(t[0], this._field.mapKey),
        X(this._field, t[1], this.check)
      ];
  }
  [Symbol.iterator]() {
    return this.entries();
  }
  get size() {
    return Object.keys(this.obj).length;
  }
  *values() {
    for (const t of Object.values(this.obj))
      yield X(this._field, t, this.check);
  }
  forEach(t, n) {
    for (const r of this.entries())
      t.call(n, r[1], r[0], this);
  }
}
function Z(e, t) {
  return Y(t) ? rn(t.message) && !e.oneof && e.fieldKind == "message" ? t.message.value : t.desc.typeName == "google.protobuf.Struct" && e.parent.typeName != "google.protobuf.Value" ? Zt(t.message) : t.message : t;
}
function J(e, t, n) {
  return t !== void 0 && (sn(e.message) && !e.oneof && e.fieldKind == "message" ? t = {
    $typeName: e.message.typeName,
    value: Q(e.message.fields[0], t)
  } : e.message.typeName == "google.protobuf.Struct" && e.parent.typeName != "google.protobuf.Value" && y(t) && (t = qt(t))), new zt(e.message, t, n);
}
function It(e, t) {
  return e.listKind == "message" ? Z(e, t) : tt(e, t);
}
function C(e, t, n) {
  return e.listKind == "message" ? J(e, t, n) : Q(e, t);
}
function En(e, t) {
  return e.mapKind == "message" ? Z(e, t) : tt(e, t);
}
function X(e, t, n) {
  return e.mapKind == "message" ? J(e, t, n) : t;
}
function S(e) {
  return typeof e == "string" || typeof e == "number" ? e : String(e);
}
function Tt(e, t) {
  switch (t) {
    case o.STRING:
      return e;
    case o.INT32:
    case o.FIXED32:
    case o.UINT32:
    case o.SFIXED32:
    case o.SINT32: {
      const n = Number.parseInt(e);
      if (Number.isFinite(n))
        return n;
      break;
    }
    case o.BOOL:
      switch (e) {
        case "true":
          return !0;
        case "false":
          return !1;
      }
      break;
    case o.UINT64:
    case o.FIXED64:
      try {
        return f.uParse(e);
      } catch {
      }
      break;
    default:
      try {
        return f.parse(e);
      } catch {
      }
      break;
  }
  return e;
}
function Q(e, t) {
  switch (e.scalar) {
    case o.INT64:
    case o.SFIXED64:
    case o.SINT64:
      "longAsString" in e && e.longAsString && typeof t == "string" && (t = f.parse(t));
      break;
    case o.FIXED64:
    case o.UINT64:
      "longAsString" in e && e.longAsString && typeof t == "string" && (t = f.uParse(t));
      break;
  }
  return t;
}
function tt(e, t) {
  switch (e.scalar) {
    case o.INT64:
    case o.SFIXED64:
    case o.SINT64:
      "longAsString" in e && e.longAsString ? t = String(t) : (typeof t == "string" || typeof t == "number") && (t = f.parse(t));
      break;
    case o.FIXED64:
    case o.UINT64:
      "longAsString" in e && e.longAsString ? t = String(t) : (typeof t == "string" || typeof t == "number") && (t = f.uParse(t));
      break;
  }
  return t;
}
function qt(e) {
  const t = {
    $typeName: "google.protobuf.Struct",
    fields: {}
  };
  if (y(e))
    for (const [n, r] of Object.entries(e))
      t.fields[n] = Qt(r);
  return t;
}
function Zt(e) {
  const t = {};
  for (const [n, r] of Object.entries(e.fields))
    t[n] = Jt(r);
  return t;
}
function Jt(e) {
  switch (e.kind.case) {
    case "structValue":
      return Zt(e.kind.value);
    case "listValue":
      return e.kind.value.values.map(Jt);
    case "nullValue":
    case void 0:
      return null;
    default:
      return e.kind.value;
  }
}
function Qt(e) {
  const t = {
    $typeName: "google.protobuf.Value",
    kind: { case: void 0 }
  };
  switch (typeof e) {
    case "number":
      t.kind = { case: "numberValue", value: e };
      break;
    case "string":
      t.kind = { case: "stringValue", value: e };
      break;
    case "boolean":
      t.kind = { case: "boolValue", value: e };
      break;
    case "object":
      if (e === null)
        t.kind = { case: "nullValue", value: 0 };
      else if (Array.isArray(e)) {
        const n = {
          $typeName: "google.protobuf.ListValue",
          values: []
        };
        if (Array.isArray(e))
          for (const r of e)
            n.values.push(Qt(r));
        t.kind = {
          case: "listValue",
          value: n
        };
      } else
        t.kind = {
          case: "structValue",
          value: qt(e)
        };
      break;
  }
  return t;
}
const Nt = {
  readUnknownFields: !0
};
function kn(e) {
  return e ? Object.assign(Object.assign({}, Nt), e) : Nt;
}
function In(e, t, n) {
  const r = R(e, void 0, !1);
  return te(r, new ln(t), kn(n), !1, t.byteLength), r.message;
}
function te(e, t, n, r, s) {
  var i;
  const a = r ? t.len : t.pos + s;
  let c, u;
  const d = (i = e.getUnknown()) !== null && i !== void 0 ? i : [];
  for (; t.pos < a && ([c, u] = t.tag(), !(r && u == h.EndGroup)); ) {
    const I = e.findNumber(c);
    if (!I) {
      const re = t.skip(u, c);
      n.readUnknownFields && d.push({ no: c, wireType: u, data: re });
      continue;
    }
    Tn(e, t, I, u, n);
  }
  if (r && (u != h.EndGroup || c !== s))
    throw new Error("invalid end group tag");
  d.length > 0 && e.setUnknown(d);
}
function Tn(e, t, n, r, s) {
  var i;
  switch (n.fieldKind) {
    case "scalar":
      e.set(n, k(t, n.scalar, n.utf8Validation));
      break;
    case "enum":
      const a = k(t, o.INT32);
      if (n.enum.open)
        e.set(n, a);
      else if (n.enum.values.some((u) => u.number === a))
        e.set(n, a);
      else if (s.readUnknownFields) {
        const u = [];
        W(a, u);
        const d = (i = e.getUnknown()) !== null && i !== void 0 ? i : [];
        d.push({
          no: n.number,
          wireType: r,
          data: new Uint8Array(u)
        }), e.setUnknown(d);
      }
      break;
    case "message":
      e.set(n, et(t, s, n, e.get(n)));
      break;
    case "list":
      Sn(t, r, e.get(n), s);
      break;
    case "map":
      Nn(t, e.get(n), s);
      break;
  }
}
function Nn(e, t, n) {
  const r = t.field();
  let s, i;
  const a = e.uint32(), c = e.pos + a;
  for (; e.pos < c; ) {
    const [u] = e.tag();
    switch (u) {
      case 1:
        s = k(e, r.mapKey, r.utf8Validation);
        break;
      case 2:
        switch (r.mapKind) {
          case "scalar":
            i = k(e, r.scalar, r.utf8Validation);
            break;
          case "enum":
            i = e.int32();
            break;
          case "message":
            i = et(e, n, r);
            break;
        }
        break;
    }
  }
  if (s === void 0 && (s = N(r.mapKey, !1)), i === void 0)
    switch (r.mapKind) {
      case "scalar":
        i = N(r.scalar, !1);
        break;
      case "enum":
        i = r.enum.values[0].number;
        break;
      case "message":
        i = R(r.message, void 0, !1);
        break;
    }
  t.set(s, i);
}
function Sn(e, t, n, r) {
  var s;
  const i = n.field();
  if (i.listKind === "message") {
    n.add(et(e, r, i));
    return;
  }
  const a = (s = i.scalar) !== null && s !== void 0 ? s : o.INT32;
  if (!(t == h.LengthDelimited && a != o.STRING && a != o.BYTES)) {
    n.add(k(e, a, i.utf8Validation));
    return;
  }
  const u = e.uint32() + e.pos;
  for (; e.pos < u; )
    n.add(k(e, a, i.utf8Validation));
}
function et(e, t, n, r) {
  const s = n.delimitedEncoding, i = r ?? R(n.message, void 0, !1);
  return te(i, e, t, s, s ? n.number : e.uint32()), i;
}
function k(e, t, n = !1) {
  switch (t) {
    case o.STRING:
      return e.string(n);
    case o.BOOL:
      return e.bool();
    case o.DOUBLE:
      return e.double();
    case o.FLOAT:
      return e.float();
    case o.INT32:
      return e.int32();
    case o.INT64:
      return e.int64();
    case o.UINT64:
      return e.uint64();
    case o.FIXED64:
      return e.fixed64();
    case o.BYTES:
      return e.bytes();
    case o.FIXED32:
      return e.fixed32();
    case o.SFIXED32:
      return e.sfixed32();
    case o.SFIXED64:
      return e.sfixed64();
    case o.SINT64:
      return e.sint64();
    case o.UINT32:
      return e.uint32();
    case o.SINT32:
      return e.sint32();
  }
}
const An = 3, St = {
  writeUnknownFields: !0
};
function _n(e) {
  return e ? Object.assign(Object.assign({}, St), e) : St;
}
function Ln(e, t, n) {
  return U(new dn(), _n(n), R(e, t)).finish();
}
function U(e, t, n) {
  var r;
  for (const s of n.sortedFields) {
    if (!n.isSet(s)) {
      if (s.presence == An)
        throw new Error(`cannot encode ${s} to binary: required field not set`);
      continue;
    }
    Fn(e, t, n, s);
  }
  if (t.writeUnknownFields)
    for (const { no: s, wireType: i, data: a } of (r = n.getUnknown()) !== null && r !== void 0 ? r : [])
      e.tag(s, i).raw(a);
  return e;
}
function Fn(e, t, n, r) {
  var s;
  switch (r.fieldKind) {
    case "scalar":
    case "enum":
      $(e, n.desc.typeName, r.name, (s = r.scalar) !== null && s !== void 0 ? s : o.INT32, r.number, n.get(r));
      break;
    case "list":
      On(e, t, r, n.get(r));
      break;
    case "message":
      ee(e, t, r, n.get(r));
      break;
    case "map":
      for (const [i, a] of n.get(r))
        Un(e, t, r, i, a);
      break;
  }
}
function $(e, t, n, r, s, i) {
  ne(e.tag(s, $n(r)), t, n, r, i);
}
function ee(e, t, n, r) {
  n.delimitedEncoding ? U(e.tag(n.number, h.StartGroup), t, r).tag(n.number, h.EndGroup) : U(e.tag(n.number, h.LengthDelimited).fork(), t, r).join();
}
function On(e, t, n, r) {
  var s;
  if (n.listKind == "message") {
    for (const a of r)
      ee(e, t, n, a);
    return;
  }
  const i = (s = n.scalar) !== null && s !== void 0 ? s : o.INT32;
  if (n.packed) {
    if (!r.size)
      return;
    e.tag(n.number, h.LengthDelimited).fork();
    for (const a of r)
      ne(e, n.parent.typeName, n.name, i, a);
    e.join();
    return;
  }
  for (const a of r)
    $(e, n.parent.typeName, n.name, i, n.number, a);
}
function Un(e, t, n, r, s) {
  var i;
  switch (e.tag(n.number, h.LengthDelimited).fork(), $(e, n.parent.typeName, n.name, n.mapKey, 1, r), n.mapKind) {
    case "scalar":
    case "enum":
      $(e, n.parent.typeName, n.name, (i = n.scalar) !== null && i !== void 0 ? i : o.INT32, 2, s);
      break;
    case "message":
      U(e.tag(2, h.LengthDelimited).fork(), t, s).join();
      break;
  }
  e.join();
}
function ne(e, t, n, r, s) {
  try {
    switch (r) {
      case o.STRING:
        e.string(s);
        break;
      case o.BOOL:
        e.bool(s);
        break;
      case o.DOUBLE:
        e.double(s);
        break;
      case o.FLOAT:
        e.float(s);
        break;
      case o.INT32:
        e.int32(s);
        break;
      case o.INT64:
        e.int64(s);
        break;
      case o.UINT64:
        e.uint64(s);
        break;
      case o.FIXED64:
        e.fixed64(s);
        break;
      case o.BYTES:
        e.bytes(s);
        break;
      case o.FIXED32:
        e.fixed32(s);
        break;
      case o.SFIXED32:
        e.sfixed32(s);
        break;
      case o.SFIXED64:
        e.sfixed64(s);
        break;
      case o.SINT64:
        e.sint64(s);
        break;
      case o.UINT32:
        e.uint32(s);
        break;
      case o.SINT32:
        e.sint32(s);
        break;
    }
  } catch (i) {
    throw i instanceof Error ? new Error(`cannot encode field ${t}.${n} to binary: ${i.message}`) : i;
  }
}
function $n(e) {
  switch (e) {
    case o.BYTES:
    case o.STRING:
      return h.LengthDelimited;
    case o.DOUBLE:
    case o.FIXED64:
    case o.SFIXED64:
      return h.Bit64;
    case o.FIXED32:
    case o.SFIXED32:
    case o.FLOAT:
      return h.Bit32;
    default:
      return h.Varint;
  }
}
class Kn {
  /** @param schema codegen 出力の proto message descriptor */
  constructor(t) {
    this.schema = t;
  }
  format = "proto";
  encode(t) {
    try {
      return Ln(this.schema, t);
    } catch (n) {
      throw new st(
        `proto encode failed for ${this.schema.typeName}: ${At(n)}`,
        { cause: n }
      );
    }
  }
  decode(t) {
    try {
      return In(this.schema, t);
    } catch (n) {
      throw new st(
        `proto decode failed for ${this.schema.typeName}: ${At(n)}`,
        { cause: n }
      );
    }
  }
}
function At(e) {
  return e instanceof Error ? e.message : String(e);
}
const xn = 3e3;
class Rn {
  #t;
  #n;
  #r;
  #e;
  #s = !1;
  /** @internal `connect()` から呼ぶ。 */
  constructor(t, n = x, r) {
    this.#t = t, this.#n = new Pe(t), this.#r = n, this.#e = r;
  }
  /**
   * connect 時に受信した server identity (= 自己紹介)。
   *
   * `awaitIdentity: false` で接続した / handshake が来なかった場合は
   * `undefined`。
   */
  serverIdentity() {
    return this.#e;
  }
  /** Connection lifecycle event の購読 (= connected / disconnected / error) */
  events() {
    return this.#t.events();
  }
  /**
   * Stream channel を開設 (= bidi stream を 1 本 open、 request/response + event)。
   *
   * open handshake (= `open` frame → server `open_ack`) を行い、 server peer が
   * stream を accept したことを確認してから resolve する。 `openTimeoutMs` 内に
   * accept されなければ reject + stream を tear down する (= no-accept signal)。
   */
  async openChannel(t, n = $t) {
    if (this.#s) throw new Error("client is closed");
    const r = await this.#t.openBidiStream(), s = new xe(t, r, this.#r);
    try {
      await s.waitAccepted(n);
    } catch (i) {
      throw await s.close().catch(() => {
      }), i;
    }
    return s;
  }
  /** Datagram channel を開設 (= 共有 datagram path、 broadcast event のみ) */
  openDatagramChannel(t) {
    if (this.#s) throw new Error("client is closed");
    return new Me(t, this.#t, this.#n, this.#r);
  }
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
  async authenticate(t) {
    if (this.#s) throw new Error("client is closed");
    const n = await this.openChannel(Ke);
    try {
      if ((await n.request(
        xt,
        Ce(t)
      )).ok !== !0)
        throw new Error("authentication denied by server verifier");
    } finally {
      await n.close().catch(() => {
      });
    }
  }
  /** Connection を閉じる (= dispatcher 停止 + 配下 channel を tear down) */
  async disconnect(t) {
    this.#s || (this.#s = !0, this.#n.stop(), await this.#t.close(t));
  }
}
const Dn = {
  webTransportAvailable: () => typeof globalThis.WebTransport == "function",
  webTransport: () => new we(),
  webSocket: () => new Fe()
};
function _t(e) {
  try {
    const { protocol: t } = new URL(e);
    return t === "ws:" || t === "wss:";
  } catch {
    return !1;
  }
}
async function Bn(e, t, n) {
  const r = new AbortController(), { signal: s } = t, i = () => r.abort(s?.reason);
  s?.aborted === !0 ? i() : s?.addEventListener("abort", i, { once: !0 });
  const a = setTimeout(() => {
    r.abort(
      new w(
        `WebTransport did not connect within ${n}ms`,
        "transport"
      )
    );
  }, n);
  try {
    return await e.connect({ ...t, signal: r.signal });
  } catch (c) {
    throw s?.removeEventListener("abort", i), c;
  } finally {
    clearTimeout(a);
  }
}
async function Mn(e, t) {
  if (e.transport !== void 0) return e.transport.connect(e);
  if (_t(e.url)) return t.webSocket().connect(e);
  const n = e.fallbackWebsocketUrl;
  if (n === void 0) return t.webTransport().connect(e);
  if (!_t(n))
    throw new Error(
      `fallbackWebsocketUrl must be a ws:// or wss:// URL; got "${n}"`
    );
  const r = { ...e, url: n };
  if (!t.webTransportAvailable())
    return t.webSocket().connect(r);
  const s = () => e.signal?.aborted === !0;
  let i;
  try {
    return await Bn(
      t.webTransport(),
      e,
      e.webTransportTimeoutMs ?? xn
    );
  } catch (a) {
    if (s()) throw a;
    i = a;
  }
  try {
    return await t.webSocket().connect(r);
  } catch (a) {
    throw s() ? a : new ue(i, a);
  }
}
async function Cn(e) {
  return vn(e, Dn);
}
async function vn(e, t) {
  const n = await Mn(e, t), r = e.codec ?? x;
  let s;
  if (e.awaitIdentity !== !1)
    try {
      s = await je(
        n,
        e.identityTimeoutMs ?? Rt
      );
    } catch {
      s = void 0;
    }
  const i = new Rn(n, r, s);
  if (e.credential !== void 0)
    try {
      await i.authenticate(e.credential);
    } catch (a) {
      throw await i.disconnect().catch(() => {
      }), a;
    }
  return i;
}
const Xn = "1.2.0";
export {
  xt as AUTHENTICATE_METHOD,
  Ke as AUTH_CHANNEL_META,
  Ve as AUTH_CHANNEL_NAME,
  L as AsyncQueue,
  st as CodecError,
  Rt as DEFAULT_IDENTITY_TIMEOUT_MS,
  xn as DEFAULT_WEBTRANSPORT_TIMEOUT_MS,
  Me as DatagramChannelImpl,
  Pe as DatagramDispatcher,
  ve as DispatcherInner,
  Vn as ERROR_CATEGORIES,
  Gn as FRAME_TYPE_PROTOCOL,
  Hn as FRAME_TYPE_RAW,
  se as JsonCodec,
  rt as MSG_TYPE_ERROR,
  oe as MSG_TYPE_EVENT,
  nt as MSG_TYPE_REQUEST,
  ie as MSG_TYPE_RESPONSE,
  m as MuxProtocolError,
  Yn as PACKET_VERSION,
  Kn as ProtoCodec,
  ue as TransportFallbackError,
  xe as UnisonChannelImpl,
  Rn as UnisonClient,
  w as UnisonTransportError,
  Xn as VERSION,
  B as WEBSOCKET_SUBPROTOCOL,
  Ae as WebSocketConnection,
  Fe as WebSocketTransport,
  ce as WebSocketUnsupportedError,
  we as WebTransportClient,
  me as WebTransportConnection,
  ae as WebTransportUnsupportedError,
  Cn as connect,
  pe as connectTransport,
  Oe as connectWebSocket,
  zn as decodePacket,
  qn as decodePacketHeader,
  Zn as decodeProtocolMessage,
  Ft as decodeTypedFrame,
  Jn as encodePacket,
  Qn as encodePacketHeader,
  D as encodeProtocolFrame,
  tr as encodeProtocolMessage,
  er as encodeRawFrame,
  De as encodeVarint,
  nr as messageTypeName,
  rr as messageTypeValue,
  sr as newPacketHeader,
  je as performIdentityHandshake,
  Lt as readFrames,
  We as readIdentity,
  Ce as toAuthenticateRequest
};
//# sourceMappingURL=index.js.map
