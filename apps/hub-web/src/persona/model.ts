/**
 * CreoPersona v1（共通契約: creo mem_1CiExojnWA9R9RJ65vCAfL、spec 06）の型と純粋ロジック。
 *
 * - 値域と名前の文字規則は Hub（`crates/chronista-hub-server/src/persona.rs`）と同じ。Hub が保存の正本なので、ここは
 *   「Hub に送れば通る形か」を先に確かめるための写し。迷ったら null（fail-closed）。
 * - `?p=` は `@chronista-club/creo-character` の `encodePersonaParam` と同じ（UTF-8 JSON の padding 無し base64url）。
 *   将来 `<CreoCharacterEditor syncUrlParam="p" />` に差し替えても、持ち帰った URL がそのまま開ける。
 */

export type MouthStyle = "smile" | "cat" | "line" | "dot";
export const MOUTH_STYLES: readonly MouthStyle[] = [
	"smile",
	"cat",
	"line",
	"dot",
];

export interface CUStyle {
	name?: string;
	cloud: { body: string; face: string; back: string };
	eye: {
		iris: string;
		pupil: string;
		size: number;
		pupilSize: number;
		highlightOpacity: number;
	};
	mouth: { style: MouthStyle; color: string; size: number };
	cheek: { color: string; opacity: number };
	accent?: string;
	scale: number;
}

export interface CreoTemperament {
	kimochi: number;
	tension: number;
	natsuki: number;
}

export interface CreoPersona {
	schemaVersion: 1;
	typeId: string;
	name: string;
	style: CUStyle;
	temperament: CreoTemperament;
	motion?: Record<string, Record<string, number>>;
	seed: number;
}

export const MAX_PERSONA_BYTES = 16 * 1024;
export const MAX_NAME_CHARS = 64;
export const MAX_SEED = 0xffffffff;
export const DEFAULT_TYPE_ID = "creo-cloud";

export const DEFAULT_PERSONA: CreoPersona = {
	schemaVersion: 1,
	typeId: DEFAULT_TYPE_ID,
	name: "Creo",
	style: {
		name: "Creo",
		cloud: { body: "#f06292", face: "#ffd1dc", back: "#8469a9" },
		eye: {
			iris: "#a07828",
			pupil: "#2a1a08",
			size: 0.16,
			pupilSize: 0.05,
			highlightOpacity: 0.95,
		},
		mouth: { style: "smile", color: "#2d2235", size: 0.32 },
		cheek: { color: "#ff99bb", opacity: 0.5 },
		scale: 4.8,
	},
	temperament: { kimochi: 0.5, tension: 0.5, natsuki: 0.5 },
	seed: 1,
};

type Rule = (v: number) => boolean;
const nonNeg: Rule = (v) => v >= 0 && v <= 1000;
const pos: Rule = (v) => v > 0 && v <= 10000;
const unit: Rule = (v) => v >= 0 && v <= 1;
const posUnit: Rule = (v) => v > 0 && v <= 1;
const size5: Rule = (v) => v > 0 && v <= 5;
const scale50: Rule = (v) => v > 0 && v <= 50;

const MOTION_RULES: Record<string, Record<string, Rule>> = {
	breath: { daySpeed: nonNeg, nightSpeed: nonNeg, amp: nonNeg },
	sway: { daySpeed: nonNeg, nightSpeed: nonNeg, ampZ: nonNeg, ampX: nonNeg },
	tail: { speed: nonNeg, amp: nonNeg, tipAmp: nonNeg, tipShift: nonNeg },
	blink: { intervalMin: pos, intervalMax: pos, durationMs: pos },
	gaze: { ampX: nonNeg, speedX: nonNeg, ampY: nonNeg, speedY: nonNeg },
	cheek: { brightness: nonNeg, amp: nonNeg, speed: nonNeg },
	noise: { day: nonNeg, night: nonNeg },
	intro: {
		riseDuration: pos,
		faceRevealDuration: pos,
		fadeFraction: posUnit,
		opacity: unit,
		transmittance: unit,
		transmittanceBoost: unit,
	},
	night: { after: unit, before: unit },
};

const TYPE_ID = /^[a-z0-9][a-z0-9-]{0,31}$/;
const HEX = /^#[0-9a-fA-F]{6}$/;
/**
 * 名前に置けない文字（Hub の `persona::is_forbidden_name_char` と同じ）。trim より前に全体を見る。
 * Cc・BOM・行/段落区切りは Rust と JS で trim の扱いが割れるので先に落とし、bidi 制御は見た目の偽装を防ぐ。ZWJ は通す。
 */
// biome-ignore lint/suspicious/noControlCharactersInRegex: 制御文字を拒むための正規表現
const FORBIDDEN = /[\u0000-\u001f\u007f-\u009f\ufeff\u2028\u2029\u202a-\u202e\u2066-\u2069]/;
/**
 * ゼロ幅・不可視の書式文字（Hub の `persona::is_invisible_name_char` と同じ集合。正本は
 * `crates/chronista-hub-server/tests/fixtures/invisible-name-chars.json` で、両側のテストが全コードポイントで突き合わせる）。名前に混ざるのは構わないが、
 * これと空白だけでできた名前は拒否する（mako 裁定 2026-12-22）。ZWJ も単独では見えないのでここに入る。
 */
const INVISIBLE_OR_SPACE =
	/^[\s\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u2060-\u2064\u206a-\u206f\u2800\u3164\ufe00-\ufe0f\uffa0\ufff9-\ufffb\u{13430}-\u{1343f}\u{1bca0}-\u{1bca3}\u{1d173}-\u{1d17a}\u{e0000}-\u{e007f}\u{e0100}-\u{e01ef}]*$/u;
/** 対になっていないサロゲート。JSON には `\ud83d` と書けても Hub（serde_json）は読めない。 */
const LONE_SURROGATE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;

type Obj = Record<string, unknown>;
const isObj = (x: unknown): x is Obj =>
	typeof x === "object" && x !== null && !Array.isArray(x);
const onlyKeys = (o: Obj, keys: readonly string[]) =>
	Object.keys(o).every((k) => keys.includes(k));
const num = (x: unknown, rule: Rule): x is number =>
	typeof x === "number" && Number.isFinite(x) && rule(x);
const hex = (x: unknown): x is string => typeof x === "string" && HEX.test(x);

function cleanName(x: unknown): string | null {
	if (typeof x !== "string" || FORBIDDEN.test(x) || LONE_SURROGATE.test(x)) return null;
	const t = x.trim();
	if (!t || INVISIBLE_OR_SPACE.test(t) || [...t].length > MAX_NAME_CHARS)
		return null;
	return t;
}

/**
 * エディタが出した名前を Hub に通る形へ寄せる（`@chronista-club/creo-character` v0.1.0 の穴埋め、v0.1.1 で不要になる見込み）。
 * - 対になっていないサロゲートを落とす（v0.1.0 は UTF-16 単位の `slice(0, 64)` で絵文字を割る）
 * - 前後の空白を落とし、code point で 64 文字に切る（Hub の `chars().count()` と同じ数え方）
 * - `style.name` を `name` に揃える（v0.1.0 のエディタは `name` だけを書き換える）
 * 不可視文字だけの名前などはここでは直さない。`sanitizePersona` が null を返し、画面が「保存できません」を出す。
 */
export function fitNameForHub(p: CreoPersona): CreoPersona {
	const whole = p.name.replace(new RegExp(LONE_SURROGATE.source, "g"), "").trim();
	const name = [...whole].slice(0, MAX_NAME_CHARS).join("").trim();
	return { ...p, name, style: { ...p.style, name } };
}

function sanitizeStyle(x: unknown): CUStyle | null {
	if (!isObj(x)) return null;
	if (
		!onlyKeys(x, ["name", "cloud", "eye", "mouth", "cheek", "accent", "scale"])
	)
		return null;
	const { cloud, eye, mouth, cheek } = x;
	if (!isObj(cloud) || !onlyKeys(cloud, ["body", "face", "back"])) return null;
	if (!hex(cloud.body) || !hex(cloud.face) || !hex(cloud.back)) return null;
	if (
		!isObj(eye) ||
		!onlyKeys(eye, ["iris", "pupil", "size", "pupilSize", "highlightOpacity"])
	)
		return null;
	if (!hex(eye.iris) || !hex(eye.pupil)) return null;
	if (
		!num(eye.size, size5) ||
		!num(eye.pupilSize, size5) ||
		!num(eye.highlightOpacity, unit)
	)
		return null;
	if (!isObj(mouth) || !onlyKeys(mouth, ["style", "color", "size"]))
		return null;
	if (!MOUTH_STYLES.includes(mouth.style as MouthStyle) || !hex(mouth.color))
		return null;
	if (!num(mouth.size, size5)) return null;
	if (!isObj(cheek) || !onlyKeys(cheek, ["color", "opacity"])) return null;
	if (!hex(cheek.color) || !num(cheek.opacity, unit)) return null;
	if (!num(x.scale, scale50)) return null;
	if (x.accent !== undefined && !hex(x.accent)) return null;
	let name: string | undefined;
	if (x.name !== undefined) {
		const n = cleanName(x.name);
		if (n === null) return null;
		name = n;
	}
	return {
		...(name !== undefined ? { name } : {}),
		cloud: { body: cloud.body, face: cloud.face, back: cloud.back },
		eye: {
			iris: eye.iris,
			pupil: eye.pupil,
			size: eye.size,
			pupilSize: eye.pupilSize,
			highlightOpacity: eye.highlightOpacity,
		},
		mouth: {
			style: mouth.style as MouthStyle,
			color: mouth.color,
			size: mouth.size,
		},
		cheek: { color: cheek.color, opacity: cheek.opacity },
		...(x.accent !== undefined ? { accent: x.accent as string } : {}),
		scale: x.scale,
	};
}

function sanitizeMotion(x: unknown): CreoPersona["motion"] | null {
	if (!isObj(x)) return null;
	const out: Record<string, Record<string, number>> = {};
	for (const [group, raw] of Object.entries(x)) {
		const rules = MOTION_RULES[group];
		if (!rules || !Object.hasOwn(MOTION_RULES, group) || !isObj(raw))
			return null;
		const clean: Record<string, number> = {};
		for (const [field, v] of Object.entries(raw)) {
			const rule = Object.hasOwn(rules, field) ? rules[field] : undefined;
			if (!rule || !num(v, rule)) return null;
			clean[field] = v;
		}
		out[group] = clean;
	}
	return out;
}

/** Hub が受け付ける形なら正規化した persona、そうでなければ null。 */
export function sanitizePersona(input: unknown): CreoPersona | null {
	if (!isObj(input)) return null;
	let bytes: number;
	try {
		bytes = new TextEncoder().encode(JSON.stringify(input)).byteLength;
	} catch {
		return null;
	}
	if (bytes > MAX_PERSONA_BYTES) return null;
	const keys = [
		"schemaVersion",
		"typeId",
		"name",
		"style",
		"temperament",
		"motion",
		"seed",
	];
	if (!onlyKeys(input, keys) || input.schemaVersion !== 1) return null;
	const typeId = input.typeId === undefined ? DEFAULT_TYPE_ID : input.typeId;
	if (typeof typeId !== "string" || !TYPE_ID.test(typeId)) return null;
	const name = cleanName(input.name);
	const style = sanitizeStyle(input.style);
	const t = input.temperament;
	if (name === null || style === null || !isObj(t)) return null;
	if (!onlyKeys(t, ["kimochi", "tension", "natsuki"])) return null;
	if (!num(t.kimochi, unit) || !num(t.tension, unit) || !num(t.natsuki, unit))
		return null;
	const seed = input.seed;
	if (
		typeof seed !== "number" ||
		!Number.isInteger(seed) ||
		seed < 0 ||
		seed > MAX_SEED
	)
		return null;
	let motion: CreoPersona["motion"] | undefined;
	if (input.motion !== undefined) {
		const m = sanitizeMotion(input.motion);
		if (m === null) return null;
		motion = m;
	}
	return {
		schemaVersion: 1,
		typeId,
		name,
		style,
		temperament: { kimochi: t.kimochi, tension: t.tension, natsuki: t.natsuki },
		...(motion !== undefined ? { motion } : {}),
		seed,
	};
}

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/** UTF-8 JSON を padding 無しの base64url に（creo-character と同じ）。 */
export function encodePersonaParam(p: CreoPersona): string {
	const bytes = new TextEncoder().encode(JSON.stringify(p));
	let out = "";
	for (let i = 0; i < bytes.length; i += 3) {
		const n =
			(bytes[i]! << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
		out += B64[(n >> 18) & 63]! + B64[(n >> 12) & 63]!;
		if (i + 1 < bytes.length) out += B64[(n >> 6) & 63]!;
		if (i + 2 < bytes.length) out += B64[n & 63]!;
	}
	return out;
}

export function decodePersonaParam(raw: string): CreoPersona | null {
	const s = raw.trim();
	if (
		!s ||
		s.length > MAX_PERSONA_BYTES * 2 ||
		!/^[A-Za-z0-9_-]+$/.test(s) ||
		s.length % 4 === 1
	)
		return null;
	const bytes: number[] = [];
	for (let i = 0; i < s.length; i += 4) {
		const c = [0, 1, 2, 3].map((k) =>
			i + k < s.length ? B64.indexOf(s[i + k]!) : 0,
		);
		const n = (c[0]! << 18) | (c[1]! << 12) | (c[2]! << 6) | c[3]!;
		bytes.push((n >> 16) & 255);
		if (i + 2 < s.length) bytes.push((n >> 8) & 255);
		if (i + 3 < s.length) bytes.push(n & 255);
	}
	try {
		const text = new TextDecoder("utf-8", { fatal: true }).decode(
			new Uint8Array(bytes),
		);
		return sanitizePersona(JSON.parse(text));
	} catch {
		return null;
	}
}

/** 今の URL の `?p=` だけを差し替えた URL（他のクエリと hash は残す）。 */
export function withPersonaParam(href: string, p: CreoPersona): string {
	const u = new URL(href);
	u.searchParams.set("p", encodePersonaParam(p));
	return u.toString();
}
