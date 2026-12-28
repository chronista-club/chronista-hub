import type { FieldJoinTicket, FieldLiveness } from "./types";

const SLUG = /^[a-z0-9][a-z0-9-]{0,62}$/;
const CANONICAL_ADDRESS = /^@[a-z0-9][a-z0-9.-]*~[a-z0-9][a-z0-9-]{0,62}$/;

/**
 * 入力された Field slug（または `~slug` / `〜slug` / `@handle〜slug`）から
 * 全角チルダ `〜`（U+301C）・`～`（U+FF5E）を半角 `~` に揃えて正規 slug を取り出す。
 */
export function normalizeFieldSlug(raw: string): string {
	const norm = raw.trim().replace(/[〜～]/g, "~");
	let tail = norm;
	if (norm.startsWith("@")) {
		const parts = norm.split("~");
		if (parts.length === 2) tail = parts[1] ?? "";
	} else if (norm.startsWith("~")) {
		tail = norm.slice(1);
	}
	return tail.trim().toLowerCase();
}

export function isValidFieldSlug(slug: string): boolean {
	return SLUG.test(slug);
}

/** `public` Field の空欄自動名付け用：タイトルの ASCII 英数字列から kebab-case slug（最大 55 文字）を抽出する。 */
export function slugifyFieldTitle(title: string): string | null {
	let out = "";
	let prevSep = true;
	for (const ch of title) {
		if (/^[A-Za-z0-9]$/.test(ch)) {
			if (out.length >= 55) break;
			out += ch.toLowerCase();
			prevSep = false;
		} else if (!prevSep && out.length < 54) {
			out += "-";
			prevSep = true;
		}
	}
	const trimmed = out.replace(/^-+|-+$/g, "");
	return SLUG.test(trimmed) ? trimmed : null;
}

/** 空欄時の自動採番ルール（案 2：公開＝タイトル由来、非公開・限定公開＝ランダム ID）を placeholder として返す。 */
export function fieldSlugPlaceholder(
	title: string,
	visibility: string,
): string {
	if (visibility === "public") {
		const cand = slugifyFieldTitle(title);
		if (cand) return `${cand}（空欄でこの名前）`;
	}
	return "空欄でランダム採番";
}

/**
 * FloorBurst 起動用 Deep Link (`floorburst://dive?field=@owner~name[&host=...&token=...]`) を組み立てる。
 */
export function floorBurstDiveUrl(
	canonicalAddress: string,
	ticket?: Pick<FieldJoinTicket, "endpoints" | "joinToken"> | null,
): string {
	const addr = canonicalAddress.trim();
	const encodedField = CANONICAL_ADDRESS.test(addr)
		? addr
		: encodeURIComponent(addr);
	let url = `floorburst://dive?field=${encodedField}`;
	if (ticket) {
		const host = ticket.endpoints[0]?.addr?.trim();
		if (host) {
			url += `&host=${encodeURIComponent(host)}`;
		}
		if (ticket.joinToken) {
			url += `&token=${encodeURIComponent(ticket.joinToken)}`;
		}
	}
	return url;
}

export type VenuePhase = "upcoming" | "live" | "grace" | "ended";

/**
 * 会場の状態（開演前 / LIVE / 接続猶予中 / 終演後）を導出する。
 */
export function venuePhase(
	liveness: FieldLiveness,
	sawLive: boolean,
): VenuePhase {
	if (liveness === "connected") return "live";
	if (liveness === "grace") return "grace";
	return sawLive ? "ended" : "upcoming";
}
