# Architecture Decision Records

> Chronista Hub の設計判断を immutable な artifact として残すログ。

## Why ADR

spec 原典 (`docs/spec/node-tree.kdl`) は「何を作るか (what)」を宣言するが、ADR は「なぜその形にしたか (why)」を残す。 decision 当時の trade-off、 却下案、 前提条件を時系列で辿れるようにして、 将来の reviewer / contributor が context なしに spec の意図を再構築できるようにする。

## Format

Michael Nygard 流の簡略版を採用:

```markdown
# ADR-NNN: <Short Title>

- **Status**: Proposed | Accepted | Superseded by ADR-XXX | Deprecated
- **Date**: YYYY-MM-DD
- **Context**: 何が問題だったか (< 10 行)
- **Decision**: 何を決めたか (結論)
- **Consequences**: 採用による正負の影響
- **References**: 関連 ADR / spec 箇所 / memory ID
```

## Rules

- **Immutable**: 承認された ADR は編集しない。変更したい場合は新 ADR で `Supersedes` する
- **Short**: 1 ADR = 1 decision、 200-500 行以内が目安
- **Linked**: spec 上の該当箇所 + creo-memories の詳細 memory ID を `References` に書く
- **Numbered**: `ADR-NNN-kebab-case-title.md`、 3 桁連番

## Relationship to memories

| レイヤー | 役割 | 場所 |
|---|---|---|
| spec (`docs/spec/node-tree.kdl`) | **what** — 宣言的な型 / API | repo committed |
| ADR (`docs/adr/*`) | **why** — 決定の根拠と却下案 | repo committed |
| memory (creo-memories) | **how / detail** — 議論過程 / drill-down / cross-ref | creo-memories atlas |

ADR は spec ↔ memory の橋。 spec を読んで "なぜ?" と思ったら ADR で short answer を、 さらに深く知りたければ memory で full context を追う。

## Index

ADR 本文の `world-tree.kdl` は v0.3 で改名された現 `docs/spec/node-tree.kdl` を指す（ADR は immutable なので本文は書き換えない）。

| # | Title | Status | Date | Related |
|---|---|---|---|---|
| [ADR-001](./ADR-001-monorepo-strategy.md) | Monorepo strategy | Superseded（純 Rust 単一 workspace へ移行） | 2026-04-25 | — |
| [ADR-002](./ADR-002-creo-id-identity-delegation.md) | Identity delegation to Creo ID (G1) | Accepted | 2026-04-25 | gap G1, G8 |
| [ADR-003](./ADR-003-api-surface-rest-cursor.md) | REST API surface with cursor pagination (G2) | Accepted (target, MVP subset landed in AC-15) | 2026-04-25 | gap G2 |
| [ADR-004](./ADR-004-event-sync-reliability.md) | Event sync reliability (G3) | Accepted | 2026-04-25 | gap G3 |
| [ADR-005](./ADR-005-tombstone-and-gdpr.md) | Soft delete tombstone + GDPR purge (G4) | Accepted | 2026-04-25 | gap G4 |
| [ADR-006](./ADR-006-scope-granularity.md) | Scope granularity — dotted OAuth notation (G5) | Accepted | 2026-04-25 | gap G5 |
| [ADR-007](./ADR-007-dangling-refs-and-vp-actor.md) | Dangling refs resolution + vp-actor (G7) | Accepted | 2026-04-25 | gap G7 |
| [ADR-008](./ADR-008-owner-primary-key-usrid.md) | Owner primary key — `usr_id` (EntId) + handle display (G8) | Accepted | 2026-04-25 | gap G1, G8 |
| [ADR-009](./ADR-009-product-manifest-schema.md) | Product manifest schema (well-known JSON) (G6) | Accepted | 2026-04-25 | gap G6 |
| [ADR-010](./ADR-010-auth-tokens-refresh-revocation.md) | Auth — token refresh, revocation, audience (G9) | Accepted | 2026-04-25 | gap G9 |
| [ADR-011](./ADR-011-spec-versioning-semver.md) | Spec versioning — SemVer with pre-1.0 minor-breaking (G10) | Accepted | 2026-04-25 | gap G10 |
| [ADR-012](./ADR-012-path-canonical-and-subdomain-reserve.md) | Path-based canonical URLs + subdomain reservation (G11) | Accepted | 2026-04-25 | gap G11 |
| [ADR-013](./ADR-013-organization-shared-namespace.md) | Organization / team — shared `@handle` namespace (G12) | Accepted (Phase 1 reserve, Phase 2 impl) | 2026-04-25 | gap G12 |
| [ADR-014](./ADR-014-observability-and-discovery.md) | Observability + Discovery (Phase 1-3 graded) (G13, G14) | Accepted | 2026-04-25 | gap G13, G14 |
| [ADR-015](./ADR-015-ac-15-mvp-api-shape.md) | AC-15 MVP API shape — current state codification | Accepted (Phase 1 current state) | 2026-04-26 | ADR-003 相補 |
| [ADR-016](./ADR-016-server-language-rust-embedded-surrealdb.md) | Hub server を Rust + embedded SurrealDB で実装 (低レイテンシ) | Accepted (DB 節は ADR-022 で superseded) | 2026-06-11 | ADR-001 / repo戦略 |
| [ADR-017](./ADR-017-product-token-opaque.md) | product-token は opaque + DB hash (即時 revoke) | Accepted | 2026-06-12 | ADR-010 Phase 2 |
| [ADR-018](./ADR-018-world-hub-discovery-transport-unison.md) | world↔hub discovery transport — Unison (QUIC) over REST | Accepted | 2026-06-16 | #13, #12, ADR-014/016 |
| [ADR-019](./ADR-019-host-naming-apex-portal-canonical.md) | Host 命名 + apex portal + canonical=`hub.chronista.club/@handle` | Accepted | 2026-06-17 | supersedes ADR-012 canonical / ADR-018 |
| [ADR-020](./ADR-020-federation-wire-creo-optional-layer.md) | 連邦 wire — Creo discovery/relay の optional 層（federation transport doctrine） | Proposed | 2026-06-27 | ADR-018/006/002/019, #12, doc 27 §3.4/§62, doc 28 §5.3/§8 |
| [ADR-021](./ADR-021-node-vocabulary-coordinated-migration.md) | hub 語彙の node 移行 — VP 命名エピックへの協調追随（W2 一斉切替・`nd_` prefix・spec rename） | Accepted | 2026-07-27 | ADR-020/018/011/019, VP v0.56.0 PR #939 |
| [ADR-022](./ADR-022-db-connection-url-remote-surrealdb.md) | DB 接続を URL 化し、本番は remote SurrealDB へ（Studio 直結） | Accepted | 2026-10-06 | supersedes ADR-016 DB 節 |
| [ADR-023](./ADR-023-creo-id-hub-apps-layering.md) | Creo ID / Chronista Hub / 各アプリの分担 — アプリを作るたびにアカウントを増やさない | Accepted | 2026-10-08 | supersedes ADR-002 の handle claim 部分 / ADR-008/009/010/013/019/020 |
| [ADR-024](./ADR-024-organization-publisher-readable-url.md) | 名義（人と団体）と読める公開 URL — 会社の handle で公開物を出す | Accepted | 2026-10-14 | ADR-002/008/012/013/019/023 |
