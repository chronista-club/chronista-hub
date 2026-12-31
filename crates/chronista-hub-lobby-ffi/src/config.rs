//! Configuration, external URL validation, and persisted UI preferences for the Apple Lobby bridge.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chronista_hub_lobby_core::auth::{DEFAULT_AUDIENCE, DEFAULT_ISSUER, OidcConfig};
use chronista_hub_lobby_core::{ReconnectPolicy, TrustAnchors};
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::types::AppleFfiError;

pub const DEFAULT_UNISON_ENDPOINT: &str = "hub.chronista.club:12879";
pub const DEFAULT_PUBLIC_WEB_URL: &str = "https://hub.chronista.club";
/// Dedicated public native OIDC client ID for Chronista Hub registered with Creo ID (no client secret; PKCE S256).
pub const DEFAULT_OIDC_CLIENT_ID: &str = "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7";
/// Default custom-scheme PKCE callback registered for the iOS / visionOS app.
pub const DEFAULT_CUSTOM_REDIRECT_URI: &str = "tech.anycreative.hub://callback";
/// Fallback loopback port for local native PKCE callback (`http://127.0.0.1:32800/callback`).
pub const DEFAULT_CALLBACK_PORT: u16 = 32800;
pub const DEFAULT_THEME: &str = "oldschool-dark";
pub const DEFAULT_LOGIN_TIMEOUT_SECS: u64 = 300;
pub const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 15;

/// Persisted theme values: 6 Creo UI families × 3 appearance modes (`{family}-{mode}`).
///
/// `dark` / `light` map to the concrete `CreoUI` (Swift) / `tokens.css` theme; `system` follows the
/// OS appearance and is resolved by the client (SwiftUI `colorScheme` / `prefers-color-scheme`).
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
    let trimmed = theme.trim();
    ALLOWED_THEMES
        .iter()
        .copied()
        .find(|allowed| *allowed == trimmed)
        .unwrap_or(DEFAULT_THEME)
}

/// Validates an external URL before passing it to `ASWebAuthenticationSession` or `UIApplication.open`.
///
/// Only permits:
/// - `https://<non-empty-host>...`
/// - `http://127.0.0.1...`, `http://localhost...`, or `http://[::1]...` (local development / test IdP)
///
/// Rejects empty strings, control characters, `file:`, `javascript:`, `data:`, custom schemes, and
/// non-loopback `http:` URLs.
pub fn validate_external_url(raw: &str) -> Result<Url, AppleFfiError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err(AppleFfiError::InvalidUrl {
            message: "rejected external URL containing control characters or empty string".into(),
        });
    }
    let url = Url::parse(raw).map_err(|e| AppleFfiError::InvalidUrl {
        message: format!("invalid URL: {e}"),
    })?;
    match url.scheme() {
        "https" => {
            if url.host_str().is_none_or(|h| h.is_empty()) {
                return Err(AppleFfiError::InvalidUrl {
                    message: "https URL is missing host".into(),
                });
            }
            Ok(url)
        }
        "http" => match url.host_str() {
            Some("127.0.0.1" | "localhost" | "[::1]") => Ok(url),
            other => Err(AppleFfiError::InvalidUrl {
                message: format!(
                    "refusing to open non-loopback http URL (host: {})",
                    other.unwrap_or("<none>")
                ),
            }),
        },
        scheme => Err(AppleFfiError::InvalidUrl {
            message: format!("refusing to open disallowed URL scheme '{scheme}:'"),
        }),
    }
}

pub fn is_loopback_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '@')
    {
        return false;
    }
    if let Some(rest) = trimmed.strip_prefix("[::1]") {
        return rest.is_empty()
            || rest
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok());
    }
    let host = trimmed.rsplit_once(':').map(|(h, _)| h).unwrap_or(trimmed);
    matches!(host, "127.0.0.1" | "localhost")
}

/// UniFFI configuration record passed from Swift on app launch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppleHubConfig {
    pub unison_endpoint: String,
    pub public_web_url: String,
    pub oidc_issuer: String,
    pub oidc_audience: String,
    pub oidc_client_id: String,
    pub callback_port: u16,
    pub custom_redirect_uri: Option<String>,
    pub data_dir: String,
    pub insecure_local_tls: bool,
    pub login_timeout_secs: u64,
    pub connect_timeout_secs: u64,
    pub fields_ui_enabled: bool,
}

impl AppleHubConfig {
    pub fn with_data_dir(data_dir: impl Into<String>) -> Self {
        Self {
            unison_endpoint: DEFAULT_UNISON_ENDPOINT.to_string(),
            public_web_url: DEFAULT_PUBLIC_WEB_URL.to_string(),
            oidc_issuer: DEFAULT_ISSUER.to_string(),
            oidc_audience: DEFAULT_AUDIENCE.to_string(),
            oidc_client_id: DEFAULT_OIDC_CLIENT_ID.to_string(),
            callback_port: DEFAULT_CALLBACK_PORT,
            custom_redirect_uri: Some(DEFAULT_CUSTOM_REDIRECT_URI.to_string()),
            data_dir: data_dir.into(),
            insecure_local_tls: false,
            login_timeout_secs: DEFAULT_LOGIN_TIMEOUT_SECS,
            connect_timeout_secs: DEFAULT_CONNECT_TIMEOUT_SECS,
            fields_ui_enabled: false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct ResolvedConfig {
    pub unison_endpoint: String,
    pub public_web_url: String,
    pub oidc_issuer: String,
    pub oidc_audience: String,
    pub oidc_client_id: String,
    pub callback_port: u16,
    pub custom_redirect_uri: Option<String>,
    pub data_dir: PathBuf,
    pub trust_anchors: TrustAnchors,
    pub login_timeout: Duration,
    pub connect_timeout: Duration,
    pub reconnect: ReconnectPolicy,
    pub fields_ui_enabled: bool,
}

impl ResolvedConfig {
    pub fn from_ffi(
        raw: AppleHubConfig,
        reconnect: ReconnectPolicy,
    ) -> Result<Self, AppleFfiError> {
        let unison_endpoint = raw.unison_endpoint.trim().to_string();
        if unison_endpoint.is_empty() || unison_endpoint.chars().any(|c| c.is_control()) {
            return Err(AppleFfiError::InvalidConfig {
                message: "unison_endpoint must not be empty".into(),
            });
        }

        let public_web_url = raw.public_web_url.trim().trim_end_matches('/').to_string();
        validate_external_url(&public_web_url)?;

        let oidc_issuer = raw.oidc_issuer.trim().to_string();
        validate_external_url(&oidc_issuer)?;

        let oidc_audience = raw.oidc_audience.trim().to_string();
        if oidc_audience.is_empty() {
            return Err(AppleFfiError::InvalidConfig {
                message: "oidc_audience must not be empty".into(),
            });
        }

        let oidc_client_id = raw.oidc_client_id.trim().to_string();
        if oidc_client_id.is_empty() {
            return Err(AppleFfiError::InvalidConfig {
                message: "oidc_client_id must not be empty".into(),
            });
        }

        let custom_redirect_uri = match raw
            .custom_redirect_uri
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            Some(uri) => {
                if uri.chars().any(|c| c.is_control()) {
                    return Err(AppleFfiError::InvalidConfig {
                        message: "custom_redirect_uri contains control characters".into(),
                    });
                }
                Url::parse(&uri).map_err(|e| AppleFfiError::InvalidConfig {
                    message: format!("invalid custom_redirect_uri '{uri}': {e}"),
                })?;
                Some(uri)
            }
            None => None,
        };

        let data_dir_str = raw.data_dir.trim();
        if data_dir_str.is_empty() {
            return Err(AppleFfiError::InvalidConfig {
                message: "data_dir must not be empty".into(),
            });
        }

        let trust_anchors = if raw.insecure_local_tls {
            if !is_loopback_endpoint(&unison_endpoint) {
                return Err(AppleFfiError::InvalidConfig {
                    message: format!(
                        "insecure_local_tls is only permitted for loopback endpoints (got '{unison_endpoint}')"
                    ),
                });
            }
            TrustAnchors::SkipVerification
        } else {
            TrustAnchors::System
        };

        let login_timeout = Duration::from_secs(raw.login_timeout_secs.max(1));
        let connect_timeout = Duration::from_secs(raw.connect_timeout_secs.max(1));

        Ok(Self {
            unison_endpoint,
            public_web_url,
            oidc_issuer,
            oidc_audience,
            oidc_client_id,
            callback_port: raw.callback_port,
            custom_redirect_uri,
            data_dir: PathBuf::from(data_dir_str),
            trust_anchors,
            login_timeout,
            connect_timeout,
            reconnect,
            fields_ui_enabled: raw.fields_ui_enabled,
        })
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

    pub fn settings_url(&self) -> Result<String, AppleFfiError> {
        let candidate = format!("{}/settings", self.public_web_url.trim_end_matches('/'));
        validate_external_url(&candidate).map(|u| u.into())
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

    pub fn save(&self, path: &Path) -> Result<(), AppleFfiError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppleFfiError::Storage {
                message: e.to_string(),
            })?;
        }
        let normalized = Self {
            theme: normalize_theme(&self.theme).to_string(),
        };
        let bytes = serde_json::to_vec_pretty(&normalized).map_err(|e| AppleFfiError::Storage {
            message: e.to_string(),
        })?;
        let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
        std::fs::write(&tmp, bytes).map_err(|e| AppleFfiError::Storage {
            message: e.to_string(),
        })?;
        std::fs::rename(&tmp, path).map_err(|e| AppleFfiError::Storage {
            message: e.to_string(),
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_url_validator_enforces_https_or_loopback_http_only() {
        assert!(validate_external_url("https://hub.chronista.club/settings").is_ok());
        assert!(validate_external_url("https://id.creo-memories.in/authorize?state=abc").is_ok());
        assert!(validate_external_url("http://127.0.0.1:32800/callback?code=1").is_ok());
        assert!(validate_external_url("http://localhost:3000/settings").is_ok());
        assert!(validate_external_url("http://[::1]:4000/authorize").is_ok());

        for forbidden in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "http://evil.example.com/phish",
            "http://192.168.1.10/admin",
            "tech.anycreative.hub://callback",
            "https://hub.chronista.club/settings\n--inject",
        ] {
            assert!(
                validate_external_url(forbidden).is_err(),
                "must reject forbidden external URL: {forbidden}"
            );
        }
    }

    #[test]
    fn insecure_local_tls_fails_closed_for_non_loopback_endpoints() {
        let mut cfg = AppleHubConfig::with_data_dir("/tmp/chronista-apple-test");
        cfg.insecure_local_tls = true;
        assert!(
            ResolvedConfig::from_ffi(cfg.clone(), ReconnectPolicy::default()).is_err(),
            "SkipVerification must never activate for production hub.chronista.club"
        );

        for bad_ep in [
            "evil.example.com:12879",
            "127.0.0.1.evil.example:12879",
            "127.0.0.1@evil.example:12879",
        ] {
            cfg.unison_endpoint = bad_ep.into();
            assert!(
                ResolvedConfig::from_ffi(cfg.clone(), ReconnectPolicy::default()).is_err(),
                "must reject non-loopback endpoint: {bad_ep}"
            );
        }

        for ok_ep in ["127.0.0.1:12879", "localhost:7879", "[::1]:12879"] {
            cfg.unison_endpoint = ok_ep.into();
            let resolved =
                ResolvedConfig::from_ffi(cfg.clone(), ReconnectPolicy::default()).unwrap();
            assert_eq!(resolved.unison_endpoint, ok_ep);
        }
    }

    #[test]
    fn ui_prefs_normalizes_all_eighteen_family_mode_themes_with_oldschool_dark_default() {
        let dir = std::env::temp_dir().join(format!(
            "chronista-apple-prefs-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("ui-prefs.json");
        assert_eq!(UiPrefs::load(&path).theme, "oldschool-dark");

        let families = ["oldschool", "mint", "sora", "contrast", "tale", "ichimi"];
        let modes = ["dark", "light", "system"];
        let expected: Vec<String> = families
            .iter()
            .flat_map(|f| modes.iter().map(move |m| format!("{f}-{m}")))
            .collect();
        assert_eq!(ALLOWED_THEMES.len(), 18);
        assert_eq!(
            ALLOWED_THEMES
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
            expected
        );

        for theme in &expected {
            UiPrefs {
                theme: theme.clone(),
            }
            .save(&path)
            .unwrap();
            assert_eq!(&UiPrefs::load(&path).theme, theme);
        }

        for bad in ["unknown-neon", "system", "tale", "ichimi-auto", ""] {
            UiPrefs { theme: bad.into() }.save(&path).unwrap();
            assert_eq!(UiPrefs::load(&path).theme, "oldschool-dark", "{bad}");
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn defaults_use_dedicated_hub_client_and_custom_scheme_redirect() {
        let cfg = AppleHubConfig::with_data_dir("/tmp/chronista-apple-defaults");
        assert_eq!(cfg.oidc_client_id, "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7");
        assert_eq!(
            cfg.custom_redirect_uri.as_deref(),
            Some("tech.anycreative.hub://callback")
        );
        let resolved = ResolvedConfig::from_ffi(cfg, ReconnectPolicy::default()).unwrap();
        assert_eq!(resolved.oidc_client_id, "mPgRdd8tqUiMaVpAyhE9e4UQFgMKqje7");
        assert_eq!(
            resolved.custom_redirect_uri.as_deref(),
            Some("tech.anycreative.hub://callback")
        );
    }

    #[test]
    fn fields_ui_enabled_defaults_to_false_and_propagates_to_resolved_config() {
        let mut cfg = AppleHubConfig::with_data_dir("/tmp/chronista-apple-fields-flag");
        assert!(!cfg.fields_ui_enabled);
        let resolved_off =
            ResolvedConfig::from_ffi(cfg.clone(), ReconnectPolicy::default()).unwrap();
        assert!(!resolved_off.fields_ui_enabled);

        cfg.fields_ui_enabled = true;
        let resolved_on = ResolvedConfig::from_ffi(cfg, ReconnectPolicy::default()).unwrap();
        assert!(resolved_on.fields_ui_enabled);
    }
}
