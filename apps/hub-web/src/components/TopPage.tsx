import { CUButton } from "@chronista-club/creo-ui/controls";
import { createEffect, createSignal, For, Show } from "solid-js";
import type { Session } from "../session";
import type { PublicProfile, Room } from "../types";

type Door = "off" | "private" | "public";
const DOORS: { id: Door; label: string; hint: string }[] = [
	{ id: "off", label: "オフ", hint: "在席情報を公開しない" },
	{ id: "private", label: "自分のみ", hint: "自分の端末間のみ同期" },
	{ id: "public", label: "公開", hint: "公開プロフィールに表示" },
];

function serviceStatusLabel(status: ReturnType<Session["status"]>): string {
	switch (status) {
		case "online":
			return "稼働中（Unison 接続済み）";
		case "connecting":
			return "Unison 接続中…";
		case "offline":
			return "未接続";
	}
}

/**
 * `/`・`/remote`:
 * - 未ログイン: Hub 自体の稼働・Unison 接続ステータス + ログインのみ（Public Hub の団体・Room・Activity は出さない）。
 * - ログイン済み: 自分の Hub の状態（ハンドル・在席ステータス・参加中 Room・フォロー中）を center に表示。
 */
export function TopPage(props: { session: Session }) {
	const s = props.session;
	const [rooms, setRooms] = createSignal<Room[]>([]);
	const [following, setFollowing] = createSignal<PublicProfile[]>([]);
	const [door, setDoor] = createSignal<Door>("off");
	const [status, setStatus] = createSignal("");
	const [committedStatus, setCommittedStatus] = createSignal("");
	const [showPresenceOnDoor, setShowPresenceOnDoor] = createSignal<boolean | null>(null);

	createEffect(
		() => ({ hub: s.hub(), me: s.me() }),
		({ hub, me }) => {
			if (!hub || !me) {
				setRooms([]);
				setFollowing([]);
				setShowPresenceOnDoor(null);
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
			if (me.handle) {
				hub
					.call<{ toggles: { showPresence: boolean } }>("frontdoor", "GetFrontDoor", {
						handle: me.handle,
						activity_limit: 1,
					})
					.then((d) => setShowPresenceOnDoor(Boolean(d.toggles?.showPresence)))
					.catch(() => setShowPresenceOnDoor(null));
			} else {
				setShowPresenceOnDoor(null);
			}
		},
	);

	async function applyDoor(next: Door) {
		const hub = s.hub();
		if (!hub) return;
		try {
			if (next === "off") {
				await hub.call("presence", "Leave", { kind: "human" });
				setCommittedStatus("");
			} else {
				const text = status().trim();
				await hub.call("presence", "Upsert", {
					kind: "human",
					visibility: next,
					summary: {
						app: "hub-web",
						...(text ? { statusText: text } : {}),
					},
				});
				setCommittedStatus(text);
			}
			setDoor(next);
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		}
	}

	const transportEndpoint = () =>
		s.cfg.unison.webTransportUrl ?? s.cfg.unison.websocketPath;

	return (
		<div class="hub-page hub-top">
			<Show
				when={s.me()}
				keyed
				fallback={
					<section
						class="creo-card hub-status-card"
						data-variant="elevated"
						data-testid="public-hub-status"
						aria-label="Hub ステータス"
					>
						<div class="hub-status-header">
							<h1 class="hub-page-title">Chronista Hub</h1>
							<Show when={s.cfg.version}>
								<span class="creo-badge" data-size="s">
									v{s.cfg.version}
								</span>
							</Show>
						</div>

						<dl class="hub-status-rows">
							<div class="hub-status-row">
								<dt>ステータス</dt>
								<dd>
									<span class="hub-conn" data-state={s.status()}>
										{serviceStatusLabel(s.status())}
									</span>
								</dd>
							</div>
							<div class="hub-status-row">
								<dt>Unison</dt>
								<dd>
									<code>{transportEndpoint()}</code>
								</dd>
							</div>
						</dl>

						<div class="hub-status-actions">
							<Show
								when={s.canLogin()}
								fallback={
									<p class="hub-muted">ログイン設定が構成されていません。</p>
								}
							>
								<CUButton
									variant="primary"
									data-testid="top-login"
									onClick={() => s.login()}
								>
									Creo ID でログイン
								</CUButton>
							</Show>
						</div>
					</section>
				}
			>
				{(me) => (
					<section class="hub-section" data-testid="mine">
						<div class="hub-mine-header">
							<div>
								<h1 class="hub-page-title">
									{me.displayName ?? (me.handle ? `@${me.handle}` : "マイ Hub")}
								</h1>
								<Show when={me.handle}>
									<span class="hub-muted">@{me.handle}</span>
								</Show>
							</div>
							<div class="hub-mine-actions">
								<Show
									when={me.handle}
									fallback={
										<CUButton variant="outline" size="s" href="/settings">
											handle を設定
										</CUButton>
									}
								>
									<a
										class="creo-btn"
										data-variant="outline"
										data-size="s"
										href={`/@${me.handle}`}
										data-testid="my-door"
									>
										公開プロフィール (/@{me.handle})
									</a>
								</Show>
							</div>
						</div>

						<div class="hub-grid hub-grid-2">
							<article class="creo-card hub-card-stack" data-variant="outlined">
								<h2 class="hub-section-title">ステータス</h2>
								<div
									class="creo-segmented"
									data-size="s"
									role="group"
									aria-label="在席公開範囲"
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
									placeholder="ステータスメッセージ"
									aria-label="ステータスメッセージ"
									maxlength={140}
									data-testid="door-status"
									value={status()}
									onInput={(e) => setStatus(e.currentTarget.value)}
									onChange={() => door() !== "off" && void applyDoor(door())}
								/>
								<div class="hub-exposure" data-testid="presence-exposure">
									<div class="hub-exposure-line">
										{door() === "off"
											? "他ユーザー・公開面: 非表示"
											: door() === "private"
												? "自分の端末のみ（他ユーザー・公開面には非表示）"
												: "全員に表示（未ログイン含む）"}
									</div>
									<Show when={door() !== "off"}>
										<div class="hub-muted">
											表示中:{" "}
											{committedStatus()
												? `「${committedStatus()}」 · hub-web`
												: "在席中のみ · hub-web"}
										</div>
										<Show when={status().trim() !== committedStatus()}>
											<div class="hub-exposure-pending">
												未保存の変更あり（確定で反映）
											</div>
										</Show>
									</Show>
									<Show when={me.handle}>
										<div class="hub-muted">
											{showPresenceOnDoor() === true
												? door() === "public"
													? `/@${me.handle}: 公開ページにも表示中`
													: `/@${me.handle}: 掲載設定 ON（現在は非公開のため未表示）`
												: showPresenceOnDoor() === false
													? door() === "public"
														? `/@${me.handle}: 非掲載（設定で ON 可）`
														: `/@${me.handle}: 非掲載`
													: `/@${me.handle}: 掲載設定は設定ページで管理`}
											{" · "}
											<a href="/settings">設定</a>
										</div>
									</Show>
								</div>
							</article>

							<article class="creo-card hub-card-stack" data-variant="outlined">
								<h2 class="hub-section-title">Channels</h2>
								<ul class="hub-plain-list" data-testid="my-rooms">
									<For
										each={rooms()}
										fallback={
											<li class="hub-muted">参加中の Channel はありません。</li>
										}
									>
										{(r) => (
											<li class="hub-room-item">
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
														1:1
													</span>
												</Show>
											</li>
										)}
									</For>
								</ul>

								<h2 class="hub-section-title">フォロー中</h2>
								<ul class="hub-plain-list" data-testid="following">
									<For
										each={following()}
										fallback={
											<li class="hub-muted">
												フォロー中のアカウントはありません。
											</li>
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
		</div>
	);
}
