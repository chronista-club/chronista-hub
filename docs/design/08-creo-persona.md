# 08. CreoPersona の実装

> **Status**: Active
> **What**: [spec 06](../spec/06-creo-persona.md)
> **対象**: `migrations/018_user_persona.surql`, `crates/chronista-hub-server/src/{persona.rs,storage/persona.rs,front_door.rs,unison_server.rs,hub_protocol.kdl,settings.rs,app.rs}`, `apps/hub-web/src/{persona/,components/PersonaPage.tsx,components/SettingsPage.tsx}`

## 全体

```mermaid
flowchart LR
  W["/persona (hub-web)"] -- "account.Get/Set/DeletePersona" --> ACC[account channel]
  G[Guest / 誰でも] -- "frontdoor.GetFrontDoor" --> FD[frontdoor channel]
  ACC -- "validate_persona (純粋)" --> V[persona.rs]
  ACC --> S[(SurrealDB: user_persona)]
  FD -- "get_persona (再検証)" --> S
```

## 検証（`crates/chronista-hub-server/src/persona.rs`）

DB にもネットワークにも触れない純粋関数 `validate_persona(&Value) -> Result<Value, PersonaError>`。

1. **大きさを先に測る**: payload は Unison が JSON として読み終えている。その値を compact に直列化した
   `serde_json::to_vec(raw).len() > 16384` なら、キーと値域の検査をせずに拒否する。正しい persona は 2 KiB にも満たないので、
   実質は未知キーで膨らませた入力の門。
2. **各階層で許可キーの表と照合**（`Obj::open`）。未知キーは `"{path}.{key} is unknown"`。
3. 値域は creo-character の `validatePersona` / `MOTION_FIELD_RULES` と同じ表を Rust に写す（`MOTION_RULES`）。
   名前は trim の**前に**禁止文字（`is_forbidden_name_char`: Cc・BOM・U+2028/2029・bidi 制御）を拒む。Rust の `str::trim` と
   JS の `trim` は BOM・NEL の扱いが違うので、そこで割れる文字を先に落として Hub と hub-web の判定を一致させる。
   trim 後は「空白か `is_invisible_name_char`（ゼロ幅・不可視の書式文字と、空白に見える U+2800）だけ」なら拒む（mako 裁定 2026-12-22）。
   空白は Rust の `char::is_whitespace` と JS の `\s` で数え、両者の差（NEL・BOM）は前段の禁止文字で既に落ちている。
4. 問題は全部集めて返す（`PersonaError.errors`、`Display` は `invalid persona: a; b`）。
5. 通ったら **既知キーだけで組み直した値** を返す（`name` は trim、`typeId` 省略は `creo-cloud`）。この値は不動点:
   `validate_persona(validate_persona(x)?) == validate_persona(x)`（テスト `normalized_output_is_a_fixed_point`）。

NaN / Infinity は JSON の文法に無く、`serde_json` は `1e400` も拒むので、Unison の JSON payload からは届かない
（テスト `nan_and_infinity_cannot_arrive_through_json`）。

## 保存（migration 018、`storage/persona.rs`）

```text
user_persona  record id = type::record('user_persona', usr_id)
  usr_id        string            (UNIQUE)
  persona_json  string            正規化済み JSON。string::len 2..=16384 を ASSERT
  updated_at    datetime
```

- **`user` 行に列を足さない理由**: `user` は handle の claim / 改名 / 取り置きの UPSERT が集まる行。16 KiB の塊を相乗りさせると、
  その経路の書き込みが毎回重くなり、`SCHEMAFULL` の ASSERT（`handle_reserve.new_handle` 等）と同じ行で競る。削除も行ごとで済む。
- **JSON 文字列で持つ理由**: SurrealDB の数値型変換（int / float / decimal）を通さず、保存した形のまま返す。中を DB で検索する要件は無い。
- **小数は送られた 64bit 値のまま**: workspace の `serde_json` は `float_roundtrip` を有効にしている（既定の高速パーサーは
  約 9% の JS の double を 1 ULP ずらす）。`SetPersona` の応答・保存・`GetPersona`・公開玄関が同じ値になる
  （テスト `decimals_round_trip_exactly_through_text`）。
- 読み出し（`get_persona`）は `persona::parse_stored` で **再検証**し、通らなければ `None`（warn ログ）。手での書き換えや将来の
  契約変更で壊れた行が、公開玄関へ素通りしない。
- `set_persona` は `UPSERT`（1 人 1 行を丸ごと置き換え）、`delete_persona` は `DELETE … RETURN BEFORE` で消したかを返す。

## Unison（protocol 0.13.0）

| channel | request | 認可 | 実装 |
|---|---|---|---|
| `account` | `GetPersona` | 本人 | `storage.get_persona(me)` |
| `account` | `SetPersona { persona }` | 本人 | `validate_persona` → `storage.set_persona` |
| `account` | `DeletePersona` | 本人 | `storage.delete_persona` |
| `frontdoor` | `GetFrontDoor` | 誰でも | `FrontDoorView.persona` に `get_persona(名義の usr_id)`（人のときだけ。団体は読まずに `None`）。キーは常に出す |

`account` は既存どおり接続の principal から `usr_id` を引くだけで、payload に相手を指定する手段が無い（他人の分を読み書きできない）。
`AccountRequest` は `deny_unknown_fields` のまま `persona: Option<Value>` を足した。

## Web の受け皿（`apps/hub-web`）

```text
src/persona/model.ts           型・既定値・sanitizePersona（Hub と同じ値域の写し）・?p= の encode/decode
src/persona/PersonaEditorSlot  ★差し替え境界★ props = { value, onChange } → <CreoCharacterEditor value onChange />
src/components/PersonaPage     Unison 結線・URL 追従・JSON/URL コピー・保存/クリア・ログイン導線
src/components/FrontDoorPage   persona が在れば <CreoCharacterStage interactive />（null・壊れた値は枠ごと出さない）
```

- サーバーは `GET /persona`（`settings::persona`）で同じシェルを返す。`HUB_CLIENT_ID` 未設定でも 200（`auth: null` → 保存ボタンだけ出ない）。
- 編集のたびに通る下書きだけ `history.replaceState` で `?p=` に書く。ログインは `returnTo = pathname + search` で、
  Creo ID から戻ると同じ下書きが開く。
- Hub の `GetPersona` は「触っていない下書き」だけを上書きする（`?p=` で来た下書きは Hub の値で消さない）。
- **`@chronista-club/creo-character@^0.1.0`（npm 公開版）**: `PersonaEditorSlot` は `<CreoCharacterEditor value onChange />` だけを持つ。
  `syncUrlParam` と `onSave` は渡さない（URL の `?p=` と Unison 保存は `PersonaPage` が持つ。二重に `replaceState` しない）。
  エディタは制御コンポーネントとして使い、`onChange` の値を `fitNameForHub` に通してから上に渡す（v0.1.0 の名前の丸め
  — UTF-16 単位の `slice(0, 64)` と `style.name` 非追従 — の穴埋め。v0.1.1 で直れば素通しになる）。
- 空欄の名前はエディタ自身が `style.name`・型の既定名に戻すので、保存できない下書きの代表は「見えない名前」になる。
- CSS は `scripts/build.mjs` が `node_modules/@chronista-club/creo-character/dist/styles.css` を app CSS に連結する（`style-src 'self'`）。
  JS は three.js ごと 1 本の `app.<hash>.js` に入る（約 770 KB、minify 済み）。`/` 以外の画面でも同じ 1 本を読むので、
  重さが問題になったら `persona` / `frontdoor` だけ動的 import に分ける（manifest を複数ファイルに広げる別 PR）。
- `/@{handle}` は `frontDoor.persona` を `sanitizePersona` に通してから `<CreoCharacterStage>` に渡す。WebGL が無い環境
  （happy-dom を含む）では Stage が `data-renderer="svg"` に落ちる。

## テスト

| 層 | どこ | 何を |
|---|---|---|
| Small | `persona.rs` の unit（22） | 境界値・不正値・未知キー・禁止文字・見えない名前（fixture と全コードポイント突き合わせ）・16 KiB・不動点・再検証・小数の往復 |
| Small | `front_door.rs` の unit | 8 通りのトグルで `persona` キーが常に在る |
| Small | `apps/hub-web/tests/persona.test.ts` | `sanitizePersona`・見えない名前（同じ fixture と全コードポイント突き合わせ）・`fitNameForHub`・`?p=` が creo-character と互換 |
| Medium | `tests/persona.rs` | 実 Unison × 実 DB: 本人だけ・拒否時に保存しない・玄関に載る・削除の冪等・壊れた行は null |
| Medium | `tests/web_shell.rs` | `/persona` のシェル・CSP・script は 2 個だけ・設定無しでも 200 |
| Medium | `apps/hub-web/tests/dom/persona.suite.tsx` | `<CreoCharacterEditor />` での未ログイン編集と URL 持ち帰り、保存/クリア、`/settings` の導線、inline style なし・SVG フォールバック、名前の code point 丸めと `style.name` 同期、見えない名前で保存不可 |
| Medium | `apps/hub-web/tests/dom/front-door.suite.tsx` | `/@{handle}` の Stage（persona 在り）と、null・欠落・壊れた値で枠を出さないこと |

`tests/persona.rs` は `scripts/test-db-compat.sh` にも入れ、SurrealDB 3.3.4 / 4.0.0 の両方で回す。
