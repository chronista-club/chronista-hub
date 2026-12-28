/**
 * 画面全体で 1 つ: Creo ID の token と Unison 接続（Hub）と「自分」。
 * 切れたら少しずつ間を空けて繋ぎ直し、ページは `hub()` の差し替えに反応して読み直す。
 */
import { createSignal } from "solid-js";
import {
	beginLogin,
	currentToken,
	logout as forgetToken,
	tokenClaims,
	type KeyValue,
} from "./auth";
import type { HubConfig } from "./config";
import type { HubApi } from "./hub";
import type { Me } from "./types";

export type Status = "connecting" | "online" | "offline";
export interface Notice {
	tone: "info" | "error";
	text: string;
}

/** ログイン前に押したボタン（Follow / 声をかける / 参加）を、戻ってきたあとに 1 回だけ実行するための控え。 */
export interface Pending {
	action: "follow" | "contact" | "join";
	handle: string;
	slug?: string;
}

export interface SessionDeps {
	storage: KeyValue;
	prefs: KeyValue | null;
	openHub: (
		token: string | null,
	) => Promise<{ hub: HubApi; authRejected: boolean }>;
	assign: (url: string) => void;
	here: () => string;
	retryMs?: (attempt: number) => number;
}

const PENDING = "hub.pending";

export function createSession(cfg: HubConfig, deps: SessionDeps) {
	const [hub, setHub] = createSignal<HubApi | null>(null);
	const [status, setStatus] = createSignal<Status>("connecting");
	const [me, setMe] = createSignal<Me | null>(null);
	const [notice, setNotice] = createSignal<Notice | null>(null);
	let attempt = 0;
	let generation = 0;
	let retry: ReturnType<typeof setTimeout> | undefined;

	/** 接続を差し替える。前の接続は必ず閉じる（Ping に応え続けて残らないように）。 */
	function replaceHub(next: HubApi | null) {
		const prev = hub();
		setHub(next);
		if (prev && prev !== next) void prev.close().catch(() => {});
	}

	async function connectNow(): Promise<void> {
		// 予定していた再接続は、いま繋ぎ直すので取り消す。
		clearTimeout(retry);
		retry = undefined;
		const mine = ++generation;
		setStatus("connecting");
		try {
			const { hub: h, authRejected } = await deps.openHub(
				currentToken(deps.storage),
			);
			if (mine !== generation) {
				void h.close();
				return;
			}
			if (authRejected) {
				forgetToken(deps.storage);
				setNotice({
					tone: "info",
					text: "ログインの有効期限が切れました。再度ログインしてください。",
				});
			}
			attempt = 0;
			h.onDisconnect(() => {
				if (mine !== generation) return;
				setStatus("offline");
				replaceHub(null);
				schedule();
			});
			setMe(
				h.authenticated
					? await h.call<Me>("account", "GetMe").catch(() => null)
					: null,
			);
			if (mine !== generation) {
				void h.close();
				return;
			}
			replaceHub(h);
			setStatus("online");
		} catch {
			if (mine !== generation) return;
			setStatus("offline");
			schedule();
		}
	}

	function schedule() {
		attempt += 1;
		const wait = deps.retryMs
			? deps.retryMs(attempt)
			: Math.min(30_000, 1000 * 2 ** Math.min(attempt, 5));
		clearTimeout(retry);
		retry = setTimeout(() => void connectNow(), wait);
	}

	function login(returnTo = deps.here(), pending?: Pending) {
		if (!cfg.auth) {
			setNotice({
				tone: "error",
				text: "ログイン設定が構成されていません。",
			});
			return;
		}
		// 控えは「このログインで押したボタン」だけ。前の（失敗・キャンセルした）ログインの控えは捨てる。
		if (pending) deps.storage.setItem(PENDING, JSON.stringify(pending));
		else deps.storage.removeItem(PENDING);
		void beginLogin(cfg.auth, returnTo, {
			storage: deps.storage,
			assign: deps.assign,
		});
	}

	async function logout() {
		forgetToken(deps.storage);
		deps.storage.removeItem(PENDING);
		setMe(null);
		replaceHub(null);
		setNotice({
			tone: "info",
			text: "ログアウトしました。",
		});
		await connectNow();
	}

	function openExternal(url: string) {
		if (/^https:\/\//i.test(url)) deps.assign(url);
	}

	function openFloorBurst(url: string) {
		if (/^floorburst:\/\/dive\?/i.test(url)) deps.assign(url);
	}

	/** ログインが失敗・キャンセルで戻ってきたとき、押していたボタンを実行しないように捨てる。 */
	function discardPending() {
		deps.storage.removeItem(PENDING);
	}

	/** この handle 宛ての控えがあれば取り出して消す。 */
	function takePending(handle: string): Pending | null {
		const raw = deps.storage.getItem(PENDING);
		if (!raw) return null;
		try {
			const p = JSON.parse(raw) as Pending;
			if (p.handle !== handle) return null;
			deps.storage.removeItem(PENDING);
			return p;
		} catch {
			deps.storage.removeItem(PENDING);
			return null;
		}
	}

	return {
		cfg,
		hub,
		status,
		me,
		setMe,
		notice,
		setNotice,
		claims: () => tokenClaims(deps.storage),
		loggedIn: () => me() !== null,
		canLogin: () => cfg.auth !== null,
		prefs: deps.prefs,
		connect: connectNow,
		login,
		logout,
		openExternal,
		openFloorBurst,
		takePending,
		discardPending,
	};
}

export type Session = ReturnType<typeof createSession>;
