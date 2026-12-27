/**
 * hub.chronista.club の Web 面を `dist/assets/app.<hash>.{js,css}` + `dist/manifest.json` に出す。
 *
 * - JS: `src/main.tsx` を esbuild + SolidJS 2 で ESM 1 本に束ねる（同一オリジン配信、CSP `script-src 'self'`）。
 * - CSS: Creo UI の tokens.css + components.css + shells + creo-character の styles.css + ロビー共有の `theme-menu.css` + `src/index.css` を 1 本に連結。
 * - ブランドアイコン: `assets/brand/generated/{favicon,apple-touch-icon}.png`（`scripts/brand_assets.py` の生成物）を同じ命名で `dist/assets/` へ写す。
 * - ファイル名は内容の sha256 先頭 12 桁。サーバーは manifest を読んで `include_bytes!` で埋め込み、immutable で返す。
 */
import { build, context } from "esbuild";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { singleSolid } from "./single-solid.mjs";
import { solidPlugin } from "./solid-plugin.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(__dirname, "..");
const DIST = resolve(ROOT, "dist");
const WATCH = process.argv.includes("--watch");
const BRAND = resolve(ROOT, "../../assets/brand/generated");

const hash = (text) => createHash("sha256").update(text).digest("hex").slice(0, 12);

function readCss() {
  const creo = (f) => readFileSync(resolve(ROOT, "node_modules/@chronista-club/creo-ui/dist", f), "utf8");
  return [
    creo("tokens.css"),
    creo("components.css"),
    creo("shells/index.css"),
    readFileSync(resolve(ROOT, "node_modules/@chronista-club/creo-character/dist/styles.css"), "utf8"),
    readFileSync(resolve(ROOT, "../lobby-desktop/ui/src/theme-menu.css"), "utf8"),
    readFileSync(resolve(ROOT, "src/index.css"), "utf8"),
  ].join("\n");
}

function emit(js) {
  const css = readCss();
  if (/\bhttps?:\/\/[^"')\s]+\.(?:js|css|woff2?)\b/.test(css)) {
    throw new Error("app CSS must not pull external network assets");
  }
  const jsName = `app.${hash(js)}.js`;
  const cssName = `app.${hash(css)}.css`;
  rmSync(resolve(DIST, "assets"), { recursive: true, force: true });
  mkdirSync(resolve(DIST, "assets"), { recursive: true });
  writeFileSync(resolve(DIST, "assets", jsName), js);
  writeFileSync(resolve(DIST, "assets", cssName), css);
  const icon = (stem) => {
    const png = readFileSync(resolve(BRAND, `${stem}.png`));
    const name = `${stem}.${hash(png)}.png`;
    writeFileSync(resolve(DIST, "assets", name), png);
    return name;
  };
  const manifest = { js: jsName, css: cssName, favicon: icon("favicon"), appleTouchIcon: icon("apple-touch-icon") };
  writeFileSync(resolve(DIST, "manifest.json"), `${JSON.stringify(manifest)}\n`);
  console.log(`[hub-web] dist/assets/${jsName} (${js.length} bytes), ${cssName} (${css.length} bytes)`);
}

const options = {
  entryPoints: [resolve(ROOT, "src/main.tsx")],
  bundle: true,
  format: "esm",
  platform: "browser",
  target: ["es2022"],
  jsx: "preserve",
  write: false,
  preserveSymlinks: true,
  plugins: [singleSolid(ROOT), solidPlugin()],
  sourcemap: WATCH ? "inline" : false,
  minify: !WATCH,
  legalComments: "none",
  logLevel: "info",
};

if (WATCH) {
  const ctx = await context({
    ...options,
    plugins: [
      ...options.plugins,
      {
        name: "emit",
        setup(b) {
          b.onEnd((r) => r.outputFiles?.length && emit(r.outputFiles[0].text));
        },
      },
    ],
  });
  await ctx.watch();
  console.log("[hub-web] watching…");
} else {
  const result = await build(options);
  if (!result.outputFiles?.length) throw new Error("esbuild produced no output");
  emit(result.outputFiles[0].text);
}
