//! OS-independent Host <-> WebView IPC bridge (`LobbyBridgeHost`).
//!
//! Compiled and tested on macOS, Windows, and Linux CI. Drives `Authenticator` (PKCE S256
//! loopback login + 0600 `FileTokenStore`) and `LobbyEngine` (Unison QUIC + `FileCursorStore`),
//! exposing the exact JSON `UiEnvelope` / `HostPush` contract consumed by `<LobbySurface />`.

use std::collections::BTreeMap;
use std::process::Command as ProcessCommand;
use std::sync::Arc;
use std::time::Duration;

use chronista_hub_lobby_core::auth::{
    AuthError, Authenticator, FileTokenStore, LoopbackCallback, MemoryTokenStore, OidcConfig,
    RevocableTokenStore, TokenSet, TokenStore,
};
use chronista_hub_lobby_core::cursor::{CursorStore, FileCursorStore};
use chronista_hub_lobby_core::presence::{FilePresencePrefStore, PresencePrefStore};
use chronista_hub_lobby_core::{
    Audience, CreateFieldRequest, HumanSummary, LobbyConfig, LobbyEngine, LobbyEvent,
    LobbySnapshot, OrganizationDetail, RoomDetail, Visibility,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::config::{DesktopConfig, UiPrefs, normalize_theme};

/// Validates an external URL before passing it to any OS browser launcher.
///
/// Only permits:
/// - `https://<non-empty-host>...`
/// - `http://127.0.0.1...`, `http://localhost...`, or `http://[::1]...` (local development / test IdP)
///
/// Rejects `file:`, `javascript:`, `data:`, custom schemes, remote `http:`, and control characters.
pub fn validate_browser_url(raw: &str) -> Result<Url, String> {
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("rejected browser URL containing control characters or empty string".into());
    }
    let url = Url::parse(raw).map_err(|e| format!("invalid URL: {e}"))?;
    match url.scheme() {
        "https" => {
            if url.host_str().is_none_or(|h| h.is_empty()) {
                return Err("https URL is missing host".into());
            }
            Ok(url)
        }
        "http" => match url.host_str() {
            Some("127.0.0.1" | "localhost" | "[::1]") => Ok(url),
            other => Err(format!(
                "refusing to open non-loopback http URL (host: {})",
                other.unwrap_or("<none>")
            )),
        },
        scheme => Err(format!(
            "refusing to open disallowed URL scheme '{scheme}:'"
        )),
    }
}

pub trait BrowserOpener: Send + Sync {
    fn open_validated(&self, url: &Url) -> Result<(), String>;
}

pub fn open_external_url(opener: &dyn BrowserOpener, raw: &str) -> Result<Url, String> {
    let url = validate_browser_url(raw)?;
    opener.open_validated(&url)?;
    Ok(url)
}

pub fn validate_canonical_field_address(raw: &str) -> Result<&str, String> {
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\\'))
    {
        return Err("invalid field canonical address".into());
    }
    let Some(rest) = raw.strip_prefix('@') else {
        return Err("field canonical address must start with '@'".into());
    };
    let Some((handle, slug)) = rest.split_once('~') else {
        return Err("field canonical address must contain '~'".into());
    };
    let valid_seg = |s: &str| {
        (1..=63).contains(&s.len())
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !valid_seg(handle) || !valid_seg(slug) {
        return Err("invalid handle or slug in field canonical address".into());
    }
    Ok(raw)
}

pub fn open_field_venue_url(
    opener: &dyn BrowserOpener,
    public_web_url: &str,
    canonical_address: &str,
) -> Result<Url, String> {
    let addr = validate_canonical_field_address(canonical_address)?;
    let url = format!("{}/{}", public_web_url.trim_end_matches('/'), addr);
    open_external_url(opener, &url)
}

pub fn validate_canonical_user_handle(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim_ascii();
    if trimmed.is_empty()
        || !trimmed.is_ascii()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\\'))
    {
        return Err("invalid user handle".into());
    }
    let clean = trimmed
        .strip_prefix('@')
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let mut bytes = clean.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !first_ok || !rest_ok || clean.len() > 31 {
        return Err("invalid user handle".into());
    }
    Ok(clean)
}

pub fn open_front_door_url(
    opener: &dyn BrowserOpener,
    public_web_url: &str,
    handle: &str,
) -> Result<Url, String> {
    let clean = validate_canonical_user_handle(handle)?;
    let url = format!("{}/@{}", public_web_url.trim_end_matches('/'), clean);
    open_external_url(opener, &url)
}

#[derive(Debug, Default)]
pub struct SystemBrowserOpener;

impl BrowserOpener for SystemBrowserOpener {
    fn open_validated(&self, url: &Url) -> Result<(), String> {
        let s = url.as_str();
        #[cfg(target_os = "macos")]
        let spawn = ProcessCommand::new("/usr/bin/open").arg(s).spawn();

        // Avoid `cmd.exe /c start` so `&` in OAuth query strings is never parsed as a shell operator.
        #[cfg(target_os = "windows")]
        let spawn = ProcessCommand::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", s])
            .spawn();

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let spawn = ProcessCommand::new("xdg-open").arg(s).spawn();

        spawn
            .map(|_| ())
            .map_err(|e| format!("failed to launch system browser: {e}"))
    }
}

/// Serializes a `HostPush` envelope into a JavaScript expression safe for `webview.evaluate_script`.
pub fn encode_host_push_script(push: &HostPush) -> Result<String, serde_json::Error> {
    let raw = serde_json::to_string(push)?;
    let safe = raw
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace("</", "<\\/");
    Ok(format!(
        "window.__LOBBY_PUSH__&&window.__LOBBY_PUSH__({safe});"
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthStatus {
    LoggedOut,
    LoggingIn,
    LoggedIn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthView {
    pub status: AuthStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubInfo {
    pub unison_endpoint: String,
    pub public_web_url: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomProgress {
    pub last_seq: u64,
    pub read_seq: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyFeatures {
    pub fields: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyHostState {
    pub auth: AuthView,
    pub hub: HubInfo,
    #[serde(default)]
    pub features: LobbyFeatures,
    pub theme: String,
    pub snapshot: LobbySnapshot,
    pub active_room_detail: Option<RoomDetail>,
    pub org_details: BTreeMap<String, OrganizationDetail>,
    pub room_progress: BTreeMap<String, RoomProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HostPush {
    State {
        state: Box<LobbyHostState>,
    },
    Event {
        event: LobbyEvent,
    },
    #[serde(rename_all = "camelCase")]
    CommandResult {
        request_id: String,
        ok: bool,
        error: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEnvelope {
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(flatten)]
    pub command: UiCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum UiCommand {
    Ready,
    SetTheme {
        theme: String,
    },
    StartLogin,
    CancelLogin,
    Logout,
    OpenSettings,
    Refresh,
    ClaimInitialHandle {
        handle: String,
    },
    AcceptTerms {
        #[serde(default)]
        version: Option<String>,
    },
    BlockUser {
        user: String,
    },
    UnblockUser {
        user: String,
    },
    #[serde(rename_all = "camelCase")]
    ReportMessage {
        room_id: String,
        msg_id: String,
        reason: chronista_hub_lobby_core::ReportReason,
        #[serde(default)]
        detail: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ReportUser {
        user: String,
        reason: chronista_hub_lobby_core::ReportReason,
        #[serde(default)]
        detail: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    UpdateDisplayName {
        display_name: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetMyPresence {
        status_text: Option<String>,
        app: Option<String>,
        visibility: Visibility,
        #[serde(default)]
        audience_groups: Vec<String>,
        #[serde(default)]
        audience_users: Vec<String>,
        #[serde(default)]
        audience_machines: Vec<String>,
    },
    ClearMyPresence,
    #[serde(rename_all = "camelCase")]
    CreateOrg {
        handle: String,
        display_name: Option<String>,
    },
    GetOrgDetail {
        handle: String,
    },
    InviteOrgMember {
        handle: String,
        user: String,
        role: String,
    },
    AcceptOrgInvite {
        handle: String,
    },
    CancelOrgInvite {
        handle: String,
        user: String,
    },
    RemoveOrgMember {
        handle: String,
        user: String,
    },
    CreateRoom {
        name: String,
        org: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    GetRoomDetail {
        room_id: String,
    },
    #[serde(rename_all = "camelCase")]
    InviteRoomMember {
        room_id: String,
        user: String,
    },
    #[serde(rename_all = "camelCase")]
    AcceptRoomInvite {
        room_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CancelRoomInvite {
        room_id: String,
        user: String,
    },
    #[serde(rename_all = "camelCase")]
    RemoveRoomMember {
        room_id: String,
        user: String,
    },
    #[serde(rename_all = "camelCase")]
    AddMachine {
        room_id: String,
        node_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RemoveMachine {
        room_id: String,
        node_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SelectRoom {
        room_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    MarkRead {
        room_id: String,
        seq: u64,
    },
    #[serde(rename_all = "camelCase")]
    SendMessage {
        room_id: String,
        body: String,
        target: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteMessage {
        room_id: String,
        msg_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateField {
        handle: Option<String>,
        #[serde(default)]
        slug: String,
        title: String,
        description: Option<String>,
        visibility: Visibility,
        room_id: Option<String>,
    },
    DeleteField {
        field: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenFieldWeb {
        canonical_address: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenFrontDoorWeb {
        handle: String,
    },
    OpenExternal {
        url: String,
    },
    Console {
        level: String,
        msg: String,
    },
}

struct QueuedRpc {
    request_id: Option<String>,
    command: UiCommand,
}

enum ActorMsg {
    Ui(UiEnvelope),
    InvalidUiJson {
        error: String,
    },
    LoginFinished {
        attempt_id: u64,
        oidc: OidcConfig,
        result: Result<TokenSet, AuthError>,
    },
    SnapshotChanged {
        generation: u64,
        snapshot: Box<LobbySnapshot>,
    },
    EngineEvent {
        generation: u64,
        event: LobbyEvent,
    },
    RoomDetailFetched {
        generation: u64,
        room_id: String,
        detail: Option<RoomDetail>,
    },
    OrgDetailFetched {
        generation: u64,
        handle: String,
        detail: OrganizationDetail,
    },
    RpcDone {
        generation: u64,
        request_id: Option<String>,
        result: Result<(), String>,
    },
    Shutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct LobbyBridgeHandle {
    tx: mpsc::UnboundedSender<ActorMsg>,
    #[cfg(test)]
    last_authenticator: Arc<std::sync::Mutex<Option<Arc<Authenticator>>>>,
}

impl LobbyBridgeHandle {
    pub fn dispatch(&self, envelope: UiEnvelope) {
        let _ = self.tx.send(ActorMsg::Ui(envelope));
    }

    pub fn dispatch_json(&self, raw: &str) {
        match serde_json::from_str::<UiEnvelope>(raw) {
            Ok(env) => self.dispatch(env),
            Err(e) => {
                let _ = self.tx.send(ActorMsg::InvalidUiJson {
                    error: format!("invalid UI command JSON: {e}"),
                });
            }
        }
    }

    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(ActorMsg::Shutdown(tx)).is_ok() {
            let _ = rx.await;
        }
    }

    #[cfg(test)]
    fn last_authenticator(&self) -> Option<Arc<Authenticator>> {
        self.last_authenticator
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

struct ActiveLogin {
    attempt_id: u64,
    cancel_tx: Option<oneshot::Sender<()>>,
    abort: AbortHandle,
}

impl ActiveLogin {
    fn cancel(mut self) {
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
        self.abort.abort();
    }
}

const ENGINE_STOP_TIMEOUT: Duration = Duration::from_secs(2);
const REFRESH_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EngineStopMode {
    Logout,
    AuthInvalidated,
    GracefulShutdown,
}

struct ActiveEngine {
    generation: u64,
    token_gate: Arc<RevocableTokenStore>,
    authenticator: Arc<Authenticator>,
    engine: Arc<LobbyEngine>,
    cmd_tx: Option<mpsc::UnboundedSender<QueuedRpc>>,
    stop_tx: tokio::sync::watch::Sender<bool>,
    worker: tokio::task::JoinHandle<()>,
    watchers: Vec<AbortHandle>,
}

impl ActiveEngine {
    async fn stop(mut self, mode: EngineStopMode) {
        if matches!(
            mode,
            EngineStopMode::Logout | EngineStopMode::AuthInvalidated
        ) {
            self.token_gate.revoke();
        }
        for w in self.watchers {
            w.abort();
        }
        // Close the command queue and cancel any in-flight RPC so pending requestIds settle cleanly.
        self.cmd_tx.take();
        let _ = self.stop_tx.send(true);
        let _ = tokio::time::timeout(Duration::from_millis(250), self.worker).await;

        if matches!(mode, EngineStopMode::Logout) {
            let _ = tokio::time::timeout(
                ENGINE_STOP_TIMEOUT,
                self.engine.leave_my_presence_for_logout(),
            )
            .await;
        }
        let _ = tokio::time::timeout(ENGINE_STOP_TIMEOUT, self.engine.shutdown()).await;
        if matches!(mode, EngineStopMode::GracefulShutdown) {
            let _ = tokio::time::timeout(
                REFRESH_SHUTDOWN_TIMEOUT,
                self.authenticator.wait_for_in_flight_refresh(),
            )
            .await;
        }
    }
}

pub struct LobbyBridgeHost {
    config: DesktopConfig,
    browser: Arc<dyn BrowserOpener>,
    token_store: Arc<FileTokenStore>,
    cursors: Arc<FileCursorStore>,
    presence_prefs: Arc<FilePresencePrefStore>,
    out_tx: mpsc::UnboundedSender<HostPush>,
    self_tx: mpsc::UnboundedSender<ActorMsg>,
    rx: mpsc::UnboundedReceiver<ActorMsg>,
    state: LobbyHostState,
    login_seq: u64,
    active_login: Option<ActiveLogin>,
    force_login_prompt: bool,
    engine_gen: u64,
    active_engine: Option<ActiveEngine>,
    #[cfg(test)]
    last_authenticator: Arc<std::sync::Mutex<Option<Arc<Authenticator>>>>,
}

impl LobbyBridgeHost {
    /// Spawns the `LobbyBridgeHost` actor on the active Tokio runtime.
    /// If saved OIDC tokens exist on disk, automatically restores the session and starts `LobbyEngine`.
    pub async fn spawn(
        config: DesktopConfig,
        browser: Arc<dyn BrowserOpener>,
    ) -> anyhow::Result<(LobbyBridgeHandle, mpsc::UnboundedReceiver<HostPush>)> {
        std::fs::create_dir_all(&config.data_dir)?;
        let prefs = UiPrefs::load(&config.ui_prefs_path());
        let token_store = Arc::new(FileTokenStore::new(config.tokens_path()));
        let cursors = Arc::new(FileCursorStore::open_recovering(config.cursors_path())?);
        let presence_prefs = Arc::new(FilePresencePrefStore::open_recovering(
            config.presence_prefs_path(),
        )?);

        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (self_tx, rx) = mpsc::unbounded_channel();

        let state = LobbyHostState {
            auth: AuthView {
                status: AuthStatus::LoggedOut,
                error: None,
            },
            hub: HubInfo {
                unison_endpoint: config.unison_endpoint.clone(),
                public_web_url: config.public_web_url.clone(),
            },
            features: LobbyFeatures {
                fields: config.fields_ui_enabled,
            },
            theme: prefs.theme,
            snapshot: LobbySnapshot::default(),
            active_room_detail: None,
            org_details: BTreeMap::new(),
            room_progress: BTreeMap::new(),
        };

        #[cfg(test)]
        let last_authenticator = Arc::new(std::sync::Mutex::new(None));
        #[cfg(test)]
        let last_auth_for_host = Arc::clone(&last_authenticator);
        let mut host = Self {
            config,
            browser,
            token_store,
            cursors,
            presence_prefs,
            out_tx,
            self_tx: self_tx.clone(),
            rx,
            state,
            login_seq: 0,
            active_login: None,
            force_login_prompt: false,
            engine_gen: 0,
            active_engine: None,
            #[cfg(test)]
            last_authenticator: last_auth_for_host,
        };

        host.restore_saved_session();
        tokio::spawn(host.run());

        Ok((
            LobbyBridgeHandle {
                tx: self_tx,
                #[cfg(test)]
                last_authenticator,
            },
            out_rx,
        ))
    }

    fn restore_saved_session(&mut self) {
        let has_saved = match self.token_store.load() {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(error = %e, "failed to read saved tokens.json");
                false
            }
        };
        if !has_saved {
            return;
        }
        // Start LobbyEngine immediately without blocking window startup on network HTTP;
        // LobbyEngine refreshes in the background and emits AuthenticationFailed if revoked.
        let redirect = format!("http://127.0.0.1:{}/callback", self.config.callback_port);
        let oidc = self.config.oidc_config(redirect);
        self.start_engine_with_oidc(oidc);
    }

    fn start_engine_with_oidc(&mut self, oidc: OidcConfig) {
        self.engine_gen = self.engine_gen.saturating_add(1);
        let generation = self.engine_gen;
        let token_gate = Arc::new(RevocableTokenStore::new(Arc::clone(&self.token_store)));
        let authenticator = Arc::new(Authenticator::new(
            oidc,
            Arc::clone(&token_gate) as Arc<dyn TokenStore>,
        ));

        let lobby_cfg = LobbyConfig::new(
            self.config.unison_endpoint.clone(),
            Arc::clone(&authenticator)
                as Arc<dyn chronista_hub_lobby_core::auth::AccessTokenSource>,
        )
        .with_trust(self.config.trust_anchors.clone())
        .with_cursors(Arc::clone(&self.cursors) as Arc<dyn CursorStore>)
        .with_presence_prefs(Arc::clone(&self.presence_prefs) as Arc<dyn PresencePrefStore>)
        .with_auto_default_presence(true)
        .with_connect_timeout(self.config.connect_timeout)
        .with_reconnect(self.config.reconnect);

        let engine = Arc::new(LobbyEngine::start(lobby_cfg));
        let initial_snapshot = engine.snapshot();

        let mut snap_rx = engine.subscribe();
        let snap_tx = self.self_tx.clone();
        let snap_task = tokio::spawn(async move {
            while snap_rx.changed().await.is_ok() {
                let s = snap_rx.borrow().clone();
                if snap_tx
                    .send(ActorMsg::SnapshotChanged {
                        generation,
                        snapshot: Box::new(s),
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut ev_rx = engine.events();
        let ev_tx = self.self_tx.clone();
        let ev_task = tokio::spawn(async move {
            loop {
                match ev_rx.recv().await {
                    Ok(event) => {
                        if ev_tx
                            .send(ActorMsg::EngineEvent { generation, event })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        // Single FIFO command worker per engine generation prevents SelectRoom / MarkRead reordering.
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<QueuedRpc>();
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let worker_engine = Arc::clone(&engine);
        let worker_actor_tx = self.self_tx.clone();
        let worker_out_tx = self.out_tx.clone();
        let worker = tokio::spawn(async move {
            let cancel_reply = |out: &mpsc::UnboundedSender<HostPush>, req_id: Option<String>| {
                if let Some(request_id) = req_id {
                    let _ = out.send(HostPush::CommandResult {
                        request_id,
                        ok: false,
                        error: None,
                    });
                }
            };

            while let Some(item) = cmd_rx.recv().await {
                if *stop_rx.borrow() {
                    cancel_reply(&worker_out_tx, item.request_id);
                    continue;
                }
                let fut = execute_engine_command(
                    &worker_engine,
                    generation,
                    &worker_actor_tx,
                    item.command,
                );
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => {
                        cancel_reply(&worker_out_tx, item.request_id);
                    }
                    result = fut => {
                        if *stop_rx.borrow() {
                            cancel_reply(&worker_out_tx, item.request_id);
                        } else if let Err(mpsc::error::SendError(ActorMsg::RpcDone {
                            request_id,
                            ..
                        })) = worker_actor_tx.send(ActorMsg::RpcDone {
                            generation,
                            request_id: item.request_id,
                            result,
                        }) {
                            cancel_reply(&worker_out_tx, request_id);
                        }
                    }
                }
            }
        });

        #[cfg(test)]
        {
            *self
                .last_authenticator
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = Some(Arc::clone(&authenticator));
        }

        self.active_engine = Some(ActiveEngine {
            generation,
            token_gate,
            authenticator,
            engine,
            cmd_tx: Some(cmd_tx),
            stop_tx,
            worker,
            watchers: vec![snap_task.abort_handle(), ev_task.abort_handle()],
        });

        self.state.auth = AuthView {
            status: AuthStatus::LoggedIn,
            error: None,
        };
        self.apply_snapshot(initial_snapshot);
        self.push_state();
    }

    fn apply_snapshot(&mut self, snapshot: LobbySnapshot) {
        let usr_id = snapshot.me.as_ref().map(|m| m.usr_id.clone());
        let valid_rooms: std::collections::BTreeSet<String> =
            snapshot.rooms.iter().map(|r| r.room_id.clone()).collect();
        self.state
            .room_progress
            .retain(|room_id, _| valid_rooms.contains(room_id));
        // 抜けた・外された Org の詳細（メンバー・招待中）を残さない（FFI と同じ）。
        self.state
            .org_details
            .retain(|h, _| snapshot.orgs.iter().any(|o| &o.handle == h));

        if let Some(usr) = &usr_id {
            for room in &snapshot.rooms {
                let persisted_read = self
                    .cursors
                    .get(usr, &room.room_id)
                    .ok()
                    .flatten()
                    .unwrap_or(0);
                let entry = self
                    .state
                    .room_progress
                    .entry(room.room_id.clone())
                    .or_default();
                entry.read_seq = entry.read_seq.max(persisted_read);
                entry.last_seq = entry.last_seq.max(entry.read_seq);
            }
        }

        if let Some(active) = &snapshot.active_room {
            self.state.room_progress.insert(
                active.room_id.clone(),
                RoomProgress {
                    last_seq: active.last_seq,
                    read_seq: active.read_seq,
                },
            );
            if self
                .state
                .active_room_detail
                .as_ref()
                .is_some_and(|d| d.room.room_id != active.room_id)
            {
                self.state.active_room_detail = None;
            }
        } else {
            self.state.active_room_detail = None;
        }

        self.state.snapshot = snapshot;
    }

    fn push_state(&self) {
        let _ = self.out_tx.send(HostPush::State {
            state: Box::new(self.state.clone()),
        });
    }

    fn push_event(&self, event: LobbyEvent) {
        let _ = self.out_tx.send(HostPush::Event { event });
    }

    fn reply(&self, request_id: Option<String>, result: Result<(), String>) {
        if let Some(request_id) = request_id {
            let (ok, error) = match result {
                Ok(()) => (true, None),
                Err(e) => (false, Some(e)),
            };
            let _ = self.out_tx.send(HostPush::CommandResult {
                request_id,
                ok,
                error,
            });
        }
    }

    fn reply_silent_cancel(&self, request_id: Option<String>) {
        if let Some(request_id) = request_id {
            let _ = self.out_tx.send(HostPush::CommandResult {
                request_id,
                ok: false,
                error: None,
            });
        }
    }

    async fn run(mut self) {
        while let Some(msg) = self.rx.recv().await {
            match msg {
                ActorMsg::Ui(env) => self.on_ui_command(env).await,
                ActorMsg::InvalidUiJson { error } => {
                    tracing::warn!(target: "lobby_ipc", "{error}");
                    self.push_event(LobbyEvent::Error { message: error });
                }
                ActorMsg::LoginFinished {
                    attempt_id,
                    oidc,
                    result,
                } => {
                    if self
                        .active_login
                        .as_ref()
                        .is_none_or(|a| a.attempt_id != attempt_id)
                    {
                        continue;
                    }
                    self.active_login = None;
                    match result {
                        Ok(tokens) => match self.token_store.save(&tokens) {
                            Ok(()) => {
                                self.force_login_prompt = false;
                                self.start_engine_with_oidc(oidc);
                            }
                            Err(e) => {
                                self.state.auth = AuthView {
                                    status: AuthStatus::LoggedOut,
                                    error: Some(e.to_string()),
                                };
                                self.push_state();
                            }
                        },
                        Err(e) => {
                            self.state.auth = AuthView {
                                status: AuthStatus::LoggedOut,
                                error: Some(e.to_string()),
                            };
                            self.push_state();
                        }
                    }
                }
                ActorMsg::SnapshotChanged {
                    generation,
                    snapshot,
                } => {
                    if self
                        .active_engine
                        .as_ref()
                        .is_some_and(|e| e.generation == generation)
                    {
                        self.apply_snapshot(*snapshot);
                        self.push_state();
                    }
                }
                ActorMsg::EngineEvent { generation, event } => {
                    if self
                        .active_engine
                        .as_ref()
                        .is_none_or(|e| e.generation != generation)
                    {
                        continue;
                    }
                    self.on_engine_event(event).await;
                }
                ActorMsg::RoomDetailFetched {
                    generation,
                    room_id,
                    detail,
                } => {
                    if self
                        .active_engine
                        .as_ref()
                        .is_some_and(|e| e.generation == generation)
                        && self
                            .state
                            .snapshot
                            .active_room
                            .as_ref()
                            .is_some_and(|a| a.room_id == room_id)
                    {
                        self.state.active_room_detail = detail;
                        self.push_state();
                    }
                }
                ActorMsg::OrgDetailFetched {
                    generation,
                    handle,
                    detail,
                } => {
                    if self
                        .active_engine
                        .as_ref()
                        .is_some_and(|e| e.generation == generation)
                        && self.state.snapshot.orgs.iter().any(|o| o.handle == handle)
                    {
                        self.state.org_details.insert(handle, detail);
                        self.push_state();
                    }
                }
                ActorMsg::RpcDone {
                    generation,
                    request_id,
                    result,
                } => {
                    if self
                        .active_engine
                        .as_ref()
                        .is_some_and(|e| e.generation == generation)
                    {
                        self.reply(request_id, result);
                    } else {
                        self.reply_silent_cancel(request_id);
                    }
                }
                ActorMsg::Shutdown(done) => {
                    if let Some(login) = self.active_login.take() {
                        login.cancel();
                    }
                    if let Some(active) = self.active_engine.take() {
                        active.stop(EngineStopMode::GracefulShutdown).await;
                    }
                    let _ = done.send(());
                    return;
                }
            }
        }
    }

    async fn on_engine_event(&mut self, event: LobbyEvent) {
        match event {
            LobbyEvent::RoomRevoked { room_id } => {
                if self
                    .state
                    .active_room_detail
                    .as_ref()
                    .is_some_and(|d| d.room.room_id == room_id)
                {
                    self.state.active_room_detail = None;
                }
                self.state.room_progress.remove(&room_id);
                self.push_state();
                self.push_event(LobbyEvent::RoomRevoked { room_id });
            }
            LobbyEvent::AuthenticationFailed {
                message,
                login_required,
            } => {
                if login_required {
                    if let Some(active) = self.active_engine.take() {
                        active.stop(EngineStopMode::AuthInvalidated).await;
                    }
                    let _ = self.token_store.clear();
                    self.state.auth = AuthView {
                        status: AuthStatus::LoggedOut,
                        error: Some(message),
                    };
                    self.state.snapshot = LobbySnapshot::default();
                    self.state.active_room_detail = None;
                    self.state.org_details.clear();
                    self.state.room_progress.clear();
                    self.push_state();
                } else {
                    self.push_event(LobbyEvent::AuthenticationFailed {
                        message,
                        login_required: false,
                    });
                }
            }
            LobbyEvent::MessageReceived { room_id, message } => {
                let entry = self.state.room_progress.entry(room_id.clone()).or_default();
                entry.last_seq = entry.last_seq.max(message.seq);
                self.push_event(LobbyEvent::MessageReceived { room_id, message });
            }
            other => {
                self.push_event(other);
            }
        }
    }

    async fn on_ui_command(&mut self, env: UiEnvelope) {
        let req_id = env.request_id;
        match env.command {
            UiCommand::Ready => {
                self.push_state();
                self.reply(req_id, Ok(()));
            }
            UiCommand::Console { level, msg } => {
                if level == "error" {
                    tracing::warn!(target: "webview", "{msg}");
                } else {
                    tracing::debug!(target: "webview", "[{level}] {msg}");
                }
                self.reply(req_id, Ok(()));
            }
            UiCommand::SetTheme { theme } => {
                let normalized = normalize_theme(&theme).to_string();
                self.state.theme = normalized.clone();
                let res = UiPrefs { theme: normalized }
                    .save(&self.config.ui_prefs_path())
                    .map_err(|e| e.to_string());
                self.push_state();
                self.reply(req_id, res);
            }
            UiCommand::OpenSettings => {
                let url = self.config.settings_url();
                let res = open_external_url(&*self.browser, &url).map(|_| ());
                self.reply(req_id, res);
            }
            UiCommand::OpenFieldWeb { canonical_address } => {
                let res = open_field_venue_url(
                    &*self.browser,
                    &self.config.public_web_url,
                    &canonical_address,
                )
                .map(|_| ());
                self.reply(req_id, res);
            }
            UiCommand::OpenFrontDoorWeb { handle } => {
                let res = open_front_door_url(&*self.browser, &self.config.public_web_url, &handle)
                    .map(|_| ());
                self.reply(req_id, res);
            }
            UiCommand::OpenExternal { url } => {
                let res = open_external_url(&*self.browser, &url).map(|_| ());
                self.reply(req_id, res);
            }
            UiCommand::StartLogin => {
                let res = self.begin_pkce_login().await;
                self.reply(req_id, res);
            }
            UiCommand::CancelLogin => {
                if let Some(login) = self.active_login.take() {
                    login.cancel();
                }
                if self.state.auth.status == AuthStatus::LoggingIn {
                    self.state.auth = AuthView {
                        status: AuthStatus::LoggedOut,
                        error: None,
                    };
                    self.push_state();
                }
                self.reply(req_id, Ok(()));
            }
            UiCommand::Logout => {
                if let Some(login) = self.active_login.take() {
                    login.cancel();
                }
                if let Some(active) = self.active_engine.take() {
                    active.stop(EngineStopMode::Logout).await;
                }
                self.force_login_prompt = true;
                let clear_res = self.token_store.clear().map_err(|e| e.to_string());
                self.state.auth = AuthView {
                    status: AuthStatus::LoggedOut,
                    error: None,
                };
                self.state.snapshot = LobbySnapshot::default();
                self.state.active_room_detail = None;
                self.state.org_details.clear();
                self.state.room_progress.clear();
                self.push_state();
                self.reply(req_id, clear_res);
            }
            cmd => {
                let Some(active) = &self.active_engine else {
                    self.reply(req_id, Err("not logged in".into()));
                    return;
                };
                let Some(cmd_tx) = &active.cmd_tx else {
                    self.reply_silent_cancel(req_id);
                    return;
                };
                if cmd_tx
                    .send(QueuedRpc {
                        request_id: req_id.clone(),
                        command: cmd,
                    })
                    .is_err()
                {
                    self.reply_silent_cancel(req_id);
                }
            }
        }
    }

    async fn begin_pkce_login(&mut self) -> Result<(), String> {
        if self.state.auth.status == AuthStatus::LoggedIn {
            return Ok(());
        }
        if self.active_login.is_some() {
            // Single-flight: keep the active loopback listener rather than double-binding callback_port.
            return Ok(());
        }

        let loopback = LoopbackCallback::bind(self.config.callback_port)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                self.state.auth = AuthView {
                    status: AuthStatus::LoggedOut,
                    error: Some(msg.clone()),
                };
                self.push_state();
                msg
            })?;

        let oidc = self.config.oidc_config(loopback.redirect_uri());
        // Use an ephemeral in-memory store inside the login task so CancelLogin / Logout
        // can never race with an asynchronous write to disk `tokens.json`.
        let temp_store: Arc<dyn TokenStore> = Arc::new(MemoryTokenStore::new());
        let auth = Authenticator::new(oidc.clone(), temp_store);
        let flow = auth.begin_login();
        let prompt = self.force_login_prompt.then_some("login");
        let authorize_url = flow
            .authorize_url_with_prompt(prompt)
            .map_err(|e| e.to_string())?;

        if let Err(err) = open_external_url(&*self.browser, &authorize_url) {
            drop(loopback);
            self.state.auth = AuthView {
                status: AuthStatus::LoggedOut,
                error: Some(err.clone()),
            };
            self.push_state();
            return Err(err);
        }

        self.login_seq = self.login_seq.saturating_add(1);
        let attempt_id = self.login_seq;
        let timeout = self.config.login_timeout;
        let tx = self.self_tx.clone();
        let (cancel_tx, cancel_rx) = oneshot::channel::<()>();

        let task = tokio::spawn(async move {
            let outcome = tokio::select! {
                _ = cancel_rx => return,
                res = async {
                    let callback_url = loopback.wait_for_state(flow.state(), timeout).await?;
                    auth.complete_login(&flow, &callback_url).await
                } => res,
            };
            let _ = tx.send(ActorMsg::LoginFinished {
                attempt_id,
                oidc,
                result: outcome,
            });
        });

        self.active_login = Some(ActiveLogin {
            attempt_id,
            cancel_tx: Some(cancel_tx),
            abort: task.abort_handle(),
        });
        self.state.auth = AuthView {
            status: AuthStatus::LoggingIn,
            error: None,
        };
        self.push_state();
        Ok(())
    }
}

async fn refresh_room_detail_in_bg(
    engine: &Arc<LobbyEngine>,
    generation: u64,
    tx: &mpsc::UnboundedSender<ActorMsg>,
    room_id: &str,
) {
    let detail = engine.room_detail(room_id).await.ok();
    let _ = tx.send(ActorMsg::RoomDetailFetched {
        generation,
        room_id: room_id.to_string(),
        detail,
    });
}

/// 招待・取消・除名の後に Org 詳細（メンバー・招待中）を取り直す（応答を返す前に await する）。
/// 取れない（自分が抜けた・権限を失った）ときは何も送らない。古い詳細は `apply_snapshot` が
/// Org 一覧に無い handle を `retain` で落とす。
async fn refresh_org_detail(
    engine: &Arc<LobbyEngine>,
    generation: u64,
    tx: &mpsc::UnboundedSender<ActorMsg>,
    handle: &str,
) {
    if let Ok(detail) = engine.organization(handle).await {
        let _ = tx.send(ActorMsg::OrgDetailFetched {
            generation,
            handle: handle.to_string(),
            detail,
        });
    }
}

async fn execute_engine_command(
    engine: &Arc<LobbyEngine>,
    generation: u64,
    tx: &mpsc::UnboundedSender<ActorMsg>,
    cmd: UiCommand,
) -> Result<(), String> {
    let map_err = |e: chronista_hub_lobby_core::LobbyError| e.to_string();
    match cmd {
        UiCommand::Refresh => {
            engine.refresh().await.map_err(map_err)?;
            if let Some(active) = engine.snapshot().active_room {
                refresh_room_detail_in_bg(engine, generation, tx, &active.room_id).await;
            }
            Ok(())
        }
        UiCommand::ClaimInitialHandle { handle } => engine
            .claim_initial_handle(handle.trim().trim_start_matches('@'))
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::AcceptTerms { version } => engine
            .accept_terms(version.as_deref())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::BlockUser { user } => engine
            .block_user(user.trim())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::UnblockUser { user } => engine
            .unblock_user(user.trim())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::ReportMessage {
            room_id,
            msg_id,
            reason,
            detail,
        } => engine
            .report_content(&chronista_hub_lobby_core::ReportInput {
                target_kind: "message".into(),
                room_id: Some(room_id),
                msg_id: Some(msg_id),
                target_user: None,
                reason,
                detail,
            })
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::ReportUser {
            user,
            reason,
            detail,
        } => engine
            .report_content(&chronista_hub_lobby_core::ReportInput {
                target_kind: "user".into(),
                room_id: None,
                msg_id: None,
                target_user: Some(user),
                reason,
                detail,
            })
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::UpdateDisplayName { display_name } => engine
            .update_display_name(display_name.as_deref())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::SetMyPresence {
            status_text,
            app,
            visibility,
            audience_groups,
            audience_users,
            audience_machines,
        } => {
            let summary = HumanSummary { app, status_text };
            let audience = match visibility {
                Visibility::Shared => Some(Audience {
                    users: audience_users,
                    machines: audience_machines,
                    groups: audience_groups,
                }),
                Visibility::Public | Visibility::Private => None,
            };
            engine
                .set_my_presence(summary, visibility, audience)
                .await
                .map_err(map_err)
        }
        UiCommand::ClearMyPresence => engine.clear_my_presence().await.map_err(map_err),
        UiCommand::CreateOrg {
            handle,
            display_name,
        } => engine
            .create_organization(
                handle.trim().trim_start_matches('@'),
                display_name.as_deref(),
            )
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::GetOrgDetail { handle } => {
            let detail = engine.organization(&handle).await.map_err(map_err)?;
            let _ = tx.send(ActorMsg::OrgDetailFetched {
                generation,
                handle,
                detail,
            });
            Ok(())
        }
        UiCommand::InviteOrgMember { handle, user, role } => {
            engine
                .invite_org_member(&handle, &user, &role)
                .await
                .map_err(map_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        UiCommand::AcceptOrgInvite { handle } => {
            engine.accept_org_invite(&handle).await.map_err(map_err)
        }
        UiCommand::CancelOrgInvite { handle, user } => {
            engine
                .cancel_org_invite(&handle, &user)
                .await
                .map_err(map_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        UiCommand::RemoveOrgMember { handle, user } => {
            engine
                .remove_org_member(&handle, &user)
                .await
                .map_err(map_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        UiCommand::CreateRoom { name, org } => engine
            .create_room(&name, org.as_deref())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::GetRoomDetail { room_id } => {
            let detail = engine.room_detail(&room_id).await.map_err(map_err)?;
            let _ = tx.send(ActorMsg::RoomDetailFetched {
                generation,
                room_id,
                detail: Some(detail),
            });
            Ok(())
        }
        UiCommand::InviteRoomMember { room_id, user } => {
            engine
                .invite_room_member(&room_id, &user)
                .await
                .map_err(map_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        UiCommand::AcceptRoomInvite { room_id } => {
            engine.accept_room_invite(&room_id).await.map_err(map_err)
        }
        UiCommand::CancelRoomInvite { room_id, user } => {
            engine
                .cancel_room_invite(&room_id, &user)
                .await
                .map_err(map_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        UiCommand::RemoveRoomMember { room_id, user } => {
            engine
                .remove_room_member(&room_id, &user)
                .await
                .map_err(map_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        UiCommand::AddMachine { room_id, node_id } => {
            engine
                .add_machine(&room_id, &node_id)
                .await
                .map_err(map_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        UiCommand::RemoveMachine { room_id, node_id } => {
            engine
                .remove_machine(&room_id, &node_id)
                .await
                .map_err(map_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        UiCommand::SelectRoom { room_id } => {
            engine
                .select_room(room_id.as_deref())
                .await
                .map_err(map_err)?;
            if let Some(id) = room_id {
                refresh_room_detail_in_bg(engine, generation, tx, &id).await;
            }
            Ok(())
        }
        UiCommand::MarkRead { room_id, seq } => {
            if engine
                .snapshot()
                .active_room
                .as_ref()
                .is_some_and(|a| a.room_id == room_id)
            {
                engine
                    .mark_active_room_read(seq)
                    .await
                    .map(|_| ())
                    .map_err(map_err)
            } else {
                Ok(())
            }
        }
        UiCommand::SendMessage {
            room_id,
            body,
            target,
        } => engine
            .send_message(&room_id, &body, target.as_deref())
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::DeleteMessage { room_id, msg_id } => engine
            .delete_message(&room_id, &msg_id)
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::CreateField {
            handle,
            slug,
            title,
            description,
            visibility,
            room_id,
        } => {
            let clean_handle = handle
                .map(|h| h.trim().trim_start_matches('@').to_string())
                .filter(|h| !h.is_empty());
            let clean_room = room_id
                .map(|r| r.trim().to_string())
                .filter(|r| !r.is_empty());
            engine
                .create_field(&CreateFieldRequest {
                    handle: clean_handle,
                    slug,
                    title,
                    description,
                    visibility: Some(visibility),
                    room_id: clean_room,
                    ..Default::default()
                })
                .await
                .map(|_| ())
                .map_err(map_err)
        }
        UiCommand::DeleteField { field } => engine
            .delete_field(&field)
            .await
            .map(|_| ())
            .map_err(map_err),
        UiCommand::Ready
        | UiCommand::SetTheme { .. }
        | UiCommand::StartLogin
        | UiCommand::CancelLogin
        | UiCommand::Logout
        | UiCommand::OpenSettings
        | UiCommand::OpenFieldWeb { .. }
        | UiCommand::OpenFrontDoorWeb { .. }
        | UiCommand::OpenExternal { .. }
        | UiCommand::Console { .. } => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingOpener {
        opened: Mutex<Vec<String>>,
    }

    impl BrowserOpener for RecordingOpener {
        fn open_validated(&self, url: &Url) -> Result<(), String> {
            self.opened.lock().unwrap().push(url.as_str().to_string());
            Ok(())
        }
    }

    #[test]
    fn browser_url_validator_enforces_https_or_loopback_http_only() {
        let opener = RecordingOpener::default();

        assert!(open_external_url(&opener, "https://hub.chronista.club/settings").is_ok());
        assert!(
            open_external_url(&opener, "https://id.creo-memories.in/authorize?state=x").is_ok()
        );
        assert!(open_external_url(&opener, "http://127.0.0.1:4123/authorize?a=1&b=2").is_ok());
        assert!(open_external_url(&opener, "http://localhost:3000/settings").is_ok());

        for forbidden in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "http://evil.example.com/phish",
            "http://192.168.1.10/admin",
            "custom-scheme://open",
            "https://hub.chronista.club/settings\n--evil",
            "",
        ] {
            assert!(
                open_external_url(&opener, forbidden).is_err(),
                "must reject forbidden URL: {forbidden}"
            );
        }
        assert_eq!(opener.opened.lock().unwrap().len(), 4);
    }

    #[test]
    fn host_push_script_escapes_js_line_separators_and_script_close() {
        let push = HostPush::Event {
            event: LobbyEvent::Error {
                message: "line\u{2028}sep\u{2029}</script>".into(),
            },
        };
        let js = encode_host_push_script(&push).unwrap();
        assert!(!js.contains('\u{2028}'));
        assert!(!js.contains('\u{2029}'));
        assert!(!js.contains("</script>"));
        assert!(js.starts_with("window.__LOBBY_PUSH__&&window.__LOBBY_PUSH__("));
    }

    #[test]
    fn open_field_web_url_validator_accepts_canonical_address_and_rejects_traversal_or_injection() {
        let opener = RecordingOpener::default();
        let url = open_field_venue_url(
            &opener,
            "https://hub.chronista.club/",
            "@anycreative~party2027",
        )
        .expect("valid @handle~slug must open");
        assert_eq!(
            url.as_str(),
            "https://hub.chronista.club/@anycreative~party2027"
        );

        for bad in [
            "",
            "anycreative~party2027",
            "@anycreative",
            "@anycreative~",
            "@~party2027",
            "@anycreative~party2027/../../settings",
            "@anycreative~party2027?redirect=evil",
            "@anycreative~party2027#frag",
            "@anycreative~party 2027",
            "@anycreative~party2027\n--evil",
        ] {
            assert!(
                open_field_venue_url(&opener, "https://hub.chronista.club", bad).is_err(),
                "must reject invalid canonicalAddress: {bad}"
            );
        }
        assert_eq!(
            *opener.opened.lock().unwrap(),
            vec!["https://hub.chronista.club/@anycreative~party2027".to_string()]
        );
    }

    #[test]
    fn open_front_door_url_validator_matches_server_canonical_handle_and_rejects_injection() {
        let opener = RecordingOpener::default();
        let url1 = open_front_door_url(&opener, "https://hub.chronista.club/", "mito")
            .expect("valid handle must open");
        assert_eq!(url1.as_str(), "https://hub.chronista.club/@mito");

        let url2 = open_front_door_url(&opener, "https://hub.chronista.club", "@mito-")
            .expect("trailing hyphen handle must open");
        assert_eq!(url2.as_str(), "https://hub.chronista.club/@mito-");

        let h31 = "a".repeat(31);
        let url3 = open_front_door_url(&opener, "https://hub.chronista.club", &h31)
            .expect("31-char handle must open");
        assert_eq!(url3.as_str(), format!("https://hub.chronista.club/@{h31}"));

        let h32 = "a".repeat(32);
        for bad in [
            "",
            "@",
            "@@mito",
            "-bad",
            h32.as_str(),
            "K",
            "\u{FEFF}mito",
            "\u{00A0}mito",
            "mito/../settings",
            "mito?redirect=evil",
            "mito#frag",
            "mito space",
            "mito\n--evil",
        ] {
            assert!(
                open_front_door_url(&opener, "https://hub.chronista.club", bad).is_err(),
                "must reject invalid user handle: {bad}"
            );
        }
    }

    #[tokio::test]
    async fn revocable_token_store_blocks_in_flight_refresh_from_recreating_tokens_after_logout() {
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
                        "access_token": "fresh-after-logout",
                        "refresh_token": "rt-fresh",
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

        let dir = std::env::temp_dir().join(format!(
            "chronista-lobby-revocable-token-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let tokens_path = dir.join("tokens.json");
        let file_store = Arc::new(FileTokenStore::new(&tokens_path));
        file_store
            .save(&TokenSet {
                access_token: "stale".into(),
                refresh_token: Some("rt-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();
        assert!(tokens_path.is_file());

        let gate = Arc::new(RevocableTokenStore::new(Arc::clone(&file_store)));
        let mut oidc = OidcConfig::new("client", "http://127.0.0.1:32800/callback");
        oidc.issuer = issuer;
        let auth = Arc::new(Authenticator::new(
            oidc,
            Arc::clone(&gate) as Arc<dyn TokenStore>,
        ));

        let entered_wait = entered.notified();
        let refresh_task = tokio::spawn({
            let auth = Arc::clone(&auth);
            async move { auth.valid_tokens().await }
        });
        entered_wait.await;

        // Simulate Logout while refresh HTTP request is in-flight: revoke gate, then clear disk file.
        gate.revoke();
        file_store.clear().unwrap();
        assert!(!tokens_path.exists());

        // Allow the in-flight HTTP refresh to complete with 200 OK; disk file must remain absent.
        release.notify_waiters();
        let _ = refresh_task.await.unwrap();
        assert!(
            !tokens_path.exists(),
            "revoked token gate must prevent in-flight refresh from recreating tokens.json"
        );
        assert_eq!(file_store.load().unwrap(), None);

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn graceful_shutdown_waits_for_in_flight_rotating_refresh_and_persists_new_token() {
        use axum::{Json, Router, routing::post};
        use serde_json::json;

        for is_logout in [false, true] {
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
                            "access_token": "at-rot-2",
                            "refresh_token": "rt-2",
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

            let dir = std::env::temp_dir().join(format!(
                "chronista-lobby-shutdown-rt-{is_logout}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let tokens_path = dir.join("tokens.json");
            let file_store = FileTokenStore::new(&tokens_path);
            file_store
                .save(&TokenSet {
                    access_token: "at-rot-1".into(),
                    refresh_token: Some("rt-1".into()),
                    id_token: None,
                    token_type: "Bearer".into(),
                    scope: None,
                    expires_at: Some(1),
                })
                .unwrap();

            let cfg = DesktopConfig {
                data_dir: dir.clone(),
                unison_endpoint: "127.0.0.1:1".into(),
                oidc_issuer: issuer,
                connect_timeout: Duration::from_secs(5),
                ..DesktopConfig::default()
            };
            let entered_wait = entered.notified();
            let (handle, mut rx) =
                LobbyBridgeHost::spawn(cfg, Arc::new(RecordingOpener::default()))
                    .await
                    .unwrap();
            entered_wait.await;

            if is_logout {
                handle.dispatch(UiEnvelope {
                    request_id: Some("logout-1".into()),
                    command: UiCommand::Logout,
                });
                let mut logout_ok = false;
                while let Some(push) = rx.recv().await {
                    if let HostPush::CommandResult { request_id, ok, .. } = push
                        && request_id == "logout-1"
                    {
                        logout_ok = ok;
                        break;
                    }
                }
                assert!(logout_ok);
                assert!(!tokens_path.exists());
                let auth = handle
                    .last_authenticator()
                    .expect("engine authenticator recorded");
                release.notify_waiters();
                auth.wait_for_in_flight_refresh().await;
                assert!(
                    !tokens_path.exists(),
                    "Logout must prevent in-flight rotating refresh from recreating tokens.json"
                );
                handle.shutdown().await;
            } else {
                let shutdown_handle = handle.clone();
                let mut shutdown_task =
                    tokio::spawn(async move { shutdown_handle.shutdown().await });
                tokio::select! {
                    _ = &mut shutdown_task => panic!("graceful shutdown returned before in-flight refresh finished"),
                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
                release.notify_waiters();
                shutdown_task.await.unwrap();
                let saved = file_store
                    .load()
                    .unwrap()
                    .expect("graceful shutdown must persist rotated refresh token");
                assert_eq!(saved.access_token, "at-rot-2");
                assert_eq!(saved.refresh_token.as_deref(), Some("rt-2"));
            }

            server.abort();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[tokio::test]
    async fn graceful_shutdown_waits_past_2s_for_delayed_rotating_refresh() {
        use axum::{Json, Router, routing::post};
        use serde_json::json;

        let entered = Arc::new(tokio::sync::Notify::new());
        let entered_route = Arc::clone(&entered);
        let app = Router::new().route(
            "/oauth/token",
            post(move || {
                let entered = Arc::clone(&entered_route);
                async move {
                    entered.notify_waiters();
                    tokio::time::sleep(Duration::from_millis(2200)).await;
                    Json(json!({
                        "access_token": "at-slow-2",
                        "refresh_token": "rt-slow-2",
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

        let dir = std::env::temp_dir().join(format!(
            "chronista-lobby-slow-shutdown-rt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let tokens_path = dir.join("tokens.json");
        let file_store = FileTokenStore::new(&tokens_path);
        file_store
            .save(&TokenSet {
                access_token: "at-slow-1".into(),
                refresh_token: Some("rt-slow-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let cfg = DesktopConfig {
            data_dir: dir.clone(),
            unison_endpoint: "127.0.0.1:1".into(),
            oidc_issuer: issuer,
            connect_timeout: Duration::from_secs(5),
            ..DesktopConfig::default()
        };
        let entered_wait = entered.notified();
        let (handle, _rx) = LobbyBridgeHost::spawn(cfg, Arc::new(RecordingOpener::default()))
            .await
            .unwrap();
        entered_wait.await;

        handle.shutdown().await;
        let saved = file_store
            .load()
            .unwrap()
            .expect("graceful shutdown must persist delayed (>2s) rotated refresh token");
        assert_eq!(saved.access_token, "at-slow-2");
        assert_eq!(saved.refresh_token.as_deref(), Some("rt-slow-2"));

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn transient_429_refresh_does_not_trigger_duplicate_token_check_or_logout() {
        use axum::{Json, Router, http::StatusCode, routing::post};
        use serde_json::json;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_route = Arc::clone(&calls);
        let app = Router::new().route(
            "/oauth/token",
            post(move || {
                let calls = Arc::clone(&calls_route);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({ "error": "rate_limited" })),
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = std::env::temp_dir().join(format!(
            "chronista-lobby-429-dedup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let tokens_path = dir.join("tokens.json");
        let file_store = FileTokenStore::new(&tokens_path);
        let initial = TokenSet {
            access_token: "at-429".into(),
            refresh_token: Some("rt-1".into()),
            id_token: None,
            token_type: "Bearer".into(),
            scope: None,
            expires_at: Some(1),
        };
        file_store.save(&initial).unwrap();

        let cfg = DesktopConfig {
            data_dir: dir.clone(),
            unison_endpoint: "127.0.0.1:1".into(),
            oidc_issuer: issuer,
            connect_timeout: Duration::from_secs(5),
            reconnect: chronista_hub_lobby_core::ReconnectPolicy {
                initial: Duration::from_secs(30),
                max: Duration::from_secs(30),
                jitter: 0.0,
            },
            ..DesktopConfig::default()
        };
        let (handle, mut rx) = LobbyBridgeHost::spawn(cfg, Arc::new(RecordingOpener::default()))
            .await
            .unwrap();

        let mut saw_transient_auth_fail = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(HostPush::State { state })) => {
                    assert_ne!(
                        state.auth.status,
                        AuthStatus::LoggedOut,
                        "transient 429 must not log out"
                    );
                }
                Ok(Some(HostPush::Event {
                    event:
                        LobbyEvent::AuthenticationFailed {
                            login_required: false,
                            ..
                        },
                })) => {
                    saw_transient_auth_fail = true;
                    break;
                }
                Ok(Some(_)) => {}
                _ => break,
            }
        }
        assert!(
            saw_transient_auth_fail,
            "must emit transient AuthenticationFailed"
        );

        handle.shutdown().await;
        while let Ok(push) = rx.try_recv() {
            if let HostPush::State { state } = push {
                assert_ne!(state.auth.status, AuthStatus::LoggedOut);
            }
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "transient 429 must not trigger a second valid_tokens() check"
        );
        assert_eq!(file_store.load().unwrap(), Some(initial));

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn lobby_bridge_host_propagates_fields_ui_enabled_flag_to_host_state() {
        for enabled in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "chronista-lobby-fields-flag-test-{enabled}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let cfg = DesktopConfig {
                data_dir: dir.clone(),
                fields_ui_enabled: enabled,
                ..DesktopConfig::default()
            };
            let opener = Arc::new(RecordingOpener::default());
            let (handle, mut rx) = LobbyBridgeHost::spawn(cfg, opener).await.unwrap();
            handle.dispatch(UiEnvelope {
                request_id: Some("r1".into()),
                command: UiCommand::Ready,
            });
            let mut saw_state = false;
            while let Some(push) = rx.recv().await {
                if let HostPush::State { state } = push {
                    assert_eq!(state.features.fields, enabled);
                    saw_state = true;
                    break;
                }
            }
            assert!(saw_state, "must emit HostPush::State on Ready");
            handle.shutdown().await;
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
