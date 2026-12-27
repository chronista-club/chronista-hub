# Chronista Hub — Spec

## 何

Chronista Hub（`hub.chronista.club`）の **Node Tree** — identity + stateful resource meta-registry — を KDL で spec 化したもの。 Creo ID / 各 Chronista product (Memories / VP / CPLP / FleetStage / GFP) が共通で参照する契約。

> v0.3 (2026-07-27) で **World Tree → Node Tree** に改名 ([ADR-021](../adr/ADR-021-node-vocabulary-coordinated-migration.md) — VP v0.56.0 の World 3 義分解に協調追随)。 旧版 snapshot と migration guide は git 履歴を参照。

## ファイル

| file | 内容 |
|---|---|
| [`node-tree.kdl`](./node-tree.kdl) | meta / path schema / resource shape / sync / auth / products / resource-types / implementation binding |
| [`CHANGELOG.md`](./CHANGELOG.md) | spec の版ごとの変更（SemVer、 pre-1.0 minor-breaking — ADR-011） |
| [`01-presence-and-audience.md`](./01-presence-and-audience.md) | Presence（揮発する在席カード）と `shared` の audience（What & Why）。How は [design 01](../design/01-presence-hub.md) |
| [`02-rooms-and-mailbox.md`](./02-rooms-and-mailbox.md) | Organization / Room と永続郵便受けの段階的契約。How は [design 02](../design/02-rooms-and-orgs.md) / [design 03](../design/03-room-mailbox.md)、SDK は [guide 02](../guide/02-rooms-and-mailbox-sdk.md) |
| [`03-unison-lobby.md`](./03-unison-lobby.md) | ロビーアプリの Hub 通信を Unison 1 本にする契約（protocol 0.10.0 の `account` / `rooms` 管理 RPC、`chronista-hub-lobby-core`、デスクトップ GUI `apps/lobby-desktop`、iOS / visionOS アプリ `apps/lobby-apple`）。How は [design 04](../design/04-unison-lobby-core.md) / [design 05](../design/05-lobby-desktop.md) / [design 06](../design/06-lobby-apple.md)、使い方は [guide 03](../guide/03-lobby-core.md) / [guide 04](../guide/04-lobby-desktop.md) / [guide 05](../guide/05-lobby-apple.md) |
| [`04-public-front-door.md`](./04-public-front-door.md) | 公開玄関 `/@{handle}`（2 枚看板 `@anycreative` / `@chronista-club`）: 表示トグル、公開 Room の二択、Follow、1 対 1 窓口、導出 Activity Stream（protocol 0.11.0、migration 017）。How は [design 07](../design/07-public-front-door.md)、使い方は [guide 06](../guide/06-front-door-sdk.md) |
| [`05-hub-web.md`](./05-hub-web.md) | Hub の Web 面（`/`・`/start`・`/settings`・`/@{handle}`）を Creo UI で。ブラウザ ⇄ Hub は Unison だけ（`/unison` WebSocket Mux / WebTransport）、同一オリジン資産と CSP `script-src 'self'`、protocol 0.12.0 の `account` 追加 |
| [`06-creo-persona.md`](./06-creo-persona.md) | `@handle` に紐づく CreoPersona v1（Creo キャラクターのレシピ）の保存・配信と `/persona` 受け皿。3 repo（`modeling-factory` × `creo-ui/packages/character` × Hub）の境界、fail-closed の契約（protocol 0.13.0、migration 018）。How は [design 08](../design/08-creo-persona.md) |
| [`07-fields.md`](./07-fields.md) | Field（`@handle~slug`）の永続台帳・LIVE セッション点灯（案 B：明示作成のみ、60s grace）・入場認可と短命 EdDSA `join_token` / JWKS 公開鍵配布（protocol 0.17.0、migration 020）。How は [design 09](../design/09-fields.md)、使い方は [guide 07](../guide/07-fields-sdk.md) |

## 実装との関係

spec は人が読む契約で、 codegen はしない。 実装は手書きの Rust サーバー（`crates/chronista-hub-server`）と forward-only な SurrealQL migration（`migrations/`）が担う。 spec と実装がずれたら、 実装側の変更と同じ PR で spec と CHANGELOG を更新する。

## 主要決定

- **domain**: `hub.chronista.club`（canonical = `hub.chronista.club/@handle`、 ADR-019）。 Creo ID は認証専任（ADR-002 / ADR-023）
- **URL path**: `/@{handle}/{product-slug}/{resource-type}/{id}`
- **reserved slugs**: `identity` / `apps` / `node` / `world` (v0.3 以降 legacy 予約) / `.well-known`
- **ownership model**: index-only（products DB が primary、 Hub は navigation cache）
- **sync**: event-sourced（products が events を publish）

## Spec 原則

1. **KDL native** — JSON Schema 参照無し、 payload は nested `field` block
2. **Versioned** — `meta { version "..." }` + API path `/v1/`
3. **Evolvable** — field 追加は backwards compat、 breaking 変更は version bump（ADR-011）

決定の Why は [`docs/adr/`](../adr/README.md)、 議論の経緯は creo-memories（Atlas: `chronista-hub`）。
