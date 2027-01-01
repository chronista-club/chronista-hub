import { render } from "@solidjs/web";
import { App } from "../../src/components/App";
import { DEFAULT_PERSONA } from "../../src/persona/model";
import {
	$,
	$$,
	assert,
	CENTER,
	CFG,
	click,
	door,
	harness,
	ME,
	msg,
	submit,
	tick,
	type,
} from "./fixtures";

const token = "h.eyJzdWIiOiJtaXRvIn0.s";

function mount(session: Parameters<typeof App>[0]["session"]) {
	const root = document.getElementById("root")!;
	root.innerHTML = "";
	return render(() => <App session={session} />, root);
}

async function guestSeesTheFrontDoorAndTheCenterStream() {
	history.replaceState(null, "", "/@anycreative#center");
	const h = await harness(CFG, {
		GetFrontDoor: (p) =>
			p.activity_cursor
				? door({
						activity: {
							items: [
								{
									...door().activity!.items[0],
									itemKey: "older",
									title: "Older",
								},
							],
							nextCursor: null,
						},
					})
				: door(),
		ResolveRoom: () => ({ ...CENTER, ownerHandle: "anycreative" }),
		__messages: () => [{ ...msg(1, "おはよう"), senderHandle: "mako" }],
	});
	const dispose = mount(h.session);
	await tick(6);

	assert(
		$('[data-testid="door-name"]')?.textContent === "ANYCREATIVE",
		"display name",
	);
	assert(
		$('[data-testid="door-handle"]')?.textContent === "@anycreative",
		"@handle",
	);
	assert($('[data-testid="door-kind"]')?.textContent === "団体", "kind badge");
	assert(
		$('[data-testid="door-bio"]')?.textContent === "つくる人たちの集まり",
		"bio",
	);
	assert(
		$('[data-testid="door-followers"]')?.textContent?.includes("12"),
		"follower count",
	);
	const discord = $<HTMLAnchorElement>('[data-testid="pinned-link"]');
	assert(
		discord?.getAttribute("href") === "https://discord.gg/anycreative",
		"pinned link href",
	);
	assert(discord?.getAttribute("rel")?.includes("noopener"), "pinned link rel");

	// #center は初期表示で選ばれ、Guest のまま stream を購読する。
	assert(
		$('[data-testid="room-chip-center"]')?.getAttribute("aria-pressed") ===
			"true",
		"center auto-selected",
	);
	assert(
		h.hub.last("ResolveRoom")?.payload.slug === "center",
		"resolve by handle + slug",
	);
	assert(
		h.hub.subscriptions[0]?.roomId === "rm_anycreativecenter",
		"subscribed",
	);
	assert(
		$('[data-testid="room-messages"]')?.textContent?.includes("おはよう"),
		"snapshot shown",
	);
	assert(
		$('[data-testid="room-messages"] .hub-message-who')?.textContent ===
			"@mako",
		"sender shown as @handle, not a raw usr_ id",
	);
	h.hub.subscriptions[0].push({ kind: "message", message: msg(2, "新着です") });
	await tick();
	assert(
		$('[data-testid="room-messages"]')?.textContent?.includes("新着です"),
		"pushed message shown",
	);
	assert(!$('[data-testid="composer"]'), "guests cannot post");
	assert(
		$('[data-testid="join-login"]'),
		"guests are invited to log in to join",
	);

	// 気配と Activity は reply にキーがあるときだけ。既定（features.fields=false）では club-field を出さず ListFields も呼ばない。
	assert($$('[data-testid="presence-card"]').length === 1, "default fields=false hides club-field presence card");
	assert(
		$('[data-testid="presence-section"]')?.textContent?.includes(
			"Studio Machine",
		),
		"machine name",
	);
	assert(
		!$('[data-testid="presence-section"]')?.textContent?.includes("Club Field"),
		"club-field badge hidden while fields feature flag is false",
	);
	assert(!$('[data-testid="fields-section"]'), "fields-section hidden by default");
	assert(!h.hub.last("ListFields"), "ListFields skipped while fields feature flag is false");
	const read = $<HTMLAnchorElement>('[data-testid="activity-link"]');
	assert(read?.textContent?.includes("全文を読む"), "activity read link");
	assert(
		read?.getAttribute("href") === "https://app.creo-memories.in/r/atl_ship",
		"activity href",
	);
	await click('[data-testid="activity-more"]');
	assert(
		h.hub.last("GetFrontDoor")?.payload.activity_cursor === "c1",
		"paged with nextCursor",
	);
	assert(
		$$('[data-testid="activity-item"]').length === 2,
		"older items appended",
	);
	assert(!$('[data-testid="activity-more"]'), "no more pages");

	// Follow は Creo ID へ。戻ってから実行する控えを残す。
	await click('[data-testid="follow"]');
	assert(
		h.assigned[0]?.startsWith("https://id.creo-memories.in/authorize?"),
		"went to Creo ID",
	);
	assert(
		JSON.parse(h.storage.getItem("hub.pending")!).action === "follow",
		"pending follow saved",
	);
	assert(
		h.storage.getItem("hub.auth.return_to") === "/@anycreative#center",
		"returns to the same door",
	);
	assert(!$('[data-testid="door-editor-toggle"]'), "guests cannot edit");
	dispose();
}

async function sectionsThatAreOffAreNotDrawn() {
	history.replaceState(null, "", "/@anycreative");
	const off = door({
		presence: undefined,
		activity: undefined,
		publicRooms: undefined,
	});
	off.toggles = {
		...off.toggles,
		allowFollow: false,
		allowDirectContact: false,
		showPublicRooms: false,
	};
	const h = await harness(CFG, { GetFrontDoor: () => off });
	const dispose = mount(h.session);
	await tick(4);
	assert(!$('[data-testid="presence-section"]'), "presence off");
	assert(!$('[data-testid="activity-section"]'), "activity off");
	assert(!$('[data-testid="rooms-section"]'), "rooms off");
	assert(!$('[data-testid="follow"]'), "follow off");
	assert(!$('[data-testid="contact"]'), "contact off");
	dispose();
}

async function untrustedTextStaysText() {
	history.replaceState(null, "", "/@evil");
	const h = await harness(
		{ ...CFG, route: { page: "frontdoor", handle: "evil" } },
		{
			GetFrontDoor: () =>
				door({
					handle: "evil",
					displayName: "<img src=x onerror=alert(1)>",
					bio: "<script>alert(1)</script>",
					pinnedLinks: [{ label: "x", url: "javascript:alert(1)" }],
				}),
		},
	);
	const dispose = mount(h.session);
	await tick(4);
	assert(!document.querySelector("#root img[src=x]"), "no injected img");
	assert(!document.querySelector("#root script"), "no injected script");
	assert(
		$('[data-testid="door-bio"]')?.textContent === "<script>alert(1)</script>",
		"bio as text",
	);
	assert(!$('[data-testid="pinned-link"]'), "non-https links are dropped");
	dispose();
}

async function afterLoginThePendingFollowRunsAndMembersCanTalk() {
	history.replaceState(null, "", "/@anycreative#center");
	const storageWithPending = (await import("../../src/auth")).memoryStorage();
	storageWithPending.setItem(
		"hub.pending",
		JSON.stringify({ action: "follow", handle: "anycreative" }),
	);
	let following = false;
	const h = await harness(
		CFG,
		{
			GetMe: () => ME,
			ListPublishers: () => ({ publishers: [] }),
			GetFrontDoor: () => door({ isFollowing: following }),
			Follow: () => (
				(following = true), { following: true, followerCount: 13 }
			),
			Unfollow: () => (
				(following = false), { following: false, followerCount: 12 }
			),
			ResolveRoom: () => ({ ...CENTER, ownerHandle: "anycreative" }),
			GetRoom: () => ({
				...CENTER,
				members: [],
				invites: [],
				machines: ["nd_mac"],
				machineHandles: { nd_mac: "mito-mac.local" },
			}),
			JoinPublicRoom: () => CENTER,
			SendMessage: (p) => msg(3, String(p.body), "usr_mito"),
			OpenDirectContact: () => ({
				...CENTER,
				roomId: "rm_direct",
				slug: null,
				isPublic: false,
				kind: "direct",
				name: "@anycreative",
			}),
			__messages: () => [],
		},
		{ token, storage: storageWithPending },
	);
	const dispose = mount(h.session);
	await tick(8);
	assert(h.hub.count("Follow") === 1, "pending follow executed once");
	assert(h.storage.getItem("hub.pending") === null, "pending consumed");
	assert(
		$('[data-testid="follow"]')?.getAttribute("aria-pressed") === "true",
		"now following",
	);
	assert(
		$('[data-testid="door-followers"]')?.textContent?.includes("13"),
		"count updated",
	);

	await click('[data-testid="join-room"]');
	assert(
		h.hub.last("JoinPublicRoom")?.payload.room_id === "rm_anycreativecenter",
		"joined",
	);
	await type('[data-testid="composer-input"]', "参加しました");
	await submit('[data-testid="composer"]');
	assert(h.hub.last("SendMessage")?.payload.body === "参加しました", "sent");
	assert(
		h.hub.last("SendMessage")?.payload.target === undefined,
		"plain message omits target",
	);
	assert(
		$<HTMLTextAreaElement>('[data-testid="composer-input"]')?.value === "",
		"composer cleared",
	);
	assert(
		!!$('[data-testid="target-machine-mito-mac.local"]'),
		"enrolled machine target chip rendered on web room stream",
	);
	await type('[data-testid="composer-input"]', "@mito-mac 稼働状況を教えて");
	await submit('[data-testid="composer"]');
	assert(
		h.hub.last("SendMessage")?.payload.target === "agent@mito-mac.local",
		"leading @mito-mac resolves target to agent@mito-mac.local on web",
	);

	await click('[data-testid="follow"]');
	assert(h.hub.count("Unfollow") === 1, "toggle to unfollow");

	await click('[data-testid="contact"]');
	assert(h.hub.count("OpenDirectContact") === 1, "direct contact opened");
	assert(
		h.hub.subscriptions.some((s) => s.roomId === "rm_direct"),
		"subscribed to the 1:1 room",
	);
	assert($('[data-testid="contact-panel"]'), "1:1 panel shown");
	assert(
		$('[data-testid="contact-panel"] [data-testid="composer"]'),
		"can write in the 1:1 room",
	);
	dispose();
}

async function ownersArrangeTheirFrontDoorInline() {
	history.replaceState(null, "", "/@anycreative");
	const h = await harness(
		CFG,
		{
			GetMe: () => ME,
			ListPublishers: () => ({
				publishers: [
					{
						usrId: "usr_mito",
						handle: "mito",
						accountType: "user",
						canonicalPath: "/@mito",
						role: null,
						publications: [],
					},
					{
						usrId: "usr_anycreative",
						handle: "anycreative",
						accountType: "organization",
						canonicalPath: "/@anycreative",
						role: "admin",
						publications: [],
					},
				],
			}),
			GetFrontDoor: () => door({ isFollowing: false }),
			UpdateFrontDoor: (p) =>
				door({
					isFollowing: false,
					bio: (p.bio as string) ?? "つくる人たちの集まり",
				}),
			ListRooms: () => ({
				rooms: [
					CENTER,
					{
						...CENTER,
						roomId: "rm_priv",
						name: "内輪",
						slug: null,
						isPublic: false,
					},
				],
				invites: [],
			}),
			CreateRoom: (p) => ({
				...CENTER,
				roomId: "rm_new",
				name: p.name,
				slug: p.slug,
				isPublic: p.is_public,
			}),
			UpdateRoom: (p) => ({ ...CENTER, isPublic: p.is_public }),
			ResolveRoom: () => CENTER,
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick(6);
	await click('[data-testid="door-editor-toggle"]');
	assert($('[data-testid="door-editor"]'), "editor open");
	await click('[data-testid="toggle-showActivity"]');
	await type('[data-testid="editor-bio"]', "新しい紹介");
	await type('[data-testid="new-link-label"]', "Discord 2");
	await type('[data-testid="new-link-url"]', "https://discord.gg/two");
	await click('[data-testid="add-link"]');
	await click('[data-testid="remove-link-0"]');
	await click('[data-testid="save-door"]');
	const upd = h.hub.last("UpdateFrontDoor")!.payload;
	assert(upd.handle === "anycreative", "update for this handle");
	assert(upd.show_activity === false, "toggle sent");
	assert(upd.bio === "新しい紹介", "bio sent");
	assert(
		JSON.stringify(upd.pinned_links) ===
			JSON.stringify([{ label: "Discord 2", url: "https://discord.gg/two" }]),
		"links sent",
	);

	// 公開 Room: 自分の名義の Room を一覧し、公開を切り替え、新しく作る。
	assert(
		$('[data-testid="owned-room-rm_priv"]'),
		"private room listed for owners",
	);
	await click('[data-testid="room-public-rm_anycreativecenter"]');
	const ur = h.hub.last("UpdateRoom")!.payload;
	assert(
		ur.room_id === "rm_anycreativecenter" && ur.is_public === false,
		"stream turned off",
	);
	await type('[data-testid="new-room-name"]', "広場");
	await type('[data-testid="new-room-slug"]', "plaza");
	await click('[data-testid="new-room-public"]');
	await submit('[data-testid="new-room"]');
	const cr = h.hub.last("CreateRoom")!.payload;
	assert(
		cr.name === "広場" &&
			cr.slug === "plaza" &&
			cr.is_public === true &&
			cr.org === "anycreative",
		"room created",
	);
	dispose();
}


async function aPendingJoinIsCompletedAfterLogin() {
	history.replaceState(null, "", "/@anycreative");
	const { memoryStorage } = await import("../../src/auth");
	const storage = memoryStorage();
	storage.setItem("hub.pending", JSON.stringify({ action: "join", handle: "anycreative", slug: "center" }));
	const h = await harness(
		CFG,
		{
			GetMe: () => ME,
			ListPublishers: () => ({ publishers: [] }),
			GetFrontDoor: () => door({ isFollowing: false }),
			ResolveRoom: () => ({ ...CENTER, ownerHandle: "anycreative" }),
			GetRoom: () => ({
				...CENTER,
				members: [],
				invites: [],
				machines: ["nd_mac"],
				machineHandles: { nd_mac: "mito-mac.local" },
			}),
			JoinPublicRoom: () => CENTER,
			__messages: () => [],
		},
		{ token, storage },
	);
	const dispose = mount(h.session);
	await tick(10);
	assert($('[data-testid="room-chip-center"]')?.getAttribute("aria-pressed") === "true", "room reselected");
	assert(h.hub.count("JoinPublicRoom") === 1, "joined once after login");
	assert($('[data-testid="composer"]'), "can post right away");
	assert(h.storage.getItem("hub.pending") === null, "pending consumed");
	dispose();
}


async function aPendingActionWaitsWhileTheProfileCannotBeRead() {
	history.replaceState(null, "", "/@anycreative");
	const { memoryStorage } = await import("../../src/auth");
	const storage = memoryStorage();
	storage.setItem("hub.pending", JSON.stringify({ action: "follow", handle: "anycreative" }));
	const h = await harness(
		CFG,
		{
			GetMe: () => ({ error: "database unavailable" }),
			ListPublishers: () => ({ publishers: [] }),
			GetFrontDoor: () => door({ isFollowing: false }),
		},
		{ token, storage },
	);
	const dispose = mount(h.session);
	await tick(8);
	assert(h.assigned.length === 0, "no redirect loop back to Creo ID");
	assert(h.hub.count("Follow") === 0, "nothing runs without a readable profile");
	assert(storage.getItem("hub.pending") !== null, "pending kept for when the profile is readable");
	dispose();
}

async function thePersonaStandsAtTheFrontDoorOnlyWhenSet() {
	history.replaceState(null, "", "/@mito");
	const persona = { ...structuredClone(DEFAULT_PERSONA), name: "ぽこ", typeId: "creo-cat" };
	const h = await harness(CFG, {
		GetFrontDoor: () => door({ accountType: "user", persona }),
	});
	let dispose = mount(h.session);
	await tick(4);
	const stage = $('[data-testid="door-persona"] .cu-char-stage');
	assert(stage, "persona stage is drawn");
	assert(stage!.getAttribute("data-renderer") === "svg", "SVG fallback without WebGL");
	assert(
		$('[data-testid="door-persona"] [role="img"]')?.getAttribute("aria-label")?.includes("ぽこ") ||
			$('[data-testid="door-persona"] title')?.textContent?.includes("ぽこ"),
		"stage is labelled with the persona name",
	);
	assert(!document.querySelector("#root [style]"), "no inline style (CSP style-src 'self')");
	dispose();

	for (const [label, p] of [
		["null", null],
		["absent", undefined],
		["broken", { ...structuredClone(DEFAULT_PERSONA), name: "\u200b" }],
	] as const) {
		const h2 = await harness(CFG, {
			GetFrontDoor: () => door({ persona: p as never }),
		});
		dispose = mount(h2.session);
		await tick(4);
		assert($('[data-testid="door-name"]'), `${label}: front door still drawn`);
		assert(!$('[data-testid="door-persona"]'), `${label}: no persona frame`);
		dispose();
	}
}

async function ownersCreateFieldsAndVisitorsDiveFromVenuePage() {
	// 0. 既定（features.fields=false）では DoorEditor の + Field と会場ページが非表示になる
	history.replaceState(null, "", "/@anycreative");
	const hOff = await harness(
		CFG,
		{
			GetMe: () => ME,
			ListPublishers: () => ({
				publishers: [
					{
						usrId: "usr_anycreative",
						handle: "anycreative",
						displayName: "ANYCREATIVE",
						accountType: "organization",
						canonicalPath: "/@anycreative",
						role: "owner",
						publications: [],
					},
				],
			}),
			GetFrontDoor: () => door({ isFollowing: false }),
			ListRooms: () => ({ rooms: [CENTER], invites: [] }),
			ListFields: () => ({ fields: [] }),
		},
		{ token },
	);
	let dispose = mount(hOff.session);
	await tick(6);
	await click('[data-testid="door-editor-toggle"]');
	await tick(4);
	assert(!$('[data-testid="new-field"]'), "DoorEditor hides + Field form when features.fields=false");
	assert(
		!document.body.textContent?.includes("Field（ライブ空間 ~slug）") &&
			!!document.body.textContent?.includes("稼働中の Machine・ユーザー"),
		"DoorEditor hides Field subtitle and omits Field from presence toggle hint",
	);
	assert(!hOff.hub.last("ListFields"), "DoorEditor skips ListFields when features.fields=false");
	dispose();

	const hVenueOff = await harness(
		{
			...CFG,
			route: { page: "field", handle: "anycreative", slug: "party2027" },
		},
		{},
	);
	dispose = mount(hVenueOff.session);
	await tick(4);
	assert(
		!!$('[data-testid="not-found"]') && !$('[data-testid="field-venue-page"]'),
		"field route falls back to not-found when features.fields=false",
	);
	dispose();

	// 1. features.fields=true のとき、玄関エディタで全角チルダ `〜` 入力から Field を作成・一覧表示でき、club-field 気配も出る
	const fieldsCfg = { ...CFG, features: { fields: true } };
	history.replaceState(null, "", "/@anycreative");
	const createdFields: Record<string, unknown>[] = [];
	const baseField = {
		fieldId: "fld_party",
		ownerUser: "usr_anycreative",
		ownerHandle: "anycreative",
		canonicalAddress: "@anycreative~party2027",
		slug: "party2027",
		title: "Midnight Burst",
		description: "オープンフロア",
		visibility: "public",
		roomId: "rm_anycreativecenter",
		performerUsers: [],
		createdBy: "usr_mito",
		createdAt: "2026-12-28T00:00:00Z",
		updatedAt: "2026-12-28T00:00:00Z",
		liveness: "offline",
		occupancy: null,
		performer: null,
	};
	const h1 = await harness(
		fieldsCfg,
		{
			GetMe: () => ME,
			ListPublishers: () => ({
				publishers: [
					{
						usrId: "usr_anycreative",
						handle: "anycreative",
						displayName: "ANYCREATIVE",
						accountType: "organization",
						canonicalPath: "/@anycreative",
						role: "owner",
						publications: [],
					},
				],
			}),
			GetFrontDoor: () => door({ isFollowing: false }),
			ListRooms: () => ({ rooms: [CENTER], invites: [] }),
			ResolveRoom: () => ({ ...CENTER, ownerHandle: "anycreative" }),
			__messages: () => [],
			ListFields: () => ({ fields: createdFields }),
			CreateField: (p) => {
				const autoSlug =
					typeof p.slug === "string" && p.slug.length > 0
						? p.slug
						: "f-auto99";
				const f = {
					...baseField,
					fieldId: `fld_${autoSlug}`,
					slug: autoSlug,
					canonicalAddress: `@anycreative~${autoSlug}`,
					title: String(p.title),
					description: (p.description as string | undefined) ?? null,
					visibility: String(p.visibility ?? "private"),
					roomId: (p.room_id as string | undefined) ?? null,
				};
				createdFields.push(f);
				return f;
			},
		},
		{ token },
	);
	let dispose2 = mount(h1.session);
	dispose = dispose2;
	await tick(6);
	assert(
		$('[data-testid="rooms-section"]')?.textContent?.includes("公開 Channel"),
		"Channel label shown on front door",
	);
	assert(
		$$('[data-testid="presence-card"]').length === 2 &&
			!!$('[data-testid="presence-section"]')?.textContent?.includes("4"),
		"club-field occupancy shown when features.fields=true",
	);
	await click('[data-testid="door-editor-toggle"]');
	await tick(4);
	assert(
		$('[data-testid="new-field-slug-box"]')?.textContent?.includes("~"),
		"DoorEditor shows fixed leading ~ prefix",
	);
	// slug 空欄のままでも作成でき、payload.slug は省略される
	await type('[data-testid="new-field-title"]', "Secret Rehearsal");
	await submit('[data-testid="new-field"]');
	assert(
		h1.hub.last("CreateField")?.payload.slug === undefined &&
			h1.hub.last("CreateField")?.payload.title === "Secret Rehearsal",
		"DoorEditor allows blank slug and omits payload.slug for server auto-naming",
	);
	await type('[data-testid="new-field-title"]', "Midnight Burst");
	await type('[data-testid="new-field-slug"]', "〜Party2027");
	await type('[data-testid="new-field-desc"]', "オープンフロア");
	const visSel = $<HTMLSelectElement>('[data-testid="new-field-visibility"]')!;
	assert(visSel, "field visibility selector exists");
	visSel.value = "public";
	visSel.dispatchEvent(new Event("change", { bubbles: true }));
	await tick();
	const roomSel = $<HTMLSelectElement>('[data-testid="new-field-room"]')!;
	assert(roomSel, "field related channel selector exists");
	roomSel.value = "rm_anycreativecenter";
	roomSel.dispatchEvent(new Event("change", { bubbles: true }));
	await tick();
	await submit('[data-testid="new-field"]');
	const cf = h1.hub.last("CreateField")!.payload;
	assert(
		cf.handle === "anycreative" &&
			cf.slug === "party2027" &&
			cf.title === "Midnight Burst" &&
			cf.visibility === "public" &&
			cf.room_id === "rm_anycreativecenter",
		"CreateField normalizes fullwidth tilde and sends canonical payload",
	);
	assert(
		!!$('[data-testid="owned-field-fld_party2027"]'),
		"created field listed in DoorEditor",
	);
	assert(
		$<HTMLAnchorElement>('[data-testid="field-card-party2027"]')?.getAttribute(
			"href",
		) === "/@anycreative~party2027",
		"front door lists visible field card linking to /@handle~slug",
	);
	dispose();

	// 2. `/@anycreative~party2027` 会場案内ページ: 開演前 → LIVE 入場（fields.Join + floorburst://dive）→ 終演後 & 関連 #center 導線
	history.replaceState(null, "", "/@anycreative~party2027");
	let currentLiveness: "offline" | "connected" = "offline";
	const h2 = await harness(
		{
			...fieldsCfg,
			route: { page: "field", handle: "anycreative", slug: "party2027" },
		},
		{
			GetField: () => {
				const { performerUsers: _omittedForGuest, ...publicView } = baseField;
				return {
					...publicView,
					graceUntil: null,
					liveness: currentLiveness,
					occupancy: currentLiveness === "connected" ? 12 : null,
					performer: currentLiveness === "connected" ? "DJ Mako" : null,
				};
			},
			ResolveRoom: () => ({ ...CENTER, ownerHandle: "anycreative" }),
			Join: () => ({
				fieldId: "fld_party",
				field: "@anycreative~party2027",
				title: "Midnight Burst",
				role: "audience",
				endpoints: [{ addr: "203.0.113.10:4433" }],
				joinToken: "jwt.ed25519.ticket",
				expiresAt: 1798419900,
			}),
		},
	);
	dispose = mount(h2.session);
	await tick(6);
	assert(
		$('[data-testid="venue-title"]')?.textContent === "Midnight Burst",
		"venue title rendered",
	);
	assert(
		$('[data-testid="venue-phase"]')?.getAttribute("data-phase") === "upcoming",
		"pre-show upcoming state before first LIVE",
	);
	assert(!$('[data-testid="venue-dive"]'), "no dive button while offline");
	assert(
		$<HTMLAnchorElement>(
			'[data-testid="venue-related-channel"]',
		)?.getAttribute("href") === "/@anycreative#center",
		"related channel link points to /@anycreative#center",
	);

	// LIVE 点灯後に更新すると FloorBurst 入場導線が出て、Join チケット付き Deep Link を起動する
	currentLiveness = "connected";
	await click('[data-testid="venue-refresh"]');
	await tick(4);
	assert(
		$('[data-testid="venue-phase"]')?.getAttribute("data-phase") === "live",
		"LIVE phase after session opens",
	);
	assert(
		$<HTMLAnchorElement>('[data-testid="venue-deeplink"]')?.getAttribute(
			"href",
		) === "floorburst://dive?field=@anycreative~party2027",
		"canonical floorburst://dive deep link shown",
	);
	await click('[data-testid="venue-dive"]');
	await tick(4);
	assert(
		h2.hub.last("Join")?.payload.field === "@anycreative~party2027",
		"fields.Join called for venue",
	);
	assert(
		h2.assigned.at(-1) ===
			"floorburst://dive?field=@anycreative~party2027&host=203.0.113.10%3A4433&token=jwt.ed25519.ticket",
		"FloorBurst launched with host + EdDSA join_token",
	);

	// セッション終了後に更新すると「終演」状態に遷移し、CSP インライン style もゼロ
	currentLiveness = "offline";
	await click('[data-testid="venue-refresh"]');
	await tick(4);
	assert(
		$('[data-testid="venue-phase"]')?.getAttribute("data-phase") === "ended",
		"post-show ended phase after LIVE closes",
	);
	assert(
		!document.querySelector("#root [style]"),
		"no inline style on venue page (CSP style-src 'self')",
	);
	dispose();
}

async function blockingHidesPresenceImmediatelyAndUnblockingRestoresIt() {
	history.replaceState(null, "", "/@bob");
	let blocked = false;
	const presenceCard = {
		kind: "human",
		id: "usr_bob",
		owner: "usr_bob",
		visibility: "public",
		summary: { statusText: "作業中" },
		liveness: "connected",
		updatedAt: 1,
	};
	const h = await harness(
		{ ...CFG, route: { page: "frontdoor", handle: "bob" } },
		{
			GetMe: () => ME,
			ListPublishers: () => ({ publishers: [] }),
			ListBlockedUsers: () => ({
				blockedUsers: blocked
					? [{ usrId: "usr_bob", handle: "bob", displayName: "Bob", createdAt: "t" }]
					: [],
			}),
			GetFrontDoor: () =>
				door({
					usrId: "usr_bob",
					handle: "bob",
					displayName: "Bob",
					accountType: "user",
					canonicalPath: "/@bob",
					isFollowing: !blocked,
					followerCount: blocked ? 0 : 1,
					presence: blocked ? [] : [presenceCard],
					toggles: {
						allowFollow: true,
						showPublicRooms: false,
						allowDirectContact: true,
						showPresence: true,
						showActivity: false,
					},
				}),
			BlockUser: () => {
				blocked = true;
				return { usrId: "usr_bob", handle: "bob", displayName: "Bob", createdAt: "t" };
			},
			UnblockUser: () => {
				blocked = false;
				return { unblocked: true };
			},
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick(8);
	assert($$('[data-testid="presence-card"]').length === 1, "presence visible before block");
	const beforeCount = h.hub.count("GetFrontDoor");
	await click('[data-testid="door-block"]');
	await tick(8);
	assert($$('[data-testid="presence-card"]').length === 0, "presence hidden immediately after block");
	assert(h.hub.count("GetFrontDoor") > beforeCount, "GetFrontDoor refetched after block");
	const midCount = h.hub.count("GetFrontDoor");
	await click('[data-testid="door-block"]');
	await tick(8);
	assert($$('[data-testid="presence-card"]').length === 1, "presence restored after unblock");
	assert(h.hub.count("GetFrontDoor") > midCount, "GetFrontDoor refetched after unblock");
	dispose();
}

async function remoteVisibilityChangedHidesPresenceOnFrontDoor() {
	history.replaceState(null, "", "/@bob#center");
	let blocked = false;
	const presenceCard = {
		kind: "human",
		id: "usr_bob",
		owner: "usr_bob",
		visibility: "public",
		summary: { statusText: "作業中" },
		liveness: "connected",
		updatedAt: 1,
	};
	const h = await harness(
		{ ...CFG, route: { page: "frontdoor", handle: "bob" } },
		{
			GetMe: () => ME,
			ListPublishers: () => ({ publishers: [] }),
			ListBlockedUsers: () => ({ blockedUsers: [] }),
			ResolveRoom: () => ({ ...CENTER, roomId: "rm_bobcenter", ownerHandle: "bob" }),
			GetFrontDoor: () =>
				door({
					usrId: "usr_bob",
					handle: "bob",
					displayName: "Bob",
					accountType: "user",
					canonicalPath: "/@bob",
					isFollowing: false,
					followerCount: 0,
					publicRooms: [
						{
							...CENTER,
							roomId: "rm_bobcenter",
							slug: "center",
							name: "Center",
							ownerHandle: "bob",
						},
					],
					presence: blocked ? [] : [presenceCard],
					toggles: {
						allowFollow: true,
						showPublicRooms: true,
						allowDirectContact: true,
						showPresence: true,
						showActivity: false,
					},
				}),
			__messages: () => (blocked ? [] : [msg(1, "hello")]),
		},
		{ token },
	);
	const dispose = mount(h.session);
	await tick(8);
	assert(
		$$('[data-testid="presence-card"]').length === 1,
		"presence visible before remote visibility_changed",
	);
	const beforeCount = h.hub.count("GetFrontDoor");
	blocked = true;
	h.hub.subscriptions[0].push({
		kind: "visibility_changed",
		roomId: "rm_bobcenter",
	});
	await tick(8);
	assert(
		h.hub.count("GetFrontDoor") > beforeCount,
		"GetFrontDoor refetched on remote visibility_changed",
	);
	assert(
		$$('[data-testid="presence-card"]').length === 0,
		"presence hidden after remote visibility_changed",
	);
	dispose();
}

export async function runSuite() {
	await guestSeesTheFrontDoorAndTheCenterStream();
	await sectionsThatAreOffAreNotDrawn();
	await untrustedTextStaysText();
	await afterLoginThePendingFollowRunsAndMembersCanTalk();
	await ownersArrangeTheirFrontDoorInline();
	await aPendingJoinIsCompletedAfterLogin();
	await aPendingActionWaitsWhileTheProfileCannotBeRead();
	await thePersonaStandsAtTheFrontDoorOnlyWhenSet();
	await ownersCreateFieldsAndVisitorsDiveFromVenuePage();
	await blockingHidesPresenceImmediatelyAndUnblockingRestoresIt();
	await remoteVisibilityChangedHidesPresenceOnFrontDoor();
}
