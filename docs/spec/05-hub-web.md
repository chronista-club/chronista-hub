# spec 05 — Hub の Web 面（Creo UI × 単一バイナリ × ブラウザ 100% Unison）

関連: `mem_1Ci23Fpwx2Mv5W1ZM6PRsH`（S3）、裁定 `mem_1Ci14EPqvUrKMEhcipJrEh`、[spec 04](./04-public-front-door.md)（公開玄関のサーバー核）。

## What

`hub.chronista.club` の Web 面 — `/`・`/remote`・`/start`・`/settings`・`/@{handle}`（`#{room_slug}` 付き）— を
1 つの SolidJS 2 + `@chronista-club/creo-ui` アプリ（`apps/hub-web`、Principal Layout `CUEdgeShell` / `CUPageShell` / `CUButton` 基盤）で出し、`chronista-hub-server` 単一バイナリから配る。

- **ブラウザ ⇄ Hub は Unison だけ。** 画面のデータは `frontdoor` / `rooms` / `account` / `presence` チャネルから取る。
  REST `/v1/*` と SSE は画面から呼ばない。HTTP で話すのは Creo ID の `/authorize`（遷移）と `/oauth/token`（PKCE の code 交換）だけ。
- **Principal Layout (`CUEdgeShell`) と `/remote` エンドポイント規約。**
  - `upEdge`: `Chronista Hub` + Unison 接続ステータス + **Creo Apps ダイレクトセレクト**（全ページ共通で `hub-cfg.apps` を注入し、選択で各アプリの WebUI 用 `/remote` エンドポイント `${homeUrl}/remote` へダイレクト遷移）+ 設定 + ログイン/`@handle`。
  - `downEdge`: 右端にテーマ切替（Phosphor `palette` + `スタイル · モード`、例 `Old School · System`）。タップで上向きのポップオーバーを開き、外観モード（システム / ライト / ダーク）と 6 スタイルを選ぶ。保存値は `{family}-{mode}`（localStorage `hub.theme`、既定 `oldschool-dark`）、`<html data-theme>` には解決済みの `{family}-{light|dark}` を置き、`システム` は `prefers-color-scheme` の変化に追従する。部品はロビーデスクトップと共有（`apps/lobby-desktop/ui/src/components/ThemeMenu.tsx`）。
  - `/` および `/remote`（`center` 1st View）: 未ログイン時は Public Hub の団体・Room・Activity 情報を出さず、**Hub 自体の稼働・Unison 接続ステータス + Creo ID ログイン**に徹する。ログイン済み時は**自分の Hub の状態**（`@handle`・在席ステータス・参加中 Room・フォロー中）を `center` に出す。`GET /remote` は `Accept` ヘッダに依らず常にこの Web シェルを返す Hub 自身の WebUI 用エンドポイント。
- **入口は 2 つ、中身は 1 つ。** `GET /unison`（WebSocket Mux、subprotocol `unison-mux.v1`）と、設定時は WebTransport。
  どちらも raw QUIC と同じ `ProtocolServer` に合流する（チャネル・認可・接続単位の状態は入口に依らない）。
  ブラウザは WebTransport の URL があれば先に試し、無ければ / 失敗すれば `wss://<host>/unison` へ落ちる。
- **シェルは SSR の中身を持つ。** どのページも同じ HTML シェルで、JS 無しでも読める中身（名義・紹介・公開物・アプリ一覧）、
  `<title>` と OGP、ページの材料（`<script id="hub-cfg" type="application/json">`、`<` は `\u003c`）を持つ。
- **実行する JS / CSS は同一オリジンの `/assets/app.<hash>.{js,css}` だけ。** CSP は `script-src 'self'`（inline script なし）、
  `connect-src` は `'self'`・公開 URL の `wss://`・Creo ID・WebTransport の origin。資産はビルド時に埋め込み、immutable で返す。
- **既存の HTTP 契約は変えない。** `/@{handle}/{slug}` の 302、大文字・末尾スラッシュ・旧 handle の 301（`no-store`）、
  予約名・未知の handle の 404（同じシェルの「見つかりません」）、`/start?iss=<知らない発行元>` の 400、
  `HUB_CLIENT_ID` 未設定の `/settings` は 503。`/` は `Accept: text/html` のときだけ Web、それ以外は従来の `{ service, version }`。
- **`/settings` を Unison だけで賄うため、protocol 0.12.0 で `account` を足す:** `ChangeHandle`（初回 claim と改名、
  `PUT /v1/me/handle` と同じ規則）、`ListPublishers`（使える名義と公開 URL）。

## Why

- 正面玄関（2 枚看板）を「誰でも開ける Web」で見せつつ、通信の形をネイティブアプリ（ロビー）と揃える。REST と Unison の
  二重実装をやめ、認可・公開 Room の Guest 読取・revoked の規則をサーバー 1 か所に置く。
- WebTransport を持たないブラウザ（iOS Safari）や UDP を通さない網でも同じ Unison で動くよう、WebSocket Mux を入口に足す。
- inline script の sha256 を CSP に書く方式は、JS を変えるたびに hash がずれる事故が起きる。同一オリジン配信なら `'self'` で足り、キャッシュも効く。
- 検索エンジン・リンクプレビュー・JS 無効の読者にも、名義と公開物は SSR で読める。

## 境界（壊さない）

- 平文 `ws://` は loopback だけ（SDK 側の規則）。本番は https ページから `wss://`。
- WebSocket Mux は自分で ping を打たないので、axum 側で 20 秒ごとの Ping と 60 秒無通信の切断を入れる。
- ログイン前に押した Follow / 声をかける / 参加 は `sessionStorage` に控え、Creo ID から戻った同じ玄関で 1 回だけ実行する。
  戻り先（`returnTo`）は同一オリジンの path だけ。
