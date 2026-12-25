import { createEffect, createSignal, For, Show } from "solid-js";
import type { Session } from "../session";
import type { FrontDoor, PinnedLink, Room, Toggles } from "../types";

const TOGGLES: { key: keyof Toggles; label: string; hint: string }[] = [
	{
		key: "allowFollow",
		label: "フォローを受け付ける",
		hint: "Follow ボタンを出す",
	},
	{
		key: "showPublicRooms",
		label: "公開 Room を並べる",
		hint: "#center などの会話を誰でも読める",
	},
	{
		key: "allowDirectContact",
		label: "1 対 1 メッセージを受け付ける",
		hint: "「メッセージを送る」ボタンを表示",
	},
	{
		key: "showPresence",
		label: "オンライン状況を表示",
		hint: "稼働中の Machine・Field・ユーザー",
	},
	{
		key: "showActivity",
		label: "Activity を見せる",
		hint: "Creo Memories などの公開更新",
	},
];

const SNAKE: Record<keyof Toggles, string> = {
	allowFollow: "allow_follow",
	showPublicRooms: "show_public_rooms",
	allowDirectContact: "allow_direct_contact",
	showPresence: "show_presence",
	showActivity: "show_activity",
};

const SLUG = /^[a-z0-9][a-z0-9-]{0,62}$/;

/** 持ち主（本人 or 団体の owner/admin）だけが開く「玄関を整える」パネル。保存は frontdoor.UpdateFrontDoor。 */
export function DoorEditor(props: {
	session: Session;
	door: FrontDoor;
	onSaved: (d: FrontDoor) => void;
}) {
	const s = props.session;
	const [toggles, setToggles] = createSignal<Toggles>({
		...props.door.toggles,
	});
	const [bio, setBio] = createSignal(props.door.bio ?? "");
	const [links, setLinks] = createSignal<PinnedLink[]>([
		...props.door.pinnedLinks,
	]);
	const [label, setLabel] = createSignal("");
	const [url, setUrl] = createSignal("");
	const [rooms, setRooms] = createSignal<Room[]>([]);
	const [roomName, setRoomName] = createSignal("");
	const [roomSlug, setRoomSlug] = createSignal("");
	const [roomPublic, setRoomPublic] = createSignal(false);
	const [busy, setBusy] = createSignal(false);
	const [message, setMessage] = createSignal<{
		tone: "ok" | "error";
		text: string;
	} | null>(null);
	const isOrg = () => props.door.accountType === "organization";

	/** この名義の standard Room（団体なら orgUser、個人なら自分が作った団体外の Room）。 */
	const owns = (r: Room) =>
		r.kind === "standard" &&
		(isOrg()
			? r.orgUser === props.door.usrId
			: !r.orgUser && r.createdBy === props.door.usrId);

	createEffect(
		() => s.hub(),
		(hub) => {
			if (!hub) return;
			hub
				.call<{ rooms: Room[] }>("rooms", "ListRooms")
				.then((r) => setRooms(r.rooms.filter(owns)))
				.catch(() => setRooms([]));
		},
	);

	const fail = (e: unknown) =>
		setMessage({ tone: "error", text: (e as Error).message });

	function addLink() {
		const l = label().trim();
		const u = url().trim();
		if (!l || !u.startsWith("https://")) {
			setMessage({
				tone: "error",
				text: "リンクは名前と https:// で始まる URL を入れてください。",
			});
			return;
		}
		setLinks((xs) => [...xs, { label: l, url: u }].slice(0, 10));
		setLabel("");
		setUrl("");
		setMessage(null);
	}

	async function save() {
		const hub = s.hub();
		if (!hub || busy()) return;
		setBusy(true);
		try {
			const patch: Record<string, unknown> = {
				handle: props.door.handle,
				bio: bio().trim() === "" ? null : bio(),
				pinned_links: links(),
			};
			for (const t of TOGGLES) patch[SNAKE[t.key]] = toggles()[t.key];
			const d = await hub.call<FrontDoor>(
				"frontdoor",
				"UpdateFrontDoor",
				patch,
			);
			props.onSaved(d);
			setMessage({ tone: "ok", text: "保存しました。" });
		} catch (e) {
			fail(e);
		} finally {
			setBusy(false);
		}
	}

	async function setStream(room: Room, on: boolean) {
		const hub = s.hub();
		if (!hub) return;
		try {
			const r = await hub.call<Room>("rooms", "UpdateRoom", {
				room_id: room.roomId,
				is_public: on,
			});
			setRooms((xs) =>
				xs.map((x) =>
					x.roomId === room.roomId ? { ...x, ...r, isPublic: on } : x,
				),
			);
		} catch (e) {
			fail(e);
		}
	}

	async function createRoom(ev: Event) {
		ev.preventDefault();
		const hub = s.hub();
		const name = roomName().trim();
		const slug = roomSlug().trim().toLowerCase();
		if (!hub || !name) return;
		if (slug && !SLUG.test(slug)) {
			setMessage({
				tone: "error",
				text: "slug は小文字英数とハイフン（先頭は英数）にしてください。",
			});
			return;
		}
		try {
			const payload: Record<string, unknown> = {
				name,
				is_public: roomPublic(),
			};
			if (slug) payload.slug = slug;
			if (isOrg()) payload.org = props.door.handle;
			const r = await hub.call<Room>("rooms", "CreateRoom", payload);
			setRooms((xs) => [...xs, r]);
			setRoomName("");
			setRoomSlug("");
			setRoomPublic(false);
			setMessage({ tone: "ok", text: `Room「${r.name}」を作りました。` });
		} catch (e) {
			fail(e);
		}
	}

	return (
		<section
			class="hub-editor creo-card"
			data-variant="elevated"
			data-testid="door-editor"
			aria-label="プロフィール編集"
		>
			<h2 class="hub-section-title">プロフィール編集</h2>

			<div class="hub-editor-grid">
				<For each={TOGGLES}>
					{(t) => (
						<label class="hub-toggle">
							<button
								type="button"
								role="switch"
								class="hub-switch"
								data-testid={`toggle-${t.key}`}
								aria-checked={toggles()[t.key] ? "true" : "false"}
								onClick={() =>
									setToggles((x) => ({ ...x, [t.key]: !x[t.key] }))
								}
							>
								<span class="hub-switch-thumb" />
							</button>
							<span>
								<strong>{t.label}</strong>
								<span class="hub-muted">{t.hint}</span>
							</span>
						</label>
					)}
				</For>
			</div>

			<label class="creo-form-field">
				<span class="creo-form-field-label">紹介（500 文字まで）</span>
				<textarea
					class="creo-input"
					data-testid="editor-bio"
					rows={3}
					maxlength={500}
					value={bio()}
					onInput={(e) => setBio(e.currentTarget.value)}
				/>
			</label>

			<div class="hub-editor-links">
				<span class="creo-form-field-label">
					案内リンク（Discord など、10 件まで）
				</span>
				<ul class="hub-plain-list">
					<For each={links()}>
						{(l, i) => (
							<li class="hub-link-row">
								<span>{l.label}</span>
								<span class="hub-muted hub-ellipsis">{l.url}</span>
								<button
									type="button"
									class="creo-btn"
									data-variant="ghost"
									data-size="s"
									data-testid={`remove-link-${i()}`}
									onClick={() =>
										setLinks((xs) => xs.filter((_, j) => j !== i()))
									}
								>
									外す
								</button>
							</li>
						)}
					</For>
				</ul>
				<div class="hub-inline-form">
					<input
						class="creo-input"
						data-testid="new-link-label"
						placeholder="名前（例: Discord）"
						maxlength={60}
						value={label()}
						onInput={(e) => setLabel(e.currentTarget.value)}
					/>
					<input
						class="creo-input"
						data-testid="new-link-url"
						placeholder="https://discord.gg/…"
						type="url"
						value={url()}
						onInput={(e) => setUrl(e.currentTarget.value)}
					/>
					<button
						type="button"
						class="creo-btn"
						data-variant="outline"
						data-testid="add-link"
						onClick={addLink}
					>
						足す
					</button>
				</div>
			</div>

			<div class="hub-editor-actions">
				<button
					type="button"
					class="creo-btn"
					data-variant="primary"
					data-testid="save-door"
					disabled={busy()}
					onClick={() => void save()}
				>
					保存
				</button>
			</div>

			<h3 class="hub-subtitle">Room と stream の公開</h3>
			<ul class="hub-plain-list">
				<For
					each={rooms()}
					fallback={
						<li class="hub-muted">この名義の Room はまだありません。</li>
					}
				>
					{(r) => (
						<li class="hub-room-row" data-testid={`owned-room-${r.roomId}`}>
							<span>
								<strong>{r.name}</strong>
								<Show when={r.slug}>
									<span class="hub-muted"> #{r.slug}</span>
								</Show>
							</span>
							<button
								type="button"
								role="switch"
								class="hub-switch"
								data-testid={`room-public-${r.roomId}`}
								aria-checked={r.isPublic ? "true" : "false"}
								aria-label={`${r.name} の stream を公開`}
								onClick={() => void setStream(r, !r.isPublic)}
							>
								<span class="hub-switch-thumb" />
							</button>
						</li>
					)}
				</For>
			</ul>
			<form
				class="hub-inline-form"
				data-testid="new-room"
				onSubmit={createRoom}
			>
				<input
					class="creo-input"
					data-testid="new-room-name"
					placeholder="Room の名前"
					maxlength={100}
					value={roomName()}
					onInput={(e) => setRoomName(e.currentTarget.value)}
				/>
				<input
					class="creo-input"
					data-testid="new-room-slug"
					placeholder="slug（例: center）"
					maxlength={63}
					value={roomSlug()}
					onInput={(e) => setRoomSlug(e.currentTarget.value)}
				/>
				<label class="hub-toggle hub-toggle-compact">
					<button
						type="button"
						role="switch"
						class="hub-switch"
						data-testid="new-room-public"
						aria-checked={roomPublic() ? "true" : "false"}
						onClick={() => setRoomPublic((x) => !x)}
					>
						<span class="hub-switch-thumb" />
					</button>
					<span>公開</span>
				</label>
				<button type="submit" class="creo-btn" data-variant="outline">
					作る
				</button>
			</form>

			<Show when={message()} keyed>
				{(m) => (
					<p
						class={m.tone === "ok" ? "hub-ok" : "hub-error"}
						role={m.tone === "ok" ? "status" : "alert"}
					>
						{m.text}
					</p>
				)}
			</Show>
		</section>
	);
}
