import { render } from "@solidjs/web";
import { App } from "../../src/components/App";
import type { HubConfig } from "../../src/config";
import {
	$,
	$$,
	assert,
	CFG,
	click,
	harness,
	ME,
	submit,
	tick,
	type,
} from "./fixtures";

const token = "h.eyJzdWIiOiJtaXRvIn0.s";
const at = (page: HubConfig["route"]["page"]): HubConfig => ({
	...CFG,
	route: { page },
});

function mount(session: Parameters<typeof App>[0]["session"]) {
	const root = document.getElementById("root")!;
	root.textContent = "";
	return render(() => <App session={session} />, root);
}

async function topForGuestsAndMembers() {
	history.replaceState(null, "", "/");
	const guest = await harness(at("top"), {});
	let dispose = mount(guest.session);
	await tick();
	assert($('[data-region="upEdge"]'), "CUEdgeShell upEdge mounted");
	assert($('[data-region="center"]'), "CUEdgeShell center mounted");
	assert($('[data-testid="public-hub-status"]'), "guest sees Hub service status");
	assert($('[data-testid="top-login"]'), "guest sees primary login CTA in center");
	assert($('[data-testid="login"]'), "upEdge login button");
	assert(!$('[data-testid^="official-"]'), "no public org cards on guest 1st view");
	assert(!$('[data-testid="apps"]'), "no marketing app card list on top");
	assert(!$('[data-testid="mine"]'), "no personal section for guests");
	assert(
		!document.body.textContent?.includes("名義と玄関") &&
			!document.body.textContent?.includes("誰かの「いま」に"),
		"no poetic copy",
	);

	// upEdge direct Creo Apps select jumps straight to the app's /remote endpoint
	const appSelect = $<HTMLSelectElement>('[data-testid="app-select"]')!;
	assert(appSelect, "upEdge Creo Apps direct select");
	appSelect.value = "https://app.creo-memories.in/remote";
	appSelect.dispatchEvent(new Event("change", { bubbles: true }));
	await tick();
	assert(
		guest.assigned.at(-1) === "https://app.creo-memories.in/remote",
		"direct select navigates to /remote endpoint",
	);
	dispose();

	const h = await harness(
		at("top"),
		{
			GetMe: () => ME,
			ListRooms: () => ({
				rooms: [
					{
						roomId: "rm_1",
						name: "ロビー",
						orgUser: null,
						createdBy: "usr_mito",
						createdAt: "",
						slug: null,
						isPublic: false,
						kind: "standard",
					},
				],
				invites: [],
			}),
			ListFollowing: () => ({
				following: [
					{
						usrId: "usr_a",
						handle: "anycreative",
						displayName: "ANYCREATIVE",
						accountType: "organization",
						canonicalPath: "/@anycreative",
					},
				],
			}),
			Upsert: (p) => ({
				kind: "human",
				id: "usr_mito",
				owner: "usr_mito",
				visibility: p.visibility,
				summary: p.summary,
				liveness: "connected",
			}),
			Leave: () => ({ removed: 1 }),
		},
		{ token },
	);
	dispose = mount(h.session);
	await tick(5);
	assert(!$('[data-testid="public-hub-status"]'), "guest status card hidden once logged in");
	assert($('[data-testid="mine"]'), "logged-in user sees own Hub state in center");
	assert(
		$<HTMLAnchorElement>('[data-testid="my-door"]')?.getAttribute("href") ===
			"/@mito",
		"my door",
	);
	assert(
		$('[data-testid="my-rooms"]')?.textContent?.includes("ロビー"),
		"lobby rooms",
	);
	assert(
		$('[data-testid="following"]')?.textContent?.includes("ANYCREATIVE"),
		"following",
	);
	assert($('[data-testid="me"]')?.textContent === "@mito", "top bar shows me");
	await type('[data-testid="door-status"]', "作業中");
	await click('[data-testid="door-public"]');
	const up = h.hub.last("Upsert")!.payload;
	assert(up.kind === "human" && up.visibility === "public", "door opened");
	assert(
		(up.summary as Record<string, unknown>).statusText === "作業中",
		"status text",
	);
	assert(
		$('[data-testid="door-public"]')?.getAttribute("aria-pressed") === "true",
		"door pressed",
	);
	await click('[data-testid="door-off"]');
	assert(h.hub.count("Leave") === 1, "door closed");
	dispose();
}

async function startListsTheApps() {
	history.replaceState(null, "", "/start");
	const h = await harness(at("start"), {});
	const dispose = mount(h.session);
	await tick();
	const a = $<HTMLAnchorElement>('[data-testid="app-creo-memories"]');
	assert(
		a?.getAttribute("href") === "https://app.creo-memories.in/auth/login",
		"login url",
	);
	assert(
		a?.querySelector("img")?.getAttribute("src") ===
			"https://creo-memories.in/creo-logo-v2.svg",
		"official icon",
	);
	assert(document.body.textContent?.includes("vp auth login"), "VP hint");
	dispose();
}

async function settingsForGuestsAndMembers() {
	history.replaceState(null, "", "/settings");
	const guest = await harness(at("settings"), {});
	let dispose = mount(guest.session);
	await tick();
	await click('[data-testid="settings-login"]');
	assert(guest.assigned[0]?.includes("/authorize?"), "login from settings");
	assert(
		guest.storage.getItem("hub.auth.return_to") === "/settings",
		"returns to settings",
	);
	dispose();

	let me = {
		...ME,
		handle: null as string | null,
		canonicalPath: null as string | null,
	};
	const h = await harness(
		at("settings"),
		{
			GetMe: () => me,
			ListPublishers: () => ({
				publishers: me.handle
					? [
							{
								usrId: "usr_mito",
								handle: me.handle,
								accountType: "user",
								canonicalPath: `/@${me.handle}`,
								role: null,
								publications: [
									{
										slug: "log",
										title: "日誌",
										canonicalPath: `/@${me.handle}/log`,
									},
								],
							},
						]
					: [],
			}),
			ChangeHandle: (p) =>
				me.handle
					? {
							error: "handle was changed less than 30 days ago",
							reason: "cooldown",
							until: "2027-01-10T00:00:00Z",
						}
					: (me = {
							...me,
							handle: String(p.handle),
							canonicalPath: `/@${p.handle}`,
							handleChangedAt: new Date().toISOString(),
						}),
			UpdateDisplayName: (p) =>
				(me = { ...me, displayName: p.display_name as string | null }),
		},
		{ token },
	);
	dispose = mount(h.session);
	await tick(5);
	// 並び: Creo ID（見るだけ）→ handle → 呼び名 → 名義。
	const order = [
		"settings-creo-id",
		"settings-handle",
		"settings-name",
		"settings-publishers",
	].map((id) =>
		$$("[data-testid]").findIndex(
			(el) => el.getAttribute("data-testid") === id,
		),
	);
	assert(
		order.every((i, k) => i >= 0 && (k === 0 || i > order[k - 1])),
		`section order ${order}`,
	);

	await type('[data-testid="handle-input"]', "Mito");
	await submit('[data-testid="handle-form"]');
	assert(
		h.hub.last("ChangeHandle")?.payload.handle === "mito",
		"claim lowercased",
	);
	assert(
		$('[data-testid="settings-message"]')?.textContent?.includes("@mito"),
		"claimed message",
	);
	await tick(3);
	assert(
		$('[data-testid="settings-publishers"]')?.textContent?.includes("日誌"),
		"publications listed",
	);
	assert(
		$<HTMLInputElement>('[data-testid="handle-input"]')?.disabled === true,
		"cooldown disables rename",
	);
	assert(
		$('[data-testid="handle-note"]')?.textContent?.includes(
			"次に変えられるのは",
		),
		"cooldown date shown",
	);

	await type('[data-testid="name-input"]', "みとさん");
	await submit('[data-testid="name-form"]');
	assert(
		h.hub.last("UpdateDisplayName")?.payload.display_name === "みとさん",
		"display name saved",
	);
	await type('[data-testid="name-input"]', "   ");
	await submit('[data-testid="name-form"]');
	assert(
		h.hub.last("UpdateDisplayName")?.payload.display_name === null,
		"blank clears",
	);

	await click('[data-testid="logout"]');
	await tick(4);
	assert(
		h.storage.getItem("hub.auth.access_token") === null,
		"token forgotten",
	);
	assert($('[data-testid="settings-guest"]'), "back to guest view");
	dispose();
}

async function themeIsSharedWithTheLobbyAndRemembered() {
	history.replaceState(null, "", "/");
	const h = await harness(at("top"), {});
	const dispose = mount(h.session);
	await tick();
	const select = $<HTMLSelectElement>('[data-testid="theme"]')!;
	assert(select.querySelectorAll("option").length >= 5, "lobby themes offered");
	select.value = "mint-dark";
	select.dispatchEvent(new Event("change", { bubbles: true }));
	await tick();
	assert(
		document.documentElement.dataset.theme === "mint-dark",
		"theme applied",
	);
	assert(
		h.session.prefs?.getItem("hub.theme") === "mint-dark",
		"theme remembered",
	);
	dispose();
}

async function unknownRoutesShowNotFound() {
	const h = await harness(at("notFound"), {});
	const dispose = mount(h.session);
	await tick();
	assert($('[data-testid="not-found"]'), "not found page");
	dispose();
}

async function reconnectsAfterTheConnectionDrops() {
	const h = await harness(at("top"), {});
	const dispose = mount(h.session);
	await tick();
	const first = h.hub;
	first.drop();
	await tick();
	assert(
		$('[data-testid="connection"]')?.getAttribute("data-state") !== "online",
		"shows offline",
	);
	await new Promise((r) => setTimeout(r, 30));
	await tick();
	assert(h.hub !== first, "reconnected with a new hub");
	assert(
		$('[data-testid="connection"]')?.getAttribute("data-state") === "online",
		"online again",
	);
	dispose();
}

export async function runSuite() {
	await topForGuestsAndMembers();
	await startListsTheApps();
	await settingsForGuestsAndMembers();
	await themeIsSharedWithTheLobbyAndRemembered();
	await unknownRoutesShowNotFound();
	await reconnectsAfterTheConnectionDrops();
}
