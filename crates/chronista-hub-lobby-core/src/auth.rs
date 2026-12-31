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
    if let Some(error) = param("error") {
        return Err(AuthError::Denied {
            error,
            description: param("error_description"),
        });
    }
    if param("state").as_deref() != Some(expected_state) {
        return Err(AuthError::StateMismatch);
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
const DONE_PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>Chronista</title><p>ログインが完了しました。このウィンドウを閉じてアプリに戻ってください。</p>";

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
        tokio::time::timeout(timeout, self.accept_callback())
            .await
            .map_err(|_| AuthError::Timeout)?
    }

    async fn accept_callback(&self) -> Result<String, AuthError> {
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
            let response = if on_path {
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\ncache-control: no-store\r\n\r\n{DONE_PAGE}",
                    DONE_PAGE.len()
                )
            } else {
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
            };
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
            if on_path {
                let base = self.redirect_uri.trim_end_matches(self.path.as_str());
                return Ok(format!("{base}{target}"));
            }
        }
    }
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

/// 保存済みトークンを読み、期限が近ければ refresh して保存し直す。
pub struct Authenticator {
    config: OidcConfig,
    store: Arc<dyn TokenStore>,
    http: reqwest::Client,
    margin: Duration,
    refresh_gate: tokio::sync::Mutex<()>,
}

impl Authenticator {
    pub fn new(config: OidcConfig, store: Arc<dyn TokenStore>) -> Self {
        Self {
            config,
            store,
            http: reqwest::Client::new(),
            margin: DEFAULT_REFRESH_MARGIN,
            refresh_gate: tokio::sync::Mutex::new(()),
        }
    }

    pub fn with_refresh_margin(mut self, margin: Duration) -> Self {
        self.margin = margin;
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
        let tokens = flow.exchange_code(&self.http, &code).await?;
        self.store.save(&tokens)?;
        Ok(tokens)
    }

    pub async fn valid_tokens(&self) -> Result<TokenSet, AuthError> {
        let _gate = self.refresh_gate.lock().await;
        let tokens = self.store.load()?.ok_or(AuthError::LoginRequired)?;
        if !tokens.expires_within(self.margin, SystemTime::now()) {
            return Ok(tokens);
        }
        match refresh_tokens(&self.http, &self.config, &tokens).await {
            Ok(fresh) => {
                self.store.save(&fresh)?;
                Ok(fresh)
            }
            Err(AuthError::Http { status, .. })
                if (400..500).contains(&status) && !matches!(status, 408 | 429) =>
            {
                self.store.clear()?;
                Err(AuthError::LoginRequired)
            }
            Err(AuthError::LoginRequired) => {
                self.store.clear()?;
                Err(AuthError::LoginRequired)
            }
            Err(e) => Err(e),
        }
    }

    pub fn logout(&self) -> Result<(), AuthError> {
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
}
