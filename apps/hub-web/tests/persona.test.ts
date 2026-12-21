import { describe, expect, test } from "bun:test";
import {
	DEFAULT_PERSONA,
	decodePersonaParam,
	encodePersonaParam,
	MAX_PERSONA_BYTES,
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
