//! End-to-end integration test for `chronista-hub-lobby-ffi`:
//! real in-process Unison `chronista-hub-server` + mock OIDC PKCE server exercising both
//! loopback PKCE login (`127.0.0.1:<port>/callback`) and custom-scheme PKCE login
//! (`tech.anycreative.hub://callback`), mid-exchange cancel race safety, FIFO RPC ordering,
//! `on_foreground()`, saved-token restoration, and revoked-token demotion.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use base64::Engine;
use chronista_hub_lobby_core::ReconnectPolicy;
use chronista_hub_lobby_core::auth::{FileTokenStore, TokenSet, TokenStore, code_challenge_s256};
use chronista_hub_lobby_core::cursor::{CursorStore, FileCursorStore};
use chronista_hub_lobby_ffi::{
    AppleAuthStatus, AppleConnectionState, AppleFieldLiveness, AppleHostEvent, AppleHostState,
    AppleHubConfig, AppleHubController, AppleHubListener, AppleVisibility, UiPrefs,
};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::presence::{PresenceConfig, PresenceHub};
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use reqwest::Url;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(10);

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

#[derive(Default)]
struct MockIdp {
    expected_challenge: Mutex<Option<String>>,
    expected_redirect: Mutex<Option<String>>,
    subject: Mutex<String>,
    hold_token_exchange: AtomicBool,
    token_entered: tokio::sync::Notify,
    release_token: tokio::sync::Notify,
}

async fn mock_token_endpoint(
    State(idp): State<Arc<MockIdp>>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let bad = |e: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": e })));
    if form.get("client_id").map(String::as_str) != Some("test-lobby-apple") {
        return bad("invalid_client");
    }
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            if idp.hold_token_exchange.load(Ordering::SeqCst) {
                idp.token_entered.notify_waiters();
                idp.release_token.notified().await;
            }
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            if idp.expected_challenge.lock().unwrap().as_deref()
                != Some(&code_challenge_s256(&verifier))
            {
                return bad("invalid_grant");
            }
            if form.get("code").map(String::as_str) != Some("pkce_apple_code")
                || form.get("redirect_uri") != idp.expected_redirect.lock().unwrap().as_ref()
            {
                return bad("invalid_grant");
            }
            let sub = idp.subject.lock().unwrap().clone();
            (
                StatusCode::OK,
                Json(json!({
                    "access_token": user_jwt(&sub),
                    "refresh_token": "rt-apple-1",
                    "token_type": "Bearer",
                    "expires_in": 3600,
                    "scope": "openid profile email offline_access"
                })),
            )
        }
        Some("refresh_token") => bad("invalid_grant"),
        _ => bad("unsupported_grant_type"),
    }
}

struct TestListener {
    state_tx: mpsc::UnboundedSender<AppleHostState>,
    event_tx: mpsc::UnboundedSender<AppleHostEvent>,
}

impl AppleHubListener for TestListener {
    fn on_state(&self, state: AppleHostState) {
        let _ = self.state_tx.send(state);
    }

    fn on_event(&self, event: AppleHostEvent) {
        let _ = self.event_tx.send(event);
    }
}

struct StateDrain {
    rx: mpsc::UnboundedReceiver<AppleHostState>,
    _events: mpsc::UnboundedReceiver<AppleHostEvent>,
    latest: Option<AppleHostState>,
}

impl StateDrain {
    fn channel() -> (Box<dyn AppleHubListener>, Self) {
        let (state_tx, rx) = mpsc::unbounded_channel();
        let (event_tx, _events) = mpsc::unbounded_channel();
        (
            Box::new(TestListener { state_tx, event_tx }),
            Self {
                rx,
                _events,
                latest: None,
            },
        )
    }

    async fn wait_state(
        &mut self,
        what: &str,
        pred: impl Fn(&AppleHostState) -> bool,
    ) -> Result<AppleHostState> {
        if let Some(s) = &self.latest
            && pred(s)
        {
            return Ok(s.clone());
        }
        timeout(WAIT, async {
            loop {
                match self.rx.recv().await {
                    Some(state) => {
                        self.latest = Some(state.clone());
                        if pred(&state) {
                            return Ok(state);
                        }
                    }
                    None => anyhow::bail!("listener channel closed waiting for {what}"),
                }
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("timed out waiting for {what}: {:#?}", self.latest))?
    }
}

fn fast_reconnect() -> ReconnectPolicy {
    ReconnectPolicy {
        initial: Duration::from_millis(50),
        max: Duration::from_millis(300),
        jitter: 0.1,
    }
}

fn register_authorize_params(idp: &MockIdp, authorize_url: &str) -> Result<(String, String)> {
    let parsed = Url::parse(authorize_url)?;
    let q: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    let redirect_uri = q["redirect_uri"].clone();
    let state = q["state"].clone();
    *idp.expected_challenge.lock().unwrap() = Some(q["code_challenge"].clone());
    *idp.expected_redirect.lock().unwrap() = Some(redirect_uri.clone());
    Ok((redirect_uri, state))
}

#[tokio::test]
async fn apple_ffi_controller_drives_loopback_and_custom_scheme_pkce_unison_lobby_and_logout()
-> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    // 1. Spin up real Unison chronista-hub-server in-process
    let db = connect_mem("chronista", "lobby-apple-ffi-e2e").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::new(PresenceConfig {
        grace: Duration::from_millis(300),
        ..PresenceConfig::default()
    });
    let hub_server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        storage.clone(),
        presence,
    )
    .await?;
    let unison_addr = hub_server.local_addr().to_string();

    // 2. Spin up mock OIDC token server
    let idp = Arc::new(MockIdp::default());
    *idp.subject.lock().unwrap() = "alice-visionos-sub".into();
    let idp_app = Router::new()
        .route("/tenant/oauth/token", post(mock_token_endpoint))
        .with_state(Arc::clone(&idp));
    let idp_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", idp_listener.local_addr()?);
    let idp_task = tokio::spawn(async move {
        let _ = axum::serve(idp_listener, idp_app).await;
    });

    // 3. Configure AppleHubController (loopback mode, callback_port = 0)
    let data_dir = std::env::temp_dir().join(format!(
        "chronista-lobby-apple-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let config = AppleHubConfig {
        unison_endpoint: unison_addr.clone(),
        public_web_url: "https://hub.chronista.club".into(),
        oidc_issuer: issuer.clone(),
        oidc_audience: "https://hub.chronista.club".into(),
        oidc_client_id: "test-lobby-apple".into(),
        callback_port: 0,
        custom_redirect_uri: None,
        data_dir: data_dir.to_string_lossy().into_owned(),
        insecure_local_tls: true,
        login_timeout_secs: 10,
        connect_timeout_secs: 3,
        fields_ui_enabled: false,
    };
    let tokens_path = data_dir.join("tokens.json");
    let cursors_path = data_dir.join("cursors.json");
    let prefs_path = data_dir.join("ui-prefs.json");

    let (listener, mut drain) = StateDrain::channel();
    let controller =
        AppleHubController::with_reconnect(config.clone(), listener, fast_reconnect())?;
    assert_eq!(
        controller.settings_url(),
        "https://hub.chronista.club/settings"
    );

    let st = drain
        .wait_state("initial loggedOut", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut
        })
        .await?;
    assert_eq!(st.theme, "oldschool-dark");
    assert!(!st.hub.fields_ui_enabled);

    // 4. Theme switching across CreoUI light/dark presets
    let applied = controller.set_theme("sora-light".into()).await?;
    assert_eq!(applied, "sora-light");
    drain
        .wait_state("sora-light theme", |s| s.theme == "sora-light")
        .await?;
    assert_eq!(UiPrefs::load(&prefs_path).theme, "sora-light");

    // 5. Loopback StartLogin -> CancelLogin (and mid-exchange CancelLogin race test)
    let start_1 = controller.start_login().await?;
    assert_eq!(start_1.attempt_id, 1);
    assert!(!start_1.uses_custom_redirect);
    assert!(
        start_1
            .authorize_url
            .contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A")
    );
    // Single-flight: calling start_login again returns the same active AppleLoginStart
    assert_eq!(controller.start_login().await?, start_1);
    let st_logging_in = drain
        .wait_state("loggingIn", |s| s.auth.status == AppleAuthStatus::LoggingIn)
        .await?;
    assert_eq!(st_logging_in.auth.attempt_id, 1);
    controller.cancel_login().await;
    let st_canceled = drain
        .wait_state("canceled back to loggedOut", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut
        })
        .await?;
    assert_eq!(st_canceled.auth.attempt_id, 1);

    // 5a. Regression (SF-1): Fixed non-zero callback_port must release immediately on cancel_login()
    // without transient EADDRINUSE on back-to-back start_login -> cancel_login -> start_login.
    let fixed_port = {
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        probe.local_addr()?.port()
    };
    assert_ne!(fixed_port, 0);
    let mut fixed_port_cfg = config.clone();
    fixed_port_cfg.callback_port = fixed_port;
    fixed_port_cfg.data_dir = data_dir
        .join("fixed-port-probe")
        .to_string_lossy()
        .into_owned();
    let (listener_fixed, mut drain_fixed) = StateDrain::channel();
    let fixed_ctrl =
        AppleHubController::with_reconnect(fixed_port_cfg, listener_fixed, fast_reconnect())?;
    let expected_port_fragment = format!("redirect_uri=http%3A%2F%2F127.0.0.1%3A{fixed_port}%2F");
    for round in 0..3 {
        let started = fixed_ctrl
            .start_login()
            .await
            .unwrap_or_else(|e| panic!("fixed-port start_login round {round} failed: {e}"));
        assert_eq!(started.attempt_id, (round + 1) as u64);
        assert!(!started.uses_custom_redirect);
        assert!(started.authorize_url.contains(&expected_port_fragment));
        fixed_ctrl.cancel_login().await;
    }
    drain_fixed
        .wait_state("fixed-port controller back to loggedOut", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut
        })
        .await?;
    fixed_ctrl.shutdown().await;

    // 5b. CancelLogin while /oauth/token HTTP exchange is in-flight must NEVER write tokens.json
    idp.hold_token_exchange.store(true, Ordering::SeqCst);
    let entered_fut = idp.token_entered.notified();
    let start_hold = controller.start_login().await?;
    assert_eq!(start_hold.attempt_id, 2);
    let (redirect_hold, state_hold) = register_authorize_params(&idp, &start_hold.authorize_url)?;
    tokio::spawn(async move {
        let cb = format!("{redirect_hold}?code=pkce_apple_code&state={state_hold}");
        let _ = reqwest::get(&cb).await;
    });
    timeout(WAIT, entered_fut).await?;
    controller.cancel_login().await;
    idp.hold_token_exchange.store(false, Ordering::SeqCst);
    idp.release_token.notify_waiters();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !tokens_path.exists(),
        "CancelLogin during loopback token exchange must not leave tokens.json on disk"
    );

    // 6. Loopback StartLogin -> stale cancel_login_attempt(1) is a no-op -> ASWebAuthenticationSession hits loopback redirect_uri -> LoggedIn
    let start_ok = controller.start_login().await?;
    assert_eq!(start_ok.attempt_id, 3);
    // Stale attempt-scoped cancel for attempt 1 must NOT cancel active attempt 3!
    controller.cancel_login_attempt(1).await;
    assert_eq!(controller.state().auth.status, AppleAuthStatus::LoggingIn);
    assert_eq!(controller.state().auth.attempt_id, 3);
    let (redirect_uri, state_param) = register_authorize_params(&idp, &start_ok.authorize_url)?;
    let cb_resp = reqwest::get(format!(
        "{redirect_uri}?code=pkce_apple_code&state={state_param}"
    ))
    .await?;
    assert_eq!(cb_resp.status(), reqwest::StatusCode::OK);

    let st = drain
        .wait_state("loggedIn & Unison Connected", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    assert!(tokens_path.is_file(), "tokens.json persisted after login");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&tokens_path)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "tokens.json must be 0600");
    }
    let usr_id = st.snapshot.me.as_ref().unwrap().usr_id.clone();

    // 7. ClaimInitialHandle -> UpdateDisplayName -> SetMyPresence -> CreateOrg -> CreateRoom
    controller
        .claim_initial_handle("@vision-mito".into())
        .await?;
    drain
        .wait_state("handle vision-mito claimed", |s| {
            s.snapshot.me.as_ref().and_then(|m| m.handle.as_deref()) == Some("vision-mito")
        })
        .await?;

    controller
        .update_display_name(Some("Mito Spatial".into()))
        .await?;
    drain
        .wait_state("display name updated", |s| {
            s.snapshot
                .me
                .as_ref()
                .and_then(|m| m.display_name.as_deref())
                == Some("Mito Spatial")
        })
        .await?;

    controller
        .set_my_presence(
            Some("Vision Pro で開発中".into()),
            Some("ChronistaHub".into()),
            AppleVisibility::Public,
            vec![],
            vec![],
            vec![],
        )
        .await?;
    drain
        .wait_state("own presence visible in humans roster", |s| {
            s.snapshot.humans.iter().any(|h| {
                h.id == usr_id
                    && h.status_text.as_deref() == Some("Vision Pro で開発中")
                    && h.handle.as_deref() == Some("vision-mito")
                    && h.display_name.as_deref() == Some("Mito Spatial")
            })
        })
        .await?;

    controller
        .create_org("spatial-org".into(), Some("Spatial Studio".into()))
        .await?;
    drain
        .wait_state("org created", |s| {
            s.snapshot.orgs.iter().any(|o| o.handle == "spatial-org")
        })
        .await?;

    // 7a. Org 管理カード: 招待すると招待中一覧に載り、取消すと詳細が取り直されて消える
    let bob = storage.ensure_user("auth0|bob-ffi-e2e").await?;
    storage.claim_handle(&bob.usr_id, "bob-ffi-e2e").await?;
    controller
        .invite_org_member("spatial-org".into(), "bob-ffi-e2e".into(), "member".into())
        .await?;
    drain
        .wait_state("org detail lists pending invite", |s| {
            s.org_details
                .get("spatial-org")
                .is_some_and(|d| d.invites.iter().any(|i| i.invitee_user == bob.usr_id))
        })
        .await?;
    controller
        .cancel_org_invite("spatial-org".into(), bob.usr_id.clone())
        .await?;
    drain
        .wait_state("org detail refetched after cancel", |s| {
            s.org_details
                .get("spatial-org")
                .is_some_and(|d| d.invites.is_empty())
        })
        .await?;

    controller
        .create_room("Spatial Room".into(), Some("spatial-org".into()))
        .await?;
    let st = drain
        .wait_state("room created", |s| {
            s.snapshot.rooms.iter().any(|r| r.name == "Spatial Room")
        })
        .await?;
    let room_id = st.snapshot.rooms[0].room_id.clone();

    // 7b. CreateField -> snapshot.field_records + field_venue_url validation -> DeleteField
    controller
        .create_field(
            Some("spatial-org".into()),
            "party2027".into(),
            "Spatial Stage".into(),
            Some("Vision Pro venue".into()),
            AppleVisibility::Public,
            Some(room_id.clone()),
        )
        .await?;
    let st = drain
        .wait_state("field created in snapshot.field_records", |s| {
            s.snapshot
                .field_records
                .iter()
                .any(|f| f.canonical_address == "@spatial-org~party2027")
        })
        .await?;
    let created_field = st
        .snapshot
        .field_records
        .iter()
        .find(|f| f.canonical_address == "@spatial-org~party2027")
        .unwrap()
        .clone();
    assert_eq!(created_field.liveness, AppleFieldLiveness::Offline);
    assert_eq!(
        controller.field_venue_url(created_field.canonical_address.clone())?,
        "https://hub.chronista.club/@spatial-org~party2027"
    );
    for invalid_addr in [
        "",
        "spatial-org~party2027",
        "@spatial-org",
        "@spatial-org~",
        "@~party2027",
        "@spatial-org~party2027/../../settings",
        "@spatial-org~party2027?x=1",
        "@spatial-org~party2027#frag",
        "@spatial-org~party2027\n--evil",
    ] {
        assert!(
            controller.field_venue_url(invalid_addr.into()).is_err(),
            "must reject invalid canonical_address: {invalid_addr}"
        );
    }
    controller
        .delete_field(created_field.field_id.clone())
        .await?;
    drain
        .wait_state("field deleted from snapshot.field_records", |s| {
            s.snapshot
                .field_records
                .iter()
                .all(|f| f.field_id != created_field.field_id)
        })
        .await?;

    // 8. SelectRoom -> SendMessage(target="agent@machine") -> MarkRead -> on_foreground()
    controller.select_room(Some(room_id.clone())).await?;
    drain
        .wait_state("room subscribed & detail fetched", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.room_id == room_id && a.subscribed)
                && s.active_room_detail
                    .as_ref()
                    .is_some_and(|d| d.room.room_id == room_id)
        })
        .await?;

    controller
        .send_message(
            room_id.clone(),
            "空間コンピューティングから送信".into(),
            Some("agent@machine".into()),
        )
        .await?;
    let st = drain
        .wait_state("message delivered", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.messages.len() == 1)
        })
        .await?;
    let delivered = &st.snapshot.active_room.as_ref().unwrap().messages[0];
    assert_eq!(
        delivered.body.as_deref(),
        Some("空間コンピューティングから送信")
    );
    assert_eq!(delivered.target.as_deref(), Some("agent@machine"));
    let seq = delivered.seq;

    controller.mark_read(room_id.clone(), seq).await?;
    drain
        .wait_state("read cursor advanced", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.read_seq == seq)
        })
        .await?;
    let reopened_cursors = FileCursorStore::open(&cursors_path)?;
    assert_eq!(reopened_cursors.get(&usr_id, &room_id)?, Some(seq));

    // 9. Regression: FIFO command worker & stale MarkRead(first_room) across room switch
    controller
        .create_room("Second Spatial Room".into(), Some("spatial-org".into()))
        .await?;
    let st = drain
        .wait_state("second room created", |s| {
            s.snapshot
                .rooms
                .iter()
                .any(|r| r.name == "Second Spatial Room")
        })
        .await?;
    let second_room_id = st
        .snapshot
        .rooms
        .iter()
        .find(|r| r.name == "Second Spatial Room")
        .unwrap()
        .room_id
        .clone();
    controller
        .send_message(second_room_id.clone(), "unread in second".into(), None)
        .await?;

    // Pipeline select_room(second_room_id) + stale mark_read(first_room_id, 1) concurrently
    let c1 = Arc::clone(&controller);
    let c2 = Arc::clone(&controller);
    let second_clone = second_room_id.clone();
    let first_clone = room_id.clone();
    let sel_fut = tokio::spawn(async move { c1.select_room(Some(second_clone)).await });
    tokio::task::yield_now().await;
    let mark_fut = tokio::spawn(async move { c2.mark_read(first_clone, 1).await });
    sel_fut.await??;
    mark_fut.await??;

    let st = drain
        .wait_state("second room active with unread preserved", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.room_id == second_room_id && a.messages.len() == 1)
        })
        .await?;
    assert_eq!(
        st.snapshot.active_room.unwrap().read_seq,
        0,
        "stale mark_read for first room must not advance second room cursor"
    );

    // Exercise on_foreground() lifecycle hook
    controller.on_foreground();
    controller.refresh().await?;

    // 10. Saved-token restoration -> Logout -> Revoked token demotion
    controller.shutdown().await;
    assert!(tokens_path.is_file(), "shutdown keeps tokens.json");

    let (listener_restored, mut drain_restored) = StateDrain::channel();
    let restored =
        AppleHubController::with_reconnect(config.clone(), listener_restored, fast_reconnect())?;
    drain_restored
        .wait_state("restored session reconnects on Unison", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.as_ref().and_then(|m| m.handle.as_deref()) == Some("vision-mito")
        })
        .await?;

    restored.logout().await?;
    let st = drain_restored
        .wait_state("loggedOut after logout", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut
        })
        .await?;
    assert!(st.snapshot.me.is_none());
    assert!(!tokens_path.exists(), "tokens.json removed on logout");
    restored.shutdown().await;

    // Write expired token with revoked refresh token -> demotes to LoggedOut without blocking new()
    FileTokenStore::new(&tokens_path).save(&TokenSet {
        access_token: user_jwt("alice-visionos-sub"),
        refresh_token: Some("revoked-refresh".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: None,
        expires_at: Some(1),
    })?;
    let (listener_revoked, mut drain_revoked) = StateDrain::channel();
    let revoked =
        AppleHubController::with_reconnect(config.clone(), listener_revoked, fast_reconnect())?;
    drain_revoked
        .wait_state("revoked saved token demotes to LoggedOut", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut && s.auth.error.is_some()
        })
        .await?;
    assert!(
        !tokens_path.exists(),
        "revoked saved token cleared from disk"
    );
    revoked.shutdown().await;

    // 11. Custom-scheme PKCE login mode (`tech.anycreative.hub://callback` + `complete_callback_url`)
    *idp.subject.lock().unwrap() = "bob-ios-custom-scheme-sub".into();
    let mut custom_cfg = config;
    custom_cfg.custom_redirect_uri = Some("tech.anycreative.hub://callback".into());
    let (listener_custom, mut drain_custom) = StateDrain::channel();
    let custom =
        AppleHubController::with_reconnect(custom_cfg.clone(), listener_custom, fast_reconnect())?;

    // Mid-exchange CancelLogin test on custom-scheme mode too
    idp.hold_token_exchange.store(true, Ordering::SeqCst);
    let entered_custom = idp.token_entered.notified();
    let custom_start_1 = custom.start_login().await?;
    assert_eq!(custom_start_1.attempt_id, 1);
    assert!(custom_start_1.uses_custom_redirect);
    assert!(
        !custom_start_1.authorize_url.contains("prompt="),
        "initial login must not force prompt=login"
    );
    let (custom_redir_1, custom_state_1) =
        register_authorize_params(&idp, &custom_start_1.authorize_url)?;
    assert_eq!(custom_redir_1, "tech.anycreative.hub://callback");
    let custom_for_cb = Arc::clone(&custom);
    let complete_task = tokio::spawn(async move {
        custom_for_cb
            .complete_callback_url(format!(
                "tech.anycreative.hub://callback?code=pkce_apple_code&state={custom_state_1}"
            ))
            .await
    });
    timeout(WAIT, entered_custom).await?;
    custom.cancel_login().await;
    idp.hold_token_exchange.store(false, Ordering::SeqCst);
    idp.release_token.notify_waiters();
    assert!(
        complete_task.await?.is_err(),
        "canceled custom-scheme exchange must return Err"
    );
    assert!(!tokens_path.exists());

    // Complete custom-scheme login cleanly (verifying stray non-matching URL is ignored without
    // destroying custom_slot, and duplicate concurrent complete_callback_url succeeds idempotently!)
    let custom_start_2 = custom.start_login().await?;
    assert_eq!(custom_start_2.attempt_id, 2);
    assert!(custom_start_2.uses_custom_redirect);
    let (_, custom_state_2) = register_authorize_params(&idp, &custom_start_2.authorize_url)?;

    // Stray non-matching path must return Err(Auth) while keeping attempt 2 active in LoggingIn
    assert!(
        custom
            .complete_callback_url("tech.anycreative.hub://other?code=x&state=y".into())
            .await
            .is_err()
    );
    assert_eq!(custom.state().auth.status, AppleAuthStatus::LoggingIn);
    assert_eq!(custom.state().auth.attempt_id, 2);

    // Hold /oauth/token so two concurrent complete_callback_url deliveries overlap mid-exchange
    idp.hold_token_exchange.store(true, Ordering::SeqCst);
    let entered_dup = idp.token_entered.notified();
    let valid_cb_url =
        format!("tech.anycreative.hub://callback?code=pkce_apple_code&state={custom_state_2}");
    let custom_dup_1 = Arc::clone(&custom);
    let valid_cb_1 = valid_cb_url.clone();
    let first_delivery =
        tokio::spawn(async move { custom_dup_1.complete_callback_url(valid_cb_1).await });
    timeout(WAIT, entered_dup).await?;

    // Duplicate delivery while token exchange is in-flight must succeed idempotently (`Ok(())`)
    custom.complete_callback_url(valid_cb_url).await?;
    // Stray non-matching URL mid-exchange is still rejected without disturbing the in-flight login
    assert!(
        custom
            .complete_callback_url("tech.anycreative.hub://other?code=x".into())
            .await
            .is_err()
    );

    idp.hold_token_exchange.store(false, Ordering::SeqCst);
    idp.release_token.notify_waiters();
    first_delivery.await??;
    drain_custom
        .wait_state("custom-scheme loggedIn & Unison Connected", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    custom.logout().await?;
    // After explicit logout, the next start_login must include prompt=login so users can switch accounts.
    let custom_start_after_logout = custom.start_login().await?;
    assert!(
        reqwest::Url::parse(&custom_start_after_logout.authorize_url)?
            .query_pairs()
            .any(|(k, v)| k == "prompt" && v == "login"),
        "authorize_url after explicit logout must contain prompt=login: {}",
        custom_start_after_logout.authorize_url
    );
    let (_, custom_state_3) =
        register_authorize_params(&idp, &custom_start_after_logout.authorize_url)?;
    custom
        .complete_callback_url(format!(
            "tech.anycreative.hub://callback?code=pkce_apple_code&state={custom_state_3}"
        ))
        .await?;
    drain_custom
        .wait_state("re-logged in after prompt=login", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
        })
        .await?;
    custom.logout().await?;
    // Verify loopback branch also emits prompt=login after explicit logout
    let (listener_loop_prompt, _drain_loop_prompt) = StateDrain::channel();
    let mut loop_cfg = custom_cfg;
    loop_cfg.custom_redirect_uri = None;
    let loop_ctrl =
        AppleHubController::with_reconnect(loop_cfg, listener_loop_prompt, fast_reconnect())?;
    loop_ctrl.logout().await?;
    let loop_start = loop_ctrl.start_login().await?;
    assert!(
        reqwest::Url::parse(&loop_start.authorize_url)?
            .query_pairs()
            .any(|(k, v)| k == "prompt" && v == "login"),
        "loopback authorize_url after explicit logout must contain prompt=login: {}",
        loop_start.authorize_url
    );
    loop_ctrl.cancel_login().await;
    loop_ctrl.shutdown().await;
    custom.shutdown().await;

    idp_task.abort();
    hub_server.shutdown().await?;
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}

#[tokio::test]
async fn apple_ffi_controller_delete_account_wipes_local_state_without_ghost_row_and_reports_wipe_failures()
-> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let db = connect_mem("chronista", "lobby-apple-ffi-delete-e2e").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let hub_server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        storage.clone(),
        PresenceHub::default(),
    )
    .await?;
    let unison_addr = hub_server.local_addr().to_string();

    let idp = Arc::new(MockIdp::default());
    *idp.subject.lock().unwrap() = "del-alice-sub".into();
    let idp_app = Router::new()
        .route("/tenant/oauth/token", post(mock_token_endpoint))
        .with_state(Arc::clone(&idp));
    let idp_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", idp_listener.local_addr()?);
    let idp_task = tokio::spawn(async move {
        let _ = axum::serve(idp_listener, idp_app).await;
    });

    let data_dir = std::env::temp_dir().join(format!(
        "chronista-lobby-apple-delete-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let config = AppleHubConfig {
        unison_endpoint: unison_addr.clone(),
        public_web_url: "https://hub.chronista.club".into(),
        oidc_issuer: issuer.clone(),
        oidc_audience: "https://hub.chronista.club".into(),
        oidc_client_id: "test-lobby-apple".into(),
        callback_port: 0,
        custom_redirect_uri: Some("tech.anycreative.hub://callback".into()),
        data_dir: data_dir.to_string_lossy().into_owned(),
        insecure_local_tls: true,
        login_timeout_secs: 10,
        connect_timeout_secs: 3,
        fields_ui_enabled: false,
    };
    let tokens_path = data_dir.join("tokens.json");
    let cursors_path = data_dir.join("cursors.json");
    let presence_prefs_path = data_dir.join("presence-prefs.json");

    let (listener, mut drain) = StateDrain::channel();
    let controller =
        AppleHubController::with_reconnect(config.clone(), listener, fast_reconnect())?;

    let start = controller.start_login().await?;
    let (_, state) = register_authorize_params(&idp, &start.authorize_url)?;
    controller
        .complete_callback_url(format!(
            "tech.anycreative.hub://callback?code=pkce_apple_code&state={state}"
        ))
        .await?;
    drain
        .wait_state("loggedIn & connected", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;

    controller.claim_initial_handle("del-alice".into()).await?;
    drain
        .wait_state("handle claimed", |s| {
            s.snapshot.me.as_ref().and_then(|m| m.handle.as_deref()) == Some("del-alice")
        })
        .await?;
    controller
        .create_org("del-solo-org".into(), Some("Del Solo Org".into()))
        .await?;
    controller
        .create_room("Del Room".into(), Some("del-solo-org".into()))
        .await?;
    let st = drain
        .wait_state("room created", |s| {
            s.snapshot.rooms.iter().any(|r| r.name == "Del Room")
        })
        .await?;
    let room_id = st
        .snapshot
        .rooms
        .iter()
        .find(|r| r.name == "Del Room")
        .unwrap()
        .room_id
        .clone();
    controller.select_room(Some(room_id.clone())).await?;
    controller
        .send_message(room_id.clone(), "hello before delete".into(), None)
        .await?;
    let st = drain
        .wait_state("message delivered", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.room_id == room_id && !a.messages.is_empty())
        })
        .await?;
    let seq = st.snapshot.active_room.as_ref().unwrap().messages[0].seq;
    controller.mark_read(room_id.clone(), seq).await?;
    drain
        .wait_state("read cursor saved", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|a| a.room_id == room_id && a.read_seq == seq)
        })
        .await?;
    controller
        .set_my_presence(
            Some("testing delete".into()),
            Some("hub".into()),
            AppleVisibility::Public,
            vec![],
            vec![],
            vec![],
        )
        .await?;

    assert!(tokens_path.exists(), "tokens.json must exist before delete");
    assert!(
        cursors_path.exists(),
        "cursors.json must exist before delete"
    );
    assert!(
        presence_prefs_path.exists(),
        "presence-prefs.json must exist before delete"
    );

    // 1. Delete account WITH a solo Org -> succeeds directly, auto-deletes solo Org,
    //    wipes all 3 local files, forces prompt=login, and leaves ZERO ghost user row.
    controller.delete_account().await?;
    drain
        .wait_state("loggedOut after account delete", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut && s.snapshot.me.is_none()
        })
        .await?;
    assert!(!tokens_path.exists(), "tokens.json must be wiped");
    assert!(!cursors_path.exists(), "cursors.json must be wiped");
    assert!(
        !presence_prefs_path.exists(),
        "presence-prefs.json must be wiped"
    );
    assert!(
        storage.get_user_by_handle("del-solo-org").await?.is_none(),
        "solo Org must be deleted with owner account"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        storage.get_user_by_sub("del-alice-sub").await?.is_none(),
        "no ghost user row may be recreated by logout presence.Leave or background reactions"
    );

    let after_delete_start = controller.start_login().await?;
    assert!(
        Url::parse(&after_delete_start.authorize_url)?
            .query_pairs()
            .any(|(k, v)| k == "prompt" && v == "login"),
        "authorize_url after account deletion must contain prompt=login: {}",
        after_delete_start.authorize_url
    );
    controller.cancel_login().await;
    controller.shutdown().await;

    // 2. Local wipe failure path: non-empty directory at cursors.json causes remove_file error;
    //    server user is deleted, tokens/presence-prefs are wiped, state becomes LoggedOut,
    //    and delete_account() returns Storage error naming cursors.json.
    *idp.subject.lock().unwrap() = "del-bob-sub".into();
    let dir2 = data_dir.join("wipe-fail");
    let mut cfg2 = config.clone();
    cfg2.data_dir = dir2.to_string_lossy().into_owned();
    let tokens2 = dir2.join("tokens.json");
    let cursors2 = dir2.join("cursors.json");
    let prefs2 = dir2.join("presence-prefs.json");
    let (listener2, mut drain2) = StateDrain::channel();
    let ctrl2 = AppleHubController::with_reconnect(cfg2, listener2, fast_reconnect())?;
    let s2 = ctrl2.start_login().await?;
    let (_, st2) = register_authorize_params(&idp, &s2.authorize_url)?;
    ctrl2
        .complete_callback_url(format!(
            "tech.anycreative.hub://callback?code=pkce_apple_code&state={st2}"
        ))
        .await?;
    drain2
        .wait_state("bob loggedIn", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    ctrl2
        .set_my_presence(
            Some("bob".into()),
            None,
            AppleVisibility::Public,
            vec![],
            vec![],
            vec![],
        )
        .await?;
    assert!(tokens2.exists());
    assert!(prefs2.exists());
    std::fs::create_dir_all(cursors2.join("blocker"))?;
    let wipe_err = ctrl2
        .delete_account()
        .await
        .expect_err("cursors.json removal failure must be reported");
    let wipe_msg = wipe_err.to_string();
    assert!(
        wipe_msg.contains("cursors.json"),
        "expected cursors.json in storage error, got: {wipe_msg}"
    );
    drain2
        .wait_state("bob loggedOut despite wipe error", |s| {
            s.auth.status == AppleAuthStatus::LoggedOut
        })
        .await?;
    assert!(!tokens2.exists(), "tokens.json must still be wiped");
    assert!(!prefs2.exists(), "presence-prefs.json must still be wiped");
    assert!(storage.get_user_by_sub("del-bob-sub").await?.is_none());
    ctrl2.shutdown().await;

    // 3. Server-unreachable failure path: keeps LoggedIn and leaves all local files intact.
    let db3 = connect_mem("chronista", "lobby-apple-ffi-delete-down-e2e").await?;
    run_pending_migrations(
        &db3,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let server3 = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        Storage::new(db3),
        PresenceHub::default(),
    )
    .await?;
    *idp.subject.lock().unwrap() = "del-carol-sub".into();
    let dir3 = data_dir.join("server-down");
    let mut cfg3 = config;
    cfg3.unison_endpoint = server3.local_addr().to_string();
    cfg3.data_dir = dir3.to_string_lossy().into_owned();
    let tokens3 = dir3.join("tokens.json");
    let prefs3 = dir3.join("presence-prefs.json");
    let (listener3, mut drain3) = StateDrain::channel();
    let ctrl3 = AppleHubController::with_reconnect(cfg3, listener3, fast_reconnect())?;
    let s3 = ctrl3.start_login().await?;
    let (_, st3) = register_authorize_params(&idp, &s3.authorize_url)?;
    ctrl3
        .complete_callback_url(format!(
            "tech.anycreative.hub://callback?code=pkce_apple_code&state={st3}"
        ))
        .await?;
    drain3
        .wait_state("carol loggedIn", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
        })
        .await?;
    ctrl3
        .set_my_presence(
            Some("carol".into()),
            None,
            AppleVisibility::Public,
            vec![],
            vec![],
            vec![],
        )
        .await?;
    server3.shutdown().await?;
    assert!(ctrl3.delete_account().await.is_err());
    assert_eq!(ctrl3.state().auth.status, AppleAuthStatus::LoggedIn);
    assert!(tokens3.exists(), "tokens.json must survive server failure");
    assert!(prefs3.exists(), "presence-prefs.json must survive failure");
    ctrl3.shutdown().await;

    idp_task.abort();
    hub_server.shutdown().await?;
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}

#[tokio::test]
async fn apple_ffi_terms_block_and_report_e2e() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-apple-ffi-moderation-e2e").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let st = Storage::new(db);
    let hub = PresenceHub::default();
    let hub_server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub,
    )
    .await?;
    let idp = Arc::new(MockIdp::default());
    let app = Router::new()
        .route("/oauth/token", post(mock_token_endpoint))
        .with_state(idp.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let idp_addr = listener.local_addr()?;
    let idp_task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let data_dir = std::env::temp_dir().join(format!(
        "chronista-hub-ffi-mod-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let alice_dir = data_dir.join("alice");
    let bob_dir = data_dir.join("bob");
    std::fs::create_dir_all(&alice_dir)?;
    std::fs::create_dir_all(&bob_dir)?;
    let cfg = AppleHubConfig {
        unison_endpoint: hub_server.local_addr().to_string(),
        oidc_issuer: format!("http://127.0.0.1:{}/", idp_addr.port()),
        oidc_client_id: "test-lobby-apple".into(),
        oidc_audience: "https://id.anycreative.tech".into(),
        public_web_url: "https://hub.chronista.club".into(),
        data_dir: alice_dir.to_string_lossy().into_owned(),
        callback_port: 0,
        custom_redirect_uri: Some("tech.anycreative.hub://callback".into()),
        login_timeout_secs: 15,
        connect_timeout_secs: 5,
        insecure_local_tls: true,
        fields_ui_enabled: false,
    };

    *idp.subject.lock().unwrap() = "ffi-mod-bob".into();
    let mut bob_cfg = cfg.clone();
    bob_cfg.data_dir = bob_dir.to_string_lossy().into_owned();
    let (bob_listener, mut bob_drain) = StateDrain::channel();
    let bob_ctrl = AppleHubController::with_reconnect(bob_cfg, bob_listener, fast_reconnect())?;
    let bob_start = bob_ctrl.start_login().await?;
    let (_, bob_state) = register_authorize_params(&idp, &bob_start.authorize_url)?;
    bob_ctrl
        .complete_callback_url(format!(
            "tech.anycreative.hub://callback?code=pkce_apple_code&state={bob_state}"
        ))
        .await?;
    let bob_st = bob_drain
        .wait_state("bob connected", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    let bob_id = bob_st.snapshot.me.as_ref().unwrap().usr_id.clone();
    bob_ctrl.claim_initial_handle("ffi-bob".into()).await?;
    bob_ctrl.create_room("ffi-mod-room".into(), None).await?;
    let bob_room_st = bob_drain
        .wait_state("bob room created", |s| {
            s.snapshot.rooms.iter().any(|r| r.name == "ffi-mod-room")
        })
        .await?;
    let room_id = bob_room_st
        .snapshot
        .rooms
        .iter()
        .find(|r| r.name == "ffi-mod-room")
        .unwrap()
        .room_id
        .clone();

    *idp.subject.lock().unwrap() = "ffi-mod-alice".into();
    let (listener, mut drain) = StateDrain::channel();
    let ctrl = AppleHubController::with_reconnect(cfg, listener, fast_reconnect())?;
    let start = ctrl.start_login().await?;
    let (_, state_param) = register_authorize_params(&idp, &start.authorize_url)?;
    ctrl.complete_callback_url(format!(
        "tech.anycreative.hub://callback?code=pkce_apple_code&state={state_param}"
    ))
    .await?;
    drain
        .wait_state("alice connected", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    assert_eq!(
        ctrl.state()
            .snapshot
            .me
            .as_ref()
            .and_then(|m| m.required_terms_version.as_deref()),
        Some("1.0")
    );
    ctrl.accept_terms(Some("1.0".into())).await?;
    drain
        .wait_state("terms accepted", |s| {
            s.snapshot
                .me
                .as_ref()
                .and_then(|m| m.terms_version.as_deref())
                == Some("1.0")
        })
        .await?;

    ctrl.claim_initial_handle("ffi-alice".into()).await?;
    bob_ctrl
        .invite_room_member(room_id.clone(), "ffi-alice".into())
        .await?;
    ctrl.accept_room_invite(room_id.clone()).await?;
    bob_ctrl.select_room(Some(room_id.clone())).await?;
    bob_ctrl
        .send_message(room_id.clone(), "check me".into(), None)
        .await?;
    let bob_msg_st = bob_drain
        .wait_state("bob msg stored", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|r| r.room_id == room_id && !r.messages.is_empty())
        })
        .await?;
    let msg_id = bob_msg_st.snapshot.active_room.as_ref().unwrap().messages[0]
        .msg_id
        .clone();
    ctrl.select_room(Some(room_id.clone())).await?;
    drain
        .wait_state("bob msg received", |s| {
            s.snapshot
                .active_room
                .as_ref()
                .is_some_and(|r| r.messages.iter().any(|m| m.msg_id == msg_id))
        })
        .await?;

    let receipt = ctrl
        .report_message(
            room_id.clone(),
            msg_id.clone(),
            chronista_hub_lobby_ffi::AppleReportReason::Inappropriate,
            Some("test detail".into()),
        )
        .await?;
    assert!(!receipt.duplicate);
    let user_receipt = ctrl
        .report_user(
            bob_id.clone(),
            chronista_hub_lobby_ffi::AppleReportReason::Harassment,
            None,
        )
        .await?;
    assert!(!user_receipt.duplicate);

    ctrl.block_user(bob_id.clone()).await?;
    drain
        .wait_state("bob blocked and stripped", |s| {
            s.snapshot.blocked_users.iter().any(|u| u.usr_id == bob_id)
                && s.snapshot
                    .active_room
                    .as_ref()
                    .is_some_and(|r| r.messages.iter().all(|m| m.msg_id != msg_id))
        })
        .await?;

    ctrl.unblock_user(bob_id.clone()).await?;
    drain
        .wait_state("bob unblocked and reloaded", |s| {
            s.snapshot.blocked_users.iter().all(|u| u.usr_id != bob_id)
                && s.snapshot
                    .active_room
                    .as_ref()
                    .is_some_and(|r| r.messages.iter().any(|m| m.msg_id == msg_id))
        })
        .await?;

    ctrl.shutdown().await;
    bob_ctrl.shutdown().await;
    idp_task.abort();
    hub_server.shutdown().await?;
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}

#[derive(Debug, Default)]
struct MemorySecretStore {
    tokens: std::sync::Mutex<Option<String>>,
}

impl chronista_hub_lobby_ffi::AppleSecretStore for MemorySecretStore {
    fn load_tokens_json(&self) -> Result<Option<String>, chronista_hub_lobby_ffi::AppleFfiError> {
        Ok(self.tokens.lock().unwrap().clone())
    }
    fn save_tokens_json(&self, json: String) -> Result<(), chronista_hub_lobby_ffi::AppleFfiError> {
        *self.tokens.lock().unwrap() = Some(json);
        Ok(())
    }
    fn clear_tokens(&self) -> Result<(), chronista_hub_lobby_ffi::AppleFfiError> {
        *self.tokens.lock().unwrap() = None;
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn secret_store_keeps_tokens_off_disk_ignores_stale_state_and_recovers_corrupt_json()
-> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-apple-ffi-secret-store").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let st = Storage::new(db);
    let hub = PresenceHub::default();
    let hub_server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st,
        hub,
    )
    .await?;
    let idp = Arc::new(MockIdp::default());
    *idp.subject.lock().unwrap() = "ffi-secret-alice".into();
    let app = Router::new()
        .route("/oauth/token", post(mock_token_endpoint))
        .with_state(idp.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let idp_addr = listener.local_addr()?;
    let idp_task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let data_dir = std::env::temp_dir().join(format!(
        "chronista-hub-ffi-secret-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir_all(&data_dir)?;
    std::fs::write(data_dir.join("cursors.json"), b"{corrupt")?;
    std::fs::write(data_dir.join("presence-prefs.json"), b"{corrupt")?;

    let cfg = AppleHubConfig {
        unison_endpoint: hub_server.local_addr().to_string(),
        oidc_issuer: format!("http://127.0.0.1:{}/", idp_addr.port()),
        oidc_client_id: "test-lobby-apple".into(),
        oidc_audience: "https://id.anycreative.tech".into(),
        public_web_url: "https://hub.chronista.club".into(),
        data_dir: data_dir.to_string_lossy().into_owned(),
        callback_port: 0,
        custom_redirect_uri: Some("tech.anycreative.hub://callback".into()),
        login_timeout_secs: 5,
        connect_timeout_secs: 5,
        insecure_local_tls: true,
        fields_ui_enabled: false,
    };

    let secret = std::sync::Arc::new(MemorySecretStore::default());
    #[derive(Debug)]
    struct SharedSecret(std::sync::Arc<MemorySecretStore>);
    impl chronista_hub_lobby_ffi::AppleSecretStore for SharedSecret {
        fn load_tokens_json(
            &self,
        ) -> Result<Option<String>, chronista_hub_lobby_ffi::AppleFfiError> {
            self.0.load_tokens_json()
        }
        fn save_tokens_json(
            &self,
            json: String,
        ) -> Result<(), chronista_hub_lobby_ffi::AppleFfiError> {
            self.0.save_tokens_json(json)
        }
        fn clear_tokens(&self) -> Result<(), chronista_hub_lobby_ffi::AppleFfiError> {
            self.0.clear_tokens()
        }
    }

    let (listener, mut drain) = StateDrain::channel();
    let ctrl = AppleHubController::new_with_secret_store(
        cfg.clone(),
        listener,
        Box::new(SharedSecret(std::sync::Arc::clone(&secret))),
    )?;

    // M-10: Corrupt cursors.json & presence-prefs.json were quarantined instead of failing startup.
    let quarantined: Vec<_> = std::fs::read_dir(&data_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
        .collect();
    assert_eq!(quarantined.len(), 2);

    // M-12: Stale state callback must NOT consume custom_slot or fail the active login.
    let start = ctrl.start_login().await?;
    let (_, state_param) = register_authorize_params(&idp, &start.authorize_url)?;
    let stale_err = ctrl
        .complete_callback_url(
            "tech.anycreative.hub://callback?error=access_denied&state=wrong-state".into(),
        )
        .await
        .expect_err("wrong state must be rejected");
    assert!(stale_err.to_string().contains("stale callback state"));
    assert_eq!(ctrl.state().auth.status, AppleAuthStatus::LoggingIn);

    ctrl.complete_callback_url(format!(
        "tech.anycreative.hub://callback?code=pkce_apple_code&state={state_param}"
    ))
    .await?;
    drain
        .wait_state("logged in with secret store", |s| {
            s.auth.status == AppleAuthStatus::LoggedIn
                && s.snapshot.connection == AppleConnectionState::Connected
        })
        .await?;

    // M-11: Tokens live only in AppleSecretStore, never in plaintext tokens.json.
    assert!(!data_dir.join("tokens.json").exists());
    assert!(secret.tokens.lock().unwrap().is_some());

    ctrl.logout().await?;
    assert!(secret.tokens.lock().unwrap().is_none());
    assert!(!data_dir.join("tokens.json").exists());

    ctrl.shutdown().await;
    idp_task.abort();
    hub_server.shutdown().await?;
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}
