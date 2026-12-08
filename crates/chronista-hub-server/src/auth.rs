use base64::Engine;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    User { user_id: String },
    App { app_id: String, scopes: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalKind {
    User,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    Unauthorized,
    InsufficientScope {
        // user JWT は scope を評価しないため、app token の不足だけを返す。
        missing: Vec<String>,
    },
    // DB 障害を token 失効と誤認させないよう、Unavailable は 401 でなく 503 にする。
    Unavailable,
}

pub trait Verifier: Send + Sync {
    fn verify_user_token(&self, token: &str) -> Option<Principal>;
    fn verify_app_token(&self, token: &str) -> Option<Principal>;
}

// 署名を検証しない StubVerifier は dev/test 専用で、本番では使わない。
pub struct StubVerifier;

impl Verifier for StubVerifier {
    fn verify_user_token(&self, token: &str) -> Option<Principal> {
        let payload = decode_jwt_payload(token)?;
        let user_id = payload.get("sub").and_then(|v| v.as_str())?.to_string();
        Some(Principal::User { user_id })
    }

    fn verify_app_token(&self, token: &str) -> Option<Principal> {
        parse_stub_app_token(token)
    }
}

fn parse_stub_app_token(token: &str) -> Option<Principal> {
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 || parts[0] != "app" {
        return None;
    }
    let app_id = parts[1];
    if app_id.is_empty() {
        return None;
    }
    let scopes = parts[2]
        .split(',')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    Some(Principal::App {
        app_id: app_id.to_string(),
        scopes,
    })
}

fn decode_jwt_payload(token: &str) -> Option<serde_json::Value> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(parts[1])
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
}

pub struct JwksVerifier {
    jwks: std::sync::RwLock<JwkSet>,
    issuer: String,
    audiences: Vec<String>,
    allow_stub_app_token: bool,
}

impl JwksVerifier {
    pub fn from_jwks_json(
        jwks_json: &str,
        issuer: impl Into<String>,
        audiences: Vec<String>,
        allow_stub_app_token: bool,
    ) -> anyhow::Result<Self> {
        let jwks: JwkSet = serde_json::from_str(jwks_json)?;
        Ok(Self {
            jwks: std::sync::RwLock::new(jwks),
            issuer: issuer.into(),
            audiences,
            allow_stub_app_token,
        })
    }

    pub fn refresh_from_json(&self, jwks_json: &str) -> anyhow::Result<()> {
        let new_jwks: JwkSet = serde_json::from_str(jwks_json)?;
        *self.jwks.write().expect("jwks lock poisoned") = new_jwks;
        Ok(())
    }

    fn verify(&self, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        let header = decode_header(token)?;
        let kid = header
            .kid
            .ok_or(jsonwebtoken::errors::ErrorKind::InvalidToken)?;
        let key = {
            let jwks = self.jwks.read().expect("jwks lock poisoned");
            let jwk = jwks
                .find(&kid)
                .ok_or(jsonwebtoken::errors::ErrorKind::InvalidToken)?;
            DecodingKey::from_jwk(jwk)?
        };
        let mut validation = Validation::new(Algorithm::RS256);
        // jsonwebtoken は欠落 claim を既定で検証しないため、exp/iss/aud を明示必須にする。
        validation.set_required_spec_claims(&["exp", "iss", "aud"]);
        validation.set_audience(&self.audiences);
        validation.set_issuer(&[&self.issuer]);
        Ok(decode::<Claims>(token, &key, &validation)?.claims)
    }
}

impl Verifier for JwksVerifier {
    fn verify_user_token(&self, token: &str) -> Option<Principal> {
        match self.verify(token) {
            Ok(claims) => Some(Principal::User {
                user_id: claims.sub,
            }),
            Err(err) => {
                tracing::debug!(error = %err, "JwksVerifier: user token rejected");
                None
            }
        }
    }

    fn verify_app_token(&self, token: &str) -> Option<Principal> {
        // Hub 発行 opaque token は先に検証済みで、この経路は opt-in の無署名 stub だけを扱う。
        if self.allow_stub_app_token {
            parse_stub_app_token(token)
        } else {
            None
        }
    }
}

// IdP 無応答で起動を無限に待たないよう、JWKS fetch に timeout を付ける。
pub async fn fetch_jwks(url: &str) -> anyhow::Result<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let body = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(body)
}

// required_scopes は app token にのみ適用し、user token の scope は評価しない。
pub async fn authenticate(
    verifier: &dyn Verifier,
    product_tokens: Option<&crate::product_token::ProductTokenStore>,
    bearer: Option<&str>,
    app_token: Option<&str>,
    accept: &[PrincipalKind],
    required_scopes: &[String],
) -> Result<Principal, AuthError> {
    let mut principal: Option<Principal> = None;

    if accept.contains(&PrincipalKind::App)
        && let Some(tok) = app_token
    {
        let mut p = match product_tokens {
            Some(store) => match store.verify(tok).await {
                Ok(p) => p,
                Err(err) if crate::db::is_unavailable(&err) => {
                    tracing::error!(error = %err, "product-token verify: database unavailable");
                    return Err(AuthError::Unavailable);
                }
                Err(err) => {
                    tracing::error!(error = %err, "product-token verify failed (treating as no-match)");
                    None
                }
            },
            None => None,
        };
        if p.is_none() {
            p = verifier.verify_app_token(tok);
        }
        if let Some(Principal::App { scopes, .. }) = &p {
            let missing: Vec<String> = required_scopes
                .iter()
                .filter(|s| !scopes.contains(s))
                .cloned()
                .collect();
            if !missing.is_empty() {
                return Err(AuthError::InsufficientScope { missing });
            }
            principal = p;
        }
    }

    if principal.is_none()
        && accept.contains(&PrincipalKind::User)
        && let Some(b) = bearer
        && let Some(tok) = b.strip_prefix("Bearer ")
    {
        principal = verifier.verify_user_token(tok);
    }

    principal.ok_or(AuthError::Unauthorized)
}
