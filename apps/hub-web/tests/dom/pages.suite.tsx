import { createSignal } from "solid-js";
import { render } from "@solidjs/web";
import { App } from "../../src/components/App";
import { RoomStream } from "../../src/components/RoomStream";
import type { HubConfig } from "../../src/config";
import type { HubApi, RoomSubscription } from "../../src/hub";
import type { RoomEvent, RoomMessage } from "../../src/room-events";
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

	// DeleteAccount: error keeps user logged in; success logs out AND keeps completion message visible.
	let blockDelete = true;
	const hd = await harness(
		at("settings"),
		{
			GetMe: () => ME,
			ListPublishers: () => ({ publishers: [] }),
			DeleteAccount: () =>
				blockDelete
					? { error: "temporary server failure" }
					: { deleted: true, usrId: "usr_mito" },
		},
		{ token },
	);
	const authedHub = hd.hub;
	dispose = mount(hd.session);
	await tick(5);
	assert($('[data-testid="settings-delete-account"]'), "delete section shown");
	assert(
		$('[data-testid="settings-delete-account"]')?.textContent?.includes(
			"Apple でサインイン",
		),
		"delete section includes Sign in with Apple revocation note",
	);
	await click('[data-testid="delete-account-open"]');
	await click('[data-testid="delete-account-confirm"]');
	await tick(4);
	assert(
		$('[data-testid="settings-message"]')?.textContent?.includes(
			"temporary server failure",
		),
		"delete error shown",
	);
	assert(
		hd.storage.getItem("hub.auth.access_token") === token,
		"failure does not log out",
	);
	blockDelete = false;
  await click('[data-testid="delete-account-open"]');
	await click('[data-testid="delete-account-confirm"]');
	await tick(5);
	assert(authedHub.count("DeleteAccount") === 2, "delete rpc called twice");
	assert(
		hd.storage.getItem("hub.auth.access_token") === null,
		"token forgotten after deletion",
	);
	assert($('[data-testid="settings-guest"]'), "back to guest after deletion");
	assert(
		$('[data-testid="settings-message"]')?.textContent?.includes(
			"削除しました",
		),
		"completion message remains visible after logout",
	);
	dispose();
}

async function settingsTermsAndBlockedUsers() {
	history.replaceState(null, "", "/settings");
	let meState = {
		...ME,
		termsAcceptedAt: null as string | null,
		termsVersion: null as string | null,
		requiredTermsVersion: "1.0",
	};
	let blocked = [
		{
			usrId: "usr_spam",
			handle: "spammer",
			displayName: "Spammer",
			createdAt: "2027-01-01T00:00:00Z",
		},
	];
	const h = await harness(
		at("settings"),
		{
			GetMe: () => meState,
			ListPublishers: () => ({ publishers: [] }),
			ListBlockedUsers: () => ({ blockedUsers: blocked }),
			AcceptTerms: (p) => {
				meState = {
					...meState,
					termsAcceptedAt: "2027-01-01T00:00:00Z",
					termsVersion: String(p.version ?? "1.0"),
				};
				return meState;
			},
			UnblockUser: (p) => {
				blocked = blocked.filter((u) => u.usrId !== p.user);
				return { unblocked: true };
			},
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick(5);
	assert($('[data-testid="settings-accept-terms"]'), "shows accept terms CTA");
	assert($('[data-testid="blocked-user-usr_spam"]'), "shows blocked user");
	await click('[data-testid="settings-accept-terms"]');
	await tick(4);
	assert($('[data-testid="terms-accepted-status"]'), "terms accepted status shown");
	await click('[data-testid="unblock-user-usr_spam"]');
	await tick(4);
	assert($('[data-testid="blocked-users-empty"]'), "unblocked list empty");
	dispose();
}

/** `<html data-theme>`（関数にして assert 後の型の絞り込みを避ける）。 */
const htmlTheme = (): string | undefined => document.documentElement.dataset.theme;

/** OS の外観を差し替えられる `matchMedia`（`(prefers-color-scheme: light)` だけ答える）。 */
function fakeColorScheme(light: boolean) {
	const listeners = new Set<(ev: { matches: boolean }) => void>();
	const mql = {
		matches: light,
		media: "(prefers-color-scheme: light)",
		addEventListener: (_: string, l: (ev: { matches: boolean }) => void) => listeners.add(l),
		removeEventListener: (_: string, l: (ev: { matches: boolean }) => void) => listeners.delete(l),
	};
	const original = window.matchMedia;
	(window as unknown as { matchMedia: unknown }).matchMedia = () => mql;
	return {
		listeners,
		flip(next: boolean) {
			mql.matches = next;
			for (const l of [...listeners]) l({ matches: next });
		},
		restore() {
			(window as unknown as { matchMedia: unknown }).matchMedia = original;
		},
	};
}

async function themeLivesInTheDownEdgeAndIsRemembered() {
	history.replaceState(null, "", "/");
	const os = fakeColorScheme(false);
	const h = await harness(at("top"), {});
	const dispose = mount(h.session);
	await tick();

	assert($('[data-region="downEdge"]'), "CUEdgeShell downEdge mounted");
	assert(!$('[data-region="upEdge"] select[aria-label="テーマ"]'), "no theme select left in the upEdge");
	const trigger = $<HTMLButtonElement>('[data-region="downEdge"] [data-testid="theme-trigger"]');
	assert(trigger, "theme trigger sits in the downEdge");
	assert(trigger!.querySelector("svg path"), "palette icon rendered");
	assert(!document.querySelector("#root [style]"), "no inline style attributes (CSP style-src 'self')");
	assert($('[data-testid="theme-label"]')?.textContent === "Old School · Dark", "default label");
	assert(!$('[data-testid="theme-popover"]'), "popover closed by default");
	assert(trigger!.getAttribute("aria-expanded") === "false", "aria-expanded=false");

	await click('[data-testid="theme-trigger"]');
	assert($('[data-testid="theme-popover"]'), "popover opens on tap");
	assert(trigger!.getAttribute("aria-expanded") === "true", "aria-expanded=true");
	assert($$('[data-testid^="theme-mode-"]').length === 3, "3 appearance modes");
	assert($$('[data-testid^="theme-family-"]').length === 6, "6 styles");
	assert(
		$('[data-testid="theme-mode-dark"]')?.getAttribute("aria-checked") === "true",
		"current mode checked",
	);

	await click('[data-testid="theme-family-mint"]');
	assert(htmlTheme() === "mint-dark", "style applied");
	assert(h.session.prefs?.getItem("hub.theme") === "mint-dark", "style remembered");
	assert($('[data-testid="theme-label"]')?.textContent === "Creo · Dark", "label follows the style");

	await click('[data-testid="theme-mode-system"]');
	assert(h.session.prefs?.getItem("hub.theme") === "mint-system", "system mode remembered");
	assert(htmlTheme() === "mint-dark", "system resolved to OS dark");
	os.flip(true);
	await tick();
	assert(htmlTheme() === "mint-light", "follows OS switching to light");
	os.flip(false);
	await tick();
	assert(htmlTheme() === "mint-dark", "follows OS back to dark");

	await click('[data-testid="theme-mode-light"]');
	os.flip(false);
	await tick();
	assert(htmlTheme() === "mint-light", "fixed light ignores the OS");

	document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
	await tick();
	assert(!$('[data-testid="theme-popover"]'), "Escape closes the popover");

	await click('[data-testid="theme-trigger"]');
	assert($('[data-testid="theme-popover"]'), "re-opened");
	document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
	await tick();
	assert(!$('[data-testid="theme-popover"]'), "outside tap closes the popover");

	dispose();
	assert(os.listeners.size === 0, "OS appearance listener released on dispose");
	os.restore();

	// 再訪でも覚えている
	const h2 = await harness(at("top"), {});
	h2.session.prefs?.setItem("hub.theme", "ichimi-system");
	const os2 = fakeColorScheme(true);
	const dispose2 = mount(h2.session);
	await tick();
	assert($('[data-testid="theme-label"]')?.textContent === "Ichimi · System", "remembered label");
	assert(htmlTheme() === "ichimi-light", "remembered system resolved");
	dispose2();
	os2.restore();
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

async function roomStreamHydratesAndDropsStaleListMessagesOnBlock() {
	const msgBob: RoomMessage = {
		msgId: "msg_b1",
		roomId: "rm_test",
		seq: 1,
		senderKind: "human",
		senderId: "usr_bob",
		body: "bob-msg",
		target: null,
		deleted: false,
		createdAt: "2027-01-01T00:00:00Z",
		deletedAt: null,
		senderHandle: "bob",
	};
	const msgCarol: RoomMessage = {
		msgId: "msg_c2",
		roomId: "rm_test",
		seq: 2,
		senderKind: "human",
		senderId: "usr_carol",
		body: "carol-msg",
		target: null,
		deleted: false,
		createdAt: "2027-01-01T00:00:01Z",
		deletedAt: null,
		senderHandle: "carol",
	};
	const subs: Array<(e: RoomEvent) => void> = [];
	const resolvers: Array<(v: { messages: RoomMessage[] }) => void> = [];
	const fakeHub: HubApi = {
		authenticated: true,
		async call<T>(_ch: string, method: string) {
			if (method === "ListMessages") {
				return await new Promise<{ messages: RoomMessage[] }>((resolve) => {
					resolvers.push(resolve);
				}) as T;
			}
			if (method === "List") return { presence: [] } as T;
			if (method === "GetRoom") return { machines: [], machineHandles: {} } as T;
			return {} as T;
		},
		async subscribeRoom(roomId, onEvent): Promise<RoomSubscription> {
			subs.push(onEvent);
			return {
				snapshot: { event: "snapshot", roomId, lastSeq: 2, messages: [] },
				close: async () => {},
			};
		},
		onDisconnect() {},
		async close() {},
	};
	const h = await harness(at("top"), {});
	const [hubSig] = createSignal<HubApi | null>(fakeHub);
	const [meSig] = createSignal(ME);
	const s = { ...h.session, hub: hubSig, me: meSig };
	const root = document.getElementById("root")!;
	root.textContent = "";
	const dispose = render(
		() => <RoomStream session={s} roomId="rm_test" postable={false} label="#test" />,
		root,
	);
	await tick();
	const listCount = () => resolvers.length;
	assert(listCount() === 1, "hydrates via ListMessages when initial snapshot is empty with lastSeq > 0");
	// 1 回目の ListMessages を未完了のまま visibility_changed（ブロック通知）を発生させる
	subs[0]({ kind: "visibility_changed", roomId: "rm_test" });
	await tick();
	assert(listCount() === 2, "visibility_changed re-subscribes and re-fetches history");
	// 2 回目（ブロック後: Carol のみ）が先に到着
	resolvers[1]({ messages: [msgCarol] });
	await tick();
	assert(document.querySelector('[data-testid="msg-2"]')?.textContent?.includes("carol-msg") === true, "carol visible");
	assert(!document.querySelector('[data-testid="msg-1"]'), "bob hidden");
	// 遅延していた 1 回目（ブロック前: Bob + Carol）が後から到着しても Bob は復活しない
	resolvers[0]({ messages: [msgBob, msgCarol] });
	await tick();
	assert(!document.querySelector('[data-testid="msg-1"]'), "stale ListMessages must not resurrect bob");
	assert(document.querySelector('[data-testid="msg-2"]')?.textContent?.includes("carol-msg") === true, "carol stays visible");
	// 解除通知（visibility_changed）で履歴復元
	subs[1]({ kind: "visibility_changed", roomId: "rm_test" });
	await tick();
	assert(listCount() === 3, "unblock visibility_changed re-fetches history");
	resolvers[2]({ messages: [msgBob, msgCarol] });
	await tick();
	assert(document.querySelector('[data-testid="msg-1"]')?.textContent?.includes("bob-msg") === true, "bob restored after unblock");
	assert(document.querySelector('[data-testid="msg-2"]')?.textContent?.includes("carol-msg") === true, "carol still visible");
	dispose();
}

export async function runSuite() {
	await topForGuestsAndMembers();
	await startListsTheApps();
	await settingsForGuestsAndMembers();
	await settingsTermsAndBlockedUsers();
	await roomStreamHydratesAndDropsStaleListMessagesOnBlock();
	await themeLivesInTheDownEdgeAndIsRemembered();
	await unknownRoutesShowNotFound();
	await reconnectsAfterTheConnectionDrops();
}
