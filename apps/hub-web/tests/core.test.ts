import { describe, expect, test } from "bun:test";
import { appRemoteUrl, readConfig } from "../src/config";
import { unisonEndpoints } from "../src/endpoints";
import { roomSlugFromHash, safeReturnTo } from "../src/route";
import {
  classifyRoomEvent,
  enrolledMachineHandles,
  mergeMessages,
  resolveMessageTarget,
  senderLabel,
} from "../src/room-events";
import {
  beginLogin,
  completeLogin,
  currentToken,
  logout,
  memoryStorage,
  tokenClaims,
} from "../src/auth";
import { formatWhen } from "../src/format";
import {
  fieldSlugPlaceholder,
  floorBurstDiveUrl,
  isValidFieldSlug,
  normalizeFieldSlug,
  slugifyFieldTitle,
  venuePhase,
} from "../src/field-venue";

const b64url = (s: string) =>
  Buffer.from(s).toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const jwt = (claims: Record<string, unknown>) =>
  `${b64url('{"alg":"none"}')}.${b64url(JSON.stringify(claims))}.sig`;

const AUTH = {
  issuer: "https://id.creo-memories.in/",
  clientId: "client-1",
  audience: "https://id.anycreative.tech",
  redirectUri: "https://hub.chronista.club/settings",
};

describe("config", () => {
  test("reads the JSON island and tolerates a missing one", () => {
    const doc = {
      getElementById: (id: string) =>
        id === "hub-cfg"
          ? { textContent: '{"route":{"page":"frontdoor","handle":"anycreative"},"auth":null,"unison":{"websocketPath":"/unison","webTransportUrl":null},"version":"0.15.0"}' }
          : null,
    } as unknown as Document;
    const cfg = readConfig(doc);
    expect(cfg.route).toEqual({ page: "frontdoor", handle: "anycreative" });
    expect(cfg.auth).toBeNull();
    expect(cfg.features?.fields).toBe(false);
    const withFields = readConfig({
      getElementById: (id: string) =>
        id === "hub-cfg"
          ? { textContent: '{"route":{"page":"top"},"auth":null,"unison":{"websocketPath":"/unison","webTransportUrl":null},"features":{"fields":true}}' }
          : null,
    } as unknown as Document);
    expect(withFields.features?.fields).toBe(true);
    const empty = readConfig({ getElementById: () => null } as unknown as Document);
    expect(empty.route.page).toBe("notFound");
    expect(empty.unison.websocketPath).toBe("/unison");
    expect(empty.features?.fields).toBe(false);
  });

  test("derives WebUI /remote endpoint for Creo Apps", () => {
    expect(
      appRemoteUrl({
        appId: "creo-memories",
        name: "Creo Memories",
        description: null,
        iconUrl: null,
        homeUrl: "https://app.creo-memories.in/",
        loginUrl: "https://app.creo-memories.in/auth/login",
      }),
    ).toBe("https://app.creo-memories.in/remote");
    expect(
      appRemoteUrl({
        appId: "custom",
        name: "Custom",
        description: null,
        iconUrl: null,
        homeUrl: "https://custom.example",
        remoteUrl: "https://custom.example/remote",
        loginUrl: "https://custom.example/login",
      }),
    ).toBe("https://custom.example/remote");
    expect(
      appRemoteUrl({
        appId: "login-only",
        name: "Login Only",
        description: null,
        iconUrl: null,
        homeUrl: null,
        loginUrl: "https://only.example/auth/login",
      }),
    ).toBe("https://only.example/auth/login");
    expect(
      appRemoteUrl({
        appId: "evil",
        name: "Evil",
        description: null,
        iconUrl: null,
        homeUrl: "javascript:alert(1)",
        loginUrl: "javascript:alert(1)",
      }),
    ).toBeNull();
  });
});

describe("endpoints", () => {
  const unison = { websocketPath: "/unison", webTransportUrl: null as string | null };
  test("https pages use wss on the same host", () => {
    expect(unisonEndpoints(unison, { protocol: "https:", host: "hub.chronista.club" })).toEqual({
      url: "wss://hub.chronista.club/unison",
    });
  });
  test("plain http (loopback dev) uses ws", () => {
    expect(unisonEndpoints(unison, { protocol: "http:", host: "localhost:3000" })).toEqual({
      url: "ws://localhost:3000/unison",
    });
  });
  test("WebTransport first, WebSocket as the fallback", () => {
    expect(
      unisonEndpoints(
        { ...unison, webTransportUrl: "https://hub.chronista.club:4433/" },
        { protocol: "https:", host: "hub.chronista.club" },
      ),
    ).toEqual({
      url: "https://hub.chronista.club:4433/",
      fallbackWebsocketUrl: "wss://hub.chronista.club/unison",
    });
  });
});

describe("route", () => {
  test("room slug comes from the hash and must be a slug", () => {
    expect(roomSlugFromHash("#center")).toBe("center");
    expect(roomSlugFromHash("#Center")).toBe("center");
    expect(roomSlugFromHash("")).toBeNull();
    expect(roomSlugFromHash("#")).toBeNull();
    expect(roomSlugFromHash("#<script>")).toBeNull();
		expect(roomSlugFromHash("#%E0%A4%A")).toBeNull();
  });
  test("returnTo only allows same-origin paths", () => {
    expect(safeReturnTo("/@anycreative#center")).toBe("/@anycreative#center");
    expect(safeReturnTo("//evil.example/")).toBe("/");
    expect(safeReturnTo("https://evil.example/")).toBe("/");
    expect(safeReturnTo("/\\evil.example")).toBe("/");
    expect(safeReturnTo("javascript:alert(1)")).toBe("/");
    expect(safeReturnTo(null)).toBe("/");
  });
});

describe("room events", () => {
  test("payloads are told apart by shape", () => {
    expect(classifyRoomEvent({ event: "snapshot", roomId: "rm", lastSeq: 0, messages: [] }).kind).toBe(
      "snapshot",
    );
    expect(classifyRoomEvent({ msgId: "m", roomId: "rm", seq: 3, body: "x", deleted: false }).kind).toBe(
      "message",
    );
    expect(classifyRoomEvent({ roomId: "rm", reason: "block_changed" })).toEqual({
      kind: "visibility_changed",
      roomId: "rm",
    });
    expect(classifyRoomEvent({ roomId: "rm" }).kind).toBe("revoked");
    expect(classifyRoomEvent({ nope: 1 }).kind).toBe("unknown");
  });
  test("merge keeps seq order and replaces tombstones in place", () => {
    const m = (seq: number, body: string | null, deleted = false) => ({
      msgId: `m${seq}`,
      roomId: "rm",
      seq,
      senderKind: "human",
      senderId: "usr_a",
      body,
      target: null,
      deleted,
      createdAt: "2026-12-15T00:00:00Z",
      deletedAt: null,
    });
    const merged = mergeMessages([m(1, "a"), m(2, "b")], [m(3, "c"), m(2, null, true), m(1, "a")]);
    expect(merged.map((x) => x.seq)).toEqual([1, 2, 3]);
    expect(merged[1].deleted).toBe(true);
    expect(merged[1].body).toBeNull();
  });
  test("sender label prefers you, then @handle, and never shows a raw usr_ id", () => {
    const m = (senderKind: string, senderId: string, senderHandle?: string) => ({
      msgId: "m1",
      roomId: "rm",
      seq: 1,
      senderKind,
      senderId,
      body: "hi",
      target: null,
      deleted: false,
      createdAt: "2026-12-24T00:00:00Z",
      deletedAt: null,
      ...(senderHandle === undefined ? {} : { senderHandle }),
    });
    expect(senderLabel(m("human", "usr_me", "mako"), "usr_me")).toBe("あなた");
    expect(senderLabel(m("human", "usr_bob1234", "bob"), "usr_me")).toBe("@bob");
    expect(senderLabel(m("human", "usr_bob1234", "bob"), undefined)).toBe("@bob");
    // 旧サーバー（senderHandle 無し）・handle 未取得は従来どおり短い ID
    expect(senderLabel(m("human", "usr_bob1234"), "usr_me")).toBe("…1234");
    expect(senderLabel(m("human", "usr_bob1234", ""), "usr_me")).toBe("…1234");
    // Machine の発言は人として解決せず、senderHandle があればマシン名を併記する
    expect(senderLabel(m("machine", "nd_machine"), "usr_me")).toBe("Machine");
    expect(senderLabel(m("machine", "nd_machine", "mito-mac.local"), "usr_me")).toBe(
      "@mito-mac.local (Machine)",
    );
    // 退会済みユーザーは human のみ「退会済みユーザー」と表示する
    expect(senderLabel(m("human", "deleted"), "usr_me")).toBe("退会済みユーザー");
    expect(senderLabel(m("machine", "deleted"), "usr_me")).toBe("Machine");
  });
  test("resolveMessageTarget maps enrolled machine mentions and ignores human mentions", () => {
    const handles = enrolledMachineHandles(["nd_1", "nd_2"], {
      nd_1: "mito-mac.local",
      nd_2: "mito-mba.local",
    });
    expect(handles).toEqual(["mito-mac.local", "mito-mba.local"]);
    expect(resolveMessageTarget("agent@mito-mac.local", "@mito-mba hi", handles)).toBe(
      "agent@mito-mac.local",
    );
    expect(resolveMessageTarget(null, "@machine 状況は？", handles)).toBe("agent@machine");
    expect(resolveMessageTarget(null, "@mito-mac.local ビルドして", handles)).toBe(
      "agent@mito-mac.local",
    );
    expect(resolveMessageTarget(null, "@mito-mba バッテリーは？", handles)).toBe(
      "agent@mito-mba.local",
    );
    expect(resolveMessageTarget(null, "@bob こんにちは", handles)).toBeNull();
  });
});

describe("auth (PKCE)", () => {
  test("login stores verifier/state/returnTo and builds the authorize URL", async () => {
    const store = memoryStorage();
    let went = "";
    await beginLogin(AUTH, "/@anycreative#center", { storage: store, assign: (u) => (went = u) });
    const u = new URL(went);
    expect(u.origin + u.pathname).toBe("https://id.creo-memories.in/authorize");
    expect(u.searchParams.get("client_id")).toBe("client-1");
    expect(u.searchParams.get("redirect_uri")).toBe(AUTH.redirectUri);
    expect(u.searchParams.get("code_challenge_method")).toBe("S256");
    expect(u.searchParams.get("audience")).toBe(AUTH.audience);
    expect(u.searchParams.get("state")).toBe(store.getItem("hub.auth.pkce_state"));
    expect(store.getItem("hub.auth.return_to")).toBe("/@anycreative#center");
  });

  test("completing login exchanges the code once and returns to the saved path", async () => {
    const store = memoryStorage();
    await beginLogin(AUTH, "/@anycreative", { storage: store, assign: () => {} });
    const state = store.getItem("hub.auth.pkce_state")!;
    const verifier = store.getItem("hub.auth.pkce_verifier")!;
    const token = jwt({ sub: "s", exp: Math.floor(Date.now() / 1000) + 3600 });
    const calls: { url: string; body: string }[] = [];
    const fetcher = async (url: string | URL, init?: RequestInit) => {
      calls.push({ url: String(url), body: String(init?.body) });
      return new Response(JSON.stringify({ access_token: token, id_token: jwt({ name: "みと" }) }));
    };
    const back = await completeLogin(AUTH, `?code=abc&state=${state}`, { storage: store, fetch: fetcher });
    expect(back).toBe("/@anycreative");
    expect(calls[0].url).toBe("https://id.creo-memories.in/oauth/token");
    expect(calls[0].body).toContain(`code_verifier=${verifier}`);
    expect(currentToken(store)).toBe(token);
    expect(store.getItem("hub.auth.pkce_verifier")).toBeNull();
    expect(tokenClaims(store).name).toBe("みと");
    logout(store);
    expect(currentToken(store)).toBeNull();
  });

  test("a mismatched state is refused and nothing is stored", async () => {
    const store = memoryStorage();
    await beginLogin(AUTH, "/", { storage: store, assign: () => {} });
    const fetcher = async () => new Response("{}");
    await expect(completeLogin(AUTH, "?code=abc&state=forged", { storage: store, fetch: fetcher })).rejects.toThrow(
      "ログインの戻りが一致しません",
    );
    expect(currentToken(store)).toBeNull();
  });

  test("an expired access token is forgotten", () => {
    const store = memoryStorage();
    store.setItem("hub.auth.access_token", jwt({ sub: "s", exp: 1 }));
    expect(currentToken(store)).toBeNull();
    expect(store.getItem("hub.auth.access_token")).toBeNull();
  });
});

describe("format", () => {
  test("dates read in Japanese", () => {
    expect(formatWhen("2026-12-15T03:04:00Z", "Asia/Tokyo")).toBe("2026年12月15日 12:04");
    expect(formatWhen("not a date")).toBe("");
  });
});

describe("field venue (@handle~slug)", () => {
  test("normalizes fullwidth tildes and leading @handle~ prefixes into canonical slug", () => {
    expect(normalizeFieldSlug("Party2027")).toBe("party2027");
    expect(normalizeFieldSlug("~Party2027")).toBe("party2027");
    expect(normalizeFieldSlug("〜Party-2027")).toBe("party-2027");
    expect(normalizeFieldSlug("～studio")).toBe("studio");
    expect(normalizeFieldSlug("@anycreative〜Live-Floor")).toBe("live-floor");
    expect(isValidFieldSlug("party-2027")).toBe(true);
    expect(isValidFieldSlug("-bad")).toBe(false);
    expect(isValidFieldSlug("")).toBe(false);
  });

  test("builds floorburst://dive deep links with and without join ticket", () => {
    const guestRecord: import("../src/types").FieldRecord = {
      fieldId: "fld_party",
      ownerUser: "usr_anycreative",
      ownerHandle: "anycreative",
      canonicalAddress: "@anycreative~party2027",
      slug: "party2027",
      title: "Midnight Burst",
      description: null,
      visibility: "public",
      roomId: null,
      createdBy: "usr_mito",
      createdAt: "2026-12-28T00:00:00Z",
      updatedAt: "2026-12-28T00:00:00Z",
      liveness: "connected",
      graceUntil: null,
      occupancy: 12,
      performer: "DJ Mako",
    };
    const ticket: import("../src/types").FieldJoinTicket = {
      fieldId: guestRecord.fieldId,
      field: guestRecord.canonicalAddress,
      title: guestRecord.title,
      role: "audience",
      endpoints: [{ addr: "203.0.113.10:4433" }],
      joinToken: "eyJhbGciOiJFZERTQSJ9.payload.sig",
      expiresAt: 1798419900,
    };
    expect(floorBurstDiveUrl(guestRecord.canonicalAddress)).toBe(
      "floorburst://dive?field=@anycreative~party2027",
    );
    expect(floorBurstDiveUrl(ticket.field, ticket)).toBe(
      "floorburst://dive?field=@anycreative~party2027&host=203.0.113.10%3A4433&token=eyJhbGciOiJFZERTQSJ9.payload.sig",
    );
  });

  test("derives venue phase across upcoming, live, grace, and ended", () => {
    expect(venuePhase("offline", false)).toBe("upcoming");
    expect(venuePhase("connected", false)).toBe("live");
    expect(venuePhase("grace", true)).toBe("grace");
    expect(venuePhase("offline", true)).toBe("ended");
  });

  test("derives Plan-2 slug placeholder from title and visibility", () => {
    expect(slugifyFieldTitle("Midnight Burst 2027!")).toBe("midnight-burst-2027");
    expect(slugifyFieldTitle("日曜セッション")).toBeNull();
    expect(fieldSlugPlaceholder("Midnight Burst", "public")).toBe(
      "midnight-burst（空欄でこの名前）",
    );
    expect(fieldSlugPlaceholder("日曜セッション", "public")).toBe(
      "空欄でランダム採番",
    );
    expect(fieldSlugPlaceholder("Midnight Burst", "private")).toBe(
      "空欄でランダム採番",
    );
    expect(fieldSlugPlaceholder("Midnight Burst", "shared")).toBe(
      "空欄でランダム採番",
    );
  });
});
