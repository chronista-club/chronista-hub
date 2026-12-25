/**
 * テーマの一覧と解決（6 スタイル × システム / ライト / ダーク）はロビー（デスクトップ / Apple）と共有する。
 * 選んだ `{family}-{mode}` は localStorage に残し、`<html data-theme>` には解決済みの `{family}-{light|dark}` を置く。
 */
import { applyDocumentTheme, normalizeTheme, type LobbyThemeId } from "../../lobby-desktop/ui/src/theme";
import type { KeyValue } from "./auth";

export {
  applyDocumentTheme,
  LOBBY_THEMES,
  normalizeTheme,
  observeSystemLightMode,
  resolveEffectiveTheme,
  systemPrefersLight,
  type LobbyThemeId,
} from "../../lobby-desktop/ui/src/theme";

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
