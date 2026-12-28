/**
 * ブラウザ ⇄ Hub の通信はすべて Unison（WebTransport 優先、`/unison` の WebSocket Mux へ自動フォールバック）。
 * 画面は REST / SSE を使わない。チャネルは使うときに 1 本開いて使い回す（Room の購読だけは専用の 1 本）。
 */
import {
	connect,
	type ChannelMeta,
	type Transport,
	type UnisonChannel,
	type UnisonClient,
} from "@chronista-club/unison-client";
import type { UnisonEndpoints } from "./endpoints";
import {
	classifyRoomEvent,
	type RoomEvent,
	type RoomSnapshot,
} from "./room-events";

export type ChannelName =
	| "frontdoor"
	| "rooms"
	| "account"
	| "presence"
	| "fields";

/** Hub は失敗を `{ error, reason?, until? }` の reply で返す（transport の失敗とは別）。 */
export class HubError extends Error {
	constructor(
		message: string,
		readonly reason?: string,
		readonly until?: string,
	) {
		super(message);
		this.name = "HubError";
	}
}

export interface RoomSubscription {
	snapshot: RoomSnapshot;
	close(): Promise<void>;
}

export interface HubApi {
	/** 接続に Creo ID の token が通っているか。 */
	readonly authenticated: boolean;
	call<T = Record<string, unknown>>(
		channel: ChannelName,
		method: string,
		payload?: Record<string, unknown>,
	): Promise<T>;
	subscribeRoom(
		roomId: string,
		onEvent: (e: RoomEvent) => void,
		afterSeq?: number,
	): Promise<RoomSubscription>;
	/** 接続が切れたら呼ばれる（再接続は呼び出し側）。 */
	onDisconnect(fn: () => void): void;
	close(): Promise<void>;
}

const meta = (name: string): ChannelMeta => ({
	name,
	backend: "stream",
	from: "client",
	lifetime: "persistent",
	events: [],
	requests: {},
});

function unwrap<T>(reply: Record<string, unknown>): T {
	if (typeof reply.error === "string") {
		throw new HubError(
			reply.error,
			typeof reply.reason === "string" ? reply.reason : undefined,
			typeof reply.until === "string" ? reply.until : undefined,
		);
	}
	return reply as T;
}

class UnisonHub implements HubApi {
	readonly #client: UnisonClient;
	readonly #channels = new Map<
		ChannelName,
		Promise<UnisonChannel<ChannelMeta>>
	>();
	readonly #disconnect = new Set<() => void>();
	#closed = false;

	constructor(
		client: UnisonClient,
		readonly authenticated: boolean,
	) {
		this.#client = client;
		void this.#watch();
	}

	async #watch() {
		try {
			for await (const e of this.#client.events()) {
				if (e.type === "disconnected" || e.type === "error") break;
			}
		} catch {
			// 監視の失敗も切断として扱う
		}
		if (!this.#closed) for (const fn of this.#disconnect) fn();
	}

	#channel(name: ChannelName) {
		let ch = this.#channels.get(name);
		if (!ch) {
			ch = this.#client.openChannel(meta(name));
			// 開けなかったら次の呼び出しで開き直す
			ch.catch(() => this.#channels.delete(name));
			this.#channels.set(name, ch);
		}
		return ch;
	}

	async call<T>(
		channel: ChannelName,
		method: string,
		payload: Record<string, unknown> = {},
	) {
		const ch = await this.#channel(channel);
		return unwrap<T>((await ch.request(method, payload)) as Record<string, unknown>);
	}

	async subscribeRoom(
		roomId: string,
		onEvent: (e: RoomEvent) => void,
		afterSeq?: number,
	) {
		const ch = await this.#client.openChannel(meta("rooms"));
		let snapshot: RoomSnapshot;
		try {
			snapshot = unwrap<RoomSnapshot>(
				(await ch.request(
					"SubscribeRoom",
					afterSeq == null
						? { room_id: roomId }
						: { room_id: roomId, after_seq: afterSeq },
				) as Record<string, unknown>),
			);
		} catch (e) {
			await ch.close();
			throw e;
		}
		void (async () => {
			for await (const p of ch.events())
				onEvent(classifyRoomEvent(p as Record<string, unknown>));
		})().catch(() => {});
		return { snapshot, close: () => ch.close() };
	}

	onDisconnect(fn: () => void) {
		this.#disconnect.add(fn);
	}

	async close() {
		this.#closed = true;
		await this.#client.disconnect("bye");
	}
}

/** SDK が `unison.auth` の拒否（ok=false）で投げるエラー。 */
const isAuthDenied = (e: unknown) =>
	e instanceof Error && e.message.includes("authentication denied");

export interface OpenHubOptions {
	endpoints: UnisonEndpoints;
	token: string | null;
	/** test で in-memory transport を差し込む */
	transport?: Transport;
	awaitIdentity?: boolean;
}

/**
 * token があれば `unison.auth` で提示して繋ぐ。verifier に拒否されたら（期限切れ等）Guest で繋ぎ直し、`authRejected` を立てる。
 * 繋がらなかっただけなら throw（token は残し、呼び出し側が繋ぎ直す）。
 */
export async function openHub(
	opts: OpenHubOptions,
): Promise<{ hub: HubApi; authRejected: boolean }> {
	const base = {
		url: opts.endpoints.url,
		fallbackWebsocketUrl: opts.endpoints.fallbackWebsocketUrl,
		transport: opts.transport,
		awaitIdentity: opts.awaitIdentity ?? true,
	};
	if (opts.token) {
		try {
			const client = await connect({
				...base,
				credential: new TextEncoder().encode(opts.token),
			});
			return { hub: new UnisonHub(client, true), authRejected: false };
		} catch (e) {
			// 断線・タイムアウトで token を捨てない。Guest に落とすのは verifier が拒んだとき（期限切れ・失効）だけ。
			if (!isAuthDenied(e)) throw e;
			const client = await connect(base);
			return { hub: new UnisonHub(client, false), authRejected: true };
		}
	}
	return {
		hub: new UnisonHub(await connect(base), false),
		authRejected: false,
	};
}
