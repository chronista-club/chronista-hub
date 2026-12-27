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

/**
 * 1 つの Room の会話 stream（snapshot → 新着 push）。`postable` のときだけ書ける。
 * 購読は専用チャネル 1 本で、Hub の再接続や Room の切り替えで張り直す。
 */
export function RoomStream(props: {
	session: Session;
	roomId: string;
	postable: boolean;
	label: string;
}) {
	const s = props.session;
	const [messages, setMessages] = createSignal<RoomMessage[]>([]);
	const [state, setState] = createSignal<
		"loading" | "live" | "revoked" | "error"
	>("loading");
	const [draft, setDraft] = createSignal("");
	const [selectedTarget, setSelectedTarget] = createSignal<string | null>(null);
	const [machineHandles, setMachineHandles] = createSignal<string[]>([]);
	const [sending, setSending] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
	let list: HTMLOListElement | undefined;

	const scrollToEnd = () =>
		queueMicrotask(() => list && (list.scrollTop = list.scrollHeight));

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
		() => ({ hub: s.hub(), roomId: props.roomId }),
		({ hub, roomId }) => {
			if (!hub) return;
			let cancelled = false;
			let sub: RoomSubscription | null = null;
			setMessages([]);
			setState("loading");
			hub
				.subscribeRoom(roomId, (e) => {
					if (cancelled) return;
					if (e.kind === "message")
						setMessages((m) => mergeMessages(m, [e.message]));
					else if (e.kind === "snapshot")
						setMessages((m) => mergeMessages(m, e.snapshot.messages));
					else if (e.kind === "revoked") setState("revoked");
					scrollToEnd();
				})
				.then((x) => {
					if (cancelled) return void x.close();
					sub = x;
					setMessages((m) => mergeMessages(m, x.snapshot.messages));
					setState("live");
					scrollToEnd();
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
		setSending(true);
		setError(null);
		const target = resolveMessageTarget(
			selectedTarget(),
			body,
			machineHandles(),
		);
		try {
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
					each={messages()}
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
						</li>
					)}
				</For>
			</ol>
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
						disabled={sending() || !draft().trim()}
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
