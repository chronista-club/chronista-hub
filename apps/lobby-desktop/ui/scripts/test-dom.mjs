// Action: mem_1CiWLgmjGDS2FqzRZmqXz2
/**
 * Cross-platform happy-dom test suite for `<LobbySurface />` and `createWryBridge()`.
 *
 * Compiles SolidJS 2 TSX via `esbuild` + `solidPlugin()` and verifies:
 * - Login start, waiting state, cancel, and auth error display
 * - Initial `@handle` claim over Unison (`claimInitialHandle`) and `/settings` launcher
 * - Door selector (`private` / `shared` with group chips / `public` / `off`)
 * - 3-section ambient presence roster (`People`, `Machines`, `Fields`) + `connected` vs `grace` + reduced-motion CSS
 * - Pending `orgInvites` & `roomInvites` 1-click accept + room unread badge
 * - Room selection, automatic `markRead`, message send with `target: "agent@machine"`,
 *   delete -> tombstone replacement, Room drawer Machine enrollment, and `RoomRevoked` transition
 * - `createWryBridge()` `window.ipc` <-> `window.__LOBBY_PUSH__` roundtrip
 * - downEdge ThemeMenu: palette trigger, 3 appearance modes x 6 styles, `system` following the OS
 *   (`prefers-color-scheme`), Escape / outside-tap close, and no theme select left in the top bar
 */
import { build } from "esbuild";
import { Window } from "happy-dom";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { solidPlugin } from "./solid-plugin.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(__dirname, "..");

export async function runDomTests() {
  // Verify reduced-motion & container-query half-sheet accessibility rules in src/index.css
  const cssSource = readFileSync(resolve(ROOT, "src/index.css"), "utf8");
  if (!cssSource.includes("@media (prefers-reduced-motion: reduce)")) {
    throw new Error("src/index.css must honor @media (prefers-reduced-motion: reduce)");
  }
  if (!cssSource.includes('.presence-dot[data-liveness="grace"]')) {
    throw new Error("src/index.css must define distinct grace presence indicator styling");
  }
  const reducedMotionBlock =
    cssSource.match(/@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{[\s\S]*?\n\}/)?.[0] ?? "";
  if (
    !reducedMotionBlock.includes('.presence-ring-dot[data-liveness="grace"] .presence-ring-center') ||
    !reducedMotionBlock.includes("fill: transparent")
  ) {
    throw new Error(
      "src/index.css @media (prefers-reduced-motion: reduce) must render hollow .presence-ring-center for grace",
    );
  }
  const compactContainerMatch = [
    ...cssSource.matchAll(/@container\s*\(max-width:\s*680px\)\s*\{([\s\S]*?)\n\}/g),
  ]
    .map((m) => m[1] ?? "")
    .join("\n");
  if (
    !compactContainerMatch.includes(".lobby-profile-popover") ||
    !compactContainerMatch.includes("max-height: 82%") ||
    !compactContainerMatch.includes(".lobby-sheet-grabber") ||
    !compactContainerMatch.includes("display: block")
  ) {
    throw new Error(
      "src/index.css @container (max-width: 680px) must adapt .lobby-profile-popover into a bottom half-sheet with grabber",
    );
  }
  if (cssSource.includes('.lobby-profile-name[data-warn="true"]')) {
    throw new Error("src/index.css must not keep dead selector .lobby-profile-name[data-warn=\"true\"]");
  }
  const authStageBlock =
    cssSource.match(/\.lobby-auth-stage,\s*\.lobby-onboarding-stage\s*\{([\s\S]*?)\}/)?.[1] ?? "";
  if (!authStageBlock || authStageBlock.includes("align-items: center")) {
    throw new Error(
      "src/index.css .lobby-auth-stage / .lobby-onboarding-stage must not use align-items: center (clips tall cards on 360x480)",
    );
  }
  const authCardBlock =
    cssSource.match(/\.lobby-auth-card,\s*\.lobby-onboarding-card\s*\{([\s\S]*?)\}/)?.[1] ?? "";
  if (!authCardBlock.includes("margin: auto;")) {
    throw new Error(
      "src/index.css .lobby-auth-card / .lobby-onboarding-card must use margin: auto; for safe vertical centering",
    );
  }
  for (const selector of [
    ".lobby-chip.lobby-chip-accent",
    ".lobby-btn.lobby-btn-lg",
    ".lobby-input.lobby-onboarding-text-input",
  ]) {
    if (!cssSource.includes(selector)) {
      throw new Error(`src/index.css must define compound modifier selector ${selector}`);
    }
  }

  const bundle = await build({
  stdin: {
    contents: `
      import { render } from "@solidjs/web";
      import { flush } from "solid-js";
      import { LobbySurface } from "./src/components/LobbySurface";
      import { createEmptyHostState, createWryBridge, senderLabel } from "./src/bridge";

      function assert(cond: unknown, message: string): asserts cond {
        if (!cond) {
          throw new Error("Assertion failed: " + message);
        }
      }

      const tick = async () => {
        flush();
        await new Promise((r) => setTimeout(r, 0));
        flush();
      };

      const setInput = (el: HTMLInputElement | HTMLTextAreaElement, value: string) => {
        el.value = value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        flush();
      };

      const click = (selector: string) => {
        const el = document.querySelector(selector) as HTMLElement | null;
        assert(el, "Expected element to exist: " + selector);
        el.click();
        flush();
      };

      export async function runSuite() {
        const commands: any[] = [];
        let state = createEmptyHostState();
        const listeners = new Set<(push: any) => void>();

        const pushState = async (patch: Partial<typeof state>) => {
          state = { ...state, ...patch };
          for (const fn of listeners) fn({ kind: "state", state });
          await tick();
        };

        const pushEvent = async (event: any) => {
          for (const fn of listeners) fn({ kind: "event", event });
          await tick();
        };

        const pushCommandResult = async (cmd: string, ok: boolean, error: string | null) => {
          for (const fn of listeners) fn({ kind: "commandResult", cmd, ok, error });
          await tick();
        };

        let nextSendOutcome: { ok: boolean; error: string | null } | null = null;
        let sendHandler: ((cmd: any) => Promise<{ ok: boolean; error: string | null }>) | null = null;
        const bridge = {
          getState: () => state,
          subscribe: (fn: (push: any) => void) => {
            listeners.add(fn);
            return () => listeners.delete(fn);
          },
          send: async (cmd: any) => {
            commands.push(cmd);
            if (sendHandler) {
              return await sendHandler(cmd);
            }
            if (nextSendOutcome) {
              const out = nextSendOutcome;
              nextSendOutcome = null;
              return out;
            }
            return { ok: true, error: null };
          },
        };

        // Controllable OS appearance for the "system" mode (starts dark).
        const osListeners = new Set<(ev: { matches: boolean }) => void>();
        const osQuery = {
          matches: false,
          media: "(prefers-color-scheme: light)",
          addEventListener: (_: string, l: (ev: { matches: boolean }) => void) => osListeners.add(l),
          removeEventListener: (_: string, l: (ev: { matches: boolean }) => void) => osListeners.delete(l),
        };
        (window as any).matchMedia = () => osQuery;
        const flipOs = async (light: boolean) => {
          osQuery.matches = light;
          for (const l of [...osListeners]) l({ matches: light });
          await tick();
        };

        const root = document.getElementById("root")!;
        const dispose = render(() => <LobbySurface bridge={bridge} />, root);
        await tick();

        // 1. Unauthenticated view (Step 1): topbar hidden, hero mark + 3 pillars (no Fields) + Creo ID copy + single button
        assert(!document.querySelector(".lobby-topbar"), "Top bar hidden while logged out");
        assert(
          !!document.querySelector('[data-testid="hub-brand-hero"]'),
          "Hero bare brand icon rendered on Step 1 login view",
        );
        const pillarText = document.querySelector(".lobby-auth-pillars")?.textContent ?? "";
        assert(
          pillarText.includes("People") &&
            pillarText.includes("Machines") &&
            pillarText.includes("Channels") &&
            !pillarText.includes("Fields"),
          "Login pillars show People, Machines, Channels and omit hidden Fields",
        );
        assert(
          document.querySelector(".lobby-auth-creo-box")?.textContent?.includes("Google・Apple・Discord"),
          "Creo ID explanation copy visible on Step 1",
        );
        assert(
          document.querySelector('[data-testid="login-start"]')?.textContent?.trim() === "Creo ID で続ける",
          "Primary button reads Creo ID で続ける",
        );
        assert(
          !document.querySelector('[data-testid="status-pill-trigger"]'),
          "Status pill hidden while logged out",
        );
        assert(
          !document.querySelector('[data-testid="hub-endpoint"]'),
          "Default production endpoint hidden on Step 1 login view",
        );
        await pushState({
          hub: { ...state.hub, unisonEndpoint: "127.0.0.1:12879" },
        });
        assert(
          document.querySelector('[data-testid="hub-endpoint"]')?.textContent?.includes("127.0.0.1:12879"),
          "Custom/local endpoint shown on Step 1 login view",
        );
        await pushState({
          hub: { ...state.hub, unisonEndpoint: "hub.chronista.club:12879" },
        });
        assert(!document.querySelector("#root [style]"), "No inline style attributes on Step 1");
        click('[data-testid="login-start"]');
        await tick();
        assert(commands.at(-1)?.cmd === "startLogin", "startLogin sent");

        await pushState({ auth: { status: "loggingIn", error: null } });
        assert(!!document.querySelector('[data-testid="login-waiting"]'), "Waiting state visible");
        click('[data-testid="login-cancel"]');
        await tick();
        assert(commands.at(-1)?.cmd === "cancelLogin", "cancelLogin sent");

        await pushState({
          auth: { status: "loggedOut", error: "認可がキャンセルされました" },
        });
        assert(
          document.querySelector('[data-testid="auth-error"]')?.textContent?.includes("認可がキャンセルされました"),
          "Auth error displayed",
        );

        // Theme switch — lives in the downEdge (right end), not in the top bar
        const surfaceTheme = () =>
          document.querySelector('[data-testid="lobby-surface"]')?.getAttribute("data-theme");
        const htmlTheme = () => document.documentElement.dataset.theme;
        assert(!document.querySelector('[data-testid="theme-select"]'), "No theme select in the top bar");
        assert(!document.querySelector(".lobby-topbar select"), "Top bar has no select at all");
        const downEdge = document.querySelector('[data-region="downEdge"]');
        assert(downEdge, "downEdge footer rendered");
        const trigger = downEdge.querySelector('[data-testid="theme-trigger"]') as HTMLButtonElement | null;
        assert(trigger, "Theme trigger inside the downEdge");
        assert(downEdge.lastElementChild?.contains(trigger), "Trigger at the right end of the downEdge");
        assert(trigger.querySelector('svg[viewBox="0 0 256 256"] path'), "Phosphor palette icon");
        assert(!document.querySelector("#root [style]"), "No inline style attributes");
        assert(
          document.querySelector('[data-testid="theme-label"]')?.textContent === "Old School · Dark",
          "Default style + mode label",
        );
        assert(!document.querySelector('[data-testid="theme-popover"]'), "Popover closed initially");

        click('[data-testid="theme-trigger"]');
        await tick();
        const popover = document.querySelector('[data-testid="theme-popover"]');
        assert(popover?.getAttribute("role") === "dialog", "Popover opens as a dialog");
        assert(trigger.getAttribute("aria-expanded") === "true", "Trigger reports expanded");
        assert(document.querySelectorAll('[data-testid^="theme-mode-"]').length === 3, "3 appearance modes");
        assert(document.querySelectorAll('[data-testid^="theme-family-"]').length === 6, "6 styles");
        assert(
          [...document.querySelectorAll('[data-testid^="theme-family-"]')].map((b) => b.textContent?.replace("✓", "")).join(",") ===
            "Old School,Creo,Sora,Contrast,Tale,Ichimi",
          "Style names in creo-ui order",
        );

        click('[data-testid="theme-family-sora"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "setTheme" && commands.at(-1)?.theme === "sora-dark",
          "setTheme sent for the style (mode kept)",
        );
        await pushState({ theme: "sora-dark" });
        assert(surfaceTheme() === "sora-dark", "Surface theme attribute updated");
        assert(htmlTheme() === "sora-dark", "Document theme updated (non-embedded)");
        assert(
          document.querySelector('[data-testid="theme-family-sora"]')?.getAttribute("aria-checked") === "true",
          "Selected style checked",
        );

        click('[data-testid="theme-mode-system"]');
        await tick();
        assert(commands.at(-1)?.theme === "sora-system", "setTheme sent for system mode (style kept)");
        await pushState({ theme: "sora-system" });
        assert(surfaceTheme() === "sora-dark", "system resolves to the OS (dark)");
        assert(
          document.querySelector('[data-testid="theme-label"]')?.textContent === "Sora · System",
          "Label shows system mode",
        );
        await flipOs(true);
        assert(surfaceTheme() === "sora-light" && htmlTheme() === "sora-light", "Follows the OS to light");
        await flipOs(false);
        assert(surfaceTheme() === "sora-dark", "Follows the OS back to dark");

        await pushState({ theme: "sora-light" });
        await flipOs(false);
        assert(surfaceTheme() === "sora-light", "Fixed light ignores the OS");

        // radiogroup keyboard: roving tabindex + arrows select (wrapping)
        assert(
          document.querySelector('[data-testid="theme-family-sora"]')?.getAttribute("tabindex") === "0" &&
            document.querySelector('[data-testid="theme-family-mint"]')?.getAttribute("tabindex") === "-1",
          "Roving tabindex on the checked style",
        );
        document
          .querySelector('[data-testid="theme-family-sora"]')!
          .dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
        await tick();
        assert(commands.at(-1)?.theme === "contrast-light", "ArrowDown selects the next style");
        assert(
          document.activeElement?.getAttribute("data-testid") === "theme-family-contrast",
          "Focus follows the arrow selection",
        );
        document
          .querySelector('[data-testid="theme-mode-light"]')!
          .dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
        await tick();
        assert(commands.at(-1)?.theme === "sora-system", "ArrowLeft selects the previous mode");
        await pushState({ theme: "sora-system" });
        document
          .querySelector('[data-testid="theme-mode-system"]')!
          .dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
        await tick();
        assert(commands.at(-1)?.theme === "sora-dark", "Arrows wrap around");
        await pushState({ theme: "sora-light" });

        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(!document.querySelector('[data-testid="theme-popover"]'), "Escape closes the popover");
        click('[data-testid="theme-trigger"]');
        await tick();
        document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
        await tick();
        assert(!document.querySelector('[data-testid="theme-popover"]'), "Outside tap closes the popover");

        await pushState({ theme: "sora-dark" });

        // 2. Logged in during transient me=null sync -> opening profile popover must close when entering Step 2
        await pushState({
          auth: { status: "loggedIn", error: null },
          snapshot: {
            ...state.snapshot,
            connection: { state: "connected" },
            me: null,
          },
        });
        assert(!!document.querySelector(".lobby-topbar"), "Top bar shown during transient me=null sync");
        assert(!!document.querySelector(".lobby-brand-lockup"), "Header renders .lobby-brand-lockup");
        click('[data-testid="status-pill-trigger"]');
        await tick();
        assert(!!document.querySelector('[data-testid="user-profile-popover"]'), "Profile popover opened during me=null sync");

        // Logged in without @handle -> dedicated Step 2 mandatory @handle onboarding stage
        await pushState({
          auth: { status: "loggedIn", error: null },
          snapshot: {
            ...state.snapshot,
            connection: { state: "connected" },
            me: {
              usrId: "usr_alice",
              handle: null,
              displayName: null,
              canonicalPath: null,
              creoSub: "auth0|alice",
              handleChangedAt: null,
              reservedHandle: null,
            },
          },
        });

        assert(
          !!document.querySelector('[data-testid="handle-onboarding-stage"]'),
          "Step 2 onboarding stage shown when logged in without @handle",
        );
        assert(!document.querySelector(".lobby-topbar"), "Top bar hidden during Step 2 onboarding");
        assert(!document.querySelector(".lobby-workspace"), "Workspace hidden during Step 2 onboarding");
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Profile popover does not auto-open during Step 2");
        assert(!!document.querySelector('[data-testid="claim-handle-form"]'), "Initial handle claim form shown on Step 2");
        assert(!document.querySelector("#root [style]"), "No inline style attributes on Step 2");

        // Phrase suggestion chips populate a valid 3-word phrase and reroll produces another
        const useSuggestedBtn = document.querySelector('[data-testid="use-suggested-handle"]') as HTMLButtonElement;
        const initialChipText = useSuggestedBtn.textContent ?? "";
        click('[data-testid="reroll-suggested-handle"]');
        await tick();
        const nextChipText = (document.querySelector('[data-testid="use-suggested-handle"]') as HTMLButtonElement).textContent ?? "";
        assert(nextChipText !== initialChipText, "reroll-suggested-handle changes suggestion");
        click('[data-testid="use-suggested-handle"]');
        await tick();
        const claimedPhrase = (document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement).value;
        assert(
          /^[a-z0-9][a-z0-9-]{0,30}$/.test(claimedPhrase) && claimedPhrase.split("-").length === 3,
          "use-suggested-handle populates valid 3-word phrase: " + claimedPhrase,
        );

        // Regression: freshly deserialized me object on HostPush::State must not remount claim-handle-input
        const claimInputBefore = document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement;
        await pushState({
          snapshot: {
            ...state.snapshot,
            me: { ...state.snapshot.me! },
          },
        });
        assert(
          document.querySelector('[data-testid="claim-handle-input"]') === claimInputBefore,
          "claim-handle-input DOM node preserved across state push",
        );

        // Account switching link on Step 2 sends logout
        click('[data-testid="onboarding-logout"]');
        await tick();
        assert(commands.at(-1)?.cmd === "logout", "onboarding-logout sends logout");

        // Regression: double-normalization must not mark "@ foo" or "@ @foo" valid
        for (const badHandle of ["@ foo", "@ @foo"]) {
          setInput(
            document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement,
            badHandle,
          );
          await tick();
          const previewText = document.querySelector('[data-testid="onboarding-handle-preview"]')?.textContent ?? "";
          assert(
            previewText.includes("形式エラー") && !previewText.includes("形式 OK"),
            "Invalid handle " + JSON.stringify(badHandle) + " must render 形式エラー, got: " + previewText,
          );
          assert(
            (document.querySelector('[data-testid="claim-handle-submit"]') as HTMLButtonElement).disabled,
            "Invalid handle " + JSON.stringify(badHandle) + " must keep submit disabled",
          );
        }

        // Regression: deferred claimInitialHandle — double submit, claim failure, display-name-only failure, logout-mid-flight
        const submitForm = () =>
          document
            .querySelector('[data-testid="claim-handle-form"]')!
            .dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
        const defer = () => {
          let resolve!: (v: { ok: boolean; error: string | null }) => void;
          const promise = new Promise<{ ok: boolean; error: string | null }>((r) => {
            resolve = r;
          });
          return { promise, resolve };
        };

        // 2a. Double-submit sends only 1 claimInitialHandle while in-flight
        commands.length = 0;
        let firstClaim = defer();
        sendHandler = (cmd) => (cmd.cmd === "claimInitialHandle" ? firstClaim.promise : Promise.resolve({ ok: true, error: null }));
        setInput(document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement, "taken-name");
        setInput(document.querySelector('[data-testid="onboarding-display-name-input"]') as HTMLInputElement, "Mito");
        await tick();
        submitForm();
        submitForm();
        await tick();
        const claimCalls = commands.filter((c) => c.cmd === "claimInitialHandle");
        assert(
          claimCalls.length === 1,
          "Double submit during pending claim sends only 1 command, got " + claimCalls.length,
        );
        // 2b. Claim failure shows Japanese error notice, preserves handleDraft, and re-enables submit
        await pushCommandResult("claimInitialHandle", false, "hub: handle is taken or reserved");
        firstClaim.resolve({ ok: false, error: "hub: handle is taken or reserved" });
        await tick();
        assert(
          document.querySelector('[data-testid="lobby-notice"]')?.textContent?.includes("すでに使われているか予約されています"),
          "Taken handle error shows friendly Japanese message",
        );
        assert(
          (document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement).value === "taken-name",
          "Failed claim keeps handleDraft",
        );
        assert(
          !(document.querySelector('[data-testid="claim-handle-submit"]') as HTMLButtonElement).disabled,
          "Failed claim re-enables submit",
        );

        // 2c. Display-name-only failure after handle claim clears handleDraft, keeps display name draft, does not stick
        commands.length = 0;
        sendHandler = async (cmd) => {
          if (cmd.cmd === "updateDisplayName") {
            await pushCommandResult("updateDisplayName", false, "hub: forbidden");
            return { ok: false, error: "hub: forbidden" };
          }
          return { ok: true, error: null };
        };
        setInput(document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement, "fresh-name");
        setInput(document.querySelector('[data-testid="onboarding-display-name-input"]') as HTMLInputElement, "DisplayKeep");
        await tick();
        submitForm();
        await tick();
        await tick();
        assert(
          (document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement).value === "",
          "Display-name-only failure still clears claimed handleDraft",
        );
        assert(
          (document.querySelector('[data-testid="onboarding-display-name-input"]') as HTMLInputElement).value === "DisplayKeep",
          "Display-name-only failure preserves onboardingDisplayNameDraft",
        );
        commands.length = 0;
        setInput(document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement, "retry-name");
        await tick();
        assert(
          !(document.querySelector('[data-testid="claim-handle-submit"]') as HTMLButtonElement).disabled,
          "Display-name-only failure unlocks submit button once a valid handle is entered",
        );
        submitForm();
        await tick();
        assert(
          commands.some((c) => c.cmd === "claimInitialHandle" && c.handle === "retry-name"),
          "Display-name-only failure clears claiming guard so subsequent submit sends",
        );

        // 2d. Logout while claimInitialHandle is in-flight (real bridge ordering: click logout -> reject resubmits -> claim settles BEFORE loggedOut push)
        for (const earlyOutcome of [
          { ok: false, error: null },
          { ok: true, error: null },
        ]) {
          await pushState({
            auth: { status: "loggedIn", error: null },
            snapshot: {
              ...state.snapshot,
              connection: { state: "connected" },
              me: {
                usrId: "usr_alice",
                handle: null,
                displayName: null,
                canonicalPath: null,
                creoSub: "auth0|alice",
                handleChangedAt: null,
                reservedHandle: null,
              },
            },
          });
          commands.length = 0;
          const flightClaim = defer();
          const flightLogout = defer();
          sendHandler = (cmd) => {
            if (cmd.cmd === "claimInitialHandle") return flightClaim.promise;
            if (cmd.cmd === "logout") return flightLogout.promise;
            return Promise.resolve({ ok: true, error: null });
          };
          setInput(document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement, "flight-name");
          setInput(document.querySelector('[data-testid="onboarding-display-name-input"]') as HTMLInputElement, "ShouldSkip");
          await tick();
          submitForm();
          await tick();
          click('[data-testid="onboarding-logout"]');
          await tick();
          assert(
            (document.querySelector('[data-testid="claim-handle-submit"]') as HTMLButtonElement).disabled,
            "Submit button stays disabled while logout is pending",
          );
          submitForm();
          await tick();
          assert(
            commands.filter((c) => c.cmd === "claimInitialHandle").length === 1,
            "Resubmit during pending logout must not send a second claimInitialHandle",
          );
          flightClaim.resolve(earlyOutcome);
          await tick();
          await tick();
          assert(
            !commands.some((c) => c.cmd === "updateDisplayName"),
            "Logout mid-flight must skip updateDisplayName even before loggedOut push",
          );
          assert(
            !document.querySelector('[data-testid="lobby-notice"]'),
            "Logout mid-flight must not show error notice before loggedOut push",
          );
          // Late failing commandResult pushes during pending logout must be suppressed
          await pushCommandResult("claimInitialHandle", false, "hub: handle is taken or reserved");
          await pushCommandResult("updateDisplayName", false, "hub: forbidden");
          assert(
            !document.querySelector('[data-testid="lobby-notice"]'),
            "Late onboarding errors during pending logout must not set lobby-notice",
          );
          flightLogout.resolve({ ok: true, error: null });
          await tick();
          await pushState({
            auth: { status: "loggedOut", error: null },
            snapshot: { ...state.snapshot, me: null },
          });
          // Late failing commandResult pushes after loggedOut must also be suppressed
          await pushCommandResult("claimInitialHandle", false, "hub: handle is taken or reserved");
          await pushCommandResult("updateDisplayName", false, "hub: forbidden");
          assert(
            !document.querySelector('[data-testid="lobby-notice"]'),
            "Logout mid-flight must not show error notice after loggedOut push",
          );
        }
        sendHandler = null;

        // Re-enter Step 2 for the main flow submission
        await pushState({
          auth: { status: "loggedIn", error: null },
          snapshot: {
            ...state.snapshot,
            connection: { state: "connected" },
            me: {
              usrId: "usr_alice",
              handle: null,
              displayName: null,
              canonicalPath: null,
              creoSub: "auth0|alice",
              handleChangedAt: null,
              reservedHandle: null,
            },
          },
        });

        setInput(
          document.querySelector('[data-testid="claim-handle-input"]') as HTMLInputElement,
          "@mito",
        );
        setInput(
          document.querySelector('[data-testid="onboarding-display-name-input"]') as HTMLInputElement,
          "Mito",
        );
        await tick();
        assert(
          !(document.querySelector('[data-testid="claim-handle-submit"]') as HTMLButtonElement).disabled,
          "Valid handle enables onboarding submit button",
        );
        assert(
          document.querySelector('[data-testid="onboarding-handle-preview"]')?.textContent?.includes("hub.chronista.club/@mito"),
          "Live URL preview shows normalized @mito",
        );
        submitForm();
        await tick();
        assert(
          commands.some((c) => c.cmd === "claimInitialHandle" && c.handle === "mito"),
          "claimInitialHandle strips leading @ and sends handle",
        );
        await tick();
        assert(
          commands.some((c) => c.cmd === "updateDisplayName" && c.displayName === "Mito"),
          "Optional display name saved after claimInitialHandle succeeds",
        );

        // Push updated MeProfile + Orgs + Rooms + Invites + 3-section Presence
        await pushState({
          roomProgress: {
            rm_1: { lastSeq: 5, readSeq: 3 },
          },
          snapshot: {
            ...state.snapshot,
            me: {
              usrId: "usr_alice",
              handle: "mito",
              displayName: "Mito",
              canonicalPath: "/@mito",
              creoSub: "auth0|alice",
              handleChangedAt: null,
              reservedHandle: null,
            },
            orgs: [
              {
                usrId: "usr_org1",
                handle: "chronista",
                displayName: "Chronista",
                canonicalPath: "/@chronista",
                accountType: "organization",
                role: "owner",
              },
            ],
            orgInvites: [
              {
                orgUser: "usr_org2",
                roomId: null,
                inviteeUser: "usr_alice",
                inviterUser: "usr_bob",
                role: "member",
                createdAt: "2026-12-09T00:00:00Z",
                orgHandle: "studio",
                inviterHandle: "bob",
                inviteeHandle: "mito",
              },
            ],
            rooms: [
              {
                roomId: "rm_1",
                name: "Atelier",
                orgUser: "usr_org1",
                createdBy: "usr_alice",
                createdAt: "2026-12-09T00:00:00Z",
              },
            ],
            roomInvites: [
              {
                orgUser: null,
                roomId: "rm_2",
                inviteeUser: "usr_alice",
                inviterUser: "usr_bob",
                role: "member",
                createdAt: "2026-12-09T00:00:00Z",
                roomName: "Backroom",
              },
            ],
            humans: [
              {
                id: "usr_alice",
                owner: "usr_alice",
                visibility: "public",
                audience: null,
                liveness: "connected",
                graceUntil: null,
                updatedAt: 100,
                summary: { app: "lobby", statusText: "設計中" },
              },
              {
                id: "usr_bob",
                owner: "usr_bob",
                visibility: "public",
                audience: null,
                liveness: "grace",
                graceUntil: 160,
                updatedAt: 100,
                summary: { app: "vp", statusText: "離席" },
              },
            ],
            machines: [
              {
                id: "nd_machine_1",
                owner: "usr_alice",
                visibility: "shared",
                audience: { users: [], machines: [], groups: ["rm_1"] },
                liveness: "grace",
                graceUntil: 160,
                updatedAt: 100,
                summary: {
                  name: "Mac Studio Machine",
                  activeLanes: 3,
                  lanes: ["a", "b", "c"],
                  hasMachineAgent: true,
                  endpoints: ["192.168.1.42:12879"],
                },
              },
            ],
            discoveredNodes: [
              {
                nodeId: "nd_machine_1",
                handle: "mito-mac.local",
                name: "Mac Studio Machine",
                endpoints: ["192.168.1.42:12879"],
                registeredAt: "2026-12-28T00:00:00Z",
                visibility: "shared",
                connected: false,
                audience: { users: [], machines: [], groups: ["rm_1"] },
              },
            ],
            roomMachines: {
              rm_1: ["nd_machine_1"],
            },
            fields: [
              {
                id: "cf_stage_1",
                owner: "usr_bob",
                visibility: "public",
                audience: null,
                liveness: "connected",
                graceUntil: null,
                updatedAt: 100,
                summary: {
                  title: "Evening Jam",
                  performer: "@bob",
                  occupancy: 12,
                  endpoint: null,
                },
              },
            ],
          },
        });

        // 3. Logged-in lobby renders bare 28x28px brand icon + "Hub" wordmark, and popover has no initial claim form
        const brandIcon = document.querySelector('[data-testid="hub-brand-icon"]') as HTMLElement | null;
        assert(
          !!brandIcon && brandIcon.getAttribute("aria-label") === "Chronista Hub",
          "Brand icon rendered with aria-label Chronista Hub",
        );
        const brandIconStyle = window.getComputedStyle(brandIcon);
        assert(
          brandIconStyle.width === "28px" &&
            brandIconStyle.height === "28px" &&
            (brandIconStyle.backgroundColor === "rgba(0, 0, 0, 0)" ||
              brandIconStyle.backgroundColor === "transparent"),
          "Brand icon renders bare transparent at 28x28px: " +
            brandIconStyle.width +
            " bg=" +
            brandIconStyle.backgroundColor,
        );
        assert(
          document.querySelector(".lobby-brand-word")?.textContent?.trim() === "Hub",
          "Header brand lockup displays Hub wordmark",
        );
        assert(!document.querySelector(".lobby-brand-title"), "Old text brand title removed from header");
        assert(!document.querySelector('[data-testid="my-door-card"]'), "Always-open sidebar status card removed");
        assert(!document.querySelector('[data-testid="presence-app-input"]'), "Manual app text input removed");
        const pillOffDot = document.querySelector(
          '[data-testid="status-pill-trigger"] .presence-ring-dot',
        ) as HTMLElement;
        const pillOffDotStyle = window.getComputedStyle(pillOffDot);
        assert(
          pillOffDotStyle.width === "20px" &&
            pillOffDotStyle.height === "20px" &&
            pillOffDotStyle.opacity === "1" &&
            pillOffDotStyle.borderTopStyle === "none",
          "Off-state PresenceRingDot is 20x20px without legacy double-border cascade override: width=" +
            pillOffDotStyle.width +
            " opacity=" +
            pillOffDotStyle.opacity +
            " border=" +
            pillOffDotStyle.borderTopStyle,
        );
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]'),
          "Profile popover opened during me=null sync stays closed after onboarding completes",
        );
        assert(
          !!document.querySelector(".lobby-brand-lockup"),
          "Post-login topbar includes .lobby-brand-lockup",
        );
        assert(
          document.querySelector('[data-testid="status-pill-trigger"]')?.textContent?.includes("@mito") &&
            !document.querySelector('[data-testid="status-pill-trigger"]')?.textContent?.includes("指定公開"),
          "Header status pill shows @mito without visibility text label",
        );
        click('[data-testid="status-pill-trigger"]');
        await tick();
        const profileLayerStyle = window.getComputedStyle(
          document.querySelector(".lobby-profile-layer") as HTMLElement,
        );
        assert(
          profileLayerStyle.top === "0px" && profileLayerStyle.bottom === "0px",
          "Wide profile layer spans definite top=0/bottom=0 height so popover max-height bounds scrolling",
        );
        assert(
          !document.querySelector('[data-testid="claim-handle-form"]'),
          "Initial handle claim form removed from UserProfilePopover",
        );
        assert(
          document.querySelector('[data-testid="my-handle-display"]')?.textContent?.includes("@mito"),
          "Claimed @mito handle displayed in open profile popover",
        );
        assert(!document.querySelector("#root [style]"), "No inline style attributes in lobby + popover");
        click('[data-testid="open-settings"]');
        await tick();
        assert(commands.at(-1)?.cmd === "openSettings", "openSettings triggered");

        // Close profile popover via Escape and verify People row opens other-user profile & auto-closes if departed
        // Logged-in CSP guard: zero inline style attributes while logged in with profile popover open
        assert(!document.querySelector("#root [style]"), "No inline style attributes while logged in with self popover open");

        // IME composing Escape (and WebKit post-composition keyCode 229) must NOT close user-profile-popover
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", isComposing: true, bubbles: true }));
        await tick();
        const webkitImeEsc = new KeyboardEvent("keydown", { key: "Escape", bubbles: true });
        Object.defineProperty(webkitImeEsc, "keyCode", { value: 229 });
        document.dispatchEvent(webkitImeEsc);
        await tick();
        assert(
          !!document.querySelector('[data-testid="user-profile-popover"]'),
          "IME composing Escape and WebKit keyCode=229 Escape do not close user-profile-popover",
        );

        // Wide (>680px) non-modal popover vs Compact (<=680px) modal half-sheet with background inert, Tab trap, and inert-safe focus restoration
        const dialogEl = document.querySelector('[data-testid="user-profile-popover"]')!;
        const workspaceEl = document.querySelector(".lobby-workspace")!;
        assert(
          dialogEl.getAttribute("aria-modal") === "false" && !workspaceEl.hasAttribute("inert"),
          "Wide desktop popover is non-modal (aria-modal=false, workspace not inert)",
        );
        const popoverFocusables = [
          ...dialogEl.querySelectorAll<HTMLElement>(
            'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
          ),
        ];
        const lastFocusable = popoverFocusables.at(-1)!;
        lastFocusable.focus();
        const wideTabEv = new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true });
        lastFocusable.dispatchEvent(wideTabEv);
        await tick();
        assert(
          !wideTabEv.defaultPrevented,
          "Wide non-modal popover does not trap Tab so keyboard can reach background controls",
        );

        const prevInnerWidth = window.innerWidth;
        (window as any).innerWidth = 360;
        window.dispatchEvent(new Event("resize"));
        await tick();
        assert(
          dialogEl.getAttribute("aria-modal") === "true" &&
            workspaceEl.hasAttribute("inert") &&
            document.querySelector(".lobby-topbar")!.hasAttribute("inert") &&
            document.querySelector('[data-testid="down-edge"]')!.hasAttribute("inert"),
          "Compact <=680px half-sheet sets aria-modal=true and makes background regions inert",
        );
        lastFocusable.focus();
        const compactTabEv = new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true });
        lastFocusable.dispatchEvent(compactTabEv);
        await tick();
        assert(
          compactTabEv.defaultPrevented && document.activeElement === popoverFocusables[0],
          "Compact modal half-sheet traps Tab and wraps focus to first focusable inside dialog",
        );

        // Closing compact modal half-sheet via Escape while at 360px must remove inert BEFORE restoring focus to status-pill-trigger
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]') &&
            !document.querySelector(".lobby-topbar")!.hasAttribute("inert") &&
            document.activeElement === document.querySelector('[data-testid="status-pill-trigger"]'),
          "Compact 360px Escape removes inert and restores focus to status-pill-trigger (not BODY)",
        );

        // Opening & closing other-user compact modal half-sheet at 360px must also restore focus to People row after inert removal
        click('[data-testid="human-usr_bob"]');
        await tick();
        assert(
          document.querySelector('[data-testid="user-profile-popover"]')?.getAttribute("aria-modal") === "true" &&
            workspaceEl.hasAttribute("inert"),
          "Other-user profile at 360px opens as modal half-sheet with workspace inert",
        );
        click('[data-testid="close-profile-popover"]');
        await tick();
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]') &&
            !workspaceEl.hasAttribute("inert") &&
            document.activeElement === document.querySelector('[data-testid="human-usr_bob"]'),
          "Compact 360px close button removes inert and restores focus to human-usr_bob row (not BODY)",
        );

        // Restore wide width and verify wide Escape focus return as well
        (window as any).innerWidth = prevInnerWidth;
        window.dispatchEvent(new Event("resize"));
        await tick();
        click('[data-testid="status-pill-trigger"]');
        await tick();
        assert(
          document.querySelector('[data-testid="user-profile-popover"]')?.getAttribute("aria-modal") === "false" &&
            !workspaceEl.hasAttribute("inert"),
          "Restoring wide width reopens as non-modal popover without background inert",
        );
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Escape closes user-profile-popover");
        assert(
          document.activeElement === document.querySelector('[data-testid="status-pill-trigger"]'),
          "Escape on self profile restores focus to status-pill-trigger",
        );

        // Outside pointerdown closes user-profile-popover
        click('[data-testid="status-pill-trigger"]');
        await tick();
        assert(!!document.querySelector('[data-testid="user-profile-popover"]'), "Reopened self popover for outside pointerdown check");
        document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
        await tick();
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Outside pointerdown closes user-profile-popover");

        // By default (features.fields = false), Fields section is hidden and 4 leading section icons render
        const defaultSectionIcons = [...document.querySelectorAll<HTMLElement>("[data-section-icon]")].map((el) =>
          el.getAttribute("data-section-icon"),
        );
        assert(
          !document.querySelector('[data-testid="roster-fields"]') &&
            !document.querySelector('[data-testid="toggle-new-field"]') &&
            JSON.stringify(defaultSectionIcons) ===
              JSON.stringify(["people", "machines", "channels", "organizations"]),
          "Default features.fields=false hides Fields section and renders 4 sections: " +
            JSON.stringify(defaultSectionIcons),
        );

        // Enabling features.fields=true reveals all 5 leading section icons (people, machines, fields, channels, organizations) and 14x14px size
        await pushState({ features: { fields: true } } as any);
        const sectionIconEls = [...document.querySelectorAll<HTMLElement>("[data-section-icon]")];
        const sectionIconIds = sectionIconEls.map((el) => el.getAttribute("data-section-icon"));
        assert(
          JSON.stringify(sectionIconIds) ===
            JSON.stringify(["people", "machines", "fields", "channels", "organizations"]),
          "All 5 sidebar sections render leading icons in order when features.fields=true: " + JSON.stringify(sectionIconIds),
        );
        assert(
          window.getComputedStyle(sectionIconEls[0]!).width === "14px" &&
            window.getComputedStyle(sectionIconEls[0]!).height === "14px",
          "Leading section icons render at exact 14x14px: " + window.getComputedStyle(sectionIconEls[0]!).width,
        );

        // Clicking Bob in People opens other-user profile popover; Escape restores focus to human-usr_bob row
        click('[data-testid="human-usr_bob"]');
        await tick();
        assert(
          document.querySelector('[data-testid="user-profile-popover"]')?.textContent?.includes("離席"),
          "Clicking other user in People opens unified profile popover with their status",
        );
        assert(!document.querySelector("#root [style]"), "No inline style attributes while other-user popover open");
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Escape closes other-user popover");
        assert(
          document.activeElement === document.querySelector('[data-testid="human-usr_bob"]'),
          "Closing other-user popover via Escape restores focus to People row",
        );

        // Reopen self profile popover for Step 4 door & one-liner status checks
        click('[data-testid="status-pill-trigger"]');
        await tick();
        assert(!!document.querySelector('[data-testid="user-profile-popover"]'), "Status pill reopens self profile popover");

        // 3. Verify 3-section ambient presence & connected vs grace dots
        const aliceDot = document.querySelector('[data-testid="human-usr_alice"] .presence-dot');
        const bobDot = document.querySelector('[data-testid="human-usr_bob"] .presence-dot');
        const machineRow = document.querySelector('[data-testid="machine-nd_machine_1"]');
        const fieldRow = document.querySelector('[data-testid="field-cf_stage_1"]');
        assert(aliceDot?.getAttribute("data-liveness") === "connected", "Alice connected dot");
        assert(
          aliceDot?.getAttribute("aria-label")?.includes("接続中") &&
            aliceDot?.getAttribute("aria-label")?.includes("全体公開"),
          "People row PresenceRingDot exposes liveness and visibility to assistive tech: " +
            aliceDot?.getAttribute("aria-label"),
        );
        assert(bobDot?.getAttribute("data-liveness") === "grace", "Bob grace dot");
        assert(
          machineRow?.querySelector(".presence-dot")?.getAttribute("data-liveness") === "grace" &&
            machineRow?.querySelector(".presence-dot")?.getAttribute("data-visibility") === "shared" &&
            machineRow?.querySelector(".presence-dot")?.getAttribute("aria-label")?.includes("指定公開") &&
            machineRow.textContent?.includes("@mito-mac.local") &&
            machineRow.textContent?.includes("3 lanes") &&
            machineRow.textContent?.includes("Machine Agent"),
          "Machine row shows 2-axis grace/shared dot with a11y label, @handle, lane count, and Machine Agent badge",
        );

        // Hub menu (⋯) dispatches refresh and restores focus; activating People row without pointerdown mutually-excludes Hub menu
        click('[data-testid="hub-menu-trigger"]');
        await tick();
        assert(!!document.querySelector('[data-testid="hub-menu-popover"]'), "Hub menu popover opens");
        // Keyboard-only activation of People row (click without pointerdown) must close Hub menu so first Escape closes profile
        click('[data-testid="human-usr_bob"]');
        await tick();
        assert(
          !document.querySelector('[data-testid="hub-menu-popover"]') &&
            !!document.querySelector('[data-testid="user-profile-popover"]'),
          "Opening People profile mutually-excludes Hub menu even without pointerdown",
        );
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]') &&
            document.activeElement === document.querySelector('[data-testid="human-usr_bob"]'),
          "Single Escape closes profile popover and returns focus to People row",
        );
        click('[data-testid="hub-menu-trigger"]');
        await tick();
        assert(!!document.querySelector('[data-testid="hub-menu-popover"]'), "Hub menu popover reopens");
        click('[data-testid="refresh-btn"]');
        await tick();
        assert(commands.at(-1)?.cmd === "refresh", "Hub menu refresh-btn sends refresh");
        assert(!document.querySelector('[data-testid="hub-menu-popover"]'), "Hub menu closes on item click");

        // Reopen self profile popover after Hub menu dismissed it
        click('[data-testid="status-pill-trigger"]');
        await tick();

        // 3a. Clicking a Machine opens Machine Detail Inspector (addresses, lanes, endpoints, enrolled Channels)
        click('[data-testid="machine-nd_machine_1"]');
        await tick();
        const machinePane = document.querySelector('[data-testid="machine-detail-pane"]');
        assert(!!machinePane, "Clicking machine row opens machine-detail-pane");
        assert(
          document.querySelector('[data-testid="machine-direct-addr"]')?.textContent ===
            "agent@mito-mac.local" &&
            document.querySelector('[data-testid="machine-broadcast-addr"]')?.textContent ===
              "agent@machine" &&
            document.querySelector('[data-testid="machine-node-id"]')?.textContent ===
              "nd_machine_1",
          "Machine detail pane renders direct agent@<handle>, broadcast agent@machine, and nodeId",
        );
        assert(
          machinePane.textContent?.includes("192.168.1.42:12879") &&
            machinePane.textContent?.includes("稼働中 Lanes (3)") &&
            !!document.querySelector('[data-testid="machine-open-room-rm_1"]'),
          "Machine detail pane renders lanes, endpoints, and enrolled Channel link",
        );
        click('[data-testid="machine-detail-close"]');
        await tick();
        assert(
          !document.querySelector('[data-testid="machine-detail-pane"]'),
          "Closing machine detail returns to previous stage",
        );
        assert(
          fieldRow?.querySelector(".presence-dot")?.getAttribute("data-liveness") === "connected" &&
            fieldRow?.querySelector(".presence-dot")?.getAttribute("data-visibility") === "public" &&
            fieldRow.textContent?.includes("Evening Jam") &&
            fieldRow.textContent?.includes("12 人"),
          "Field row shows 2-axis connected/public dot, title, and occupancy",
        );

        // 3b. Verify 5-section order (People -> Machines -> Fields -> Channels -> Organizations),
        // Channel label, and 2-layer Field ledger + (+ Field) creation / openFieldWeb / deleteField
        const sidebarSections = [
          ...document.querySelectorAll("aside [data-testid]"),
        ]
          .map((el) => el.getAttribute("data-testid"))
          .filter((id) =>
            [
              "roster-people",
              "roster-machines",
              "roster-fields",
              "channels-section",
              "organizations-section",
            ].includes(id ?? ""),
          );
        assert(
          JSON.stringify(sidebarSections) ===
            JSON.stringify([
              "roster-people",
              "roster-machines",
              "roster-fields",
              "channels-section",
              "organizations-section",
            ]),
          "Sidebar ordered People -> Machines -> Fields -> Channels -> Organizations: " +
            JSON.stringify(sidebarSections),
        );
        assert(
          document
            .querySelector('[data-testid="channels-section"]')
            ?.textContent?.includes("Channels") &&
            document
              .querySelector('[data-testid="toggle-new-room"]')
              ?.textContent?.includes("+ Channel"),
          "Channels section and + Channel button rendered",
        );

        const savedRoomsForFieldTest = state.snapshot.rooms;
        await pushState({
          snapshot: {
            ...state.snapshot,
            rooms: [
              ...savedRoomsForFieldTest,
              {
                roomId: "rm_personal",
                name: "Personal Studio",
                orgUser: null,
                createdBy: "usr_alice",
                createdAt: "2026-12-09T00:00:00Z",
                kind: "standard",
              },
              {
                roomId: "rm_other_personal",
                name: "Bob Personal",
                orgUser: null,
                createdBy: "usr_bob",
                createdAt: "2026-12-09T00:00:00Z",
                kind: "standard",
              },
              {
                roomId: "rm_direct",
                name: "Direct DM",
                orgUser: null,
                createdBy: "usr_alice",
                createdAt: "2026-12-09T00:00:00Z",
                kind: "direct",
              },
            ],
          },
        });

        click('[data-testid="toggle-new-field"]');
        await tick();
        assert(
          document
            .querySelector('[data-testid="create-field-slug-box"]')
            ?.textContent?.includes("~"),
          "Leading ~ prefix displayed in front of Field slug input",
        );
        // Empty slug submission (no tilde/slug typed) succeeds and sends slug: ""
        setInput(
          document.querySelector('[data-testid="create-field-title"]') as HTMLInputElement,
          "Quick Private Jam",
        );
        assert(
          (
            document.querySelector(
              '[data-testid="create-field-slug"]',
            ) as HTMLInputElement
          ).placeholder === "空欄でランダム採番",
          "Private visibility shows random auto-naming placeholder",
        );
        document
          .querySelector('[data-testid="create-field-form"]')!
          .dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
        await tick();
        const emptySlugCmd = commands.at(-1);
        assert(
          emptySlugCmd?.cmd === "createField" &&
            emptySlugCmd.slug === "" &&
            emptySlugCmd.title === "Quick Private Jam",
          "Empty slug submission allowed and dispatches slug='' for server auto-naming: " +
            JSON.stringify(emptySlugCmd),
        );

        // Re-open + Field form for explicit slug + owner switch test
        click('[data-testid="toggle-new-field"]');
        await tick();
        const personalRoomSel = document.querySelector(
          '[data-testid="create-field-room"]',
        ) as HTMLSelectElement;
        const personalRoomValues = [...personalRoomSel.options].map((o) => o.value);
        assert(
          JSON.stringify(personalRoomValues) === JSON.stringify(["", "rm_personal"]),
          "Personal owner only lists own non-org standard channels: " +
            JSON.stringify(personalRoomValues),
        );
        personalRoomSel.value = "rm_personal";
        personalRoomSel.dispatchEvent(new Event("change", { bubbles: true }));
        await tick();

        setInput(
          document.querySelector('[data-testid="create-field-title"]') as HTMLInputElement,
          "Midnight Burst",
        );
        setInput(
          document.querySelector('[data-testid="create-field-slug"]') as HTMLInputElement,
          "〜Party2027",
        );
        const ownerSel = document.querySelector(
          '[data-testid="create-field-owner"]',
        ) as HTMLSelectElement;
        ownerSel.value = "chronista";
        ownerSel.dispatchEvent(new Event("change", { bubbles: true }));
        await tick();

        const orgRoomSel = document.querySelector(
          '[data-testid="create-field-room"]',
        ) as HTMLSelectElement;
        const orgRoomValues = [...orgRoomSel.options].map((o) => o.value);
        assert(
          orgRoomSel.value === "" &&
            JSON.stringify(orgRoomValues) === JSON.stringify(["", "rm_1"]),
          "Switching Field owner resets room draft and lists only org standard channels: value=" +
            orgRoomSel.value +
            " options=" +
            JSON.stringify(orgRoomValues),
        );
        orgRoomSel.value = "rm_1";
        orgRoomSel.dispatchEvent(new Event("change", { bubbles: true }));
        const visSel = document.querySelector(
          '[data-testid="create-field-visibility"]',
        ) as HTMLSelectElement;
        visSel.value = "public";
        visSel.dispatchEvent(new Event("change", { bubbles: true }));
        await tick();
        document
          .querySelector('[data-testid="create-field-form"]')!
          .dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
        await tick();
        const createFieldCmd = commands.at(-1);
        assert(
          createFieldCmd?.cmd === "createField" &&
            createFieldCmd.handle === "chronista" &&
            createFieldCmd.slug === "party2027" &&
            createFieldCmd.title === "Midnight Burst" &&
            createFieldCmd.visibility === "public" &&
            createFieldCmd.roomId === "rm_1",
          "createField normalizes fullwidth tilde and sends canonical payload: " +
            JSON.stringify(createFieldCmd),
        );

        await pushState({
          snapshot: {
            ...state.snapshot,
            rooms: savedRoomsForFieldTest,
            fieldRecords: [
              {
                fieldId: "fld_party",
                ownerUser: "usr_org1",
                ownerHandle: "chronista",
                slug: "party2027",
                canonicalAddress: "@chronista~party2027",
                title: "Midnight Burst",
                description: null,
                visibility: "public",
                roomId: "rm_1",
                liveness: "offline",
                graceUntil: null,
                occupancy: null,
                performer: null,
                createdBy: "usr_alice",
                createdAt: "2026-12-28T00:00:00Z",
                updatedAt: "2026-12-28T00:00:00Z",
              },
            ],
          },
        });
        assert(
          document
            .querySelector('[data-testid="field-@chronista~party2027"]')
            ?.textContent?.includes("@chronista~party2027") &&
            !!document.querySelector('[data-testid="field-cf_stage_1"]') &&
            document
              .querySelector('[data-testid="roster-fields"] h2')
              ?.textContent?.includes("Fields (2)"),
          "2-layer FieldRecord row rendered alongside unmatched live FieldEntry with total count Fields (2)",
        );
        click('[data-testid="open-field-party2027"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "openFieldWeb" &&
            commands.at(-1)?.canonicalAddress === "@chronista~party2027",
          "openFieldWeb command dispatched",
        );
        click('[data-testid="delete-field-party2027"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "deleteField" &&
            commands.at(-1)?.field === "fld_party",
          "deleteField command dispatched for owner/admin",
        );

        // 4. Door switch: private -> shared (org + room audience chips) -> public -> off
        setInput(
          document.querySelector('[data-testid="presence-status-input"]') as HTMLInputElement,
          "静かに作業中",
        );
        click('[data-testid="door-private"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "setMyPresence" &&
            commands.at(-1)?.visibility === "private" &&
            commands.at(-1)?.statusText === "静かに作業中" &&
            commands.at(-1)?.app === null,
          "door-private sends setMyPresence(private) with app=null",
        );

        click('[data-testid="door-shared"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "setMyPresence" &&
            commands.at(-1)?.visibility === "shared" &&
            Array.isArray(commands.at(-1)?.audienceGroups) &&
            commands.at(-1)?.audienceGroups.includes("usr_org1") &&
            commands.at(-1)?.audienceGroups.includes("rm_1"),
          "door-shared sends setMyPresence(shared) with all joined orgs and channels",
        );
        await pushState({
          snapshot: {
            ...state.snapshot,
            myPresence: {
              summary: { statusText: "静かに作業中", app: null },
              visibility: "shared",
              audience: { users: [], machines: [], groups: ["rm_1"] },
            },
            frontDoorShowPresence: false,
          },
        });
        const sharedPillEl = document.querySelector('[data-testid="status-pill-trigger"]')!;
        assert(
          (sharedPillEl.textContent ?? "").includes("@mito") &&
            (sharedPillEl.textContent ?? "").includes("静かに作業中") &&
            !(sharedPillEl.textContent ?? "").includes("指定公開") &&
            (sharedPillEl.getAttribute("aria-label") ?? "").includes("指定公開"),
          "Non-vacuous shared-visibility pill check: visible text shows @mito + statusText and omits 指定公開, while aria-label includes 指定公開",
        );
        assert(
          (document.querySelector('[data-testid="presence-exposure"]')?.textContent ?? "").includes("公開先: #Atelier"),
          "presence-exposure previews shared audience targets",
        );
        assert(
          (document.querySelector('[data-testid="presence-exposure"]')?.textContent ?? "").includes("/@mito: 非掲載"),
          "presence-exposure reflects frontDoorShowPresence=false",
        );
        click('[data-testid="audience-org-chronista"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "setMyPresence" &&
            commands.at(-1)?.audienceGroups.includes("usr_org1") &&
            commands.at(-1)?.audienceGroups.includes("rm_1"),
          "Toggling org audience chip adds org.usrId to audienceGroups",
        );

        click('[data-testid="door-public"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "setMyPresence" && commands.at(-1)?.visibility === "public",
          "door-public sends setMyPresence(public)",
        );
        await pushState({
          snapshot: {
            ...state.snapshot,
            myPresence: {
              summary: { statusText: "静かに作業中", app: "hub" },
              visibility: "public",
              audience: null,
            },
            frontDoorShowPresence: true,
          },
        });
        const pubExposure = document.querySelector('[data-testid="presence-exposure"]')?.textContent ?? "";
        assert(
          pubExposure.includes("全員に表示（未ログイン含む）") &&
            pubExposure.includes("公開ページにも表示中"),
          "presence-exposure shows public reach and front door toggle ON state",
        );

        click('[data-testid="door-off"]');
        await tick();
        assert(commands.at(-1)?.cmd === "clearMyPresence", "door-off sends clearMyPresence");

        // 5. Invites accept & Room unread pill
        assert(
          document.querySelector('[data-testid="room-unread-rm_1"]')?.textContent?.trim() === "2",
          "Unread pill shows lastSeq - readSeq = 2",
        );
        // 招待トレイは @orgHandle / Room 名を出し、ID は出さない（コマンドは ID のまま）
        const orgInviteRow = document.querySelector('[data-testid="org-invite-usr_org2"]')?.textContent ?? "";
        assert(orgInviteRow.includes("@studio"), "Org invite shows @orgHandle: " + orgInviteRow);
        assert(orgInviteRow.includes("from @bob"), "Org invite shows inviter handle: " + orgInviteRow);
        assert(!orgInviteRow.includes("usr_"), "Org invite hides usr_ ids: " + orgInviteRow);
        const roomInviteRow = document.querySelector('[data-testid="room-invite-rm_2"]')?.textContent ?? "";
        assert(roomInviteRow.includes("Backroom"), "Room invite shows roomName: " + roomInviteRow);
        assert(!roomInviteRow.includes("rm_2"), "Room invite hides room id when name is known: " + roomInviteRow);
        click('[data-testid="accept-org-usr_org2"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "acceptOrgInvite" && commands.at(-1)?.handle === "usr_org2",
          "acceptOrgInvite sent",
        );
        click('[data-testid="accept-room-rm_2"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "acceptRoomInvite" && commands.at(-1)?.roomId === "rm_2",
          "acceptRoomInvite sent",
        );

        // 5b. @org 管理カード: メンバー一覧・招待中一覧（取消）・権限で出し分け・日本語エラー
        click('[data-testid="org-chip-chronista"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "getOrgDetail" && commands.at(-1)?.handle === "chronista",
          "Opening @org card fetches getOrgDetail",
        );
        assert(
          !!document.querySelector('[data-testid="org-invite-form"]'),
          "Owner sees invite form from snapshot.orgs role before detail arrives",
        );
        assert(
          !!document.querySelector('[data-testid="org-members-loading"]'),
          "Members list shows loading until orgDetails arrives",
        );
        await pushState({
          orgDetails: {
            chronista: {
              ...state.snapshot.orgs[0]!,
              members: [
                { memberUser: "usr_alice", role: "owner", joinedAt: "t" },
                { memberUser: "usr_dan", role: "admin", joinedAt: "t", memberHandle: "dan" },
              ],
              invites: [
                {
                  orgUser: "usr_org1",
                  roomId: null,
                  inviteeUser: "usr_bob",
                  inviterUser: "usr_alice",
                  role: "member",
                  createdAt: "t",
                  orgHandle: "chronista",
                  inviteeHandle: "bob",
                },
              ],
            },
          },
        });
        const orgMemberRow = (id: string) =>
          document.querySelector('[data-testid="org-member-' + id + '"]')?.textContent ?? "";
        assert(
          orgMemberRow("usr_alice").includes("@mito") && orgMemberRow("usr_alice").includes("owner"),
          "Org member: self resolved to @me.handle with role badge: " + orgMemberRow("usr_alice"),
        );
        assert(
          orgMemberRow("usr_dan").includes("@dan") && orgMemberRow("usr_dan").includes("admin"),
          "Org member: memberHandle with role badge: " + orgMemberRow("usr_dan"),
        );
        const pendingRow = document.querySelector('[data-testid="org-pending-usr_bob"]')?.textContent ?? "";
        assert(pendingRow.includes("@bob") && !pendingRow.includes("usr_bob"), "Pending invite shows @handle: " + pendingRow);
        await pushState({
          snapshot: {
            ...state.snapshot,
            orgs: state.snapshot.orgs.map((o) => ({ ...o, role: "admin" })),
          },
        });
        click('[data-testid="cancel-org-invite-usr_bob"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "cancelOrgInvite" &&
            commands.at(-1)?.handle === "chronista" &&
            commands.at(-1)?.user === "usr_bob",
          "Admin cancel sends cancelOrgInvite(orgHandle, inviteeUser)",
        );

        for (const fn of listeners) {
          fn({ kind: "commandResult", requestId: "req_x", cmd: "inviteOrgMember", ok: false, error: "hub: conflict" });
        }
        await tick();
        const conflictNotice = document.querySelector('[data-testid="lobby-notice"]')?.textContent ?? "";
        assert(
          conflictNotice.includes("すでにメンバー、または招待済みです") && !conflictNotice.includes("hub: conflict"),
          "Invite conflict is shown in plain Japanese: " + conflictNotice,
        );

        // member 権限: 招待フォーム・取消ボタンを出さない（一覧は見える）
        await pushState({
          snapshot: {
            ...state.snapshot,
            orgs: state.snapshot.orgs.map((o) => ({ ...o, role: "member" })),
          },
        });
        assert(!document.querySelector('[data-testid="org-invite-form"]'), "Member does not see invite form");
        assert(!document.querySelector('[data-testid="cancel-org-invite-usr_bob"]'), "Member does not see cancel button");
        assert(orgMemberRow("usr_dan").includes("@dan"), "Member still sees member list");
        // Org から外れた（一覧から消えた）らカードも閉じ、戻ってきても勝手に開かない
        const orgsBeforeRemoval = state.snapshot.orgs.map((o) => ({ ...o, role: "owner" }));
        await pushState({ snapshot: { ...state.snapshot, orgs: [] }, orgDetails: {} });
        assert(!document.querySelector('[data-testid="org-manage-card"]'), "Org card closes when org leaves snapshot.orgs");
        await pushState({ snapshot: { ...state.snapshot, orgs: orgsBeforeRemoval } });
        assert(!document.querySelector('[data-testid="org-manage-card"]'), "Org card stays closed after org returns");
        click('[data-testid="org-chip-chronista"]');
        await tick();
        assert(!!document.querySelector('[data-testid="org-manage-card"]'), "Org card reopens on chip click");
        click('[data-testid="org-chip-chronista"]');
        await tick();
        assert(!document.querySelector('[data-testid="org-manage-card"]'), "Org card closes on second chip click");

        // 6. Select Room -> automatic markRead -> sendMessage with target "agent@machine" -> tombstone -> drawer -> RoomRevoked
        click('[data-testid="room-item-rm_1"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "selectRoom" && commands.at(-1)?.roomId === "rm_1",
          "selectRoom sent",
        );

        await pushState({
          activeRoomDetail: {
            roomId: "rm_1",
            name: "Atelier",
            orgUser: "usr_org1",
            createdBy: "usr_alice",
            createdAt: "2026-12-09T00:00:00Z",
            members: [
              { memberUser: "usr_alice", role: "owner", joinedAt: "2026-12-09T00:00:00Z" },
              { memberUser: "usr_carol", role: "member", joinedAt: "2026-12-09T00:00:00Z", memberHandle: "carol" },
              { memberUser: "usr_nameless", role: "member", joinedAt: "2026-12-09T00:00:00Z" },
            ],
            machines: [],
            invites: [],
          },
          snapshot: {
            ...state.snapshot,
            activeRoom: {
              roomId: "rm_1",
              lastSeq: 2,
              readSeq: 0,
              subscribed: true,
              messages: [
                {
                  msgId: "msg_1",
                  roomId: "rm_1",
                  seq: 1,
                  senderKind: "human",
                  senderId: "usr_bob",
                  body: "こんにちは",
                  target: null,
                  deleted: false,
                  createdAt: "2026-12-09T01:00:00Z",
                  deletedAt: null,
                  senderHandle: "bob",
                },
                {
                  msgId: "msg_2",
                  roomId: "rm_1",
                  seq: 2,
                  senderKind: "machine",
                  senderId: "nd_machine_1",
                  body: "CI 通過しました",
                  target: null,
                  deleted: false,
                  createdAt: "2026-12-09T01:01:00Z",
                  deletedAt: null,
                },
              ],
            },
          },
        });

        assert(
          commands.some((c) => c.cmd === "markRead" && c.roomId === "rm_1" && c.seq === 2),
          "Opening room with delivered messages automatically calls markRead(rm_1, 2)",
        );
        assert(
          document.querySelector('[data-testid="msg-seq-2"]')?.getAttribute("data-sender-kind") === "machine",
          "Machine message rendered with machine sender kind",
        );

        // Resolved @bob handle enables openFrontDoorWeb in other-user profile, preserves DOM node & focus return across humans push, and departure auto-closes popover
        click('[data-testid="human-usr_bob"]');
        await tick();
        const bobRowBeforePush = document.querySelector('[data-testid="human-usr_bob"]');
        const frontDoorBtnBefore = document.querySelector('[data-testid="open-front-door-full-btn"]');
        assert(
          document.querySelector('[data-testid="user-profile-popover"]')?.textContent?.includes("@bob") &&
            document
              .querySelector('[data-testid="user-profile-popover"]')
              ?.getAttribute("aria-label")
              ?.includes("@bob") &&
            !!frontDoorBtnBefore,
          "Other-user profile resolves @bob in content & dialog aria-label and shows front-door button",
        );
        await pushState({
          snapshot: {
            ...state.snapshot,
            humans: state.snapshot.humans.map((h) => (h.id === "usr_bob" ? { ...h } : h)),
          },
        });
        assert(
          document.querySelector('[data-testid="human-usr_bob"]') !== bobRowBeforePush,
          "Cloned HumanEntry push recreated People row DOM node",
        );
        assert(
          document.querySelector('[data-testid="open-front-door-full-btn"]') === frontDoorBtnBefore,
          "Other-user profile DOM node preserved across snapshot.humans refresh",
        );
        click('[data-testid="open-front-door-full-btn"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "openFrontDoorWeb" && commands.at(-1)?.handle === "bob",
          "open-front-door-full-btn sends openFrontDoorWeb(bob)",
        );
        // Escape after humans row DOM recreation must still restore focus to the live human-usr_bob button
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        await tick();
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]') &&
            document.activeElement === document.querySelector('[data-testid="human-usr_bob"]'),
          "Escape restores focus to live human-usr_bob button even after snapshot.humans recreated row DOM",
        );
        // Reopen Bob, push cloned humans again, and verify close button ALSO restores focus to live human-usr_bob button
        click('[data-testid="human-usr_bob"]');
        await tick();
        await pushState({
          snapshot: {
            ...state.snapshot,
            humans: state.snapshot.humans.map((h) => (h.id === "usr_bob" ? { ...h } : h)),
          },
        });
        click('[data-testid="close-profile-popover"]');
        await tick();
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]') &&
            document.activeElement === document.querySelector('[data-testid="human-usr_bob"]'),
          "Close button restores focus to live human-usr_bob button even after snapshot.humans recreated row DOM",
        );
        click('[data-testid="human-usr_bob"]');
        await tick();
        const savedHumansWithBob = state.snapshot.humans;
        await pushState({
          snapshot: {
            ...state.snapshot,
            humans: state.snapshot.humans.filter((h) => h.id !== "usr_bob"),
          },
        });
        assert(
          !document.querySelector('[data-testid="user-profile-popover"]'),
          "Other-user profile popover auto-closes when viewed user leaves snapshot.humans",
        );
        await pushState({
          snapshot: {
            ...state.snapshot,
            humans: savedHumansWithBob,
          },
        });

        // Room / Org で引けない他人も、カードの displayName / handle だけで名乗れる（mem_1CiZJgGtSbVuYhRyCm7mrj）
        const strangers = [
          { id: "usr_XSPboth", displayName: " Carol Doe ", handle: "carol", label: "Carol Doe (@carol)", name: "Carol Doe", initials: "CD" },
          { id: "usr_XSPhandle", displayName: "  ", handle: "dave", label: "@dave", name: "@dave", initials: "DA" },
          { id: "usr_XSPname", displayName: "Erin", handle: null, label: "Erin", name: "Erin", initials: "ER" },
          { id: "usr_XSPnone", label: "名前未設定", name: "名前未設定", initials: "?" },
        ];
        await pushState({
          snapshot: {
            ...state.snapshot,
            humans: [
              ...savedHumansWithBob,
              ...strangers.map(({ id, displayName, handle }) => ({
                id,
                owner: id,
                visibility: "public",
                audience: null,
                liveness: "connected",
                graceUntil: null,
                updatedAt: 100,
                summary: {},
                ...(displayName === undefined ? {} : { displayName }),
                ...(handle === undefined ? {} : { handle }),
              })),
            ],
          },
        });
        for (const s of strangers) {
          const row = document.querySelector('[data-testid="human-' + s.id + '"]');
          assert(
            row?.querySelector(".lobby-roster-primary")?.textContent?.trim() === s.label,
            "People row label for " + s.id + ": " + row?.textContent,
          );
          click('[data-testid="human-' + s.id + '"]');
          await tick();
          const popover = document.querySelector('[data-testid="user-profile-popover"]');
          const text = popover?.textContent ?? "";
          assert(
            popover?.querySelector(".lobby-profile-name")?.textContent?.trim() === s.name,
            "Profile name for " + s.id + ": " + text,
          );
          assert(
            (popover?.querySelector('[data-testid="other-profile-handle"]')?.textContent?.trim() ?? null) ===
              (s.id === "usr_XSPboth" ? "@carol" : null),
            "Profile shows @handle on its own line only next to a display name: " + text,
          );
          assert(
            popover?.querySelector('[data-testid="profile-avatar"]')?.textContent?.trim() === s.initials,
            "Profile initials for " + s.id + ": " + text,
          );
          assert(text.includes("オンライン"), "Profile keeps the liveness line: " + text);
          assert(
            !(row?.textContent + text + popover?.getAttribute("aria-label")).includes("XSP"),
            "Raw usr_ id never reaches the screen or the dialog label: " + text,
          );
          const door = popover?.querySelector('[data-testid="open-front-door-full-btn"]');
          assert(!!door === !!s.handle, "Front door button follows the handle for " + s.id);
          if (s.handle) {
            assert(door?.textContent?.includes("/@" + s.handle), "Front door label: " + door?.textContent);
            click('[data-testid="open-front-door-full-btn"]');
            await tick();
            assert(
              commands.at(-1)?.cmd === "openFrontDoorWeb" && commands.at(-1)?.handle === s.handle,
              "Front door opens /@" + s.handle,
            );
          }
          click('[data-testid="close-profile-popover"]');
          await tick();
        }
        await pushState({ snapshot: { ...state.snapshot, humans: savedHumansWithBob } });

        // 発言者は senderHandle → 自分 → メンバー → ID の順（usr_XXX を生で出さない）
        const senderOf = (seq: number) =>
          document.querySelector('[data-testid="msg-sender-' + seq + '"]')?.textContent?.trim();
        assert(senderOf(1) === "@bob", "Human sender shows @senderHandle: " + senderOf(1));
        assert(senderOf(2) === "nd_machine_1", "Machine sender is not treated as a human: " + senderOf(2));

        // Toggle target agent@machine and send message
        click('[data-testid="target-agent-machine"]');
        setInput(
          document.querySelector('[data-testid="message-input"]') as HTMLTextAreaElement,
          "テストを走らせて",
        );
        click('[data-testid="message-send"]');
        await tick();
        const sentCmd = commands.at(-1);
        assert(
          sentCmd?.cmd === "sendMessage" &&
            sentCmd?.roomId === "rm_1" &&
            sentCmd?.body === "テストを走らせて" &&
            sentCmd?.target === "agent@machine",
          "sendMessage includes target: agent@machine",
        );
        // Untoggle target-agent-machine
        click('[data-testid="target-agent-machine"]');
        await tick();

        // Enrolled machines with machineHandles -> renders per-machine chips, resolves @<machine> mention, and formats machine senderHandle
        await pushState({
          activeRoomDetail: {
            ...state.activeRoomDetail!,
            machines: ["nd_machine_1", "nd_machine_2"],
            machineHandles: {
              nd_machine_1: "mito-mac.local",
              nd_machine_2: "mito-mba.local",
            },
          },
          snapshot: {
            ...state.snapshot,
            activeRoom: {
              ...state.snapshot.activeRoom!,
              messages: state.snapshot.activeRoom!.messages.map((m) =>
                m.seq === 2 ? { ...m, senderHandle: "mito-mac.local" } : m,
              ),
            },
          },
        });
        assert(
          senderOf(2) === "@mito-mac.local",
          "Machine sender with senderHandle shows @mito-mac.local: " + senderOf(2),
        );
        assert(
          !!document.querySelector('[data-testid="target-machine-mito-mac.local"]'),
          "Enrolled machine chip rendered for mito-mac.local",
        );
        click('[data-testid="target-machine-mito-mac.local"]');
        setInput(
          document.querySelector('[data-testid="message-input"]') as HTMLTextAreaElement,
          "ビルド状況を教えて",
        );
        click('[data-testid="message-send"]');
        await tick();
        const sentSpecific = commands.at(-1);
        assert(
          sentSpecific?.cmd === "sendMessage" &&
            sentSpecific?.target === "agent@mito-mac.local",
          "Clicking machine chip sends target: agent@mito-mac.local",
        );
        // Untoggle machine chip and test leading @short-host auto-target vs human @carol
        click('[data-testid="target-machine-mito-mac.local"]');
        setInput(
          document.querySelector('[data-testid="message-input"]') as HTMLTextAreaElement,
          "@mito-mba バッテリー残量は？",
        );
        click('[data-testid="message-send"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "sendMessage" &&
            commands.at(-1)?.target === "agent@mito-mba.local",
          "Leading @mito-mba resolves to enrolled machine target agent@mito-mba.local",
        );
        setInput(
          document.querySelector('[data-testid="message-input"]') as HTMLTextAreaElement,
          "@carol レビューありがとう",
        );
        click('[data-testid="message-send"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "sendMessage" &&
            commands.at(-1)?.target === null,
          "Human @carol mention does not set machine target",
        );

        // Deliver seq 3 with target and verify markRead advances to 3 without remounting textarea or scroll container
        const textareaBefore = document.querySelector('[data-testid="message-input"]');
        const scrollBefore = document.querySelector('[data-testid="room-messages"]');
        await pushState({
          snapshot: {
            ...state.snapshot,
            me: { ...state.snapshot.me! },
            activeRoom: {
              ...state.snapshot.activeRoom!,
              lastSeq: 3,
              readSeq: 2,
              messages: [
                ...state.snapshot.activeRoom!.messages,
                {
                  msgId: "msg_3",
                  roomId: "rm_1",
                  seq: 3,
                  senderKind: "human",
                  senderId: "usr_alice",
                  body: "テストを走らせて",
                  target: "agent@machine",
                  deleted: false,
                  createdAt: "2026-12-09T01:02:00Z",
                  deletedAt: null,
                },
              ],
            },
          },
        });
        assert(senderOf(3) === "@mito", "Own message falls back to me.handle: " + senderOf(3));
        const textareaAfter = document.querySelector('[data-testid="message-input"]');
        const scrollAfter = document.querySelector('[data-testid="room-messages"]');
        assert(
          textareaBefore !== null && textareaBefore === textareaAfter,
          "message-input textarea DOM node identity preserved across HostPush::State",
        );
        assert(
          scrollBefore !== null && scrollBefore === scrollAfter,
          "room-messages scroll container DOM node identity preserved across HostPush::State",
        );
        assert(
          document.querySelector('[data-testid="msg-target-3"]')?.textContent?.includes("agent@machine"),
          "Target chip rendered on message #3",
        );
        assert(
          commands.some((c) => c.cmd === "markRead" && c.roomId === "rm_1" && c.seq === 3),
          "markRead advances to seq 3 with roomId rm_1",
        );

        // Delete message #3 -> tombstone replaces without body or target
        click('[data-testid="delete-msg-msg_3"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "deleteMessage" && commands.at(-1)?.msgId === "msg_3",
          "deleteMessage sent",
        );

        await pushState({
          snapshot: {
            ...state.snapshot,
            activeRoom: {
              ...state.snapshot.activeRoom!,
              readSeq: 3,
              messages: state.snapshot.activeRoom!.messages.map((m) =>
                m.seq === 3
                  ? { ...m, body: null, target: null, deleted: true, deletedAt: "2026-12-09T01:03:00Z" }
                  : m,
              ),
            },
          },
        });
        const msg3 = document.querySelector('[data-testid="msg-seq-3"]')!;
        assert(msg3.getAttribute("data-tombstone") === "true", "Tombstone marked");
        assert(msg3.textContent?.includes("削除されたメッセージ"), "Tombstone text shown");
        assert(!msg3.textContent?.includes("テストを走らせて"), "Deleted body purged");
        assert(!document.querySelector('[data-testid="msg-target-3"]'), "Deleted target chip purged");

        // Room details drawer -> quick enroll Machine & leave-room error guard
        click('[data-testid="room-drawer-toggle"]');
        await tick();
        assert(!!document.querySelector('[data-testid="room-drawer"]'), "Room drawer opened");
        const memberText = (id: string) =>
          document.querySelector('[data-testid="member-' + id + '"]')?.textContent?.trim();
        assert(memberText("usr_alice") === "@mito", "Member list: self falls back to me.handle");
        assert(memberText("usr_carol") === "@carol", "Member list: memberHandle shown");
        assert(memberText("usr_nameless") === "usr_nameless", "Member list: id fallback without handle");
        click('[data-testid="quick-enroll-nd_machine_1"]');
        await tick();
        assert(
          commands.at(-1)?.cmd === "addMachine" && commands.at(-1)?.nodeId === "nd_machine_1",
          "Quick enroll Machine sent addMachine",
        );

        // Regression (c): leave-room-btn keeps drawer open and does not deselect room on failure
        nextSendOutcome = { ok: false, error: "最後の owner は退出できません" };
        const countBeforeFailedLeave = commands.length;
        click('[data-testid="leave-room-btn"]');
        await tick();
        assert(
          commands.length === countBeforeFailedLeave + 1 &&
            commands.at(-1)?.cmd === "removeRoomMember" &&
            !!document.querySelector('[data-testid="room-drawer"]'),
          "Failed removeRoomMember keeps room drawer open and skips selectRoom(null)",
        );

        // RoomRevoked -> returns to lobby quietly with notice
        await pushState({
          activeRoomDetail: null,
          snapshot: {
            ...state.snapshot,
            rooms: [],
            activeRoom: null,
          },
        });
        await pushEvent({ type: "roomRevoked", roomId: "rm_1" });
        assert(!!document.querySelector('[data-testid="no-active-room"]'), "Returned to empty room stage");
        assert(
          document.querySelector('[data-testid="lobby-notice"]')?.textContent?.includes("rm_1"),
          "RoomRevoked gentle notice displayed",
        );

        // Regression (a): stale roomId rm_1 was pruned from sharedGroups when rooms became []
        if (!document.querySelector('[data-testid="user-profile-popover"]')) {
          click('[data-testid="status-pill-trigger"]');
          await tick();
        }
        click('[data-testid="door-shared"]');
        await tick();
        const sharedAfterRevoke = commands.at(-1);
        assert(
          sharedAfterRevoke?.cmd === "setMyPresence" &&
            sharedAfterRevoke?.visibility === "shared" &&
            Array.isArray(sharedAfterRevoke?.audienceGroups) &&
            sharedAfterRevoke.audienceGroups.includes("usr_org1") &&
            !sharedAfterRevoke.audienceGroups.includes("rm_1"),
          "Stale rm_1 pruned from sharedGroups after room revocation",
        );

        // Regression (a2): notice is also surfaced inside user-profile-popover, and logging out resets sharedGroups, statusDraft & other-user profile popover
        for (const fn of listeners) {
          fn({ kind: "commandResult", requestId: "req_disp", cmd: "updateDisplayName", ok: false, error: "表示名が長すぎます" });
        }
        await tick();
        assert(
          document.querySelector('[data-testid="profile-popover-notice"]')?.textContent?.includes("表示名が長すぎます"),
          "Notice banner also visible inside open user-profile-popover",
        );
        assert(
          document.querySelectorAll('[role="alert"]').length === 1,
          "Only one live-region role=alert active while user-profile-popover is open",
        );
        // Disconnected/reconnecting connection liveness matches between status-pill-trigger and presence-exposure dot
        await pushState({
          snapshot: {
            ...state.snapshot,
            connection: { state: "disconnected" },
          },
        });
        assert(
          document
            .querySelector('[data-testid="status-pill-trigger"] .presence-ring-dot')
            ?.getAttribute("data-liveness") === "offline" &&
            document
              .querySelector('[data-testid="presence-exposure"] .presence-ring-dot')
              ?.getAttribute("data-liveness") === "offline",
          "Status pill and presence-exposure dots both reflect offline liveness when disconnected",
        );
        await pushState({
          snapshot: {
            ...state.snapshot,
            connection: { state: "connected" },
          },
        });
        setInput(
          document.querySelector('[data-testid="presence-status-input"]') as HTMLInputElement,
          "前のセッションの下書き",
        );
        // Failed door switch preserves statusEdited dirty draft
        nextSendOutcome = { ok: false, error: "通信エラー" };
        click('[data-testid="door-private"]');
        await tick();
        const pillTriggerEl = document.querySelector('[data-testid="status-pill-trigger"]')!;
        assert(
          !!pillTriggerEl.querySelector(".lobby-status-pill-dirty") &&
            (pillTriggerEl.getAttribute("aria-label") ?? "").includes("未保存の変更あり") &&
            (pillTriggerEl.getAttribute("aria-label") ?? "").includes("全体公開") &&
            (pillTriggerEl.getAttribute("aria-label") ?? "").includes("接続中"),
          "Failed selectDoor preserves dirty draft and rendered status pill exposes full aria-label: " +
            pillTriggerEl.getAttribute("aria-label"),
        );
        click('[data-testid="human-usr_bob"]');
        await tick();
        assert(
          document.querySelector('[data-testid="user-profile-popover"]')?.textContent?.includes("離席"),
          "activeOtherProfile open right before logout (non-vacuous logout reset check)",
        );
        click('[data-testid="hub-menu-trigger"]');
        await tick();
        click('[data-testid="logout-btn"]');
        await tick();
        assert(commands.at(-1)?.cmd === "logout", "Hub menu logout-btn sends logout");
        // Re-open Bob's profile right before loggedOut state arrives, AND include usr_bob in re-login humans so departure effect cannot mask logout reset
        const bobEntryBeforeLogout = state.snapshot.humans.find((h) => h.id === "usr_bob")!;
        click('[data-testid="human-usr_bob"]');
        await tick();
        assert(!!document.querySelector('[data-testid="user-profile-popover"]'), "Other-user popover open before loggedOut push");
        await pushState({
          auth: { status: "loggedOut", error: null },
          snapshot: createEmptyHostState().snapshot,
        });
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Profile popover closed on logout");
        await pushState({
          auth: { status: "loggedIn", error: null },
          snapshot: {
            ...createEmptyHostState().snapshot,
            connection: { state: "connected" },
            me: {
              usrId: "usr_carol",
              handle: "carol",
              displayName: "Carol",
              canonicalPath: "/@carol",
              creoSub: "auth0|carol",
              handleChangedAt: null,
              reservedHandle: null,
            },
            humans: [bobEntryBeforeLogout],
            rooms: [
              {
                roomId: "rm_fresh",
                name: "Fresh",
                orgUser: null,
                createdBy: "usr_carol",
                createdAt: "2026-12-09T02:00:00Z",
              },
            ],
          },
        });
        assert(!document.querySelector('[data-testid="user-profile-popover"]'), "Existing @handle user starts with closed popover");
        click('[data-testid="status-pill-trigger"]');
        await tick();
        assert(
          (document.querySelector('[data-testid="presence-status-input"]') as HTMLInputElement).value === "",
          "statusDraft cleared across logout",
        );
        click('[data-testid="door-shared"]');
        await tick();
        const freshShared = commands.at(-1);
        assert(
          freshShared?.cmd === "setMyPresence" &&
            JSON.stringify(freshShared?.audienceGroups) === JSON.stringify(["rm_fresh"]) &&
            freshShared?.statusText === null,
          "sharedGroups & statusText reset cleanly across logout",
        );

        dispose();

        // 7. Verify createWryBridge() IPC roundtrip
        const ipcSent: any[] = [];
        window.ipc = {
          postMessage(raw: string) {
            const msg = JSON.parse(raw);
            ipcSent.push(msg);
            const failing = msg.cmd === "inviteOrgMember";
            queueMicrotask(() => {
              window.__LOBBY_PUSH__?.({
                kind: "commandResult",
                requestId: msg.requestId,
                ok: !failing,
                error: failing ? "hub: conflict" : null,
              });
            });
          },
        };
        const wryBridge = createWryBridge();
        await tick();
        assert(ipcSent[0]?.cmd === "ready", "createWryBridge sends ready on init");
        const outcome = await wryBridge.send({ cmd: "refresh" });
        assert(outcome.ok && ipcSent.at(-1)?.cmd === "refresh", "createWryBridge resolves commandResult");
        const seenResults: any[] = [];
        wryBridge.subscribe((push) => {
          if (push.kind === "commandResult") seenResults.push(push);
        });
        const failed = await wryBridge.send({ cmd: "inviteOrgMember", handle: "chronista", user: "bob", role: "member" });
        assert(!failed.ok && failed.error === "hub: conflict", "createWryBridge resolves failed commandResult");
        assert(
          seenResults.at(-1)?.cmd === "inviteOrgMember",
          "createWryBridge annotates commandResult with the originating cmd",
        );

        // Deleted human senders render as 「退会済みユーザー」 without affecting machine messages.
        assert(
          senderLabel(
            {
              msgId: "msg_del_h",
              roomId: "rm_1",
              seq: 1,
              senderKind: "human",
              senderId: "deleted",
              body: "hi",
              target: null,
              deleted: false,
              createdAt: "2026-12-31T00:00:00Z",
              deletedAt: null,
            },
            null,
          ) === "退会済みユーザー",
          "senderLabel renders deleted human as 退会済みユーザー",
        );
        assert(
          senderLabel(
            {
              msgId: "msg_del_m",
              roomId: "rm_1",
              seq: 2,
              senderKind: "machine",
              senderId: "deleted",
              body: "hi",
              target: null,
              deleted: false,
              createdAt: "2026-12-31T00:00:00Z",
              deletedAt: null,
            },
            null,
          ) === "deleted",
          "senderLabel does not rewrite machine senderId=deleted to 退会済みユーザー",
        );

        // STORE-2: Terms gate, message report/immediate local hide, and block/unblock.
        {
          const modRoot = document.createElement("div");
          document.body.appendChild(modRoot);
          const sentMod: any[] = [];
          const listenersMod = new Set<(push: any) => void>();
          let modState = createEmptyHostState();
          modState.auth = { status: "loggedIn", error: null };
          modState.snapshot.connection = { state: "connected" };
          modState.snapshot.me = {
            usrId: "usr_me",
            handle: "me",
            displayName: "Me",
            canonicalPath: "/@me",
            creoSub: "sub_me",
            handleChangedAt: null,
            reservedHandle: null,
            termsAcceptedAt: null,
            termsVersion: null,
            requiredTermsVersion: "1.0",
          };
          const emitMod = (next: any) => {
            modState = next;
            for (const fn of listenersMod) fn({ kind: "state", state: modState });
          };
          const modBridge = {
            getState: () => modState,
            subscribe: (fn: (p: any) => void) => {
              listenersMod.add(fn);
              return () => listenersMod.delete(fn);
            },
            send: async (cmd: any) => {
              sentMod.push(cmd);
              if (cmd.cmd === "acceptTerms") {
                emitMod({
                  ...modState,
                  snapshot: {
                    ...modState.snapshot,
                    me: {
                      ...modState.snapshot.me!,
                      termsAcceptedAt: "2027-01-01T00:00:00Z",
                      termsVersion: "1.0",
                    },
                  },
                });
              }
              return { ok: true, error: null };
            },
          };
          const disposeMod = render(() => <LobbySurface bridge={modBridge} />, modRoot);
          await tick();
          assert(modRoot.querySelector('[data-testid="terms-agreement-stage"]'), "terms gate shown");
          (modRoot.querySelector('[data-testid="terms-stage-checkbox"]') as HTMLInputElement).click();
          await tick();
          (modRoot.querySelector('[data-testid="terms-stage-submit"]') as HTMLElement).click();
          await tick();
          assert(sentMod.some((c) => c.cmd === "acceptTerms"), "acceptTerms sent");
          assert(!modRoot.querySelector('[data-testid="terms-agreement-stage"]'), "terms gate cleared");

          emitMod({
            ...modState,
            snapshot: {
              ...modState.snapshot,
              rooms: [
                {
                  roomId: "rm_mod",
                  name: "mod",
                  orgUser: null,
                  createdBy: "usr_me",
                  createdAt: "2027-01-01T00:00:00Z",
                  kind: "standard",
                },
              ],
              activeRoom: {
                roomId: "rm_mod",
                lastSeq: 2,
                readSeq: 2,
                subscribed: true,
                messages: [
                  {
                    msgId: "msg_b",
                    roomId: "rm_mod",
                    seq: 1,
                    senderKind: "human",
                    senderId: "usr_bob",
                    body: "bad text",
                    target: null,
                    deleted: false,
                    createdAt: "2027-01-01T00:00:00Z",
                    deletedAt: null,
                    senderHandle: "bob",
                  },
                  {
                    msgId: "msg_c",
                    roomId: "rm_mod",
                    seq: 2,
                    senderKind: "human",
                    senderId: "usr_carol",
                    body: "blocked text",
                    target: null,
                    deleted: false,
                    createdAt: "2027-01-01T00:00:01Z",
                    deletedAt: null,
                    senderHandle: "carol",
                  },
                ],
              },
              blockedUsers: [
                {
                  usrId: "usr_carol",
                  handle: "carol",
                  displayName: "Carol",
                  createdAt: "2027-01-01T00:00:00Z",
                },
              ],
            },
          });
          await tick();
          assert(modRoot.querySelector('[data-testid="msg-seq-1"]'), "unblocked msg visible");
          assert(!modRoot.querySelector('[data-testid="msg-seq-2"]'), "blocked msg hidden");

          (modRoot.querySelector('[data-testid="report-msg-msg_b"]') as HTMLElement).click();
          await tick();
          assert(modRoot.querySelector('[data-testid="report-dialog"]'), "report dialog open");
          (modRoot.querySelector('[data-testid="report-submit-btn"]') as HTMLElement).click();
          await tick();
          assert(sentMod.some((c) => c.cmd === "reportMessage" && c.msgId === "msg_b"), "reportMessage sent");
          assert(!modRoot.querySelector('[data-testid="msg-seq-1"]'), "reported msg hidden immediately");
          assert(modRoot.querySelector('[data-testid="post-report-block-dialog"]'), "post-report block offer shown");
          (modRoot.querySelector('[data-testid="post-report-block-confirm"]') as HTMLElement).click();
          await tick();
          assert(sentMod.some((c) => c.cmd === "blockUser" && c.user === "usr_bob"), "blockUser sent");
          disposeMod();
          modRoot.remove();
        }

        // 13. M-8 & M-14: double-send guard, draft preservation, failure restore, per-room drafts, visibility-gated markRead + retry
        {
          const uxRoot = document.createElement("div");
          document.body.appendChild(uxRoot);
          const sentUx: UiCommandPayload[] = [];
          const uxListeners = new Set<(push: HostPush) => void>();
          let resolveSend: ((r: { ok: boolean; error: string | null }) => void) | null = null;
          let failNextMarkRead = false;
          let uxState: LobbyHostState = {
            ...createEmptyHostState(),
            auth: { status: "loggedIn", error: null },
            snapshot: {
              ...createEmptyHostState().snapshot,
              connection: { state: "connected" },
              me: {
                usrId: "usr_me",
                handle: "me",
                displayName: "Me",
                canonicalPath: "/@me",
                creoSub: "sub_me",
                handleChangedAt: null,
                reservedHandle: null,
                termsVersion: "1.0",
                requiredTermsVersion: "1.0",
              },
              rooms: [
                { roomId: "rm_a", name: "A", orgUser: null, createdBy: "usr_me", createdAt: "t" },
                { roomId: "rm_b", name: "B", orgUser: null, createdBy: "usr_me", createdAt: "t" },
              ],
              activeRoom: {
                roomId: "rm_a",
                lastSeq: 1,
                readSeq: 0,
                subscribed: true,
                messages: [
                  {
                    msgId: "m1",
                    roomId: "rm_a",
                    seq: 1,
                    senderKind: "human",
                    senderId: "usr_other",
                    body: "hi",
                    target: null,
                    deleted: false,
                    createdAt: "t",
                    deletedAt: null,
                  },
                ],
              },
            },
          };
          const uxBridge: LobbyBridge = {
            getState: () => uxState,
            subscribe: (fn) => {
              uxListeners.add(fn);
              return () => uxListeners.delete(fn);
            },
            send: (cmd) => {
              sentUx.push(cmd);
              if (cmd.cmd === "sendMessage") {
                return new Promise((resolve) => {
                  resolveSend = resolve;
                });
              }
              if (cmd.cmd === "markRead") {
                if (failNextMarkRead) {
                  failNextMarkRead = false;
                  return Promise.resolve({ ok: false, error: "offline" });
                }
                return Promise.resolve({ ok: true, error: null });
              }
              return Promise.resolve({ ok: true, error: null });
            },
          };
          const pushUx = async (next: LobbyHostState) => {
            uxState = next;
            for (const fn of uxListeners) fn({ kind: "state", state: next });
            await tick();
          };
          const disposeUx = render(() => <LobbySurface bridge={uxBridge} />, uxRoot);
          await tick();

          // Hide window before pushing seq=2 -> markRead must NOT fire while hidden
          const markCountAfterInitial = sentUx.filter((c) => c.cmd === "markRead").length;
          assert(markCountAfterInitial === 1, "initial markRead attempted while visible");
          window.__LOBBY_VISIBILITY__?.(false);
          await tick();
          await pushUx({
            ...uxState,
            snapshot: {
              ...uxState.snapshot,
              activeRoom: {
                ...uxState.snapshot.activeRoom!,
                lastSeq: 2,
                messages: [
                  ...uxState.snapshot.activeRoom!.messages,
                  {
                    msgId: "m2",
                    roomId: "rm_a",
                    seq: 2,
                    senderKind: "human",
                    senderId: "usr_other",
                    body: "unread",
                    target: null,
                    deleted: false,
                    createdAt: "t",
                    deletedAt: null,
                  },
                ],
              },
            },
          });
          assert(
            sentUx.filter((c) => c.cmd === "markRead" && c.seq === 2).length === 0,
            "hidden window must not advance markRead",
          );
          window.__LOBBY_VISIBILITY__?.(true);
          await tick();
          assert(
            sentUx.filter((c) => c.cmd === "markRead" && c.seq === 2).length === 1,
            "becoming visible fires markRead(seq=2)",
          );
          // Fail seq=3, emit matching commandResult, verify no error notice & backoff blocks state-push bypass
          failNextMarkRead = true;
          await pushUx({
            ...uxState,
            snapshot: {
              ...uxState.snapshot,
              activeRoom: {
                ...uxState.snapshot.activeRoom!,
                lastSeq: 3,
                messages: [
                  ...uxState.snapshot.activeRoom!.messages,
                  {
                    msgId: "m3",
                    roomId: "rm_a",
                    seq: 3,
                    senderKind: "human",
                    senderId: "usr_other",
                    body: "retry",
                    target: null,
                    deleted: false,
                    createdAt: "t",
                    deletedAt: null,
                  },
                ],
              },
            },
          });
          for (const fn of uxListeners) {
            fn({ kind: "commandResult", cmd: "markRead", ok: false, error: "offline" });
          }
          await tick();
          assert(
            sentUx.filter((c) => c.cmd === "markRead" && c.seq === 3).length === 1,
            "initial markRead(seq=3) attempted once",
          );
          assert(
            !(uxRoot.textContent ?? "").includes("現在オフラインです"),
            "markRead failure must not surface error notice banner",
          );
          // Repeated state pushes during backoff must NOT bypass the retry timer
          await pushUx({ ...uxState });
          await pushUx({ ...uxState });
          await new Promise((r) => setTimeout(r, 150));
          await tick();
          assert(
            sentUx.filter((c) => c.cmd === "markRead" && c.seq === 3).length === 1,
            "state pushes during backoff must not bypass markRead retry timer",
          );
          // Quiet-room retry fires after 1.5s backoff elapses
          await new Promise((r) => setTimeout(r, 1650));
          await tick();
          assert(
            sentUx.filter((c) => c.cmd === "markRead" && c.seq === 3).length === 2,
            "failed markRead(seq=3) retries after backoff delay elapses",
          );
          // Opening report modal suppresses markRead
          const reportBtn = uxRoot.querySelector('[data-testid="report-msg-m3"]') as HTMLElement | null;
          if (reportBtn) {
            reportBtn.click();
            await tick();
            await pushUx({
              ...uxState,
              snapshot: {
                ...uxState.snapshot,
                activeRoom: {
                  ...uxState.snapshot.activeRoom!,
                  lastSeq: 4,
                  messages: [
                    ...uxState.snapshot.activeRoom!.messages,
                    {
                      msgId: "m4",
                      roomId: "rm_a",
                      seq: 4,
                      senderKind: "human",
                      senderId: "usr_other",
                      body: "during-report",
                      target: null,
                      deleted: false,
                      createdAt: "t",
                      deletedAt: null,
                    },
                  ],
                },
              },
            });
            assert(
              sentUx.filter((c) => c.cmd === "markRead" && c.seq === 4).length === 0,
              "report modal suppresses markRead",
            );
            (uxRoot.querySelector('[data-testid="report-cancel-btn"]') as HTMLElement | null)?.click();
            await tick();
          }
          // Failure restores raw draft when composer is still empty
          const curInput = () => uxRoot.querySelector('[data-testid="message-input"]') as HTMLTextAreaElement;
          const curSendBtn = () => uxRoot.querySelector('[data-testid="message-send"]') as HTMLButtonElement;
          setInput(curInput(), "first");
          await tick();
          curSendBtn().click();
          curSendBtn().click();
          await tick();
          assert(sentUx.filter((c) => c.cmd === "sendMessage").length === 1, "double-send prevented");
          assert(curInput().value === "", "composer cleared on send start");
          setInput(curInput(), "typed-during-send");
          await tick();
          resolveSend?.({ ok: true, error: null });
          resolveSend = null;
          await tick();
          assert(curInput().value === "typed-during-send", "new draft typed during send survives success");

          // Per-room drafts
          await pushUx({
            ...uxState,
            snapshot: {
              ...uxState.snapshot,
              activeRoom: { roomId: "rm_b", lastSeq: 0, readSeq: 0, subscribed: true, messages: [] },
            },
          });
          assert(curInput().value === "", "room B starts with empty draft");
          setInput(curInput(), "draft-b");
          await tick();
          await pushUx({
            ...uxState,
            snapshot: {
              ...uxState.snapshot,
              activeRoom: { roomId: "rm_a", lastSeq: 2, readSeq: 2, subscribed: true, messages: [] },
            },
          });
          assert(curInput().value === "typed-during-send", "room A draft restored");

          // Failure restores raw draft when composer is still empty
          setInput(curInput(), "will-fail");
          await tick();
          curSendBtn().click();
          await tick();
          resolveSend?.({ ok: false, error: "transport: reset" });
          resolveSend = null;
          await tick();
          assert(curInput().value === "will-fail", "failed send restores raw draft");

          // Stale send failure after logout must not resurrect draft
          setInput(curInput(), "ghost");
          await tick();
          curSendBtn().click();
          await tick();
          await pushUx({
            ...uxState,
            auth: { status: "loggedOut", error: null },
            snapshot: { ...uxState.snapshot, activeRoom: null },
          });
          resolveSend?.({ ok: false, error: "transport: reset" });
          resolveSend = null;
          await tick();
          await pushUx({
            ...uxState,
            auth: { status: "loggedIn", error: null },
            snapshot: {
              ...uxState.snapshot,
              activeRoom: { roomId: "rm_a", lastSeq: 2, readSeq: 2, subscribed: true, messages: [] },
            },
          });
          assert(curInput().value === "", "stale failure after logout must not resurrect draft");

          disposeUx();
          uxRoot.remove();
        }
      }
    `,
    resolveDir: ROOT,
    sourcefile: "test-entry.tsx",
    loader: "tsx",
  },
  bundle: true,
  write: false,
  format: "esm",
  platform: "browser",
  target: ["es2022"],
  conditions: ["browser"],
  preserveSymlinks: true,
  plugins: [solidPlugin()],
});

const win = new Window({ url: "http://lobby.localhost/" });
win.document.write('<!doctype html><html lang="ja"><head><style id="lobby-css"></style></head><body><div id="root"></div></body></html>');
win.document.getElementById("lobby-css").textContent = cssSource;

// Expose DOM globals for SolidJS 2 client runtime
const domGlobals = [
  "window",
  "document",
  "Node",
  "Element",
  "HTMLElement",
  "HTMLInputElement",
  "HTMLTextAreaElement",
  "HTMLSelectElement",
  "HTMLButtonElement",
  "SVGElement",
  "Text",
  "Comment",
  "DocumentFragment",
  "Event",
  "CustomEvent",
  "KeyboardEvent",
  "MouseEvent",
  "EventTarget",
  "MutationObserver",
  "navigator",
  "location",
  "requestAnimationFrame",
  "cancelAnimationFrame",
];
  const savedGlobals = new Map();
  for (const key of domGlobals) {
    if (key in win) {
      savedGlobals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      try {
        Object.defineProperty(globalThis, key, {
          value: key === "window" ? win : win[key],
          configurable: true,
          writable: true,
        });
      } catch {
        // Ignore read-only runtime properties if any
      }
    }
  }

  try {
    const code = bundle.outputFiles[0].text;
    const modUrl = `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`;
    const mod = await import(modUrl);
    await mod.runSuite();
  } finally {
    await win.happyDOM.close();
    for (const [key, desc] of savedGlobals) {
      try {
        if (desc) {
          Object.defineProperty(globalThis, key, desc);
        } else {
          delete globalThis[key];
        }
      } catch {
        // Ignore non-configurable restore
      }
    }
  }
  console.log("[chronista-lobby-ui] happy-dom interaction suite: ALL PASSED");
}

if (import.meta.main) {
  await runDomTests();
}
