import { For, Show } from "solid-js";
import type { AppEntry } from "../config";
import type { Session } from "../session";

const isHttps = (u: string | null | undefined): u is string =>
	!!u && /^https:\/\//i.test(u);

/** Creo Apps のカード（公式アイコン・名前・説明、押すと各アプリのログイン口へ）。 */
export function AppList(props: { apps: AppEntry[] }) {
	return (
		<ul class="hub-apps" data-testid="apps">
			<For each={props.apps.filter((a) => isHttps(a.loginUrl))}>
				{(a) => (
					<li>
						<a
							class="creo-card hub-app-card"
							data-interactive="true"
							data-variant="outlined"
							href={a.loginUrl}
							data-testid={`app-${a.appId}`}
						>
							<Show
								when={isHttps(a.iconUrl) ? a.iconUrl : null}
								fallback={
									<span
										class="hub-app-icon hub-app-icon-placeholder"
										aria-hidden="true"
									>
										{[...a.name][0] ?? "?"}
									</span>
								}
							>
								{(src) => (
									<img
										class="hub-app-icon"
										src={src()}
										alt=""
										width="40"
										height="40"
									/>
								)}
							</Show>
							<span class="hub-app-text">
								<strong>{a.name}</strong>
								<Show when={a.description}>
									<span class="hub-muted">{a.description}</span>
								</Show>
							</span>
						</a>
					</li>
				)}
			</For>
		</ul>
	);
}

/** `/start`: Creo ID のログイン後に来るアプリの選択。一覧はサーバーが `hub-cfg.apps` に注入する。 */
export function StartPage(props: { session: Session }) {
	return (
		<div class="hub-page hub-start">
			<h1 class="hub-page-title">Creo ID でログイン</h1>
			<p>
				使うアプリを選んでください。どのアプリも同じ Creo ID
				でログインできます。
			</p>
			<AppList apps={props.session.cfg.apps ?? []} />
			<p class="hub-muted">
				Vantage Point は端末で <code>vp auth login</code> を実行してください。
			</p>
		</div>
	);
}
