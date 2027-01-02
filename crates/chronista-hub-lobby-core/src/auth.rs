//! Creo ID の OAuth2 Authorization Code + PKCE（S256）。Hub への通信のうち、これだけが HTTP を使う。
//!
//! - iOS / visionOS: `ASWebAuthenticationSession` が返した custom scheme URL を [`PkceFlow::parse_callback`] にそのまま渡す。
//! - デスクトップ: [`LoopbackCallback`] が `127.0.0.1:<port>` で 1 回だけ callback を受ける。
//!
//! Endpoint は Web `/settings` と同じく issuer 相対の `authorize` / `oauth/token`。

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::persist::{StoreError, read_json, remove_file, write_json_atomic};

pub const DEFAULT_ISSUER: &str = "https://id.creo-memories.in/";
pub const DEFAULT_AUDIENCE: &str = "https://hub.chronista.club";
pub const DEFAULT_SCOPE: &str = "openid profile email offline_access";
/// 期限の手前この時間を切ったら更新する。
pub const DEFAULT_REFRESH_MARGIN: Duration = Duration::from_secs(60);
/// `Authenticator` の token endpoint HTTP 呼び出しの上限時間。
pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(30);

fn build_http_client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .expect("failed to build reqwest client with timeout")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    InvalidConfig(String),
    /// 認可サーバーが `error=` を返した（利用者の拒否など）。
    Denied {
        error: String,
        description: Option<String>,
    },
    StateMismatch,
    MissingCode,
    /// callback が登録した redirect_uri と一致しない。
    CallbackMismatch,
    Http {
        status: u16,
        message: String,
    },
    Transport(String),
    Timeout,
    /// 保存済みトークンが無い、または refresh が拒否された。ログインからやり直す。
    LoginRequired,
    Store(StoreError),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig(m) => write!(f, "invalid OIDC config: {m}"),
            Self::Denied { error, description } => match description {
                Some(d) => write!(f, "authorization denied: {error} ({d})"),
                None => write!(f, "authorization denied: {error}"),
            },
            Self::StateMismatch => f.write_str("state mismatch in authorization callback"),
            Self::MissingCode => f.write_str("authorization callback has no code"),
            Self::CallbackMismatch => f.write_str("callback does not match redirect_uri"),
            Self::Http { status, message } => write!(f, "token endpoint HTTP {status}: {message}"),
            Self::Transport(m) => write!(f, "token endpoint transport: {m}"),
            Self::Timeout => f.write_str("timed out waiting for the authorization callback"),
            Self::LoginRequired => f.write_str("login required"),
            Self::Store(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for AuthError {}

impl From<StoreError> for AuthError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcConfig {
    pub issuer: String,
    pub audience: String,
    pub scope: String,
    pub client_id: String,
    pub redirect_uri: String,
}

impl OidcConfig {
    pub fn new(client_id: impl Into<String>, redirect_uri: impl Into<String>) -> Self {
        Self {
            issuer: DEFAULT_ISSUER.into(),
            audience: DEFAULT_AUDIENCE.into(),
            scope: DEFAULT_SCOPE.into(),
            client_id: client_id.into(),
            redirect_uri: redirect_uri.into(),
        }
    }

    fn endpoint(&self, path: &str) -> Result<Url, AuthError> {
        let mut base =
            Url::parse(&self.issuer).map_err(|e| AuthError::InvalidConfig(e.to_string()))?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        base.join(path)
            .map_err(|e| AuthError::InvalidConfig(e.to_string()))
    }

    pub fn authorization_endpoint(&self) -> Result<Url, AuthError> {
        self.endpoint("authorize")
    }

    pub fn token_endpoint(&self) -> Result<Url, AuthError> {
        self.endpoint("oauth/token")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub token_type: String,
    pub scope: Option<String>,
    /// Unix 秒。サーバーが `expires_in` を返さなかったときは `None`（期限判定しない）。
    pub expires_at: Option<u64>,
}

impl TokenSet {
    pub fn expires_within(&self, margin: Duration, now: SystemTime) -> bool {
        let Some(at) = self.expires_at else {
            return false;
        };
        let now = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        now + margin >= Duration::from_secs(at)
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

impl TokenResponse {
    fn into_tokens(self, previous_refresh: Option<String>, now: SystemTime) -> TokenSet {
        let now = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        TokenSet {
            access_token: self.access_token,
            refresh_token: self.refresh_token.or(previous_refresh),
            id_token: self.id_token,
            token_type: self.token_type.unwrap_or_else(|| "Bearer".into()),
            scope: self.scope,
            expires_at: self.expires_in.map(|s| now.saturating_add(s)),
        }
    }
}

const UNRESERVED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

fn random_unreserved(len: usize) -> String {
    (0..len)
        .map(|_| UNRESERVED[rand::random_range(0..UNRESERVED.len())] as char)
        .collect()
}

/// RFC 7636 §4.2 の S256: `BASE64URL-NOPAD(SHA256(ASCII(code_verifier)))`。
pub fn code_challenge_s256(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn same_endpoint(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
        && a.path() == b.path()
}

/// callback URL（custom scheme / loopback どちらでも）から `code` を取り出す純粋関数。
/// `redirect_uri` と scheme・host・port・path が一致し、`state` が一致するときだけ成功する。
pub fn parse_callback(
    callback_url: &str,
    redirect_uri: &str,
    expected_state: &str,
) -> Result<String, AuthError> {
    let callback = Url::parse(callback_url).map_err(|_| AuthError::CallbackMismatch)?;
    let registered =
        Url::parse(redirect_uri).map_err(|e| AuthError::InvalidConfig(e.to_string()))?;
    if !same_endpoint(&callback, &registered) {
        return Err(AuthError::CallbackMismatch);
    }
    let param = |name: &str| {
        callback
            .query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    if param("state").as_deref() != Some(expected_state) {
        return Err(AuthError::StateMismatch);
    }
    if let Some(error) = param("error") {
        return Err(AuthError::Denied {
            error,
            description: param("error_description"),
        });
    }
    param("code")
        .filter(|c| !c.is_empty())
        .ok_or(AuthError::MissingCode)
}

/// 1 回のログインに使う PKCE の秘密（verifier / state）。アプリ再起動をまたぐときは
/// [`PkceFlow::from_parts`] で復元できる。
#[derive(Debug, Clone)]
pub struct PkceFlow {
    config: OidcConfig,
    verifier: String,
    state: String,
}

impl PkceFlow {
    pub fn new(config: OidcConfig) -> Self {
        Self {
            config,
            verifier: random_unreserved(64),
            state: random_unreserved(32),
        }
    }

    pub fn from_parts(
        config: OidcConfig,
        verifier: impl Into<String>,
        state: impl Into<String>,
    ) -> Result<Self, AuthError> {
        let verifier = verifier.into();
        if !(43..=128).contains(&verifier.len())
            || !verifier.bytes().all(|b| UNRESERVED.contains(&b))
        {
            return Err(AuthError::InvalidConfig(
                "code_verifier must be 43..128 unreserved characters".into(),
            ));
        }
        Ok(Self {
            config,
            verifier,
            state: state.into(),
        })
    }

    pub fn config(&self) -> &OidcConfig {
        &self.config
    }

    pub fn code_verifier(&self) -> &str {
        &self.verifier
    }

    pub fn code_challenge(&self) -> String {
        code_challenge_s256(&self.verifier)
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn authorize_url(&self) -> Result<String, AuthError> {
        self.authorize_url_with_prompt(None)
    }

    pub fn authorize_url_with_prompt(&self, prompt: Option<&str>) -> Result<String, AuthError> {
        let mut url = self.config.authorization_endpoint()?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("response_type", "code")
                .append_pair("client_id", &self.config.client_id)
                .append_pair("redirect_uri", &self.config.redirect_uri)
                .append_pair("scope", &self.config.scope)
                .append_pair("audience", &self.config.audience)
                .append_pair("state", &self.state)
                .append_pair("code_challenge", &self.code_challenge())
                .append_pair("code_challenge_method", "S256");
            if let Some(trimmed) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
                pairs.append_pair("prompt", trimmed);
            }
        }
        Ok(url.into())
    }

    pub fn parse_callback(&self, callback_url: &str) -> Result<String, AuthError> {
        parse_callback(callback_url, &self.config.redirect_uri, &self.state)
    }

    pub async fn exchange_code(
        &self,
        http: &reqwest::Client,
        code: &str,
    ) -> Result<TokenSet, AuthError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", self.config.client_id.as_str()),
            ("code", code),
            ("code_verifier", self.verifier.as_str()),
            ("redirect_uri", self.config.redirect_uri.as_str()),
        ];
        let response = post_token(http, &self.config, &form).await?;
        Ok(response.into_tokens(None, SystemTime::now()))
    }
}

/// `refresh_token` で更新する。応答に新しい refresh token が無ければ以前のものを引き継ぐ。
pub async fn refresh_tokens(
    http: &reqwest::Client,
    config: &OidcConfig,
    current: &TokenSet,
) -> Result<TokenSet, AuthError> {
    let refresh = current
        .refresh_token
        .as_deref()
        .ok_or(AuthError::LoginRequired)?;
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", config.client_id.as_str()),
        ("refresh_token", refresh),
    ];
    let response = post_token(http, config, &form).await?;
    Ok(response.into_tokens(current.refresh_token.clone(), SystemTime::now()))
}

async fn post_token(
    http: &reqwest::Client,
    config: &OidcConfig,
    form: &[(&str, &str)],
) -> Result<TokenResponse, AuthError> {
    let response = http
        .post(config.token_endpoint()?)
        .form(form)
        .send()
        .await
        .map_err(|e| AuthError::Transport(e.to_string()))?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AuthError::Transport(e.to_string()))?;
    if !status.is_success() {
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let message = body
            .get("error_description")
            .or_else(|| body.get("error"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| status.to_string());
        return Err(AuthError::Http {
            status: status.as_u16(),
            message,
        });
    }
    serde_json::from_slice(&bytes).map_err(|e| AuthError::Transport(format!("token response: {e}")))
}

/// デスクトップ用の単発 loopback callback。`wait` を drop すれば listener も閉じる（キャンセル安全）。
pub struct LoopbackCallback {
    listener: TcpListener,
    redirect_uri: String,
    path: String,
}

const MAX_REQUEST_HEAD: usize = 8 * 1024;
const PER_CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
const CALLBACK_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; frame-ancestors 'none'";

const CALLBACK_SUCCESS_HTML: &str = r##"<!doctype html>
<html lang="ja">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Chronista Hub — ログイン完了</title>
<style>
:root{color-scheme:dark light;--bg:#110c05;--halo:rgba(235,200,91,.16);--card:#1b150c;--border:rgba(255,251,245,.11);--fg:#fffbf5;--muted:#b7ae9f;--accent:#66ac69;--accent-bg:rgba(102,172,105,.16);--accent-border:rgba(102,172,105,.4)}
@media (prefers-color-scheme:light){:root{--bg:#f6f2ea;--halo:rgba(223,169,55,.16);--card:#fff;--border:rgba(29,23,16,.11);--fg:#1d1710;--muted:#665d50;--accent:#2e7d32;--accent-bg:rgba(102,172,105,.14);--accent-border:rgba(46,125,50,.32)}}
*{box-sizing:border-box}
body{margin:0;min-height:100dvh;display:grid;place-items:center;padding:24px;background:radial-gradient(circle at 50% 24%,var(--halo),transparent 58%),var(--bg);color:var(--fg);font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","Hiragino Sans","Noto Sans JP",sans-serif;line-height:1.6}
main{width:100%;max-width:420px;padding:36px 28px;border:1px solid var(--border);border-radius:18px;background:var(--card);text-align:center;box-shadow:0 18px 48px rgba(0,0,0,.2)}
.mark{display:inline-flex;margin-bottom:18px;color:var(--fg)}
.badge{display:inline-flex;align-items:center;gap:6px;padding:4px 12px;border-radius:999px;border:1px solid var(--accent-border);background:var(--accent-bg);color:var(--accent);font-size:12px;font-weight:600;letter-spacing:.02em;margin-bottom:14px}
h1{margin:0 0 10px;font-size:20px;font-weight:650;letter-spacing:-.01em}
p{margin:0;color:var(--muted);font-size:14px}
</style>
</head>
<body>
<main>
<div class="mark"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="52" height="52" aria-hidden="true"><g id="hub-mark"><defs><linearGradient id="core-gold" x1="20%" y1="15%" x2="80%" y2="85%"><stop offset="0%" stop-color="#f5da7b"/><stop offset="100%" stop-color="#dfa937"/></linearGradient></defs><line x1="54.4" y1="152.4" x2="195.9" y2="124.3" stroke="#8fd4b8" stroke-width="5.5" stroke-opacity="0.30" stroke-linecap="round"/><line x1="109.9" y1="36.7" x2="143.8" y2="198.6" stroke="#8fd4b8" stroke-width="5.5" stroke-opacity="0.46" stroke-linecap="round"/><path d="M106.2 9.1C103.5 9.6 99.9 10.6 97.2 12.0C94.5 13.3 92.0 15.1 89.9 17.4C87.8 19.6 85.8 22.5 84.5 25.5C83.2 28.5 82.3 32.0 82.2 35.5C82.1 39.0 82.9 43.2 83.9 46.4C84.9 49.6 87.1 51.5 88.3 54.6C89.5 57.6 91.0 61.4 90.8 64.5C90.7 67.6 88.5 70.3 87.2 73.2C85.9 76.1 84.5 78.9 83.1 81.8C81.7 84.6 80.4 87.4 79.0 90.2C77.7 93.1 76.2 96.2 74.8 99.0C73.5 101.8 72.3 104.4 70.9 107.3C69.5 110.1 68.2 113.6 66.6 116.2C64.9 118.8 63.7 121.6 60.9 123.0C58.2 124.5 53.4 124.1 50.0 125.0C46.7 125.8 43.7 126.6 41.0 128.1C38.2 129.6 35.7 131.7 33.7 133.9C31.7 136.2 30.0 138.5 28.8 141.6C27.7 144.7 26.6 148.9 26.6 152.5C26.6 156.1 27.7 160.3 28.9 163.4C30.0 166.4 31.7 168.7 33.7 171.0C35.7 173.2 38.2 175.3 41.0 176.8C43.7 178.2 46.6 179.5 50.0 179.9C53.5 180.3 58.4 180.0 61.8 179.2C65.3 178.5 67.7 176.4 70.8 175.1C73.8 173.9 76.9 171.9 79.9 172.0C83.0 172.1 86.1 174.3 89.0 175.6C91.9 176.9 94.4 178.4 97.2 179.8C99.9 181.2 103.1 182.5 105.7 184.2C108.2 185.9 111.2 187.2 112.6 190.1C114.0 192.9 113.4 197.9 114.1 201.4C114.8 205.0 115.6 208.5 116.9 211.4C118.1 214.3 119.7 216.5 121.7 218.7C123.7 220.8 126.2 222.9 128.9 224.4C131.6 225.9 134.5 227.3 138.0 227.8C141.5 228.4 146.4 228.4 149.9 227.7C153.4 227.1 156.4 225.7 159.1 224.1C161.8 222.5 164.1 220.6 166.1 218.3C168.1 216.0 169.8 213.5 171.1 210.5C172.3 207.5 173.3 204.0 173.5 200.5C173.7 197.1 173.0 193.0 172.2 189.7C171.3 186.3 168.8 183.8 168.4 180.6C167.9 177.4 168.3 173.5 169.3 170.6C170.3 167.7 172.5 165.8 174.2 163.3C176.0 160.8 177.5 157.8 179.7 155.7C181.8 153.6 183.8 151.6 187.1 150.7C190.4 149.8 196.0 150.9 199.6 150.3C203.3 149.7 206.4 148.5 209.1 147.0C211.8 145.5 214.0 143.6 215.9 141.3C217.9 139.0 219.5 136.7 220.5 133.4C221.6 130.2 222.3 125.3 222.0 121.7C221.8 118.0 220.4 114.5 218.9 111.7C217.5 108.8 215.4 106.5 213.2 104.5C211.0 102.6 208.7 101.0 205.6 99.9C202.6 98.8 198.7 98.1 195.1 98.0C191.5 98.0 187.5 99.9 184.2 99.6C180.9 99.4 177.7 97.9 175.1 96.3C172.5 94.6 170.9 92.0 168.7 89.9C166.6 87.8 164.6 85.7 162.5 83.5C160.3 81.4 158.2 79.2 156.1 77.0C154.0 74.9 151.9 72.7 149.8 70.6C147.6 68.4 145.5 66.3 143.4 64.1C141.3 61.9 138.5 60.2 137.3 57.3C136.1 54.4 136.1 50.4 136.2 46.7C136.2 43.1 137.9 39.1 137.7 35.5C137.6 31.9 136.5 28.2 135.3 25.2C134.0 22.2 132.1 19.6 130.0 17.4C127.9 15.2 125.4 13.3 122.7 11.9C119.9 10.6 116.2 9.6 113.5 9.1C110.8 8.6 109.0 8.6 106.2 9.1Z M124.4 63.3C123.6 63.7 122.3 64.5 121.7 65.4C121.1 66.4 120.9 67.7 120.8 69.1C120.8 70.4 121.1 72.2 121.2 73.6C121.4 75.0 121.6 76.0 121.8 77.2C122.1 78.5 122.3 79.8 122.6 81.1C122.8 82.3 123.0 83.3 123.5 84.5C123.9 85.6 124.5 87.0 125.3 87.9C126.0 88.8 127.1 89.4 128.0 89.9C128.9 90.4 129.7 90.6 130.7 90.9C131.8 91.2 133.1 91.6 134.3 91.9C135.6 92.2 136.8 92.6 138.0 93.0C139.2 93.4 140.5 94.0 141.6 94.4C142.7 94.9 143.4 95.3 144.3 95.8C145.2 96.4 146.1 96.9 147.0 97.6C147.9 98.2 148.9 98.9 149.8 99.6C150.6 100.3 151.3 101.0 152.1 101.7C152.8 102.5 153.6 103.3 154.3 104.1C155.0 104.9 155.5 105.6 156.1 106.5C156.7 107.3 157.3 108.3 157.9 109.3C158.5 110.3 159.2 111.6 159.7 112.6C160.3 113.6 160.7 114.5 161.3 115.3C161.9 116.2 162.4 117.2 163.4 117.7C164.3 118.2 165.9 118.6 167.0 118.4C168.0 118.1 169.0 117.0 169.6 116.2C170.3 115.4 170.6 114.7 170.9 113.5C171.2 112.3 171.6 110.3 171.4 109.0C171.2 107.6 170.5 106.4 169.9 105.3C169.3 104.3 168.5 103.5 167.9 102.7C167.3 102.0 166.8 101.5 166.1 100.7C165.4 100.0 164.3 98.9 163.5 98.1C162.8 97.3 162.3 96.8 161.5 96.0C160.8 95.3 159.9 94.3 159.1 93.5C158.3 92.8 157.8 92.2 157.0 91.4C156.3 90.7 155.4 89.8 154.7 89.0C153.9 88.2 153.2 87.5 152.5 86.8C151.7 86.0 151.0 85.3 150.2 84.5C149.5 83.7 148.7 82.9 147.9 82.1C147.2 81.4 146.6 80.7 145.8 79.9C145.0 79.2 144.2 78.3 143.4 77.5C142.7 76.8 142.1 76.2 141.3 75.4C140.6 74.6 139.6 73.6 138.9 72.9C138.1 72.1 137.7 71.6 136.9 70.9C136.1 70.1 135.1 69.1 134.3 68.3C133.6 67.5 133.0 67.0 132.2 66.3C131.5 65.7 130.8 65.0 129.8 64.5C128.8 63.9 127.1 63.3 126.2 63.1C125.3 62.9 125.1 62.9 124.4 63.3Z M105.3 66.3C104.8 66.5 103.2 66.7 102.3 67.3C101.4 67.8 100.6 68.7 99.9 69.6C99.2 70.5 98.6 71.5 98.1 72.5C97.5 73.5 97.0 74.5 96.6 75.4C96.1 76.4 95.8 77.1 95.3 78.1C94.8 79.2 94.1 80.7 93.5 81.7C93.0 82.8 92.7 83.5 92.2 84.5C91.8 85.4 91.3 86.3 90.8 87.4C90.3 88.5 89.7 89.8 89.2 90.8C88.7 91.9 88.4 92.5 87.9 93.5C87.4 94.6 86.8 95.8 86.3 96.9C85.8 97.9 85.3 98.9 84.8 99.9C84.4 100.9 84.0 101.6 83.5 102.6C83.0 103.7 82.3 105.2 81.8 106.2C81.3 107.3 81.0 108.0 80.5 109.0C80.0 109.9 79.5 110.9 79.0 112.0C78.5 113.0 77.9 114.3 77.5 115.3C77.0 116.3 76.6 117.0 76.2 118.0C75.7 119.1 75.0 120.6 74.5 121.7C74.1 122.7 73.8 123.2 73.6 124.4C73.4 125.6 73.2 127.7 73.4 128.9C73.5 130.1 73.9 130.7 74.5 131.6C75.1 132.5 75.9 133.6 76.8 134.3C77.6 135.1 78.4 135.8 79.5 136.2C80.6 136.5 82.4 136.5 83.6 136.2C84.7 136.0 85.5 135.5 86.3 134.7C87.0 134.0 87.7 132.8 88.1 131.7C88.5 130.6 88.6 129.2 88.8 128.0C88.9 126.8 89.0 125.7 89.2 124.4C89.3 123.0 89.6 121.1 89.9 119.8C90.2 118.5 90.5 117.6 90.8 116.5C91.2 115.5 91.5 114.5 92.0 113.5C92.4 112.4 93.0 111.3 93.5 110.2C94.1 109.2 94.8 108.2 95.4 107.3C96.0 106.4 96.6 105.6 97.2 104.8C97.8 104.0 98.3 103.4 99.1 102.6C99.8 101.8 100.9 100.8 101.7 100.1C102.6 99.3 103.4 98.7 104.2 98.1C105.1 97.4 105.9 96.9 106.8 96.3C107.6 95.7 108.5 95.1 109.3 94.5C110.1 93.8 111.0 93.2 111.7 92.3C112.3 91.3 113.0 90.2 113.3 89.0C113.6 87.9 113.5 86.6 113.5 85.4C113.5 84.2 113.2 83.0 113.1 81.8C112.9 80.6 112.7 79.4 112.5 78.1C112.2 76.8 112.0 75.3 111.7 74.1C111.4 72.8 111.2 71.9 110.8 70.9C110.3 69.8 109.9 68.6 109.0 67.9C108.1 67.1 106.0 66.6 105.4 66.3C104.8 66.1 105.8 66.2 105.3 66.3Z M166.1 133.3C165.0 133.4 164.1 134.5 163.4 135.3C162.7 136.0 162.4 137.0 161.9 138.0C161.5 138.9 161.1 140.0 160.6 141.1C160.2 142.2 159.7 143.3 159.2 144.3C158.7 145.3 158.3 146.1 157.7 147.0C157.2 147.9 156.6 148.9 155.9 149.8C155.3 150.7 154.5 151.7 153.7 152.5C153.0 153.3 152.4 154.0 151.6 154.7C150.8 155.5 149.8 156.3 149.0 157.0C148.2 157.7 147.6 158.1 146.8 158.8C146.0 159.5 144.9 160.4 144.3 161.3C143.7 162.2 143.1 163.3 143.2 164.3C143.2 165.2 143.8 166.3 144.6 167.0C145.4 167.7 146.8 168.2 147.9 168.6C149.1 168.9 150.2 169.1 151.6 169.2C152.9 169.3 154.9 169.2 156.1 169.0C157.3 168.7 158.0 168.1 158.8 167.5C159.7 166.9 160.4 166.0 161.2 165.2C161.9 164.3 162.7 163.3 163.3 162.5C164.0 161.6 164.6 160.7 165.2 159.9C165.8 159.0 166.4 158.2 167.0 157.3C167.6 156.4 168.2 155.6 168.8 154.7C169.4 153.8 170.0 153.0 170.6 152.1C171.2 151.1 171.9 150.1 172.4 149.2C173.0 148.2 173.5 147.2 173.8 146.1C174.1 145.1 174.3 143.9 174.2 142.8C174.2 141.7 173.8 140.5 173.3 139.4C172.9 138.3 172.2 137.0 171.6 136.2C171.0 135.3 170.6 134.6 169.7 134.1C168.8 133.6 167.1 133.1 166.1 133.3Z M89.0 147.0C88.0 147.1 87.2 147.4 86.3 148.0C85.4 148.6 84.4 149.6 83.8 150.7C83.3 151.7 83.1 152.9 83.0 154.3C82.9 155.7 83.0 157.6 83.3 158.8C83.6 160.0 84.2 160.7 84.8 161.5C85.4 162.4 86.3 163.1 87.2 163.7C88.1 164.3 89.0 164.9 89.9 165.4C90.9 166.0 91.8 166.4 92.8 167.0C93.9 167.5 95.2 168.2 96.3 168.8C97.3 169.3 98.1 169.7 99.0 170.2C99.9 170.6 100.7 171.0 101.7 171.6C102.7 172.1 104.1 172.8 105.1 173.3C106.2 173.9 107.1 174.4 108.1 174.8C109.0 175.3 109.7 175.7 110.8 176.2C111.8 176.6 113.2 177.3 114.4 177.6C115.6 178.0 116.8 178.3 118.0 178.2C119.2 178.1 120.6 177.6 121.7 177.1C122.7 176.6 123.5 176.0 124.4 175.3C125.2 174.7 125.9 174.1 126.6 173.3C127.2 172.5 128.2 171.7 128.3 170.6C128.4 169.6 127.8 167.8 127.2 167.0C126.5 166.1 125.4 165.9 124.4 165.6C123.3 165.2 122.0 165.0 120.7 164.7C119.5 164.4 118.3 164.2 117.1 163.9C115.9 163.6 114.6 163.2 113.5 162.8C112.4 162.4 111.5 162.0 110.4 161.5C109.3 161.0 108.1 160.4 107.1 159.8C106.2 159.3 105.3 158.7 104.4 158.1C103.6 157.4 102.7 156.7 101.9 156.1C101.2 155.5 100.7 155.0 99.9 154.2C99.1 153.5 98.1 152.3 97.3 151.6C96.5 150.8 96.1 150.3 95.4 149.6C94.6 148.9 93.7 148.0 92.6 147.6C91.6 147.1 90.1 146.9 89.0 147.0Z" fill="currentColor" fill-rule="evenodd"/><circle cx="126" cy="128" r="27.0" fill="url(#core-gold)"/><circle cx="109.9" cy="36.7" r="19.0" fill="#f98f3a"/><circle cx="54.4" cy="152.4" r="19.0" fill="#54aad1"/><circle cx="195.9" cy="124.3" r="17.5" fill="#509a8f"/><circle cx="143.8" cy="198.6" r="21.0" fill="#66ac69"/></g></svg></div>
<div><span class="badge">✓ ログイン完了</span></div>
<h1>Chronista Hub にログインしました</h1>
<p>アプリへ自動で戻ります。切り替わらない場合は、このタブを閉じて Chronista Hub に戻ってください。</p>
</main>
</body>
</html>"##;

const CALLBACK_ERROR_HTML: &str = r##"<!doctype html>
<html lang="ja">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Chronista Hub — ログイン未完了</title>
<style>
:root{color-scheme:dark light;--bg:#110c05;--halo:rgba(249,143,58,.14);--card:#1b150c;--border:rgba(255,251,245,.11);--fg:#fffbf5;--muted:#b7ae9f;--accent:#f98f3a;--accent-bg:rgba(249,143,58,.15);--accent-border:rgba(249,143,58,.42)}
@media (prefers-color-scheme:light){:root{--bg:#f6f2ea;--halo:rgba(249,143,58,.14);--card:#fff;--border:rgba(29,23,16,.11);--fg:#1d1710;--muted:#665d50;--accent:#c25e10;--accent-bg:rgba(249,143,58,.14);--accent-border:rgba(194,94,16,.34)}}
*{box-sizing:border-box}
body{margin:0;min-height:100dvh;display:grid;place-items:center;padding:24px;background:radial-gradient(circle at 50% 24%,var(--halo),transparent 58%),var(--bg);color:var(--fg);font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","Hiragino Sans","Noto Sans JP",sans-serif;line-height:1.6}
main{width:100%;max-width:420px;padding:36px 28px;border:1px solid var(--border);border-radius:18px;background:var(--card);text-align:center;box-shadow:0 18px 48px rgba(0,0,0,.2)}
.mark{display:inline-flex;margin-bottom:18px;color:var(--fg)}
.badge{display:inline-flex;align-items:center;gap:6px;padding:4px 12px;border-radius:999px;border:1px solid var(--accent-border);background:var(--accent-bg);color:var(--accent);font-size:12px;font-weight:600;letter-spacing:.02em;margin-bottom:14px}
h1{margin:0 0 10px;font-size:20px;font-weight:650;letter-spacing:-.01em}
p{margin:0;color:var(--muted);font-size:14px}
</style>
</head>
<body>
<main>
<div class="mark"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="52" height="52" aria-hidden="true"><g id="hub-mark"><defs><linearGradient id="core-gold" x1="20%" y1="15%" x2="80%" y2="85%"><stop offset="0%" stop-color="#f5da7b"/><stop offset="100%" stop-color="#dfa937"/></linearGradient></defs><line x1="54.4" y1="152.4" x2="195.9" y2="124.3" stroke="#8fd4b8" stroke-width="5.5" stroke-opacity="0.30" stroke-linecap="round"/><line x1="109.9" y1="36.7" x2="143.8" y2="198.6" stroke="#8fd4b8" stroke-width="5.5" stroke-opacity="0.46" stroke-linecap="round"/><path d="M106.2 9.1C103.5 9.6 99.9 10.6 97.2 12.0C94.5 13.3 92.0 15.1 89.9 17.4C87.8 19.6 85.8 22.5 84.5 25.5C83.2 28.5 82.3 32.0 82.2 35.5C82.1 39.0 82.9 43.2 83.9 46.4C84.9 49.6 87.1 51.5 88.3 54.6C89.5 57.6 91.0 61.4 90.8 64.5C90.7 67.6 88.5 70.3 87.2 73.2C85.9 76.1 84.5 78.9 83.1 81.8C81.7 84.6 80.4 87.4 79.0 90.2C77.7 93.1 76.2 96.2 74.8 99.0C73.5 101.8 72.3 104.4 70.9 107.3C69.5 110.1 68.2 113.6 66.6 116.2C64.9 118.8 63.7 121.6 60.9 123.0C58.2 124.5 53.4 124.1 50.0 125.0C46.7 125.8 43.7 126.6 41.0 128.1C38.2 129.6 35.7 131.7 33.7 133.9C31.7 136.2 30.0 138.5 28.8 141.6C27.7 144.7 26.6 148.9 26.6 152.5C26.6 156.1 27.7 160.3 28.9 163.4C30.0 166.4 31.7 168.7 33.7 171.0C35.7 173.2 38.2 175.3 41.0 176.8C43.7 178.2 46.6 179.5 50.0 179.9C53.5 180.3 58.4 180.0 61.8 179.2C65.3 178.5 67.7 176.4 70.8 175.1C73.8 173.9 76.9 171.9 79.9 172.0C83.0 172.1 86.1 174.3 89.0 175.6C91.9 176.9 94.4 178.4 97.2 179.8C99.9 181.2 103.1 182.5 105.7 184.2C108.2 185.9 111.2 187.2 112.6 190.1C114.0 192.9 113.4 197.9 114.1 201.4C114.8 205.0 115.6 208.5 116.9 211.4C118.1 214.3 119.7 216.5 121.7 218.7C123.7 220.8 126.2 222.9 128.9 224.4C131.6 225.9 134.5 227.3 138.0 227.8C141.5 228.4 146.4 228.4 149.9 227.7C153.4 227.1 156.4 225.7 159.1 224.1C161.8 222.5 164.1 220.6 166.1 218.3C168.1 216.0 169.8 213.5 171.1 210.5C172.3 207.5 173.3 204.0 173.5 200.5C173.7 197.1 173.0 193.0 172.2 189.7C171.3 186.3 168.8 183.8 168.4 180.6C167.9 177.4 168.3 173.5 169.3 170.6C170.3 167.7 172.5 165.8 174.2 163.3C176.0 160.8 177.5 157.8 179.7 155.7C181.8 153.6 183.8 151.6 187.1 150.7C190.4 149.8 196.0 150.9 199.6 150.3C203.3 149.7 206.4 148.5 209.1 147.0C211.8 145.5 214.0 143.6 215.9 141.3C217.9 139.0 219.5 136.7 220.5 133.4C221.6 130.2 222.3 125.3 222.0 121.7C221.8 118.0 220.4 114.5 218.9 111.7C217.5 108.8 215.4 106.5 213.2 104.5C211.0 102.6 208.7 101.0 205.6 99.9C202.6 98.8 198.7 98.1 195.1 98.0C191.5 98.0 187.5 99.9 184.2 99.6C180.9 99.4 177.7 97.9 175.1 96.3C172.5 94.6 170.9 92.0 168.7 89.9C166.6 87.8 164.6 85.7 162.5 83.5C160.3 81.4 158.2 79.2 156.1 77.0C154.0 74.9 151.9 72.7 149.8 70.6C147.6 68.4 145.5 66.3 143.4 64.1C141.3 61.9 138.5 60.2 137.3 57.3C136.1 54.4 136.1 50.4 136.2 46.7C136.2 43.1 137.9 39.1 137.7 35.5C137.6 31.9 136.5 28.2 135.3 25.2C134.0 22.2 132.1 19.6 130.0 17.4C127.9 15.2 125.4 13.3 122.7 11.9C119.9 10.6 116.2 9.6 113.5 9.1C110.8 8.6 109.0 8.6 106.2 9.1Z M124.4 63.3C123.6 63.7 122.3 64.5 121.7 65.4C121.1 66.4 120.9 67.7 120.8 69.1C120.8 70.4 121.1 72.2 121.2 73.6C121.4 75.0 121.6 76.0 121.8 77.2C122.1 78.5 122.3 79.8 122.6 81.1C122.8 82.3 123.0 83.3 123.5 84.5C123.9 85.6 124.5 87.0 125.3 87.9C126.0 88.8 127.1 89.4 128.0 89.9C128.9 90.4 129.7 90.6 130.7 90.9C131.8 91.2 133.1 91.6 134.3 91.9C135.6 92.2 136.8 92.6 138.0 93.0C139.2 93.4 140.5 94.0 141.6 94.4C142.7 94.9 143.4 95.3 144.3 95.8C145.2 96.4 146.1 96.9 147.0 97.6C147.9 98.2 148.9 98.9 149.8 99.6C150.6 100.3 151.3 101.0 152.1 101.7C152.8 102.5 153.6 103.3 154.3 104.1C155.0 104.9 155.5 105.6 156.1 106.5C156.7 107.3 157.3 108.3 157.9 109.3C158.5 110.3 159.2 111.6 159.7 112.6C160.3 113.6 160.7 114.5 161.3 115.3C161.9 116.2 162.4 117.2 163.4 117.7C164.3 118.2 165.9 118.6 167.0 118.4C168.0 118.1 169.0 117.0 169.6 116.2C170.3 115.4 170.6 114.7 170.9 113.5C171.2 112.3 171.6 110.3 171.4 109.0C171.2 107.6 170.5 106.4 169.9 105.3C169.3 104.3 168.5 103.5 167.9 102.7C167.3 102.0 166.8 101.5 166.1 100.7C165.4 100.0 164.3 98.9 163.5 98.1C162.8 97.3 162.3 96.8 161.5 96.0C160.8 95.3 159.9 94.3 159.1 93.5C158.3 92.8 157.8 92.2 157.0 91.4C156.3 90.7 155.4 89.8 154.7 89.0C153.9 88.2 153.2 87.5 152.5 86.8C151.7 86.0 151.0 85.3 150.2 84.5C149.5 83.7 148.7 82.9 147.9 82.1C147.2 81.4 146.6 80.7 145.8 79.9C145.0 79.2 144.2 78.3 143.4 77.5C142.7 76.8 142.1 76.2 141.3 75.4C140.6 74.6 139.6 73.6 138.9 72.9C138.1 72.1 137.7 71.6 136.9 70.9C136.1 70.1 135.1 69.1 134.3 68.3C133.6 67.5 133.0 67.0 132.2 66.3C131.5 65.7 130.8 65.0 129.8 64.5C128.8 63.9 127.1 63.3 126.2 63.1C125.3 62.9 125.1 62.9 124.4 63.3Z M105.3 66.3C104.8 66.5 103.2 66.7 102.3 67.3C101.4 67.8 100.6 68.7 99.9 69.6C99.2 70.5 98.6 71.5 98.1 72.5C97.5 73.5 97.0 74.5 96.6 75.4C96.1 76.4 95.8 77.1 95.3 78.1C94.8 79.2 94.1 80.7 93.5 81.7C93.0 82.8 92.7 83.5 92.2 84.5C91.8 85.4 91.3 86.3 90.8 87.4C90.3 88.5 89.7 89.8 89.2 90.8C88.7 91.9 88.4 92.5 87.9 93.5C87.4 94.6 86.8 95.8 86.3 96.9C85.8 97.9 85.3 98.9 84.8 99.9C84.4 100.9 84.0 101.6 83.5 102.6C83.0 103.7 82.3 105.2 81.8 106.2C81.3 107.3 81.0 108.0 80.5 109.0C80.0 109.9 79.5 110.9 79.0 112.0C78.5 113.0 77.9 114.3 77.5 115.3C77.0 116.3 76.6 117.0 76.2 118.0C75.7 119.1 75.0 120.6 74.5 121.7C74.1 122.7 73.8 123.2 73.6 124.4C73.4 125.6 73.2 127.7 73.4 128.9C73.5 130.1 73.9 130.7 74.5 131.6C75.1 132.5 75.9 133.6 76.8 134.3C77.6 135.1 78.4 135.8 79.5 136.2C80.6 136.5 82.4 136.5 83.6 136.2C84.7 136.0 85.5 135.5 86.3 134.7C87.0 134.0 87.7 132.8 88.1 131.7C88.5 130.6 88.6 129.2 88.8 128.0C88.9 126.8 89.0 125.7 89.2 124.4C89.3 123.0 89.6 121.1 89.9 119.8C90.2 118.5 90.5 117.6 90.8 116.5C91.2 115.5 91.5 114.5 92.0 113.5C92.4 112.4 93.0 111.3 93.5 110.2C94.1 109.2 94.8 108.2 95.4 107.3C96.0 106.4 96.6 105.6 97.2 104.8C97.8 104.0 98.3 103.4 99.1 102.6C99.8 101.8 100.9 100.8 101.7 100.1C102.6 99.3 103.4 98.7 104.2 98.1C105.1 97.4 105.9 96.9 106.8 96.3C107.6 95.7 108.5 95.1 109.3 94.5C110.1 93.8 111.0 93.2 111.7 92.3C112.3 91.3 113.0 90.2 113.3 89.0C113.6 87.9 113.5 86.6 113.5 85.4C113.5 84.2 113.2 83.0 113.1 81.8C112.9 80.6 112.7 79.4 112.5 78.1C112.2 76.8 112.0 75.3 111.7 74.1C111.4 72.8 111.2 71.9 110.8 70.9C110.3 69.8 109.9 68.6 109.0 67.9C108.1 67.1 106.0 66.6 105.4 66.3C104.8 66.1 105.8 66.2 105.3 66.3Z M166.1 133.3C165.0 133.4 164.1 134.5 163.4 135.3C162.7 136.0 162.4 137.0 161.9 138.0C161.5 138.9 161.1 140.0 160.6 141.1C160.2 142.2 159.7 143.3 159.2 144.3C158.7 145.3 158.3 146.1 157.7 147.0C157.2 147.9 156.6 148.9 155.9 149.8C155.3 150.7 154.5 151.7 153.7 152.5C153.0 153.3 152.4 154.0 151.6 154.7C150.8 155.5 149.8 156.3 149.0 157.0C148.2 157.7 147.6 158.1 146.8 158.8C146.0 159.5 144.9 160.4 144.3 161.3C143.7 162.2 143.1 163.3 143.2 164.3C143.2 165.2 143.8 166.3 144.6 167.0C145.4 167.7 146.8 168.2 147.9 168.6C149.1 168.9 150.2 169.1 151.6 169.2C152.9 169.3 154.9 169.2 156.1 169.0C157.3 168.7 158.0 168.1 158.8 167.5C159.7 166.9 160.4 166.0 161.2 165.2C161.9 164.3 162.7 163.3 163.3 162.5C164.0 161.6 164.6 160.7 165.2 159.9C165.8 159.0 166.4 158.2 167.0 157.3C167.6 156.4 168.2 155.6 168.8 154.7C169.4 153.8 170.0 153.0 170.6 152.1C171.2 151.1 171.9 150.1 172.4 149.2C173.0 148.2 173.5 147.2 173.8 146.1C174.1 145.1 174.3 143.9 174.2 142.8C174.2 141.7 173.8 140.5 173.3 139.4C172.9 138.3 172.2 137.0 171.6 136.2C171.0 135.3 170.6 134.6 169.7 134.1C168.8 133.6 167.1 133.1 166.1 133.3Z M89.0 147.0C88.0 147.1 87.2 147.4 86.3 148.0C85.4 148.6 84.4 149.6 83.8 150.7C83.3 151.7 83.1 152.9 83.0 154.3C82.9 155.7 83.0 157.6 83.3 158.8C83.6 160.0 84.2 160.7 84.8 161.5C85.4 162.4 86.3 163.1 87.2 163.7C88.1 164.3 89.0 164.9 89.9 165.4C90.9 166.0 91.8 166.4 92.8 167.0C93.9 167.5 95.2 168.2 96.3 168.8C97.3 169.3 98.1 169.7 99.0 170.2C99.9 170.6 100.7 171.0 101.7 171.6C102.7 172.1 104.1 172.8 105.1 173.3C106.2 173.9 107.1 174.4 108.1 174.8C109.0 175.3 109.7 175.7 110.8 176.2C111.8 176.6 113.2 177.3 114.4 177.6C115.6 178.0 116.8 178.3 118.0 178.2C119.2 178.1 120.6 177.6 121.7 177.1C122.7 176.6 123.5 176.0 124.4 175.3C125.2 174.7 125.9 174.1 126.6 173.3C127.2 172.5 128.2 171.7 128.3 170.6C128.4 169.6 127.8 167.8 127.2 167.0C126.5 166.1 125.4 165.9 124.4 165.6C123.3 165.2 122.0 165.0 120.7 164.7C119.5 164.4 118.3 164.2 117.1 163.9C115.9 163.6 114.6 163.2 113.5 162.8C112.4 162.4 111.5 162.0 110.4 161.5C109.3 161.0 108.1 160.4 107.1 159.8C106.2 159.3 105.3 158.7 104.4 158.1C103.6 157.4 102.7 156.7 101.9 156.1C101.2 155.5 100.7 155.0 99.9 154.2C99.1 153.5 98.1 152.3 97.3 151.6C96.5 150.8 96.1 150.3 95.4 149.6C94.6 148.9 93.7 148.0 92.6 147.6C91.6 147.1 90.1 146.9 89.0 147.0Z" fill="currentColor" fill-rule="evenodd"/><circle cx="126" cy="128" r="27.0" fill="url(#core-gold)"/><circle cx="109.9" cy="36.7" r="19.0" fill="#f98f3a"/><circle cx="54.4" cy="152.4" r="19.0" fill="#54aad1"/><circle cx="195.9" cy="124.3" r="17.5" fill="#509a8f"/><circle cx="143.8" cy="198.6" r="21.0" fill="#66ac69"/></g></svg></div>
<div><span class="badge">! ログイン未完了</span></div>
<h1>ログインが完了しませんでした</h1>
<p>キャンセルまたはエラーによりログインを完了できませんでした。このタブを閉じて Chronista Hub に戻り、もう一度お試しください。</p>
</main>
</body>
</html>"##;

/// Selects the static HTML page returned by [`LoopbackCallback`] for a request target.
/// Never interpolates query parameters into the HTML response.
pub fn callback_page_html(request_target: &str) -> &'static str {
    let before_fragment = request_target.split('#').next().unwrap_or(request_target);
    let has_error = before_fragment
        .split_once('?')
        .and_then(|(_, q)| Url::parse(&format!("http://127.0.0.1/callback?{q}")).ok())
        .is_some_and(|url| {
            url.query_pairs()
                .any(|(k, v)| k == "error" && !v.is_empty())
        });
    if has_error {
        CALLBACK_ERROR_HTML
    } else {
        CALLBACK_SUCCESS_HTML
    }
}

impl LoopbackCallback {
    /// `127.0.0.1:<port>`（0 なら OS が空きポートを選ぶ）に bind し、`/callback` を待つ。
    pub async fn bind(port: u16) -> Result<Self, AuthError> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| AuthError::Transport(format!("bind loopback: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| AuthError::Transport(e.to_string()))?;
        let path = "/callback".to_string();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{}{path}", addr.port()),
            path,
        })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// callback の完全な URL を返す。`code` / `state` の検証は [`PkceFlow::parse_callback`] が行う。
    pub async fn wait(self, timeout: Duration) -> Result<String, AuthError> {
        tokio::time::timeout(timeout, self.accept_callback(None))
            .await
            .map_err(|_| AuthError::Timeout)?
    }

    /// `expected_state` と一致する callback が届くまで待機する。不一致時は `400` を返して listener を継続する。
    pub async fn wait_for_state(
        self,
        expected_state: &str,
        timeout: Duration,
    ) -> Result<String, AuthError> {
        tokio::time::timeout(timeout, self.accept_callback(Some(expected_state)))
            .await
            .map_err(|_| AuthError::Timeout)?
    }

    async fn accept_callback(&self, expected_state: Option<&str>) -> Result<String, AuthError> {
        loop {
            let (mut socket, _) = self
                .listener
                .accept()
                .await
                .map_err(|e| AuthError::Transport(e.to_string()))?;
            let Ok(Ok(target)) =
                tokio::time::timeout(PER_CONNECTION_TIMEOUT, read_request_target(&mut socket))
                    .await
            else {
                continue;
            };
            let on_path = target
                .split(['?', '#'])
                .next()
                .is_some_and(|p| p == self.path);
            let state_ok = match expected_state {
                None => true,
                Some(exp) if on_path => {
                    target_query_param(&target, "state").as_deref() == Some(exp)
                }
                Some(_) => false,
            };
            let response = if !on_path {
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
            } else if !state_ok {
                let page = CALLBACK_ERROR_HTML;
                format!(
                    "HTTP/1.1 400 Bad Request\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\nx-content-type-options: nosniff\r\ncontent-security-policy: {CALLBACK_CSP}\r\n\r\n{page}",
                    page.len()
                )
            } else {
                let page = callback_page_html(&target);
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\nx-content-type-options: nosniff\r\ncontent-security-policy: {CALLBACK_CSP}\r\n\r\n{page}",
                    page.len()
                )
            };
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
            if on_path && state_ok {
                let base = self.redirect_uri.trim_end_matches(self.path.as_str());
                return Ok(format!("{base}{target}"));
            }
        }
    }
}

fn target_query_param(request_target: &str, name: &str) -> Option<String> {
    let before_fragment = request_target.split('#').next().unwrap_or(request_target);
    let (_, query) = before_fragment.split_once('?')?;
    let url = Url::parse(&format!("http://127.0.0.1/callback?{query}")).ok()?;
    url.query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

async fn read_request_target(socket: &mut tokio::net::TcpStream) -> std::io::Result<String> {
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut buf).await?;
        if n == 0 || head.len() + n > MAX_REQUEST_HEAD {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        head.extend_from_slice(&buf[..n]);
    }
    let line = head.split(|b| *b == b'\n').next().unwrap_or_default();
    let line = std::str::from_utf8(line).map_err(|_| std::io::ErrorKind::InvalidData)?;
    let mut parts = line.trim_end().split(' ');
    match (parts.next(), parts.next()) {
        (Some("GET"), Some(target)) if target.starts_with('/') => Ok(target.to_string()),
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Result<Option<TokenSet>, StoreError>;
    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError>;
    fn clear(&self) -> Result<(), StoreError>;
}

#[derive(Default)]
pub struct MemoryTokenStore {
    tokens: Mutex<Option<TokenSet>>,
}

impl MemoryTokenStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl TokenStore for MemoryTokenStore {
    fn load(&self) -> Result<Option<TokenSet>, StoreError> {
        Ok(self
            .tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone())
    }
    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
        *self.tokens.lock().unwrap_or_else(|p| p.into_inner()) = Some(tokens.clone());
        Ok(())
    }
    fn clear(&self) -> Result<(), StoreError> {
        *self.tokens.lock().unwrap_or_else(|p| p.into_inner()) = None;
        Ok(())
    }
}

/// JSON ファイル保存。Unix では 0600 を強制し、一時ファイル + rename で原子的に置き換える。
/// Keychain / Credential Manager に置く場合は [`TokenStore`] を実装し直す。
pub struct FileTokenStore {
    path: PathBuf,
}

impl FileTokenStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl TokenStore for FileTokenStore {
    fn load(&self) -> Result<Option<TokenSet>, StoreError> {
        read_json(&self.path)
    }
    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
        write_json_atomic(&self.path, tokens, true)
    }
    fn clear(&self) -> Result<(), StoreError> {
        remove_file(&self.path)
    }
}

/// エンジン世代ごとのトークン書き込みフェンス。
///
/// ログアウト・失効で `revoke()` した後は、進行中の refresh が後から届いても
/// `tokens.json` を再生成しない。`revoked` 確認と `inner` の I/O を同一 `Mutex` で直列化する。
pub struct RevocableTokenStore<S: ?Sized = FileTokenStore> {
    inner: Arc<S>,
    revoked: Mutex<bool>,
}

impl<S: ?Sized> RevocableTokenStore<S> {
    pub fn new(inner: Arc<S>) -> Self {
        Self {
            inner,
            revoked: Mutex::new(false),
        }
    }

    pub fn revoke(&self) {
        *self.revoked.lock().unwrap_or_else(|p| p.into_inner()) = true;
    }
}

impl<S: TokenStore + ?Sized> TokenStore for RevocableTokenStore<S> {
    fn load(&self) -> Result<Option<TokenSet>, StoreError> {
        let guard = self.revoked.lock().unwrap_or_else(|p| p.into_inner());
        if *guard {
            return Ok(None);
        }
        self.inner.load()
    }

    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
        let guard = self.revoked.lock().unwrap_or_else(|p| p.into_inner());
        if *guard {
            return Ok(());
        }
        self.inner.save(tokens)
    }

    fn clear(&self) -> Result<(), StoreError> {
        let guard = self.revoked.lock().unwrap_or_else(|p| p.into_inner());
        if *guard {
            return Ok(());
        }
        self.inner.clear()
    }
}

pub type TokenFuture<'a> = Pin<Box<dyn Future<Output = Result<String, AuthError>> + Send + 'a>>;

/// 接続のたびに呼ばれ、Unison の credential になる access token を返す。
pub trait AccessTokenSource: Send + Sync {
    fn access_token(&self) -> TokenFuture<'_>;
}

/// 固定トークン（テスト・CLI 用）。
pub struct StaticToken(pub String);

impl AccessTokenSource for StaticToken {
    fn access_token(&self) -> TokenFuture<'_> {
        let token = self.0.clone();
        Box::pin(async move { Ok(token) })
    }
}

struct InFlightRefresh {
    id: u64,
    rx: tokio::sync::watch::Receiver<Option<Result<TokenSet, AuthError>>>,
}

struct RefreshState {
    generation: u64,
    next_id: u64,
    in_flight: Option<InFlightRefresh>,
}

struct ClearInFlightOnDrop {
    state: Arc<Mutex<RefreshState>>,
    id: u64,
}

impl Drop for ClearInFlightOnDrop {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.in_flight.as_ref().is_some_and(|f| f.id == self.id) {
            guard.in_flight = None;
        }
    }
}

/// 保存済みトークンを読み、期限が近ければ refresh して保存し直す。
/// refresh 本体は独立タスク（single-flight）で完走させるため、呼び出し側のタイムアウトや
/// キャンセルで新 rotating refresh token の保存が中断されない。
pub struct Authenticator {
    config: OidcConfig,
    store: Arc<dyn TokenStore>,
    http: reqwest::Client,
    margin: Duration,
    refresh_state: Arc<Mutex<RefreshState>>,
}

impl Authenticator {
    pub fn new(config: OidcConfig, store: Arc<dyn TokenStore>) -> Self {
        Self {
            config,
            store,
            http: build_http_client(DEFAULT_HTTP_TIMEOUT),
            margin: DEFAULT_REFRESH_MARGIN,
            refresh_state: Arc::new(Mutex::new(RefreshState {
                generation: 0,
                next_id: 0,
                in_flight: None,
            })),
        }
    }

    pub fn with_refresh_margin(mut self, margin: Duration) -> Self {
        self.margin = margin;
        self
    }

    pub fn with_http_timeout(mut self, timeout: Duration) -> Self {
        self.http = build_http_client(timeout);
        self
    }

    pub fn config(&self) -> &OidcConfig {
        &self.config
    }

    /// [`PkceFlow::authorize_url`] を開く前に作る。redirect_uri は `config` のものを使う。
    pub fn begin_login(&self) -> PkceFlow {
        PkceFlow::new(self.config.clone())
    }

    pub async fn complete_login(
        &self,
        flow: &PkceFlow,
        callback_url: &str,
    ) -> Result<TokenSet, AuthError> {
        let code = flow.parse_callback(callback_url)?;
        let started_gen = self
            .refresh_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .generation;
        let tokens = flow.exchange_code(&self.http, &code).await?;
        let mut guard = self.refresh_state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.generation != started_gen {
            return Err(AuthError::LoginRequired);
        }
        guard.generation = guard.generation.wrapping_add(1);
        guard.in_flight = None;
        self.store.save(&tokens)?;
        Ok(tokens)
    }

    pub async fn valid_tokens(&self) -> Result<TokenSet, AuthError> {
        let (mut rx, spawn_job) = {
            let mut guard = self.refresh_state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(existing) = guard.in_flight.as_ref() {
                (existing.rx.clone(), None)
            } else {
                let tokens = self.store.load()?.ok_or(AuthError::LoginRequired)?;
                if !tokens.expires_within(self.margin, SystemTime::now()) {
                    return Ok(tokens);
                }
                if tokens.refresh_token.is_none() {
                    self.store.clear()?;
                    return Err(AuthError::LoginRequired);
                }
                let started_gen = guard.generation;
                guard.next_id = guard.next_id.wrapping_add(1);
                let refresh_id = guard.next_id;
                let (tx, rx) = tokio::sync::watch::channel(None);
                guard.in_flight = Some(InFlightRefresh {
                    id: refresh_id,
                    rx: rx.clone(),
                });
                let http = self.http.clone();
                let config = self.config.clone();
                let store = Arc::clone(&self.store);
                // Construct before spawn so even an unpolled dropped task clears in_flight.
                let clear_guard = ClearInFlightOnDrop {
                    state: Arc::clone(&self.refresh_state),
                    id: refresh_id,
                };
                (
                    rx.clone(),
                    Some((tx, http, config, store, tokens, started_gen, clear_guard)),
                )
            }
        };

        // Release refresh_state lock BEFORE tokio::spawn so synchronous future drop on a closing
        // Tokio runtime can never re-enter refresh_state on the same thread and self-deadlock.
        if let Some((tx, http, config, store, tokens, started_gen, clear_guard)) = spawn_job {
            tokio::spawn(async move {
                let http_result = refresh_tokens(&http, &config, &tokens).await;
                let result = {
                    let state = clear_guard.state.lock().unwrap_or_else(|p| p.into_inner());
                    if state.generation != started_gen {
                        Err(AuthError::LoginRequired)
                    } else {
                        match http_result {
                            Ok(fresh) => match store.save(&fresh) {
                                Ok(()) => Ok(fresh),
                                Err(e) => Err(AuthError::Store(e)),
                            },
                            Err(AuthError::Http { status, .. })
                                if (400..500).contains(&status) && !matches!(status, 408 | 429) =>
                            {
                                match store.clear() {
                                    Ok(()) => Err(AuthError::LoginRequired),
                                    Err(e) => Err(AuthError::Store(e)),
                                }
                            }
                            Err(AuthError::LoginRequired) => match store.clear() {
                                Ok(()) => Err(AuthError::LoginRequired),
                                Err(e) => Err(AuthError::Store(e)),
                            },
                            Err(e) => Err(e),
                        }
                    }
                };
                // Single clearing point: drop clear_guard BEFORE broadcasting so a woken caller
                // never joins the already-completed entry and no double-clear can wipe a newer one.
                drop(clear_guard);
                let _ = tx.send(Some(result));
            });
        }

        match rx.wait_for(|v| v.is_some()).await {
            Ok(val) => val
                .clone()
                .unwrap_or_else(|| Err(AuthError::Transport("token refresh task aborted".into()))),
            Err(_) => Err(AuthError::Transport("token refresh task aborted".into())),
        }
    }

    /// 現世代で実行中の refresh タスクがあれば保存または削除の完了まで待つ（新規 refresh は起こさない）。
    /// `logout()` / `complete_login()` は世代を進めて旧 `in_flight` を切り離すため、後続呼び出しや
    /// この待機が旧世代の不要な refresh（世代検査で保存拒否される）へ合流することはない。
    pub async fn wait_for_in_flight_refresh(&self) {
        let mut rx = {
            let guard = self.refresh_state.lock().unwrap_or_else(|p| p.into_inner());
            match guard.in_flight.as_ref() {
                Some(existing) => existing.rx.clone(),
                None => return,
            }
        };
        let _ = rx.wait_for(|v| v.is_some()).await;
    }

    pub fn logout(&self) -> Result<(), AuthError> {
        let mut guard = self.refresh_state.lock().unwrap_or_else(|p| p.into_inner());
        guard.generation = guard.generation.wrapping_add(1);
        guard.in_flight = None;
        Ok(self.store.clear()?)
    }
}

impl AccessTokenSource for Authenticator {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async move { Ok(self.valid_tokens().await?.access_token) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::test_dir;

    fn config() -> OidcConfig {
        OidcConfig::new("lobby-app", "club.chronista.lobby:/oauth/callback")
    }

    #[test]
    fn defaults_and_endpoints_follow_the_settings_page() {
        let c = config();
        assert_eq!(c.issuer, "https://id.creo-memories.in/");
        assert_eq!(c.audience, "https://hub.chronista.club");
        assert_eq!(c.scope, "openid profile email offline_access");
        assert_eq!(
            c.authorization_endpoint().unwrap().as_str(),
            "https://id.creo-memories.in/authorize"
        );
        assert_eq!(
            c.token_endpoint().unwrap().as_str(),
            "https://id.creo-memories.in/oauth/token"
        );
        let nested = OidcConfig {
            issuer: "http://127.0.0.1:9/tenant".into(),
            ..c
        };
        assert_eq!(
            nested.token_endpoint().unwrap().as_str(),
            "http://127.0.0.1:9/tenant/oauth/token"
        );
    }

    #[test]
    fn s256_matches_rfc7636_appendix_b() {
        assert_eq!(
            code_challenge_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn flow_secrets_are_fresh_and_well_formed() {
        let a = PkceFlow::new(config());
        let b = PkceFlow::new(config());
        assert_ne!(a.code_verifier(), b.code_verifier());
        assert_ne!(a.state(), b.state());
        assert_eq!(a.code_verifier().len(), 64);
        assert!(PkceFlow::from_parts(config(), a.code_verifier(), a.state()).is_ok());
        assert!(PkceFlow::from_parts(config(), "short", "s").is_err());
        assert!(PkceFlow::from_parts(config(), "x".repeat(43) + " ", "s").is_err());
    }

    #[test]
    fn authorize_url_carries_pkce_and_audience() {
        let flow = PkceFlow::from_parts(config(), "v".repeat(43), "st4te").unwrap();
        let url = Url::parse(&flow.authorize_url().unwrap()).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/authorize");
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["client_id"], "lobby-app");
        assert_eq!(q["redirect_uri"], "club.chronista.lobby:/oauth/callback");
        assert_eq!(q["scope"], "openid profile email offline_access");
        assert_eq!(q["audience"], "https://hub.chronista.club");
        assert_eq!(q["state"], "st4te");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], code_challenge_s256(&"v".repeat(43)));
        assert!(!q.contains_key("prompt"));

        let blank_prompt_url =
            Url::parse(&flow.authorize_url_with_prompt(Some("   ")).unwrap()).unwrap();
        let blank_q: std::collections::HashMap<_, _> =
            blank_prompt_url.query_pairs().into_owned().collect();
        assert!(!blank_q.contains_key("prompt"));

        let login_prompt_url =
            Url::parse(&flow.authorize_url_with_prompt(Some("login")).unwrap()).unwrap();
        let login_q: std::collections::HashMap<_, _> =
            login_prompt_url.query_pairs().into_owned().collect();
        assert_eq!(login_q.get("prompt").map(String::as_str), Some("login"));
    }

    #[test]
    fn callback_parsing_checks_endpoint_state_and_errors() {
        let flow = PkceFlow::from_parts(config(), "v".repeat(43), "abc").unwrap();
        assert_eq!(
            flow.parse_callback("club.chronista.lobby:/oauth/callback?code=c0de&state=abc")
                .unwrap(),
            "c0de"
        );
        assert_eq!(
            flow.parse_callback("club.chronista.lobby:/oauth/callback?code=c0de&state=evil"),
            Err(AuthError::StateMismatch)
        );
        assert_eq!(
            flow.parse_callback("club.chronista.lobby:/oauth/callback?state=abc"),
            Err(AuthError::MissingCode)
        );
        assert_eq!(
            flow.parse_callback("club.chronista.lobby:/elsewhere?code=c&state=abc"),
            Err(AuthError::CallbackMismatch)
        );
        assert_eq!(
            flow.parse_callback("evil.app:/oauth/callback?code=c&state=abc"),
            Err(AuthError::CallbackMismatch)
        );
        assert_eq!(
            flow.parse_callback(
                "club.chronista.lobby:/oauth/callback?error=access_denied&error_description=no&state=abc"
            ),
            Err(AuthError::Denied {
                error: "access_denied".into(),
                description: Some("no".into())
            })
        );
        assert_eq!(
            flow.parse_callback(
                "club.chronista.lobby:/oauth/callback?error=access_denied&state=evil"
            ),
            Err(AuthError::StateMismatch),
            "state must be checked before error"
        );
        assert_eq!(
            parse_callback(
                "http://127.0.0.1:5000/callback?code=x&state=s",
                "http://127.0.0.1:5000/callback",
                "s"
            ),
            Ok("x".into())
        );
        assert_eq!(
            parse_callback(
                "http://127.0.0.1:5001/callback?code=x&state=s",
                "http://127.0.0.1:5000/callback",
                "s"
            ),
            Err(AuthError::CallbackMismatch)
        );
    }

    #[test]
    fn expiry_margin() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000);
        let mut t = TokenSet {
            access_token: "a".into(),
            refresh_token: None,
            id_token: None,
            token_type: "Bearer".into(),
            scope: None,
            expires_at: Some(1_100),
        };
        assert!(!t.expires_within(Duration::from_secs(60), now));
        assert!(t.expires_within(Duration::from_secs(100), now));
        t.expires_at = Some(900);
        assert!(t.expires_within(Duration::ZERO, now));
        t.expires_at = None;
        assert!(!t.expires_within(Duration::from_secs(10_000), now));
    }

    #[test]
    fn file_token_store_is_private_atomic_and_clearable() {
        let dir = test_dir("tokens");
        let store = FileTokenStore::new(dir.join("tokens.json"));
        assert_eq!(store.load().unwrap(), None);
        let tokens = TokenSet {
            access_token: "at".into(),
            refresh_token: Some("rt".into()),
            id_token: None,
            token_type: "Bearer".into(),
            scope: Some("openid".into()),
            expires_at: Some(42),
        };
        store.save(&tokens).unwrap();
        assert_eq!(store.load().unwrap(), Some(tokens.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store.path())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
            std::fs::set_permissions(store.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
            store.save(&tokens).unwrap();
            let mode = std::fs::metadata(store.path())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "re-save restores 0600");
        }
        store.clear().unwrap();
        store.clear().unwrap();
        assert_eq!(store.load().unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn loopback_returns_the_callback_and_ignores_other_paths() {
        let cb = LoopbackCallback::bind(0).await.unwrap();
        let redirect = cb.redirect_uri().to_string();
        assert!(redirect.starts_with("http://127.0.0.1:") && redirect.ends_with("/callback"));
        let waiter = tokio::spawn(cb.wait(Duration::from_secs(5)));
        let http = reqwest::Client::new();
        let base = redirect.trim_end_matches("/callback");
        let miss = http
            .get(format!("{base}/favicon.ico"))
            .send()
            .await
            .unwrap();
        assert_eq!(miss.status(), 404);
        let hit = http
            .get(format!("{redirect}?code=abc&state=xyz"))
            .send()
            .await
            .unwrap();
        assert_eq!(hit.status(), 200);
        let url = waiter.await.unwrap().unwrap();
        assert_eq!(url, format!("{redirect}?code=abc&state=xyz"));
        assert_eq!(parse_callback(&url, &redirect, "xyz").unwrap(), "abc");
    }

    #[tokio::test]
    async fn loopback_wait_for_state_rejects_mismatch_and_keeps_listening() {
        let cb = LoopbackCallback::bind(0).await.unwrap();
        let redirect = cb.redirect_uri().to_string();
        let waiter = tokio::spawn(cb.wait_for_state("expected", Duration::from_secs(5)));
        let http = reqwest::Client::new();

        let missing = http
            .get(format!("{redirect}?error=access_denied"))
            .send()
            .await
            .unwrap();
        assert_eq!(missing.status(), 400);

        let wrong = http
            .get(format!("{redirect}?code=bad&state=other"))
            .send()
            .await
            .unwrap();
        assert_eq!(wrong.status(), 400);

        let valid = http
            .get(format!("{redirect}?code=good&state=expected"))
            .send()
            .await
            .unwrap();
        assert_eq!(valid.status(), 200);
        let url = waiter.await.unwrap().unwrap();
        assert_eq!(url, format!("{redirect}?code=good&state=expected"));
    }

    #[tokio::test]
    async fn authenticator_complete_login_aborts_if_logout_runs_during_exchange() {
        use axum::{Json, Router, routing::post};
        use serde_json::json;

        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let entered_route = Arc::clone(&entered);
        let release_route = Arc::clone(&release);
        let app = Router::new().route(
            "/oauth/token",
            post(move || {
                let entered = Arc::clone(&entered_route);
                let release = Arc::clone(&release_route);
                async move {
                    entered.notify_waiters();
                    release.notified().await;
                    Json(json!({
                        "access_token": "at-ghost",
                        "refresh_token": "rt-ghost",
                        "token_type": "Bearer",
                        "expires_in": 3600
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let store = Arc::new(MemoryTokenStore::new());
        let mut cfg = config();
        cfg.issuer = issuer;
        let auth = Arc::new(Authenticator::new(cfg, store.clone()));
        let flow = auth.begin_login();
        let callback = format!(
            "club.chronista.lobby:/oauth/callback?code=c&state={}",
            flow.state()
        );

        let auth_task = Arc::clone(&auth);
        let entered_wait = entered.notified();
        let task = tokio::spawn(async move { auth_task.complete_login(&flow, &callback).await });
        entered_wait.await;
        auth.logout().unwrap();
        release.notify_waiters();

        assert_eq!(task.await.unwrap(), Err(AuthError::LoginRequired));
        assert_eq!(store.load().unwrap(), None);
        server.abort();
    }

    #[tokio::test]
    async fn loopback_times_out_and_releases_the_port() {
        let cb = LoopbackCallback::bind(0).await.unwrap();
        let port: u16 = cb
            .redirect_uri()
            .trim_start_matches("http://127.0.0.1:")
            .trim_end_matches("/callback")
            .parse()
            .unwrap();
        assert_eq!(
            cb.wait(Duration::from_millis(50)).await,
            Err(AuthError::Timeout)
        );
        assert!(LoopbackCallback::bind(port).await.is_ok(), "port released");
    }

    #[test]
    fn callback_page_selects_success_or_error_without_echoing_query_params() {
        let ok = callback_page_html("/callback?code=secret-code&state=s1");
        assert!(ok.contains("Chronista Hub にログインしました"));
        assert!(!ok.contains("secret-code"));
        assert!(!ok.contains("<script"));

        let empty_error = callback_page_html("/callback?code=abc&error=");
        assert!(empty_error.contains("Chronista Hub にログインしました"));

        let fragment_query = callback_page_html("/callback#frag?error=access_denied");
        assert!(fragment_query.contains("Chronista Hub にログインしました"));

        for target in [
            "/callback?error=%20",
            "/callback?error=+",
            "/callback?code=abc&error=access_denied",
            "/callback?error=access_denied&error_description=%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        ] {
            let err = callback_page_html(target);
            assert!(
                err.contains("ログインが完了しませんでした"),
                "expected error page for {target}"
            );
            assert!(!err.contains("access_denied"));
            assert!(!err.contains("alert(1)"));
            assert!(!err.contains("<script"));
        }
    }

    #[test]
    fn revocable_token_store_serializes_in_flight_save_against_revoke_and_clear() {
        #[derive(Clone, Copy)]
        enum Op {
            Save,
            Load,
            Clear,
        }

        struct BlockingTokenStore {
            inner: FileTokenStore,
            block_op: Mutex<Option<Op>>,
            entered: std::sync::mpsc::Sender<()>,
            release: Mutex<std::sync::mpsc::Receiver<()>>,
        }

        impl BlockingTokenStore {
            fn maybe_block(&self, op: Op) {
                let should_block = {
                    let mut guard = self.block_op.lock().unwrap_or_else(|p| p.into_inner());
                    if matches!(*guard, Some(target) if std::mem::discriminant(&target) == std::mem::discriminant(&op))
                    {
                        *guard = None;
                        true
                    } else {
                        false
                    }
                };
                if should_block {
                    let _ = self.entered.send(());
                    let _ = self
                        .release
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .recv();
                }
            }
        }

        impl TokenStore for BlockingTokenStore {
            fn load(&self) -> Result<Option<TokenSet>, StoreError> {
                self.maybe_block(Op::Load);
                self.inner.load()
            }
            fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
                self.maybe_block(Op::Save);
                self.inner.save(tokens)
            }
            fn clear(&self) -> Result<(), StoreError> {
                self.maybe_block(Op::Clear);
                self.inner.clear()
            }
        }

        let tokens = TokenSet {
            access_token: "at-race".into(),
            refresh_token: Some("rt-race".into()),
            id_token: None,
            token_type: "Bearer".into(),
            scope: None,
            expires_at: Some(9_999_999_999),
        };

        for op in [Op::Save, Op::Load, Op::Clear] {
            let dir = test_dir("revocable-serialize");
            let path = dir.join("tokens.json");
            let file_store = FileTokenStore::new(&path);
            if matches!(op, Op::Load | Op::Clear) {
                file_store.save(&tokens).unwrap();
            }
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let blocking = Arc::new(BlockingTokenStore {
                inner: FileTokenStore::new(&path),
                block_op: Mutex::new(Some(op)),
                entered: entered_tx,
                release: Mutex::new(release_rx),
            });
            let gate = Arc::new(RevocableTokenStore::new(Arc::clone(&blocking)));

            let gate_op = Arc::clone(&gate);
            let tokens_op = tokens.clone();
            let op_thread = std::thread::spawn(move || match op {
                Op::Save => gate_op.save(&tokens_op).map(|_| None),
                Op::Load => gate_op.load(),
                Op::Clear => gate_op.clear().map(|_| None),
            });
            entered_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("op entered");
            assert!(
                gate.revoked.try_lock().is_err(),
                "revoked mutex must stay locked while inner op is in-flight"
            );

            let (revoked_tx, revoked_rx) = std::sync::mpsc::channel();
            let gate_revoke = Arc::clone(&gate);
            let revoke_thread = std::thread::spawn(move || {
                gate_revoke.revoke();
                let _ = revoked_tx.send(());
            });

            assert!(
                revoked_rx.recv_timeout(Duration::from_millis(50)).is_err(),
                "revoke() must wait until in-flight op releases the mutex"
            );

            let _ = release_tx.send(());
            let op_res = op_thread.join().unwrap().unwrap();
            revoke_thread.join().unwrap();
            revoked_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("revoke completed");

            match op {
                Op::Save => {
                    assert_eq!(file_store.load().unwrap(), Some(tokens.clone()));
                    file_store.clear().unwrap();
                    gate.save(&tokens).unwrap();
                    assert!(!path.exists());
                    assert_eq!(file_store.load().unwrap(), None);
                }
                Op::Load => {
                    assert_eq!(op_res, Some(tokens.clone()));
                    assert_eq!(gate.load().unwrap(), None);
                }
                Op::Clear => {
                    assert!(!path.exists());
                    file_store.save(&tokens).unwrap();
                    gate.clear().unwrap();
                    assert_eq!(file_store.load().unwrap(), Some(tokens.clone()));
                }
            }

            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn clear_in_flight_drop_guard_never_clears_a_newer_refresh() {
        let (_tx2, rx2) = tokio::sync::watch::channel(None);
        let state = Arc::new(Mutex::new(RefreshState {
            generation: 0,
            next_id: 2,
            in_flight: Some(InFlightRefresh { id: 2, rx: rx2 }),
        }));
        drop(ClearInFlightOnDrop {
            state: Arc::clone(&state),
            id: 1,
        });
        assert_eq!(
            state.lock().unwrap().in_flight.as_ref().map(|f| f.id),
            Some(2)
        );
        drop(ClearInFlightOnDrop {
            state: Arc::clone(&state),
            id: 2,
        });
        assert!(state.lock().unwrap().in_flight.is_none());
    }

    #[tokio::test]
    async fn authenticator_complete_login_blocks_stale_detached_refresh() {
        use axum::{Form, Json, Router, routing::post};
        use serde_json::json;

        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let entered_route = Arc::clone(&entered);
        let release_route = Arc::clone(&release);
        let app = Router::new().route(
            "/oauth/token",
            post(
                move |Form(form): Form<std::collections::HashMap<String, String>>| {
                    let entered = Arc::clone(&entered_route);
                    let release = Arc::clone(&release_route);
                    async move {
                        if form.get("grant_type").map(String::as_str) == Some("refresh_token") {
                            entered.notify_waiters();
                            release.notified().await;
                            Json(json!({
                                "access_token": "at-stale-refresh",
                                "refresh_token": "rt-stale-refresh",
                                "token_type": "Bearer",
                                "expires_in": 3600
                            }))
                        } else {
                            Json(json!({
                                "access_token": "at-new-login",
                                "refresh_token": "rt-new-login",
                                "token_type": "Bearer",
                                "expires_in": 3600
                            }))
                        }
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = test_dir("auth-complete-login-gen");
        let path = dir.join("tokens.json");
        let store = Arc::new(FileTokenStore::new(&path));
        store
            .save(&TokenSet {
                access_token: "stale".into(),
                refresh_token: Some("rt-old".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let mut cfg = config();
        cfg.issuer = issuer;
        let auth = Arc::new(Authenticator::new(cfg, store.clone()));

        let entered_wait = entered.notified();
        assert!(
            tokio::time::timeout(Duration::from_millis(40), auth.valid_tokens())
                .await
                .is_err()
        );
        entered_wait.await;

        let mut stale_rx = auth
            .refresh_state
            .lock()
            .unwrap()
            .in_flight
            .as_ref()
            .expect("in-flight refresh registered")
            .rx
            .clone();

        let flow = auth.begin_login();
        let callback = format!(
            "club.chronista.lobby:/oauth/callback?code=new-code&state={}",
            flow.state()
        );
        let logged_in = auth.complete_login(&flow, &callback).await.unwrap();
        assert_eq!(logged_in.access_token, "at-new-login");

        tokio::time::timeout(
            Duration::from_millis(500),
            auth.wait_for_in_flight_refresh(),
        )
        .await
        .expect("wait_for_in_flight_refresh must not wait on superseded refresh");
        let immediate = tokio::time::timeout(Duration::from_millis(500), auth.valid_tokens())
            .await
            .expect("valid_tokens must not join superseded refresh")
            .unwrap();
        assert_eq!(immediate.access_token, "at-new-login");

        release.notify_waiters();
        let stale_res = stale_rx
            .wait_for(|v| v.is_some())
            .await
            .unwrap()
            .clone()
            .unwrap();
        assert_eq!(stale_res, Err(AuthError::LoginRequired));
        let saved = store.load().unwrap().expect("new login tokens preserved");
        assert_eq!(saved.access_token, "at-new-login");
        assert_eq!(saved.refresh_token.as_deref(), Some("rt-new-login"));

        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn authenticator_logout_blocks_detached_refresh_from_recreating_plain_file_store() {
        use axum::{Json, Router, routing::post};
        use serde_json::json;

        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let entered_route = Arc::clone(&entered);
        let release_route = Arc::clone(&release);
        let app = Router::new().route(
            "/oauth/token",
            post(move || {
                let entered = Arc::clone(&entered_route);
                let release = Arc::clone(&release_route);
                async move {
                    entered.notify_waiters();
                    release.notified().await;
                    Json(json!({
                        "access_token": "at-after-logout",
                        "refresh_token": "rt-after-logout",
                        "token_type": "Bearer",
                        "expires_in": 3600
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = test_dir("auth-logout-gen");
        let path = dir.join("tokens.json");
        let store = Arc::new(FileTokenStore::new(&path));
        store
            .save(&TokenSet {
                access_token: "stale".into(),
                refresh_token: Some("rt-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let mut cfg = config();
        cfg.issuer = issuer;
        let auth = Arc::new(Authenticator::new(cfg, store.clone()));

        let entered_wait = entered.notified();
        assert!(
            tokio::time::timeout(Duration::from_millis(40), auth.valid_tokens())
                .await
                .is_err()
        );
        entered_wait.await;

        let mut stale_rx = auth
            .refresh_state
            .lock()
            .unwrap()
            .in_flight
            .as_ref()
            .expect("in-flight refresh registered")
            .rx
            .clone();

        auth.logout().unwrap();
        assert!(!path.exists());

        tokio::time::timeout(
            Duration::from_millis(500),
            auth.wait_for_in_flight_refresh(),
        )
        .await
        .expect("wait_for_in_flight_refresh must not wait on superseded refresh after logout");
        let immediate = tokio::time::timeout(Duration::from_millis(500), auth.valid_tokens())
            .await
            .expect("valid_tokens must not join superseded refresh after logout");
        assert_eq!(immediate, Err(AuthError::LoginRequired));

        release.notify_waiters();
        let stale_res = stale_rx
            .wait_for(|v| v.is_some())
            .await
            .unwrap()
            .clone()
            .unwrap();
        assert_eq!(stale_res, Err(AuthError::LoginRequired));
        assert!(!path.exists());
        assert_eq!(store.load().unwrap(), None);

        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
