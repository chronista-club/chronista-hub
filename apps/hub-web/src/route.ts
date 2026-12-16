const SLUG = /^[a-z0-9][a-z0-9-]{0,62}$/;

/** `/@handle#center` の `#center`。slug の規則に合わないものは無視する。 */
export function roomSlugFromHash(hash: string): string | null {
  let s: string;
  try {
    s = decodeURIComponent(hash.replace(/^#/, "")).trim().toLowerCase();
  } catch {
    return null; // 壊れた % は slug ではない
  }
  return SLUG.test(s) ? s : null;
}

/** ログイン後に戻る先。同一オリジンの path だけ（`//host` や `/\host` のような protocol-relative は拒む）。 */
export function safeReturnTo(path: string | null | undefined): string {
  if (!path || !path.startsWith("/") || path.startsWith("//") || path.startsWith("/\\")) return "/";
  return path;
}
