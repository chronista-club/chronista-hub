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
	assert($('[data-testid="persona-preview"]'), "SVG preview");
	assert(
		$<HTMLInputElement>('[data-testid="persona-name"]')!.value === "Creo",
		"default name",
	);
	assert(!$('[data-testid="persona-save"]'), "guests cannot save to the Hub");
	assert($('[data-testid="persona-login"]'), "guests are offered a login");
	assert(
		h.hub.count("GetPersona") === 0,
		"guests do not ask the Hub for a persona",
	);

	await type('[data-testid="persona-name"]', "くも");
	const p = urlPersona();
	assert(p?.name === "くも", `URL follows the draft: ${location.search}`);
	assert(
		$<HTMLTextAreaElement>('[data-testid="persona-json"]')!.value.includes(
			'"name": "くも"',
		),
		"JSON view follows the draft",
	);

	// 通らない下書きは URL に載せず、保存もコピー URL も出さない。
	await type('[data-testid="persona-name"]', "   ");
	assert($('[data-testid="persona-invalid"]'), "blank name is flagged");
	assert(
		urlPersona()?.name === "くも",
		"invalid draft is not written to the URL",
	);
	assert(
		$<HTMLButtonElement>('[data-testid="persona-copy-url"]')!.disabled,
		"copy URL disabled while invalid",
	);
	await type('[data-testid="persona-name"]', "くも");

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
		$<HTMLInputElement>('[data-testid="persona-name"]')!.value === "持ち帰り",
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
		$<HTMLInputElement>('[data-testid="persona-name"]')!.value === "Mochi",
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

	await type('[data-testid="persona-name"]', "ぽこ");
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
		$<HTMLInputElement>('[data-testid="persona-name"]')!.value === "ぽこ",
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

async function previewAvoidsInlineStyle() {
	history.replaceState(null, "", "/persona");
	const h = await harness(at("persona"), {});
	const dispose = mount(h.session);
	await tick();
	assert(
		!document.querySelector("#root [style]"),
		"no inline style attributes (CSP style-src 'self')",
	);
	const mouth = $<HTMLSelectElement>('[data-testid="persona-mouth-style"]')!;
	mouth.value = "cat";
	mouth.dispatchEvent(new Event("change", { bubbles: true }));
	await tick();
	assert(
		$('[data-testid="persona-mouth"]')?.getAttribute("data-mouth") === "cat",
		"preview follows mouth style",
	);
	assert(urlPersona()?.style.mouth.style === "cat", "URL follows mouth style");
	dispose();
}

export async function runSuite() {
	await guestEditsAndTakesItHome();
	await aDraftInTheUrlWinsOverTheSavedOne();
	await membersSaveAndClear();
	await settingsLeadsToPersona();
	await previewAvoidsInlineStyle();
}
