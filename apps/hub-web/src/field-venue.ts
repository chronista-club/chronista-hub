import type { FieldJoinTicket, FieldLiveness } from "./types";

const SLUG = /^[a-z0-9][a-z0-9-]{0,62}$/;
const CANONICAL_ADDRESS = /^@[a-z0-9][a-z0-9.-]*~[a-z0-9][a-z0-9-]{0,62}$/;

/**
 * 入力された Field slug（または `~slug` / `〜slug` / `@handle〜slug`）から
 * 全角チルダ `〜`（U+301C）・`～`（U+FF5E）を半角 `~` に揃えて正規 slug を取り出す。
 */
export function normalizeFieldSlug(raw: string): string {
	const norm = raw.trim().replace(/[〜～]/g, "~");
	const tail = norm.includes("~") ? (norm.split("~").at(-1) ?? "") : norm;
	return tail.trim().toLowerCase();
}

export function isValidFieldSlug(slug: string): boolean {
	return SLUG.test(slug);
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
