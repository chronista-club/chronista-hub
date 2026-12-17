import { A as d, r as u, h as f, c as b, k as r, J as E, d as h, b as l, M as p } from "./frame-B0ngP3cY.js";
function m() {
  let a, e = !1;
  const t = () => {
    if (!e) {
      e = !0;
      try {
        a.close();
      } catch {
      }
    }
  }, s = new ReadableStream({
    start: (n) => {
      a = n;
    }
  });
  return { writable: new WritableStream({
    write: (n) => {
      e || a.enqueue(n);
    },
    close: t,
    abort: t
  }), readable: s, endReadable: t };
}
function T() {
  const a = m(), e = m(), t = {
    readable: e.readable,
    writable: a.writable,
    close: async () => {
      try {
        await a.writable.close();
      } catch {
      }
      e.endReadable();
    }
  }, s = {
    readable: a.readable,
    writable: e.writable,
    close: async () => {
      try {
        await e.writable.close();
      } catch {
      }
      a.endReadable();
    }
  };
  return { client: t, server: s };
}
class c {
  constructor(e) {
    this.remoteAddr = e;
  }
  #e = new d();
  #s = new d();
  #t;
  /** server 側で accept 待ちの stream queue */
  #a = new d();
  /** この endpoint が保持する bidi stream (= connection close で連鎖 tear down) */
  #n = /* @__PURE__ */ new Set();
  #r = !1;
  /** client / server 1 ペアを生成 (= 互いに peer 参照) */
  static pair() {
    const e = new c("mock://server"), t = new c("mock://client");
    return e.#t = t, t.#t = e, e.#s.push({ type: "connected", remoteAddr: e.remoteAddr }), t.#s.push({ type: "connected", remoteAddr: t.remoteAddr }), { client: e, server: t };
  }
  async openBidiStream() {
    if (this.#r) throw new Error("connection closed");
    const { client: e, server: t } = T();
    return this.#n.add(e), this.#t && (this.#t.#a.push(t), this.#t.#n.add(t)), e;
  }
  /** server 側: peer が open した stream を受け取る (= test helper) */
  acceptStream() {
    return this.#a.next();
  }
  /** `Connection` interface 実装: peer-opened bidi stream を 1 本 accept */
  async acceptBidiStream() {
    const { value: e, done: t } = await this.#a.next();
    return t ? void 0 : e;
  }
  async sendDatagram(e) {
    if (this.#r) throw new Error("connection closed");
    this.#t && this.#t.#e.push(e.slice());
  }
  datagrams() {
    return this.#e;
  }
  events() {
    return this.#s;
  }
  async close(e = "closed") {
    if (!this.#r) {
      this.#r = !0, this.#s.push({ type: "disconnected", reason: e }), this.#s.end(), this.#e.end(), this.#a.end();
      for (const t of this.#n) await t.close().catch(() => {
      });
      this.#n.clear(), this.#t && !this.#t.#r && await this.#t.close(e);
    }
  }
}
class A {
  #e;
  /** 次の `connect()` が払い出す pair を server 側に観測できる形で生成 */
  prepare() {
    return this.#e = c.pair(), this.#e;
  }
  async connect(e) {
    const t = this.#e ?? c.pair();
    return this.#e = void 0, t.client;
  }
}
const i = E.shared, g = new TextEncoder(), w = "__channel:", y = "__channel_ack";
class R {
  constructor(e, t = () => ({ ok: !0 }), s = {}) {
    this.stream = e, this.handler = t, this.#e = e.writable.getWriter(), this.#t = s.rejectOpen ?? !1, this.#s = this.#a();
  }
  #e;
  receivedEvents = [];
  /** open probe で観測した channel 名 (= `__channel:` を剥がした後) */
  openedChannel;
  #s;
  #t;
  async #a() {
    try {
      for await (const e of u(this.stream.readable)) {
        const t = f(e);
        if (t.type !== "protocol") continue;
        const s = t.message;
        if (s.method.startsWith(w)) {
          const n = s.method.slice(w.length);
          this.openedChannel = n, await this.#n(s.id, n);
          continue;
        }
        const o = v(s.payload);
        if (s.msgType === b) {
          const n = this.handler(s.method, o);
          await this.#e.write(
            r({
              id: s.id,
              method: s.method,
              msgType: h,
              payload: i.encode(n)
            })
          );
        } else s.msgType === l && this.receivedEvents.push({ method: s.method, payload: o });
      }
    } catch {
    }
  }
  /**
   * open frame に対する `open_ack` / nack を返す (= Phase 6c)。
   *
   * accept (= default) なら `__channel_ack` Response、 `rejectOpen` 指定なら
   * `__channel_ack` Error (= channel-not-found) を open request と同 id で返す。
   */
  async #n(e, t) {
    const s = this.#t ? r({
      id: e,
      method: y,
      msgType: p,
      // key 順は Rust serde_json (= BTreeMap 既定) と合わせ alphabetical
      payload: i.encode({
        channel: t,
        error: "channel-not-found"
      })
    }) : r({
      id: e,
      method: y,
      msgType: h,
      payload: i.encode({})
    });
    await this.#e.write(s);
  }
  /** client へ server-push event を送る */
  async pushEvent(e, t) {
    await this.#e.write(
      r({
        id: 0,
        method: e,
        msgType: l,
        payload: i.encode(t)
      })
    );
  }
  /** client へ error response を送る (= 指定 request id 宛て) */
  async pushError(e, t, s) {
    await this.#e.write(
      r({
        id: e,
        method: t,
        msgType: p,
        payload: i.encode(s)
      })
    );
  }
  async close() {
    try {
      this.#e.releaseLock();
    } catch {
    }
    await this.stream.close(), await this.#s;
  }
}
function v(a) {
  return a.length === 0 ? {} : i.decode(a);
}
const S = {
  name: "test-server",
  version: "1.0.0",
  namespace: "club.chronista.test",
  channels: [
    {
      name: "control",
      direction: "bidirectional",
      lifetime: "persistent",
      status: "available"
    }
  ],
  metadata: null
};
async function P(a, e = S) {
  const t = await a.openBidiStream(), s = t.writable.getWriter();
  try {
    await s.write(
      r({
        id: 0,
        method: "__identity",
        msgType: l,
        payload: g.encode(JSON.stringify(e))
      })
    );
  } finally {
    s.releaseLock();
  }
  await t.close();
}
export {
  c as MockConnection,
  A as MockTransport,
  R as StreamServerStub,
  S as TEST_IDENTITY,
  T as makeBidiPair,
  P as sendIdentity
};
//# sourceMappingURL=testing.js.map
