//! Configuration and persisted UI preferences for the native desktop Lobby shell.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chronista_hub_lobby_core::auth::{DEFAULT_AUDIENCE, DEFAULT_ISSUER, OidcConfig};
use chronista_hub_lobby_core::{ReconnectPolicy, TrustAnchors};
use serde::{Deserialize, Serialize};

pub const DEFAULT_UNISON_ENDPOINT: &str = "hub.chronista.club:12879";
pub const DEFAULT_PUBLIC_WEB_URL: &str = "https://hub.chronista.club";
/// Dedicated public native OIDC client ID for Chronista Hub registered with Creo ID (no client secret; PKCE S256).
pub const DEFAULT_OIDC_CLIENT_ID: &str = "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7";
/// Registered loopback port for native PKCE callback (`http://127.0.0.1:32800/callback`).
pub const DEFAULT_CALLBACK_PORT: u16 = 32800;
pub const DEFAULT_THEME: &str = "oldschool-dark";
/// `<OS local data dir>/` 配下の保存ディレクトリ名（bin 名 `chronista-hub` と揃える）。
pub const DATA_DIR_NAME: &str = "chronista-hub";
/// 改名前（bin `chronista-lobby`）の保存ディレクトリ名。既にあれば使い続ける。
pub const LEGACY_DATA_DIR_NAME: &str = "chronista-lobby";

/// 既定の保存ディレクトリ。新しい `chronista-hub` がまだ無く、旧 `chronista-lobby` が既にある環境では
/// 旧ディレクトリを返す（改名前にログインした `tokens.json` と `ui-prefs.json` を孤児にしないため）。
/// 中身は移さない: 移動中のクラッシュでトークンを失うより、旧名のまま読み続けるほうが安全。
pub fn resolve_default_data_dir(base_dir: &Path) -> PathBuf {
    let current = base_dir.join(DATA_DIR_NAME);
    let legacy = base_dir.join(LEGACY_DATA_DIR_NAME);
    if !current.exists() && legacy.is_dir() {
        legacy
    } else {
        current
    }
}

/// Persisted theme values: 6 Creo UI families × 3 appearance modes (`{family}-{mode}`).
/// `system` is resolved by the WebView UI against `prefers-color-scheme`.
pub const ALLOWED_THEMES: &[&str] = &[
    "oldschool-dark",
    "oldschool-light",
    "oldschool-system",
    "mint-dark",
    "mint-light",
    "mint-system",
    "sora-dark",
    "sora-light",
    "sora-system",
    "contrast-dark",
    "contrast-light",
    "contrast-system",
    "tale-dark",
    "tale-light",
    "tale-system",
    "ichimi-dark",
    "ichimi-light",
    "ichimi-system",
];

pub fn normalize_theme(theme: &str) -> &'static str {
    ALLOWED_THEMES
        .iter()
        .copied()
        .find(|allowed| *allowed == theme)
        .unwrap_or(DEFAULT_THEME)
}

pub fn is_loopback_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    if trimmed.starts_with("[::1]:") || trimmed == "[::1]" {
        return true;
    }
    let host = trimmed.rsplit_once(':').map(|(h, _)| h).unwrap_or(trimmed);
    matches!(host, "127.0.0.1" | "localhost")
}

pub fn parse_bool_flag(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

#[derive(Clone)]
pub struct DesktopConfig {
    pub unison_endpoint: String,
    pub public_web_url: String,
    pub oidc_issuer: String,
    pub oidc_audience: String,
    pub oidc_client_id: String,
    pub callback_port: u16,
    pub data_dir: PathBuf,
    pub trust_anchors: TrustAnchors,
    pub login_timeout: Duration,
    pub connect_timeout: Duration,
    pub reconnect: ReconnectPolicy,
    pub fields_ui_enabled: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        let base_dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        Self {
            unison_endpoint: DEFAULT_UNISON_ENDPOINT.to_string(),
            public_web_url: DEFAULT_PUBLIC_WEB_URL.to_string(),
            oidc_issuer: DEFAULT_ISSUER.to_string(),
            oidc_audience: DEFAULT_AUDIENCE.to_string(),
            oidc_client_id: DEFAULT_OIDC_CLIENT_ID.to_string(),
            callback_port: DEFAULT_CALLBACK_PORT,
            data_dir: resolve_default_data_dir(&base_dir),
            trust_anchors: TrustAnchors::System,
            login_timeout: Duration::from_secs(300),
            connect_timeout: Duration::from_secs(15),
            reconnect: ReconnectPolicy::default(),
            fields_ui_enabled: false,
        }
    }
}

impl DesktopConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let vars: HashMap<String, String> = std::env::vars().collect();
        Self::from_map(&vars)
    }

    pub fn from_map(vars: &HashMap<String, String>) -> anyhow::Result<Self> {
        let mut cfg = Self::default();
        let non_empty = |key: &str| {
            vars.get(key)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        if let Some(ep) = non_empty("CHRONISTA_HUB_UNISON_ENDPOINT") {
            cfg.unison_endpoint = ep;
        }
        if let Some(url) = non_empty("CHRONISTA_HUB_PUBLIC_URL") {
            cfg.public_web_url = url.trim_end_matches('/').to_string();
        }
        if let Some(iss) = non_empty("CREO_ID_ISSUER") {
            cfg.oidc_issuer = iss;
        }
        if let Some(aud) = non_empty("CREO_ID_AUDIENCE") {
            cfg.oidc_audience = aud;
        }
        if let Some(cid) = non_empty("CHRONISTA_HUB_CLIENT_ID") {
            cfg.oidc_client_id = cid;
        }
        if let Some(port_raw) = non_empty("CHRONISTA_HUB_CALLBACK_PORT") {
            cfg.callback_port = port_raw.parse::<u16>().map_err(|e| {
                anyhow::anyhow!("invalid CHRONISTA_HUB_CALLBACK_PORT '{port_raw}': {e}")
            })?;
        }
        if let Some(dir) = non_empty("CHRONISTA_HUB_DESKTOP_DATA_DIR")
            .or_else(|| non_empty("CHRONISTA_LOBBY_DATA_DIR"))
        {
            cfg.data_dir = PathBuf::from(dir);
        }
        if non_empty("CHRONISTA_HUB_INSECURE_LOCAL_TLS")
            .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
        {
            anyhow::ensure!(
                is_loopback_endpoint(&cfg.unison_endpoint),
                "CHRONISTA_HUB_INSECURE_LOCAL_TLS is only permitted for loopback endpoints (got '{}')",
                cfg.unison_endpoint
            );
            cfg.trust_anchors = TrustAnchors::SkipVerification;
        }
        cfg.fields_ui_enabled = parse_bool_flag(
            vars.get("CHRONISTA_HUB_FIELDS_UI_ENABLED")
                .map(String::as_str),
        );
        Ok(cfg)
    }

    pub fn with_trust(mut self, trust: TrustAnchors) -> Self {
        self.trust_anchors = trust;
        self
    }

    pub fn tokens_path(&self) -> PathBuf {
        self.data_dir.join("tokens.json")
    }

    pub fn cursors_path(&self) -> PathBuf {
        self.data_dir.join("cursors.json")
    }

    pub fn presence_prefs_path(&self) -> PathBuf {
        self.data_dir.join("presence-prefs.json")
    }

    pub fn ui_prefs_path(&self) -> PathBuf {
        self.data_dir.join("ui-prefs.json")
    }

    pub fn oidc_config(&self, redirect_uri: impl Into<String>) -> OidcConfig {
        let mut oidc = OidcConfig::new(self.oidc_client_id.clone(), redirect_uri);
        oidc.issuer = self.oidc_issuer.clone();
        oidc.audience = self.oidc_audience.clone();
        oidc
    }

    pub fn settings_url(&self) -> String {
        format!("{}/settings", self.public_web_url.trim_end_matches('/'))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiPrefs {
    pub theme: String,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_string(),
        }
    }
}

impl UiPrefs {
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(parsed) = serde_json::from_slice::<UiPrefs>(&bytes) else {
            return Self::default();
        };
        Self {
            theme: normalize_theme(&parsed.theme).to_string(),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let normalized = Self {
            theme: normalize_theme(&self.theme).to_string(),
        };
        let bytes = serde_json::to_vec_pretty(&normalized)?;
        let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_production_hub_and_auth0_loopback() {
        let cfg = DesktopConfig::default();
        assert_eq!(cfg.unison_endpoint, "hub.chronista.club:12879");
        assert_eq!(cfg.public_web_url, "https://hub.chronista.club");
        assert_eq!(cfg.oidc_issuer, DEFAULT_ISSUER);
        assert_eq!(cfg.oidc_audience, DEFAULT_AUDIENCE);
        assert_eq!(cfg.oidc_client_id, "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7");
        assert_eq!(cfg.callback_port, 32800);
        assert_eq!(cfg.settings_url(), "https://hub.chronista.club/settings");
        assert!(!cfg.fields_ui_enabled);
    }

    #[test]
    fn fields_ui_flag_defaults_to_false_and_parses_env() {
        for (raw, expected) in [
            (None, false),
            (Some(""), false),
            (Some("   "), false),
            (Some("false"), false),
            (Some("0"), false),
            (Some("yes"), false),
            (Some("true"), true),
            (Some("TRUE"), true),
            (Some(" 1 "), true),
        ] {
            let mut map = HashMap::new();
            if let Some(v) = raw {
                map.insert("CHRONISTA_HUB_FIELDS_UI_ENABLED".into(), v.into());
            }
            let cfg = DesktopConfig::from_map(&map).unwrap();
            assert_eq!(cfg.fields_ui_enabled, expected, "raw={raw:?}");
        }
    }

    #[test]
    fn env_overrides_and_insecure_tls_fail_closed_for_remote_hosts() {
        let mut map = HashMap::new();
        map.insert(
            "CHRONISTA_HUB_UNISON_ENDPOINT".into(),
            "hub.chronista.club:12879".into(),
        );
        map.insert("CHRONISTA_HUB_INSECURE_LOCAL_TLS".into(), "true".into());
        assert!(
            DesktopConfig::from_map(&map).is_err(),
            "SkipVerification must never activate for non-loopback endpoints"
        );

        map.insert(
            "CHRONISTA_HUB_UNISON_ENDPOINT".into(),
            "127.0.0.1:12879".into(),
        );
        map.insert("CHRONISTA_HUB_CALLBACK_PORT".into(), "0".into());
        let cfg = DesktopConfig::from_map(&map).unwrap();
        assert_eq!(cfg.callback_port, 0);
        assert_eq!(cfg.unison_endpoint, "127.0.0.1:12879");
    }

    fn unique_temp_base(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "chronista-hub-datadir-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn fresh_install_uses_new_chronista_hub_data_dir() {
        let base = unique_temp_base("fresh");
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(resolve_default_data_dir(&base), base.join("chronista-hub"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn existing_legacy_chronista_lobby_dir_is_kept_until_new_dir_exists() {
        let base = unique_temp_base("legacy");
        std::fs::create_dir_all(base.join(LEGACY_DATA_DIR_NAME)).unwrap();
        assert_eq!(
            resolve_default_data_dir(&base),
            base.join("chronista-lobby"),
            "signed-in tokens.json / ui-prefs.json under the old dir must not be orphaned"
        );

        std::fs::create_dir_all(base.join(DATA_DIR_NAME)).unwrap();
        assert_eq!(resolve_default_data_dir(&base), base.join("chronista-hub"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn data_dir_env_prefers_new_name_and_accepts_legacy_name() {
        let mut map = HashMap::new();
        map.insert(
            "CHRONISTA_LOBBY_DATA_DIR".into(),
            "/tmp/legacy-lobby".into(),
        );
        assert_eq!(
            DesktopConfig::from_map(&map).unwrap().data_dir,
            PathBuf::from("/tmp/legacy-lobby")
        );

        map.insert(
            "CHRONISTA_HUB_DESKTOP_DATA_DIR".into(),
            "/tmp/hub-desktop".into(),
        );
        assert_eq!(
            DesktopConfig::from_map(&map).unwrap().data_dir,
            PathBuf::from("/tmp/hub-desktop")
        );

        map.insert("CHRONISTA_HUB_DESKTOP_DATA_DIR".into(), "  ".into());
        assert_eq!(
            DesktopConfig::from_map(&map).unwrap().data_dir,
            PathBuf::from("/tmp/legacy-lobby"),
            "blank new var falls back to the legacy var"
        );
    }

    #[test]
    fn ui_prefs_normalizes_and_roundtrips_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "chronista-lobby-prefs-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("ui-prefs.json");
        assert_eq!(UiPrefs::load(&path).theme, "oldschool-dark");

        UiPrefs {
            theme: "sora-dark".into(),
        }
        .save(&path)
        .unwrap();
        assert_eq!(UiPrefs::load(&path).theme, "sora-dark");

        UiPrefs {
            theme: "unknown-theme".into(),
        }
        .save(&path)
        .unwrap();
        assert_eq!(UiPrefs::load(&path).theme, "oldschool-dark");

        for family in ["oldschool", "mint", "sora", "contrast", "tale", "ichimi"] {
            for mode in ["dark", "light", "system"] {
                let theme = format!("{family}-{mode}");
                UiPrefs {
                    theme: theme.clone(),
                }
                .save(&path)
                .unwrap();
                assert_eq!(UiPrefs::load(&path).theme, theme);
            }
        }
        assert_eq!(ALLOWED_THEMES.len(), 18);
        assert_eq!(normalize_theme("ichimi-auto"), DEFAULT_THEME);

        let _ = std::fs::remove_dir_all(dir);
    }
}
