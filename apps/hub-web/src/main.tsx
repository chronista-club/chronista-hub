import { render } from "@solidjs/web";
import { completeLogin } from "./auth";
import { App } from "./components/App";
import { readConfig } from "./config";
import { unisonEndpoints } from "./endpoints";
import { openHub } from "./hub";
import { createSession } from "./session";
import { loadTheme } from "./theme";

const prefs = (() => {
	try {
		return window.localStorage;
	} catch {
		return null;
	}
})();

async function boot() {
	const cfg = readConfig(document);
	loadTheme(prefs);
	const root = document.getElementById("root");
	// サーバーの文言だけのページ（発行元違い・準備中）は SSR のまま。
	if (!root || cfg.route.page === "message") return;

	let loginError: string | null = null;
	// Creo ID の戻り先は /settings。code を token に替えて、ログイン前のページへ戻る。
	if (
		cfg.route.page === "settings" &&
		cfg.auth &&
		/[?&](code|error)=/.test(location.search)
	) {
		try {
			const back = await completeLogin(cfg.auth, location.search, {
				storage: sessionStorage,
				fetch: (u, i) => fetch(u, i),
			});
			if (back !== "/settings") {
				location.replace(back);
				return;
			}
		} catch (e) {
			loginError = (e as Error).message;
		}
		history.replaceState(null, "", "/settings");
	}

	const session = createSession(cfg, {
		storage: sessionStorage,
		prefs,
		openHub: (token) =>
			openHub({ endpoints: unisonEndpoints(cfg.unison, location), token }),
		assign: (u) => location.assign(u),
		here: () => location.pathname + location.hash,
	});
	if (loginError) {
		// キャンセル・失敗したログインの前に押していたボタンは実行しない。
		session.discardPending();
		session.setNotice({ tone: "error", text: loginError });
	}

	root.textContent = "";
	render(() => <App session={session} />, root);
	void session.connect();
}

void boot();
