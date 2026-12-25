import { test } from "bun:test";
import { runDomSuite } from "./dom/harness.mjs";

test("front door (/@handle#room): guest stream, toggles, XSS, pending follow, owner editor", async () => {
  await runDomSuite("front-door.suite.tsx", "https://hub.chronista.club/@anycreative");
}, 30_000);

test("pages (/, /start, /settings): members, claim + cooldown, downEdge theme menu, reconnect", async () => {
  await runDomSuite("pages.suite.tsx", "https://hub.chronista.club/");
}, 30_000);

test("persona (/persona): guest edit + URL take-home, member save / clear, settings link, CSP-safe preview", async () => {
  await runDomSuite("persona.suite.tsx", "https://hub.chronista.club/persona");
}, 30_000);
