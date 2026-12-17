import { describe, expect, test } from "bun:test";
import { flush } from "solid-js";
import { memoryStorage } from "../src/auth";
import type { HubConfig } from "../src/config";
import type { HubApi } from "../src/hub";
import { createSession } from "../src/session";

const CFG: HubConfig = {
	route: { page: "frontdoor", handle: "a" },
	auth: {
		issuer: "https://id.creo-memories.in/",
		clientId: "c",
		audience: "https://id.anycreative.tech",
		redirectUri: "https://hub.chronista.club/settings",
	},
	unison: { websocketPath: "/unison", webTransportUrl: null },
	officials: [],
};

class Hub implements HubApi {
	closed = false;
	#drop: (() => void)[] = [];
	constructor(readonly authenticated: boolean) {}
	async call<T>(): Promise<T> {
		return {} as T;
	}
	async subscribeRoom(): Promise<never> {
		throw new Error("unused");
	}
	onDisconnect(fn: () => void) {
		this.#drop.push(fn);
	}
	drop() {
		for (const fn of this.#drop) fn();
	}
	async close() {
		this.closed = true;
	}
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

function session(retryMs = 30) {
	const storage = memoryStorage();
	const hubs: Hub[] = [];
	const s = createSession(CFG, {
		storage,
		prefs: null,
		openHub: async () => {
			const h = new Hub(false);
			hubs.push(h);
			return { hub: h, authRejected: false };
		},
		assign: () => {},
		here: () => "/@a",
		retryMs: () => retryMs,
	});
	return { s, storage, hubs };
}

describe("pending actions (ログイン前に押したボタンの控え)", () => {
	test("a fresh login without a pending action discards a stale one", () => {
		const { s, storage } = session();
		storage.setItem(
			"hub.pending",
			JSON.stringify({ action: "follow", handle: "a" }),
		);
		s.login("/@a");
		expect(storage.getItem("hub.pending")).toBeNull();
	});

	test("a failed or cancelled login discards the pending action", () => {
		const { s, storage } = session();
		s.login("/@a", { action: "follow", handle: "a" });
		expect(storage.getItem("hub.pending")).not.toBeNull();
		s.discardPending();
		expect(s.takePending("a")).toBeNull();
	});
});

describe("connection lifecycle", () => {
	test("logging out while a reconnect is scheduled leaves exactly one live connection", async () => {
		const { s, hubs } = session(30);
		await s.connect();
		hubs[0].drop(); // 切断 → 30ms 後に再接続の予定
		flush();
		await s.logout(); // 予定より先に繋ぎ直す
		await wait(60); // 予定のタイマーが鳴っても 2 本目を張らない
		flush();
		const live = hubs.filter((h) => !h.closed);
		expect(live.length).toBe(1);
		expect(s.hub()).toBe(live[0]);
	});
});
