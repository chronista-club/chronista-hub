import { createEffect, createMemo, createSignal, Show } from "solid-js";
import type { Session } from "../session";
import {
	type CreoPersona,
	DEFAULT_PERSONA,
	decodePersonaParam,
	fitNameForHub,
	sanitizePersona,
	withPersonaParam,
} from "../persona/model";
import { PersonaEditorSlot } from "../persona/PersonaEditorSlot";

type Message = { tone: "ok" | "error"; text: string };

function fromUrl(): CreoPersona | null {
	try {
		const raw = new URLSearchParams(location.search).get("p");
		return raw ? decodePersonaParam(raw) : null;
	} catch {
		return null;
	}
}

async function copy(text: string): Promise<boolean> {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		return false;
	}
}

/**
 * `/persona`: CreoPersona v1 の受け皿（spec 06）。
 * - 未ログインでも編集でき、JSON をコピー・`?p=` 付き URL で持ち帰れる。
 * - ログイン済みなら Unison `account.GetPersona` / `SetPersona` / `DeletePersona` で Hub に保存・クリアする。
 * - 最初に見せるのは `?p=`（持ち帰った下書き）> Hub に保存済み > 既定。
 * 編集 UI そのものは `PersonaEditorSlot`（差し替え境界、中身は `<CreoCharacterEditor />`）にだけある。
 */
export function PersonaPage(props: { session: Session }) {
	const s = props.session;
	const urlDraft = fromUrl();
	const [draft, setDraft] = createSignal<CreoPersona>(
		urlDraft ?? structuredClone(DEFAULT_PERSONA),
	);
	const [saved, setSaved] = createSignal<CreoPersona | null>(null);
	const [loaded, setLoaded] = createSignal(false);
	const [busy, setBusy] = createSignal(false);
	const [message, setMessage] = createSignal<Message | null>(null);
	// 下書きが Hub の値で上書きされないように、触った（または URL から来た）かを覚えておく。
	let touched = urlDraft !== null;

	// 保存・URL・JSON に出すのは名前を揃えた値（code point 64・style.name = name）。エディタを通っていない
	// 下書き（?p= や Hub の値）も同じ形にする（spec 06）。
	const valid = createMemo(() => sanitizePersona(fitNameForHub(draft())));
	const json = createMemo(() => JSON.stringify(valid() ?? draft(), null, 2));

	// 再接続のたびに読み直す。保存・クリアや新しい読み込みより前に出した応答は捨てる。
	let generation = 0;
	createEffect(
		() => ({ hub: s.hub(), me: s.me() }),
		({ hub, me }) => {
			const mine = ++generation;
			if (!hub || !me) {
				setSaved(null);
				setLoaded(false);
				return;
			}
			hub
				.call<{ persona: CreoPersona | null }>("account", "GetPersona")
				.then((r) => {
					if (mine !== generation) return;
					const p = r.persona ? sanitizePersona(r.persona) : null;
					setSaved(p);
					if (p && !touched) setDraft(p);
					setLoaded(true);
				})
				.catch((e: Error) => {
					if (mine === generation) setMessage({ tone: "error", text: e.message });
				});
		},
	);

	function onChange(next: CreoPersona) {
		touched = true;
		setDraft(next);
		setMessage(null);
		const ok = sanitizePersona(fitNameForHub(next));
		// 持ち帰り用に URL を追従させる（履歴は積まない）。通らない下書きは URL に載せない。
		if (ok) history.replaceState(null, "", withPersonaParam(location.href, ok));
	}

	async function save() {
		const hub = s.hub();
		const p = valid();
		if (!hub || !p || busy()) return;
		setBusy(true);
		generation++;
		try {
			const r = await hub.call<{ persona: CreoPersona }>(
				"account",
				"SetPersona",
				{
					persona: p,
				},
			);
			setSaved(r.persona);
			setDraft(r.persona);
			setLoaded(true);
			setMessage({
				tone: "ok",
				text: "Hub に保存しました。Creo Apps から呼び出せます。",
			});
		} catch (e) {
			setMessage({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function clear() {
		const hub = s.hub();
		if (!hub || busy()) return;
		setBusy(true);
		generation++;
		try {
			await hub.call("account", "DeletePersona");
			setSaved(null);
			setLoaded(true);
			setMessage({
				tone: "ok",
				text: "Hub から消しました。下書きはこの画面に残っています。",
			});
		} catch (e) {
			setMessage({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function copyJson() {
		const ok = await copy(json());
		setMessage(
			ok
				? { tone: "ok", text: "JSON をコピーしました。" }
				: {
						tone: "error",
						text: "コピーできませんでした。下の JSON を選んでコピーしてください。",
					},
		);
	}

	async function copyUrl() {
		const p = valid();
		if (!p) return;
		const ok = await copy(withPersonaParam(location.href, p));
		setMessage(
			ok
				? { tone: "ok", text: "この下書きを開く URL をコピーしました。" }
				: {
						tone: "error",
						text: "コピーできませんでした。アドレスバーの URL をそのまま使えます。",
					},
		);
	}

	return (
		<div class="hub-page hub-persona" data-testid="persona-page">
			<h1 class="hub-page-title">キャラクター</h1>
			<p class="hub-muted">
				@handle に紐づく Creo キャラクター（CreoPersona）です。保存すると公開玄関のデータに載り（誰でも読めます）、
				Creo Apps から同じキャラクターを呼び出せます。
			</p>

			<Show when={message()} keyed>
				{(m) => (
					<p
						class={m.tone === "ok" ? "hub-ok" : "hub-error"}
						role={m.tone === "ok" ? "status" : "alert"}
						data-testid="persona-message"
					>
						{m.text}
					</p>
				)}
			</Show>

			<section class="creo-card hub-section" data-variant="outlined">
				<PersonaEditorSlot value={draft()} onChange={onChange} />
				<Show when={!valid()}>
					<p class="hub-error" role="alert" data-testid="persona-invalid">
						この内容は保存できません（なまえは見える文字を含む 1〜64 文字。ゼロ幅文字だけの名前は使えません）。
					</p>
				</Show>
			</section>

			<section
				class="creo-card hub-section"
				data-variant="outlined"
				data-testid="persona-actions"
			>
				<div class="hub-actions">
					<Show
						when={s.me()}
						fallback={
							<Show
								when={s.canLogin()}
								fallback={
									<p class="hub-muted">
										ログイン設定が無いため、Hub への保存はできません。
									</p>
								}
							>
								<button
									type="button"
									class="creo-btn"
									data-variant="primary"
									data-testid="persona-login"
									onClick={() => s.login(location.pathname + location.search)}
								>
									ログインして Hub に保存
								</button>
							</Show>
						}
					>
						<button
							type="button"
							class="creo-btn"
							data-variant="primary"
							data-testid="persona-save"
							disabled={busy() || !valid() || !s.hub()}
							onClick={() => void save()}
						>
							Hub に保存
						</button>
						<Show when={saved()}>
							<button
								type="button"
								class="creo-btn"
								data-variant="outline"
								data-testid="persona-clear"
								disabled={busy() || !s.hub()}
								onClick={() => void clear()}
							>
								Hub から消す
							</button>
						</Show>
						<Show when={loaded() && !saved()}>
							<span class="hub-muted" data-testid="persona-unsaved">
								まだ Hub に保存していません。
							</span>
						</Show>
					</Show>
					<button
						type="button"
						class="creo-btn"
						data-variant="ghost"
						data-testid="persona-copy-json"
						onClick={() => void copyJson()}
					>
						JSON をコピー
					</button>
					<button
						type="button"
						class="creo-btn"
						data-variant="ghost"
						data-testid="persona-copy-url"
						disabled={!valid()}
						onClick={() => void copyUrl()}
					>
						URL をコピー
					</button>
				</div>
				<details class="hub-persona-json">
					<summary>JSON</summary>
					<textarea
						class="creo-input"
						readonly
						rows={12}
						data-testid="persona-json"
						value={json()}
					/>
				</details>
			</section>
		</div>
	);
}
