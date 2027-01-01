import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { formatDay } from "../format";
import { HubError } from "../hub";
import type { Session } from "../session";
import type { BlockedUser, Me, Publisher } from "../types";

const HANDLE = /^[a-z0-9][a-z0-9-]{0,30}$/;
const DAY = 24 * 60 * 60 * 1000;
const ROLE: Record<string, string> = {
	owner: "持ち主",
	admin: "管理者",
	member: "メンバー",
};

/**
 * `/settings`: 並びは「Creo ID が持つもの（見るだけ）」→「ここで変えられるもの（handle・呼び名）」→「名義と公開 URL」。
 * handle は初回 claim も改名も `account.ChangeHandle`（改名後 30 日は固定、旧 handle は 100 日取り置き）。
 */
export function SettingsPage(props: { session: Session }) {
	const s = props.session;
	const [handle, setHandle] = createSignal("");
	const [name, setName] = createSignal("");
	const [busy, setBusy] = createSignal(false);
	const [confirmDelete, setConfirmDelete] = createSignal(false);
	const [message, setMessage] = createSignal<{
		tone: "ok" | "error";
		text: string;
	} | null>(null);
	const [publishers, setPublishers] = createSignal<Publisher[] | null>(null);
	const [blockedUsers, setBlockedUsers] = createSignal<BlockedUser[] | null>(null);
	const [blockedUsersError, setBlockedUsersError] = createSignal(false);

	createEffect(
		() => s.me(),
		(me) => {
      setName(me?.displayName ?? "");
    },
	);

	createEffect(
		() => ({ hub: s.hub(), me: s.me() }),
		({ hub, me }) => {
			if (!hub || !me) {
        setPublishers(null);
        setBlockedUsers(null);
        setBlockedUsersError(false);
        return;
      }
			hub
				.call<{ publishers: Publisher[] }>("account", "ListPublishers")
				.then((r) => setPublishers(r.publishers))
				.catch(() => setPublishers(null));
			hub
				.call<{ blockedUsers: BlockedUser[] }>("account", "ListBlockedUsers")
				.then((r) => {
					setBlockedUsers(r.blockedUsers ?? []);
					setBlockedUsersError(false);
				})
				.catch(() => {
					setBlockedUsers(null);
					setBlockedUsersError(true);
				});
		},
	);

	const needsTerms = createMemo(() => {
		const me = s.me();
		return Boolean(
			me?.requiredTermsVersion && me.termsVersion !== me.requiredTermsVersion,
		);
	});

	async function acceptTerms() {
		const hub = s.hub();
		const me = s.me();
		if (!hub || !me || busy()) return;
		setBusy(true);
		try {
			const next = await hub.call<Me>("account", "AcceptTerms", {
				version: me.requiredTermsVersion,
			});
			s.setMe(next);
			setMessage({ tone: "ok", text: "利用規約に同意しました。" });
		} catch (e) {
			setMessage({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function unblockUser(usrId: string) {
		const hub = s.hub();
		if (!hub || busy()) return;
		setBusy(true);
		try {
			await hub.call("account", "UnblockUser", { user: usrId });
			setBlockedUsers((xs) => (xs ?? []).filter((u) => u.usrId !== usrId));
			setMessage({ tone: "ok", text: "ブロックを解除しました。" });
		} catch (e) {
			setMessage({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	/** 改名後 30 日は固定。まだ固定中なら解除の日時。 */
	const coolingUntil = createMemo(() => {
		const at = s.me()?.handleChangedAt;
		if (!at) return null;
		const until = new Date(new Date(at).getTime() + 30 * DAY);
		return until > new Date() ? until.toISOString() : null;
	});

	async function changeHandle(ev: Event) {
		ev.preventDefault();
		const hub = s.hub();
		const me = s.me();
		const h = handle().trim().toLowerCase();
		if (!hub || !me || busy()) return;
		if (!HANDLE.test(h)) {
			setMessage({
				tone: "error",
				text: "handle は小文字英数とハイフン、31 文字まで（先頭は英数）です。",
			});
			return;
		}
		setBusy(true);
		try {
			const next = await hub.call<Me>("account", "ChangeHandle", { handle: h });
			s.setMe(next);
			setHandle("");
			setMessage({
				tone: "ok",
				text:
					me.handle && me.handle !== h
						? `@${h} に変えました。@${me.handle} は 100 日間あなたのために取り置きます。`
						: `@${h} にしました。`,
			});
			const pubs = await hub
				.call<{ publishers: Publisher[] }>("account", "ListPublishers")
				.catch(() => null);
			if (pubs) setPublishers(pubs.publishers);
		} catch (e) {
			const err = e as HubError;
			setMessage({
				tone: "error",
				text:
					err.reason === "cooldown" && err.until
						? `次に変えられるのは ${formatDay(err.until)} からです。`
						: err.message,
			});
		} finally {
			setBusy(false);
		}
	}

	async function saveName(ev: Event) {
		ev.preventDefault();
		const hub = s.hub();
		if (!hub || busy()) return;
		setBusy(true);
		try {
			const n = name();
			s.setMe(
				await hub.call<Me>("account", "UpdateDisplayName", {
					display_name: n.trim() === "" ? null : n,
				}),
			);
			setMessage({ tone: "ok", text: "表示名を保存しました。" });
		} catch (e) {
			setMessage({ tone: "error", text: (e as Error).message });
		} finally {
			setBusy(false);
		}
	}

	async function deleteAccount() {
		const hub = s.hub();
		if (!hub || busy()) return;
		setBusy(true);
		try {
			await hub.call("account", "DeleteAccount", {});
			setConfirmDelete(false);
			await s.logout();
			setMessage({
				tone: "ok",
				text: "Chronista Hub のアカウントとデータを削除しました（共通の Creo ID 本体は残ります）。",
			});
		} catch (e) {
			const err = e as HubError;
			setMessage({ tone: "error", text: err.message });
			setConfirmDelete(false);
		} finally {
			setBusy(false);
		}
	}

	return (
		<div class="hub-page hub-settings">
			<h1 class="hub-page-title">設定</h1>
			<Show when={message()} keyed>
				{(m) => (
					<p
						class={m.tone === "ok" ? "hub-ok" : "hub-error"}
						role={m.tone === "ok" ? "status" : "alert"}
						data-testid="settings-message"
					>
						{m.text}
					</p>
				)}
			</Show>
			<Show
				when={s.me()}
				keyed
				fallback={
					<section
						class="creo-card"
						data-variant="outlined"
						data-testid="settings-guest"
					>
						<p>
							Creo ID アカウントで handle と表示名を設定します。
						</p>
						<Show
							when={s.canLogin()}
							fallback={
								<p class="hub-muted">ログイン設定が構成されていません。</p>
							}
						>
							<button
								type="button"
								class="creo-btn"
								data-variant="primary"
								data-testid="settings-login"
								onClick={() => s.login("/settings")}
							>
								Creo ID でログイン
							</button>
						</Show>
						<p class="hub-muted">
							<a href="/persona" data-testid="settings-persona-link">
								キャラクターを作る →
							</a>{" "}
							（ログインしなくても作って持ち帰れます）
						</p>
					</section>
				}
			>
				{(me) => {
					const id = s.claims();
					return (
						<>
							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-creo-id"
							>
								<h2 class="hub-section-title">Creo ID</h2>
								<Show
									when={
										typeof id.name === "string" ||
										typeof id.nickname === "string"
									}
								>
									<p>{String(id.name ?? id.nickname)}</p>
								</Show>
								<Show when={typeof id.email === "string"}>
									<p>
										{String(id.email)}
										<Show when={id.email_verified === false}>
											<span class="hub-muted">（未確認）</span>
										</Show>
									</p>
								</Show>
								<p class="hub-muted">
									利用者 ID: <code>{me.usrId}</code>
								</p>
								<p class="hub-muted">
									メール、パスワード、ログイン方法は Creo ID
									で管理します。ここでは見るだけです。
								</p>
								<button
									type="button"
									class="creo-btn"
									data-variant="outline"
									data-testid="logout"
									onClick={() => void s.logout()}
								>
									ログアウト
								</button>
							</section>

							<h2 class="hub-group-title">ここで変えられるもの</h2>
							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-handle"
							>
								<h3 class="hub-subtitle">handle</h3>
								<Show when={me.handle}>
									<p>
										<a href={`/@${me.handle}`}>
											<strong>@{me.handle}</strong>
										</a>{" "}
										<span class="hub-muted">
											{location.origin}/@{me.handle}
										</span>
									</p>
								</Show>
								<Show when={me.reservedHandle} keyed>
									{(r) => (
										<p class="hub-muted">
											@{r.handle} は {formatDay(r.expiresAt)}{" "}
											まであなたのために取り置かれ、新しい住所へ案内します。
										</p>
									)}
								</Show>
								<form
									class="hub-inline-form"
									data-testid="handle-form"
									onSubmit={changeHandle}
								>
									<input
										class="creo-input"
										data-testid="handle-input"
										autocomplete="off"
										maxlength={31}
										placeholder={me.handle ?? "mito"}
										aria-label={me.handle ? "新しい handle" : "handle"}
										disabled={coolingUntil() !== null}
										value={handle()}
										onInput={(e) => setHandle(e.currentTarget.value)}
									/>
									<button
										type="submit"
										class="creo-btn"
										data-variant="primary"
										disabled={
											busy() || coolingUntil() !== null || !handle().trim()
										}
									>
										{me.handle ? "この handle に変える" : "この handle にする"}
									</button>
								</form>
								<p class="hub-muted" data-testid="handle-note">
									<Show
										when={coolingUntil()}
										keyed
										fallback={
											me.handle
												? "変えると、今の handle は 100 日間あなたのために取り置かれ、その間は新しい住所へ案内します。変えたあと 30 日は再変更できません。"
												: "小文字英数とハイフン、31 文字まで。Creo Apps で共通の住所になります。必要になるまで決めなくても使えます。"
										}
									>
										{(until) =>
											`次に変えられるのは ${formatDay(until)} からです（変えたあと 30 日は固定）。`
										}
									</Show>
								</p>
							</section>

							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-name"
							>
								<h3 class="hub-subtitle">表示名</h3>
								<form
									class="hub-inline-form"
									data-testid="name-form"
									onSubmit={saveName}
								>
									<input
										class="creo-input"
										data-testid="name-input"
										maxlength={80}
										placeholder="表示名"
										aria-label="表示名"
										value={name()}
										onInput={(e) => setName(e.currentTarget.value)}
									/>
									<button
										type="submit"
										class="creo-btn"
										data-variant="primary"
										disabled={busy()}
									>
										保存
									</button>
								</form>
								<p class="hub-muted">
									空欄で保存すると解除されます。
								</p>
							</section>

							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-persona"
							>
								<h3 class="hub-subtitle">キャラクター</h3>
								<p>
									<a href="/persona" data-testid="settings-persona-link">
										キャラクターを編集 →
									</a>
								</p>
								<p class="hub-muted">
									@handle に紐づく Creo キャラクターです。保存すると公開玄関のデータに載り、Creo
									Apps から同じキャラクターを呼び出せます。
								</p>
							</section>

							<Show when={publishers()} keyed>
								{(list) => (
									<>
										<h2 class="hub-group-title">名義と読める公開 URL</h2>
										<section
											class="creo-card hub-section"
											data-variant="outlined"
											data-testid="settings-publishers"
										>
											<Show
												when={list.length > 0}
												fallback={
													<p class="hub-muted">
														handle を決めると、自分の名義で公開できます。
													</p>
												}
											>
												<ul class="hub-plain-list">
													<For each={list}>
														{(p) => (
															<li class="hub-publisher">
																<a href={p.canonicalPath}>@{p.handle}</a>{" "}
																<span class="hub-muted">
																	{p.accountType === "organization"
																		? `団体・${ROLE[p.role ?? ""] ?? p.role}`
																		: "あなた"}
																</span>{" "}
																<Show
																	when={
																		p.role === null ||
																		p.role === "owner" ||
																		p.role === "admin"
																	}
																>
																	<a
																		class="hub-muted"
																		href={`${p.canonicalPath}`}
																		data-testid={`arrange-${p.handle}`}
																	>
																		プロフィール編集 →
																	</a>
																</Show>
																<Show when={p.publications.length > 0}>
																	<ul class="hub-plain-list hub-nested">
																		<For each={p.publications}>
																			{(x) => (
																				<li>
																					<a href={x.canonicalPath}>
																						{x.title ?? x.slug}
																					</a>{" "}
																					<span class="hub-muted">
																						@{p.handle}/{x.slug}
																					</span>
																				</li>
																			)}
																		</For>
																	</ul>
																</Show>
															</li>
														)}
													</For>
												</ul>
											</Show>
											<p class="hub-muted">
												読める公開 URL は Creo Memories の lab
												以上のプランで、アプリから作れます。ここでは一覧だけ見られます。
											</p>
										</section>
									</>
								)}
							</Show>

							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-terms"
							>
								<h3 class="hub-subtitle">利用規約（EULA）</h3>
								<p class="hub-muted">
									不適切投稿・迷惑行為へのゼロトレランス方針、通報・ブロック機能、24 時間以内の確認方針を定めています。{" "}
									<a
										href="https://hub.anycreative.tech/terms"
										target="_blank"
										rel="noopener noreferrer"
									>
										利用規約全文 ↗
									</a>
								</p>
								<Show
									when={needsTerms()}
									fallback={
										<p class="hub-ok" data-testid="terms-accepted-status">
											同意済み（バージョン {me.termsVersion ?? me.requiredTermsVersion ?? "1.0"}）
										</p>
									}
								>
									<button
										type="button"
										class="creo-btn"
										data-variant="primary"
										data-testid="settings-accept-terms"
										disabled={busy()}
										onClick={() => void acceptTerms()}
									>
										利用規約に同意する
									</button>
								</Show>
							</section>

							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-blocks"
							>
								<h3 class="hub-subtitle">ブロック中のユーザー</h3>
								<Show
									when={!blockedUsersError()}
									fallback={
										<p class="hub-error" role="alert" data-testid="blocked-users-error">
											ブロック一覧を取得できませんでした。
										</p>
									}
								>
									<Show
										when={(blockedUsers() ?? []).length > 0}
										fallback={
											<p class="hub-muted" data-testid="blocked-users-empty">
												ブロック中のユーザーはいません。
											</p>
										}
									>
										<ul class="hub-plain-list" data-testid="blocked-users-list">
											<For each={blockedUsers() ?? []}>
												{(u) => (
													<li data-testid={`blocked-user-${u.usrId}`}>
														<span>
															{u.displayName
																? `${u.displayName}${u.handle ? ` (@${u.handle})` : ""}`
																: u.handle
																	? `@${u.handle}`
																	: u.usrId}
														</span>{" "}
														<button
															type="button"
															class="creo-btn"
															data-variant="outline"
															data-size="s"
															data-testid={`unblock-user-${u.usrId}`}
															disabled={busy()}
															onClick={() => void unblockUser(u.usrId)}
														>
															ブロック解除
														</button>
													</li>
												)}
											</For>
										</ul>
									</Show>
								</Show>
							</section>

							<section
								class="creo-card hub-section"
								data-variant="outlined"
								data-testid="settings-delete-account"
							>
								<h3 class="hub-subtitle">アカウントと Hub データの削除</h3>
								<p class="hub-muted">
									Chronista Hub 上の @handle・表示名・プロフィール・Persona・Publication・Activity・Field・Follow・招待・参加情報・個人 Machine・単独の独立 Channel・在席情報を削除します。共有 Channel に残る過去の発言は「退会済みユーザー」として匿名化され、1対1窓口も相手側の表示名と紐づけが匿名化されます。
								</p>
								<p class="hub-muted">
									あなたが owner の Organization は、他にメンバーがいれば最古の admin（いなければ最古の member）へ owner 権限を自動継承し、他にメンバーがいなければ Organization と配下の Channel・データも一緒に削除します。
								</p>
								<p class="hub-muted">
									共通の Creo ID 本体は削除されないため、Creo Memories など他の Chronista アプリはそのまま使えます。Sign in with Apple の連携解除は iOS の「設定 → Apple Account → サインインとセキュリティ → Apple でサインイン」から行えます。Creo ID 自体の削除は{" "}
									<a
										href="https://anycreative.tech/contact"
										target="_blank"
										rel="noopener noreferrer"
									>
										お問い合わせ窓口
									</a>{" "}
									へご連絡ください。
								</p>
								<Show
									when={confirmDelete()}
									fallback={
										<button
											type="button"
											class="creo-btn"
											data-variant="outline"
											data-testid="delete-account-open"
											disabled={busy()}
											onClick={() => setConfirmDelete(true)}
										>
											削除手続きを開く
										</button>
									}
								>
									<div class="hub-inline-form" data-testid="delete-account-confirm-box">
										<button
											type="button"
											class="creo-btn"
											data-variant="primary"
											data-testid="delete-account-confirm"
											disabled={busy()}
											onClick={() => void deleteAccount()}
										>
											本当に削除する
										</button>
										<button
											type="button"
											class="creo-btn"
											data-variant="outline"
											data-testid="delete-account-cancel"
											disabled={busy()}
											onClick={() => setConfirmDelete(false)}
										>
											キャンセル
										</button>
									</div>
								</Show>
							</section>
						</>
					);
				}}
			</Show>
		</div>
	);
}
