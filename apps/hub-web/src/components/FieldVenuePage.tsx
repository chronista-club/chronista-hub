import { createEffect, createMemo, createSignal, Show } from "solid-js";
import {
	floorBurstDiveUrl,
	type VenuePhase,
	venuePhase,
} from "../field-venue";
import type { HubApi } from "../hub";
import type { Session } from "../session";
import type { FieldJoinTicket, FieldRecord, Room } from "../types";

const VISIBILITY_LABEL: Record<string, string> = {
	public: "公開",
	shared: "限定公開",
	private: "非公開",
};

function phaseBadge(phase: VenuePhase): {
	label: string;
	variant: "success" | "warning" | "info";
	summary: string;
} {
	switch (phase) {
		case "live":
			return {
				label: "LIVE 開催中",
				variant: "success",
				summary: "会場が開いています。FloorBurst で今すぐ入場できます。",
			};
		case "grace":
			return {
				label: "LIVE 接続猶予中",
				variant: "warning",
				summary: "ホストの再接続を待っています（60 秒猶予）。",
			};
		case "ended":
			return {
				label: "終演しました",
				variant: "info",
				summary: "このセッションの LIVE 配信は終了しました。",
			};
		case "upcoming":
			return {
				label: "開演前（待機中）",
				variant: "info",
				summary:
					"会場の箱は準備されています。ホストが起動するとここから入場できます。",
			};
	}
}

/** `/@{handle}~{slug}`: Field の会場案内ページ。開演前・LIVE 入場・終演後と関連 `#channel` 導線を担う。 */
export function FieldVenuePage(props: {
	session: Session;
	handle: string;
	slug: string;
}) {
	const s = props.session;
	const [field, setField] = createSignal<FieldRecord | null>(null);
	const [missing, setMissing] = createSignal(false);
	const [sawLive, setSawLive] = createSignal(false);
	const [relatedRoom, setRelatedRoom] = createSignal<Room | null>(null);
	const [joining, setJoining] = createSignal(false);
	const [refreshing, setRefreshing] = createSignal(false);
	const [lastRole, setLastRole] = createSignal<"performer" | "audience" | null>(
		null,
	);

	const address = () => `@${props.handle}~${props.slug}`;
	const phase = createMemo<VenuePhase>(() =>
		venuePhase(field()?.liveness ?? "offline", sawLive()),
	);

	async function load(hub: HubApi) {
		setRefreshing(true);
		try {
			const f = await hub.call<FieldRecord>("fields", "GetField", {
				field: address(),
			});
			setField(f);
			setMissing(false);
			if (f.liveness === "connected" || f.liveness === "grace") {
				setSawLive(true);
			}
			document.title = `${f.title} (${f.canonicalAddress}) — Chronista Hub`;
			if (f.roomId) {
				const r = await hub
					.call<Room>("rooms", "ResolveRoom", { room_id: f.roomId })
					.catch(() => null);
				setRelatedRoom(r);
			} else {
				setRelatedRoom(null);
			}
		} catch {
			setField(null);
			setRelatedRoom(null);
			setMissing(true);
		} finally {
			setRefreshing(false);
		}
	}

	createEffect(
		() => s.hub(),
		(hub) => {
			if (hub) void load(hub);
		},
	);

	async function dive() {
		const hub = s.hub();
		const f = field();
		if (!hub || !f || joining()) return;
		setJoining(true);
		try {
			const ticket = await hub.call<FieldJoinTicket>("fields", "Join", {
				field: f.canonicalAddress,
			});
			setLastRole(ticket.role);
			s.openFloorBurst(floorBurstDiveUrl(f.canonicalAddress, ticket));
		} catch (e) {
			s.setNotice({ tone: "error", text: (e as Error).message });
		} finally {
			setJoining(false);
		}
	}

	return (
		<div class="hub-page hub-venue" data-testid="field-venue-page">
			<Show when={missing()}>
				<div class="creo-empty-state" data-testid="venue-missing">
					<p class="creo-empty-state-title">
						{address()} は見つかりません
					</p>
					<p class="creo-empty-state-description">
						限定公開・非公開の会場であるか、まだ作成されていません。
					</p>
					<div class="hub-actions">
						<a class="creo-btn" data-variant="outline" href={`/@${props.handle}`}>
							@{props.handle} の玄関へ
						</a>
						<Show when={!s.loggedIn() && s.canLogin()}>
							<button
								type="button"
								class="creo-btn"
								data-variant="primary"
								data-testid="venue-login"
								onClick={() => s.login()}
							>
								ログインして確認する
							</button>
						</Show>
					</div>
				</div>
			</Show>

			<Show when={field()} keyed>
				{(f) => {
					const info = () => phaseBadge(phase());
					const isLive = () => phase() === "live" || phase() === "grace";
					return (
						<>
							<header class="creo-card hub-venue-head" data-variant="elevated">
								<div class="hub-venue-meta">
									<a
										class="hub-venue-owner"
										href={`/@${f.ownerHandle}`}
										data-testid="venue-owner"
									>
										@{f.ownerHandle}
									</a>
									<code data-testid="venue-address">{f.canonicalAddress}</code>
									<span class="creo-badge" data-size="s">
										{VISIBILITY_LABEL[f.visibility] ?? f.visibility}
									</span>
								</div>
								<h1 class="hub-door-name" data-testid="venue-title">
									{f.title}
								</h1>
								<Show when={f.description}>
									<p class="hub-door-bio" data-testid="venue-description">
										{f.description}
									</p>
								</Show>
							</header>

							<section
								class="creo-card hub-venue-status"
								data-variant="outlined"
								data-testid="venue-phase"
								data-phase={phase()}
							>
								<div class="hub-venue-status-row">
									<div class="hub-venue-status-title">
										<span
											class="hub-dot"
											data-liveness={f.liveness}
											aria-hidden="true"
										/>
										<span
											class="creo-badge"
											data-variant={info().variant}
										>
											{info().label}
										</span>
										<Show when={f.occupancy != null}>
											<span class="hub-muted" data-testid="venue-occupancy">
												{f.occupancy} 人が参加中
											</span>
										</Show>
										<Show when={f.performer}>
											<span class="hub-muted" data-testid="venue-performer">
												演者: {f.performer}
											</span>
										</Show>
									</div>
									<button
										type="button"
										class="creo-btn"
										data-variant="ghost"
										data-size="s"
										data-testid="venue-refresh"
										disabled={refreshing()}
										onClick={() => {
											const hub = s.hub();
											if (hub) void load(hub);
										}}
									>
										状態を更新
									</button>
								</div>

								<p class="hub-muted">{info().summary}</p>

								<Show when={isLive()}>
									<div class="hub-venue-cta">
										<button
											type="button"
											class="creo-btn"
											data-variant="primary"
											data-testid="venue-dive"
											disabled={joining()}
											onClick={() => void dive()}
										>
											FloorBurst で入場
										</button>
										<a
											class="creo-btn"
											data-variant="outline"
											data-size="s"
											href={floorBurstDiveUrl(f.canonicalAddress)}
											data-testid="venue-deeplink"
										>
											{floorBurstDiveUrl(f.canonicalAddress)}
										</a>
										<Show when={lastRole()} keyed>
											{(role) => (
												<span class="creo-badge" data-size="s">
													{role === "performer"
														? "演者チケット発行済み"
														: "観客チケット発行済み"}
												</span>
											)}
										</Show>
									</div>
								</Show>
							</section>

							<Show when={relatedRoom()} keyed>
								{(r) => {
									const owner = r.ownerHandle ?? f.ownerHandle;
									const href = r.slug ? `/@${owner}#${r.slug}` : `/@${owner}`;
									return (
										<section
											class="creo-card hub-venue-related"
											data-variant="outlined"
										>
											<div>
												<span class="hub-muted">関連 Channel</span>
												<div>
													<strong>
														@{owner}#{r.slug ?? r.name}
													</strong>
												</div>
											</div>
											<a
												class="creo-btn"
												data-variant="outline"
												data-size="s"
												href={href}
												data-testid="venue-related-channel"
											>
												Channel を開く →
											</a>
										</section>
									);
								}}
							</Show>
						</>
					);
				}}
			</Show>
		</div>
	);
}
