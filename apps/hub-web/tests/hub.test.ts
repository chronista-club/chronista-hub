import { describe, expect, test } from "bun:test";
import {
	MockTransport,
	StreamServerStub,
	type MockConnection,
} from "@chronista-club/unison-client/testing";
import { HubError, openHub } from "../src/hub";
import type { RoomEvent } from "../src/room-events";

type Handler = (
	method: string,
	payload: Record<string, unknown>,
) => Record<string, unknown>;

/** in-memory の Hub: 開かれた stream ごとに StreamServerStub を立てる。 */
function fakeServer(server: MockConnection, handler: Handler) {
	const stubs: StreamServerStub[] = [];
	const credentials: number[][] = [];
	void (async () => {
		for (;;) {
			const next = await server.acceptStream();
			if (next.done) return;
			stubs.push(
				new StreamServerStub(next.value, (method, payload) => {
					if (method === "Authenticate") {
						credentials.push(payload.credential as number[]);
						return { ok: true };
					}
					return handler(method, payload);
				}),
			);
		}
	})();
	return { stubs, credentials };
}

const until = async (cond: () => boolean) => {
	for (let i = 0; i < 200 && !cond(); i++)
		await new Promise((r) => setTimeout(r, 5));
	expect(cond()).toBe(true);
};

describe("openHub", () => {
	test("a guest calls channels and replies with { error } become HubError", async () => {
		const transport = new MockTransport();
		const { server } = transport.prepare();
		const srv = fakeServer(server, (method, payload) => {
			if (method === "GetFrontDoor")
				return { handle: payload.handle, accountType: "organization" };
			if (method === "ChangeHandle")
				return {
					error: "handle was changed less than 30 days ago",
					reason: "cooldown",
					until: "2027-01-10T00:00:00Z",
				};
			return { error: `unknown ${method}` };
		});
		const { hub, authRejected } = await openHub({
			endpoints: { url: "ws://localhost/unison" },
			token: null,
			transport,
			awaitIdentity: false,
		});
		expect(authRejected).toBe(false);
		expect(hub.authenticated).toBe(false);
		const door = await hub.call<{ handle: string }>(
			"frontdoor",
			"GetFrontDoor",
			{ handle: "anycreative" },
		);
		expect(door.handle).toBe("anycreative");
		// 同じチャネルは使い回す（stream は 1 本）。
		await hub.call("frontdoor", "GetFrontDoor", { handle: "chronista-club" });
		expect(
			srv.stubs.filter((s) => s.openedChannel === "frontdoor").length,
		).toBe(1);

		const err = await hub
			.call("account", "ChangeHandle", { handle: "x" })
			.catch((e) => e);
		expect(err).toBeInstanceOf(HubError);
		expect((err as HubError).reason).toBe("cooldown");
		expect((err as HubError).until).toBe("2027-01-10T00:00:00Z");
		await hub.close();
	});

	test("a token is presented once over unison.auth", async () => {
		const transport = new MockTransport();
		const { server } = transport.prepare();
		const srv = fakeServer(server, () => ({ usrId: "usr_1" }));
		const { hub } = await openHub({
			endpoints: { url: "ws://localhost/unison" },
			token: "a.b.c",
			transport,
			awaitIdentity: false,
		});
		expect(hub.authenticated).toBe(true);
		expect(srv.credentials).toEqual([
			Array.from(new TextEncoder().encode("a.b.c")),
		]);
		await hub.close();
	});

	test("a room subscription gets its own channel, a snapshot, then pushed messages", async () => {
		const transport = new MockTransport();
		const { server } = transport.prepare();
		const srv = fakeServer(server, (method) =>
			method === "SubscribeRoom"
				? {
						event: "snapshot",
						roomId: "rm_c",
						lastSeq: 1,
						messages: [{ seq: 1, msgId: "m1", roomId: "rm_c", body: "hi" }],
					}
				: { rooms: [], invites: [] },
		);
		const { hub } = await openHub({
			endpoints: { url: "ws://localhost/unison" },
			token: null,
			transport,
			awaitIdentity: false,
		});
		await hub.call("rooms", "ListRooms", {});
		const events: RoomEvent[] = [];
		const sub = await hub.subscribeRoom("rm_c", (e) => events.push(e));
		expect(sub.snapshot.lastSeq).toBe(1);
		expect(srv.stubs.filter((s) => s.openedChannel === "rooms").length).toBe(2);
		const stream = srv.stubs.findLast((s) => s.openedChannel === "rooms")!;
		await stream.pushEvent("message", {
			msgId: "m2",
			roomId: "rm_c",
			seq: 2,
			body: "yo",
			deleted: false,
		});
		await stream.pushEvent("revoked", { roomId: "rm_c" });
		await until(() => events.length === 2);
		expect(events[0]).toMatchObject({ kind: "message", message: { seq: 2 } });
		expect(events[1]).toEqual({ kind: "revoked", roomId: "rm_c" });
		await sub.close();
		await hub.close();
	});

	test("a rejected token falls back to a guest connection", async () => {
		let attempt = 0;
		const transport = {
			async connect() {
				attempt += 1;
				const t = new MockTransport();
				const { server } = t.prepare();
				void (async () => {
					for (;;) {
						const next = await server.acceptStream();
						if (next.done) return;
						new StreamServerStub(next.value, (method) =>
							method === "Authenticate" ? { ok: false } : {},
						);
					}
				})();
				return t.connect({ url: "ws://localhost/unison" });
			},
		};
		const { hub, authRejected } = await openHub({
			endpoints: { url: "ws://localhost/unison" },
			token: "expired",
			transport,
			awaitIdentity: false,
		});
		expect(authRejected).toBe(true);
		expect(hub.authenticated).toBe(false);
		expect(attempt).toBe(2);
		await hub.close();
	});

	test("a network failure keeps the token (only a verifier denial means logged out)", async () => {
		let attempt = 0;
		const transport = {
			async connect(): Promise<never> {
				attempt += 1;
				throw new Error("WebSocket closed before open");
			},
		};
		const err = await openHub({
			endpoints: { url: "ws://localhost/unison" },
			token: "still-valid",
			transport,
			awaitIdentity: false,
		}).catch((e) => e);
		expect(err).toBeInstanceOf(Error);
		expect(attempt).toBe(1);
	});
});
