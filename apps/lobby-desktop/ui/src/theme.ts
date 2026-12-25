/**
 * Creo UI color themes (`[data-theme="<family>-<light|dark>"]` from `@chronista-club/creo-ui/dist/tokens.css`).
 *
 * The persisted / bridged value is `{family}-{mode}` where mode is `system | light | dark`
 * (6 families × 3 modes = 18 values). `system` follows the OS appearance and is resolved to
 * `{family}-light` or `{family}-dark` before it reaches `data-theme`.
 * Default is `oldschool-dark` (matches `build.mjs` initial `<html data-theme>`).
 */

export type ThemeFamilyId =
  | "oldschool"
  | "mint"
  | "sora"
  | "contrast"
  | "tale"
  | "ichimi";

export type ThemeMode = "system" | "light" | "dark";

/** Persisted / bridged theme value (`{family}-{mode}`). */
export type LobbyThemeId = `${ThemeFamilyId}-${ThemeMode}`;

/** A concrete Creo UI theme that exists in `tokens.css` (`{family}-{light|dark}`). */
export type ResolvedThemeId = `${ThemeFamilyId}-${"light" | "dark"}`;

/** Order and display names follow `creo-ui@0.38.0` `theme-store.ts` (Hub default `oldschool` first). */
export const THEME_FAMILIES: ReadonlyArray<{
  id: ThemeFamilyId;
  label: string;
}> = [
  { id: "oldschool", label: "Old School" },
  { id: "mint", label: "Creo" },
  { id: "sora", label: "Sora" },
  { id: "contrast", label: "Contrast" },
  { id: "tale", label: "Tale" },
  { id: "ichimi", label: "Ichimi" },
];

/** `label` is the menu wording, `name` is the compact trigger wording (`Old School · System`). */
export const THEME_MODES: ReadonlyArray<{
  id: ThemeMode;
  label: string;
  name: string;
}> = [
  { id: "system", label: "システム", name: "System" },
  { id: "light", label: "ライト", name: "Light" },
  { id: "dark", label: "ダーク", name: "Dark" },
];

export const DEFAULT_LOBBY_THEME: LobbyThemeId = "oldschool-dark";

const PREFERS_LIGHT_QUERY = "(prefers-color-scheme: light)";

export function composeTheme(
  family: ThemeFamilyId,
  mode: ThemeMode,
): LobbyThemeId {
  return `${family}-${mode}`;
}

/** All 18 persisted values, family-major (`oldschool-system`, `oldschool-light`, ...). */
export const LOBBY_THEMES: ReadonlyArray<{
  id: LobbyThemeId;
  label: string;
}> = THEME_FAMILIES.flatMap((f) =>
  THEME_MODES.map((m) => ({
    id: composeTheme(f.id, m.id),
    label: `${f.label} · ${m.name}`,
  })),
);

export function normalizeTheme(value: string | null | undefined): LobbyThemeId {
  const trimmed = typeof value === "string" ? value.trim() : value;
  return LOBBY_THEMES.some((t) => t.id === trimmed)
    ? (trimmed as LobbyThemeId)
    : DEFAULT_LOBBY_THEME;
}

/** Splits a (possibly unknown) value into family and mode, falling back to the default. */
export function splitTheme(id: string | null | undefined): {
  family: ThemeFamilyId;
  mode: ThemeMode;
} {
  const normalized = normalizeTheme(id);
  const cut = normalized.lastIndexOf("-");
  return {
    family: normalized.slice(0, cut) as ThemeFamilyId,
    mode: normalized.slice(cut + 1) as ThemeMode,
  };
}

/** Compact label for the downEdge trigger, e.g. `Old School · System`. */
export function themeLabel(id: string | null | undefined): string {
  const normalized = normalizeTheme(id);
  return LOBBY_THEMES.find((t) => t.id === normalized)?.label ?? normalized;
}

/** Resolves `system` against the OS appearance; `light` / `dark` pass through. */
export function resolveEffectiveTheme(
  id: string | null | undefined,
  prefersLight: boolean,
): ResolvedThemeId {
  const { family, mode } = splitTheme(id);
  const effective = mode === "system" ? (prefersLight ? "light" : "dark") : mode;
  return `${family}-${effective}`;
}

function lightQuery(): MediaQueryList | null {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return null;
  }
  try {
    return window.matchMedia(PREFERS_LIGHT_QUERY);
  } catch {
    return null;
  }
}

/** Current OS appearance. Without `matchMedia` this safely reports dark (`false`). */
export function systemPrefersLight(): boolean {
  return lightQuery()?.matches ?? false;
}

/**
 * Subscribes to OS light/dark changes. Returns an unsubscribe function
 * (a no-op when `matchMedia` is unavailable).
 */
export function observeSystemLightMode(
  onChange: (prefersLight: boolean) => void,
): () => void {
  const mql = lightQuery();
  if (!mql) return () => {};
  const listener = (ev: MediaQueryListEvent) => onChange(ev.matches);
  if (typeof mql.addEventListener === "function") {
    mql.addEventListener("change", listener);
    return () => mql.removeEventListener("change", listener);
  }
  // Safari < 14
  mql.addListener?.(listener);
  return () => mql.removeListener?.(listener);
}

/** Writes the resolved `{family}-{light|dark}` to `<html data-theme>` and returns it. */
export function applyDocumentTheme(
  theme: string | null | undefined,
  prefersLight: boolean = systemPrefersLight(),
): ResolvedThemeId {
  const resolved = resolveEffectiveTheme(theme, prefersLight);
  if (typeof document !== "undefined" && document.documentElement) {
    document.documentElement.dataset.theme = resolved;
  }
  return resolved;
}
