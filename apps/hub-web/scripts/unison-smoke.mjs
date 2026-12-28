/**
 * Large: 実際の chronista-hub-server の `/unison` に、ブラウザと同じ TS SDK（vendor 版 `connect()`）で繋ぐ。
 * Guest のまま frontdoor.GetFrontDoor と、公開 Room（@anycreative#center）の ResolveRoom → SubscribeRoom が往復することを見る。
 *
 *   bun apps/hub-web/scripts/unison-smoke.mjs ws://127.0.0.1:3999/unison
 */
import { connect } from "@chronista-club/unison-client";

const url = process.argv[2];
if (!url) throw new Error("usage: unison-smoke.mjs <ws://host:port/unison>");

const meta = (name) => ({ name, backend: "stream", from: "client", lifetime: "persistent", events: [], requests: {} });
const fail = (msg, v) => {
  console.error(`FAIL: ${msg}`, JSON.stringify(v));
  process.exit(1);
};

const client = await connect({ url });
const identity = client.serverIdentity();
if (identity?.name !== "chronista-hub") fail("identity", identity);

const fd = await client.openChannel(meta("frontdoor"));
const door = await fd.request("GetFrontDoor", { handle: "anycreative" });
if (door.handle !== "anycreative" || door.accountType !== "organization") fail("GetFrontDoor", door);

const rooms = await client.openChannel(meta("rooms"));
const center = await rooms.request("ResolveRoom", { handle: "anycreative", slug: "center" });
if (!center.roomId || center.isPublic !== true) fail("ResolveRoom", center);

const stream = await client.openChannel(meta("rooms"));
const snap = await stream.request("SubscribeRoom", { room_id: center.roomId });
if (snap.event !== "snapshot" || !Array.isArray(snap.messages)) fail("SubscribeRoom", snap);

const guestPost = await rooms.request("SendMessage", { room_id: center.roomId, body: "guest" });
// 本番と同じ認証必須（既定）での拒否理由。
if (guestPost.error !== "authentication required (scope 'federation.read')") fail("guest must not post", guestPost);

await client.disconnect("done");
console.log(`unison-smoke: OK (${identity.name} ${identity.version}, @anycreative#center lastSeq=${snap.lastSeq})`);
