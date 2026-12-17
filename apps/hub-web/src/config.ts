/** サーバーが `<script id="hub-cfg" type="application/json">` に置くページの材料。 */
export type RoutePage = "top" | "start" | "settings" | "frontdoor" | "notFound" | "message";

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
  loginUrl: string;
}

export interface HubConfig {
  route: { page: RoutePage; handle?: string };
  auth: AuthConfig | null;
  unison: UnisonConfig;
  officials: { handle: string; displayName: string }[];
  apps?: AppEntry[];
  version?: string;
}

const FALLBACK: HubConfig = {
  route: { page: "notFound" },
  auth: null,
  unison: { websocketPath: "/unison", webTransportUrl: null },
  officials: [],
};

export function readConfig(doc: Document): HubConfig {
  const raw = doc.getElementById("hub-cfg")?.textContent;
  if (!raw) return FALLBACK;
  try {
    const v = JSON.parse(raw) as Partial<HubConfig>;
    return {
      ...FALLBACK,
      ...v,
      unison: { ...FALLBACK.unison, ...(v.unison ?? {}) },
      route: v.route ?? FALLBACK.route,
    };
  } catch {
    return FALLBACK;
  }
}
