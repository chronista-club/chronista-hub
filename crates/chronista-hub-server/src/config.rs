#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub namespace: String,
    pub database: String,
    pub db_url: String,
    pub db_auth: Option<DbAuth>,
    pub auto_migrate: bool,
    pub migrations_dir: String,
    pub db_check_secs: u64,
    pub unison_addr: String,
    pub unison_cert: UnisonCert,
    pub unison_cert_out: Option<String>,
    /// ブラウザ向け WebTransport の待ち受け（未設定なら WebSocket `/unison` だけ）。
    pub web_transport_addr: Option<String>,
    pub federation_auth_required: bool,
    pub fields_ui_enabled: bool,
    pub moderation: ModerationConfig,
    pub auth: AuthConfig,
}

#[derive(Clone)]
pub struct ModerationConfig {
    pub webhook_url: Option<String>,
    pub blocked_terms: Vec<String>,
    pub burst_limit: usize,
}

impl std::fmt::Debug for ModerationConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModerationConfig")
            .field(
                "webhook_url",
                &self.webhook_url.as_ref().map(|_| "<redacted>"),
            )
            .field("blocked_terms_count", &self.blocked_terms.len())
            .field("burst_limit", &self.burst_limit)
            .finish()
    }
}

impl Default for ModerationConfig {
    fn default() -> Self {
        Self {
            webhook_url: None,
            blocked_terms: Vec::new(),
            burst_limit: 20,
        }
    }
}

// 資格情報を Debug ログへ漏らさないよう、password は伏せる。
#[derive(Clone, PartialEq, Eq)]
pub struct DbAuth {
    pub level: DbAuthLevel,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for DbAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbAuth")
            .field("level", &self.level)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbAuthLevel {
    Root,
    Namespace,
    Database,
}

#[derive(Debug, Clone)]
pub enum UnisonCert {
    Dev,
    SelfSigned { sans: Vec<String> },
    File { cert_path: String, key_path: String },
}

#[derive(Debug, Clone)]
pub struct SettingsConfig {
    pub client_id: String,
    pub public_url: String,
    pub audience: String,
    /// ブラウザへ案内する WebTransport の URL（`https://host:port/`）。無ければ WebSocket だけを使う。
    pub web_transport_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub issuer: String,
    pub jwks_url: String,
    pub audiences: Vec<String>,
    pub stub_auth_allowed: bool,
    pub allow_stub_app_token: bool,
    pub admin_key: Option<String>,
    pub jwks_refresh_secs: u64,
    pub settings: Option<SettingsConfig>,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let issuer = std::env::var("CREO_ID_ISSUER")
            .unwrap_or_else(|_| "https://id.creo-memories.in/".into());
        let jwks_url = std::env::var("CREO_ID_JWKS_URL")
            .unwrap_or_else(|_| format!("{}.well-known/jwks.json", trailing_slash(&issuer)));
        let audiences = std::env::var("CREO_ID_AUDIENCES")
            .ok()
            .map(|s| {
                s.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["chronista-hub".into()]);

        let unison_cert = match std::env::var("CHRONISTA_HUB_CERT_MODE").as_deref() {
            Ok("self-signed") | Ok("selfsigned") => {
                let sans = std::env::var("CHRONISTA_HUB_CERT_SANS")
                    .ok()
                    .map(|s| {
                        s.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect::<Vec<_>>()
                    })
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| vec!["localhost".into(), "::1".into(), "127.0.0.1".into()]);
                UnisonCert::SelfSigned { sans }
            }
            Ok("file") => UnisonCert::File {
                cert_path: std::env::var("CHRONISTA_HUB_CERT_PATH").unwrap_or_default(),
                key_path: std::env::var("CHRONISTA_HUB_CERT_KEY_PATH").unwrap_or_default(),
            },
            _ => UnisonCert::Dev,
        };
        let unison_cert_out = std::env::var("CHRONISTA_HUB_CERT_OUT")
            .ok()
            .filter(|s| !s.is_empty());
        let federation_auth_required = parse_federation_auth_required(
            std::env::var("CHRONISTA_HUB_FEDERATION_AUTH")
                .ok()
                .as_deref(),
        );
        let fields_ui_enabled = parse_fields_ui_enabled(
            std::env::var("CHRONISTA_HUB_FIELDS_UI_ENABLED")
                .ok()
                .as_deref(),
        );
        let moderation = ModerationConfig {
            webhook_url: parse_moderation_webhook_url(
                std::env::var("HUB_MODERATION_WEBHOOK_URL").ok().as_deref(),
            ),
            blocked_terms: std::env::var("HUB_CONTENT_FILTER_WORDS")
                .ok()
                .map(|s| {
                    s.split(',')
                        .map(str::trim)
                        .filter(|w| !w.is_empty())
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default(),
            burst_limit: std::env::var("HUB_MESSAGE_BURST_LIMIT")
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(20),
        };

        let db_url = resolve_db_url(
            std::env::var("CHRONISTA_HUB_DB_URL").ok().as_deref(),
            std::env::var("CHRONISTA_HUB_DB_PATH").ok().as_deref(),
        );
        let db_auth = parse_db_auth(
            std::env::var("SURREALDB_USERNAME").ok().as_deref(),
            std::env::var("SURREALDB_PASSWORD").ok().as_deref(),
            std::env::var("SURREALDB_AUTH_LEVEL").ok().as_deref(),
        )?;

        Ok(Config {
            port: std::env::var("CHRONISTA_HUB_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(3000),
            namespace: std::env::var("SURREALDB_NAMESPACE").unwrap_or_else(|_| "chronista".into()),
            database: std::env::var("SURREALDB_DATABASE").unwrap_or_else(|_| "hub".into()),
            db_url,
            db_auth,
            auto_migrate: std::env::var("AUTO_MIGRATE_ENABLED").as_deref() == Ok("true"),
            migrations_dir: std::env::var("MIGRATIONS_DIR")
                .unwrap_or_else(|_| "./migrations".into()),
            db_check_secs: std::env::var("CHRONISTA_HUB_DB_CHECK_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(10)
                .max(2),
            unison_addr: std::env::var("CHRONISTA_HUB_UNISON_ADDR")
                .unwrap_or_else(|_| "[::1]:7879".into()),
            unison_cert,
            unison_cert_out,
            web_transport_addr: std::env::var("HUB_WEBTRANSPORT_ADDR")
                .ok()
                .filter(|s| !s.is_empty()),
            federation_auth_required,
            fields_ui_enabled,
            moderation,
            auth: AuthConfig {
                issuer,
                jwks_url,
                audiences,
                stub_auth_allowed: std::env::var("STUB_AUTH_ALLOWED").as_deref() == Ok("true"),
                allow_stub_app_token: std::env::var("STUB_APP_TOKEN_ALLOWED").as_deref()
                    == Ok("true"),
                admin_key: std::env::var("HUB_ADMIN_KEY")
                    .ok()
                    .filter(|s| !s.is_empty()),
                jwks_refresh_secs: std::env::var("JWKS_REFRESH_SECS")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(300),
                settings: std::env::var("HUB_CLIENT_ID")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(|client_id| SettingsConfig {
                        client_id,
                        public_url: std::env::var("HUB_PUBLIC_URL")
                            .ok()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "https://hub.chronista.club".into())
                            .trim_end_matches('/')
                            .to_string(),
                        audience: std::env::var("HUB_LOGIN_AUDIENCE")
                            .ok()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "https://id.anycreative.tech".into()),
                        web_transport_url: std::env::var("HUB_WEBTRANSPORT_URL")
                            .ok()
                            .filter(|s| s.starts_with("https://")),
                    }),
            },
        })
    }
}

// 設定漏れや誤記で匿名の登録・中継が開かないよう、緩和は明示の "permissive" だけにする。
pub fn parse_federation_auth_required(value: Option<&str>) -> bool {
    value != Some("permissive")
}

/// Web 面での Field UI・`/@handle~slug` 会場案内ページ有効化フラグ（既定 `false`）。
pub fn parse_fields_ui_enabled(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

/// 通報 Webhook URL は `https://` またはローカル試験用の loopback `http://` のみ受理する。
pub fn parse_moderation_webhook_url(value: Option<&str>) -> Option<String> {
    let raw = value.map(str::trim).filter(|s| !s.is_empty())?;
    let parsed = reqwest::Url::parse(raw).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let ok = match parsed.scheme() {
        "https" => true,
        "http" => matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"),
        _ => false,
    };
    if ok {
        Some(raw.to_string())
    } else {
        tracing::warn!(
            scheme = %parsed.scheme(),
            host = %host,
            "ignoring HUB_MODERATION_WEBHOOK_URL with disallowed scheme/host"
        );
        None
    }
}

pub fn resolve_db_url(db_url: Option<&str>, db_path: Option<&str>) -> String {
    if let Some(url) = db_url.filter(|s| !s.is_empty()) {
        return url.to_string();
    }
    let path = db_path
        .filter(|s| !s.is_empty())
        .unwrap_or("./data/hub.rocksdb");
    format!("rocksdb://{path}")
}

// 片方だけの認証設定を無認証扱いにしないよう、不完全な資格情報は起動エラーにする。
pub fn parse_db_auth(
    username: Option<&str>,
    password: Option<&str>,
    level: Option<&str>,
) -> anyhow::Result<Option<DbAuth>> {
    let username = username.filter(|s| !s.is_empty());
    let password = password.filter(|s| !s.is_empty());
    let (username, password) = match (username, password) {
        (None, None) => return Ok(None),
        (Some(u), Some(p)) => (u, p),
        _ => anyhow::bail!("SURREALDB_USERNAME と SURREALDB_PASSWORD は両方設定する"),
    };
    let level = match level.filter(|s| !s.is_empty()).unwrap_or("database") {
        "root" => DbAuthLevel::Root,
        "namespace" => DbAuthLevel::Namespace,
        "database" => DbAuthLevel::Database,
        other => {
            anyhow::bail!("SURREALDB_AUTH_LEVEL={other:?} は不正 (root / namespace / database)")
        }
    };
    Ok(Some(DbAuth {
        level,
        username: username.to_string(),
        password: password.to_string(),
    }))
}

fn trailing_slash(s: &str) -> String {
    if s.ends_with('/') {
        s.to_string()
    } else {
        format!("{s}/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn federation_auth_is_fail_closed_unless_explicitly_permissive() {
        for v in [
            None,
            Some(""),
            Some("required"),
            Some("true"),
            Some("1"),
            Some("false"),
            Some("permisive"),
        ] {
            assert!(parse_federation_auth_required(v), "{v:?}");
        }
        assert!(!parse_federation_auth_required(Some("permissive")));
    }

    #[test]
    fn db_url_defaults_to_embedded_rocksdb() {
        assert_eq!(resolve_db_url(None, None), "rocksdb://./data/hub.rocksdb");
    }

    #[test]
    fn db_url_falls_back_to_legacy_db_path() {
        assert_eq!(
            resolve_db_url(None, Some("/app/data/hub.rocksdb")),
            "rocksdb:///app/data/hub.rocksdb"
        );
    }

    #[test]
    fn db_url_wins_over_db_path() {
        assert_eq!(
            resolve_db_url(
                Some("ws://100.82.103.64:8001"),
                Some("/app/data/hub.rocksdb")
            ),
            "ws://100.82.103.64:8001"
        );
    }

    #[test]
    fn empty_db_url_is_unset() {
        assert_eq!(resolve_db_url(Some(""), Some("/x")), "rocksdb:///x");
    }

    #[test]
    fn db_auth_absent_is_none() {
        assert_eq!(parse_db_auth(None, None, None).unwrap(), None);
    }

    #[test]
    fn db_auth_defaults_to_database_level() {
        let auth = parse_db_auth(Some("hub"), Some("secret"), None)
            .unwrap()
            .unwrap();
        assert_eq!(auth.level, DbAuthLevel::Database);
        assert_eq!(auth.username, "hub");
        assert_eq!(auth.password, "secret");
    }

    #[test]
    fn db_auth_level_is_parsed() {
        for (s, level) in [
            ("root", DbAuthLevel::Root),
            ("namespace", DbAuthLevel::Namespace),
            ("database", DbAuthLevel::Database),
        ] {
            let auth = parse_db_auth(Some("u"), Some("p"), Some(s))
                .unwrap()
                .unwrap();
            assert_eq!(auth.level, level);
        }
    }

    #[test]
    fn db_auth_rejects_half_configured_credentials() {
        assert!(parse_db_auth(Some("u"), None, None).is_err());
        assert!(parse_db_auth(None, Some("p"), None).is_err());
    }

    #[test]
    fn db_auth_rejects_unknown_level() {
        assert!(parse_db_auth(Some("u"), Some("p"), Some("admin")).is_err());
    }

    #[test]
    fn db_auth_debug_does_not_leak_password() {
        let auth = parse_db_auth(Some("u"), Some("hunter2"), None)
            .unwrap()
            .unwrap();
        assert!(!format!("{auth:?}").contains("hunter2"));
    }

    #[test]
    fn fields_ui_flag_defaults_to_false_and_accepts_true_or_one() {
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
            assert_eq!(parse_fields_ui_enabled(raw), expected, "raw={raw:?}");
        }
    }
}
