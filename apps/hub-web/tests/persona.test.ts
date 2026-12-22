import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
	DEFAULT_PERSONA,
	decodePersonaParam,
	encodePersonaParam,
	MAX_PERSONA_BYTES,
	fitNameForHub,
	MAX_NAME_CHARS,
	sanitizePersona,
	withPersonaParam,
} from "../src/persona/model";

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));

describe("persona model (CreoPersona v1)", () => {
	test("default persona is the contract sample and sanitizes to itself", () => {
		expect(DEFAULT_PERSONA.schemaVersion).toBe(1);
		expect(DEFAULT_PERSONA.typeId).toBe("creo-cloud");
		expect(sanitizePersona(DEFAULT_PERSONA)).toEqual(DEFAULT_PERSONA);
	});

	test("rejects what the Hub would reject (fail-closed)", () => {
		const bad: [string, (p: Record<string, any>) => void][] = [
			["schemaVersion", (p) => (p.schemaVersion = 2)],
			["unknown key", (p) => (p.__proto_x = 1)],
			["blank name", (p) => (p.name = "  ")],
			["long name", (p) => (p.name = "あ".repeat(65))],
			["control char", (p) => (p.name = "a\u0000")],
			["BOM only", (p) => (p.name = "\ufeff")],
			["NEL", (p) => (p.name = "abc\u0085")],
			["bidi override", (p) => (p.name = "\u202eevil")],
			["lone surrogate", (p) => (p.name = `${"a".repeat(63)}\ud83d`)],
			["style.name BOM", (p) => (p.style.name = "\ufeff")],
			["type id", (p) => (p.typeId = "Cat")],
			["hex", (p) => (p.style.cloud.body = "red")],
			["mouth", (p) => (p.style.mouth.style = "grin")],
			["scale", (p) => (p.style.scale = 51)],
			["temperament", (p) => (p.temperament.kimochi = 1.01)],
			["seed", (p) => (p.seed = 2 ** 32)],
			["seed float", (p) => (p.seed = 1.5)],
			["motion", (p) => (p.motion = [])],
			["style unknown", (p) => (p.style.shader = "x")],
		];
		for (const [label, mutate] of bad) {
			const p = clone(DEFAULT_PERSONA) as Record<string, any>;
			mutate(p);
			expect([label, sanitizePersona(p)]).toEqual([label, null]);
		}
	});

	test("rejects names made only of invisible format characters (name and style.name)", () => {
		// mako 裁定（2026-12-22）: ゼロ幅・不可視書式文字だけの名前は禁止。Hub の persona.rs と同じ集合。
		for (const bad of [
			"\u200b",
			"\u200c\u200d",
			"\u200e\u200f",
			"\u2060",
			"\u2061\u2062\u2063\u2064",
			"\u00ad",
			"\u034f",
			"\u061c",
			"\u180e",
			"\u3164",
			"\ufe0f",
			"\ufff9\ufffb",
			"\u2800",
			"\u{13430}",
			"\u{1bca0}\u{1bca3}",
			"\u{1d173}\u{1d17a}",
			" \u200b \u3000\u2060 ",
		]) {
			for (const key of ["name", "style.name"] as const) {
				const p = clone(DEFAULT_PERSONA) as Record<string, any>;
				if (key === "name") p.name = bad;
				else p.style.name = bad;
				expect([key, bad, sanitizePersona(p)]).toEqual([key, bad, null]);
			}
		}
		for (const ok of ["👨‍👩‍👧", "❤\ufe0f", "Cre\u200bo", "\u00ada"]) {
			const p = clone(DEFAULT_PERSONA);
			p.name = ok;
			p.style.name = ok;
			expect(sanitizePersona(p)?.name).toBe(ok);
		}
	});

	test("invisible set matches the shared fixture (same as persona.rs) at every code point", () => {
		const fixture = JSON.parse(
			readFileSync(
				resolve(import.meta.dir, "../../../crates/chronista-hub-server/tests/fixtures/invisible-name-chars.json"),
				"utf8",
			),
		) as { ranges: [string, string][] };
		const ranges = fixture.ranges.map(([a, b]) => [Number.parseInt(a, 16), Number.parseInt(b, 16)] as const);
		const base = clone(DEFAULT_PERSONA);
		const mismatches: string[] = [];
		for (let cp = 0; cp <= 0x10ffff && mismatches.length < 10; cp++) {
			if (cp >= 0xd800 && cp <= 0xdfff) continue;
			const expected = ranges.some(([a, b]) => cp >= a && cp <= b);
			// 禁止文字・空白は別の規則で落ちるので、可視判定だけを見るために「見えない文字だけの名前」として測る。
			const ch = String.fromCodePoint(cp);
			if (/[\s\u0000-\u001f\u007f-\u009f\ufeff\u2028\u2029\u202a-\u202e\u2066-\u2069]/.test(ch)) continue;
			base.name = ch;
			const rejected = sanitizePersona(base) === null;
			if (rejected !== expected) mismatches.push(`U+${cp.toString(16).toUpperCase().padStart(4, "0")}`);
		}
		expect(mismatches).toEqual([]);
	});

	test("fitNameForHub cuts at 64 code points, never splits a surrogate pair, and syncs style.name", () => {
		// creo-character v0.1.0 は `trim().slice(0, 64)`（UTF-16 単位）で丸め、style.name を追従させない。
		const p = clone(DEFAULT_PERSONA);
		p.name = `${"a".repeat(63)}🌥🌥`;
		const out = fitNameForHub(p);
		expect([...out.name].length).toBe(MAX_NAME_CHARS);
		expect(out.name).toBe(`${"a".repeat(63)}🌥`);
		expect(out.style.name).toBe(out.name);
		expect(sanitizePersona(out)).not.toBeNull();

		// UTF-16 で 64 単位目が上位サロゲートになる名前（v0.1.0 が作る壊れた名前）も直す。
		const broken = clone(DEFAULT_PERSONA);
		broken.name = `${"a".repeat(63)}🌥`.slice(0, 64);
		expect(sanitizePersona(broken)).toBeNull();
		const fixed = fitNameForHub(broken);
		expect(fixed.name).toBe("a".repeat(63));
		expect(sanitizePersona(fixed)).not.toBeNull();

		// 入力は壊さない。前後の空白は落とす。
		const q = clone(DEFAULT_PERSONA);
		q.name = "  Mochi ";
		q.style.name = "Creo";
		expect(fitNameForHub(q)).toMatchObject({ name: "Mochi", style: { name: "Mochi" } });
		expect(q.name).toBe("  Mochi ");
	});

	test("keeps ZWJ emoji sequences in names", () => {
		const p = clone(DEFAULT_PERSONA);
		p.name = "👨‍👩‍👧";
		expect(sanitizePersona(p)?.name).toBe("👨‍👩‍👧");
	});

	test("trims the name and fills an absent typeId with creo-cloud", () => {
		const p = clone(DEFAULT_PERSONA) as Record<string, any>;
		delete p.typeId;
		p.name = "  Mochi ";
		const out = sanitizePersona(p);
		expect(out?.typeId).toBe("creo-cloud");
		expect(out?.name).toBe("Mochi");
	});

	test("rejects anything over 16 KiB", () => {
		const p = clone(DEFAULT_PERSONA) as Record<string, any>;
		p.motion = { pad: "x".repeat(MAX_PERSONA_BYTES) };
		expect(sanitizePersona(p)).toBeNull();
	});

	test("?p= is base64url JSON compatible with @chronista-club/creo-character", () => {
		const p = { ...clone(DEFAULT_PERSONA), name: "くも🌥" };
		const raw = encodePersonaParam(p);
		expect(raw).toMatch(/^[A-Za-z0-9_-]+$/);
		// creo-character の encodePersonaParam と同じ: UTF-8 JSON を padding 無し base64url
		expect(raw).toBe(
			Buffer.from(JSON.stringify(p), "utf8").toString("base64url"),
		);
		expect(decodePersonaParam(raw)).toEqual(p);
		for (const junk of [
			"",
			"!!!",
			"a",
			"e30",
			"x".repeat(MAX_PERSONA_BYTES * 2 + 1),
		]) {
			expect(decodePersonaParam(junk)).toBeNull();
		}
	});

	test("withPersonaParam keeps other query keys and the hash", () => {
		const url = withPersonaParam(
			"https://hub.chronista.club/persona?x=1#top",
			DEFAULT_PERSONA,
		);
		const u = new URL(url);
		expect(u.pathname).toBe("/persona");
		expect(u.searchParams.get("x")).toBe("1");
		expect(u.hash).toBe("#top");
		expect(decodePersonaParam(u.searchParams.get("p")!)).toEqual(
			DEFAULT_PERSONA,
		);
	});
});
