import { flush } from "solid-js";
import { memoryStorage, type KeyValue } from "../../src/auth";
import type { HubConfig } from "../../src/config";
import {
	HubError,
	type ChannelName,
	type HubApi,
	type RoomSubscription,
} from "../../src/hub";
import type { RoomEvent, RoomMessage } from "../../src/room-events";
import { createSession, type Session } from "../../src/session";
import type { FrontDoor, Me } from "../../src/types";

export function assert(cond: unknown, message: string): asserts cond {
	if (!cond) throw new Error(`Assertion failed: ${message}`);
}

export const tick = async (n = 3) => {
	for (let i = 0; i < n; i++) {
		flush();
		await new Promise((r) => setTimeout(r, 0));
	}
	flush();
};

export const $ = <T extends Element = HTMLElement>(sel: string) =>
	document.querySelector(sel) as T | null;
export const $$ = (sel: string) => [...document.querySelectorAll(sel)];

export async function click(sel: string) {
	const el = $(sel);
	assert(el, `exists: ${sel}`);
	(el as HTMLElement).click();
	await tick();
}

export async function type(sel: string, value: string) {
	const el = $<HTMLInputElement>(sel);
	assert(el, `exists: ${sel}`);
	el.value = value;
	el.dispatchEvent(new Event("input", { bubbles: true }));
	await tick();
}

export async function submit(sel: string) {
	const el = $<HTMLFormElement>(sel);
	assert(el, `exists: ${sel}`);
	el.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
	await tick();
}

export type Call = {
	channel: ChannelName;
	method: string;
	payload: Record<string, unknown>;
};
type Reply = (payload: Record<string, unknown>) => unknown;

/** Unison の reply を手で返す Hub。`{ error }` を返すと HubError になる。 */
export class FakeHub implements HubApi {
	calls: Call[] = [];
	subscriptions: {
		roomId: string;
		push: (e: RoomEvent) => void;
		closed: boolean;
	}[] = [];
	#disconnect: (() => void)[] = [];
	constructor(
		readonly authenticated: boolean,
		readonly replies: Record<string, Reply>,
	) {}

	async call<T>(
		channel: ChannelName,
		method: string,
		payload: Record<string, unknown> = {},
	): Promise<T> {
		this.calls.push({ channel, method, payload });
		const r = this.replies[method];
		if (!r) throw new HubError(`unknown method ${method}`);
		const v = (await r(payload)) as Record<string, unknown>;
		if (v && typeof v.error === "string")
			throw new HubError(v.error, v.reason as string, v.until as string);
		return v as T;
	}

	async subscribeRoom(
		roomId: string,
		onEvent: (e: RoomEvent) => void,
	): Promise<RoomSubscription> {
		this.calls.push({
			channel: "rooms",
			method: "SubscribeRoom",
			payload: { room_id: roomId },
		});
		const sub = { roomId, push: onEvent, closed: false };
		this.subscriptions.push(sub);
		const messages =
			(this.replies.__messages?.({ room_id: roomId }) as RoomMessage[]) ?? [];
		return {
			snapshot: {
				event: "snapshot",
				roomId,
				lastSeq: messages.length,
				messages,
			},
			close: async () => {
				sub.closed = true;
			},
		};
	}

	onDisconnect(fn: () => void) {
		this.#disconnect.push(fn);
	}
	drop() {
		for (const fn of this.#disconnect) fn();
	}
	async close() {}
	count(method: string) {
		return this.calls.filter((c) => c.method === method).length;
	}
	last(method: string) {
		return this.calls.filter((c) => c.method === method).at(-1);
	}
}

export const msg = (
	seq: number,
	body: string,
	senderId = "usr_mako",
): RoomMessage => ({
	msgId: `msg_${seq}`,
	roomId: "rm_anycreativecenter",
	seq,
	senderKind: "human",
	senderId,
	body,
	target: null,
	deleted: false,
	createdAt: "2026-12-15T01:00:00Z",
	deletedAt: null,
});

export const CENTER = {
	roomId: "rm_anycreativecenter",
	name: "center",
	orgUser: "usr_anycreative",
	createdBy: "usr_mako",
	createdAt: "2026-12-14T00:00:00Z",
	slug: "center",
	isPublic: true,
	kind: "standard",
};

export function door(patch: Partial<FrontDoor> = {}): FrontDoor {
	return {
		usrId: "usr_anycreative",
		handle: "anycreative",
		displayName: "ANYCREATIVE",
		canonicalPath: "/@anycreative",
		accountType: "organization",
		bio: "つくる人たちの集まり",
		pinnedLinks: [{ label: "Discord", url: "https://discord.gg/anycreative" }],
		toggles: {
			allowFollow: true,
			showPublicRooms: true,
			allowDirectContact: true,
			showPresence: true,
			showActivity: true,
		},
		followerCount: 12,
		isFollowing: null,
		presence: [
			{
				kind: "vp-world",
				id: "nd_w1",
				owner: "usr_anycreative",
				summary: { name: "Studio World" },
				liveness: "connected",
			},
			{
				kind: "club-field",
				id: "cf_1",
				owner: "usr_anycreative",
				summary: { title: "朝会", occupancy: 4 },
				liveness: "grace",
			},
		],
		activity: {
			items: [
				{
					itemKey: "ship-log",
					kind: "atlas",
					title: "Weekly Ship Log",
					summary: "週ごとの出荷ログ",
					url: "https://app.creo-memories.in/r/atl_ship",
					publishedAt: "2026-12-14T00:00:00Z",
					appId: "creo-memories",
				},
			],
			nextCursor: "c1",
		},
		publicRooms: [CENTER],
		...patch,
	};
}

export const ME: Me = {
	usrId: "usr_mito",
	handle: "mito",
	displayName: "みと",
	canonicalPath: "/@mito",
	handleChangedAt: null,
	reservedHandle: null,
};

export const CFG: HubConfig = {
	route: { page: "frontdoor", handle: "anycreative" },
	auth: {
		issuer: "https://id.creo-memories.in/",
		clientId: "client-1",
		audience: "https://id.anycreative.tech",
		redirectUri: "https://hub.chronista.club/settings",
	},
	unison: { websocketPath: "/unison", webTransportUrl: null },
	officials: [
		{ handle: "anycreative", displayName: "ANYCREATIVE" },
		{ handle: "chronista-club", displayName: "Chronista Club" },
	],
	apps: [
		{
			appId: "creo-memories",
			name: "Creo Memories",
			description: "記憶",
			iconUrl: "https://creo-memories.in/creo-logo-v2.svg",
			homeUrl: null,
			loginUrl: "https://app.creo-memories.in/auth/login",
		},
	],
};

export interface Harness {
	session: Session;
	hub: FakeHub;
	storage: KeyValue;
	assigned: string[];
}

/** token の有無で authenticated を切り替える Session（openHub は fake）。 */
export async function harness(
	cfg: HubConfig,
	replies: Record<string, Reply>,
	opts: { token?: string; storage?: KeyValue } = {},
): Promise<Harness> {
	const storage = opts.storage ?? memoryStorage();
	if (opts.token) storage.setItem("hub.auth.access_token", opts.token);
	const assigned: string[] = [];
	let hub!: FakeHub;
	const session = createSession(cfg, {
		storage,
		prefs: memoryStorage(),
		openHub: async (token) => {
			hub = new FakeHub(token !== null, replies);
			return { hub, authRejected: false };
		},
		assign: (u) => assigned.push(u),
		here: () => location.pathname + location.hash,
		retryMs: () => 10,
	});
	await session.connect();
	await tick();
	return {
		session,
		get hub() {
			return hub;
		},
		storage,
		assigned,
	};
}
