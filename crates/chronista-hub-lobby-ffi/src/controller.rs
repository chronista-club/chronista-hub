//! `AppleHubController` — UniFFI-exported actor controller driving PKCE auth and `LobbyEngine`.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use chronista_hub_lobby_core::StoreError;
use chronista_hub_lobby_core::auth::{
    AccessTokenSource, AuthError, Authenticator, FileTokenStore, LoopbackCallback,
    MemoryTokenStore, OidcConfig, PkceFlow, RevocableTokenStore, TokenSet, TokenStore,
};
use chronista_hub_lobby_core::cursor::{CursorStore, FileCursorStore};
use chronista_hub_lobby_core::presence::{FilePresencePrefStore, PresencePrefStore};
use chronista_hub_lobby_core::{
    Audience, CreateFieldRequest, HumanSummary, LobbyConfig, LobbyEngine, LobbyError, LobbyEvent,
    LobbySnapshot, OrganizationDetail, ReconnectPolicy, ReportInput, RoomDetail, Visibility,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;

use crate::config::{
    AppleHubConfig, ResolvedConfig, UiPrefs, normalize_theme, validate_external_url,
};
use crate::types::{
    AppleAuthStatus, AppleAuthView, AppleFfiError, AppleHostEvent, AppleHostState, AppleHubInfo,
    AppleHubListener, AppleLoginStart, AppleReportReason, AppleReportReceipt, AppleRoomProgress,
    AppleSecretStore, AppleSnapshot, AppleVisibility,
};

struct CallbackTokenStore(Box<dyn AppleSecretStore>);

impl TokenStore for CallbackTokenStore {
    fn load(&self) -> Result<Option<TokenSet>, StoreError> {
        let Some(raw) = self
            .0
            .load_tokens_json()
            .map_err(|e| StoreError(e.to_string()))?
        else {
            return Ok(None);
        };
        serde_json::from_str(&raw)
            .map(Some)
            .map_err(|e| StoreError(format!("parse secret store tokens: {e}")))
    }

    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError> {
        let json = serde_json::to_string(tokens)
            .map_err(|e| StoreError(format!("encode secret store tokens: {e}")))?;
        self.0
            .save_tokens_json(json)
            .map_err(|e| StoreError(e.to_string()))
    }

    fn clear(&self) -> Result<(), StoreError> {
        self.0.clear_tokens().map_err(|e| StoreError(e.to_string()))
    }
}

const ENGINE_STOP_TIMEOUT: Duration = Duration::from_secs(2);
const REFRESH_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROLLER_DROP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
/// Fits inside UIKit's ~5s `applicationWillTerminate` watchdog while giving engine stop + refresh save time to finish.
const TERMINATE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EngineStopMode {
    Logout,
    AccountDeleted,
    AuthInvalidated,
    GracefulShutdown,
}

enum ListenerPush {
    State(Box<AppleHostState>),
    Event(Box<AppleHostEvent>),
}

enum EngineCommand {
    Refresh,
    OnForeground,
    ClaimInitialHandle {
        handle: String,
    },
    AcceptTerms {
        version: Option<String>,
    },
    BlockUser {
        user: String,
    },
    UnblockUser {
        user: String,
    },
    UpdateDisplayName {
        display_name: Option<String>,
    },
    SetMyPresence {
        status_text: Option<String>,
        app: Option<String>,
        visibility: Visibility,
        audience_groups: Vec<String>,
        audience_users: Vec<String>,
        audience_machines: Vec<String>,
    },
    ClearMyPresence,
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
    GetRoomDetail {
        room_id: String,
    },
    InviteRoomMember {
        room_id: String,
        user: String,
    },
    AcceptRoomInvite {
        room_id: String,
    },
    CancelRoomInvite {
        room_id: String,
        user: String,
    },
    RemoveRoomMember {
        room_id: String,
        user: String,
    },
    AddMachine {
        room_id: String,
        node_id: String,
    },
    RemoveMachine {
        room_id: String,
        node_id: String,
    },
    SelectRoom {
        room_id: Option<String>,
    },
    MarkRead {
        room_id: String,
        seq: u64,
    },
    SendMessage {
        room_id: String,
        body: String,
        target: Option<String>,
    },
    DeleteMessage {
        room_id: String,
        msg_id: String,
    },
    CreateField {
        handle: Option<String>,
        slug: String,
        title: String,
        description: Option<String>,
        visibility: Visibility,
        room_id: Option<String>,
    },
    DeleteField {
        field: String,
    },
}

struct QueuedRpc {
    command: EngineCommand,
    reply: Option<oneshot::Sender<Result<(), AppleFfiError>>>,
}

enum ActorMsg {
    SetTheme {
        theme: String,
        reply: oneshot::Sender<Result<String, AppleFfiError>>,
    },
    StartLogin {
        reply: oneshot::Sender<Result<AppleLoginStart, AppleFfiError>>,
    },
    CompleteCallbackUrl {
        callback_url: String,
        reply: oneshot::Sender<Result<(), AppleFfiError>>,
    },
    CancelLogin {
        attempt_id: Option<u64>,
        reply: oneshot::Sender<()>,
    },
    Logout {
        reply: oneshot::Sender<Result<(), AppleFfiError>>,
    },
    DeleteAccount {
        reply: oneshot::Sender<Result<(), AppleFfiError>>,
    },
    ReportContent {
        input: ReportInput,
        reply: oneshot::Sender<Result<AppleReportReceipt, AppleFfiError>>,
    },
    OnForeground,
    Rpc {
        command: EngineCommand,
        reply: oneshot::Sender<Result<(), AppleFfiError>>,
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
    Shutdown {
        reply: oneshot::Sender<()>,
    },
    WaitInFlightRefresh {
        reply: oneshot::Sender<()>,
    },
}

struct CustomFlowSlot {
    oidc: OidcConfig,
    auth: Arc<Authenticator>,
    flow: PkceFlow,
}

struct ActiveLogin {
    attempt_id: u64,
    authorize_url: String,
    uses_custom_redirect: bool,
    custom_slot: Option<CustomFlowSlot>,
    custom_waiter: Option<oneshot::Sender<Result<(), AppleFfiError>>>,
    cancel_tx: watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl ActiveLogin {
    async fn abort_and_join_tasks(&mut self) {
        let _ = self.cancel_tx.send(true);
        for task in &self.tasks {
            task.abort();
        }
        for task in self.tasks.drain(..) {
            let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
        }
    }

    async fn cancel(mut self) {
        self.abort_and_join_tasks().await;
        if let Some(waiter) = self.custom_waiter.take() {
            let _ = waiter.send(Err(AppleFfiError::Auth {
                message: "login canceled".into(),
            }));
        }
    }
}

struct ActiveEngine {
    generation: u64,
    token_gate: Arc<RevocableTokenStore<dyn TokenStore>>,
    authenticator: Arc<Authenticator>,
    engine: Arc<LobbyEngine>,
    cmd_tx: Option<mpsc::UnboundedSender<QueuedRpc>>,
    stop_tx: watch::Sender<bool>,
    worker: tokio::task::JoinHandle<()>,
    watchers: Vec<AbortHandle>,
}

impl ActiveEngine {
    async fn stop(mut self, mode: EngineStopMode) {
        if matches!(
            mode,
            EngineStopMode::Logout
                | EngineStopMode::AccountDeleted
                | EngineStopMode::AuthInvalidated
        ) {
            self.token_gate.revoke();
        }
        for w in self.watchers {
            w.abort();
        }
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

struct AppleHubActor {
    config: ResolvedConfig,
    token_store: Arc<dyn TokenStore>,
    cursors: Arc<FileCursorStore>,
    presence_prefs: Arc<FilePresencePrefStore>,
    shared_state: Arc<RwLock<AppleHostState>>,
    notify_tx: Option<mpsc::UnboundedSender<ListenerPush>>,
    notify_worker: Option<tokio::task::JoinHandle<()>>,
    self_tx: mpsc::UnboundedSender<ActorMsg>,
    rx: mpsc::UnboundedReceiver<ActorMsg>,
    state: AppleHostState,
    login_seq: u64,
    active_login: Option<ActiveLogin>,
    force_login_prompt: bool,
    engine_gen: u64,
    active_engine: Option<ActiveEngine>,
    #[cfg(test)]
    last_authenticator: Arc<Mutex<Option<Arc<Authenticator>>>>,
}

impl AppleHubActor {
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
            self.push_state();
            return;
        }
        let redirect =
            self.config.custom_redirect_uri.clone().unwrap_or_else(|| {
                format!("http://127.0.0.1:{}/callback", self.config.callback_port)
            });
        let oidc = self.config.oidc_config(redirect);
        self.start_engine_with_oidc(oidc);
    }

    fn start_engine_with_oidc(&mut self, oidc: OidcConfig) {
        self.engine_gen = self.engine_gen.saturating_add(1);
        let generation = self.engine_gen;
        let token_gate: Arc<RevocableTokenStore<dyn TokenStore>> =
            Arc::new(RevocableTokenStore::new(Arc::clone(&self.token_store)));
        let authenticator = Arc::new(Authenticator::new(
            oidc,
            Arc::clone(&token_gate) as Arc<dyn TokenStore>,
        ));

        let lobby_cfg = LobbyConfig::new(
            self.config.unison_endpoint.clone(),
            Arc::clone(&authenticator) as Arc<dyn AccessTokenSource>,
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
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let worker_engine = Arc::clone(&engine);
        let worker_actor_tx = self.self_tx.clone();
        let worker = tokio::spawn(async move {
            let cancel_reply = |reply: Option<oneshot::Sender<Result<(), AppleFfiError>>>| {
                if let Some(tx) = reply {
                    let _ = tx.send(Err(AppleFfiError::InvalidState {
                        message: "session stopped".into(),
                    }));
                }
            };

            while let Some(mut item) = cmd_rx.recv().await {
                if *stop_rx.borrow() {
                    cancel_reply(item.reply.take());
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
                        cancel_reply(item.reply.take());
                    }
                    result = fut => {
                        if *stop_rx.borrow() {
                            cancel_reply(item.reply.take());
                        } else if let Some(tx) = item.reply.take() {
                            let _ = tx.send(result);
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

        self.state.auth = AppleAuthView {
            status: AppleAuthStatus::LoggedIn,
            attempt_id: self.login_seq,
            error: None,
        };
        self.apply_snapshot(initial_snapshot);
        self.push_state();
    }

    fn apply_snapshot(&mut self, snapshot: LobbySnapshot) {
        let usr_id = snapshot.me.as_ref().map(|m| m.usr_id.clone());
        let valid_rooms: BTreeSet<String> =
            snapshot.rooms.iter().map(|r| r.room_id.clone()).collect();
        self.state
            .room_progress
            .retain(|room_id, _| valid_rooms.contains(room_id));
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
                AppleRoomProgress {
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

        self.state.snapshot = snapshot.into();
    }

    fn sync_shared_state(&self) {
        *self.shared_state.write().unwrap_or_else(|p| p.into_inner()) = self.state.clone();
    }

    fn push_state(&self) {
        self.sync_shared_state();
        if let Some(tx) = &self.notify_tx {
            let _ = tx.send(ListenerPush::State(Box::new(self.state.clone())));
        }
    }

    fn push_event(&self, event: LobbyEvent) {
        if let Some(tx) = &self.notify_tx {
            let _ = tx.send(ListenerPush::Event(Box::new(event.into())));
        }
    }

    async fn run(mut self) {
        while let Some(msg) = self.rx.recv().await {
            match msg {
                ActorMsg::SetTheme { theme, reply } => {
                    let normalized = normalize_theme(&theme).to_string();
                    self.state.theme = normalized.clone();
                    let res = UiPrefs {
                        theme: normalized.clone(),
                    }
                    .save(&self.config.ui_prefs_path())
                    .map(|()| normalized);
                    self.push_state();
                    let _ = reply.send(res);
                }
                ActorMsg::StartLogin { reply } => {
                    let res = self.begin_pkce_login().await;
                    let _ = reply.send(res);
                }
                ActorMsg::CompleteCallbackUrl {
                    callback_url,
                    reply,
                } => {
                    self.handle_complete_callback(callback_url, reply);
                }
                ActorMsg::CancelLogin { attempt_id, reply } => {
                    let matches_active = match attempt_id {
                        Some(target_id) => self
                            .active_login
                            .as_ref()
                            .is_some_and(|a| a.attempt_id == target_id),
                        None => self.active_login.is_some(),
                    };
                    if matches_active {
                        if let Some(login) = self.active_login.take() {
                            login.cancel().await;
                        }
                        if self.state.auth.status == AppleAuthStatus::LoggingIn {
                            self.state.auth = AppleAuthView {
                                status: AppleAuthStatus::LoggedOut,
                                attempt_id: self.login_seq,
                                error: None,
                            };
                            self.push_state();
                        }
                    } else if attempt_id.is_none()
                        && self.state.auth.status == AppleAuthStatus::LoggingIn
                    {
                        self.state.auth = AppleAuthView {
                            status: AppleAuthStatus::LoggedOut,
                            attempt_id: self.login_seq,
                            error: None,
                        };
                        self.push_state();
                    }
                    let _ = reply.send(());
                }
                ActorMsg::Logout { reply } => {
                    if let Some(login) = self.active_login.take() {
                        login.cancel().await;
                    }
                    if let Some(active) = self.active_engine.take() {
                        active.stop(EngineStopMode::Logout).await;
                    }
                    self.force_login_prompt = true;
                    let clear_res = self
                        .token_store
                        .clear()
                        .map_err(|e| AppleFfiError::Storage {
                            message: e.to_string(),
                        });
                    self.state.auth = AppleAuthView {
                        status: AppleAuthStatus::LoggedOut,
                        attempt_id: self.login_seq,
                        error: None,
                    };
                    self.state.snapshot = AppleSnapshot::default();
                    self.state.active_room_detail = None;
                    self.state.org_details.clear();
                    self.state.room_progress.clear();
                    self.push_state();
                    let _ = reply.send(clear_res);
                }
                ActorMsg::DeleteAccount { reply } => {
                    let Some(active) = &self.active_engine else {
                        let _ = reply.send(Err(AppleFfiError::InvalidState {
                            message: "not logged in".into(),
                        }));
                        continue;
                    };
                    // サーバー側の削除が失敗した場合（オフライン等）は
                    // ログアウトもローカルファイル消去も行わずそのまま返す。
                    if let Err(err) = active.engine.delete_account().await {
                        let _ = reply.send(Err(map_lobby_err(err)));
                        continue;
                    }
                    if let Some(login) = self.active_login.take() {
                        login.cancel().await;
                    }
                    if let Some(active) = self.active_engine.take() {
                        // 削除済み sub の presence.Leave で幽霊 user 行を作らない専用モードで停止する。
                        active.stop(EngineStopMode::AccountDeleted).await;
                    }
                    self.force_login_prompt = true;
                    let mut wipe_errors = Vec::new();
                    if let Err(e) = self.token_store.clear() {
                        wipe_errors.push(format!("tokens.json: {e}"));
                    }
                    if let Err(e) = self.cursors.clear() {
                        wipe_errors.push(format!("cursors.json: {e}"));
                    }
                    if let Err(e) = self.presence_prefs.clear() {
                        wipe_errors.push(format!("presence-prefs.json: {e}"));
                    }
                    self.state.auth = AppleAuthView {
                        status: AppleAuthStatus::LoggedOut,
                        attempt_id: self.login_seq,
                        error: None,
                    };
                    self.state.snapshot = AppleSnapshot::default();
                    self.state.active_room_detail = None;
                    self.state.org_details.clear();
                    self.state.room_progress.clear();
                    self.push_state();
                    let result = if wipe_errors.is_empty() {
                        Ok(())
                    } else {
                        Err(AppleFfiError::Storage {
                            message: format!(
                                "account deleted on server, but failed to clear local files: {}",
                                wipe_errors.join("; ")
                            ),
                        })
                    };
                    let _ = reply.send(result);
                }
                ActorMsg::ReportContent { input, reply } => {
                    let Some(active) = &self.active_engine else {
                        let _ = reply.send(Err(AppleFfiError::InvalidState {
                            message: "not logged in".into(),
                        }));
                        continue;
                    };
                    let engine = Arc::clone(&active.engine);
                    tokio::spawn(async move {
                        let res = engine
                            .report_content(&input)
                            .await
                            .map(Into::into)
                            .map_err(map_lobby_err);
                        let _ = reply.send(res);
                    });
                }
                ActorMsg::OnForeground => {
                    if let Some(active) = &self.active_engine
                        && let Some(cmd_tx) = &active.cmd_tx
                    {
                        let _ = cmd_tx.send(QueuedRpc {
                            command: EngineCommand::OnForeground,
                            reply: None,
                        });
                    }
                }
                ActorMsg::Rpc { command, reply } => {
                    let Some(active) = &self.active_engine else {
                        let _ = reply.send(Err(AppleFfiError::InvalidState {
                            message: "not logged in".into(),
                        }));
                        continue;
                    };
                    let Some(cmd_tx) = &active.cmd_tx else {
                        let _ = reply.send(Err(AppleFfiError::InvalidState {
                            message: "session stopped".into(),
                        }));
                        continue;
                    };
                    if let Err(mpsc::error::SendError(mut failed)) = cmd_tx.send(QueuedRpc {
                        command,
                        reply: Some(reply),
                    }) && let Some(tx) = failed.reply.take()
                    {
                        let _ = tx.send(Err(AppleFfiError::InvalidState {
                            message: "session stopped".into(),
                        }));
                    }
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
                    let mut finished_login = self.active_login.take().unwrap();
                    let waiter = finished_login.custom_waiter.take();
                    finished_login.abort_and_join_tasks().await;

                    match result {
                        Ok(tokens) => match self.token_store.save(&tokens) {
                            Ok(()) => {
                                self.force_login_prompt = false;
                                self.start_engine_with_oidc(oidc);
                                if let Some(w) = waiter {
                                    let _ = w.send(Ok(()));
                                }
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                self.state.auth = AppleAuthView {
                                    status: AppleAuthStatus::LoggedOut,
                                    attempt_id: self.login_seq,
                                    error: Some(msg.clone()),
                                };
                                self.push_state();
                                if let Some(w) = waiter {
                                    let _ = w.send(Err(AppleFfiError::Storage { message: msg }));
                                }
                            }
                        },
                        Err(e) => {
                            let msg = e.to_string();
                            self.state.auth = AppleAuthView {
                                status: AppleAuthStatus::LoggedOut,
                                attempt_id: self.login_seq,
                                error: Some(msg.clone()),
                            };
                            self.push_state();
                            if let Some(w) = waiter {
                                let _ = w.send(Err(AppleFfiError::Auth { message: msg }));
                            }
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
                        self.state.active_room_detail = detail.map(Into::into);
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
                        self.state.org_details.insert(handle, detail.into());
                        self.push_state();
                    }
                }
                ActorMsg::Shutdown { reply } => {
                    if let Some(login) = self.active_login.take() {
                        login.cancel().await;
                    }
                    if let Some(active) = self.active_engine.take() {
                        active.stop(EngineStopMode::GracefulShutdown).await;
                    }
                    self.notify_tx.take();
                    if let Some(worker) = self.notify_worker.take() {
                        let _ = tokio::time::timeout(Duration::from_millis(500), worker).await;
                    }
                    let _ = reply.send(());
                    return;
                }
                ActorMsg::WaitInFlightRefresh { reply } => {
                    if let Some(active) = &self.active_engine {
                        let auth = Arc::clone(&active.authenticator);
                        tokio::spawn(async move {
                            let _ = tokio::time::timeout(
                                REFRESH_SHUTDOWN_TIMEOUT,
                                auth.wait_for_in_flight_refresh(),
                            )
                            .await;
                            let _ = reply.send(());
                        });
                    } else {
                        let _ = reply.send(());
                    }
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
                    self.state.auth = AppleAuthView {
                        status: AppleAuthStatus::LoggedOut,
                        attempt_id: self.login_seq,
                        error: Some(message),
                    };
                    self.state.snapshot = AppleSnapshot::default();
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
                self.sync_shared_state();
                self.push_event(LobbyEvent::MessageReceived { room_id, message });
            }
            other => {
                self.push_event(other);
            }
        }
    }

    async fn begin_pkce_login(&mut self) -> Result<AppleLoginStart, AppleFfiError> {
        if self.state.auth.status == AppleAuthStatus::LoggedIn {
            return Err(AppleFfiError::InvalidState {
                message: "already logged in".into(),
            });
        }
        if let Some(active) = &self.active_login {
            // Single-flight: return active login metadata instead of double-binding callback_port.
            return Ok(AppleLoginStart {
                authorize_url: active.authorize_url.clone(),
                attempt_id: active.attempt_id,
                uses_custom_redirect: active.uses_custom_redirect,
            });
        }

        if let Some(custom_redirect) = self.config.custom_redirect_uri.clone() {
            let oidc = self.config.oidc_config(custom_redirect);
            let temp_store: Arc<dyn TokenStore> = Arc::new(MemoryTokenStore::new());
            let auth = Arc::new(Authenticator::new(oidc.clone(), temp_store));
            let flow = auth.begin_login();
            let prompt = self.force_login_prompt.then_some("login");
            let authorize_url =
                flow.authorize_url_with_prompt(prompt)
                    .map_err(|e| AppleFfiError::Auth {
                        message: e.to_string(),
                    })?;
            validate_external_url(&authorize_url)?;

            self.login_seq = self.login_seq.saturating_add(1);
            let attempt_id = self.login_seq;
            let timeout = self.config.login_timeout;
            let tx = self.self_tx.clone();
            let oidc_for_timeout = oidc.clone();
            let (cancel_tx, mut cancel_rx) = watch::channel(false);

            let timeout_task = tokio::spawn(async move {
                tokio::select! {
                    _ = cancel_rx.changed() => return,
                    () = tokio::time::sleep(timeout) => {}
                }
                let _ = tx.send(ActorMsg::LoginFinished {
                    attempt_id,
                    oidc: oidc_for_timeout,
                    result: Err(AuthError::Timeout),
                });
            });

            self.active_login = Some(ActiveLogin {
                attempt_id,
                authorize_url: authorize_url.clone(),
                uses_custom_redirect: true,
                custom_slot: Some(CustomFlowSlot { oidc, auth, flow }),
                custom_waiter: None,
                cancel_tx,
                tasks: vec![timeout_task],
            });
            self.state.auth = AppleAuthView {
                status: AppleAuthStatus::LoggingIn,
                attempt_id,
                error: None,
            };
            self.push_state();
            return Ok(AppleLoginStart {
                authorize_url,
                attempt_id,
                uses_custom_redirect: true,
            });
        }

        let loopback = LoopbackCallback::bind(self.config.callback_port)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                self.state.auth = AppleAuthView {
                    status: AppleAuthStatus::LoggedOut,
                    attempt_id: self.login_seq,
                    error: Some(msg.clone()),
                };
                self.push_state();
                AppleFfiError::Auth { message: msg }
            })?;

        let oidc = self.config.oidc_config(loopback.redirect_uri());
        let temp_store: Arc<dyn TokenStore> = Arc::new(MemoryTokenStore::new());
        let auth = Authenticator::new(oidc.clone(), temp_store);
        let flow = auth.begin_login();
        let prompt = self.force_login_prompt.then_some("login");
        let authorize_url =
            flow.authorize_url_with_prompt(prompt)
                .map_err(|e| AppleFfiError::Auth {
                    message: e.to_string(),
                })?;
        if let Err(err) = validate_external_url(&authorize_url) {
            drop(loopback);
            self.state.auth = AppleAuthView {
                status: AppleAuthStatus::LoggedOut,
                attempt_id: self.login_seq,
                error: Some(err.to_string()),
            };
            self.push_state();
            return Err(err);
        }

        self.login_seq = self.login_seq.saturating_add(1);
        let attempt_id = self.login_seq;
        let timeout = self.config.login_timeout;
        let tx = self.self_tx.clone();
        let (cancel_tx, mut cancel_rx) = watch::channel(false);

        let task = tokio::spawn(async move {
            let outcome = tokio::select! {
                _ = cancel_rx.changed() => return,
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
            authorize_url: authorize_url.clone(),
            uses_custom_redirect: false,
            custom_slot: None,
            custom_waiter: None,
            cancel_tx,
            tasks: vec![task],
        });
        self.state.auth = AppleAuthView {
            status: AppleAuthStatus::LoggingIn,
            attempt_id,
            error: None,
        };
        self.push_state();
        Ok(AppleLoginStart {
            authorize_url,
            attempt_id,
            uses_custom_redirect: false,
        })
    }

    fn handle_complete_callback(
        &mut self,
        callback_url: String,
        reply: oneshot::Sender<Result<(), AppleFfiError>>,
    ) {
        let Some(active) = self.active_login.as_mut() else {
            let _ = reply.send(Err(AppleFfiError::InvalidState {
                message: "no active login flow".into(),
            }));
            return;
        };
        if !active.uses_custom_redirect {
            let _ = reply.send(Err(AppleFfiError::InvalidState {
                message: "active login uses loopback callback".into(),
            }));
            return;
        }
        if let Some(ref slot) = active.custom_slot {
            match slot.flow.parse_callback(&callback_url) {
                Ok(_) => {}
                Err(AuthError::CallbackMismatch) => {
                    let _ = reply.send(Err(AppleFfiError::Auth {
                        message: "ignored non-matching callback URL".into(),
                    }));
                    return;
                }
                Err(AuthError::StateMismatch) => {
                    // Keep custom_slot intact so a stale callback never aborts the active login.
                    let _ = reply.send(Err(AppleFfiError::Auth {
                        message: "ignored stale callback state".into(),
                    }));
                    return;
                }
                Err(err) => {
                    let slot = active.custom_slot.take().unwrap();
                    let attempt_id = active.attempt_id;
                    active.custom_waiter = Some(reply);
                    let _ = self.self_tx.send(ActorMsg::LoginFinished {
                        attempt_id,
                        oidc: slot.oidc,
                        result: Err(err),
                    });
                    return;
                }
            }
        } else {
            if self
                .config
                .custom_redirect_uri
                .as_deref()
                .is_some_and(|reg| !same_callback_endpoint(&callback_url, reg))
            {
                let _ = reply.send(Err(AppleFfiError::Auth {
                    message: "ignored non-matching callback URL".into(),
                }));
            } else {
                // Idempotent duplicate delivery (e.g. ASWebAuthenticationSession + .onOpenURL)
                let _ = reply.send(Ok(()));
            }
            return;
        }

        let slot = active.custom_slot.take().unwrap();
        let attempt_id = active.attempt_id;
        let mut cancel_rx = active.cancel_tx.subscribe();
        let tx = self.self_tx.clone();
        active.custom_waiter = Some(reply);

        let task = tokio::spawn(async move {
            let outcome = tokio::select! {
                _ = cancel_rx.changed() => return,
                res = slot.auth.complete_login(&slot.flow, &callback_url) => res,
            };
            let _ = tx.send(ActorMsg::LoginFinished {
                attempt_id,
                oidc: slot.oidc,
                result: outcome,
            });
        });
        active.tasks.push(task);
    }
}

fn same_callback_endpoint(callback_raw: &str, redirect_raw: &str) -> bool {
    let (Ok(cb), Ok(reg)) = (
        reqwest::Url::parse(callback_raw),
        reqwest::Url::parse(redirect_raw),
    ) else {
        return false;
    };
    cb.scheme() == reg.scheme()
        && cb.host_str() == reg.host_str()
        && cb.port_or_known_default() == reg.port_or_known_default()
        && cb.path() == reg.path()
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

fn map_lobby_err(err: LobbyError) -> AppleFfiError {
    AppleFfiError::Rpc {
        message: err.to_string(),
    }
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
    cmd: EngineCommand,
) -> Result<(), AppleFfiError> {
    match cmd {
        EngineCommand::Refresh => {
            engine.refresh().await.map_err(map_lobby_err)?;
            if let Some(active) = engine.snapshot().active_room {
                refresh_room_detail_in_bg(engine, generation, tx, &active.room_id).await;
            }
            Ok(())
        }
        EngineCommand::OnForeground => {
            let _ = engine.resume().await;
            let _ = engine.refresh().await;
            if let Some(active) = engine.snapshot().active_room {
                refresh_room_detail_in_bg(engine, generation, tx, &active.room_id).await;
            }
            Ok(())
        }
        EngineCommand::ClaimInitialHandle { handle } => engine
            .claim_initial_handle(handle.trim().trim_start_matches('@'))
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::AcceptTerms { version } => engine
            .accept_terms(version.as_deref())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::BlockUser { user } => engine
            .block_user(user.trim())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::UnblockUser { user } => engine
            .unblock_user(user.trim())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::UpdateDisplayName { display_name } => engine
            .update_display_name(display_name.as_deref())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::SetMyPresence {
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
                .map_err(map_lobby_err)
        }
        EngineCommand::ClearMyPresence => engine.clear_my_presence().await.map_err(map_lobby_err),
        EngineCommand::CreateOrg {
            handle,
            display_name,
        } => engine
            .create_organization(
                handle.trim().trim_start_matches('@'),
                display_name.as_deref(),
            )
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::GetOrgDetail { handle } => {
            let detail = engine.organization(&handle).await.map_err(map_lobby_err)?;
            let _ = tx.send(ActorMsg::OrgDetailFetched {
                generation,
                handle,
                detail,
            });
            Ok(())
        }
        EngineCommand::InviteOrgMember { handle, user, role } => {
            engine
                .invite_org_member(&handle, &user, &role)
                .await
                .map_err(map_lobby_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        EngineCommand::AcceptOrgInvite { handle } => engine
            .accept_org_invite(&handle)
            .await
            .map_err(map_lobby_err),
        EngineCommand::CancelOrgInvite { handle, user } => {
            engine
                .cancel_org_invite(&handle, &user)
                .await
                .map_err(map_lobby_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        EngineCommand::RemoveOrgMember { handle, user } => {
            engine
                .remove_org_member(&handle, &user)
                .await
                .map_err(map_lobby_err)?;
            refresh_org_detail(engine, generation, tx, &handle).await;
            Ok(())
        }
        EngineCommand::CreateRoom { name, org } => engine
            .create_room(&name, org.as_deref())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::GetRoomDetail { room_id } => {
            let detail = engine.room_detail(&room_id).await.map_err(map_lobby_err)?;
            let _ = tx.send(ActorMsg::RoomDetailFetched {
                generation,
                room_id,
                detail: Some(detail),
            });
            Ok(())
        }
        EngineCommand::InviteRoomMember { room_id, user } => {
            engine
                .invite_room_member(&room_id, &user)
                .await
                .map_err(map_lobby_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        EngineCommand::AcceptRoomInvite { room_id } => engine
            .accept_room_invite(&room_id)
            .await
            .map_err(map_lobby_err),
        EngineCommand::CancelRoomInvite { room_id, user } => {
            engine
                .cancel_room_invite(&room_id, &user)
                .await
                .map_err(map_lobby_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        EngineCommand::RemoveRoomMember { room_id, user } => {
            engine
                .remove_room_member(&room_id, &user)
                .await
                .map_err(map_lobby_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        EngineCommand::AddMachine { room_id, node_id } => {
            engine
                .add_machine(&room_id, &node_id)
                .await
                .map_err(map_lobby_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        EngineCommand::RemoveMachine { room_id, node_id } => {
            engine
                .remove_machine(&room_id, &node_id)
                .await
                .map_err(map_lobby_err)?;
            refresh_room_detail_in_bg(engine, generation, tx, &room_id).await;
            Ok(())
        }
        EngineCommand::SelectRoom { room_id } => {
            engine
                .select_room(room_id.as_deref())
                .await
                .map_err(map_lobby_err)?;
            if let Some(id) = room_id {
                refresh_room_detail_in_bg(engine, generation, tx, &id).await;
            }
            Ok(())
        }
        EngineCommand::MarkRead { room_id, seq } => {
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
                    .map_err(map_lobby_err)
            } else {
                Ok(())
            }
        }
        EngineCommand::SendMessage {
            room_id,
            body,
            target,
        } => engine
            .send_message(&room_id, &body, target.as_deref())
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::DeleteMessage { room_id, msg_id } => engine
            .delete_message(&room_id, &msg_id)
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
        EngineCommand::CreateField {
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
                .map_err(map_lobby_err)
        }
        EngineCommand::DeleteField { field } => engine
            .delete_field(&field)
            .await
            .map(|_| ())
            .map_err(map_lobby_err),
    }
}

fn validate_canonical_field_address(raw: &str) -> Result<&str, AppleFfiError> {
    let reject = || AppleFfiError::InvalidUrl {
        message: format!("invalid field canonical address '{raw}'"),
    };
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\\'))
    {
        return Err(reject());
    }
    let Some(rest) = raw.strip_prefix('@') else {
        return Err(reject());
    };
    let Some((handle, slug)) = rest.split_once('~') else {
        return Err(reject());
    };
    let valid_seg = |s: &str| {
        (1..=63).contains(&s.len())
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !valid_seg(handle) || !valid_seg(slug) {
        return Err(reject());
    }
    Ok(raw)
}

/// UniFFI Object managing an internal multi-thread Tokio runtime, PKCE login, and `LobbyEngine`.
#[derive(uniffi::Object)]
pub struct AppleHubController {
    public_web_url: String,
    settings_url: String,
    shared_state: Arc<RwLock<AppleHostState>>,
    tx: mpsc::UnboundedSender<ActorMsg>,
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
    #[cfg(test)]
    last_authenticator: Arc<Mutex<Option<Arc<Authenticator>>>>,
}

impl AppleHubController {
    /// Rust-only constructor allowing custom `ReconnectPolicy` in fast integration tests.
    pub fn with_reconnect(
        config: AppleHubConfig,
        listener: Box<dyn AppleHubListener>,
        reconnect: ReconnectPolicy,
    ) -> Result<Arc<Self>, AppleFfiError> {
        Self::with_reconnect_and_token_store(config, listener, reconnect, None)
    }

    /// Rust-only constructor allowing custom `ReconnectPolicy` and optional `TokenStore`.
    pub fn with_reconnect_and_token_store(
        config: AppleHubConfig,
        listener: Box<dyn AppleHubListener>,
        reconnect: ReconnectPolicy,
        token_store: Option<Arc<dyn TokenStore>>,
    ) -> Result<Arc<Self>, AppleFfiError> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

        let resolved = ResolvedConfig::from_ffi(config, reconnect)?;
        let public_web_url = resolved.public_web_url.clone();
        let settings_url = resolved.settings_url()?;

        std::fs::create_dir_all(&resolved.data_dir).map_err(|e| AppleFfiError::Storage {
            message: format!("failed to create data_dir: {e}"),
        })?;
        let prefs = UiPrefs::load(&resolved.ui_prefs_path());
        let token_store =
            token_store.unwrap_or_else(|| Arc::new(FileTokenStore::new(resolved.tokens_path())));
        let cursors = Arc::new(
            FileCursorStore::open_recovering(resolved.cursors_path()).map_err(|e| {
                AppleFfiError::Storage {
                    message: format!("failed to open cursors.json: {e}"),
                }
            })?,
        );
        let presence_prefs = Arc::new(
            FilePresencePrefStore::open_recovering(resolved.presence_prefs_path()).map_err(
                |e| AppleFfiError::Storage {
                    message: format!("failed to open presence-prefs.json: {e}"),
                },
            )?,
        );

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("chronista-apple-hub")
            .enable_all()
            .build()
            .map_err(|e| AppleFfiError::InvalidState {
                message: format!("failed to start tokio runtime: {e}"),
            })?;

        let initial_state = AppleHostState {
            auth: AppleAuthView {
                status: AppleAuthStatus::LoggedOut,
                attempt_id: 0,
                error: None,
            },
            hub: AppleHubInfo {
                unison_endpoint: resolved.unison_endpoint.clone(),
                public_web_url: resolved.public_web_url.clone(),
                fields_ui_enabled: resolved.fields_ui_enabled,
            },
            theme: prefs.theme,
            snapshot: AppleSnapshot::default(),
            active_room_detail: None,
            org_details: HashMap::new(),
            room_progress: HashMap::new(),
        };
        let shared_state = Arc::new(RwLock::new(initial_state.clone()));

        let (notify_tx, mut notify_rx) = mpsc::unbounded_channel::<ListenerPush>();
        let notify_worker = runtime.spawn(async move {
            while let Some(item) = notify_rx.recv().await {
                match item {
                    ListenerPush::State(mut latest) => {
                        let mut next_event = None;
                        while let Ok(more) = notify_rx.try_recv() {
                            match more {
                                ListenerPush::State(newer) => latest = newer,
                                ListenerPush::Event(ev) => {
                                    next_event = Some(ev);
                                    break;
                                }
                            }
                        }
                        listener.on_state(*latest);
                        if let Some(ev) = next_event {
                            listener.on_event(*ev);
                        }
                    }
                    ListenerPush::Event(event) => listener.on_event(*event),
                }
            }
        });

        let (self_tx, rx) = mpsc::unbounded_channel();
        let tx = self_tx.clone();
        let shared_for_actor = Arc::clone(&shared_state);
        #[cfg(test)]
        let last_authenticator = Arc::new(Mutex::new(None));
        #[cfg(test)]
        let last_auth_for_actor = Arc::clone(&last_authenticator);

        runtime.spawn(async move {
            let mut actor = AppleHubActor {
                config: resolved,
                token_store,
                cursors,
                presence_prefs,
                shared_state: shared_for_actor,
                notify_tx: Some(notify_tx),
                notify_worker: Some(notify_worker),
                self_tx,
                rx,
                state: initial_state,
                login_seq: 0,
                active_login: None,
                force_login_prompt: false,
                engine_gen: 0,
                active_engine: None,
                #[cfg(test)]
                last_authenticator: last_auth_for_actor,
            };
            actor.restore_saved_session();
            actor.run().await;
        });

        Ok(Arc::new(Self {
            public_web_url,
            settings_url,
            shared_state,
            tx,
            runtime: Mutex::new(Some(runtime)),
            #[cfg(test)]
            last_authenticator,
        }))
    }

    async fn send_rpc(&self, command: EngineCommand) -> Result<(), AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::Rpc { command, reply })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }
}

#[uniffi::export]
impl AppleHubController {
    #[uniffi::constructor]
    pub fn new(
        config: AppleHubConfig,
        listener: Box<dyn AppleHubListener>,
    ) -> Result<Arc<Self>, AppleFfiError> {
        Self::with_reconnect(config, listener, ReconnectPolicy::default())
    }

    #[uniffi::constructor]
    pub fn new_with_secret_store(
        config: AppleHubConfig,
        listener: Box<dyn AppleHubListener>,
        secret_store: Box<dyn AppleSecretStore>,
    ) -> Result<Arc<Self>, AppleFfiError> {
        let token_store: Arc<dyn TokenStore> = Arc::new(CallbackTokenStore(secret_store));
        Self::with_reconnect_and_token_store(
            config,
            listener,
            ReconnectPolicy::default(),
            Some(token_store),
        )
    }

    /// Returns the latest cached `AppleHostState` synchronously without blocking on I/O.
    pub fn state(&self) -> AppleHostState {
        self.shared_state
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Returns the validated `/settings` web URL (`https://` or loopback `http://`).
    pub fn settings_url(&self) -> String {
        self.settings_url.clone()
    }

    /// Validates `@handle~slug` and returns the external `/@handle~slug` venue URL.
    pub fn field_venue_url(&self, canonical_address: String) -> Result<String, AppleFfiError> {
        let addr = validate_canonical_field_address(&canonical_address)?;
        let candidate = format!("{}/{}", self.public_web_url.trim_end_matches('/'), addr);
        validate_external_url(&candidate).map(|u| u.into())
    }

    /// Notifies the controller that the iOS / visionOS scene transitioned to `.active`.
    pub fn on_foreground(&self) {
        let _ = self.tx.send(ActorMsg::OnForeground);
    }

    pub async fn set_theme(&self, theme: String) -> Result<String, AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::SetTheme { theme, reply })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    /// Starts PKCE login (binding `LoopbackCallback` on `127.0.0.1:<callback_port>` unless
    /// `custom_redirect_uri` is configured) and returns the validated `AppleLoginStart` metadata
    /// (`authorize_url`, monotonic `attempt_id`, and `uses_custom_redirect`).
    pub async fn start_login(&self) -> Result<AppleLoginStart, AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::StartLogin { reply })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    /// Completes a custom-scheme PKCE login (`tech.anycreative.hub://callback?code=...&state=...`).
    pub async fn complete_callback_url(&self, callback_url: String) -> Result<(), AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::CompleteCallbackUrl {
                callback_url,
                reply,
            })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    /// Cancels an active PKCE login attempt and immediately releases any bound loopback port.
    pub async fn cancel_login(&self) {
        let (reply, rx) = oneshot::channel();
        if self
            .tx
            .send(ActorMsg::CancelLogin {
                attempt_id: None,
                reply,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }

    /// Cancels a specific PKCE login attempt if and only if `attempt_id` is still the active attempt.
    pub async fn cancel_login_attempt(&self, attempt_id: u64) {
        let (reply, rx) = oneshot::channel();
        if self
            .tx
            .send(ActorMsg::CancelLogin {
                attempt_id: Some(attempt_id),
                reply,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }

    /// Clears presence, stops `LobbyEngine`, revokes token refresh writes, and removes `tokens.json`.
    pub async fn logout(&self) -> Result<(), AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::Logout { reply })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    /// Deletes the Hub account and user data on the server (preserving shared Creo ID),
    /// then stops `LobbyEngine`, revokes token refresh writes, and wipes local `tokens.json`,
    /// `cursors.json`, and `presence-prefs.json`. Leaves local state intact if the server rejects.
    pub async fn delete_account(&self) -> Result<(), AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::DeleteAccount { reply })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    pub async fn refresh(&self) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::Refresh).await
    }

    pub async fn claim_initial_handle(&self, handle: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::ClaimInitialHandle { handle })
            .await
    }

    pub async fn accept_terms(&self, version: Option<String>) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::AcceptTerms { version }).await
    }

    pub async fn block_user(&self, user: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::BlockUser { user }).await
    }

    pub async fn unblock_user(&self, user: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::UnblockUser { user }).await
    }

    pub async fn report_message(
        &self,
        room_id: String,
        msg_id: String,
        reason: AppleReportReason,
        detail: Option<String>,
    ) -> Result<AppleReportReceipt, AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::ReportContent {
                input: ReportInput {
                    target_kind: "message".into(),
                    room_id: Some(room_id),
                    msg_id: Some(msg_id),
                    target_user: None,
                    reason: reason.into(),
                    detail,
                },
                reply,
            })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    pub async fn report_user(
        &self,
        user: String,
        reason: AppleReportReason,
        detail: Option<String>,
    ) -> Result<AppleReportReceipt, AppleFfiError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ActorMsg::ReportContent {
                input: ReportInput {
                    target_kind: "user".into(),
                    room_id: None,
                    msg_id: None,
                    target_user: Some(user),
                    reason: reason.into(),
                    detail,
                },
                reply,
            })
            .map_err(|_| AppleFfiError::InvalidState {
                message: "controller is shut down".into(),
            })?;
        rx.await.map_err(|_| AppleFfiError::InvalidState {
            message: "controller is shut down".into(),
        })?
    }

    pub async fn update_display_name(
        &self,
        display_name: Option<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::UpdateDisplayName { display_name })
            .await
    }

    pub async fn set_my_presence(
        &self,
        status_text: Option<String>,
        app: Option<String>,
        visibility: AppleVisibility,
        audience_groups: Vec<String>,
        audience_users: Vec<String>,
        audience_machines: Vec<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::SetMyPresence {
            status_text,
            app,
            visibility: visibility.into(),
            audience_groups,
            audience_users,
            audience_machines,
        })
        .await
    }

    pub async fn clear_my_presence(&self) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::ClearMyPresence).await
    }

    pub async fn create_org(
        &self,
        handle: String,
        display_name: Option<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::CreateOrg {
            handle,
            display_name,
        })
        .await
    }

    pub async fn get_org_detail(&self, handle: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::GetOrgDetail { handle }).await
    }

    pub async fn invite_org_member(
        &self,
        handle: String,
        user: String,
        role: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::InviteOrgMember { handle, user, role })
            .await
    }

    pub async fn accept_org_invite(&self, handle: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::AcceptOrgInvite { handle })
            .await
    }

    pub async fn cancel_org_invite(
        &self,
        handle: String,
        user: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::CancelOrgInvite { handle, user })
            .await
    }

    pub async fn remove_org_member(
        &self,
        handle: String,
        user: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::RemoveOrgMember { handle, user })
            .await
    }

    pub async fn create_room(
        &self,
        name: String,
        org: Option<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::CreateRoom { name, org }).await
    }

    pub async fn get_room_detail(&self, room_id: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::GetRoomDetail { room_id })
            .await
    }

    pub async fn invite_room_member(
        &self,
        room_id: String,
        user: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::InviteRoomMember { room_id, user })
            .await
    }

    pub async fn accept_room_invite(&self, room_id: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::AcceptRoomInvite { room_id })
            .await
    }

    pub async fn cancel_room_invite(
        &self,
        room_id: String,
        user: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::CancelRoomInvite { room_id, user })
            .await
    }

    pub async fn remove_room_member(
        &self,
        room_id: String,
        user: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::RemoveRoomMember { room_id, user })
            .await
    }

    pub async fn add_machine(&self, room_id: String, node_id: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::AddMachine { room_id, node_id })
            .await
    }

    pub async fn remove_machine(
        &self,
        room_id: String,
        node_id: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::RemoveMachine { room_id, node_id })
            .await
    }

    pub async fn select_room(&self, room_id: Option<String>) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::SelectRoom { room_id }).await
    }

    pub async fn mark_read(&self, room_id: String, seq: u64) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::MarkRead { room_id, seq })
            .await
    }

    pub async fn send_message(
        &self,
        room_id: String,
        body: String,
        target: Option<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::SendMessage {
            room_id,
            body,
            target,
        })
        .await
    }

    pub async fn delete_message(
        &self,
        room_id: String,
        msg_id: String,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::DeleteMessage { room_id, msg_id })
            .await
    }

    pub async fn create_field(
        &self,
        handle: Option<String>,
        slug: String,
        title: String,
        description: Option<String>,
        visibility: AppleVisibility,
        room_id: Option<String>,
    ) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::CreateField {
            handle,
            slug,
            title,
            description,
            visibility: visibility.into(),
            room_id,
        })
        .await
    }

    pub async fn delete_field(&self, field: String) -> Result<(), AppleFfiError> {
        self.send_rpc(EngineCommand::DeleteField { field }).await
    }

    /// Stops `LobbyEngine` while preserving saved tokens and cursors on disk.
    pub async fn shutdown(&self) {
        let (reply, rx) = oneshot::channel();
        if self.tx.send(ActorMsg::Shutdown { reply }).is_ok() {
            let _ = rx.await;
        }
    }

    /// Synchronously requests `LobbyEngine` stop and waits up to `TERMINATE_SHUTDOWN_TIMEOUT` for reply.
    /// Does not lock `self.runtime` and both sends and awaits on a separate OS thread so calling from
    /// UIKit's main thread or even a controller runtime worker cannot stall on LIFO scheduling; idempotent after shutdown.
    pub fn shutdown_blocking(&self) {
        let tx = self.tx.clone();
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        std::thread::spawn(move || {
            let (reply, rx) = oneshot::channel();
            if tx.send(ActorMsg::Shutdown { reply }).is_ok() {
                let _ = rx.blocking_recv();
            }
            let _ = done_tx.send(());
        });
        let _ = done_rx.recv_timeout(TERMINATE_SHUTDOWN_TIMEOUT);
    }

    /// Waits (bounded to `REFRESH_SHUTDOWN_TIMEOUT`) for any current-generation in-flight refresh
    /// to finish saving or clearing tokens, without stopping `LobbyEngine`.
    pub async fn wait_for_in_flight_refresh(&self) {
        let (reply, rx) = oneshot::channel();
        if self
            .tx
            .send(ActorMsg::WaitInFlightRefresh { reply })
            .is_ok()
        {
            let _ = rx.await;
        }
    }
}

impl Drop for AppleHubController {
    fn drop(&mut self) {
        let (reply, rx) = oneshot::channel();
        let sent = self.tx.send(ActorMsg::Shutdown { reply }).is_ok();
        if let Some(rt) = self
            .runtime
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            let shutdown_rt = move || {
                if sent {
                    rt.block_on(async move {
                        let _ = tokio::time::timeout(CONTROLLER_DROP_SHUTDOWN_TIMEOUT, rx).await;
                    });
                }
                rt.shutdown_timeout(Duration::from_millis(250));
            };
            if tokio::runtime::Handle::try_current().is_ok() {
                std::thread::spawn(shutdown_rt);
            } else {
                shutdown_rt();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::post};
    use serde_json::json;

    #[tokio::test]
    async fn revocable_token_store_blocks_in_flight_refresh_from_recreating_tokens_after_logout() {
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
            "chronista-apple-revocable-token-test-{}-{}",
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

        gate.revoke();
        file_store.clear().unwrap();
        assert!(!tokens_path.exists());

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

    struct ChannelListener {
        state_tx: mpsc::UnboundedSender<AppleHostState>,
        event_tx: mpsc::UnboundedSender<AppleHostEvent>,
    }

    impl AppleHubListener for ChannelListener {
        fn on_state(&self, state: AppleHostState) {
            let _ = self.state_tx.send(state);
        }

        fn on_event(&self, event: AppleHostEvent) {
            let _ = self.event_tx.send(event);
        }
    }

    #[tokio::test]
    async fn graceful_shutdown_waits_for_in_flight_rotating_refresh_and_persists_new_token() {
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
                "chronista-apple-shutdown-rt-{is_logout}-{}-{}",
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

            let mut cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
            cfg.unison_endpoint = "127.0.0.1:1".into();
            cfg.oidc_issuer = issuer;
            cfg.connect_timeout_secs = 5;

            let (state_tx, _state_rx) = mpsc::unbounded_channel();
            let (event_tx, _event_rx) = mpsc::unbounded_channel();
            let entered_wait = entered.notified();
            let ctrl = AppleHubController::with_reconnect(
                cfg,
                Box::new(ChannelListener { state_tx, event_tx }),
                ReconnectPolicy::default(),
            )
            .unwrap();
            entered_wait.await;

            if is_logout {
                ctrl.logout().await.unwrap();
                assert!(!tokens_path.exists());
                let auth = ctrl
                    .last_authenticator
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                    .expect("engine authenticator recorded");
                release.notify_waiters();
                auth.wait_for_in_flight_refresh().await;
                assert!(
                    !tokens_path.exists(),
                    "logout() must prevent in-flight rotating refresh from recreating tokens.json"
                );
                ctrl.shutdown().await;
            } else {
                let shutdown_ctrl = Arc::clone(&ctrl);
                let mut shutdown_task = tokio::spawn(async move { shutdown_ctrl.shutdown().await });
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
    async fn drop_without_explicit_shutdown_waits_for_in_flight_rotating_refresh() {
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
                        "access_token": "at-drop-2",
                        "refresh_token": "rt-drop-2",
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
            "chronista-apple-drop-rt-{}-{}",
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
                access_token: "at-drop-1".into(),
                refresh_token: Some("rt-drop-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let mut cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
        cfg.unison_endpoint = "127.0.0.1:1".into();
        cfg.oidc_issuer = issuer;
        cfg.connect_timeout_secs = 5;

        let (state_tx, _state_rx) = mpsc::unbounded_channel();
        let (event_tx, _event_rx) = mpsc::unbounded_channel();
        let entered_wait = entered.notified();
        let ctrl = AppleHubController::with_reconnect(
            cfg,
            Box::new(ChannelListener { state_tx, event_tx }),
            ReconnectPolicy::default(),
        )
        .unwrap();
        entered_wait.await;

        // Drop on a dedicated non-Tokio thread without calling shutdown() explicitly.
        let (dropped_tx, mut dropped_rx) = oneshot::channel();
        let drop_thread = std::thread::spawn(move || {
            drop(ctrl);
            let _ = dropped_tx.send(());
        });
        tokio::select! {
            _ = &mut dropped_rx => panic!("Drop returned before in-flight rotating refresh finished"),
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        release.notify_waiters();
        tokio::time::timeout(Duration::from_secs(2), dropped_rx)
            .await
            .expect("drop completed within 2s")
            .expect("drop thread completed without panic");
        tokio::task::spawn_blocking(move || drop_thread.join().unwrap())
            .await
            .unwrap();

        let saved = file_store
            .load()
            .unwrap()
            .expect("Drop must persist rotated refresh token");
        assert_eq!(saved.access_token, "at-drop-2");
        assert_eq!(saved.refresh_token.as_deref(), Some("rt-drop-2"));

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn shutdown_blocking_waits_for_in_flight_rotating_refresh_from_non_tokio_thread() {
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
                        "access_token": "at-term-2",
                        "refresh_token": "rt-term-2",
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
            "chronista-apple-term-rt-{}-{}",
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
                access_token: "at-term-1".into(),
                refresh_token: Some("rt-term-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let mut cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
        cfg.unison_endpoint = "127.0.0.1:1".into();
        cfg.oidc_issuer = issuer;
        cfg.connect_timeout_secs = 5;

        let (state_tx, _state_rx) = mpsc::unbounded_channel();
        let (event_tx, _event_rx) = mpsc::unbounded_channel();
        let entered_wait = entered.notified();
        let ctrl = AppleHubController::with_reconnect(
            cfg,
            Box::new(ChannelListener { state_tx, event_tx }),
            ReconnectPolicy::default(),
        )
        .unwrap();
        entered_wait.await;

        let (done_tx, mut done_rx) = oneshot::channel();
        let term_ctrl = Arc::clone(&ctrl);
        let term_thread = std::thread::spawn(move || {
            term_ctrl.shutdown_blocking();
            let _ = done_tx.send(());
        });
        tokio::select! {
            _ = &mut done_rx => panic!("shutdown_blocking returned before in-flight refresh finished"),
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), done_rx)
            .await
            .expect("shutdown_blocking completed within 2s")
            .expect("shutdown_blocking thread completed without panic");
        tokio::task::spawn_blocking(move || term_thread.join().unwrap())
            .await
            .unwrap();

        let saved = file_store
            .load()
            .unwrap()
            .expect("shutdown_blocking must persist rotated refresh token");
        assert_eq!(saved.access_token, "at-term-2");
        assert_eq!(saved.refresh_token.as_deref(), Some("rt-term-2"));

        // Second call is idempotent and returns immediately.
        let idempotent_ctrl = Arc::clone(&ctrl);
        let (second_tx, second_rx) = oneshot::channel();
        let second_thread = std::thread::spawn(move || {
            idempotent_ctrl.shutdown_blocking();
            let _ = second_tx.send(());
        });
        tokio::time::timeout(Duration::from_millis(500), second_rx)
            .await
            .expect("second shutdown_blocking must return immediately")
            .expect("second shutdown_blocking thread completed");
        tokio::task::spawn_blocking(move || second_thread.join().unwrap())
            .await
            .unwrap();

        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn shutdown_blocking_from_controller_worker_completes_without_lifo_stall() {
        let dir = std::env::temp_dir().join(format!(
            "chronista-apple-worker-term-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
        let (state_tx, _state_rx) = mpsc::unbounded_channel();
        let (event_tx, _event_rx) = mpsc::unbounded_channel();
        let ctrl = AppleHubController::with_reconnect(
            cfg,
            Box::new(ChannelListener { state_tx, event_tx }),
            ReconnectPolicy::default(),
        )
        .unwrap();

        // Synchronize that the actor is running, processed a message, and parked in `rx.recv()`.
        let theme = ctrl.state().theme;
        ctrl.set_theme(theme).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;

        let handle = ctrl
            .runtime
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .handle()
            .clone();
        let worker_ctrl = Arc::clone(&ctrl);
        let worker_task = handle.spawn(async move {
            worker_ctrl.shutdown_blocking();
        });
        tokio::time::timeout(Duration::from_secs(1), worker_task)
            .await
            .expect("shutdown_blocking from controller worker must finish well before 4s timeout")
            .unwrap();

        assert!(matches!(
            ctrl.refresh().await,
            Err(AppleFfiError::InvalidState { message }) if message == "controller is shut down"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn wait_for_in_flight_refresh_flushes_without_stopping_engine() {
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
                        "access_token": "at-bg-2",
                        "refresh_token": "rt-bg-2",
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
            "chronista-apple-bg-rt-{}-{}",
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
                access_token: "at-bg-1".into(),
                refresh_token: Some("rt-bg-1".into()),
                id_token: None,
                token_type: "Bearer".into(),
                scope: None,
                expires_at: Some(1),
            })
            .unwrap();

        let mut cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
        cfg.unison_endpoint = "127.0.0.1:1".into();
        cfg.oidc_issuer = issuer;
        cfg.connect_timeout_secs = 5;

        let (state_tx, _state_rx) = mpsc::unbounded_channel();
        let (event_tx, _event_rx) = mpsc::unbounded_channel();
        let entered_wait = entered.notified();
        let ctrl = AppleHubController::with_reconnect(
            cfg,
            Box::new(ChannelListener { state_tx, event_tx }),
            ReconnectPolicy::default(),
        )
        .unwrap();
        entered_wait.await;

        let mut flush = std::pin::pin!(ctrl.wait_for_in_flight_refresh());
        tokio::select! {
            _ = &mut flush => panic!("wait_for_in_flight_refresh returned before refresh finished"),
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        // FIFO mailbox check: SetTheme is queued after WaitInFlightRefresh, so replying promptly
        // proves WaitInFlightRefresh does not block the actor loop.
        let theme = ctrl.state().theme;
        tokio::time::timeout(Duration::from_millis(500), ctrl.set_theme(theme))
            .await
            .expect("actor loop must remain responsive while WaitInFlightRefresh is pending")
            .unwrap();
        release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), flush)
            .await
            .expect("flush completed within 2s");

        let saved = file_store
            .load()
            .unwrap()
            .expect("background flush must persist rotated refresh token");
        assert_eq!(saved.access_token, "at-bg-2");
        assert_eq!(saved.refresh_token.as_deref(), Some("rt-bg-2"));

        // Active engine must remain alive (`Rpc("not connected to the hub")`, not `InvalidState`).
        assert!(matches!(
            ctrl.refresh().await,
            Err(AppleFfiError::Rpc { message }) if message == "not connected to the hub"
        ));
        ctrl.shutdown().await;
        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn transient_429_refresh_does_not_trigger_duplicate_token_check_or_logout() {
        use axum::http::StatusCode;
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
            "chronista-apple-429-dedup-{}-{}",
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

        let mut cfg = AppleHubConfig::with_data_dir(dir.to_string_lossy().into_owned());
        cfg.unison_endpoint = "127.0.0.1:1".into();
        cfg.oidc_issuer = issuer;
        cfg.connect_timeout_secs = 5;

        let (state_tx, mut state_rx) = mpsc::unbounded_channel();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let ctrl = AppleHubController::with_reconnect(
            cfg,
            Box::new(ChannelListener { state_tx, event_tx }),
            ReconnectPolicy {
                initial: Duration::from_secs(30),
                max: Duration::from_secs(30),
                jitter: 0.0,
            },
        )
        .unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut saw_auth_fail = false;
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout_at(deadline, event_rx.recv()).await {
                Ok(Some(AppleHostEvent::AuthenticationFailed { .. })) => {
                    saw_auth_fail = true;
                    break;
                }
                Ok(Some(_)) => {}
                _ => break,
            }
        }
        assert!(saw_auth_fail, "must emit transient AuthenticationFailed");

        ctrl.shutdown().await;
        while let Ok(state) = state_rx.try_recv() {
            assert_ne!(
                state.auth.status,
                AppleAuthStatus::LoggedOut,
                "transient 429 must not log out"
            );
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
}
