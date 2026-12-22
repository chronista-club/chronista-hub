# spec 06 — CreoPersona（@handle に紐づくキャラクター）

関連: Action `mem_1ChqJ1Jg7SrShK94jh4Tf3`、共通契約 v1 の正本 `mem_1CiExojnWA9R9RJ65vCAfL`、8 原則 `mem_1CfcsxDHYBxDWyiWbseZ3j`、
設計 `mem_1CfcthaSiHjWhjr8JCBZ5f`。How は [design 08](../design/08-creo-persona.md)。

## What

ユーザーは自分の `@handle`（`usr_id`）に **CreoPersona v1** — Creo キャラクターのレシピ（型・色・顔・気質・seed）— を 1 つ持てる。
Hub はそれを保存し、Unison で配る。描画はしない（描画は `@chronista-club/creo-character`）。

- **保存・読み出しは本人だけ。** Unison `account` チャネル（protocol `0.13.0`）:
  - `GetPersona` → `{ persona }`（未設定は `null`）
  - `SetPersona { persona }` → `{ persona }`（検証して正規化した値。前の値は丸ごと置き換え）
  - `DeletePersona` → `{ removed, persona: null }`（冪等）
- **公開玄関に載る。** `frontdoor.GetFrontDoor` の応答は `persona` を常に持つ（未設定・団体は `null`）。玄関のトグルとは独立。
  保存した時点で、未ログインを含む誰からも見える。Web の `/@{handle}` は `persona` が在れば `<CreoCharacterStage interactive />`
  （`@chronista-club/creo-character/solid`。WebGL が無ければ SVG、`prefers-reduced-motion` で動きを止める）で立たせ、`null` なら枠ごと出さない。
- **Web の受け皿 `/persona`。** 未ログインでも編集・JSON コピー・URL（`?p=`）での持ち帰りができ、ログインすると Hub に保存・クリアできる。
  `/settings` から導線がある。編集 UI は差し替え境界 1 ファイル（`PersonaEditorSlot`）に閉じ、中身は
  `@chronista-club/creo-character@^0.1.0` の `<CreoCharacterEditor />`（4 種カタログ `creo-cloud` / `creo-cat` / `creo-mochi` / `creo-star`）。

### 3 repo の境界

```mermaid
flowchart LR
  MF["modeling-factory<br/>(Rust CLI)"] -- "character-catalog.v1.json<br/>(CharacterType)" --> CC["creo-ui/packages/character<br/>@chronista-club/creo-character"]
  CC -- "CreoPersona v1<br/>(描画・編集)" --> Apps["Creo Apps / Hub Web"]
  Apps -- "account.SetPersona" --> HUB["chronista-hub<br/>(保存・配信の正本)"]
  HUB -- "account.GetPersona<br/>frontdoor.GetFrontDoor.persona" --> Apps
```

| repo | 持つもの | 持たないもの |
|---|---|---|
| `modeling-factory` | `CharacterType` の宣言と量産（`character-catalog.v1.json`、USD） | ユーザーごとの値 |
| `creo-ui/packages/character` | `CharacterType` を受けて描く runtime・エディタ部品・`validatePersona` | 保存 |
| `chronista-hub` | `@handle` ごとの `CreoPersona` v1 の保存・検証・配信、`/persona` の受け皿 | 描画（`CharacterType` の中身も知らない） |

### `CharacterType`（参照のみ）

`typeId`（`^[a-z0-9][a-z0-9-]{0,31}$`）で参照する。Hub は形だけを確かめ、カタログに在るかは問わない
（カタログは `modeling-factory` / `creo-character` 側で増える。未知の `typeId` は描画側が既定型にフォールバックする）。

### `CreoPersona` v1 の契約（Hub は fail-closed）

| キー | 規則 |
|---|---|
| `schemaVersion` | 必須、`1` |
| `typeId` | `^[a-z0-9][a-z0-9-]{0,31}$`。省略時 `"creo-cloud"` |
| `name` | 文字列。**trim の前に**禁止文字（Cc・BOM U+FEFF・U+2028/2029・bidi 制御 U+202A..202E / U+2066..2069）を含めば拒否。trim 後 1..=64 文字（Unicode scalar value）。trim して保存。ZWJ は可。**ゼロ幅・不可視の書式文字と空白だけの名前は拒否**（下記） |
| `style` | `CUStyle`: `cloud.{body,face,back}` / `eye.{iris,pupil}` / `mouth.color` / `cheek.color` / `accent?` は `#RRGGBB`。`eye.size` / `eye.pupilSize` / `mouth.size` は `(0, 5]`、`eye.highlightOpacity` / `cheek.opacity` は `[0, 1]`、`mouth.style` は `smile \| cat \| line \| dot`、`scale` は `(0, 50]`、`name?` は `name` と同じ規則 |
| `temperament` | `{ kimochi, tension, natsuki }`、各 `[0, 1]` |
| `motion` | 省略可。creo-character の `CreoMotion` の既知グループ・既知フィールドだけ、各値域内 |
| `seed` | 整数 `0..=4294967295` |
| 全体 | 受け取った JSON を読んだ値を compact に直列化して 16384 バイト以下。**未知のキーはどの階層でも拒否**。NaN / Infinity は JSON に載らない。小数は送られた 64bit 値のまま保存・返却する |

値域（色・大きさ・不透明度・`scale`・`mouth.style`・`temperament`・`seed`・`motion` の表）は `@chronista-club/creo-character` の
`validatePersona` と同じ。不正は全項目を `{ error: "invalid persona: a; b; …" }` で返し、何も保存しない。

#### 見えない名前の禁止（mako 裁定 2026-12-22）

ゼロ幅・不可視の書式文字（`is_invisible_name_char`）と空白だけでできた名前は、`name` / `style.name` とも
`"{path} must contain a visible character"` で拒否する（集合の正本は `crates/chronista-hub-server/tests/fixtures/invisible-name-chars.json`。
Hub と Web のテストが全コードポイントでこれと突き合わせる）。混ざるだけなら通す（ZWJ 合字の絵文字 👨‍👩‍👧、異体字セレクタ付きの ❤️、
`Cre\u200bo` など）。対象の集合:

| 範囲 | 何 |
|---|---|
| U+00AD | SOFT HYPHEN |
| U+034F | COMBINING GRAPHEME JOINER |
| U+061C | ARABIC LETTER MARK |
| U+115F, U+1160, U+3164, U+FFA0 | ハングルの埋め字 |
| U+17B4, U+17B5 | クメールの不可視母音 |
| U+180B..=U+180F | モンゴルの異体字セレクタ・MONGOLIAN VOWEL SEPARATOR |
| U+200B..=U+200F | ZWSP・ZWNJ・ZWJ・LRM・RLM |
| U+2060..=U+2064 | WORD JOINER・不可視の演算子 |
| U+206A..=U+206F | 廃止された書式制御 |
| U+2800 | BRAILLE PATTERN BLANK（書式文字ではないが空白に見え、「透明な名前」に使われる。mako 裁定 2026-12-22） |
| U+FE00..=U+FE0F, U+E0100..=U+E01EF | 異体字セレクタ |
| U+FFF9..=U+FFFB | 行間注釈の書式制御 |
| U+13430..=U+1343F | エジプト聖刻文字の書式制御 |
| U+1BCA0..=U+1BCA3 | 速記の書式制御 |
| U+1D173..=U+1D17A | 楽譜の書式制御 |
| U+E0000..=U+E007F | タグ文字 |

BOM（U+FEFF）・bidi 制御は上の禁止文字として、混ざるだけで拒否する。Web（`apps/hub-web/src/persona/model.ts`）も同じ集合で先に判定する。

creo-character（0.1.0）との違い。どれも Hub の方が厳しく、Hub が受けたものは creo-character も受ける:

| 項目 | creo-character | Hub |
|---|---|---|
| 未知のキー | 無視（`normalizePersona` が落とす） | 拒否 |
| `schemaVersion` / `typeId` の省略 | 可 | `schemaVersion` は必須、`typeId` は省略可 |
| `name` が 64 文字超 | `validatePersona` は通し、`normalizePersona` が 64 に切る | 拒否 |
| `style.name` | 長さ・文字を見ない | `name` と同じ規則 |
| 名前の禁止文字 | 見ない（JS の `trim` は BOM を落とす） | trim 前に拒否（上表） |
| 孤立サロゲート | `name.slice(0, 64)` が絵文字を割ると生じうる | JSON として読めず拒否 |
| 見えない名前 | 見ない | 拒否（上記） |

`style.name` と孤立サロゲートの行は creo-character 側で揃えてもらう（`style.name` の 64 文字丸めと、`name` の切り詰めを code point 単位に。
`v0.1.1` 予定）。それまでは hub-web の `PersonaEditorSlot` が、エディタから受けた値を `fitNameForHub`（孤立サロゲートを落とし、
code point で 64 に切り、`style.name` を `name` に揃える）に通してから `PersonaPage` に渡し、`PersonaPage` も保存・URL・JSON に出す前に（通る下書きは）
同じ関数を通す（エディタを通っていない `?p=` や Hub から読んだ下書きも揃う）。Hub の Web から保存する persona では
`style.name` は常に `name` と同じ（別の `style.name` を持たせる UI は無い。API で直接送る分には従来どおり別の値を置ける）。

### URL での持ち帰り

`/persona?p=<base64url>`。中身は正規化済み persona の UTF-8 JSON を padding 無しの base64url にしたもの
（creo-character の `encodePersonaParam` / `decodePersonaParam` と互換）。最初に見せるのは `?p=` > Hub に保存済み > 既定。

## Why

- **キャラクター自体はどこでも再現できるように、名義と保存だけを Hub に置く**（mako 裁定「hub での使用を第一に想定してるけど、
  creo-ui ベースで、character 自体はどこでも再現可能にしたい」）。Hub が描画を持つと、アプリごとに描き方が割れる。
- **fail-closed**: Hub に入った値は全アプリと公開玄関にそのまま流れる。未知のキーを素通しすると、後から足すキーの意味が
  古いクライアントの残骸と衝突する。拒否しておけば、キーを足すときは `schemaVersion` を上げれば済む。
- **未ログインでも作れる**: キャラクターを作る体験をログインの前に置く。持ち帰った URL はログイン後もそのまま保存に使える。

## 境界（壊さない）

- 他人の persona を書く手段は無い（`account` は認証した本人だけ。団体の persona は無い）。
- 公開玄関の `persona` は検証済みの値だけ。DB の行が壊れていたら（手での書き換え等）`null` を返す。
- `/persona` と `/@{handle}` は inline script / inline style を持たない（CSP `script-src 'self'; style-src 'self'`）。
  creo-character の CSS は `dist/styles.css` を app CSS に連結して同一オリジンで配る。`style=` 属性は使わない
  （creo-character 0.1.0 は自前の canvas を three.js に渡し、`setSize(w, h, false)` で寸法を変えるので、canvas にも `style` は書かれない）。
