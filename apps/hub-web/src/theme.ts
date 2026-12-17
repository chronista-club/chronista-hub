/** テーマの一覧はロビー（デスクトップ / Apple）と共有する。選んだテーマは localStorage に残す。 */
import { applyDocumentTheme, normalizeTheme, type LobbyThemeId } from "../../lobby-desktop/ui/src/theme";
import type { KeyValue } from "./auth";

export { LOBBY_THEMES, normalizeTheme, type LobbyThemeId } from "../../lobby-desktop/ui/src/theme";

const KEY = "hub.theme";

export function loadTheme(storage: KeyValue | null): LobbyThemeId {
  const t = normalizeTheme(storage?.getItem(KEY));
  applyDocumentTheme(t);
  return t;
}

export function saveTheme(storage: KeyValue | null, theme: string): LobbyThemeId {
  const t = normalizeTheme(theme);
  storage?.setItem(KEY, t);
  applyDocumentTheme(t);
  return t;
}
