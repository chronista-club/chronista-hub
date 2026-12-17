import { createEffect, createSignal, For, Show } from "solid-js";
import type { Session } from "../session";
import type { PublicProfile, Room } from "../types";
import { AppList } from "./StartPage";

type Door = "off" | "private" | "public";
const DOORS: { id: Door; label: string; hint: string }[] = [
	{ id: "off", label: "閉じる", hint: "気配を出さない" },
	{ id: "private", label: "自分だけ", hint: "自分の端末どうしで見える" },
	{ id: "public", label: "ひらく", hint: "玄関で誰にでも見える" },
];

/** `/`: 2 枚看板への導線、Creo Apps、ログイン中は自分の玄関・ロビー Room・気配の扉・フォロー。 */
export function TopPage(props: { session: Session }) {
	const s = props.session;
	const [rooms, setRooms] = createSignal<Room[]>([]);
	const [following, setFollowing] = createSignal<PublicProfile[]>([]);
	const [door, setDoor] = createSignal<Door>("off");
	const [status, setStatus] = createSignal("");

	createEffect(
		() => ({ hub: s.hub(), me: s.me() }),
		({ hub, me }) => {
			if (!hub || !me) {
				setRooms([]);
				setFollowing([]);
				return;
			}
			hub
				.call<{ rooms: Room[] }>("rooms", "ListRooms")
				.then((r) => setRooms(r.rooms))
				.catch(() => setRooms([]));
			hub
				.call<{ following: PublicProfile[] }>("frontdoor", "ListFollowing")
				.then((r) => setFollowing(r.following))
				.catch(() => setFollowing([]));
		},
	);

	/** この画面を開いている間だけの「人」の気配（閉じれば猶予ののち消える）。 */
	async function applyDoor(next: Door) {
		const hub = s.hub();
		if (!hub) return;
		try {
			if (next === "off")
				await hub.call("presence", "Leave", { kind: "human" });
			else
				await hub.call("presence", "Upsert", {
					kind: "human",
					visibility: next,
					summary: {
						app: "hub-web",
						...(status().trim() ? { statusText: status().trim() } : {}),
					},
				});
			setDoor(next);
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		}
	}

	return (
		<div class="hub-page hub-top">
			<section class="hub-hero creo-kinetic-hero">
				<h1 class="hub-hero-title">Chronista Hub</h1>
				<p class="hub-hero-lead">
					Creo Apps の名義と玄関。誰かの「いま」に、ここから会いに行けます。
				</p>
			</section>

			<section class="hub-section" aria-label="公式の看板">
				<div class="hub-grid hub-grid-2">
					<For each={s.cfg.officials}>
						{(o) => (
							<a
								class="creo-card hub-sign"
								data-interactive="true"
								data-variant="elevated"
								href={`/@${o.handle}`}
								data-testid={`official-${o.handle}`}
							>
								<span class="hub-sign-name">{o.displayName}</span>
								<span class="hub-muted">@{o.handle}</span>
								<span class="hub-sign-go">玄関へ →</span>
							</a>
						)}
					</For>
				</div>
			</section>

			<Show when={s.me()} keyed>
				{(me) => (
					<section class="hub-section" data-testid="mine">
						<h2 class="hub-section-title">あなた</h2>
						<div class="hub-grid hub-grid-2">
							<article class="creo-card" data-variant="outlined">
								<h3 class="hub-subtitle">玄関</h3>
								<Show
									when={me.handle}
									fallback={
										<p>
											<a href="/settings">handle を決める</a>と、自分の玄関{" "}
											<code>/@handle</code> ができます。
										</p>
									}
								>
									<a href={`/@${me.handle}`} data-testid="my-door">
										hub.chronista.club/@{me.handle}
									</a>
								</Show>
								<h3 class="hub-subtitle">気配の扉</h3>
								<div
									class="creo-segmented"
									data-size="s"
									role="group"
									aria-label="気配の扉"
								>
									<For each={DOORS}>
										{(d) => (
											<button
												type="button"
												class="creo-segmented-option"
												aria-pressed={door() === d.id ? "true" : "false"}
												title={d.hint}
												data-testid={`door-${d.id}`}
												onClick={() => void applyDoor(d.id)}
											>
												{d.label}
											</button>
										)}
									</For>
								</div>
								<input
									class="creo-input"
									data-size="s"
									placeholder="ひとこと（任意）"
									maxlength={140}
									data-testid="door-status"
									value={status()}
									onInput={(e) => setStatus(e.currentTarget.value)}
									onChange={() => door() !== "off" && void applyDoor(door())}
								/>
							</article>
							<article class="creo-card" data-variant="outlined">
								<h3 class="hub-subtitle">ロビーの Room</h3>
								<ul class="hub-plain-list" data-testid="my-rooms">
									<For
										each={rooms()}
										fallback={
											<li class="hub-muted">まだ Room はありません。</li>
										}
									>
										{(r) => (
											<li>
												<strong>{r.name}</strong>
												<Show when={r.isPublic}>
													<span
														class="creo-badge"
														data-size="s"
														data-variant="success"
													>
														公開
													</span>
												</Show>
												<Show when={r.kind === "direct"}>
													<span class="creo-badge" data-size="s">
														1 対 1
													</span>
												</Show>
											</li>
										)}
									</For>
								</ul>
								<h3 class="hub-subtitle">フォロー</h3>
								<ul class="hub-plain-list" data-testid="following">
									<For
										each={following()}
										fallback={
											<li class="hub-muted">まだ誰もフォローしていません。</li>
										}
									>
										{(p) => (
											<li>
												<a href={p.canonicalPath}>
													{p.displayName ?? `@${p.handle}`}
												</a>{" "}
												<span class="hub-muted">@{p.handle}</span>
											</li>
										)}
									</For>
								</ul>
							</article>
						</div>
					</section>
				)}
			</Show>

			<Show when={(s.cfg.apps ?? []).length > 0}>
				<section class="hub-section">
					<h2 class="hub-section-title">Creo Apps</h2>
					<AppList apps={s.cfg.apps ?? []} />
				</section>
			</Show>

			<section class="hub-section">
				<h2 class="hub-section-title">アプリで使う</h2>
				<div class="hub-grid hub-grid-3">
					<article class="creo-card" data-variant="outlined">
						<strong>デスクトップ</strong>
						<p class="hub-muted">
							macOS / Windows のロビー。いつもの Room と気配が手元に。
						</p>
					</article>
					<article class="creo-card" data-variant="outlined">
						<strong>iPhone / iPad</strong>
						<p class="hub-muted">Chronista Hub の iOS アプリ。</p>
					</article>
					<article class="creo-card" data-variant="outlined">
						<strong>Apple Vision Pro</strong>
						<p class="hub-muted">visionOS で、空間に Room を置く。</p>
					</article>
				</div>
			</section>
		</div>
	);
}
