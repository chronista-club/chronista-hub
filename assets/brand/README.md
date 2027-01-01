# Chronista Hub ブランドアイコン（案 M3: Metaball Tetrahedron）

中心のゴールド Hub コアと、3D 正四面体の 4 頂点ノード（アンバー・スカイ・ティール・セージ）を、オフホワイト（`#fffbf5`）の $C^2$ Smooth-Min メタボール一体フレームで有機的に結ぶ図案（`mem_1CiQS6T5L4XQtXg12CjUXJ`）。

## 正本は `source.svg` ひとつ

- `source.svg` — 1024×1024、角丸 `rx=229` の背景（ウォームダークのグラデーション + ゴールド/セージの放射光）に、256 viewBox の `<g id="hub-mark">` を `(96, 96)` へ 832 で配置したもの。
- 色と図形を変えるときは **`source.svg` だけ** を編集し、`python3 scripts/brand_assets.py` で全プラットフォームの生成物を作り直してコミットする。生成物を手で編集しない。
- 生成には `resvg`（`brew install resvg`）と Python 標準ライブラリだけを使う。生成物はコミット済みなので、resvg の無い CI（Windows / Linux / Docker）はスクリプトを走らせずにビルドできる。

```bash
python3 scripts/brand_assets.py           # 生成（変化した file だけ書く）
python3 scripts/brand_assets.py --check   # コミット済みとの差（DRIFT）を報告して非ゼロで終わる
```

`--check` は `manifest.json` の `renderer`（resvg の版）だけが違い、生成物が 1 byte も違わない場合は drift と見なさない。

## 生成物

| 出力 | 用途 | 形 |
|---|---|---|
| `generated/app-icon.svg` / `app-icon.png` | 汎用（1024） | 角丸 `rx=229` |
| `generated/mark.svg` | ロゴマーク単体 | 256 viewBox、背景なしの `hub-mark` |
| `generated/favicon.png` | Web `<link rel="icon">`（32） | 角丸 |
| `generated/apple-touch-icon.png` | Web `<link rel="apple-touch-icon">`（180） | 角丸 |
| `generated/manifest.json` | 全生成物の sha256・source の sha256・resvg の版 | — |
| `apps/lobby-apple/.../AppIcon.appiconset/icon_1024x1024.png` | iOS（App Store Connect / TestFlight） | **角丸なしのフルブリード・alpha チャネル無し（RGB）** |
| `apps/lobby-desktop/native/assets/icon-macos.png` | macOS 実行時 Dock / `Cmd+Tab` | 1024 透明キャンバスの `(100, 100)` に 824 |
| `apps/lobby-desktop/native/assets/AppIcon.icns` | macOS `.app`（`scripts/build-macos-app.sh`） | `icon-macos` の 16〜1024 を PNG エントリで格納 |
| `apps/lobby-desktop/native/assets/icon.ico` | Windows（インストーラ・exe リソース用） | 16/24/32/48/64/128/256 の PNG エントリ |
| `apps/lobby-desktop/native/assets/icon-window-64.png` | Windows ウィンドウアイコン | 64、角丸 |
| `apps/site/public/favicon-64.png` / `icon-256.png` | 製品ポータル `hub.anycreative.tech`（favicon / Hero・OGP） | 64 / 256、角丸 |

## プラットフォームごとの理由

- **iOS は角丸を描かない。** OS がマスクするので、角丸と透明の余白があると二重に丸まり、透過チャネルがあると App Store Connect で弾かれることがある。resvg の出力は常に RGBA なので、全 pixel が不透明であることを確かめてから RGB の PNG に書き直す（不透明でなければ生成が止まる）。
- **macOS は一回り小さく描く。** Big Sur 以降の Dock アイコンは 1024 グリッドの中に 824 の本体 + 影の余白を取る。Vantage Point（`docs/design/74-brand-identity.md`）と同じ比率。
- **ICNS / ICO は PNG エントリだけで組む。** `iconutil` や画像ライブラリに頼らず、OS 非依存でバイト一致に再生成できる。
- **visionOS の 3 層スタック**（Back = 背景・放射光・奥側の補助稜線 / Middle = オフホワイトのメタボールフレーム / Front = ゴールドの中心コアと 4 頂点ノード）は gitignore で、`apps/lobby-apple/scripts/make-appicons.swift` がビルドのたびに同じ座標で描く。座標を変えたら Swift 側も合わせる。
- **Web** は hub-web の `scripts/build.mjs` が `favicon.png` / `apple-touch-icon.png` を内容 hash 付きの名前で `dist/assets/` に写し、サーバーが `/assets/*`（immutable）で返す。Docker の web-builder stage はこの 2 ファイルを `COPY` している。
