/** サーバーが `<script id="hub-cfg" type="application/json">` に置くページの材料。 */
export type RoutePage =
  | "top"
  | "start"
  | "settings"
  | "persona"
  | "frontdoor"
  | "field"
  | "notFound"
  | "message";

export interface AuthConfig {
  issuer: string;
  clientId: string;
  audience: string;
  redirectUri: string;
}

export interface UnisonConfig {
  websocketPath: string;
  webTransportUrl: string | null;
}

export interface AppEntry {
  appId: string;
  name: string;
  description: string | null;
  iconUrl: string | null;
  homeUrl: string | null;
  remoteUrl?: string | null;
  loginUrl: string;
}

export interface HubFeatures {
  fields: boolean;
}

export interface HubConfig {
  route: { page: RoutePage; handle?: string; slug?: string };
  auth: AuthConfig | null;
  unison: UnisonConfig;
  features?: HubFeatures;
  apps?: AppEntry[];
  version?: string;
}

const isHttps = (u: string | null | undefined): u is string =>
  typeof u === "string" && /^https:\/\//i.test(u);

/** Creo Apps ダイレクトセレクトの遷移先（各 App の WebUI 用 `/remote` エンドポイントを優先）。 */
export function appRemoteUrl(app: AppEntry): string | null {
  if (isHttps(app.remoteUrl)) return app.remoteUrl;
  if (isHttps(app.homeUrl)) return `${app.homeUrl.replace(/\/+$/, "")}/remote`;
  if (isHttps(app.loginUrl)) return app.loginUrl;
  return null;
}

const FALLBACK: HubConfig = {
  route: { page: "notFound" },
  auth: null,
  unison: { websocketPath: "/unison", webTransportUrl: null },
  features: { fields: false },
};

export function readConfig(doc: Document): HubConfig {
  const raw = doc.getElementById("hub-cfg")?.textContent;
  if (!raw) return FALLBACK;
  try {
    const v = JSON.parse(raw) as Partial<HubConfig>;
    const rawFeatures =
      v.features && typeof v.features === "object" ? v.features : null;
    return {
      ...FALLBACK,
      ...v,
      unison: { ...FALLBACK.unison, ...(v.unison ?? {}) },
      route: v.route ?? FALLBACK.route,
      features: {
        fields: (rawFeatures as { fields?: unknown } | null)?.fields === true,
      },
    };
  } catch {
    return FALLBACK;
  }
}
