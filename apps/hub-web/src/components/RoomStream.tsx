import { createEffect, createSignal, For, Show } from "solid-js";
import { formatWhen } from "../format";
import type { RoomSubscription } from "../hub";
import {
	enrolledMachineHandles,
	mergeMessages,
	type RoomMessage,
	resolveMessageTarget,
	senderLabel,
} from "../room-events";
import type { Session } from "../session";
import type { Me, ReportReason } from "../types";

const REPORT_REASONS: { value: ReportReason; label: string }[] = [
	{ value: "spam", label: "スパム・宣伝" },
	{ value: "harassment", label: "嫌がらせ・脅迫" },
	{ value: "hate_speech", label: "差別・ヘイト表現" },
	{ value: "inappropriate", label: "不適切なコンテンツ" },
	{ value: "illegal", label: "違法行為・権利侵害" },
	{ value: "other", label: "その他" },
];

/**
 * 1 つの Room の会話 stream（snapshot → 新着 push）。`postable` のときだけ書ける。
 * 購読は専用チャネル 1 本で、Hub の再接続や Room の切り替えで張り直す。
 */
export function RoomStream(props: {
	session: Session;
	roomId: string;
	postable: boolean;
	label: string;
	refreshKey?: number;
	onBlocked?: (usrId: string) => void;
	onVisibilityChanged?: () => void;
}) {
	const s = props.session;
	const [messages, setMessages] = createSignal<RoomMessage[]>([]);
	const [state, setState] = createSignal<
		"loading" | "live" | "revoked" | "error"
	>("loading");
	const [draft, setDraft] = createSignal("");
	const [selectedTarget, setSelectedTarget] = createSignal<string | null>(null);
	const [machineHandles, setMachineHandles] = createSignal<string[]>([]);
	const [ownedMachineIds, setOwnedMachineIds] = createSignal<Set<string>>(
		new Set(),
	);
	const [reloadSeq, setReloadSeq] = createSignal(0);
	const [sending, setSending] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
	const [termsChecked, setTermsChecked] = createSignal(false);
	const [hiddenMsgIds, setHiddenMsgIds] = createSignal<Set<string>>(new Set());
	const [reportingMsg, setReportingMsg] = createSignal<RoomMessage | null>(null);
	const [reportReason, setReportReason] = createSignal<ReportReason>("inappropriate");
	const [reportDetail, setReportDetail] = createSignal("");
	const [reportBusy, setReportBusy] = createSignal(false);
	const [reportNotice, setReportNotice] = createSignal<string | null>(null);
	const [blockOffer, setBlockOffer] = createSignal<{
		usrId: string;
		label: string;
	} | null>(null);
	let list: HTMLOListElement | undefined;

	const needsTerms = () => {
		const me = s.me();
		return Boolean(
			me?.requiredTermsVersion && me.termsVersion !== me.requiredTermsVersion,
		);
	};

	const visibleMessages = () => {
		const hidden = hiddenMsgIds();
		return messages().filter((m) => !hidden.has(m.msgId));
	};

	const canModerate = (m: RoomMessage) => {
		const me = s.me();
		if (!me || m.deleted) return false;
		return m.senderKind === "human"
			? m.senderId !== me.usrId && m.senderId !== "deleted"
			: !ownedMachineIds().has(m.senderId);
	};

	const scrollToEnd = () =>
		queueMicrotask(() => list && (list.scrollTop = list.scrollHeight));

	createEffect(
		() => ({ hub: s.hub(), meId: s.me()?.usrId ?? null }),
		({ hub, meId }) => {
			setOwnedMachineIds(new Set<string>());
			if (!hub || !hub.authenticated || !meId) return;
			let cancelled = false;
			hub
				.call<{ presence?: { id: string; owner?: string }[] }>(
					"presence",
					"List",
					{ kind: "machine" },
				)
				.then((res) => {
					if (cancelled) return;
					const mine = new Set<string>();
					for (const card of res.presence ?? []) {
						if (card.owner === meId) mine.add(card.id);
					}
					setOwnedMachineIds(mine);
				})
				.catch(() => {});
			return () => {
				cancelled = true;
			};
		},
	);

	createEffect(
		() => ({ hub: s.hub(), roomId: props.roomId, postable: props.postable }),
		({ hub, roomId, postable }) => {
			setSelectedTarget(null);
			setMachineHandles([]);
			if (!hub || !postable || !hub.authenticated) return;
			let cancelled = false;
			hub
				.call<{
					machines?: string[];
					machineHandles?: Record<string, string>;
				}>("rooms", "GetRoom", { room_id: roomId })
				.then((detail) => {
					if (!cancelled) {
						setMachineHandles(
							enrolledMachineHandles(detail.machines, detail.machineHandles),
						);
					}
				})
				.catch(() => {});
			return () => {
				cancelled = true;
			};
		},
	);

	createEffect(
		() => ({
			hub: s.hub(),
			roomId: props.roomId,
			refreshKey: props.refreshKey ?? 0,
			reload: reloadSeq(),
		}),
		({ hub, roomId }) => {
			if (!hub) return;
			let cancelled = false;
			let hydrated = false;
			let liveBuffer: RoomMessage[] = [];
			let sub: RoomSubscription | null = null;
			setMessages([]);
			setState("loading");
			hub
				.subscribeRoom(roomId, (e) => {
					if (cancelled) return;
					if (e.kind === "message") {
						if (!hydrated) liveBuffer.push(e.message);
						else setMessages((m) => mergeMessages(m, [e.message]));
						scrollToEnd();
					} else if (e.kind === "snapshot") {
						if (!hydrated) liveBuffer.push(...e.snapshot.messages);
						else setMessages((m) => mergeMessages(m, e.snapshot.messages));
						scrollToEnd();
					} else if (e.kind === "visibility_changed") {
						props.onVisibilityChanged?.();
						setReloadSeq((n) => n + 1);
					} else if (e.kind === "revoked") {
						setState("revoked");
					}
				})
				.then((x) => {
					if (cancelled) return void x.close();
					sub = x;
					if (x.snapshot.messages.length > 0 || x.snapshot.lastSeq === 0) {
						hydrated = true;
						setMessages(mergeMessages(x.snapshot.messages, liveBuffer));
						liveBuffer = [];
						setState("live");
						scrollToEnd();
						return;
					}
					hub
						.call<{ messages?: RoomMessage[] }>("rooms", "ListMessages", {
							room_id: roomId,
							after_seq: Math.max(0, x.snapshot.lastSeq - 200),
							limit: 200,
						})
						.then((page) => {
							if (cancelled) return;
							hydrated = true;
							setMessages(mergeMessages(page.messages ?? [], liveBuffer));
							liveBuffer = [];
							setState("live");
							scrollToEnd();
						})
						.catch(() => {
							if (cancelled) return;
							hydrated = true;
							setMessages(mergeMessages([], liveBuffer));
							liveBuffer = [];
							setError("履歴を取得できませんでした。再読み込みしてください。");
							setState("live");
						});
				})
				.catch(() => !cancelled && setState("error"));
			return () => {
				cancelled = true;
				void sub?.close();
			};
		},
	);

	async function send(ev: Event) {
		ev.preventDefault();
		const hub = s.hub();
		const body = draft().trim();
		if (!hub || !body || sending()) return;
		if (needsTerms() && !termsChecked()) {
			setError("投稿前に利用規約への同意が必要です。");
			return;
		}
		setSending(true);
		setError(null);
		const target = resolveMessageTarget(
			selectedTarget(),
			body,
			machineHandles(),
		);
		try {
			if (needsTerms()) {
				const me = s.me();
				const updated = await hub.call<Me>("account", "AcceptTerms", {
					version: me?.requiredTermsVersion,
				});
				s.setMe(updated);
				setTermsChecked(false);
			}
			const m = await hub.call<RoomMessage>("rooms", "SendMessage", {
				room_id: props.roomId,
				body,
				...(target ? { target } : {}),
			});
			setMessages((xs) => mergeMessages(xs, [m]));
			setDraft("");
			scrollToEnd();
		} catch (e) {
			setError((e as Error).message);
		} finally {
			setSending(false);
		}
	}

	async function submitReport(ev: Event) {
		ev.preventDefault();
		const hub = s.hub();
		const m = reportingMsg();
		if (!hub || !m || reportBusy()) return;
		setReportBusy(true);
		setError(null);
		try {
			await hub.call("account", "ReportContent", {
				target_kind: "message",
				room_id: props.roomId,
				msg_id: m.msgId,
				reason: reportReason(),
				...(reportDetail().trim() ? { detail: reportDetail().trim() } : {}),
			});
			setHiddenMsgIds((prev) => new Set([...prev, m.msgId]));
			if (reportingMsg()?.msgId === m.msgId) {
				setReportingMsg(null);
				setReportDetail("");
				if (m.senderKind === "human" && m.senderId !== "deleted") {
					setBlockOffer({
						usrId: m.senderId,
						label: senderLabel(m, s.me()?.usrId),
					});
				}
			}
			setReportNotice("通報を受け付けました（24時間以内に確認します）。");
		} catch (e) {
			setError((e as Error).message);
		} finally {
			setReportBusy(false);
		}
	}

	async function blockUser(usrId: string, label: string) {
		const hub = s.hub();
		if (!hub) return;
		try {
			await hub.call("account", "BlockUser", { user: usrId });
			setMessages((xs) =>
				xs.filter((m) => !(m.senderKind === "human" && m.senderId === usrId)),
			);
			setBlockOffer(null);
			setReportNotice(`${label} をブロックしました。`);
			props.onBlocked?.(usrId);
			setReloadSeq((n) => n + 1);
		} catch (e) {
			setError((e as Error).message);
		}
	}

	return (
		<section
			class="hub-stream creo-card"
			data-variant="outlined"
			aria-label={props.label}
		>
			<header class="hub-stream-head">
				<span class="hub-stream-title">{props.label}</span>
				<span class="hub-live" data-state={state()} aria-live="polite">
					{state() === "live"
						? "ライブ"
						: state() === "loading"
							? "接続中…"
							: state() === "revoked"
								? "閉じられました"
								: "読めません"}
				</span>
			</header>
			<ol
				class="hub-messages"
				data-testid="room-messages"
				ref={(el) => (list = el)}
			>
				<For
					each={visibleMessages()}
					fallback={<li class="hub-muted hub-empty">メッセージはまだありません。</li>}
				>
					{(m) => (
						<li
							class="hub-message"
							data-tombstone={m.deleted ? "true" : "false"}
							data-testid={`msg-${m.seq}`}
						>
							<span class="hub-message-who">{senderLabel(m, s.me()?.usrId)}</span>
							<span class="hub-message-body">
								{m.deleted ? "削除されたメッセージ" : m.body}
							</span>
							<time class="hub-message-when" datetime={m.createdAt}>
								{formatWhen(m.createdAt)}
							</time>
							<Show when={canModerate(m)}>
								<span class="hub-message-actions">
									<button
										type="button"
										class="creo-btn"
										data-variant="ghost"
										data-size="s"
										data-testid={`report-msg-${m.msgId}`}
										onClick={() => {
											setReportingMsg(m);
											setReportReason("inappropriate");
											setReportDetail("");
										}}
									>
										通報
									</button>
									<Show when={m.senderKind === "human"}>
										<button
											type="button"
											class="creo-btn"
											data-variant="ghost"
											data-size="s"
											data-testid={`block-sender-${m.msgId}`}
											onClick={() =>
												void blockUser(m.senderId, senderLabel(m, s.me()?.usrId))
											}
										>
											ブロック
										</button>
									</Show>
								</span>
							</Show>
						</li>
					)}
				</For>
			</ol>
			<Show when={reportingMsg()} keyed>
				{(m) => (
					<form
						class="hub-inline-form"
						data-testid="report-form"
						onSubmit={submitReport}
					>
						<span>通報: {senderLabel(m, s.me()?.usrId)}</span>
						<select
							class="creo-input"
							data-testid="report-reason"
							value={reportReason()}
							onChange={(e) =>
								setReportReason(e.currentTarget.value as ReportReason)
							}
						>
							<For each={REPORT_REASONS}>
								{(r) => <option value={r.value}>{r.label}</option>}
							</For>
						</select>
						<input
							class="creo-input"
							data-testid="report-detail"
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
							data-testid="report-submit"
							disabled={reportBusy()}
						>
							送信
						</button>
						<button
							type="button"
							class="creo-btn"
							data-variant="outline"
							data-size="s"
							onClick={() => setReportingMsg(null)}
						>
							キャンセル
						</button>
					</form>
				)}
			</Show>
			<Show when={reportNotice()}>
				<p class="hub-ok" role="status" data-testid="report-notice">
					{reportNotice()}
				</p>
			</Show>
			<Show when={blockOffer()} keyed>
				{(offer) => (
					<div class="hub-inline-form" data-testid="post-report-block-offer">
						<span>{offer.label} をブロックしますか？</span>
						<button
							type="button"
							class="creo-btn"
							data-variant="outline"
							data-size="s"
							data-testid="post-report-block-confirm"
							onClick={() => void blockUser(offer.usrId, offer.label)}
						>
							ブロックする
						</button>
						<button
							type="button"
							class="creo-btn"
							data-variant="ghost"
							data-size="s"
							onClick={() => setBlockOffer(null)}
						>
							今はしない
						</button>
					</div>
				)}
			</Show>
			<Show when={props.postable && state() !== "revoked"}>
				<form class="hub-composer" data-testid="composer" onSubmit={send}>
					<Show when={machineHandles().length > 0}>
						<div class="hub-target-row" data-testid="composer-targets">
							<button
								class="creo-btn"
								data-variant={
									selectedTarget() === "agent@machine" ? "secondary" : "ghost"
								}
								data-testid="target-agent-machine"
								type="button"
								aria-pressed={
									selectedTarget() === "agent@machine" ? "true" : "false"
								}
								onClick={() =>
									setSelectedTarget((prev) =>
										prev === "agent@machine" ? null : "agent@machine",
									)
								}
							>
								→ Machine Agent
							</button>
							<For each={machineHandles()}>
								{(handle) => {
									const target = `agent@${handle}`;
									return (
										<button
											class="creo-btn"
											data-variant={
												selectedTarget() === target ? "secondary" : "ghost"
											}
											data-testid={`target-machine-${handle}`}
											type="button"
											aria-pressed={
												selectedTarget() === target ? "true" : "false"
											}
											onClick={() =>
												setSelectedTarget((prev) =>
													prev === target ? null : target,
												)
											}
										>
											→ @{handle}
										</button>
									);
								}}
							</For>
						</div>
					</Show>
					<Show when={needsTerms()}>
						<label class="hub-terms-check" data-testid="composer-terms-label">
							<input
								type="checkbox"
								data-testid="composer-terms-checkbox"
								checked={termsChecked()}
								onChange={(e) => setTermsChecked(e.currentTarget.checked)}
							/>{" "}
							<a
								href="https://hub.anycreative.tech/terms"
								target="_blank"
								rel="noopener noreferrer"
							>
								利用規約（不適切投稿禁止）
							</a>
							に同意して投稿する
						</label>
					</Show>
					<textarea
						class="creo-input"
						data-testid="composer-input"
						rows={2}
						maxlength={4000}
						placeholder="メッセージを入力"
						aria-label="メッセージ"
						value={draft()}
						onInput={(e) => setDraft(e.currentTarget.value)}
						onKeyDown={(e) => {
							if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void send(e);
						}}
					/>
					<button
						class="creo-btn"
						data-variant="primary"
						type="submit"
						disabled={
							sending() || !draft().trim() || (needsTerms() && !termsChecked())
						}
					>
						送信
					</button>
				</form>
			</Show>
			<Show when={error()}>
				<p class="hub-error" role="alert">
					{error()}
				</p>
			</Show>
		</section>
	);
}
