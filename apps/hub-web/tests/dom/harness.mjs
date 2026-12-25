/**
 * SolidJS 2 の TSX を esbuild + solidPlugin で束ね、happy-dom の上で `runSuite()` を走らせる。
 * suite は fake の HubApi（Unison の reply を返す）を差し込んで、画面の振る舞いだけを見る。
 */
import { build } from "esbuild";
import { Window } from "happy-dom";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { singleSolid } from "../../scripts/single-solid.mjs";
import { solidPlugin } from "../../scripts/solid-plugin.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));

const DOM_GLOBALS = [
  "window",
  "document",
  "Node",
  "Element",
  "HTMLElement",
  "HTMLInputElement",
  "HTMLTextAreaElement",
  "HTMLSelectElement",
  "HTMLButtonElement",
  "HTMLAnchorElement",
  "HTMLFormElement",
  "SVGElement",
  "Text",
  "Comment",
  "DocumentFragment",
  "Event",
  "CustomEvent",
  "KeyboardEvent",
  "MouseEvent",
  "SubmitEvent",
  "FormData",
  "EventTarget",
  "MutationObserver",
  "navigator",
  "location",
  "history",
  "HashChangeEvent",
  "requestAnimationFrame",
  "cancelAnimationFrame",
];

export async function runDomSuite(suiteFile, url = "https://hub.chronista.club/") {
  const bundle = await build({
    entryPoints: [resolve(HERE, suiteFile)],
    bundle: true,
    format: "esm",
    platform: "neutral",
    mainFields: ["browser", "module", "main"],
    conditions: ["browser"],
    jsx: "preserve",
    write: false,
    preserveSymlinks: true,
    plugins: [singleSolid(resolve(HERE, "../..")), solidPlugin()],
    logLevel: "error",
  });

  const win = new Window({ url });
  win.document.write('<!doctype html><html lang="ja"><head></head><body><div id="root"></div></body></html>');
  const saved = new Map();
  for (const key of DOM_GLOBALS) {
    if (!(key in win)) continue;
    saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
    try {
      Object.defineProperty(globalThis, key, {
        value: key === "window" ? win : win[key],
        configurable: true,
        writable: true,
      });
    } catch {
      // 読み取り専用の runtime property は飛ばす
    }
  }
  try {
    const code = bundle.outputFiles[0].text;
    const mod = await import(`data:text/javascript;base64,${Buffer.from(code).toString("base64")}`);
    await mod.runSuite(win);
  } finally {
    await win.happyDOM.close();
    for (const [key, desc] of saved) {
      try {
        if (desc) Object.defineProperty(globalThis, key, desc);
        else delete globalThis[key];
      } catch {
        // 戻せないものは飛ばす
      }
    }
  }
}
