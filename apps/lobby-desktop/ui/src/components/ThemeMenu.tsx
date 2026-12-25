import { createMemo, createSignal, createUniqueId, For, onSettled, Show } from "solid-js";
import {
  composeTheme,
  type LobbyThemeId,
  splitTheme,
  THEME_FAMILIES,
  THEME_MODES,
  themeLabel,
} from "../theme";

/** Phosphor `palette` (regular) — same glyph as `CreoIcon(.palette)` in creo-ui-swift. */
const PALETTE_PATH =
  "M200.77,53.89A103.27,103.27,0,0,0,128,24h-1.07A104,104,0,0,0,24,128c0,43,26.58,79.06,69.36,94.17A32,32,0,0,0,136,192a16,16,0,0,1,16-16h46.21a31.81,31.81,0,0,0,31.2-24.88,104.4,104.4,0,0,0,2.59-24A103.28,103.28,0,0,0,200.77,53.89Zm13,93.71a15.89,15.89,0,0,1-15.56,12.4H152a32,32,0,0,0-32,32,16,16,0,0,1-21.31,15.07C62.49,194.3,40,164,40,128a88,88,0,0,1,87.09-88h.9a88.35,88.35,0,0,1,88,87.25A89,89,0,0,1,213.79,147.6ZM140,76a12,12,0,1,1-12-12A12,12,0,0,1,140,76ZM96,100a12,12,0,1,1-12-12A12,12,0,0,1,96,100Zm0,56a12,12,0,1,1-12-12A12,12,0,0,1,96,156Zm88-56a12,12,0,1,1-12-12A12,12,0,0,1,184,100Z";

/**
 * WAI-ARIA radiogroup keys: arrows move (wrapping) and select, focus follows the selection.
 * Paired with roving `tabindex` so Tab enters / leaves each group at the checked item.
 */
function radioKeys<T extends string>(
  ids: readonly T[],
  current: () => T,
  pick: (id: T) => void,
) {
  return (ev: KeyboardEvent) => {
    const delta =
      ev.key === "ArrowRight" || ev.key === "ArrowDown"
        ? 1
        : ev.key === "ArrowLeft" || ev.key === "ArrowUp"
          ? -1
          : 0;
    if (delta === 0) return;
    ev.preventDefault();
    const at = ids.indexOf(current());
    const next = ids[(at + delta + ids.length) % ids.length];
    if (next === undefined) return;
    pick(next);
    (ev.currentTarget as HTMLElement | null)
      ?.querySelector<HTMLElement>(`[data-value="${next}"]`)
      ?.focus();
  };
}

const MODE_IDS = THEME_MODES.map((m) => m.id);
const FAMILY_IDS = THEME_FAMILIES.map((f) => f.id);

export interface ThemeMenuProps {
  /** Persisted `{family}-{mode}` value (unknown values render as the default). */
  theme: string;
  onSelect: (theme: LobbyThemeId) => void;
}

/**
 * downEdge right-end theme switcher shared by the desktop Lobby and the Web surface:
 * `[palette] <Style · Mode>` trigger with an upward popover (appearance mode 3-way + 6 styles).
 * No inline `style` attributes — everything is class + Creo UI tokens (`theme-menu.css`) so it
 * stays valid under the Web surface's `style-src 'self'` CSP.
 *
 * Also bundled by `apps/hub-web` (Solid resolved via `scripts/single-solid.mjs`) and COPY'd by the
 * root `Dockerfile` — a new local import here must be added to both the Dockerfile and
 * `.github/workflows/build-images.yml` paths.
 */
export function ThemeMenu(props: ThemeMenuProps) {
  const [open, setOpen] = createSignal(false);
  const popoverId = `theme-popover-${createUniqueId()}`;
  const current = createMemo(() => splitTheme(props.theme));
  const label = createMemo(() => themeLabel(props.theme));
  let root: HTMLDivElement | undefined;
  let trigger: HTMLButtonElement | undefined;

  onSettled(() => {
    const onPointer = (ev: Event) => {
      if (open() && root && !root.contains(ev.target as Node | null)) {
        setOpen(false);
      }
    };
    const onKey = (ev: KeyboardEvent) => {
      if (open() && ev.key === "Escape") {
        setOpen(false);
        trigger?.focus();
      }
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  });

  return (
    <div class="theme-menu" ref={(el) => (root = el)} data-open={open() ? "true" : "false"}>
      <button
        type="button"
        class="theme-menu-trigger"
        ref={(el) => (trigger = el)}
        data-testid="theme-trigger"
        aria-haspopup="dialog"
        aria-expanded={open() ? "true" : "false"}
        aria-controls={popoverId}
        aria-label={`テーマ: ${label()}`}
        title="テーマ切替"
        onClick={() => setOpen((v) => !v)}
      >
        <svg
          class="theme-menu-icon"
          viewBox="0 0 256 256"
          fill="currentColor"
          aria-hidden="true"
        >
          <path d={PALETTE_PATH} />
        </svg>
        <span class="theme-menu-label" data-testid="theme-label">
          {label()}
        </span>
      </button>

      <Show when={open()}>
        <div
          class="theme-menu-popover"
          id={popoverId}
          role="dialog"
          aria-label="テーマ切替"
          data-testid="theme-popover"
        >
          <p class="theme-menu-heading" id={`${popoverId}-mode`}>
            外観モード
          </p>
          <div
            class="theme-menu-modes"
            role="radiogroup"
            aria-labelledby={`${popoverId}-mode`}
            onKeyDown={radioKeys(
              MODE_IDS,
              () => current().mode,
              (mode) => props.onSelect(composeTheme(current().family, mode)),
            )}
          >
            <For each={THEME_MODES}>
              {(m) => (
                <button
                  type="button"
                  role="radio"
                  class="theme-menu-mode"
                  data-testid={`theme-mode-${m.id}`}
                  data-value={m.id}
                  tabindex={current().mode === m.id ? 0 : -1}
                  aria-checked={current().mode === m.id ? "true" : "false"}
                  onClick={() => props.onSelect(composeTheme(current().family, m.id))}
                >
                  {m.label}
                </button>
              )}
            </For>
          </div>

          <p class="theme-menu-heading" id={`${popoverId}-family`}>
            テーマ
          </p>
          <div
            class="theme-menu-families"
            role="radiogroup"
            aria-labelledby={`${popoverId}-family`}
            onKeyDown={radioKeys(
              FAMILY_IDS,
              () => current().family,
              (family) => props.onSelect(composeTheme(family, current().mode)),
            )}
          >
            <For each={THEME_FAMILIES}>
              {(f) => (
                <button
                  type="button"
                  role="radio"
                  class="theme-menu-family"
                  data-testid={`theme-family-${f.id}`}
                  data-value={f.id}
                  tabindex={current().family === f.id ? 0 : -1}
                  aria-checked={current().family === f.id ? "true" : "false"}
                  onClick={() => props.onSelect(composeTheme(f.id, current().mode))}
                >
                  <span class="theme-menu-check" aria-hidden="true">
                    {current().family === f.id ? "✓" : ""}
                  </span>
                  <span>{f.label}</span>
                </button>
              )}
            </For>
          </div>
        </div>
      </Show>
    </div>
  );
}

export default ThemeMenu;
