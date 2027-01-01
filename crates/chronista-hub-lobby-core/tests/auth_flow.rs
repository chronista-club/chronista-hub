// mem_1ChrGL9eBVKgCicPsq64Lx — PKCE の loopback callback → code 交換 → 期限前 refresh → 失効時の LoginRequired を、
// 実 HTTP のモック token endpoint（Creo ID と同じ `oauth/token` 形）で通す。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use chronista_hub_lobby_core::auth::{
    AccessTokenSource, AuthError, Authenticator, FileTokenStore, LoopbackCallback, OidcConfig,
    TokenSet, TokenStore, code_challenge_s256,
};
use reqwest::Url;
use serde_json::{Value, json};

#[derive(Default)]
struct Mock {
    challenge: Mutex<Option<String>>,
    redirect: Mutex<Option<String>>,
    calls: Mutex<Vec<HashMap<String, String>>>,
}

async fn token(
    State(mock): State<Arc<Mock>>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    mock.calls.lock().unwrap().push(form.clone());
    let bad = |e: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": e })));
    if form.get("client_id").map(String::as_str) != Some("lobby-desktop") {
        return bad("invalid_client");
    }
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let challenge = mock.challenge.lock().unwrap().clone();
            if challenge != Some(code_challenge_s256(&verifier)) {
                return bad("invalid_grant");
            }
            if form.get("code").map(String::as_str) != Some("c0de")
                || form.get("redirect_uri") != mock.redirect.lock().unwrap().as_ref()
            {
                return bad("invalid_grant");
            }
            (
                StatusCode::OK,
                Json(json!({
                    "access_token": "at-1", "refresh_token": "rt-1", "id_token": "idt",
                    "token_type": "Bearer", "expires_in": 5, "scope": "openid offline_access"
                })),
            )
        }
        Some("refresh_token") => match form.get("refresh_token").map(String::as_str) {
            Some("rt-1") => (
                StatusCode::OK,
                Json(json!({ "access_token": "at-2", "token_type": "Bearer", "expires_in": 3600 })),
            ),
            _ => bad("invalid_grant"),
        },
        _ => bad("unsupported_grant_type"),
    }
}

#[tokio::test]
async fn loopback_login_exchanges_refreshes_and_requires_login_after_revocation() -> Result<()> {
    let mock = Arc::new(Mock::default());
    let app = Router::new()
        .route("/tenant/oauth/token", post(token))
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let loopback = LoopbackCallback::bind(0).await?;
    let config = OidcConfig {
        issuer,
        ..OidcConfig::new("lobby-desktop", loopback.redirect_uri())
    };
    let dir = std::env::temp_dir().join(format!(
        "chronista-lobby-auth-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    let store = Arc::new(FileTokenStore::new(dir.join("tokens.json")));
    let auth = Authenticator::new(config.clone(), store.clone());
    assert_eq!(auth.valid_tokens().await, Err(AuthError::LoginRequired));

    // The "browser": open the authorize URL, then hit the loopback with code + state.
    let flow = auth.begin_login();
    let authorize = Url::parse(&flow.authorize_url()?)?;
    let q: HashMap<_, _> = authorize.query_pairs().into_owned().collect();
    *mock.challenge.lock().unwrap() = Some(q["code_challenge"].clone());
    *mock.redirect.lock().unwrap() = Some(q["redirect_uri"].clone());
    assert_eq!(q["redirect_uri"], loopback.redirect_uri());
    let waiting = tokio::spawn(loopback.wait(Duration::from_secs(5)));
    let page = reqwest::get(format!(
        "{}?code=c0de&state={}",
        q["redirect_uri"], q["state"]
    ))
    .await?;
    assert_eq!(page.status(), 200);
    assert_eq!(
        page.headers()
            .get("referrer-policy")
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );
    assert_eq!(
        page.headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        page.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        page.headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok()),
        Some(
            "default-src 'none'; style-src 'unsafe-inline'; img-src data:; frame-ancestors 'none'"
        )
    );
    let page_len: usize = page
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .parse()
        .unwrap();
    let page_body = page.text().await?;
    assert_eq!(page_len, page_body.len());
    assert!(page_body.contains("Chronista Hub にログインしました"));
    assert!(!page_body.contains("c0de"));
    let callback = waiting.await??;

    // An error callback renders the error page without echoing query parameters.
    let err_cb = LoopbackCallback::bind(0).await?;
    let err_redirect = err_cb.redirect_uri().to_string();
    let err_waiter = tokio::spawn(err_cb.wait(Duration::from_secs(5)));
    let err_page = reqwest::get(format!("{err_redirect}?error=access_denied")).await?;
    assert_eq!(err_page.status(), 200);
    assert_eq!(
        err_page
            .headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let err_len: usize = err_page
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .parse()
        .unwrap();
    let err_body = err_page.text().await?;
    assert_eq!(err_len, err_body.len());
    assert!(err_body.contains("ログインが完了しませんでした"));
    assert!(!err_body.contains("access_denied"));
    let _ = err_waiter.await??;

    let tokens = auth.complete_login(&flow, &callback).await?;
    assert_eq!(tokens.access_token, "at-1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("rt-1"));
    assert_eq!(store.load()?, Some(tokens.clone()));

    // expires_in=5 is inside the 60 s margin: the next read refreshes and keeps the old refresh token.
    let fresh = auth.valid_tokens().await?;
    assert_eq!(fresh.access_token, "at-2");
    assert_eq!(fresh.refresh_token.as_deref(), Some("rt-1"));
    assert_eq!(store.load()?, Some(fresh.clone()));
    assert_eq!(auth.access_token().await?, "at-2", "no refresh while valid");
    assert_eq!(
        mock.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c["grant_type"] == "refresh_token")
            .count(),
        1
    );

    // A forged callback never reaches the token endpoint.
    assert_eq!(
        auth.complete_login(
            &flow,
            &format!("{}?code=c0de&state=forged", q["redirect_uri"])
        )
        .await,
        Err(AuthError::StateMismatch)
    );

    // A refresh token the IdP no longer accepts wipes the store and asks for a new login.
    store.save(&TokenSet {
        refresh_token: Some("revoked".into()),
        expires_at: Some(1),
        ..fresh
    })?;
    assert_eq!(auth.valid_tokens().await, Err(AuthError::LoginRequired));
    assert_eq!(store.load()?, None);

    server.abort();
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[tokio::test]
async fn rotating_refresh_persists_new_token_and_transient_429_preserves_store() -> Result<()> {
    #[derive(Default)]
    struct RotatingMock {
        rt1_attempts: Mutex<u32>,
        refresh_tokens_seen: Mutex<Vec<String>>,
    }

    async fn rotating_token(
        State(mock): State<Arc<RotatingMock>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        let rt = form.get("refresh_token").cloned().unwrap_or_default();
        mock.refresh_tokens_seen.lock().unwrap().push(rt.clone());
        match rt.as_str() {
            "rt-1" => {
                let mut attempts = mock.rt1_attempts.lock().unwrap();
                *attempts += 1;
                match *attempts {
                    1 => (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({ "error": "rate_limited" })),
                    ),
                    2 => (
                        StatusCode::REQUEST_TIMEOUT,
                        Json(json!({ "error": "request_timeout" })),
                    ),
                    _ => (
                        StatusCode::OK,
                        Json(json!({
                            "access_token": "at-rot-2",
                            "refresh_token": "rt-2",
                            "token_type": "Bearer",
                            "expires_in": 5
                        })),
                    ),
                }
            }
            "rt-2" => (
                StatusCode::OK,
                Json(json!({
                    "access_token": "at-rot-3",
                    "refresh_token": "rt-3",
                    "token_type": "Bearer",
                    "expires_in": 3600
                })),
            ),
            _ => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_grant" })),
            ),
        }
    }

    let mock = Arc::new(RotatingMock::default());
    let app = Router::new()
        .route("/tenant/oauth/token", post(rotating_token))
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = OidcConfig {
        issuer,
        ..OidcConfig::new("hub-native", "tech.anycreative.hub://callback")
    };
    let dir = std::env::temp_dir().join(format!(
        "chronista-lobby-auth-rot-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    let store = Arc::new(FileTokenStore::new(dir.join("tokens.json")));
    let initial = TokenSet {
        access_token: "at-rot-1".into(),
        refresh_token: Some("rt-1".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: Some("openid offline_access".into()),
        expires_at: Some(1),
    };
    store.save(&initial)?;
    let auth = Authenticator::new(config, store.clone());

    // Transient 429 and 408 must preserve tokens.json instead of forcing logout.
    assert!(matches!(
        auth.valid_tokens().await,
        Err(AuthError::Http { status: 429, .. })
    ));
    assert_eq!(store.load()?, Some(initial.clone()));

    assert!(matches!(
        auth.valid_tokens().await,
        Err(AuthError::Http { status: 408, .. })
    ));
    assert_eq!(store.load()?, Some(initial));

    // Rotating refresh replaces rt-1 with rt-2, and the next refresh sends rt-2 and saves rt-3.
    let rot2 = auth.valid_tokens().await?;
    assert_eq!(rot2.access_token, "at-rot-2");
    assert_eq!(rot2.refresh_token.as_deref(), Some("rt-2"));
    assert_eq!(store.load()?, Some(rot2));

    let rot3 = auth.valid_tokens().await?;
    assert_eq!(rot3.access_token, "at-rot-3");
    assert_eq!(rot3.refresh_token.as_deref(), Some("rt-3"));
    assert_eq!(store.load()?, Some(rot3.clone()));

    // Permanent 4xx (e.g., old client_id refresh token rejected with invalid_grant) still clears store.
    store.save(&TokenSet {
        refresh_token: Some("rt-old-client".into()),
        expires_at: Some(1),
        ..rot3
    })?;
    assert_eq!(auth.valid_tokens().await, Err(AuthError::LoginRequired));
    assert_eq!(store.load()?, None);

    assert_eq!(
        *mock.refresh_tokens_seen.lock().unwrap(),
        vec!["rt-1", "rt-1", "rt-1", "rt-2", "rt-old-client"]
    );

    server.abort();
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[tokio::test]
async fn detached_refresh_persists_rotated_token_after_caller_timeout_and_deduplicates_waiters()
-> Result<()> {
    struct DetachedMock {
        calls: Mutex<Vec<String>>,
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }

    async fn detached_token(
        State(mock): State<Arc<DetachedMock>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        let rt = form.get("refresh_token").cloned().unwrap_or_default();
        mock.calls.lock().unwrap().push(rt.clone());
        match rt.as_str() {
            "rt-1" => {
                mock.entered.notify_waiters();
                mock.release.notified().await;
                (
                    StatusCode::OK,
                    Json(json!({
                        "access_token": "at-rot-2",
                        "refresh_token": "rt-2",
                        "token_type": "Bearer",
                        "expires_in": 5
                    })),
                )
            }
            "rt-2" => {
                mock.entered.notify_waiters();
                mock.release.notified().await;
                (
                    StatusCode::OK,
                    Json(json!({
                        "access_token": "at-rot-3",
                        "refresh_token": "rt-3",
                        "token_type": "Bearer",
                        "expires_in": 3600
                    })),
                )
            }
            "rt-hang" => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                (
                    StatusCode::OK,
                    Json(json!({
                        "access_token": "at-never",
                        "refresh_token": "rt-never",
                        "token_type": "Bearer",
                        "expires_in": 3600
                    })),
                )
            }
            "rt-ok" => (
                StatusCode::OK,
                Json(json!({
                    "access_token": "at-ok",
                    "refresh_token": "rt-ok-2",
                    "token_type": "Bearer",
                    "expires_in": 3600
                })),
            ),
            _ => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_grant" })),
            ),
        }
    }

    let mock = Arc::new(DetachedMock {
        calls: Mutex::new(Vec::new()),
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    let app = Router::new()
        .route("/tenant/oauth/token", post(detached_token))
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = OidcConfig {
        issuer,
        ..OidcConfig::new("hub-native", "tech.anycreative.hub://callback")
    };
    let dir = std::env::temp_dir().join(format!(
        "chronista-lobby-auth-detached-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    let store = Arc::new(FileTokenStore::new(dir.join("tokens.json")));
    store.save(&TokenSet {
        access_token: "at-rot-1".into(),
        refresh_token: Some("rt-1".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: Some("openid offline_access".into()),
        expires_at: Some(1),
    })?;
    let auth = Arc::new(Authenticator::new(config.clone(), store.clone()));

    // Case 1: Caller 1 times out mid-refresh; Caller 2 joins the same in-flight task (1 HTTP call).
    let entered_wait = mock.entered.notified();
    let timeout_res = tokio::time::timeout(Duration::from_millis(40), auth.valid_tokens()).await;
    assert!(timeout_res.is_err(), "caller 1 must time out");
    entered_wait.await;

    let mut waiter = std::pin::pin!(auth.valid_tokens());
    tokio::select! {
        biased;
        res = &mut waiter => panic!("waiter finished before mock released: {res:?}"),
        _ = std::future::ready(()) => {}
    }
    mock.release.notify_waiters();

    let rot2 = tokio::time::timeout(Duration::from_secs(5), waiter)
        .await
        .expect("waiter completed within 5s")?;
    assert_eq!(rot2.access_token, "at-rot-2");
    assert_eq!(rot2.refresh_token.as_deref(), Some("rt-2"));
    assert_eq!(store.load()?, Some(rot2));
    assert_eq!(*mock.calls.lock().unwrap(), vec!["rt-1"]);

    // Case 2: Caller 1 times out with no concurrent waiter; detached task still saves rt-3.
    let entered_wait = mock.entered.notified();
    let timeout_res = tokio::time::timeout(Duration::from_millis(40), auth.valid_tokens()).await;
    assert!(timeout_res.is_err(), "caller 1 must time out on rt-2");
    entered_wait.await;
    mock.release.notify_waiters();
    auth.wait_for_in_flight_refresh().await;

    let saved = store.load()?.expect("rt-3 persisted");
    assert_eq!(saved.access_token, "at-rot-3");
    assert_eq!(saved.refresh_token.as_deref(), Some("rt-3"));
    let cached = auth.valid_tokens().await?;
    assert_eq!(cached.access_token, "at-rot-3");
    assert_eq!(*mock.calls.lock().unwrap(), vec!["rt-1", "rt-2"]);

    // Case 3: Bounded HTTP timeout turns a hung endpoint into Transport error, preserves store,
    // clears in_flight, and lets a subsequent healthy refresh succeed.
    let timed_auth = Authenticator::new(config.clone(), store.clone())
        .with_http_timeout(Duration::from_millis(500));
    let hung = TokenSet {
        access_token: "at-hung".into(),
        refresh_token: Some("rt-hang".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: None,
        expires_at: Some(1),
    };
    store.save(&hung)?;
    assert!(matches!(
        timed_auth.valid_tokens().await,
        Err(AuthError::Transport(_))
    ));
    assert_eq!(store.load()?, Some(hung));

    // Confirm `timed_auth` itself cleared `in_flight` without risking a tight HTTP timeout.
    let fresh_local = TokenSet {
        access_token: "at-cleared".into(),
        refresh_token: Some("rt-cleared".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: None,
        expires_at: Some(9_999_999_999),
    };
    store.save(&fresh_local)?;
    assert_eq!(timed_auth.valid_tokens().await?, fresh_local);

    // Use default generous HTTP timeout for the healthy request so slow CI never flakes.
    let healthy_auth = Authenticator::new(config, store.clone());
    store.save(&TokenSet {
        access_token: "at-before-ok".into(),
        refresh_token: Some("rt-ok".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: None,
        expires_at: Some(1),
    })?;
    let ok = healthy_auth.valid_tokens().await?;
    assert_eq!(ok.access_token, "at-ok");
    assert_eq!(ok.refresh_token.as_deref(), Some("rt-ok-2"));

    server.abort();
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

fn rand_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}
