import {
	createEffect,
	createMemo,
	createSignal,
	For,
	onCleanup,
	Show,
} from "solid-js";
import type { CreoPersona as CharacterPersona } from "@chronista-club/creo-character";
import { CreoCharacterStage } from "@chronista-club/creo-character/solid";
import { formatDay, formatWhen } from "../format";
import type { HubApi } from "../hub";
import { sanitizePersona } from "../persona/model";
import { roomSlugFromHash } from "../route";
import type { Session } from "../session";
import type {
	ActivityItem,
	BlockedUser,
	FieldRecord,
	FrontDoor,
	PresenceCard,
	Publisher,
	ReportReason,
	Room,
} from "../types";
import { DoorEditor } from "./DoorEditor";
import { RoomStream } from "./RoomStream";

const isHttps = (u: string) => /^https:\/\//i.test(u);

function initials(name: string): string {
	return [...name.replace(/^@/, "")].slice(0, 2).join("").toUpperCase();
}

function presenceLine(c: PresenceCard): { title: string; detail: string } {
	const s = c.summary as Record<string, unknown>;
	switch (c.kind) {
		case "machine":
			return {
				title: String(s.name ?? "Machine"),
				detail:
					s.activeLanes != null
						? `${s.activeLanes} lane が動いています`
						: "Machine",
			};
		case "club-field":
			return {
				title: String(s.title ?? "Club Field"),
				detail:
					s.occupancy != null ? `${s.occupancy} 人が参加中` : "Club Field",
			};
		default:
			return {
				title: String(s.statusText ?? "オンライン"),
				detail: s.app ? `${s.app}` : "ユーザー",
			};
	}
}

const KIND_LABEL: Record<string, string> = {
	"machine": "Machine",
	"club-field": "Club Field",
	human: "ユーザー",
};

/** 一つの Room（`@handle#slug`）を引いて stream を出す。Guest でも読める。書くには参加が要る。 */
function PublicRoom(props: {
	session: Session;
	handle: string;
	slug: string;
	/** ログイン前に「参加」を押して戻ってきたとき、Room が引けたらそのまま参加する。 */
	autoJoin?: boolean;
	refreshKey?: number;
	onBlocked?: (usrId: string) => void;
	onVisibilityChanged?: () => void;
}) {
	const s = props.session;
	const [room, setRoom] = createSignal<Room | null>(null);
	const [missing, setMissing] = createSignal(false);
	const [joined, setJoined] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);

	createEffect(
		() => ({ hub: s.hub(), slug: props.slug }),
		({ hub, slug }) => {
			if (!hub) return;
			let cancelled = false;
			setRoom(null);
			setMissing(false);
			setJoined(false);
			hub
				.call<Room>("rooms", "ResolveRoom", { handle: props.handle, slug })
				.then((r) => {
					if (cancelled) return;
					setRoom(r);
					if (props.autoJoin && s.loggedIn()) void join(r);
				})
				.catch(() => !cancelled && setMissing(true));
			return () => {
				cancelled = true;
			};
		},
	);

	// Solid 2 は書き込みをまとめて反映するので、引いた直後は Room を引数で受ける。
	async function join(resolved?: Room) {
		const hub = s.hub();
		const r = resolved ?? room();
		if (!r) return;
		if (!s.loggedIn())
			return s.login(undefined, {
				action: "join",
				handle: props.handle,
				slug: props.slug,
			});
		try {
			await hub?.call("rooms", "JoinPublicRoom", { room_id: r.roomId });
			setJoined(true);
		} catch (e) {
			setError((e as Error).message);
		}
	}

	return (
		<div class="hub-room">
			<Show when={missing()}>
				<p class="hub-muted">
					#{props.slug} は見つかりません（非公開か、まだありません）。
				</p>
			</Show>
			<Show when={room()} keyed>
				{(r) => (
					<>
						<RoomStream
							session={s}
							roomId={r.roomId}
							postable={joined()}
							label={`@${props.handle}#${r.slug ?? r.name}`}
							refreshKey={props.refreshKey}
							onBlocked={props.onBlocked}
							onVisibilityChanged={props.onVisibilityChanged}
						/>
						<Show when={!joined()}>
							<div class="hub-room-cta">
								<Show
									when={s.loggedIn()}
									fallback={
										<Show when={s.canLogin()}>
											<button
												type="button"
												class="creo-btn"
												data-variant="outline"
												data-testid="join-login"
												onClick={() => void join()}
											>
												ログインして会話に参加する
											</button>
										</Show>
									}
								>
									<button
										type="button"
										class="creo-btn"
										data-variant="primary"
										data-testid="join-room"
										onClick={() => void join()}
									>
										参加して発言する
									</button>
								</Show>
							</div>
						</Show>
					</>
				)}
			</Show>
			<Show when={error()}>
				<p class="hub-error" role="alert">
					{error()}
				</p>
			</Show>
		</div>
	);
}

/** `/@{handle}` と `/@{handle}#{room}`: 名義の正面玄関。表示は全部 `frontdoor.GetFrontDoor` の reply に従う。 */
export function FrontDoorPage(props: { session: Session; handle: string }) {
	const s = props.session;
	const [door, setDoor] = createSignal<FrontDoor | null>(null);
	const [missing, setMissing] = createSignal(false);
	const [activity, setActivity] = createSignal<ActivityItem[]>([]);
	const [cursor, setCursor] = createSignal<string | null>(null);
	const [selected, setSelected] = createSignal<string | null>(
		roomSlugFromHash(location.hash),
	);
	const [publishers, setPublishers] = createSignal<Publisher[]>([]);
	const [fields, setFields] = createSignal<FieldRecord[]>([]);
	const [editing, setEditing] = createSignal(false);
	const [contact, setContact] = createSignal<Room | null>(null);
	const [busy, setBusy] = createSignal(false);
	const [autoJoin, setAutoJoin] = createSignal<string | null>(null);
	const [isBlocked, setIsBlocked] = createSignal(false);
	const [blockRevision, setBlockRevision] = createSignal(0);
	const [reportingUser, setReportingUser] = createSignal(false);
	const [reportReason, setReportReason] = createSignal<ReportReason>("harassment");
	const [reportDetail, setReportDetail] = createSignal("");
	const fieldsEnabled = () => s.cfg.features?.fields === true;

	const onHash = () => setSelected(roomSlugFromHash(location.hash));
	window.addEventListener("hashchange", onHash);
	onCleanup(() => window.removeEventListener("hashchange", onHash));

	const canEdit = createMemo(() => {
		const me = s.me();
		if (!me) return false;
		if (me.handle === props.handle) return true;
		return publishers().some(
			(p) =>
				p.handle === props.handle && (p.role === "owner" || p.role === "admin"),
		);
	});

	async function load(hub: HubApi) {
		try {
			const d = await hub.call<FrontDoor>("frontdoor", "GetFrontDoor", {
				handle: props.handle,
			});
			setDoor(d);
			setActivity(d.activity?.items ?? []);
			setCursor(d.activity?.nextCursor ?? null);
			document.title = `${d.displayName ?? `@${d.handle}`} — Chronista Hub`;
			if (fieldsEnabled()) {
				const listedFields = await hub
					.call<{ fields: FieldRecord[] }>("fields", "ListFields", {
						handle: props.handle,
					})
					.catch(() => null);
				setFields(listedFields?.fields ?? []);
			} else {
				setFields([]);
			}
			if (hub.authenticated) {
				const pubs = await hub
					.call<{ publishers: Publisher[] }>("account", "ListPublishers")
					.catch(() => null);
				setPublishers(pubs?.publishers ?? []);
				const blocked = await hub
					.call<{ blockedUsers: BlockedUser[] }>("account", "ListBlockedUsers")
					.catch(() => null);
				setIsBlocked(
					Boolean(blocked?.blockedUsers?.some((u) => u.usrId === d.usrId)),
				);
				await resume();
			}
		} catch {
			setMissing(true);
		}
	}

	/** ログイン前に押したボタンを、戻ってきたあと 1 回だけ実行する。 */
	async function resume() {
		// 接続に token が通っていても、自分（GetMe）が読めないうちは実行しない（ログインし直しの往復を防ぐ）。
		if (!s.loggedIn()) return;
		const p = s.takePending(props.handle);
		if (!p) return;
		if (p.action === "follow" && !door()?.isFollowing) await toggleFollow();
		else if (p.action === "contact") await openContact();
		else if (p.action === "join" && p.slug) {
			setAutoJoin(p.slug);
			pick(p.slug);
		}
	}

	createEffect(
		() => s.hub(),
		(hub) => {
			if (hub) void load(hub);
		},
	);

	async function toggleFollow() {
		const d = door();
		const hub = s.hub();
		if (!d || !hub) return;
		if (!s.loggedIn())
			return s.login(undefined, { action: "follow", handle: props.handle });
		setBusy(true);
		try {
			const r = await hub.call<{ following: boolean; followerCount: number }>(
				"frontdoor",
				d.isFollowing ? "Unfollow" : "Follow",
				{ handle: props.handle },
			);
			setDoor({
				...d,
				isFollowing: r.following,
				followerCount: r.followerCount,
			});
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function openContact() {
		const hub = s.hub();
		if (!hub) return;
		if (!s.loggedIn())
			return s.login(undefined, { action: "contact", handle: props.handle });
		try {
			setContact(
				await hub.call<Room>("frontdoor", "OpenDirectContact", {
					handle: props.handle,
				}),
			);
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		}
	}

	function handleRoomBlocked(usrId: string) {
		const d = door();
		if (!d || d.usrId !== usrId) return;
		setIsBlocked(true);
		setContact(null);
		setDoor({
			...d,
			isFollowing: false,
			presence: d.presence ? [] : undefined,
		});
		const hub = s.hub();
		if (hub) void load(hub);
	}

	function handleVisibilityChanged() {
		const hub = s.hub();
		if (hub) void load(hub);
	}

	async function toggleBlock() {
		const d = door();
		const hub = s.hub();
		if (!d || !hub || !s.loggedIn() || busy()) return;
		setBusy(true);
		try {
			if (isBlocked()) {
				await hub.call("account", "UnblockUser", { user: d.usrId });
				setIsBlocked(false);
				setBlockRevision((n) => n + 1);
				await load(hub);
				s.setNotice({ tone: "info", text: `@${d.handle} のブロックを解除しました。` });
			} else {
				await hub.call("account", "BlockUser", { user: d.usrId });
				setIsBlocked(true);
				setBlockRevision((n) => n + 1);
				setContact(null);
				setDoor({
					...d,
					isFollowing: false,
					presence: d.presence ? [] : undefined,
				});
				await load(hub);
				s.setNotice({ tone: "info", text: `@${d.handle} をブロックしました。` });
			}
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function submitUserReport(ev: Event) {
		ev.preventDefault();
		const d = door();
		const hub = s.hub();
		if (!d || !hub || !s.loggedIn() || busy()) return;
		setBusy(true);
		try {
			await hub.call("account", "ReportContent", {
				target_kind: "user",
				target_user: d.usrId,
				reason: reportReason(),
				...(reportDetail().trim() ? { detail: reportDetail().trim() } : {}),
			});
			setReportingUser(false);
			setReportDetail("");
			s.setNotice({
				tone: "info",
				text: "通報を受け付けました（24時間以内に確認します）。",
			});
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function more() {
		const hub = s.hub();
		const c = cursor();
		if (!hub || !c) return;
		try {
			const d = await hub.call<FrontDoor>("frontdoor", "GetFrontDoor", {
				handle: props.handle,
				activity_cursor: c,
			});
			setActivity((xs) => [...xs, ...(d.activity?.items ?? [])]);
			setCursor(d.activity?.nextCursor ?? null);
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		}
	}

	function pick(slug: string) {
		history.replaceState(null, "", `${location.pathname}#${slug}`);
		setSelected(slug);
	}

	return (
		<div class="hub-page hub-door">
			<Show when={missing()}>
				<div class="creo-empty-state">
					<p class="creo-empty-state-title">
						@{props.handle} は見つかりません
					</p>
					<p class="creo-empty-state-description">
						handle が変更されたか、公開されていません。
					</p>
				</div>
			</Show>
			<Show when={door()} keyed>
				{(d) => (
					<>
						<header class="hub-door-head creo-card" data-variant="elevated">
							<div
								class="creo-avatar"
								data-size="xl"
								data-shape={
									d.accountType === "organization" ? "square" : undefined
								}
							>
								<span class="creo-avatar-initials">
									{initials(d.displayName ?? d.handle)}
								</span>
							</div>
							<div class="hub-door-id">
								<h1 class="hub-door-name" data-testid="door-name">
									{d.displayName ?? `@${d.handle}`}
								</h1>
								<p class="hub-door-meta">
									<span data-testid="door-handle">@{d.handle}</span>
									<span
										class="creo-badge"
										data-variant={
											d.accountType === "organization" ? "brand" : "info"
										}
										data-testid="door-kind"
									>
										{d.accountType === "organization" ? "団体" : "個人"}
									</span>
									<span class="hub-muted" data-testid="door-followers">
										フォロワー {d.followerCount}
									</span>
								</p>
								<Show when={d.bio}>
									<p class="hub-door-bio" data-testid="door-bio">
										{d.bio}
									</p>
								</Show>
								<Show when={d.pinnedLinks.some((l) => isHttps(l.url))}>
									<ul class="hub-pinned">
										<For each={d.pinnedLinks.filter((l) => isHttps(l.url))}>
											{(l) => (
												<li>
													<a
														class="creo-btn"
														data-variant="outline"
														data-size="s"
														href={l.url}
														rel="noopener noreferrer"
														target="_blank"
														data-testid="pinned-link"
													>
														{l.label} ↗
													</a>
												</li>
											)}
										</For>
									</ul>
								</Show>
							</div>
							<div class="hub-door-actions">
								<Show when={d.toggles.allowFollow || d.isFollowing}>
									<button
										type="button"
										class="creo-btn"
										data-variant={d.isFollowing ? "secondary" : "primary"}
										aria-pressed={d.isFollowing ? "true" : "false"}
										data-testid="follow"
										disabled={busy()}
										onClick={() => void toggleFollow()}
									>
										{d.isFollowing ? "フォロー中" : "フォローする"}
									</button>
								</Show>
								<Show when={d.toggles.allowDirectContact}>
									<button
										type="button"
										class="creo-btn"
										data-variant="outline"
										data-testid="contact"
										onClick={() => void openContact()}
									>
										メッセージを送る
									</button>
								</Show>
								<Show when={canEdit()}>
									<button
										type="button"
										class="creo-btn"
										data-variant="ghost"
										aria-expanded={editing() ? "true" : "false"}
										data-testid="door-editor-toggle"
										onClick={() => setEditing((x) => !x)}
									>
										プロフィール編集
									</button>
								</Show>
								<Show
									when={
										s.loggedIn() &&
										d.accountType === "user" &&
										d.usrId !== s.me()?.usrId
									}
								>
									<button
										type="button"
										class="creo-btn"
										data-variant="ghost"
										data-testid="door-report"
										disabled={busy()}
										onClick={() => {
											setReportingUser((x) => !x);
											setReportReason("harassment");
											setReportDetail("");
										}}
									>
										通報
									</button>
									<button
										type="button"
										class="creo-btn"
										data-variant="outline"
										data-testid="door-block"
										disabled={busy()}
										onClick={() => void toggleBlock()}
									>
										{isBlocked() ? "ブロック解除" : "ブロック"}
									</button>
								</Show>
							</div>
						</header>

						<Show when={reportingUser()}>
							<form
								class="creo-card hub-inline-form"
								data-variant="outlined"
								data-testid="door-report-form"
								onSubmit={submitUserReport}
							>
								<span>@{d.handle} を通報</span>
								<select
									class="creo-input"
									data-testid="door-report-reason"
									value={reportReason()}
									onChange={(e) =>
										setReportReason(e.currentTarget.value as ReportReason)
									}
								>
									<option value="spam">スパム・宣伝</option>
									<option value="harassment">嫌がらせ・脅迫</option>
									<option value="hate_speech">差別・ヘイト表現</option>
									<option value="inappropriate">不適切なコンテンツ</option>
									<option value="illegal">違法行為・権利侵害</option>
									<option value="other">その他</option>
								</select>
								<input
									class="creo-input"
									data-testid="door-report-detail"
									placeholder="補足（任意）"
									maxlength={1000}
									value={reportDetail()}
									onInput={(e) => setReportDetail(e.currentTarget.value)}
								/>
								<button
									type="submit"
									class="creo-btn"
									data-variant="primary"
									data-size="s"
									data-testid="door-report-submit"
									disabled={busy()}
								>
									送信
								</button>
								<button
									type="button"
									class="creo-btn"
									data-variant="outline"
									data-size="s"
									onClick={() => setReportingUser(false)}
								>
									キャンセル
								</button>
							</form>
						</Show>

						{/* 持ち主の CreoPersona（spec 06）。null・壊れた値なら枠ごと出さない。WebGL 不可・reduced-motion は Stage が面倒を見る。 */}
						<Show when={d.persona ? sanitizePersona(d.persona) : null} keyed>
							{(p) => (
								<section
									class="hub-section hub-frontdoor-persona"
									data-testid="door-persona"
								>
									<CreoCharacterStage
										persona={p as CharacterPersona}
										interactive
										ariaLabel={`@${d.handle} のキャラクター ${p.name}`}
									/>
								</section>
							)}
						</Show>

						<Show when={editing() && canEdit()}>
							<DoorEditor
								session={s}
								door={d}
								onFieldsChanged={(next) => setFields(next)}
								onSaved={(n) => {
									setDoor({
										...n,
										isFollowing: n.isFollowing ?? d.isFollowing,
									});
									setActivity(n.activity?.items ?? []);
									setCursor(n.activity?.nextCursor ?? null);
								}}
							/>
						</Show>

						<Show when={contact()} keyed>
							{(r) => (
								<section class="hub-section" data-testid="contact-panel">
									<h2 class="hub-section-title">@{d.handle} との 1 対 1</h2>
									<RoomStream
										session={s}
										roomId={r.roomId}
										postable={true}
										label="1 対 1 メッセージ"
										refreshKey={blockRevision()}
										onBlocked={handleRoomBlocked}
										onVisibilityChanged={handleVisibilityChanged}
									/>
								</section>
							)}
						</Show>

						<Show when={fieldsEnabled() && fields().length > 0}>
							<section class="hub-section" data-testid="fields-section">
								<h2 class="hub-section-title">Field</h2>
								<div class="hub-grid">
									<For each={fields()}>
										{(f) => (
											<a
												class="creo-card hub-field-card"
												data-variant="outlined"
												href={`/@${f.ownerHandle}~${f.slug}`}
												data-testid={`field-card-${f.slug}`}
											>
												<span
													class="hub-dot"
													data-liveness={f.liveness}
													aria-hidden="true"
												/>
												<div class="hub-field-card-body">
													<div class="hub-field-card-top">
														<strong>{f.title}</strong>
														<span class="creo-badge" data-size="s">
															{f.liveness === "connected"
																? "LIVE"
																: f.liveness === "grace"
																	? "猶予中"
																	: "待機中"}
														</span>
													</div>
													<span class="hub-muted">~{f.slug}</span>
													<Show when={f.occupancy != null}>
														<span class="hub-muted">
															{f.occupancy} 人が参加中
														</span>
													</Show>
												</div>
											</a>
										)}
									</For>
								</div>
							</section>
						</Show>

						<Show when={d.publicRooms}>
							<section class="hub-section" data-testid="rooms-section">
								<h2 class="hub-section-title">公開 Channel</h2>
								<div class="hub-chips" role="list">
									<For
										each={(d.publicRooms ?? []).filter((r) => r.slug)}
										fallback={
											<span class="hub-muted">
												公開 Channel はまだありません。
											</span>
										}
									>
										{(r) => (
											<button
												type="button"
												role="listitem"
												class="creo-btn"
												data-variant={
													selected() === r.slug ? "primary" : "outline"
												}
												data-size="s"
												aria-pressed={selected() === r.slug ? "true" : "false"}
												data-testid={`room-chip-${r.slug}`}
												onClick={() => pick(r.slug!)}
											>
												#{r.slug}
											</button>
										)}
									</For>
								</div>
								<Show when={selected()} keyed>
									{(slug) => (
										<PublicRoom
											session={s}
											handle={d.handle}
											slug={slug}
											autoJoin={autoJoin() === slug}
											refreshKey={blockRevision()}
											onBlocked={handleRoomBlocked}
											onVisibilityChanged={handleVisibilityChanged}
										/>
									)}
								</Show>
							</section>
						</Show>

						<Show when={d.presence}>
							<section class="hub-section" data-testid="presence-section">
								<h2 class="hub-section-title">オンライン状況</h2>
								<div class="hub-grid">
									<For
										each={(d.presence ?? []).filter(
											(c) => fieldsEnabled() || c.kind !== "club-field",
										)}
										fallback={<p class="hub-muted">オンラインの接続はありません。</p>}
									>
										{(c) => {
											const line = presenceLine(c);
											return (
												<article
													class="creo-card hub-presence"
													data-variant="outlined"
													data-testid="presence-card"
												>
													<span
														class="hub-dot"
														data-liveness={c.liveness}
														aria-hidden="true"
													/>
													<div>
														<span class="creo-badge" data-size="s">
															{KIND_LABEL[c.kind] ?? c.kind}
														</span>
														<strong class="hub-presence-title">
															{line.title}
														</strong>
														<span class="hub-muted">{line.detail}</span>
													</div>
												</article>
											);
										}}
									</For>
								</div>
							</section>
						</Show>

						<Show when={d.activity}>
							<section class="hub-section" data-testid="activity-section">
								<h2 class="hub-section-title">Activity</h2>
								<ol class="creo-timeline">
									<For
										each={activity()}
										fallback={<li class="hub-muted">まだ何もありません。</li>}
									>
										{(a) => (
											<li
												class="creo-timeline-item"
												data-testid="activity-item"
											>
												<span class="creo-timeline-marker" aria-hidden="true" />
												<div class="creo-timeline-content">
													<p class="creo-timeline-meta">
														<span class="creo-badge" data-size="s">
															{a.kind}
														</span>{" "}
														<time
															datetime={a.publishedAt}
															title={formatWhen(a.publishedAt)}
														>
															{formatDay(a.publishedAt)}
														</time>
													</p>
													<p class="creo-timeline-title">{a.title}</p>
													<Show when={a.summary}>
														<p class="creo-timeline-description">{a.summary}</p>
													</Show>
													<Show when={a.url && isHttps(a.url)}>
														<a
															href={a.url!}
															rel="noopener noreferrer"
															target="_blank"
															data-testid="activity-link"
														>
															全文を読む →
														</a>
													</Show>
												</div>
											</li>
										)}
									</For>
								</ol>
								<Show when={cursor()}>
									<button
										type="button"
										class="creo-btn"
										data-variant="ghost"
										data-testid="activity-more"
										onClick={() => void more()}
									>
										もっと見る
									</button>
								</Show>
							</section>
						</Show>
					</>
				)}
			</Show>
		</div>
	);
}
