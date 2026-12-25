/**
 * Bundles `src/main.tsx` with esbuild + SolidJS 2 (`format: "iife"`, `target: ["es2022"]`)
 * and inlines `@chronista-club/creo-ui` tokens.css + components.css + `src/index.css` +
 * `src/theme-menu.css` + JS
 * into a single self-contained `dist/index.html` with zero external network asset URLs.
 */
import { build, context } from "esbuild";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { solidPlugin } from "./solid-plugin.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(__dirname, "..");
const WATCH = process.argv.includes("--watch");

mkdirSync(resolve(ROOT, "dist"), { recursive: true });

function emitHtml(jsCode) {
  const tokensCss = readFileSync(
    resolve(ROOT, "node_modules/@chronista-club/creo-ui/dist/tokens.css"),
    "utf8",
  );
  const componentsCss = readFileSync(
    resolve(ROOT, "node_modules/@chronista-club/creo-ui/dist/components.css"),
    "utf8",
  );
  const appCss = readFileSync(resolve(ROOT, "src/index.css"), "utf8");
  const themeMenuCss = readFileSync(resolve(ROOT, "src/theme-menu.css"), "utf8");
  const safeJs = jsCode.replace(/<\/script/gi, "<\\/script");
  const safeStyle = (css) => css.replace(/<\/style/gi, "<\\/style");

  const html = `<!DOCTYPE html>
<html lang="ja" data-theme="oldschool-dark">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Chronista Hub</title>
  <style>${safeStyle(tokensCss)}</style>
  <style>${safeStyle(componentsCss)}</style>
  <style>${safeStyle(appCss)}</style>
  <style>${safeStyle(themeMenuCss)}</style>
</head>
<body>
  <div id="root"></div>
  <script>${safeJs}</script>
</body>
</html>
`;

  if (/<(?:script|link|img)\b[^>]+(?:src|href)=["']https?:\/\//i.test(html)) {
    throw new Error("dist/index.html must not contain external network asset URLs");
  }

  writeFileSync(resolve(ROOT, "dist/index.html"), html);
  console.log(
    `[chronista-lobby-ui] dist/index.html written (html ${html.length} bytes, js ${jsCode.length} bytes)`,
  );
}

const esbuildOptions = {
  entryPoints: [resolve(ROOT, "src/main.tsx")],
  bundle: true,
  format: "iife",
  platform: "browser",
  target: ["es2022"],
  jsx: "preserve",
  loader: { ".svg": "text" },
  write: false,
  preserveSymlinks: true,
  plugins: [solidPlugin()],
  sourcemap: WATCH ? "inline" : false,
  minify: !WATCH,
  logLevel: "info",
};

if (WATCH) {
  const ctx = await context({
    ...esbuildOptions,
    plugins: [
      ...esbuildOptions.plugins,
      {
        name: "emit-html",
        setup(b) {
          b.onEnd((result) => {
            if (!result.outputFiles?.length) return;
            emitHtml(result.outputFiles[0].text);
          });
        },
      },
    ],
  });
  await ctx.watch();
  console.log("[chronista-lobby-ui] watching for changes…");
} else {
  const result = await build(esbuildOptions);
  if (!result.outputFiles?.length) {
    throw new Error("esbuild produced no output");
  }
  emitHtml(result.outputFiles[0].text);
}
