# AGENTS.md — chronista-hub

この repo で作業する agent / 人の正本。書くのは「検証コマンド」と「コードからは読み取れない判断軸・壊すと被害が大きい境界」だけ。構造・API・フィールドは実コードと [`docs/`](docs/spec/README.md) が正本なので、ここには再記述しない。

## 何を作っているか

`hub.chronista.club` — Node Tree メタレジストリ、`/start`・`/settings`・`/@{handle}` の公開案内、VP の Unison（QUIC）federation / relay を担う単一の Rust バイナリ（`crates/chronista-hub-server`）。DB は SurrealDB SDK 4（本番は remote `ws://`、手元は embedded SurrealKV — ADR-022）。

決定の Why は [`docs/adr/`](docs/adr/README.md)、spec は `docs/spec/node-tree.kdl`。

## 検証コマンド

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked --workspace
bash scripts/e2e.sh        # 再起動をまたぐ永続化 E2E
bash scripts/health.sh     # <1 秒: 常駐指示書のサイズと参照切れの自己診断
```

DB / コンテナに触れたら追加で:

```bash
bash scripts/test-db-compat.sh   # SurrealDB 3.3.4 / 4.0.0 の使い捨て DB で互換検証
bash scripts/smoke-image.sh      # 配布 image を新規 DB で起動し再起動後の永続化まで確認
```

build には `protoc`・`clang`・`bun` が要る（`README.md` 参照）。Web 面は `cd apps/hub-web && bun run typecheck && bun test && bun run build`。

## 壊してはいけない境界

- **`quic_probe` は現役の死活監視。** `crates/chronista-hub-server/examples/quic_probe.rs` は `Dockerfile` で `/usr/local/bin/quic_probe` として本番 image に同梱され、`.fleetflow/chronista-hub-live-quic-probe.service` が呼ぶ。example だからと削除・改名しない。
- **migration は forward-only・冪等。** `migrations/*.surql` の既存ファイルは改変せず、変更は新しい番号で足す。
- **`handle_reserve` の `new_handle` は書き続ける。** Rust 側で読まなくても、`SCHEMAFULL` の `ASSERT $value != NONE` と旧版への downgrade 互換のために UPSERT が必ず書く。
- **`VP_NODE_REST_GUARD` は旧 `'vp-world'` を含めたまま。** 外すと、未認証 REST から非 public な VP endpoint が漏れる。
- **`STUB_AUTH_ALLOWED` / `STUB_APP_TOKEN_ALLOWED` はローカル・E2E・scratch 専用。** 本番は default `false`（fail-closed）のまま。
- **Web 面（`/`・`/start`・`/settings`・`/@{handle}`）は inline script を持たない。** 実行する JS / CSS は同一オリジンの `/assets/app.<hash>.*` だけで、CSP は `script-src 'self'`（`crates/chronista-hub-server/src/web.rs`）。ページの材料は `<script id="hub-cfg" type="application/json">` に置き、`</script>` 脱出を防ぐため `<` を `\u003c` に逃がす。`'unsafe-inline'` を足さない。

## 進め方

- **trunk は `nightly`。** `main` はリリース専用。ブランチは `branch-step`（`wip/<slug>` → `review/<slug>`）で進め、PR は `nightly` へ。
- **Issue・裁定の SSOT は creo-memories**（Atlas: `chronista-hub`）。Linear は過去の参照のみ。
- **Prose Last。** 得た知見は、散文を足す前に型・lint・短い契約テスト・`scripts/health.sh` へ戻せないかを先に考える。この file を育てるのは最後の手段。
- **ADR は immutable。** `docs/adr/ADR-*.md` の本文は書き換えない。変えたい決定は新しい ADR で supersede し、索引（`docs/adr/README.md`）の Status を更新する。
- spec と実装がずれたら、同じ PR で `docs/spec/node-tree.kdl` と `docs/spec/CHANGELOG.md` を更新する。
