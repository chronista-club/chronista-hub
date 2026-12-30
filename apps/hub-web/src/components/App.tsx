import { CUButton } from "@chronista-club/creo-ui/controls";
import { CUEdgeShell, CUPageShell } from "@chronista-club/creo-ui/shells";
import { createEffect, createMemo, createSignal, For, Match, onSettled, Show, Switch } from "solid-js";
import { ThemeMenu } from "../../../lobby-desktop/ui/src/components/ThemeMenu";
import { appRemoteUrl } from "../config";
import type { Session } from "../session";
import { applyDocumentTheme, loadTheme, observeSystemLightMode, saveTheme, systemPrefersLight } from "../theme";
import { FieldVenuePage } from "./FieldVenuePage";
import { FrontDoorPage } from "./FrontDoorPage";
import { PersonaPage } from "./PersonaPage";
import { SettingsPage } from "./SettingsPage";
import { StartPage } from "./StartPage";
import { TopPage } from "./TopPage";

function connectionLabel(status: ReturnType<Session["status"]>): string {
	switch (status) {
		case "online":
			return "接続中";
		case "connecting":
			return "接続しています…";
		case "offline":
			return "未接続";
	}
}

function UpEdgeBar(props: { session: Session }) {
	const s = props.session;
	const remoteApps = createMemo(() =>
		(s.cfg.apps ?? [])
			.map((a) => ({ appId: a.appId, name: a.name, url: appRemoteUrl(a) }))
			.filter((a): a is { appId: string; name: string; url: string } => a.url !== null),
	);

	return (
		<div class="hub-up-edge">
			<header class="creo-header hub-topbar" data-elevation="s">
				<div class="hub-topbar-left">
					<a class="creo-header-logo hub-brand" href="/">
						<span class="hub-brand-mark" aria-hidden="true">
							◐
						</span>
						Chronista Hub
					</a>
					<span
						class="hub-conn"
						data-state={s.status()}
						data-testid="connection"
						title="Unison"
					>
						{connectionLabel(s.status())}
					</span>
				</div>

				<div class="creo-header-actions hub-topbar-actions">
					<Show when={remoteApps().length > 0}>
						<select
							class="creo-input hub-app-select"
							data-size="s"
							aria-label="Creo Apps"
							data-testid="app-select"
							value=""
							onChange={(e) => {
								const url = e.currentTarget.value;
								e.currentTarget.value = "";
								if (url) s.openExternal(url);
							}}
						>
							<option value="">Creo Apps</option>
							<For each={remoteApps()}>
								{(a) => <option value={a.url}>{a.name}</option>}
							</For>
						</select>
					</Show>

					<CUButton variant="ghost" size="s" href="/settings">
						設定
					</CUButton>

					<Show
						when={s.me()}
						keyed
						fallback={
							<Show when={s.canLogin()}>
								<CUButton
									variant="primary"
									size="s"
									data-testid="login"
									onClick={() => s.login()}
								>
									Creo ID でログイン
								</CUButton>
							</Show>
						}
					>
						{(me) => (
							<CUButton
								variant="secondary"
								size="s"
								href={me.canonicalPath ?? "/settings"}
								data-testid="me"
							>
								{me.handle ? `@${me.handle}` : (me.displayName ?? "アカウント")}
							</CUButton>
						)}
					</Show>
				</div>
			</header>

			<Show when={s.notice()} keyed>
				{(n) => (
					<div
						class="creo-alert hub-notice"
						data-variant={n.tone === "error" ? "error" : "info"}
						role={n.tone === "error" ? "alert" : "status"}
						data-testid="notice"
					>
						<span class="creo-alert-content">{n.text}</span>
						<button
							type="button"
							class="creo-alert-close"
							aria-label="閉じる"
							onClick={() => s.setNotice(null)}
						>
							×
						</button>
					</div>
				)}
			</Show>
		</div>
	);
}

/**
 * 画面下端。右端にテーマ切替（`[palette] スタイル · モード`）を置く。
 * `システム` のときは OS の外観変化を購読し、`<html data-theme>` を解決済みの `{family}-{light|dark}` に保つ。
 */
function DownEdgeBar(props: { session: Session }) {
	const s = props.session;
	const [theme, setTheme] = createSignal(loadTheme(s.prefs));
	const [prefersLight, setPrefersLight] = createSignal(systemPrefersLight());
	onSettled(() => observeSystemLightMode(setPrefersLight));
	createEffect(
		() => ({ t: theme(), light: prefersLight() }),
		({ t, light }) => {
			applyDocumentTheme(t, light);
		},
	);

	return (
		<footer class="hub-down-edge" data-testid="down-edge">
			<ThemeMenu theme={theme()} onSelect={(t) => setTheme(saveTheme(s.prefs, t))} />
		</footer>
	);
}

/** Web 面（`/`・`/remote`・`/start`・`/settings`・`/persona`・`/@{handle}`）を `CUEdgeShell` 上の単一アプリで描画する。 */
export function App(props: { session: Session }) {
	const s = props.session;
	const route = s.cfg.route;
	return (
		<CUEdgeShell
			class="hub-edge-shell"
			upEdge={<UpEdgeBar session={s} />}
			downEdge={<DownEdgeBar session={s} />}
			upEdgeSpan="full"
			downEdgeSpan="full"
		>
			<CUPageShell noAnimation class="hub-main">
				<Switch
					fallback={
						<div class="creo-empty-state" data-testid="not-found">
							<p class="creo-empty-state-title">見つかりません</p>
							<p class="creo-empty-state-description">
								指定された URL は存在しません。
							</p>
							<CUButton variant="outline" href="/">
								トップへ戻る
							</CUButton>
						</div>
					}
				>
					<Match when={route.page === "frontdoor" && route.handle}>
						<FrontDoorPage session={s} handle={route.handle!} />
					</Match>
					<Match
						when={
							s.cfg.features?.fields === true &&
							route.page === "field" &&
							route.handle &&
							route.slug
						}
					>
						<FieldVenuePage
							session={s}
							handle={route.handle!}
							slug={route.slug!}
						/>
					</Match>
					<Match when={route.page === "top"}>
						<TopPage session={s} />
					</Match>
					<Match when={route.page === "start"}>
						<StartPage session={s} />
					</Match>
					<Match when={route.page === "settings"}>
						<SettingsPage session={s} />
					</Match>
					<Match when={route.page === "persona"}>
						<PersonaPage session={s} />
					</Match>
				</Switch>
			</CUPageShell>
		</CUEdgeShell>
	);
}
