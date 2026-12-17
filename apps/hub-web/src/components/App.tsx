import { createSignal, For, Match, Show, Switch } from "solid-js";
import type { Session } from "../session";
import { LOBBY_THEMES, loadTheme, saveTheme } from "../theme";
import { FrontDoorPage } from "./FrontDoorPage";
import { SettingsPage } from "./SettingsPage";
import { StartPage } from "./StartPage";
import { TopPage } from "./TopPage";

function TopBar(props: { session: Session }) {
	const s = props.session;
	const [theme, setTheme] = createSignal(loadTheme(s.prefs));
	return (
		<header class="creo-header hub-topbar" data-elevation="s">
			<a class="creo-header-logo hub-brand" href="/">
				<span class="hub-brand-mark" aria-hidden="true">
					◐
				</span>
				Chronista Hub
			</a>
			<nav class="creo-header-nav hub-nav" aria-label="Hub">
				<a href="/start">アプリ</a>
				<a href="/settings">設定</a>
			</nav>
			<div class="creo-header-actions hub-topbar-actions">
				<span
					class="hub-conn"
					data-state={s.status()}
					data-testid="connection"
					title="Unison"
				>
					{s.status() === "online"
						? "接続中"
						: s.status() === "connecting"
							? "つないでいます…"
							: "オフライン"}
				</span>
				<select
					class="creo-input hub-theme"
					data-size="s"
					aria-label="テーマ"
					data-testid="theme"
					value={theme()}
					onChange={(e) => setTheme(saveTheme(s.prefs, e.currentTarget.value))}
				>
					<For each={LOBBY_THEMES}>
						{(t) => <option value={t.id}>{t.label}</option>}
					</For>
				</select>
				<Show
					when={s.me()}
					keyed
					fallback={
						<Show when={s.canLogin()}>
							<button
								type="button"
								class="creo-btn"
								data-variant="primary"
								data-size="s"
								data-testid="login"
								onClick={() => s.login()}
							>
								Creo ID でログイン
							</button>
						</Show>
					}
				>
					{(me) => (
						<a
							class="creo-btn"
							data-variant="ghost"
							data-size="s"
							href={me.canonicalPath ?? "/settings"}
							data-testid="me"
						>
							{me.handle ? `@${me.handle}` : (me.displayName ?? "あなた")}
						</a>
					)}
				</Show>
			</div>
		</header>
	);
}

/** 4 つの Web 面（`/`・`/start`・`/settings`・`/@{handle}`）を 1 つのアプリで。どのページかはサーバーが `hub-cfg.route` で決める。 */
export function App(props: { session: Session }) {
	const s = props.session;
	const route = s.cfg.route;
	return (
		<div class="hub-app">
			<TopBar session={s} />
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
			<main class="creo-container hub-main" data-size="l">
				<Switch
					fallback={
						<div class="creo-empty-state" data-testid="not-found">
							<p class="creo-empty-state-title">見つかりません</p>
							<p class="creo-empty-state-description">
								このページはありません。
							</p>
							<a class="creo-btn" data-variant="outline" href="/">
								Chronista Hub のトップへ
							</a>
						</div>
					}
				>
					<Match when={route.page === "frontdoor" && route.handle}>
						<FrontDoorPage session={s} handle={route.handle!} />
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
				</Switch>
			</main>
			<footer class="hub-footer hub-muted">
				Chronista Hub{s.cfg.version ? ` ${s.cfg.version}` : ""} · Creo Apps
				の名義と玄関
			</footer>
		</div>
	);
}
