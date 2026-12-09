import { test } from "bun:test";
import { runDomTests } from "../scripts/test-dom.mjs";

test("LobbySurface & createWryBridge happy-dom interaction suite", async () => {
  await runDomTests();
});
