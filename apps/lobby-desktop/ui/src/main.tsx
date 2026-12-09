import { render } from "@solidjs/web";
import { createWryBridge } from "./bridge";
import { LobbySurface } from "./components/LobbySurface";

const root = document.getElementById("root");
if (!root) {
  throw new Error("#root not found");
}

const bridge = createWryBridge();
render(() => <LobbySurface bridge={bridge} />, root);
