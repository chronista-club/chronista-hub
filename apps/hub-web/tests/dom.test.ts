import { test } from "bun:test";
import { runDomSuite } from "./dom/harness.mjs";

test("front door (/@handle#room): guest stream, toggles, XSS, pending follow, owner editor", async () => {
  await runDomSuite("front-door.suite.tsx", "https://hub.chronista.club/@anycreative");
}, 30_000);

test("pages (/, /start, /settings): members, claim + cooldown, theme, reconnect", async () => {
  await runDomSuite("pages.suite.tsx", "https://hub.chronista.club/");
}, 30_000);
