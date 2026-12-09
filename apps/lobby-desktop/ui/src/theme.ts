/**
 * Creo UI color themes (`[data-theme="<id>"]` from `@chronista-club/creo-ui/dist/tokens.css`).
 * Default is `oldschool-dark` (matches `build.mjs` initial `<html data-theme>`).
 */
export type LobbyThemeId =
  | "oldschool-dark"
  | "oldschool-light"
  | "mint-dark"
  | "sora-dark"
  | "contrast-dark";

export const LOBBY_THEMES: ReadonlyArray<{
  id: LobbyThemeId;
  label: string;
}> = [
  { id: "oldschool-dark", label: "OldSchool Dark" },
  { id: "oldschool-light", label: "OldSchool Light" },
  { id: "mint-dark", label: "Mint Dark" },
  { id: "sora-dark", label: "Sora Dark" },
  { id: "contrast-dark", label: "Contrast Dark" },
];

export const DEFAULT_LOBBY_THEME: LobbyThemeId = "oldschool-dark";

export function normalizeTheme(value: string | null | undefined): LobbyThemeId {
  return LOBBY_THEMES.some((t) => t.id === value)
    ? (value as LobbyThemeId)
    : DEFAULT_LOBBY_THEME;
}

export function applyDocumentTheme(theme: string | null | undefined): void {
  if (typeof document !== "undefined" && document.documentElement) {
    document.documentElement.dataset.theme = normalizeTheme(theme);
  }
}
