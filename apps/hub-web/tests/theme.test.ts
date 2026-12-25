import { afterEach, describe, expect, test } from "bun:test";
import {
	applyDocumentTheme,
	composeTheme,
	DEFAULT_LOBBY_THEME,
	LOBBY_THEMES,
	normalizeTheme,
	observeSystemLightMode,
	resolveEffectiveTheme,
	splitTheme,
	systemPrefersLight,
	THEME_FAMILIES,
	THEME_MODES,
	themeLabel,
} from "../../lobby-desktop/ui/src/theme";
import { loadTheme, saveTheme } from "../src/theme";
import { memoryStorage } from "../src/auth";

type Listener = (ev: { matches: boolean }) => void;

/** Installs a controllable `window.matchMedia` / `document` and returns a handle to flip the OS appearance. */
function fakeEnv(light: boolean) {
	const listeners = new Set<Listener>();
	const mql = {
		matches: light,
		media: "(prefers-color-scheme: light)",
		addEventListener: (_: string, l: Listener) => listeners.add(l),
		removeEventListener: (_: string, l: Listener) => listeners.delete(l),
	};
	const html = { dataset: {} as Record<string, string> };
	(globalThis as Record<string, unknown>).window = { matchMedia: () => mql };
	(globalThis as Record<string, unknown>).document = { documentElement: html };
	return {
		html,
		listeners,
		flip(next: boolean) {
			mql.matches = next;
			for (const l of [...listeners]) l({ matches: next });
		},
	};
}

afterEach(() => {
	delete (globalThis as Record<string, unknown>).window;
	delete (globalThis as Record<string, unknown>).document;
});

describe("theme catalog", () => {
	test("6 families in creo-ui order with Hub's oldschool first", () => {
		expect(THEME_FAMILIES.map((f) => [f.id, f.label])).toEqual([
			["oldschool", "Old School"],
			["mint", "Creo"],
			["sora", "Sora"],
			["contrast", "Contrast"],
			["tale", "Tale"],
			["ichimi", "Ichimi"],
		]);
	});

	test("3 modes: system / light / dark", () => {
		expect(THEME_MODES.map((m) => m.id)).toEqual(["system", "light", "dark"]);
	});

	test("18 persisted values = 6 families × 3 modes, default stays oldschool-dark", () => {
		expect(LOBBY_THEMES).toHaveLength(18);
		expect(new Set(LOBBY_THEMES.map((t) => t.id)).size).toBe(18);
		expect(DEFAULT_LOBBY_THEME).toBe("oldschool-dark");
		for (const f of THEME_FAMILIES) {
			for (const m of THEME_MODES) {
				expect(normalizeTheme(`${f.id}-${m.id}`)).toBe(`${f.id}-${m.id}`);
			}
		}
	});

	test("unknown or partial values fall back to the default", () => {
		for (const bad of [null, undefined, "", "system", "tale", "ichimi-auto", "neon-dark"]) {
			expect(normalizeTheme(bad)).toBe("oldschool-dark");
		}
		expect(normalizeTheme("  tale-system ")).toBe("tale-system");
	});

	test("split / compose round-trip", () => {
		expect(splitTheme("ichimi-system")).toEqual({ family: "ichimi", mode: "system" });
		expect(splitTheme("garbage")).toEqual({ family: "oldschool", mode: "dark" });
		expect(composeTheme("contrast", "light")).toBe("contrast-light");
	});

	test("trigger label shows style name and mode", () => {
		expect(themeLabel("oldschool-system")).toBe("Old School · System");
		expect(themeLabel("mint-light")).toBe("Creo · Light");
		expect(themeLabel(undefined)).toBe("Old School · Dark");
	});
});

describe("system mode resolution", () => {
	test("system resolves against the OS appearance; fixed modes pass through", () => {
		expect(resolveEffectiveTheme("sora-system", true)).toBe("sora-light");
		expect(resolveEffectiveTheme("sora-system", false)).toBe("sora-dark");
		expect(resolveEffectiveTheme("sora-dark", true)).toBe("sora-dark");
		expect(resolveEffectiveTheme("sora-light", false)).toBe("sora-light");
	});

	test("without matchMedia it falls back to dark and observing is a no-op", () => {
		expect(systemPrefersLight()).toBe(false);
		const stop = observeSystemLightMode(() => {
			throw new Error("must not be called");
		});
		stop();
		expect(applyDocumentTheme("tale-system")).toBe("tale-dark");
	});

	test("applyDocumentTheme writes the resolved theme to <html data-theme>", () => {
		const env = fakeEnv(true);
		expect(applyDocumentTheme("tale-system")).toBe("tale-light");
		expect(env.html.dataset.theme).toBe("tale-light");
		applyDocumentTheme("tale-system", false);
		expect(env.html.dataset.theme).toBe("tale-dark");
	});

	test("observeSystemLightMode follows OS changes and unsubscribes", () => {
		const env = fakeEnv(false);
		const seen: boolean[] = [];
		const stop = observeSystemLightMode((light) => seen.push(light));
		env.flip(true);
		env.flip(false);
		stop();
		env.flip(true);
		expect(seen).toEqual([true, false]);
		expect(env.listeners.size).toBe(0);
	});
});

describe("hub-web persistence", () => {
	test("saveTheme stores {family}-{mode} and applies the resolved theme", () => {
		const env = fakeEnv(true);
		const prefs = memoryStorage();
		expect(saveTheme(prefs, "ichimi-system")).toBe("ichimi-system");
		expect(prefs.getItem("hub.theme")).toBe("ichimi-system");
		expect(env.html.dataset.theme).toBe("ichimi-light");
		expect(loadTheme(prefs)).toBe("ichimi-system");
	});

	test("an old stored value keeps working; garbage falls back", () => {
		fakeEnv(false);
		const prefs = memoryStorage();
		prefs.setItem("hub.theme", "mint-dark");
		expect(loadTheme(prefs)).toBe("mint-dark");
		prefs.setItem("hub.theme", "rainbow");
		expect(loadTheme(prefs)).toBe("oldschool-dark");
	});
});
