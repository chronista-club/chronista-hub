//! End-to-end integration test for `LobbyBridgeHost`:
//! real in-process Unison `chronista-hub-server` + mock OIDC PKCE token endpoint + mock `BrowserOpener`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use axum::{Form, Json, Router, extract::State, http::StatusCode, routing::post};
use base64::Engine;
use chronista_hub_lobby_core::auth::{FileTokenStore, TokenSet, TokenStore, code_challenge_s256};
use chronista_hub_lobby_core::cursor::{CursorStore, FileCursorStore};
use chronista_hub_lobby_core::{ConnectionStatus, ReconnectPolicy, TrustAnchors, Visibility};
use chronista_hub_lobby_desktop::bridge::{
    AuthStatus, BrowserOpener, HostPush, LobbyBridgeHandle, LobbyBridgeHost, LobbyHostState,
    UiCommand, UiEnvelope,
};
use chronista_hub_lobby_desktop::config::{DesktopConfig, UiPrefs};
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
    hold_token_exchange: AtomicBool,
    token_entered: tokio::sync::Notify,
    release_token: tokio::sync::Notify,
}

async fn mock_token_endpoint(
    State(idp): State<Arc<MockIdp>>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let bad = |e: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": e })));
    if form.get("client_id").map(String::as_str) != Some("test-lobby-desktop") {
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
            if form.get("code").map(String::as_str) != Some("pkce_code_1")
                || form.get("redirect_uri") != idp.expected_redirect.lock().unwrap().as_ref()
            {
                return bad("invalid_grant");
            }
            (
                StatusCode::OK,
                Json(json!({
                    "access_token": user_jwt("alice-desktop-sub"),
                    "refresh_token": "rt-desktop-1",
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

struct MockBrowser {
    idp: Arc<MockIdp>,
    auto_complete: AtomicBool,
    opened: Mutex<Vec<String>>,
}

impl BrowserOpener for MockBrowser {
    fn open_validated(&self, url: &Url) -> std::result::Result<(), String> {
        self.opened.lock().unwrap().push(url.as_str().to_string());
        if url.path().ends_with("/authorize") && self.auto_complete.load(Ordering::SeqCst) {
            let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
            let redirect_uri = q["redirect_uri"].clone();
            let state = q["state"].clone();
            *self.idp.expected_challenge.lock().unwrap() = Some(q["code_challenge"].clone());
            *self.idp.expected_redirect.lock().unwrap() = Some(redirect_uri.clone());

            tokio::spawn(async move {
                let callback = format!("{redirect_uri}?code=pkce_code_1&state={state}");
                let _ = reqwest::get(&callback).await;
            });
        }
        Ok(())
    }
}

struct PushDrain {
    rx: mpsc::UnboundedReceiver<HostPush>,
    latest: Option<LobbyHostState>,
}

impl PushDrain {
    fn new(rx: mpsc::UnboundedReceiver<HostPush>) -> Self {
        Self { rx, latest: None }
    }

    async fn send_cmd(
        &mut self,
        handle: &LobbyBridgeHandle,
        id: &str,
        cmd: UiCommand,
    ) -> Result<()> {
        handle.dispatch(UiEnvelope {
            request_id: Some(id.to_string()),
            command: cmd,
        });
        let target = id.to_string();
        timeout(WAIT, async {
            loop {
                match self.rx.recv().await {
                    Some(HostPush::State { state }) => {
                        self.latest = Some(*state);
                    }
                    Some(HostPush::CommandResult {
                        request_id,
                        ok,
                        error,
                    }) if request_id == target => {
                        anyhow::ensure!(
                            ok,
                            "command {target} failed: {}",
                            error.unwrap_or_default()
                        );
                        return Ok(());
                    }
                    Some(_) => {}
                    None => anyhow::bail!("HostPush channel closed while waiting for {target}"),
                }
            }
        })
        .await?
    }

    async fn wait_state(
        &mut self,
        what: &str,
        pred: impl Fn(&LobbyHostState) -> bool,
    ) -> Result<LobbyHostState> {
        if let Some(s) = &self.latest
            && pred(s)
        {
            return Ok(s.clone());
        }
        timeout(WAIT, async {
            loop {
                match self.rx.recv().await {
                    Some(HostPush::State { state }) => {
                        self.latest = Some((*state).clone());
                        if pred(&state) {
                            return Ok(*state);
                        }
                    }
                    Some(_) => {}
                    None => anyhow::bail!("HostPush channel closed waiting for {what}"),
                }
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("timed out waiting for {what}: {:#?}", self.latest))?
    }
}

#[tokio::test]
async fn bridge_host_drives_pkce_login_unison_lobby_and_logout() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    // 1. Spin up real Unison chronista-hub-server in-process
    let db = connect_mem("chronista", "lobby-desktop-bridge-e2e").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations"),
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
        presence.clone(),
    )
    .await?;
    let unison_addr = hub_server.local_addr().to_string();

    // 2. Spin up mock OIDC token server
    let idp = Arc::new(MockIdp::default());
    let idp_app = Router::new()
        .route("/tenant/oauth/token", post(mock_token_endpoint))
        .with_state(Arc::clone(&idp));
    let idp_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/tenant/", idp_listener.local_addr()?);
    let idp_task = tokio::spawn(async move {
        let _ = axum::serve(idp_listener, idp_app).await;
    });

    // 3. Configure LobbyBridgeHost with isolated temp data_dir and callback_port = 0
    let data_dir = std::env::temp_dir().join(format!(
        "chronista-lobby-desktop-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let config = DesktopConfig {
        unison_endpoint: unison_addr,
        public_web_url: "https://hub.chronista.club".into(),
        oidc_issuer: issuer,
        oidc_audience: "https://hub.chronista.club".into(),
        oidc_client_id: "test-lobby-desktop".into(),
        callback_port: 0,
        data_dir: data_dir.clone(),
        trust_anchors: TrustAnchors::SkipVerification,
        login_timeout: Duration::from_secs(10),
        connect_timeout: Duration::from_secs(3),
        reconnect: ReconnectPolicy {
            initial: Duration::from_millis(50),
            max: Duration::from_millis(300),
            jitter: 0.1,
        },
        ..DesktopConfig::default()
    };
    let tokens_path = config.tokens_path();
    let cursors_path = config.cursors_path();
    let prefs_path = config.ui_prefs_path();

    let browser = Arc::new(MockBrowser {
        idp: Arc::clone(&idp),
        auto_complete: AtomicBool::new(false),
        opened: Mutex::new(Vec::new()),
    });

    let (bridge, rx) = LobbyBridgeHost::spawn(config.clone(), browser.clone()).await?;
    let mut drain = PushDrain::new(rx);

    // 4. Ready & SetTheme
    drain.send_cmd(&bridge, "r1", UiCommand::Ready).await?;
    let st = drain
        .wait_state("initial loggedOut", |s| {
            s.auth.status == AuthStatus::LoggedOut
        })
        .await?;
    assert_eq!(st.theme, "oldschool-dark");
    assert!(!st.features.fields);

    drain
        .send_cmd(
            &bridge,
            "r2",
            UiCommand::SetTheme {
                theme: "tale-system".into(),
            },
        )
        .await?;
    // `system` (OS 追従) is persisted as-is; the WebView resolves it to tale-light / tale-dark.
    let st = drain
        .wait_state("tale-system theme", |s| s.theme == "tale-system")
        .await?;
    assert_eq!(st.theme, "tale-system");
    assert_eq!(UiPrefs::load(&prefs_path).theme, "tale-system");

    // 5. StartLogin -> CancelLogin
    drain.send_cmd(&bridge, "r3", UiCommand::StartLogin).await?;
    drain
        .wait_state("loggingIn", |s| s.auth.status == AuthStatus::LoggingIn)
        .await?;
    drain
        .send_cmd(&bridge, "r4", UiCommand::CancelLogin)
        .await?;
    drain
        .wait_state("canceled back to loggedOut", |s| {
            s.auth.status == AuthStatus::LoggedOut
        })
        .await?;

    // 5b. Regression: CancelLogin while `/oauth/token` HTTP exchange is in-flight must NEVER write tokens.json
    idp.hold_token_exchange.store(true, Ordering::SeqCst);
    browser.auto_complete.store(true, Ordering::SeqCst);
    let entered_fut = idp.token_entered.notified();
    drain
        .send_cmd(&bridge, "r4b", UiCommand::StartLogin)
        .await?;
    timeout(WAIT, entered_fut).await?;
    drain
        .send_cmd(&bridge, "r4c", UiCommand::CancelLogin)
        .await?;
    idp.hold_token_exchange.store(false, Ordering::SeqCst);
    idp.release_token.notify_waiters();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !tokens_path.exists(),
        "CancelLogin during token exchange must not leave tokens.json on disk"
    );

    // 6. StartLogin -> mock browser callback -> automatic Unison LobbyEngine startup
    browser.auto_complete.store(true, Ordering::SeqCst);
    drain.send_cmd(&bridge, "r5", UiCommand::StartLogin).await?;
    let st = drain
        .wait_state("loggedIn & Unison Connected", |s| {
            s.auth.status == AuthStatus::LoggedIn
                && s.snapshot.connection == ConnectionStatus::Connected
                && s.snapshot.me.is_some()
        })
        .await?;
    assert!(tokens_path.is_file(), "tokens.json persisted after login");
    {
        let opened = browser.opened.lock().unwrap();
        let first_auth = opened
            .iter()
            .find(|u| u.contains("/authorize"))
            .expect("initial authorize URL opened");
        assert!(
            !first_auth.contains("prompt="),
            "initial login must not include prompt=login: {first_auth}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&tokens_path)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "tokens.json must be 0600");
    }
    let usr_id = st.snapshot.me.as_ref().unwrap().usr_id.clone();
    assert_eq!(st.snapshot.me.as_ref().unwrap().handle, None);

    // 7. OpenSettings & OpenFrontDoorWeb JSON IPC dispatch + canonical handle guard
    drain
        .send_cmd(&bridge, "r6", UiCommand::OpenSettings)
        .await?;
    assert!(
        browser
            .opened
            .lock()
            .unwrap()
            .iter()
            .any(|u| u == "https://hub.chronista.club/settings")
    );
    bridge.dispatch_json(r#"{"requestId":"r6b","cmd":"openFrontDoorWeb","handle":"@Mito"}"#);
    timeout(WAIT, async {
        loop {
            match drain.rx.recv().await {
                Some(HostPush::State { state }) => drain.latest = Some(*state),
                Some(HostPush::CommandResult {
                    request_id,
                    ok,
                    error,
                }) if request_id == "r6b" => {
                    anyhow::ensure!(ok, "openFrontDoorWeb failed: {}", error.unwrap_or_default());
                    return Ok::<(), anyhow::Error>(());
                }
                Some(_) => {}
                None => anyhow::bail!("HostPush closed waiting for r6b"),
            }
        }
    })
    .await??;
    assert!(
        browser
            .opened
            .lock()
            .unwrap()
            .iter()
            .any(|u| u == "https://hub.chronista.club/@mito"),
        "openFrontDoorWeb JSON IPC opens normalized /@mito front door URL"
    );
    let opened_count_before_bad = browser.opened.lock().unwrap().len();
    bridge.dispatch_json(r#"{"requestId":"r6c","cmd":"openFrontDoorWeb","handle":"../admin"}"#);
    timeout(WAIT, async {
        loop {
            match drain.rx.recv().await {
                Some(HostPush::State { state }) => drain.latest = Some(*state),
                Some(HostPush::CommandResult { request_id, ok, .. }) if request_id == "r6c" => {
                    anyhow::ensure!(!ok, "traversal handle must be rejected");
                    return Ok::<(), anyhow::Error>(());
                }
                Some(_) => {}
                None => anyhow::bail!("HostPush closed waiting for r6c"),
            }
        }
    })
    .await??;
    assert_eq!(
        browser.opened.lock().unwrap().len(),
        opened_count_before_bad,
        "rejected openFrontDoorWeb must not launch browser"
    );

    // 8. ClaimInitialHandle -> SetMyPresence -> CreateOrg -> CreateRoom
    drain
        .send_cmd(
            &bridge,
            "r7",
            UiCommand::ClaimInitialHandle {
                handle: "@mito".into(),
            },
        )
        .await?;
    let st = drain
        .wait_state("handle mito claimed", |s| {
            s.snapshot.me.as_ref().and_then(|m| m.handle.as_deref()) == Some("mito")
        })
        .await?;
    assert_eq!(st.snapshot.me.unwrap().handle.as_deref(), Some("mito"));

    drain
        .send_cmd(
            &bridge,
            "r8",
            UiCommand::SetMyPresence {
                status_text: Some("ロビーで作業中".into()),
                app: Some("lobby".into()),
                visibility: Visibility::Public,
                audience_groups: vec![],
                audience_users: vec![],
                audience_machines: vec![],
            },
        )
        .await?;
    drain
        .wait_state("own presence visible in humans roster", |s| {
            s.snapshot.humans.iter().any(|h| {
                h.id == usr_id && h.summary.status_text.as_deref() == Some("ロビーで作業中")
            })
        })
        .await?;

    drain
        .send_cmd(
            &bridge,
            "r9",
            UiCommand::CreateOrg {
                handle: "atelier-org".into(),
                display_name: Some("Atelier".into()),
            },
        )
        .await?;
    drain
        .wait_state("org created", |s| {
            s.snapshot.orgs.iter().any(|o| o.handle == "atelier-org")
        })
        .await?;

    // 8a. Org 管理カード: 招待すると招待中一覧に載り、取消すと詳細が取り直されて消える
    let bob = storage.ensure_user("auth0|bob-e2e").await?;
    storage.claim_handle(&bob.usr_id, "bob-e2e").await?;
    drain
        .send_cmd(
            &bridge,
            "r9a",
            UiCommand::InviteOrgMember {
                handle: "atelier-org".into(),
                user: "bob-e2e".into(),
                role: "member".into(),
            },
        )
        .await?;
    drain
        .wait_state("org detail lists pending invite", |s| {
            s.org_details
                .get("atelier-org")
                .is_some_and(|d| d.invites.iter().any(|i| i.invitee_user == bob.usr_id))
        })
        .await?;
    drain
        .send_cmd(
            &bridge,
            "r9b",
            UiCommand::CancelOrgInvite {
                handle: "atelier-org".into(),
                user: bob.usr_id.clone(),
            },
        )
        .await?;
    drain
        .wait_state("org detail refetched after cancel", |s| {
            s.org_details
                .get("atelier-org")
                .is_some_and(|d| d.invites.is_empty())
        })
        .await?;

    drain
        .send_cmd(
            &bridge,
            "r10",
            UiCommand::CreateRoom {
                name: "Main Room".into(),
                org: Some("atelier-org".into()),
            },
        )
        .await?;
    let st = drain
        .wait_state("room created", |s| {
            s.snapshot.rooms.iter().any(|r| r.name == "Main Room")
        })
        .await?;
    let room_id = st.snapshot.rooms[0].room_id.clone();

    // 8b. CreateField -> OpenFieldWeb -> DeleteField
    drain
        .send_cmd(
            &bridge,
            "r10b",
            UiCommand::CreateField {
                handle: Some("atelier-org".into()),
                slug: "party2027".into(),
                title: "Atelier Floor".into(),
                description: Some("Desktop stage".into()),
                visibility: Visibility::Public,
                room_id: Some(room_id.clone()),
            },
        )
        .await?;
    let st = drain
        .wait_state("field created in snapshot.field_records", |s| {
            s.snapshot
                .field_records
                .iter()
                .any(|f| f.canonical_address == "@atelier-org~party2027")
        })
        .await?;
    let field_id = st
        .snapshot
        .field_records
        .iter()
        .find(|f| f.canonical_address == "@atelier-org~party2027")
        .unwrap()
        .field_id
        .clone();
    drain
        .send_cmd(
            &bridge,
            "r10c",
            UiCommand::OpenFieldWeb {
                canonical_address: "@atelier-org~party2027".into(),
            },
        )
        .await?;
    assert!(
        browser
            .opened
            .lock()
            .unwrap()
            .iter()
            .any(|u| u == "https://hub.chronista.club/@atelier-org~party2027")
    );
    drain
        .send_cmd(
            &bridge,
            "r10d",
            UiCommand::DeleteField {
                field: field_id.clone(),
            },
        )
        .await?;
    drain
        .wait_state("field deleted from snapshot.field_records", |s| {
            s.snapshot
                .field_records
                .iter()
                .all(|f| f.field_id != field_id)
        })
        .await?;

    // 9. SelectRoom -> SendMessage (with target) -> MarkRead
    drain
        .send_cmd(
            &bridge,
            "r11",
            UiCommand::SelectRoom {
                room_id: Some(room_id.clone()),
            },
        )
        .await?;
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

    drain
        .send_cmd(
            &bridge,
            "r12",
            UiCommand::SendMessage {
                room_id: room_id.clone(),
                body: "おはよう".into(),
                target: Some("agent@machine".into()),
            },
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
    assert_eq!(delivered.body.as_deref(), Some("おはよう"));
    assert_eq!(delivered.target.as_deref(), Some("agent@machine"));
    let seq = delivered.seq;

    drain
        .send_cmd(
            &bridge,
            "r13",
            UiCommand::MarkRead {
                room_id: room_id.clone(),
                seq,
            },
        )
        .await?;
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

    // 9b. Regression: FIFO command queue & stale MarkRead.room_id guard across room switch
    drain
        .send_cmd(
            &bridge,
            "r13b",
            UiCommand::CreateRoom {
                name: "Second Room".into(),
                org: Some("atelier-org".into()),
            },
        )
        .await?;
    let st = drain
        .wait_state("second room created", |s| {
            s.snapshot.rooms.iter().any(|r| r.name == "Second Room")
        })
        .await?;
    let second_room_id = st
        .snapshot
        .rooms
        .iter()
        .find(|r| r.name == "Second Room")
        .unwrap()
        .room_id
        .clone();
    drain
        .send_cmd(
            &bridge,
            "r13c",
            UiCommand::SendMessage {
                room_id: second_room_id.clone(),
                body: "second room message".into(),
                target: None,
            },
        )
        .await?;
    // Pipeline SelectRoom(second_room_id) + stale MarkRead(room_id, 1) back-to-back without awaiting between them
    bridge.dispatch(UiEnvelope {
        request_id: Some("r13d".into()),
        command: UiCommand::SelectRoom {
            room_id: Some(second_room_id.clone()),
        },
    });
    drain
        .send_cmd(
            &bridge,
            "r13e",
            UiCommand::MarkRead {
                room_id: room_id.clone(),
                seq: 1,
            },
        )
        .await?;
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
        "stale MarkRead for first room must not advance second room's cursor"
    );

    // 9c. Saved-token restoration & revoked refresh token demotion without blocking spawn()
    bridge.shutdown().await;
    assert!(tokens_path.is_file(), "shutdown keeps tokens.json");
    let (bridge_restored, rx_restored) =
        LobbyBridgeHost::spawn(config.clone(), browser.clone()).await?;
    let mut drain_restored = PushDrain::new(rx_restored);
    drain_restored
        .wait_state("restored session reconnects on Unison", |s| {
            s.auth.status == AuthStatus::LoggedIn
                && s.snapshot.connection == ConnectionStatus::Connected
                && s.snapshot.me.as_ref().and_then(|m| m.handle.as_deref()) == Some("mito")
        })
        .await?;

    // Logout from the restored instance
    drain_restored
        .send_cmd(&bridge_restored, "r14", UiCommand::Logout)
        .await?;
    let st = drain_restored
        .wait_state("loggedOut after logout", |s| {
            s.auth.status == AuthStatus::LoggedOut
        })
        .await?;
    assert!(st.snapshot.me.is_none());
    assert!(!tokens_path.exists(), "tokens.json removed on logout");
    // After explicit logout, the next StartLogin must pass prompt=login to allow switching accounts.
    let opened_before_relogin = browser.opened.lock().unwrap().len();
    browser.auto_complete.store(false, Ordering::SeqCst);
    drain_restored
        .send_cmd(&bridge_restored, "r14b", UiCommand::StartLogin)
        .await?;
    {
        let opened = browser.opened.lock().unwrap();
        let relogin_url = opened
            .get(opened_before_relogin)
            .expect("re-login authorize URL opened");
        assert!(
            reqwest::Url::parse(relogin_url)?
                .query_pairs()
                .any(|(k, v)| k == "prompt" && v == "login"),
            "authorize_url after explicit logout must contain prompt=login: {relogin_url}"
        );
    }
    drain_restored
        .send_cmd(&bridge_restored, "r14c", UiCommand::CancelLogin)
        .await?;
    bridge_restored.shutdown().await;

    // Write an expired token with a revoked refresh token; spawn() returns immediately and demotes to LoggedOut
    FileTokenStore::new(&tokens_path).save(&TokenSet {
        access_token: user_jwt("alice-desktop-sub"),
        refresh_token: Some("revoked-refresh".into()),
        id_token: None,
        token_type: "Bearer".into(),
        scope: None,
        expires_at: Some(1),
    })?;
    let (bridge_revoked, rx_revoked) = LobbyBridgeHost::spawn(config, browser).await?;
    let mut drain_revoked = PushDrain::new(rx_revoked);
    drain_revoked
        .wait_state("revoked saved token demotes to LoggedOut", |s| {
            s.auth.status == AuthStatus::LoggedOut && s.auth.error.is_some()
        })
        .await?;
    assert!(
        !tokens_path.exists(),
        "revoked saved token cleared from disk"
    );
    bridge_revoked.shutdown().await;

    idp_task.abort();
    hub_server.shutdown().await?;
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}
