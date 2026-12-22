import { render } from "@solidjs/web";
import { App } from "../../src/components/App";
import type { HubConfig } from "../../src/config";
import {
	type CreoPersona,
	DEFAULT_PERSONA,
	decodePersonaParam,
	encodePersonaParam,
} from "../../src/persona/model";
import { $, assert, CFG, click, harness, ME, tick, type } from "./fixtures";

const token = "h.eyJzdWIiOiJtaXRvIn0.s";
const at = (
	page: HubConfig["route"]["page"],
	patch: Partial<HubConfig> = {},
): HubConfig => ({
	...CFG,
	...patch,
	route: { page },
});

function mount(session: Parameters<typeof App>[0]["session"]) {
	const root = document.getElementById("root")!;
	root.textContent = "";
	return render(() => <App session={session} />, root);
}

/** `<CreoCharacterEditor />`（creo-character v0.1.0）の名前欄。testid が無いので構造で引く。 */
const NAME = '[data-testid="persona-editor"] .cu-char-editor-controls input[type="text"]';
const buttonByText = (label: string) =>
	[...document.querySelectorAll<HTMLButtonElement>('[data-testid="persona-editor"] button')].find(
		(b) => b.textContent?.trim() === label,
	);

const urlPersona = () => {
	const raw = new URLSearchParams(location.search).get("p");
	return raw ? decodePersonaParam(raw) : null;
};

const SAVED: CreoPersona = {
	...structuredClone(DEFAULT_PERSONA),
	name: "Mochi",
	typeId: "creo-mochi",
	seed: 42,
};

async function guestEditsAndTakesItHome() {
	history.replaceState(null, "", "/persona");
	const h = await harness(at("persona"), {});
	const dispose = mount(h.session);
	await tick();
	assert($('[data-testid="persona-page"]'), "persona page mounted");
	assert(
		$('[data-testid="persona-editor"] .cu-char-stage'),
		"creo-character stage preview",
	);
	assert(
		$<HTMLInputElement>(NAME)!.value === "Creo",
		"default name",
	);
	assert(!$('[data-testid="persona-save"]'), "guests cannot save to the Hub");
	assert($('[data-testid="persona-login"]'), "guests are offered a login");
	assert(
		h.hub.count("GetPersona") === 0,
		"guests do not ask the Hub for a persona",
	);

	await type(NAME, "くも");
	const p = urlPersona();
	assert(p?.name === "くも", `URL follows the draft: ${location.search}`);
	assert(
		$<HTMLTextAreaElement>('[data-testid="persona-json"]')!.value.includes(
			'"name": "くも"',
		),
		"JSON view follows the draft",
	);

	// 通らない下書きは URL に載せず、保存もコピー URL も出さない。
	// 空欄はエディタが既定名に戻すので、通らない下書きの代表は「ゼロ幅文字だけの名前」（mako 裁定 2026-12-22）。
	await type(NAME, "\u200b");
	assert($('[data-testid="persona-invalid"]'), "invisible-only name is flagged");
	assert(
		urlPersona()?.name === "くも",
		"invalid draft is not written to the URL",
	);
	assert(
		$<HTMLButtonElement>('[data-testid="persona-copy-url"]')!.disabled,
		"copy URL disabled while invalid",
	);
	await type(NAME, "くも");

	// ログインは今の下書き（?p=）ごと戻ってくる。
	await click('[data-testid="persona-login"]');
	await tick(6);
	const returnTo = h.storage.getItem("hub.auth.return_to") ?? "";
	assert(
		returnTo.startsWith("/persona?p="),
		`returns with the draft: ${returnTo}`,
	);
	assert(
		h.assigned.at(-1)?.startsWith("https://id.creo-memories.in/authorize"),
		"goes to Creo ID",
	);
	dispose();

	// ログイン設定が無い環境でも編集はできる。
	const bare = await harness(at("persona", { auth: null }), {});
	const d2 = mount(bare.session);
	await tick();
	assert($('[data-testid="persona-editor"]'), "editor without login config");
	assert(!$('[data-testid="persona-login"]'), "no login button without config");
	d2();
}

async function aDraftInTheUrlWinsOverTheSavedOne() {
	const draft = { ...structuredClone(DEFAULT_PERSONA), name: "持ち帰り" };
	history.replaceState(null, "", `/persona?p=${encodePersonaParam(draft)}`);
	const h = await harness(
		at("persona"),
		{ GetMe: () => ME, GetPersona: () => ({ persona: SAVED }) },
		{ token },
	);
	const dispose = mount(h.session);
	await tick();
	assert(h.hub.count("GetPersona") === 1, "loads the saved persona");
	assert(
		$<HTMLInputElement>(NAME)!.value === "持ち帰り",
		"URL draft is not overwritten by the Hub",
	);
	assert($('[data-testid="persona-clear"]'), "saved persona can be cleared");
	dispose();

	// 壊れた ?p= は無視して Hub の値を出す。
	history.replaceState(null, "", "/persona?p=%%%");
	const h2 = await harness(
		at("persona"),
		{ GetMe: () => ME, GetPersona: () => ({ persona: SAVED }) },
		{ token },
	);
	const d2 = mount(h2.session);
	await tick();
	assert(
		$<HTMLInputElement>(NAME)!.value === "Mochi",
		"saved persona shown",
	);
	d2();
}

async function membersSaveAndClear() {
	history.replaceState(null, "", "/persona");
	let stored: unknown = null;
	const h = await harness(
		at("persona"),
		{
			GetMe: () => ME,
			GetPersona: () => ({ persona: stored }),
			SetPersona: (p) => {
				stored = {
					...(p.persona as CreoPersona),
					name: (p.persona as CreoPersona).name.trim(),
				};
				return { persona: stored };
			},
			DeletePersona: () => {
				const removed = stored !== null;
				stored = null;
				return { removed, persona: null };
			},
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick();
	assert($('[data-testid="persona-unsaved"]'), "nothing saved yet");
	assert(!$('[data-testid="persona-clear"]'), "nothing to clear");

	await type(NAME, "ぽこ");
	await click('[data-testid="persona-save"]');
	await tick();
	const sent = h.hub.last("SetPersona")?.payload.persona as CreoPersona;
	assert(
		sent?.name === "ぽこ" && sent.schemaVersion === 1,
		`sent: ${JSON.stringify(sent)}`,
	);
	assert(h.hub.last("SetPersona")?.channel === "account", "account channel");
	assert(
		$('[data-testid="persona-message"]')?.textContent?.includes("保存しました"),
		"saved message",
	);
	assert($('[data-testid="persona-clear"]'), "can clear after saving");

	await click('[data-testid="persona-clear"]');
	await tick();
	assert(h.hub.count("DeletePersona") === 1, "DeletePersona called");
	assert(!$('[data-testid="persona-clear"]'), "clear button gone");
	assert(
		$<HTMLInputElement>(NAME)!.value === "ぽこ",
		"the draft stays on screen after clearing",
	);
	dispose();

	// Hub の拒否はそのまま見せる。
	const bad = await harness(
		at("persona"),
		{
			GetMe: () => ME,
			GetPersona: () => ({ persona: null }),
			SetPersona: () => ({
				error: "invalid persona: seed must be an integer in 0..=4294967295",
			}),
		},
		{ token },
	);
	const d2 = mount(bad.session);
	await tick();
	await click('[data-testid="persona-save"]');
	await tick();
	assert(
		$('[data-testid="persona-message"]')?.textContent?.includes(
			"invalid persona",
		),
		"error shown",
	);
	d2();
}

async function settingsLeadsToPersona() {
	history.replaceState(null, "", "/settings");
	const guest = await harness(at("settings"), {});
	let dispose = mount(guest.session);
	await tick();
	assert(
		$<HTMLAnchorElement>('[data-testid="settings-persona-link"]')?.getAttribute(
			"href",
		) === "/persona",
		"guest link",
	);
	dispose();
	const h = await harness(
		at("settings"),
		{ GetMe: () => ME, ListPublishers: () => ({ publishers: [] }) },
		{ token },
	);
	dispose = mount(h.session);
	await tick();
	assert($('[data-testid="settings-persona"]'), "member section");
	assert(
		$<HTMLAnchorElement>('[data-testid="settings-persona-link"]')?.getAttribute(
			"href",
		) === "/persona",
		"member link",
	);
	dispose();
}

async function editorIsCspSafeAndFollowsTheDraft() {
	history.replaceState(null, "", "/persona");
	const h = await harness(at("persona"), {});
	const dispose = mount(h.session);
	await tick();
	assert(
		!document.querySelector("#root [style]"),
		"no inline style attributes (CSP style-src 'self')",
	);
	assert(
		$('[data-testid="persona-editor"] .cu-char-stage')?.getAttribute(
			"data-renderer",
		) === "svg",
		"falls back to SVG without WebGL",
	);
	const cat = buttonByText("ねこ口");
	assert(cat, "mouth chip");
	cat!.click();
	await tick();
	assert(
		buttonByText("ねこ口")?.getAttribute("aria-pressed") === "true",
		"editor follows mouth style",
	);
	assert(urlPersona()?.style.mouth.style === "cat", "URL follows mouth style");
	assert(
		!document.querySelector("#root [style]"),
		"still no inline style after editing",
	);
	dispose();
}

async function namesAreFittedForTheHub() {
	history.replaceState(null, "", "/persona");
	let stored: unknown = null;
	const h = await harness(
		at("persona"),
		{
			GetMe: () => ME,
			GetPersona: () => ({ persona: stored }),
			SetPersona: (p) => {
				stored = p.persona;
				return { persona: stored };
			},
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick();

	// v0.1.0 は UTF-16 で 64 に切るので、63 文字＋絵文字 2 つだと上位サロゲートだけが残る。境界で code point に切り直す。
	await type(NAME, `${"a".repeat(63)}🌥🌥`);
	const fitted = urlPersona();
	assert(
		fitted?.name === `${"a".repeat(63)}🌥` || fitted?.name === "a".repeat(63),
		`name fitted to 64 code points: ${JSON.stringify(fitted?.name)}`,
	);
	assert(fitted?.style.name === fitted?.name, "style.name follows name");
	assert(!$('[data-testid="persona-invalid"]'), "fitted name is valid");

	await type(NAME, "ぽこ");
	await click('[data-testid="persona-save"]');
	await tick();
	const sent = h.hub.last("SetPersona")?.payload.persona as CreoPersona;
	assert(
		sent?.name === "ぽこ" && sent.style.name === "ぽこ",
		`style.name is synced before saving: ${JSON.stringify(sent?.style.name)}`,
	);

	dispose();

	// 一度も編集していない ?p= の下書き（creo-character を syncUrlParam で直接使うと style.name ≠ name の URL ができる）も、保存前に揃える。
	const foreign = {
		...structuredClone(DEFAULT_PERSONA),
		name: "Mochi",
		style: { ...structuredClone(DEFAULT_PERSONA.style), name: "Creo" },
	};
	history.replaceState(null, "", `/persona?p=${encodePersonaParam(foreign)}`);
	const h3 = await harness(
		at("persona"),
		{
			GetMe: () => ME,
			GetPersona: () => ({ persona: null }),
			SetPersona: (p) => ({ persona: p.persona }),
		},
		{ token },
	);
	const d3 = mount(h3.session);
	await tick();
	await click('[data-testid="persona-save"]');
	await tick();
	const sent3 = h3.hub.last("SetPersona")?.payload.persona as CreoPersona;
	assert(
		sent3?.name === "Mochi" && sent3.style.name === "Mochi",
		`unedited ?p= draft is fitted before saving: ${JSON.stringify(sent3?.style.name)}`,
	);
	d3();
	history.replaceState(null, "", "/persona");
	const h4 = await harness(
		at("persona"),
		{
			GetMe: () => ME,
			GetPersona: () => ({ persona: stored }),
			SetPersona: (p) => ({ persona: p.persona }),
		},
		{ token },
	);
	const d4 = mount(h4.session);
	await tick();

	// mako 裁定: ゼロ幅文字だけの名前は保存できない。
	await type(NAME, "ぽこ");
	await type(NAME, "\u200b\u2060");
	assert($('[data-testid="persona-invalid"]'), "invisible-only name is flagged");
	assert(
		$<HTMLButtonElement>('[data-testid="persona-save"]')!.disabled,
		"save disabled for invisible-only name",
	);
	assert(urlPersona()?.name === "ぽこ", "invisible-only name is not written to the URL");
	d4();
}

export async function runSuite() {
	await guestEditsAndTakesItHome();
	await aDraftInTheUrlWinsOverTheSavedOne();
	await membersSaveAndClear();
	await settingsLeadsToPersona();
	await editorIsCspSafeAndFollowsTheDraft();
	await namesAreFittedForTheHub();
}
