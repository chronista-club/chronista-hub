class V {
  #t = [];
  /** 値待ちで suspend した consumer の resolver */
  #e;
  #r = !1;
  /** 未消費のまま溜まっている値の数 (= producer 側の上限判定用) */
  get size() {
    return this.#t.length;
  }
  /** 値を 1 件投入 (= 待機中 consumer があれば即配送) */
  push(e) {
    if (!this.#r)
      if (this.#e !== void 0) {
        const t = this.#e;
        this.#e = void 0, t({ value: e, done: !1 });
      } else
        this.#t.push(e);
  }
  /** queue を終端 (= 以降の `next()` は done、 待機中 consumer を解放) */
  end() {
    if (!this.#r && (this.#r = !0, this.#e !== void 0)) {
      const e = this.#e;
      this.#e = void 0, e({ value: void 0, done: !0 });
    }
  }
  next() {
    const e = this.#t.shift();
    return e !== void 0 ? Promise.resolve({ value: e, done: !1 }) : this.#r ? Promise.resolve({ value: void 0, done: !0 }) : new Promise((t) => {
      this.#e = t;
    });
  }
  /** consumer が `break` した時の cleanup hook (= queue 終端) */
  return() {
    return this.end(), Promise.resolve({ value: void 0, done: !0 });
  }
  [Symbol.asyncIterator]() {
    return this;
  }
}
class a extends Error {
  constructor(e, t) {
    super(e, t), this.name = new.target.name;
  }
}
const N = new TextEncoder(), k = new TextDecoder("utf-8", { fatal: !0 });
class d {
  format = "json";
  /** 状態を持たない共有 instance (= 全 channel で再利用可) */
  static shared = new d();
  encode(e) {
    try {
      return N.encode(JSON.stringify(e));
    } catch (t) {
      throw new a(`JSON encode failed: ${i(t)}`, { cause: t });
    }
  }
  decode(e) {
    let t;
    try {
      t = k.decode(e);
    } catch (r) {
      throw new a(`invalid UTF-8 in JSON payload: ${i(r)}`, {
        cause: r
      });
    }
    try {
      return JSON.parse(t);
    } catch (r) {
      throw new a(`JSON decode failed: ${i(r)}`, { cause: r });
    }
  }
}
function i(n) {
  return n instanceof Error ? n.message : String(n);
}
const P = new TextEncoder(), I = new TextDecoder("utf-8", { fatal: !0 }), c = 0, f = 2;
class h {
  #t = [];
  /** 生 byte を 1 個追加 */
  #e(e) {
    this.#t.push(e & 255);
  }
  /** LEB128 unsigned varint を追加 (= bigint で 64bit 安全) */
  #r(e) {
    let t = e;
    for (; t >= 0x80n; )
      this.#e(Number(t & 0x7fn) | 128), t >>= 7n;
    this.#e(Number(t));
  }
  /** field tag = (fieldNo << 3) | wireType */
  #n(e, t) {
    this.#r(BigInt(e << 3 | t));
  }
  /** uint32 field (= zero なら skip、 proto3 implicit presence) */
  uint32(e, t) {
    t !== 0 && (this.#n(e, c), this.#r(BigInt(t >>> 0)));
  }
  /** uint64 field (= zero なら skip)。 `value` は number か bigint */
  uint64(e, t) {
    const r = typeof t == "bigint" ? t : BigInt(Math.trunc(t));
    r !== 0n && (this.#n(e, c), this.#r(r));
  }
  /** enum field (= uint32 と同じ wire、 zero なら skip) */
  enum(e, t) {
    this.uint32(e, t);
  }
  /** bytes field (= 空なら skip) */
  bytes(e, t) {
    if (t.length !== 0) {
      this.#n(e, f), this.#r(BigInt(t.length));
      for (const r of t) this.#e(r);
    }
  }
  /** string field (= 空なら skip) */
  string(e, t) {
    t.length !== 0 && this.bytes(e, P.encode(t));
  }
  /** 蓄積した byte 列を確定する */
  finish() {
    return Uint8Array.from(this.#t);
  }
}
class l {
  #t;
  #e = 0;
  constructor(e) {
    this.#t = e;
  }
  /** 残り byte があるか */
  get hasMore() {
    return this.#e < this.#t.length;
  }
  /** LEB128 varint を 1 個読む */
  #r() {
    let e = 0n, t = 0n;
    for (; ; ) {
      if (this.#e >= this.#t.length)
        throw new Error("proto: varint overruns buffer");
      const r = this.#t[this.#e++];
      if (e |= BigInt(r & 127) << t, (r & 128) === 0) return e;
      if (t += 7n, t > 70n) throw new Error("proto: varint too long");
    }
  }
  /** 次の field を 1 個読む (= 無ければ null) */
  next() {
    if (!this.hasMore) return null;
    const e = this.#r(), t = Number(e >> 3n), r = Number(e & 0x7n);
    if (r === c)
      return { fieldNo: t, wireType: r, varint: this.#r() };
    if (r === f) {
      const s = Number(this.#r());
      if (this.#e + s > this.#t.length)
        throw new Error("proto: LEN field overruns buffer");
      const o = this.#t.subarray(this.#e, this.#e + s);
      return this.#e += s, { fieldNo: t, wireType: r, bytes: o };
    }
    if (r === 1)
      return this.#e += 8, { fieldNo: t, wireType: r };
    if (r === 5)
      return this.#e += 4, { fieldNo: t, wireType: r };
    throw new Error(`proto: unsupported wire type ${r}`);
  }
}
function x(n) {
  return I.decode(n);
}
const A = 1, m = 0, L = 1;
function g(n = m) {
  return {
    version: A,
    packetType: n,
    flags: 0,
    payloadLength: 0,
    compressedLength: 0,
    sequenceNumber: 0,
    timestamp: 0,
    streamId: 0,
    messageId: 0,
    responseTo: 0,
    correlationId: new Uint8Array(0)
  };
}
function S(n) {
  const e = new h();
  return e.uint32(1, n.version), e.uint32(2, n.packetType), e.uint32(3, n.flags), e.uint32(4, n.payloadLength), e.uint32(5, n.compressedLength), e.uint64(6, n.sequenceNumber), e.uint64(7, n.timestamp), e.uint64(8, n.streamId), e.uint64(9, n.messageId), e.uint64(10, n.responseTo), e.bytes(11, n.correlationId), e.finish();
}
function _(n) {
  const e = g();
  e.version = 0, e.packetType = 0;
  const t = new l(n);
  for (let r = t.next(); r !== null; r = t.next())
    switch (r.fieldNo) {
      case 1:
        e.version = Number(r.varint ?? 0n);
        break;
      case 2:
        e.packetType = Number(r.varint ?? 0n);
        break;
      case 3:
        e.flags = Number(r.varint ?? 0n);
        break;
      case 4:
        e.payloadLength = Number(r.varint ?? 0n);
        break;
      case 5:
        e.compressedLength = Number(r.varint ?? 0n);
        break;
      case 6:
        e.sequenceNumber = Number(r.varint ?? 0n);
        break;
      case 7:
        e.timestamp = Number(r.varint ?? 0n);
        break;
      case 8:
        e.streamId = Number(r.varint ?? 0n);
        break;
      case 9:
        e.messageId = Number(r.varint ?? 0n);
        break;
      case 10:
        e.responseTo = Number(r.varint ?? 0n);
        break;
      case 11:
        e.correlationId = r.bytes ?? new Uint8Array(0);
        break;
    }
  return e;
}
function R(n) {
  return n.compressedLength > 0 && (n.flags & L) !== 0;
}
function M(n) {
  return n.compressedLength > 0 ? n.compressedLength : n.payloadLength;
}
function U(n, e = {}) {
  const t = g(
    e.packetType ?? m
  );
  t.payloadLength = n.length, t.compressedLength = 0, t.sequenceNumber = e.sequenceNumber ?? 0, t.streamId = e.streamId ?? 0, t.messageId = e.messageId ?? 0, t.responseTo = e.responseTo ?? 0, e.correlationId !== void 0 && (t.correlationId = e.correlationId);
  const r = S(t), s = new Uint8Array(4 + r.length + n.length);
  return new DataView(s.buffer).setUint32(0, r.length, !1), s.set(r, 4), s.set(n, 4 + r.length), s;
}
function O(n) {
  if (n.length < 4)
    throw new Error("packet: too short for u32 header_len prefix");
  const e = new DataView(
    n.buffer,
    n.byteOffset,
    n.byteLength
  ).getUint32(0, !1);
  if (n.length < 4 + e)
    throw new Error("packet: declared header_len overruns buffer");
  const t = _(n.subarray(4, 4 + e)), r = n.subarray(4 + e), s = M(t);
  if (r.length !== s)
    throw new Error(
      `packet: payload size ${r.length} != header-declared ${s}`
    );
  if (R(t))
    throw new Error(
      "packet: zstd-compressed payload not supported by TS client yet (= Phase 6d adds zstd decode; current fixtures stay < 2KB / uncompressed)"
    );
  return { header: t, payload: r };
}
const p = 0, w = 1, y = 2, b = 3;
function $(n) {
  switch (n) {
    case w:
      return "response";
    case y:
      return "event";
    case b:
      return "error";
    default:
      return "request";
  }
}
function C(n) {
  switch (n) {
    case "response":
      return w;
    case "event":
      return y;
    case "error":
      return b;
    default:
      return p;
  }
}
function F(n) {
  const e = new h();
  return e.uint64(1, n.id), e.string(2, n.method), e.enum(3, n.msgType), e.bytes(4, n.payload), e.finish();
}
function B(n) {
  const e = {
    id: 0,
    method: "",
    msgType: p,
    payload: new Uint8Array(0)
  }, t = new l(n);
  for (let r = t.next(); r !== null; r = t.next())
    switch (r.fieldNo) {
      case 1:
        e.id = Number(r.varint ?? 0n);
        break;
      case 2:
        e.method = r.bytes !== void 0 ? x(r.bytes) : "";
        break;
      case 3:
        e.msgType = Number(r.varint ?? 0n);
        break;
      case 4:
        e.payload = r.bytes ?? new Uint8Array(0);
        break;
    }
  return e;
}
const E = 0, v = 1, D = 8 * 1024 * 1024;
function Y(n, e = {}) {
  const t = F(n), r = U(t, e);
  return T(E, r);
}
function q(n) {
  return T(v, n);
}
function T(n, e) {
  const t = 1 + e.length, r = new Uint8Array(4 + t);
  return new DataView(r.buffer).setUint32(0, t, !1), r[4] = n & 255, r.set(e, 5), r;
}
function J(n) {
  if (n.length < 1)
    throw new Error("frame: empty typed frame (missing type tag)");
  const e = n[0], t = n.subarray(1);
  if (e === E) {
    const { payload: r } = O(t);
    return { type: "protocol", message: B(r) };
  }
  if (e === v)
    return { type: "raw", data: t };
  throw new Error(`frame: unknown frame type tag 0x${e.toString(16)}`);
}
async function* z(n) {
  const e = n.getReader();
  let t = new Uint8Array(0);
  try {
    for (; ; ) {
      for (; t.length < 4; ) {
        const { value: s, done: o } = await e.read();
        if (o) return;
        s !== void 0 && (t = u(t, s));
      }
      const r = new DataView(
        t.buffer,
        t.byteOffset,
        t.byteLength
      ).getUint32(0, !1);
      if (r === 0) throw new Error("frame: empty frame");
      if (r > D)
        throw new Error(`frame: too large (${r} bytes)`);
      for (; t.length < 4 + r; ) {
        const { value: s, done: o } = await e.read();
        if (o) return;
        s !== void 0 && (t = u(t, s));
      }
      yield t.subarray(4, 4 + r), t = t.slice(4 + r);
    }
  } finally {
    e.releaseLock();
  }
}
function u(n, e) {
  const t = new Uint8Array(n.length + e.length);
  return t.set(n, 0), t.set(e, n.length), t;
}
export {
  V as A,
  a as C,
  E as F,
  d as J,
  b as M,
  A as P,
  v as a,
  y as b,
  p as c,
  w as d,
  O as e,
  _ as f,
  B as g,
  J as h,
  U as i,
  S as j,
  Y as k,
  F as l,
  q as m,
  $ as n,
  C as o,
  g as p,
  z as r
};
//# sourceMappingURL=frame-B0ngP3cY.js.map
