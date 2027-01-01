//! Unison（QUIC）1 本で Hub と話すロビーの状態エンジン。
//!
//! actor 1 つが接続・購読・自己気配・アクティブ Room を持ち、UI には
//! `watch::Receiver<LobbySnapshot>`（最新状態）と `broadcast::Receiver<LobbyEvent>`（通知）を渡す。
//! 管理系 RPC（Org / Room / Machine）は接続中のセッションを呼び出し側のタスクで直接使い、終わったら一覧を再同期する。
//! Quint `formal/quint/lobby.qnt` の `run_connection`（再接続ごとの自己気配再送と after_seq 再購読）と
//! `RoomRevoked` の即時パージに対応する。Related: `mem_1ChrGL9eBVKgCicPsq64Lx`。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use chronista_hub_sdk::{
    Audience, BlockedUser, CreateFieldRequest, DiscoveredNode, FieldRecord, HumanSummary,
    MeProfile, Organization, OrganizationDetail, PresenceDelta, PresenceKind,
    PresenceUpsertRequest, ReportInput, ReportReceipt, Room, RoomDetail, RoomMessage,
    RoomStreamEvent, SdkError, SenderKind, UnisonAccountSession, UnisonFieldsSession,
    UnisonFrontDoorSession, UnisonNodesSession, UnisonPresenceSession, UnisonPresenceSubscription,
    UnisonRoomSubscription, UnisonRoomsSession, Visibility,
};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use unison::ProtocolClient;
use unison::network::{
    ClientConnectionEvent, ClientConnectionEventReceiver, QuicClient, TrustAnchors,
};

use crate::auth::{AccessTokenSource, AuthError};
use crate::cursor::{CursorStore, MemoryCursorStore};
use crate::persist::StoreError;
use crate::presence::{
    MemoryPresencePrefStore, PresencePrefStore, default_desired_presence,
    sanitize_presence_for_membership,
};
use crate::snapshot::{
    ConnectionStatus, DesiredPresence, LobbyEvent, LobbySnapshot, RoomBuffer, Roster,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LobbyError {
    /// 未接続（再接続待ち・一時停止中）。
    Offline,
    /// エンジンが停止している。
    Closed,
    /// Hub が要求を拒否した（`{ error }` 応答）。
    Hub(String),
    Transport(String),
    Auth(AuthError),
    Store(StoreError),
    RoomRevoked {
        room_id: String,
    },
    InvalidInput(String),
}

impl std::fmt::Display for LobbyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => f.write_str("not connected to the hub"),
            Self::Closed => f.write_str("lobby engine is shut down"),
            Self::Hub(m) => write!(f, "hub: {m}"),
            Self::Transport(m) => write!(f, "transport: {m}"),
            Self::Auth(e) => write!(f, "{e}"),
            Self::Store(e) => write!(f, "{e}"),
            Self::RoomRevoked { room_id } => write!(f, "access to room {room_id} was revoked"),
            Self::InvalidInput(m) => write!(f, "invalid input: {m}"),
        }
    }
}

impl std::error::Error for LobbyError {}

impl From<SdkError> for LobbyError {
    fn from(e: SdkError) -> Self {
        match e {
            SdkError::Transport(m) => Self::Transport(m),
            SdkError::Protocol(m) => Self::Hub(m),
            SdkError::Http { message, .. } => Self::Hub(message),
        }
    }
}

impl From<StoreError> for LobbyError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// jitter 付き指数バックオフ。`attempt` は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReconnectPolicy {
    pub initial: Duration,
    pub max: Duration,
    /// 0.0..=1.0。遅延に ±jitter の比率で乱数を掛ける。
    pub jitter: f64,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(500),
            max: Duration::from_secs(30),
            jitter: 0.2,
        }
    }
}

impl ReconnectPolicy {
    pub fn delay(&self, attempt: u32) -> Duration {
        let exp = attempt.saturating_sub(1).min(20);
        let base = self.initial.saturating_mul(1u32 << exp).min(self.max);
        let jitter = self.jitter.clamp(0.0, 1.0);
        let factor = 1.0 + jitter * (rand::random::<f64>() * 2.0 - 1.0);
        base.mul_f64(factor.max(0.0)).min(self.max)
    }
}

/// エンドポイント・TLS の信頼点・トークン・カーソル保存先・バックオフを注入する。
#[derive(Clone)]
pub struct LobbyConfig {
    /// `host:port`（例 `[::1]:4433`）。
    pub endpoint: String,
    pub trust: TrustAnchors,
    pub tokens: Arc<dyn AccessTokenSource>,
    pub cursors: Arc<dyn CursorStore>,
    pub presence_prefs: Arc<dyn PresencePrefStore>,
    /// 初回起動時（`presence_prefs` が未選択のとき）、参加中の全 Org / Channel への `shared`
    /// （未参加なら `private`）を自動で立てる。
    pub auto_default_presence: bool,
    pub reconnect: ReconnectPolicy,
    /// 1 回の接続試行（トークン取得・接続・初期同期）の上限。
    pub connect_timeout: Duration,
    /// 保存済み既読カーソルがあるとき、その手前に表示する既読履歴の件数（0..=200）。
    pub history_page: usize,
}

impl LobbyConfig {
    pub fn new(endpoint: impl Into<String>, tokens: Arc<dyn AccessTokenSource>) -> Self {
        Self {
            endpoint: endpoint.into(),
            trust: TrustAnchors::System,
            tokens,
            cursors: Arc::new(MemoryCursorStore::new()),
            presence_prefs: Arc::new(MemoryPresencePrefStore::new()),
            auto_default_presence: false,
            reconnect: ReconnectPolicy::default(),
            connect_timeout: Duration::from_secs(15),
            history_page: 50,
        }
    }

    pub fn with_trust(mut self, trust: TrustAnchors) -> Self {
        self.trust = trust;
        self
    }

    pub fn with_cursors(mut self, cursors: Arc<dyn CursorStore>) -> Self {
        self.cursors = cursors;
        self
    }

    pub fn with_presence_prefs(mut self, prefs: Arc<dyn PresencePrefStore>) -> Self {
        self.presence_prefs = prefs;
        self
    }

    pub fn with_auto_default_presence(mut self, enabled: bool) -> Self {
        self.auto_default_presence = enabled;
        self
    }

    pub fn with_reconnect(mut self, policy: ReconnectPolicy) -> Self {
        self.reconnect = policy;
        self
    }

    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    pub fn with_history_page(mut self, n: usize) -> Self {
        self.history_page = n.min(200);
        self
    }
}

struct Link {
    client: ProtocolClient,
    account: UnisonAccountSession,
    rooms: UnisonRoomsSession,
    presence: UnisonPresenceSession,
    nodes: Option<UnisonNodesSession>,
    fields: Option<UnisonFieldsSession>,
    front_door: Option<UnisonFrontDoorSession>,
}

type Reply<T> = oneshot::Sender<Result<T, LobbyError>>;

enum Command {
    Refresh(Reply<()>),
    SetMe(Box<MeProfile>, Reply<()>),
    UserBlocked(BlockedUser, Reply<()>),
    UserUnblocked(String, Reply<()>),
    SetPresence(Option<DesiredPresence>, bool, Reply<()>),
    SelectRoom(Option<String>, Reply<()>),
    MarkRead(u64, Reply<u64>),
    DeleteAccount(Reply<()>),
    Suspend(Reply<()>),
    Resume(Reply<()>),
    Shutdown(Reply<()>),
}

pub struct LobbyEngine {
    commands: mpsc::Sender<Command>,
    shutdown_tx: watch::Sender<bool>,
    snapshot: watch::Receiver<LobbySnapshot>,
    events: broadcast::Sender<LobbyEvent>,
    link: Arc<RwLock<Option<Arc<Link>>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl LobbyEngine {
    /// tokio runtime の中で呼ぶ。接続は背景で始まり、`snapshot().connection` で状態が見える。
    pub fn start(config: LobbyConfig) -> Self {
        let (commands, rx) = mpsc::channel(64);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (snapshot_tx, snapshot) = watch::channel(LobbySnapshot::default());
        let (events, _) = broadcast::channel(256);
        let link = Arc::new(RwLock::new(None));
        let actor = Actor {
            cfg: config,
            commands: rx,
            shutdown_rx,
            snapshot: snapshot_tx,
            events: events.clone(),
            link_slot: Arc::clone(&link),
            link: None,
            conn_events: None,
            presence_sub: None,
            room_sub: None,
            state: State::default(),
            phase: Phase::Waiting {
                at: Instant::now(),
                attempt: 0,
            },
            ever_connected: false,
        };
        let task = tokio::spawn(actor.run());
        Self {
            commands,
            shutdown_tx,
            snapshot,
            events,
            link,
            task: Mutex::new(Some(task)),
        }
    }

    pub fn snapshot(&self) -> LobbySnapshot {
        self.snapshot.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<LobbySnapshot> {
        self.snapshot.clone()
    }

    pub fn events(&self) -> broadcast::Receiver<LobbyEvent> {
        self.events.subscribe()
    }

    async fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Result<T, LobbyError> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(make(tx))
            .await
            .map_err(|_| LobbyError::Closed)?;
        rx.await.map_err(|_| LobbyError::Closed)?
    }

    fn link(&self) -> Result<Arc<Link>, LobbyError> {
        self.link
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or(LobbyError::Offline)
    }

    /// Org / Room 一覧と自分のプロフィールを Hub から取り直す（招待の着信確認など）。
    pub async fn refresh(&self) -> Result<(), LobbyError> {
        self.request(Command::Refresh).await
    }

    async fn after_admin<T>(&self, value: T) -> Result<T, LobbyError> {
        self.refresh().await?;
        Ok(value)
    }

    pub async fn claim_initial_handle(&self, handle: &str) -> Result<MeProfile, LobbyError> {
        let link = self.link()?;
        let me = match link.account.claim_initial_handle(handle).await {
            Ok(me) => me,
            Err(err) => {
                // 別端末や Web /settings で取得済みのとき（同時競合の Taken を含む）、古い me.handle == None のまま Step 2 に行き詰まらないよう取り直す。
                let msg = err.to_string().to_ascii_lowercase();
                if (msg.contains("handle already set")
                    || msg.contains("handle is taken or reserved"))
                    && let Ok(fresh_me) = link.account.get_me().await
                    && fresh_me.handle.is_some()
                {
                    let _ = self
                        .request(|r| Command::SetMe(Box::new(fresh_me), r))
                        .await;
                }
                return Err(err.into());
            }
        };
        self.request(|r| Command::SetMe(Box::new(me.clone()), r))
            .await?;
        Ok(me)
    }

    pub async fn update_display_name(
        &self,
        display_name: Option<&str>,
    ) -> Result<MeProfile, LobbyError> {
        let me = self
            .link()?
            .account
            .update_display_name(display_name)
            .await?;
        self.request(|r| Command::SetMe(Box::new(me.clone()), r))
            .await?;
        Ok(me)
    }

    /// Accept the current Terms of Use / EULA (protocol 0.21.0, STORE-2).
    pub async fn accept_terms(&self, version: Option<&str>) -> Result<MeProfile, LobbyError> {
        let me = self.link()?.account.accept_terms(version).await?;
        self.request(|r| Command::SetMe(Box::new(me.clone()), r))
            .await?;
        Ok(me)
    }

    /// Block a user bidirectionally and immediately strip their messages/presence from snapshot.
    pub async fn block_user(&self, user: &str) -> Result<BlockedUser, LobbyError> {
        let blocked = self.link()?.account.block_user(user).await?;
        self.request(|r| Command::UserBlocked(blocked.clone(), r))
            .await?;
        let _ = self.refresh().await;
        Ok(blocked)
    }

    /// Unblock a previously blocked user and refresh active room/presence.
    pub async fn unblock_user(&self, user: &str) -> Result<bool, LobbyError> {
        let unblocked = self.link()?.account.unblock_user(user).await?;
        self.request(|r| {
            Command::UserUnblocked(user.trim().trim_start_matches('@').to_string(), r)
        })
        .await?;
        let _ = self.refresh().await;
        Ok(unblocked)
    }

    pub async fn list_blocked_users(&self) -> Result<Vec<BlockedUser>, LobbyError> {
        Ok(self.link()?.account.list_blocked_users().await?)
    }

    pub async fn report_content(&self, input: &ReportInput) -> Result<ReportReceipt, LobbyError> {
        Ok(self.link()?.account.report_content(input).await?)
    }

    /// Deletes the caller's Hub account and user data on the server (preserving shared Creo ID).
    pub async fn delete_account(&self) -> Result<(), LobbyError> {
        self.request(Command::DeleteAccount).await
    }

    pub async fn create_organization(
        &self,
        handle: &str,
        display_name: Option<&str>,
    ) -> Result<Organization, LobbyError> {
        let org = self
            .link()?
            .rooms
            .create_organization(handle, display_name)
            .await?;
        self.after_admin(org).await
    }

    pub async fn organization(&self, handle: &str) -> Result<OrganizationDetail, LobbyError> {
        Ok(self.link()?.rooms.organization(handle).await?)
    }

    pub async fn invite_org_member(
        &self,
        handle: &str,
        user: &str,
        role: &str,
    ) -> Result<(), LobbyError> {
        self.link()?
            .rooms
            .invite_organization_member(handle, user, role)
            .await?;
        self.after_admin(()).await
    }

    pub async fn accept_org_invite(&self, handle: &str) -> Result<(), LobbyError> {
        self.link()?
            .rooms
            .accept_organization_invite(handle)
            .await?;
        self.after_admin(()).await
    }

    pub async fn cancel_org_invite(&self, handle: &str, user: &str) -> Result<(), LobbyError> {
        self.link()?
            .rooms
            .cancel_organization_invite(handle, user)
            .await?;
        self.after_admin(()).await
    }

    pub async fn remove_org_member(&self, handle: &str, user: &str) -> Result<(), LobbyError> {
        self.link()?
            .rooms
            .remove_organization_member(handle, user)
            .await?;
        self.after_admin(()).await
    }

    pub async fn create_room(&self, name: &str, org: Option<&str>) -> Result<Room, LobbyError> {
        let room = self.link()?.rooms.create_room(name, org).await?;
        self.after_admin(room).await
    }

    pub async fn room_detail(&self, room_id: &str) -> Result<RoomDetail, LobbyError> {
        Ok(self.link()?.rooms.room(room_id).await?)
    }

    pub async fn invite_room_member(&self, room_id: &str, user: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.invite_room_member(room_id, user).await?;
        self.after_admin(()).await
    }

    pub async fn accept_room_invite(&self, room_id: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.accept_room_invite(room_id).await?;
        self.after_admin(()).await
    }

    pub async fn cancel_room_invite(&self, room_id: &str, user: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.cancel_room_invite(room_id, user).await?;
        self.after_admin(()).await
    }

    pub async fn remove_room_member(&self, room_id: &str, user: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.remove_room_member(room_id, user).await?;
        self.after_admin(()).await
    }

    pub async fn add_machine(&self, room_id: &str, node_id: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.add_machine(room_id, node_id).await?;
        self.after_admin(()).await
    }

    pub async fn remove_machine(&self, room_id: &str, node_id: &str) -> Result<(), LobbyError> {
        self.link()?.rooms.remove_machine(room_id, node_id).await?;
        self.after_admin(()).await
    }

    pub async fn create_field(&self, req: &CreateFieldRequest) -> Result<FieldRecord, LobbyError> {
        let link = self.link()?;
        let fields = link
            .fields
            .as_ref()
            .ok_or_else(|| LobbyError::Hub("fields channel not supported by hub".into()))?;
        let created = fields.create_field(req).await?;
        self.after_admin(created).await
    }

    pub async fn delete_field(&self, field: &str) -> Result<bool, LobbyError> {
        let link = self.link()?;
        let fields = link
            .fields
            .as_ref()
            .ok_or_else(|| LobbyError::Hub("fields channel not supported by hub".into()))?;
        let deleted = fields.delete_field(field).await?;
        self.after_admin(deleted).await
    }

    /// 自分の扉を開ける。接続中なら即 Upsert し、以後は再接続のたびに自動で再送する。
    pub async fn set_my_presence(
        &self,
        summary: HumanSummary,
        visibility: Visibility,
        audience: Option<Audience>,
    ) -> Result<(), LobbyError> {
        let audience = match visibility {
            Visibility::Shared => Some(audience.ok_or_else(|| {
                LobbyError::InvalidInput("shared presence needs an audience".into())
            })?),
            Visibility::Public | Visibility::Private => None,
        };
        let desired = DesiredPresence {
            summary,
            visibility,
            audience,
        };
        self.request(|r| Command::SetPresence(Some(desired), true, r))
            .await
    }

    /// 扉を閉じる（猶予なしの Leave）。明示オフとして永続化し、再接続・再起動しても勝手に再点灯しない。
    pub async fn clear_my_presence(&self) -> Result<(), LobbyError> {
        self.request(|r| Command::SetPresence(None, true, r)).await
    }

    /// ログアウト時にライブ在席カードだけを即座に消す。保存済みの公開範囲設定は上書きしない。
    pub async fn leave_my_presence_for_logout(&self) -> Result<(), LobbyError> {
        self.request(|r| Command::SetPresence(None, false, r)).await
    }

    /// `Some(room_id)` で保存済み既読カーソルから購読を開き、`None` で閉じる。
    pub async fn select_room(&self, room_id: Option<&str>) -> Result<(), LobbyError> {
        let room = room_id.map(str::to_string);
        self.request(|r| Command::SelectRoom(room, r)).await
    }

    /// 既読カーソルを進める（後退しない）。進めた後の既読 seq を返す。
    pub async fn mark_active_room_read(&self, seq: u64) -> Result<u64, LobbyError> {
        self.request(|r| Command::MarkRead(seq, r)).await
    }

    pub async fn send_message(
        &self,
        room_id: &str,
        body: &str,
        target: Option<&str>,
    ) -> Result<RoomMessage, LobbyError> {
        Ok(self
            .link()?
            .rooms
            .send_message(room_id, body, target, None)
            .await?)
    }

    pub async fn delete_message(
        &self,
        room_id: &str,
        msg_id: &str,
    ) -> Result<RoomMessage, LobbyError> {
        Ok(self
            .link()?
            .rooms
            .delete_message(room_id, msg_id, None)
            .await?)
    }

    /// 接続を切って自動再接続も止める（OS のバックグラウンド移行など）。状態とカーソルは保持する。
    pub async fn suspend(&self) -> Result<(), LobbyError> {
        self.request(Command::Suspend).await
    }

    /// 一時停止または再接続待ちから、すぐに接続を試みる。
    pub async fn resume(&self) -> Result<(), LobbyError> {
        self.request(Command::Resume).await
    }

    /// 接続を閉じてエンジンを止める。自分の在席は Hub 側で猶予に入る（扉を閉じるなら先に `clear_my_presence`）。
    pub async fn shutdown(&self) -> Result<(), LobbyError> {
        let _ = self.shutdown_tx.send(true);
        let result = self.request(Command::Shutdown).await;
        let task = self.task.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(task) = task {
            let _ = task.await;
        }
        match result {
            Err(LobbyError::Closed) | Ok(()) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Online,
    Waiting { at: Instant, attempt: u32 },
    Suspended,
    Deleted,
}

#[derive(Default)]
struct State {
    connection: ConnectionStatus,
    me: Option<MeProfile>,
    orgs: Vec<Organization>,
    org_invites: Vec<chronista_hub_sdk::Invite>,
    rooms: Vec<Room>,
    room_invites: Vec<chronista_hub_sdk::Invite>,
    discovered_nodes: Vec<DiscoveredNode>,
    room_machines: BTreeMap<String, Vec<String>>,
    field_records: Vec<FieldRecord>,
    blocked_users: Vec<BlockedUser>,
    front_door_show_presence: Option<bool>,
    roster: Roster,
    desired: Option<DesiredPresence>,
    /// `presence_prefs` から復元済み、またはこのセッション中にユーザーが明示操作済み。
    presence_explicit: bool,
    presence_loaded: bool,
    /// `usr_id` 取得前（未接続時）に行われた明示設定を、`get_me()` 完了後に保存する。
    pending_persist: bool,
    /// 未接続中に扉を閉じた。再接続時に Leave を送って猶予中のカードも消す。
    pending_leave: bool,
    selected: Option<String>,
    buffer: Option<RoomBuffer>,
}

enum Step {
    Command(Option<Command>),
    Presence(Result<Option<PresenceDelta>, SdkError>),
    Room(Result<Option<RoomStreamEvent>, SdkError>),
    Connection(Option<ClientConnectionEvent>),
    Connect,
}

enum Flow {
    Continue,
    Stop,
}

struct Actor {
    cfg: LobbyConfig,
    commands: mpsc::Receiver<Command>,
    shutdown_rx: watch::Receiver<bool>,
    snapshot: watch::Sender<LobbySnapshot>,
    events: broadcast::Sender<LobbyEvent>,
    link_slot: Arc<RwLock<Option<Arc<Link>>>>,
    link: Option<Arc<Link>>,
    conn_events: Option<ClientConnectionEventReceiver>,
    presence_sub: Option<UnisonPresenceSubscription>,
    room_sub: Option<UnisonRoomSubscription>,
    state: State,
    phase: Phase,
    ever_connected: bool,
}

async fn next_presence(
    sub: &mut Option<UnisonPresenceSubscription>,
) -> Result<Option<PresenceDelta>, SdkError> {
    match sub {
        Some(s) => s.next_event().await,
        None => std::future::pending().await,
    }
}

async fn next_room(
    sub: &mut Option<UnisonRoomSubscription>,
) -> Result<Option<RoomStreamEvent>, SdkError> {
    match sub {
        Some(s) => s.next_event().await,
        None => std::future::pending().await,
    }
}

async fn next_connection(
    rx: &mut Option<ClientConnectionEventReceiver>,
) -> Option<ClientConnectionEvent> {
    match rx {
        Some(r) => r.recv_skip_lagged().await.ok(),
        None => std::future::pending().await,
    }
}

/// 購読を開けない理由のうち、権限の喪失（退出・除名・Room 削除）を見分ける。
fn is_revocation(e: &LobbyError) -> bool {
    matches!(e, LobbyError::Hub(m)
        if m == "forbidden" || m == "not found" || m.contains("revoked before snapshot"))
}

fn presence_request(d: &DesiredPresence) -> PresenceUpsertRequest {
    let req = PresenceUpsertRequest::human(d.summary.clone());
    match d.visibility {
        Visibility::Public => req.public(),
        Visibility::Private => req.private(),
        Visibility::Shared => req.shared_with(d.audience.clone().unwrap_or_default()),
    }
}

impl Actor {
    async fn run(mut self) {
        self.publish();
        loop {
            let step = match self.phase {
                Phase::Online => tokio::select! {
                    c = self.commands.recv() => Step::Command(c),
                    e = next_presence(&mut self.presence_sub) => Step::Presence(e),
                    e = next_room(&mut self.room_sub) => Step::Room(e),
                    e = next_connection(&mut self.conn_events) => Step::Connection(e),
                },
                Phase::Waiting { at, .. } => {
                    let mut shutdown_rx = self.shutdown_rx.clone();
                    tokio::select! {
                        biased;
                        c = self.commands.recv() => Step::Command(c),
                        _ = shutdown_rx.wait_for(|&s| s) => Step::Command(None),
                        _ = tokio::time::sleep_until(at) => Step::Connect,
                    }
                }
                Phase::Suspended | Phase::Deleted => Step::Command(self.commands.recv().await),
            };
            let flow = match step {
                Step::Command(None) => Flow::Stop,
                Step::Command(Some(cmd)) => self.on_command(cmd).await,
                Step::Presence(r) => {
                    self.on_presence(r).await;
                    Flow::Continue
                }
                Step::Room(r) => {
                    self.on_room(r).await;
                    Flow::Continue
                }
                Step::Connection(Some(ClientConnectionEvent::Disconnected { reason })) => {
                    self.link_lost(reason).await;
                    Flow::Continue
                }
                Step::Connection(Some(ClientConnectionEvent::Connected { .. })) => Flow::Continue,
                Step::Connection(None) => {
                    self.link_lost("connection events closed".into()).await;
                    Flow::Continue
                }
                Step::Connect => {
                    self.try_connect().await;
                    Flow::Continue
                }
            };
            if matches!(flow, Flow::Stop) {
                self.drop_link().await;
                self.state.connection = ConnectionStatus::Disconnected;
                self.publish();
                return;
            }
        }
    }

    fn publish(&self) {
        let s = &self.state;
        self.snapshot.send_replace(LobbySnapshot {
            connection: s.connection,
            me: s.me.clone(),
            orgs: s.orgs.clone(),
            org_invites: s.org_invites.clone(),
            rooms: s.rooms.clone(),
            room_invites: s.room_invites.clone(),
            humans: s.roster.humans(),
            machines: s.roster.machines(),
            discovered_nodes: s.discovered_nodes.clone(),
            room_machines: s.room_machines.clone(),
            fields: s.roster.fields(),
            field_records: crate::snapshot::merge_field_liveness(
                &s.field_records,
                &s.roster.fields(),
            ),
            blocked_users: s.blocked_users.clone(),
            my_presence: s.desired.clone(),
            front_door_show_presence: s.front_door_show_presence,
            active_room: s.buffer.as_ref().map(RoomBuffer::view),
        });
    }

    fn emit(&self, event: LobbyEvent) {
        let _ = self.events.send(event);
    }

    fn online_link(&self) -> Option<Arc<Link>> {
        match self.phase {
            Phase::Online => self.link.clone(),
            _ => None,
        }
    }

    fn usr_id(&self) -> Option<String> {
        self.state.me.as_ref().map(|m| m.usr_id.clone())
    }

    async fn drop_link(&mut self) {
        *self.link_slot.write().unwrap_or_else(|p| p.into_inner()) = None;
        self.presence_sub = None;
        self.room_sub = None;
        self.conn_events = None;
        if let Some(b) = self.state.buffer.as_mut() {
            b.subscribed = false;
        }
        if let Some(link) = self.link.take() {
            let _ = link.client.disconnect().await;
        }
    }

    fn schedule_reconnect(&mut self, attempt: u32) {
        self.phase = Phase::Waiting {
            at: Instant::now() + self.cfg.reconnect.delay(attempt),
            attempt,
        };
        self.state.connection = ConnectionStatus::Reconnecting { attempt };
    }

    async fn link_lost(&mut self, reason: String) {
        if !matches!(self.phase, Phase::Online) {
            return;
        }
        tracing::info!(%reason, "lobby link lost; reconnecting");
        self.drop_link().await;
        self.schedule_reconnect(1);
        self.publish();
        self.emit(LobbyEvent::Disconnected { reason });
    }

    async fn try_connect(&mut self) {
        if *self.shutdown_rx.borrow() {
            return;
        }
        let Phase::Waiting { attempt, .. } = self.phase else {
            return;
        };
        let mut shutdown_rx = self.shutdown_rx.clone();
        let result = tokio::select! {
            biased;
            _ = shutdown_rx.wait_for(|&s| s) => None,
            timed = tokio::time::timeout(self.cfg.connect_timeout, self.run_connection()) => {
                Some(match timed {
                    Ok(r) => r,
                    Err(_) => Err(LobbyError::Transport("connect timed out".into())),
                })
            }
        };
        let Some(result) = result else {
            self.drop_link().await;
            return;
        };
        match result {
            Ok(()) => {
                let event = if self.ever_connected {
                    LobbyEvent::Reconnected
                } else {
                    LobbyEvent::Connected
                };
                self.ever_connected = true;
                self.publish();
                self.emit(event);
            }
            Err(e) => {
                tracing::debug!(error = %e, attempt, "lobby connect attempt failed");
                self.drop_link().await;
                if let LobbyError::Auth(a) = &e {
                    self.emit(LobbyEvent::AuthenticationFailed {
                        message: a.to_string(),
                        login_required: matches!(a, AuthError::LoginRequired),
                    });
                } else if matches!(&e, LobbyError::Transport(m) if m.contains("authentication denied"))
                {
                    self.emit(LobbyEvent::AuthenticationFailed {
                        message: e.to_string(),
                        login_required: false,
                    });
                }
                self.schedule_reconnect(attempt.saturating_add(1));
                self.publish();
            }
        }
    }

    /// 接続 → セッション → 本人・一覧 → 気配の購読 → 自己気配の復元 → アクティブ Room の after_seq 再購読。
    async fn run_connection(&mut self) -> Result<(), LobbyError> {
        let token = self
            .cfg
            .tokens
            .access_token()
            .await
            .map_err(LobbyError::Auth)?;
        let transport = QuicClient::builder()
            .trust_anchors(self.cfg.trust.clone())
            .build()
            .map_err(|e| LobbyError::Transport(e.to_string()))?;
        let client = ProtocolClient::new(transport);
        let conn_events = client.subscribe_connection_events();
        client
            .connect_with_credential(&self.cfg.endpoint, token.as_bytes())
            .await
            .map_err(|e| LobbyError::Transport(e.to_string()))?;
        let opened = async {
            Ok::<_, SdkError>((
                UnisonAccountSession::open(&client).await?,
                UnisonRoomsSession::open(&client).await?,
                UnisonPresenceSession::open(&client).await?,
            ))
        }
        .await;
        let (account, rooms, presence) = match opened {
            Ok(sessions) => sessions,
            Err(e) => {
                let _ = client.disconnect().await;
                return Err(e.into());
            }
        };
        let nodes = UnisonNodesSession::open(&client).await.ok();
        let fields = UnisonFieldsSession::open(&client).await.ok();
        let front_door = UnisonFrontDoorSession::open(&client).await.ok();
        let link = Arc::new(Link {
            client,
            account,
            rooms,
            presence,
            nodes,
            fields,
            front_door,
        });
        self.link = Some(Arc::clone(&link));
        self.conn_events = Some(conn_events);

        self.state.me = Some(link.account.get_me().await?);
        self.sync_lists(&link).await?;
        let (snapshot, sub) = UnisonPresenceSubscription::subscribe(&link.client, None).await?;
        self.state.roster.replace(snapshot);
        self.presence_sub = Some(sub);
        self.apply_initial_presence_policy();
        self.restore_presence(&link).await?;
        if let Some(room) = self.state.selected.clone() {
            match self.subscribe_room(&link, &room).await {
                Ok(()) => {}
                Err(e) if is_revocation(&e) => self.purge_room(&room, false).await,
                Err(e @ LobbyError::Transport(_)) => return Err(e),
                Err(e) => {
                    if let Some(b) = self.state.buffer.as_mut() {
                        b.subscribed = false;
                    }
                    self.emit(LobbyEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
        }
        *self.link_slot.write().unwrap_or_else(|p| p.into_inner()) = Some(link);
        self.phase = Phase::Online;
        self.state.connection = ConnectionStatus::Connected;
        Ok(())
    }

    async fn sync_lists(&mut self, link: &Arc<Link>) -> Result<(), LobbyError> {
        let orgs = link.rooms.list_organizations().await?;
        let rooms = link.rooms.list_rooms().await?;
        let next_ids: std::collections::BTreeSet<&str> =
            rooms.rooms.iter().map(|r| r.room_id.as_str()).collect();
        if let Some(usr) = self.usr_id() {
            for old in &self.state.rooms {
                if !next_ids.contains(old.room_id.as_str())
                    && let Err(e) = self.cfg.cursors.remove_room(&usr, &old.room_id)
                {
                    self.emit(LobbyEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
        }
        self.state.orgs = orgs.orgs;
        self.state.org_invites = orgs.invites;
        self.state.rooms = rooms.rooms;
        self.state.room_invites = rooms.invites;
        self.state.discovered_nodes = match &link.nodes {
            Some(nodes) => nodes.discover().await.unwrap_or_default(),
            None => Vec::new(),
        };
        let mut room_machines = BTreeMap::new();
        let mut join_set = tokio::task::JoinSet::new();
        for room in self
            .state
            .rooms
            .iter()
            .filter(|r| r.kind != "direct")
            .take(32)
        {
            let room_id = room.room_id.clone();
            let link_clone = Arc::clone(link);
            join_set.spawn(async move {
                link_clone
                    .rooms
                    .room(&room_id)
                    .await
                    .ok()
                    .map(|d| (room_id, d.machines))
            });
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok(Some((room_id, machines))) = res {
                room_machines.insert(room_id, machines);
            }
        }
        self.state.room_machines = room_machines;
        self.state.field_records = match &link.fields {
            Some(fields) => fields.list_fields(None).await.unwrap_or_default(),
            None => Vec::new(),
        };
        if let Ok(list) = link.account.list_blocked_users().await {
            self.state.blocked_users = list;
        }
        self.state.front_door_show_presence = match (
            &link.front_door,
            self.state.me.as_ref().and_then(|m| m.handle.as_deref()),
        ) {
            (Some(fd), Some(handle)) => fd
                .get_front_door(handle, Some(1), None)
                .await
                .ok()
                .map(|d| d.toggles.show_presence),
            _ => None,
        };
        Ok(())
    }

    fn flush_pending_presence_pref(&mut self) {
        if !self.state.pending_persist {
            return;
        }
        let Some(usr) = self.usr_id() else {
            return;
        };
        self.state.pending_persist = false;
        if let Err(e) = self
            .cfg
            .presence_prefs
            .set(&usr, self.state.desired.as_ref())
        {
            self.emit(LobbyEvent::Error {
                message: format!("presence prefs write: {e}"),
            });
        }
    }

    fn apply_initial_presence_policy(&mut self) {
        self.flush_pending_presence_pref();
        if self.state.pending_leave || self.state.presence_explicit {
            return;
        }
        if !self.state.presence_loaded
            && let Some(usr) = self.usr_id()
        {
            match self.cfg.presence_prefs.get(&usr) {
                Ok(Some(saved)) => {
                    self.state.desired = saved.map(|d| {
                        sanitize_presence_for_membership(d, &self.state.orgs, &self.state.rooms)
                    });
                    self.state.presence_explicit = true;
                    self.state.presence_loaded = true;
                    return;
                }
                Ok(None) => {
                    self.state.presence_loaded = true;
                }
                Err(e) => {
                    // Fail closed: 読取エラー時は意図しない広域公開（Shared）へ倒さない。
                    self.emit(LobbyEvent::Error {
                        message: format!("presence prefs read: {e}"),
                    });
                    self.state.presence_loaded = true;
                    return;
                }
            }
        }
        if self.cfg.auto_default_presence {
            self.state.desired = Some(default_desired_presence(
                &self.state.orgs,
                &self.state.rooms,
            ));
        }
    }

    /// 望む扉の状態を Hub に合わせる。Hub が拒否した場合は通知だけして接続は続ける。
    async fn restore_presence(&mut self, link: &Link) -> Result<(), LobbyError> {
        let result = match &self.state.desired {
            Some(d) => link.presence.upsert(&presence_request(d)).await.map(|_| ()),
            None if self.state.pending_leave => link
                .presence
                .leave(PresenceKind::Human, None)
                .await
                .map(|_| ()),
            None => return Ok(()),
        };
        match result.map_err(LobbyError::from) {
            Ok(()) => {
                self.state.pending_leave = false;
                Ok(())
            }
            Err(e @ LobbyError::Transport(_)) => Err(e),
            Err(e) => {
                self.emit(LobbyEvent::Error {
                    message: format!("presence restore: {e}"),
                });
                Ok(())
            }
        }
    }

    /// 保存済み既読カーソルを after_seq にして購読を開く。
    /// 再接続時も切断中のブロック反映を落とさないよう、サーバー側のフィルタ済み履歴からバッファを再構築する。
    async fn subscribe_room(&mut self, link: &Link, room: &str) -> Result<(), LobbyError> {
        let usr = self.usr_id().ok_or(LobbyError::Offline)?;
        let cursor = self.cfg.cursors.get(&usr, room)?.unwrap_or(0);
        let mut buffer = RoomBuffer::new(room.to_string(), cursor);
        self.room_sub = None;
        if cursor > 0 && self.cfg.history_page > 0 {
            let history = self.cfg.history_page;
            let page = link
                .rooms
                .list_messages(room, cursor.saturating_sub(history as u64), history)
                .await?;
            page.messages.into_iter().for_each(|m| buffer.merge(m));
        }
        let (snapshot, sub) =
            UnisonRoomSubscription::subscribe(&link.client, room, Some(cursor)).await?;
        snapshot.messages.into_iter().for_each(|m| buffer.merge(m));
        buffer.observe_last_seq(snapshot.last_seq);
        buffer.subscribed = true;
        self.state.buffer = Some(buffer);
        self.room_sub = Some(sub);
        Ok(())
    }

    /// revoked の当該 Room について、購読・メッセージキャッシュ・既読カーソルを同じ段で捨てる。
    async fn purge_room(&mut self, room: &str, resync: bool) {
        if self.state.selected.as_deref() == Some(room) {
            self.state.selected = None;
            self.room_sub = None;
        }
        if self
            .state
            .buffer
            .as_ref()
            .is_some_and(|b| b.room_id == room)
        {
            self.state.buffer = None;
        }
        if let Some(usr) = self.usr_id()
            && let Err(e) = self.cfg.cursors.remove_room(&usr, room)
        {
            self.emit(LobbyEvent::Error {
                message: e.to_string(),
            });
        }
        self.state.rooms.retain(|r| r.room_id != room);
        self.publish();
        if resync && let Some(link) = self.online_link() {
            match self.sync_lists(&link).await {
                Ok(()) => self.publish(),
                Err(e @ LobbyError::Transport(_)) => self.link_lost(e.to_string()).await,
                Err(e) => {
                    if let Some(b) = self.state.buffer.as_mut() {
                        b.subscribed = false;
                    }
                    self.emit(LobbyEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
        }
        self.emit(LobbyEvent::RoomRevoked {
            room_id: room.to_string(),
        });
    }

    async fn on_presence(&mut self, event: Result<Option<PresenceDelta>, SdkError>) {
        match event {
            Ok(Some(PresenceDelta::Upserted(card))) => {
                let is_machine = card.kind == PresenceKind::Machine;
                let unknown_club_field = card.kind == PresenceKind::ClubField
                    && !self
                        .state
                        .field_records
                        .iter()
                        .any(|r| r.canonical_address == card.id);
                self.state.roster.upsert(*card);
                if is_machine
                    && let Some(link) = self.online_link()
                    && let Some(nodes_ch) = &link.nodes
                    && let Ok(list) = nodes_ch.discover().await
                {
                    self.state.discovered_nodes = list;
                }
                if unknown_club_field
                    && let Some(link) = self.online_link()
                    && let Some(fields_ch) = &link.fields
                    && let Ok(list) = fields_ch.list_fields(None).await
                {
                    self.state.field_records = list;
                }
                self.publish();
            }
            Ok(Some(PresenceDelta::Removed { kind, id })) => {
                self.state.roster.remove(kind, &id);
                if kind == PresenceKind::Machine
                    && let Some(link) = self.online_link()
                    && let Some(nodes_ch) = &link.nodes
                    && let Ok(list) = nodes_ch.discover().await
                {
                    self.state.discovered_nodes = list;
                }
                self.publish();
            }
            Ok(None) => self.link_lost("presence stream closed".into()).await,
            Err(e) => self.link_lost(e.to_string()).await,
        }
    }

    async fn on_room(&mut self, event: Result<Option<RoomStreamEvent>, SdkError>) {
        match event {
            Ok(Some(RoomStreamEvent::Snapshot(s))) => {
                if let Some(b) = self.state.buffer.as_mut() {
                    let blocked = &self.state.blocked_users;
                    s.messages
                        .into_iter()
                        .filter(|m| {
                            !(m.sender_kind == SenderKind::Human
                                && blocked.iter().any(|u| u.usr_id == m.sender_id))
                        })
                        .for_each(|m| b.merge(m));
                    b.observe_last_seq(s.last_seq);
                }
                self.publish();
            }
            Ok(Some(RoomStreamEvent::VisibilityChanged { .. })) => {
                if let Some(room) = self.state.selected.clone() {
                    let _ = self.select_room(Some(room)).await;
                } else if let Some(link) = self.online_link()
                    && let Ok(list) = link.account.list_blocked_users().await
                {
                    self.state.blocked_users = list;
                }
                self.publish();
            }
            Ok(Some(RoomStreamEvent::Message(m))) => {
                if m.sender_kind == SenderKind::Human
                    && self
                        .state
                        .blocked_users
                        .iter()
                        .any(|u| u.usr_id == m.sender_id)
                {
                    return;
                }
                if let Some(b) = self.state.buffer.as_mut() {
                    b.merge((*m).clone());
                }
                self.publish();
                self.emit(LobbyEvent::MessageReceived {
                    room_id: m.room_id.clone(),
                    message: *m,
                });
            }
            Ok(Some(RoomStreamEvent::MessageDeleted(m))) => {
                if let Some(b) = self.state.buffer.as_mut() {
                    b.merge((*m).clone());
                }
                self.publish();
                self.emit(LobbyEvent::MessageDeleted {
                    room_id: m.room_id.clone(),
                    message: *m,
                });
            }
            Ok(Some(RoomStreamEvent::Revoked { room_id })) => {
                self.purge_room(&room_id, true).await;
            }
            Ok(None) => {
                // revoked 以外で閉じた（Hub 側の一時的な失敗など）場合は接続喪失扱いに倒し、バックオフ再接続に乗せる。
                self.link_lost("room subscription closed unexpectedly".into())
                    .await;
            }
            Err(SdkError::Transport(m)) => self.link_lost(m).await,
            Err(e) => {
                self.room_sub = None;
                if let Some(b) = self.state.buffer.as_mut() {
                    b.subscribed = false;
                }
                self.publish();
                self.emit(LobbyEvent::Error {
                    message: e.to_string(),
                });
            }
        }
    }

    async fn on_command(&mut self, cmd: Command) -> Flow {
        match cmd {
            Command::Refresh(reply) => {
                let result = match self.online_link() {
                    None => Err(LobbyError::Offline),
                    Some(link) => self.refresh(&link).await,
                };
                self.publish();
                let _ = reply.send(result);
            }
            Command::SetMe(me, reply) => {
                self.state.me = Some(*me);
                self.publish();
                let _ = reply.send(Ok(()));
            }
            Command::UserBlocked(blocked, reply) => {
                if !self
                    .state
                    .blocked_users
                    .iter()
                    .any(|u| u.usr_id == blocked.usr_id)
                {
                    self.state.blocked_users.insert(0, blocked.clone());
                }
                if let Some(b) = self.state.buffer.as_mut() {
                    b.messages.retain(|_, m| {
                        !(m.sender_kind == SenderKind::Human && m.sender_id == blocked.usr_id)
                    });
                }
                self.state.roster.remove_by_owner(&blocked.usr_id);
                if self.online_link().is_some()
                    && let Some(room) = self.state.selected.clone()
                {
                    let _ = self.select_room(Some(room)).await;
                }
                self.publish();
                let _ = reply.send(Ok(()));
            }
            Command::UserUnblocked(target, reply) => {
                self.state
                    .blocked_users
                    .retain(|u| u.usr_id != target && u.handle.as_deref() != Some(target.as_str()));
                if let Some(room) = self.state.selected.clone() {
                    let _ = self.select_room(Some(room)).await;
                }
                self.publish();
                let _ = reply.send(Ok(()));
            }
            Command::SetPresence(desired, persist, reply) => {
                let result = self.set_presence(desired, persist).await;
                self.publish();
                let _ = reply.send(result);
            }
            Command::SelectRoom(room, reply) => {
                let result = self.select_room(room).await;
                self.publish();
                let _ = reply.send(result);
            }
            Command::MarkRead(seq, reply) => {
                let result = self.mark_read(seq);
                self.publish();
                let _ = reply.send(result);
            }
            Command::DeleteAccount(reply) => {
                let result = match self.online_link() {
                    None => Err(LobbyError::Offline),
                    Some(link) => {
                        let timeout = self.cfg.connect_timeout.max(Duration::from_secs(15));
                        match tokio::time::timeout(timeout, link.account.delete_account()).await {
                            Ok(Ok(_)) => {
                                self.drop_link().await;
                                self.phase = Phase::Deleted;
                                self.state.connection = ConnectionStatus::Disconnected;
                                self.publish();
                                Ok(())
                            }
                            Ok(Err(e)) => Err(e.into()),
                            Err(_) => Err(LobbyError::Transport("delete account timed out".into())),
                        }
                    }
                };
                let _ = reply.send(result);
            }
            Command::Suspend(reply) => {
                if !matches!(self.phase, Phase::Suspended | Phase::Deleted) {
                    self.drop_link().await;
                    self.phase = Phase::Suspended;
                    self.state.connection = ConnectionStatus::Disconnected;
                    self.publish();
                    self.emit(LobbyEvent::Disconnected {
                        reason: "suspended".into(),
                    });
                }
                let _ = reply.send(Ok(()));
            }
            Command::Resume(reply) => {
                match self.phase {
                    Phase::Online | Phase::Deleted => {}
                    Phase::Suspended => {
                        self.phase = Phase::Waiting {
                            at: Instant::now(),
                            attempt: 0,
                        };
                        self.state.connection = ConnectionStatus::Connecting;
                    }
                    Phase::Waiting { attempt, .. } => {
                        self.phase = Phase::Waiting {
                            at: Instant::now(),
                            attempt,
                        };
                    }
                }
                self.publish();
                let _ = reply.send(Ok(()));
            }
            Command::Shutdown(reply) => {
                let _ = reply.send(Ok(()));
                return Flow::Stop;
            }
        }
        Flow::Continue
    }

    async fn refresh(&mut self, link: &Arc<Link>) -> Result<(), LobbyError> {
        let prev_desired = self.state.desired.clone();
        let result = async {
            self.state.me = Some(link.account.get_me().await?);
            self.sync_lists(link).await
        }
        .await;
        if result.is_ok() && self.cfg.auto_default_presence && !self.state.presence_explicit {
            self.apply_initial_presence_policy();
            if self.state.desired != prev_desired
                && let Err(LobbyError::Transport(m)) = self.restore_presence(link).await
            {
                self.link_lost(m).await;
            }
        }
        if let Err(LobbyError::Transport(m)) = &result {
            self.link_lost(m.clone()).await;
        }
        result
    }

    async fn set_presence(
        &mut self,
        desired: Option<DesiredPresence>,
        persist: bool,
    ) -> Result<(), LobbyError> {
        let previous = self.state.desired.clone();
        let prev_explicit = self.state.presence_explicit;
        self.state.desired = desired.clone();
        if persist {
            self.state.presence_explicit = true;
            self.state.presence_loaded = true;
        }
        let persist_pref = |this: &mut Self| {
            if !persist {
                return;
            }
            if let Some(usr) = this.usr_id() {
                this.state.pending_persist = false;
                if let Err(e) = this.cfg.presence_prefs.set(&usr, desired.as_ref()) {
                    this.emit(LobbyEvent::Error {
                        message: format!("presence prefs write: {e}"),
                    });
                }
            } else {
                this.state.pending_persist = true;
            }
        };
        let Some(link) = self.online_link() else {
            // 未接続: 次の接続で restore_presence が反映する。
            persist_pref(self);
            self.state.pending_leave = desired.is_none();
            return Ok(());
        };
        let result = match &desired {
            Some(d) => link.presence.upsert(&presence_request(d)).await.map(|_| ()),
            None => link
                .presence
                .leave(PresenceKind::Human, None)
                .await
                .map(|_| ()),
        };
        match result.map_err(LobbyError::from) {
            Ok(()) => {
                persist_pref(self);
                self.state.pending_leave = false;
                Ok(())
            }
            Err(LobbyError::Transport(m)) => {
                persist_pref(self);
                self.state.pending_leave = desired.is_none();
                self.link_lost(m).await;
                Ok(())
            }
            Err(e) => {
                self.state.desired = previous;
                self.state.presence_explicit = prev_explicit;
                Err(e)
            }
        }
    }

    async fn select_room(&mut self, room: Option<String>) -> Result<(), LobbyError> {
        self.room_sub = None;
        self.state.buffer = None;
        self.state.selected = room.clone();
        let Some(room) = room else {
            return Ok(());
        };
        let Some(link) = self.online_link() else {
            // 未接続: カーソルだけ読んでおき、次の接続で run_connection が購読を開く。
            let read = match self.usr_id() {
                Some(usr) => self.cfg.cursors.get(&usr, &room)?.unwrap_or(0),
                None => 0,
            };
            self.state.buffer = Some(RoomBuffer::new(room, read));
            return Ok(());
        };
        if let Ok(list) = link.account.list_blocked_users().await {
            self.state.blocked_users = list;
        }
        match self.subscribe_room(&link, &room).await {
            Ok(()) => Ok(()),
            Err(e) if is_revocation(&e) => {
                self.purge_room(&room, true).await;
                Err(LobbyError::RoomRevoked { room_id: room })
            }
            Err(LobbyError::Transport(m)) => {
                self.link_lost(m).await;
                Ok(())
            }
            Err(e) => {
                self.state.selected = None;
                self.state.buffer = None;
                Err(e)
            }
        }
    }

    fn mark_read(&mut self, seq: u64) -> Result<u64, LobbyError> {
        let usr = self.usr_id().ok_or(LobbyError::Offline)?;
        let buffer = self
            .state
            .buffer
            .as_mut()
            .ok_or_else(|| LobbyError::InvalidInput("no active room".into()))?;
        let seq = seq.min(delivered_seq_cap(buffer));
        let stored = self.cfg.cursors.advance(&usr, &buffer.room_id, seq)?;
        buffer.read_seq = buffer.read_seq.max(stored);
        Ok(buffer.read_seq)
    }
}

fn delivered_seq_cap(buffer: &RoomBuffer) -> u64 {
    buffer
        .messages
        .last_key_value()
        .map(|(&s, _)| s)
        .unwrap_or(0)
        .max(buffer.read_seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_with_bounded_jitter() {
        let p = ReconnectPolicy {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(2),
            jitter: 0.0,
        };
        assert_eq!(p.delay(1), Duration::from_millis(100));
        assert_eq!(p.delay(2), Duration::from_millis(200));
        assert_eq!(p.delay(4), Duration::from_millis(800));
        assert_eq!(p.delay(10), Duration::from_secs(2));
        assert_eq!(p.delay(u32::MAX), Duration::from_secs(2));
        let j = ReconnectPolicy { jitter: 0.5, ..p };
        for _ in 0..200 {
            let d = j.delay(3);
            assert!(
                d >= Duration::from_millis(200) && d <= Duration::from_millis(600),
                "{d:?}"
            );
        }
    }

    #[test]
    fn revocation_is_told_apart_from_other_refusals() {
        assert!(is_revocation(&LobbyError::Hub("forbidden".into())));
        assert!(is_revocation(&LobbyError::Hub("not found".into())));
        assert!(is_revocation(&LobbyError::Hub(
            "room subscription revoked before snapshot".into()
        )));
        assert!(!is_revocation(&LobbyError::Hub(
            "database unavailable".into()
        )));
        assert!(!is_revocation(&LobbyError::Transport("forbidden".into())));
    }

    #[test]
    fn presence_request_maps_visibility() {
        let d = DesiredPresence {
            summary: HumanSummary::default(),
            visibility: Visibility::Shared,
            audience: Some(Audience {
                groups: vec!["rm_1".into()],
                ..Default::default()
            }),
        };
        let r = presence_request(&d);
        assert_eq!(r.visibility, Visibility::Shared);
        assert_eq!(r.audience.unwrap().groups, vec!["rm_1"]);
        let p = presence_request(&DesiredPresence {
            visibility: Visibility::Public,
            audience: None,
            ..d
        });
        assert_eq!(p.visibility, Visibility::Public);
        assert!(p.audience.is_none());
    }

    #[test]
    fn delivered_cap_does_not_outrun_bounded_snapshot() {
        let mut b = RoomBuffer::new("rm_1".into(), 10);
        // 500 件未読のうち初回 snapshot で 11..=210 のみ届き lastSeq=500 が通知された状態
        b.observe_last_seq(500);
        assert_eq!(delivered_seq_cap(&b), 10);
        b.merge(RoomMessage {
            msg_id: "msg_210".into(),
            room_id: "rm_1".into(),
            seq: 210,
            sender_kind: chronista_hub_sdk::SenderKind::Human,
            sender_id: "usr_1".into(),
            body: Some("hi".into()),
            target: None,
            deleted: false,
            created_at: "t".into(),
            deleted_at: None,
            sender_handle: None,
        });
        assert_eq!(delivered_seq_cap(&b), 210);
    }
}
