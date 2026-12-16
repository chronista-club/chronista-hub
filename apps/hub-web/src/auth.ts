/**
 * Creo ID ログイン（Authorization Code + PKCE、公開クライアント）。token はタブ単位の sessionStorage に置く。
 * IdP と HTTP で話すのは `/authorize`（遷移）と `/oauth/token`（code 交換）だけ。Hub とのやりとりは Unison。
 */
import type { AuthConfig } from "./config";
import { safeReturnTo } from "./route";

export interface KeyValue {
	getItem(key: string): string | null;
	setItem(key: string, value: string): void;
	removeItem(key: string): void;
}

const K = {
	at: "hub.auth.access_token",
	idt: "hub.auth.id_token",
	verifier: "hub.auth.pkce_verifier",
	state: "hub.auth.pkce_state",
	returnTo: "hub.auth.return_to",
} as const;

export function memoryStorage(): KeyValue {
	const m = new Map<string, string>();
	return {
		getItem: (k) => m.get(k) ?? null,
		setItem: (k, v) => void m.set(k, v),
		removeItem: (k) => void m.delete(k),
	};
}

const b64url = (bytes: Uint8Array) =>
	btoa(String.fromCharCode(...bytes))
		.replace(/\+/g, "-")
		.replace(/\//g, "_")
		.replace(/=+$/, "");

function random(): string {
	const a = new Uint8Array(32);
	crypto.getRandomValues(a);
	return b64url(a);
}

async function challenge(verifier: string): Promise<string> {
	const digest = await crypto.subtle.digest(
		"SHA-256",
		new TextEncoder().encode(verifier),
	);
	return b64url(new Uint8Array(digest));
}

/** JWT の payload（署名は Hub が検証する。ここは表示と期限の目安だけ）。atob は Latin-1 なので UTF-8 で読み直す。 */
export function decodeClaims(
	jwt: string | null | undefined,
): Record<string, unknown> {
	try {
		const part = (jwt ?? "").split(".")[1];
		if (!part) return {};
		const bin = atob(part.replace(/-/g, "+").replace(/_/g, "/"));
		return JSON.parse(
			new TextDecoder().decode(Uint8Array.from(bin, (c) => c.charCodeAt(0))),
		);
	} catch {
		return {};
	}
}

export async function beginLogin(
	auth: AuthConfig,
	returnTo: string,
	deps: { storage: KeyValue; assign: (url: string) => void },
): Promise<void> {
	const verifier = random();
	const state = random();
	deps.storage.setItem(K.verifier, verifier);
	deps.storage.setItem(K.state, state);
	deps.storage.setItem(K.returnTo, safeReturnTo(returnTo));
	const u = new URL("authorize", auth.issuer);
	u.search = new URLSearchParams({
		response_type: "code",
		client_id: auth.clientId,
		redirect_uri: auth.redirectUri,
		scope: "openid profile email",
		audience: auth.audience,
		state,
		code_challenge: await challenge(verifier),
		code_challenge_method: "S256",
	}).toString();
	deps.assign(u.toString());
}

/** `?code&state` を token に替え、ログイン前にいた path を返す。state が合わなければ何も保存しない。 */
export async function completeLogin(
	auth: AuthConfig,
	search: string,
	deps: {
		storage: KeyValue;
		fetch: (url: string, init?: RequestInit) => Promise<Response>;
	},
): Promise<string> {
	const q = new URLSearchParams(search);
	const verifier = deps.storage.getItem(K.verifier);
	const expected = deps.storage.getItem(K.state);
	const returnTo = safeReturnTo(deps.storage.getItem(K.returnTo));
	deps.storage.removeItem(K.verifier);
	deps.storage.removeItem(K.state);
	deps.storage.removeItem(K.returnTo);
	if (q.has("error"))
		throw new Error(
			q.get("error_description") ||
				q.get("error") ||
				"ログインできませんでした",
		);
	const code = q.get("code");
	if (!code || !verifier || !expected || q.get("state") !== expected) {
		throw new Error(
			"ログインの戻りが一致しません。もう一度ログインしてください。",
		);
	}
	const res = await deps.fetch(new URL("oauth/token", auth.issuer).toString(), {
		method: "POST",
		headers: { "content-type": "application/x-www-form-urlencoded" },
		body: new URLSearchParams({
			grant_type: "authorization_code",
			client_id: auth.clientId,
			code,
			code_verifier: verifier,
			redirect_uri: auth.redirectUri,
		}).toString(),
	});
	if (!res.ok) throw new Error(`token の交換に失敗しました (${res.status})`);
	const t = (await res.json()) as { access_token?: string; id_token?: string };
	if (!t.access_token) throw new Error("token を受け取れませんでした");
	deps.storage.setItem(K.at, t.access_token);
	if (t.id_token) deps.storage.setItem(K.idt, t.id_token);
	return returnTo;
}

/** 期限切れ（`exp` を過ぎた）token は捨てて null。 */
export function currentToken(
	storage: KeyValue,
	now = Date.now(),
): string | null {
	const at = storage.getItem(K.at);
	if (!at) return null;
	const exp = decodeClaims(at).exp;
	if (typeof exp === "number" && exp * 1000 <= now) {
		logout(storage);
		return null;
	}
	return at;
}

/** id_token（無ければ access token）の claims。名前・メールの表示用。 */
export function tokenClaims(storage: KeyValue): Record<string, unknown> {
	return decodeClaims(storage.getItem(K.idt) ?? storage.getItem(K.at));
}

/** Hub からだけ出る（Creo ID の SSO session までは切らない）。 */
export function logout(storage: KeyValue): void {
	storage.removeItem(K.at);
	storage.removeItem(K.idt);
}
