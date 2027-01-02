use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Weak};

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::sync::{RwLock, watch};

use unison::ServerHandle;
use unison::network::cert::CertSource;
use unison::network::channel::UnisonChannel;
use unison::network::context::ConnectionContext;
use unison::network::{MessageType, NetworkError, ProtocolMessage, ProtocolServer, UnisonStream};

use crate::auth::Verifier;
use crate::config::UnisonCert;
use crate::model::Visibility;
use crate::presence::{
    Audience, Caller, MAX_ITEMS, MAX_TEXT, MachineSummary, PresenceError, PresenceHub,
    PresenceKind, PresenceRequest, PresenceSubscription, PresenceSummary, PresenceUpsert, Session,
    SessionId, ViewerContext, check_machine_owner, is_presence_id, resolve_audience,
    resolve_caller, resolve_upsert,
};
use crate::storage::{NodeRegistration, Storage};

const HUB_PROTOCOL_KDL: &str = include_str!("hub_protocol.kdl");

type RelayRegistry = Arc<RwLock<HashMap<String, Arc<ConnectionContext>>>>;

// nodes と presence の両チャネルが同じ接続の verified_machines を共有するための接続単位の状態。
struct ConnState {
    verification_gate: RwLock<()>,
    verified: std::sync::Mutex<BTreeSet<String>>,
    changed: watch::Sender<u64>,
}

impl ConnState {
    fn new() -> Self {
        Self {
            verification_gate: RwLock::new(()),
            verified: std::sync::Mutex::new(BTreeSet::new()),
            changed: watch::channel(0).0,
        }
    }

    fn verified(&self) -> BTreeSet<String> {
        self.verified
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn set_verified(&self, node_id: &str, on: bool) {
        let mut set = self.verified.lock().unwrap_or_else(|p| p.into_inner());
        let changed = if on {
            set.insert(node_id.to_string())
        } else {
            set.remove(node_id)
        };
        drop(set);
        if changed {
            self.changed.send_modify(|v| *v = v.wrapping_add(1));
        }
    }
}

type ConnEntry = (Weak<ConnectionContext>, Arc<ConnState>);

// ConnectionContext に拡張領域が無いため、Weak で引いて切断済みの接続は自然に捨てる。
#[derive(Clone, Default)]
struct ConnRegistry(Arc<std::sync::Mutex<Vec<ConnEntry>>>);

impl ConnRegistry {
    fn get(&self, ctx: &Arc<ConnectionContext>) -> Arc<ConnState> {
        let mut list = self.0.lock().unwrap_or_else(|p| p.into_inner());
        list.retain(|(w, _)| w.strong_count() > 0);
        if let Some((_, st)) = list
            .iter()
            .find(|(w, _)| w.upgrade().is_some_and(|c| Arc::ptr_eq(&c, ctx)))
        {
            return Arc::clone(st);
        }
        let st = Arc::new(ConnState::new());
        list.push((Arc::downgrade(ctx), Arc::clone(&st)));
        st
    }
}

#[derive(Debug, Clone)]
struct AuthedPrincipal {
    inner: crate::auth::Principal,
    auth_epoch: u64,
}

fn auth_principal(
    principal: Option<&unison::network::Principal>,
) -> Option<&crate::auth::Principal> {
    let p = principal?;
    if let Some(authed) = p.downcast_ref::<AuthedPrincipal>() {
        Some(&authed.inner)
    } else {
        p.downcast_ref::<crate::auth::Principal>()
    }
}

fn principal_auth_epoch(principal: Option<&unison::network::Principal>) -> Option<u64> {
    principal
        .and_then(|p| p.downcast_ref::<AuthedPrincipal>())
        .map(|a| a.auth_epoch)
}

fn is_revoked_principal(hub: &PresenceHub, principal: Option<&unison::network::Principal>) -> bool {
    principal_usr_id(principal).is_some_and(|sub| {
        hub.is_connection_revoked_for_sub(&sub, principal_auth_epoch(principal).unwrap_or(0))
    })
}

fn ensure_not_revoked(
    hub: &PresenceHub,
    principal: Option<&unison::network::Principal>,
) -> Result<()> {
    if is_revoked_principal(hub, principal) {
        anyhow::bail!("account deleted");
    }
    Ok(())
}

fn relay_status(status: &str, detail: &str) -> ProtocolMessage {
    ProtocolMessage::new_with_json(
        0,
        "status".to_string(),
        MessageType::Event,
        json!({ "status": status, "detail": detail }),
    )
    .unwrap_or_else(|_| {
        ProtocolMessage::new_encoded(0, "status".to_string(), MessageType::Event, Vec::new())
    })
}

fn relay_open(from: &str) -> ProtocolMessage {
    ProtocolMessage::new_with_json(
        0,
        "open".to_string(),
        MessageType::Event,
        json!({ "from": from }),
    )
    .unwrap_or_else(|_| {
        ProtocolMessage::new_encoded(0, "open".to_string(), MessageType::Event, Vec::new())
    })
}

async fn sync_relay_registry(
    registry: &RelayRegistry,
    ctx: &Arc<ConnectionContext>,
    method: &str,
    reply: &Value,
    registered: &mut Vec<String>,
) {
    let node = reply.get("node_id").and_then(|v| v.as_str());
    match (method, node) {
        ("Register", Some(w)) => {
            registry
                .write()
                .await
                .insert(w.to_string(), Arc::clone(ctx));
            if !registered.iter().any(|x| x == w) {
                registered.push(w.to_string());
            }
        }
        ("Unregister", Some(w))
            if reply
                .get("removed")
                .and_then(Value::as_u64)
                .is_some_and(|n| n > 0) =>
        {
            // cleanup と同様、再登録された別接続を巻き込まない。
            let mut reg = registry.write().await;
            if reg.get(w).is_some_and(|cur| Arc::ptr_eq(cur, ctx)) {
                reg.remove(w);
            }
            registered.retain(|x| x != w);
        }
        _ => {}
    }
}

// 再接続後の旧 QUIC セッション遅延終了で新接続を巻き込まないよう、同一 ConnectionContext のときだけ外す。
async fn cleanup_relay_registry(
    registry: &RelayRegistry,
    ctx: &Arc<ConnectionContext>,
    registered: &[String],
) {
    if registered.is_empty() {
        return;
    }
    let mut reg = registry.write().await;
    for w in registered {
        if reg.get(w).is_some_and(|cur| Arc::ptr_eq(cur, ctx)) {
            reg.remove(w);
        }
    }
}

// 認証済みオーナーの登録だけを machine の在席として載せ、その接続の verified_machines に入れる。
// RelayRegistry（物理、猶予 0 秒）とは別に、切断時は end_session で猶予に入る。
fn sync_node_presence(
    hub: &PresenceHub,
    conn: &ConnState,
    session: SessionId,
    method: &str,
    reply: &Value,
) {
    if reply.get("error").is_some() {
        return;
    }
    match method {
        "Register" => {
            let Some(node) = reply
                .get("node_id")
                .and_then(|v| v.as_str())
                .filter(|n| is_presence_id(n))
            else {
                return;
            };
            let Some(owner) = reply.get("owner").and_then(|v| v.as_str()) else {
                return;
            };
            let visibility = reply
                .get("visibility")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(Visibility::Private);
            let audience: Audience = reply
                .get("audience")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let fits = |s: &&str| s.chars().count() <= MAX_TEXT;
            let name = reply
                .get("name")
                .and_then(|v| v.as_str())
                .filter(fits)
                .map(str::to_string);
            let endpoints = reply
                .get("endpoints")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str())
                        .filter(fits)
                        .take(MAX_ITEMS)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            conn.set_verified(node, true);
            hub.upsert_authoritative(
                PresenceUpsert {
                    kind: PresenceKind::Machine,
                    id: node.to_string(),
                    owner: owner.to_string(),
                    visibility,
                    audience,
                    summary: PresenceSummary::Machine(MachineSummary {
                        name,
                        endpoints,
                        ..Default::default()
                    }),
                    handle: None,
                    display_name: None,
                },
                Session::Stream(session),
            );
        }
        "Unregister" => {
            let node = reply
                .get("node_id")
                .and_then(|v| v.as_str())
                .filter(|n| is_presence_id(n));
            let removed = reply.get("removed").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(node) = node {
                conn.set_verified(node, false);
                if removed > 0 {
                    hub.remove(PresenceKind::Machine, node);
                }
            }
            if removed > 0 {
                hub.bump_memberships();
            }
        }
        _ => {}
    }
}

// クライアントに DB の内部情報が漏れないよう、生のエラーは返さない。
fn error_reply(storage: &Storage, e: &anyhow::Error) -> Value {
    if crate::db::is_unavailable(e) {
        storage.db().kick();
        return json!({ "error": "database unavailable" });
    }
    json!({ "error": e.to_string() })
}

pub async fn spawn_unison(
    addr: &str,
    cert: UnisonCert,
    cert_out: Option<String>,
    verifier: Arc<dyn Verifier>,
    auth_required: bool,
    storage: Storage,
) -> Result<ServerHandle> {
    spawn_unison_with_presence(
        addr,
        cert,
        cert_out,
        verifier,
        auth_required,
        storage,
        PresenceHub::default(),
    )
    .await
}

// ServerHandle は drop で shutdown するため、呼び出し側で生存期間を保持する。
pub async fn spawn_unison_with_presence(
    addr: &str,
    cert: UnisonCert,
    cert_out: Option<String>,
    verifier: Arc<dyn Verifier>,
    auth_required: bool,
    storage: Storage,
    presence: PresenceHub,
) -> Result<ServerHandle> {
    let server = build_protocol_server(verifier, auth_required, storage, presence).await?;
    listen_unison(server, addr, cert, cert_out).await
}

/// 全チャネルを登録した `ProtocolServer`。raw QUIC・WebTransport・WebSocket `/unison` の入口が同じものを共有し、
/// 接続単位の状態（verified machines 等）と在席 Hub は入口に依らず同じ規則で扱われる。
pub async fn build_protocol_server(
    verifier: Arc<dyn Verifier>,
    auth_required: bool,
    storage: Storage,
    presence: PresenceHub,
) -> Result<Arc<ProtocolServer>> {
    build_protocol_server_with_moderation(
        verifier,
        auth_required,
        storage,
        presence,
        Arc::new(crate::moderation::ModerationPolicy::default()),
    )
    .await
}

pub async fn build_protocol_server_with_moderation(
    verifier: Arc<dyn Verifier>,
    auth_required: bool,
    storage: Storage,
    presence: PresenceHub,
    moderation: Arc<crate::moderation::ModerationPolicy>,
) -> Result<Arc<ProtocolServer>> {
    let server =
        ProtocolServer::with_identity("chronista-hub", crate::VERSION, "club.chronista.hub");
    server.enable_discovery(HUB_PROTOCOL_KDL).await?;

    {
        let verifier = verifier.clone();
        let product_tokens = crate::product_token::ProductTokenStore::new(storage.db().clone());
        let presence_for_auth = presence.clone();
        server
            .enable_auth(move |cred: Vec<u8>| {
                let verifier = verifier.clone();
                let product_tokens = product_tokens.clone();
                let presence_for_auth = presence_for_auth.clone();
                async move {
                    let tok = String::from_utf8(cred).ok()?;
                    if let Some(user) = verifier.verify_user_token(&tok) {
                        let principal: unison::network::Principal = Arc::new(AuthedPrincipal {
                            inner: user,
                            auth_epoch: presence_for_auth.account_deletion_epoch(),
                        });
                        return Some(principal);
                    }
                    if let Some(hash) = crate::product_token::ProductTokenStore::hash_of(&tok) {
                        return match product_tokens.verify_hash(&hash).await {
                            Ok(Some(_)) => {
                                let principal: unison::network::Principal =
                                    Arc::new(LiveProductToken { token_hash: hash });
                                Some(principal)
                            }
                            Ok(None) => None,
                            Err(e) => {
                                tracing::error!(
                                    error = %e,
                                    "product token verification failed during Unison handshake"
                                );
                                None
                            }
                        };
                    }
                    let app = verifier.verify_app_token(&tok)?;
                    let principal: unison::network::Principal = Arc::new(app);
                    Some(principal)
                }
            })
            .await;
    }

    let relay_registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));
    let conns = ConnRegistry::default();

    {
        let storage = storage.clone();
        let relay_registry = relay_registry.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        server
            .register_channel("nodes", move |ctx, stream| {
                let storage = storage.clone();
                let relay_registry = relay_registry.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                async move {
                    let channel = UnisonChannel::new(stream);
                    let session = hub.new_session();
                    let mut registered: Vec<String> = Vec::new();
                    let result = loop {
                        match channel.recv().await {
                            Ok(msg) if msg.msg_type == MessageType::Request => {
                                let payload = msg.payload_as_value().unwrap_or_default();
                                let principal = ctx.principal().await;
                                let live_nodes: HashSet<String> =
                                    relay_registry.read().await.keys().cloned().collect();
                                // Drop both lock guards before send_response so a stalled client
                                // cannot block identity_gate writers (and thus the whole server).
                                let reply = {
                                    let _verification = conn.verification_gate.write().await;
                                    let _identity = hub.identity_gate().read().await;
                                    let reply = handle_nodes(
                                        &storage,
                                        &hub,
                                        principal.as_ref(),
                                        auth_required,
                                        &msg.method,
                                        payload,
                                        &live_nodes,
                                        &conn.verified(),
                                    )
                                    .await
                                    .unwrap_or_else(|e| error_reply(&storage, &e));
                                    sync_relay_registry(
                                        &relay_registry,
                                        &ctx,
                                        &msg.method,
                                        &reply,
                                        &mut registered,
                                    )
                                    .await;
                                    sync_node_presence(&hub, &conn, session, &msg.method, &reply);
                                    reply
                                };
                                if channel
                                    .send_response(msg.id, &msg.method, &reply)
                                    .await
                                    .is_err()
                                {
                                    break Ok(());
                                }
                            }
                            Ok(_) => continue,
                            Err(e) if e.is_normal_close() => break Ok(()),
                            Err(e) => break Err(e),
                        }
                    };
                    cleanup_relay_registry(&relay_registry, &ctx, &registered).await;
                    hub.end_session(session);
                    result
                }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        server
            .register_channel("presence", move |ctx, stream| {
                let storage = storage.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                async move { serve_presence(storage, hub, conn, ctx, auth_required, stream).await }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        let moderation = moderation.clone();
        server
            .register_channel("rooms", move |ctx, stream| {
                let storage = storage.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                let moderation = moderation.clone();
                async move {
                    serve_rooms(storage, hub, conn, ctx, auth_required, moderation, stream).await
                }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        server
            .register_channel("frontdoor", move |ctx, stream| {
                let storage = storage.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                async move { serve_front_door(storage, hub, conn, ctx, stream).await }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        let moderation = moderation.clone();
        server
            .register_channel("account", move |ctx, stream| {
                let storage = storage.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                let moderation = moderation.clone();
                async move { serve_account(storage, hub, conn, ctx, moderation, stream).await }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        server
            .register_channel("fields", move |ctx, stream| {
                let storage = storage.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                async move { serve_fields(storage, hub, conn, ctx, stream).await }
            })
            .await;
    }

    {
        let storage = storage.clone();
        let relay_registry = relay_registry.clone();
        let hub = presence.clone();
        let conns = conns.clone();
        server
            .register_channel("relay", move |ctx, stream| {
                let storage = storage.clone();
                let relay_registry = relay_registry.clone();
                let hub = hub.clone();
                let conn = conns.get(&ctx);
                async move {
                    handle_relay(
                        &storage,
                        &hub,
                        &relay_registry,
                        &conn,
                        &ctx,
                        auth_required,
                        stream,
                    )
                    .await
                }
            })
            .await;
    }

    Ok(Arc::new(server))
}

/// raw QUIC の待ち受け（VP / ネイティブアプリ）。
pub async fn listen_unison(
    server: Arc<ProtocolServer>,
    addr: &str,
    cert: UnisonCert,
    cert_out: Option<String>,
) -> Result<ServerHandle> {
    let cert_source = build_cert_source(cert, cert_out.as_deref())?;
    let handle = server.listener(addr).cert(cert_source).spawn().await?;
    tracing::info!(
        %addr,
        "Unison surface listening (channels: unison.discovery, nodes, presence, rooms, frontdoor, account, fields, relay)"
    );
    Ok(handle)
}

/// ブラウザ向け WebTransport の待ち受け。raw QUIC と同じ証明書設定を使う（ブラウザが信頼できる証明書であること）。
/// 返す sender を drop すると止まる。
pub async fn listen_web_transport(
    server: Arc<ProtocolServer>,
    addr: &str,
    cert: UnisonCert,
) -> Result<tokio::sync::oneshot::Sender<()>> {
    listen_web_transport_with_addr(server, addr, cert)
        .await
        .map(|(_, tx)| tx)
}

/// [`listen_web_transport`] のバインド先 `SocketAddr`（`:0` 指定時の実ポート確認用）も返す版。
pub async fn listen_web_transport_with_addr(
    server: Arc<ProtocolServer>,
    addr: &str,
    cert: UnisonCert,
) -> Result<(std::net::SocketAddr, tokio::sync::oneshot::Sender<()>)> {
    let cert_source = build_cert_source(cert, None)?;
    let mut wt = unison::network::webtransport::WebTransportServer::new(server, cert_source);
    let addr: std::net::SocketAddr = addr
        .parse()
        .with_context(|| format!("HUB_WEBTRANSPORT_ADDR {addr}"))?;
    wt.bind(addr).await.context("bind WebTransport")?;
    let local_addr = wt
        .local_addr()
        .context("WebTransport bound without local_addr")?;
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        if let Err(e) = wt.start_with_shutdown(rx).await {
            tracing::error!(error = %e, "WebTransport surface stopped");
        }
    });
    tracing::info!(addr = %local_addr, "Unison WebTransport surface listening");
    Ok((local_addr, tx))
}

enum PresenceStep {
    Msg(std::result::Result<ProtocolMessage, NetworkError>),
    HubChanged,
    ConnChanged,
}

type ActiveSubscription = Option<(PresenceSubscription, ViewerContext, u64)>;

async fn wait_subscription(sub: &mut ActiveSubscription) {
    match sub {
        Some((s, _, _)) => s.changed().await,
        None => std::future::pending().await,
    }
}

// 購読中も同じチャネルで request を受け付ける。切断でこのチャネルのセッションは猶予に入る。
async fn serve_presence(
    storage: Storage,
    hub: PresenceHub,
    conn: Arc<ConnState>,
    ctx: Arc<ConnectionContext>,
    auth_required: bool,
    stream: UnisonStream,
) -> std::result::Result<(), NetworkError> {
    let channel = UnisonChannel::new(stream);
    let session = hub.new_session();
    let mut conn_rx = conn.changed.subscribe();
    let mut sub: ActiveSubscription = None;
    let result = 'serve: loop {
        let stale = sub
            .as_ref()
            .is_some_and(|(_, _, v)| *v != hub.membership_version());
        let step = if stale {
            PresenceStep::HubChanged
        } else {
            tokio::select! {
                m = channel.recv() => PresenceStep::Msg(m),
                _ = wait_subscription(&mut sub) => PresenceStep::HubChanged,
                r = conn_rx.changed() => match r {
                    Ok(()) => PresenceStep::ConnChanged,
                    Err(_) => std::future::pending().await,
                },
            }
        };
        match step {
            PresenceStep::Msg(Ok(msg)) if msg.msg_type == MessageType::Request => {
                let payload = msg.payload_as_value().unwrap_or_default();
                let principal = ctx.principal().await;
                let cx = PresenceCx {
                    storage: &storage,
                    hub: &hub,
                    conn: &conn,
                    session,
                    auth_required,
                };
                let reply = {
                    let _verification = conn.verification_gate.write().await;
                    handle_presence(&cx, principal.as_ref(), &msg.method, payload, &mut sub)
                        .await
                        .unwrap_or_else(|e| error_reply(&storage, &e))
                };
                if channel
                    .send_response(msg.id, &msg.method, &reply)
                    .await
                    .is_err()
                {
                    break Ok(());
                }
            }
            PresenceStep::Msg(Ok(_)) => continue,
            PresenceStep::Msg(Err(e)) if e.is_normal_close() => break Ok(()),
            PresenceStep::Msg(Err(e)) => break Err(e),
            step @ (PresenceStep::HubChanged | PresenceStep::ConnChanged) => {
                let Some((s, viewer, version)) = sub.as_mut() else {
                    continue;
                };
                if is_revoked_principal(&hub, ctx.principal().await.as_ref()) {
                    break 'serve Ok(());
                }
                if matches!(step, PresenceStep::ConnChanged) {
                    viewer.verified_machines = conn.verified();
                    *version = hub.membership_version();
                    if let Err(e) = crate::presence::refresh_viewer_groups(&storage, viewer).await {
                        tracing::warn!(error = %e, "closing presence subscription after group refresh failure");
                        break 'serve Ok(());
                    }
                }
                if let Err(e) =
                    crate::presence::refresh_memberships(&storage, &hub, viewer, version).await
                {
                    tracing::warn!(error = %e, "closing presence subscription after membership refresh failure");
                    break 'serve Ok(());
                }
                for e in s.pending_events(viewer) {
                    if *version != hub.membership_version() {
                        break;
                    }
                    if channel.send_event(e.name(), &e.payload()).await.is_err() {
                        break 'serve Ok(());
                    }
                    s.event_sent(&e);
                }
            }
        }
    };
    hub.end_session(session);
    result
}

struct PresenceCx<'a> {
    storage: &'a Storage,
    hub: &'a PresenceHub,
    conn: &'a ConnState,
    session: SessionId,
    auth_required: bool,
}

fn presence_err(e: PresenceError) -> anyhow::Error {
    anyhow::anyhow!(e.to_string())
}

async fn principal_caller(
    storage: &Storage,
    principal: Option<&unison::network::Principal>,
) -> Result<Option<Caller>> {
    match principal_usr_id(principal) {
        Some(sub) => Ok(Some(resolve_caller(storage, &sub).await?)),
        None => Ok(None),
    }
}

async fn principal_existing_caller(
    storage: &Storage,
    principal: Option<&unison::network::Principal>,
) -> Result<Option<Caller>> {
    match principal_usr_id(principal) {
        Some(sub) => crate::presence::resolve_existing_caller(storage, &sub).await,
        None => Ok(None),
    }
}

fn kind_filter(payload: &Value) -> Result<Option<PresenceKind>> {
    match payload.get("kind").and_then(|v| v.as_str()) {
        None => Ok(None),
        Some(k) => PresenceKind::parse(k)
            .map(Some)
            .ok_or_else(|| anyhow::anyhow!("kind must be 'human', 'machine' or 'club-field'")),
    }
}

async fn handle_presence(
    cx: &PresenceCx<'_>,
    principal: Option<&unison::network::Principal>,
    method: &str,
    payload: Value,
    sub: &mut ActiveSubscription,
) -> Result<Value> {
    match method {
        "Upsert" | "Leave" => {
            let _identity = cx.hub.identity_gate().read().await;
            if method == "Leave" {
                if principal_usr_id(principal).is_none() {
                    anyhow::bail!("user authentication required");
                }
                if is_revoked_principal(cx.hub, principal) {
                    return Ok(json!({ "removed": false }));
                }
                let Some(caller) = principal_existing_caller(cx.storage, principal).await? else {
                    return Ok(json!({ "removed": false }));
                };
                let kind = kind_filter(&payload)?
                    .ok_or_else(|| anyhow::anyhow!("field 'kind' required"))?;
                let id = match payload.get("id").and_then(|v| v.as_str()) {
                    Some(id) => id.to_string(),
                    None if kind == PresenceKind::Human => caller.usr_id.clone(),
                    None => anyhow::bail!("field 'id' required"),
                };
                let removed = cx
                    .hub
                    .leave(kind, &id, |owner| caller.can_act_for(owner))
                    .map_err(presence_err)?;
                return Ok(json!({ "removed": removed }));
            }
            ensure_not_revoked(cx.hub, principal)?;
            let caller = principal_caller(cx.storage, principal)
                .await?
                .ok_or_else(|| anyhow::anyhow!("user authentication required"))?;
            let req: PresenceRequest = serde_json::from_value(payload)
                .map_err(|e| anyhow::anyhow!("invalid request: {e}"))?;
            let input = resolve_upsert(cx.storage, &caller, req, &cx.conn.verified())
                .await?
                .map_err(presence_err)?;
            let owns_node = check_machine_owner(cx.storage, &caller, &input)
                .await?
                .map_err(presence_err)?;
            let id = input.id.clone();
            let card = cx
                .hub
                .upsert(input, Session::Stream(cx.session))
                .map_err(presence_err)?;
            if owns_node {
                cx.conn.set_verified(&id, true);
            }
            Ok(card)
        }
        "List" | "Subscribe" => {
            let _identity = cx.hub.identity_gate().read().await;
            ensure_not_revoked(cx.hub, principal)?;
            authorize_federation(principal, "federation.read", cx.auth_required)?;
            let kind = kind_filter(&payload)?;
            let mut version = cx.hub.membership_version();
            let mut viewer = match principal_existing_caller(cx.storage, principal).await? {
                Some(c) => c.viewer(cx.conn.verified()),
                None => ViewerContext::anonymous(),
            };
            crate::presence::refresh_viewer_groups(cx.storage, &mut viewer).await?;
            crate::presence::refresh_memberships(cx.storage, cx.hub, &mut viewer, &mut version)
                .await?;
            if method == "List" {
                return Ok(json!({ "presence": cx.hub.list_visible(&viewer, kind) }));
            }
            let mut s = cx.hub.subscribe(kind);
            let snapshot = s.snapshot(&viewer);
            *sub = Some((s, viewer, version));
            Ok(json!({ "event": "snapshot", "presence": snapshot }))
        }
        other => Err(anyhow::anyhow!(
            "unknown method '{other}' on channel 'presence'"
        )),
    }
}

// listener が CertSource を consume するため、export 用に先に resolve して Provided に詰め直す。
fn build_cert_source(cert: UnisonCert, cert_out: Option<&str>) -> Result<CertSource> {
    match cert {
        UnisonCert::Dev => {
            tracing::info!("Unison cert: dev_localhost (loopback only — DEV)");
            Ok(CertSource::dev_localhost())
        }
        UnisonCert::SelfSigned { sans } => {
            if let Some(path) = cert_out {
                let ck = CertSource::SelfSigned {
                    subject_alt_names: sans.clone(),
                }
                .resolve()
                .context("resolve self-signed Unison cert")?;
                if let Some(leaf) = ck.cert.first() {
                    std::fs::write(path, leaf.as_ref())
                        .with_context(|| format!("write Unison cert DER to {path}"))?;
                    tracing::info!(
                        path,
                        bytes = leaf.as_ref().len(),
                        "Unison self-signed cert DER exported (clients pin via TrustAnchors::Custom)"
                    );
                }
                tracing::info!(?sans, "Unison cert: self-signed (非 loopback 解禁)");
                return Ok(CertSource::Provided { certified_key: ck });
            }
            tracing::info!(?sans, "Unison cert: self-signed (非 loopback 解禁)");
            Ok(CertSource::SelfSigned {
                subject_alt_names: sans,
            })
        }
        UnisonCert::File {
            cert_path,
            key_path,
        } => {
            tracing::info!(cert_path, key_path, "Unison cert: from file");
            Ok(CertSource::FromFile {
                cert_path: cert_path.into(),
                key_path: key_path.into(),
            })
        }
    }
}

fn principal_usr_id(principal: Option<&unison::network::Principal>) -> Option<String> {
    auth_principal(principal).and_then(|hp| match hp {
        crate::auth::Principal::User { user_id, .. } => Some(user_id.clone()),
        crate::auth::Principal::App { .. } => None,
    })
}

// owner 無しでは private が誰にも見えない entry になるため、未認証登録の既定は public とする。
fn parse_visibility(payload: &Value, owner: Option<&str>) -> Result<Visibility> {
    match payload.get("visibility").and_then(|v| v.as_str()) {
        Some("public") => Ok(Visibility::Public),
        Some("private") => Ok(Visibility::Private),
        Some("shared") => Ok(Visibility::Shared),
        Some(other) => Err(anyhow::anyhow!(
            "unknown visibility '{other}' (expected 'public', 'shared' or 'private')"
        )),
        None if owner.is_some() => Ok(Visibility::Private),
        None => Ok(Visibility::Public),
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_nodes(
    storage: &Storage,
    hub: &PresenceHub,
    principal: Option<&unison::network::Principal>,
    auth_required: bool,
    method: &str,
    payload: Value,
    live_nodes: &HashSet<String>,
    verified_machines: &BTreeSet<String>,
) -> Result<Value> {
    match method {
        "Register" => {
            ensure_not_revoked(hub, principal)?;
            authorize_federation(principal, "federation.register", auth_required)?;
            let handle = payload
                .get("handle")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("field 'handle' required"))?;
            let name = payload
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(handle);
            let node_id = payload.get("node_id").and_then(|v| v.as_str());
            let endpoints: Vec<String> = payload
                .get("endpoints")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let caller = principal_caller(storage, principal).await?;
            check_node_handle(storage, caller.as_ref(), handle).await?;
            let owner = caller.as_ref().map(|c| c.usr_id.clone());
            let visibility = parse_visibility(&payload, owner.as_deref())?;
            if visibility == Visibility::Shared && owner.is_none() {
                anyhow::bail!("visibility 'shared' requires an authenticated owner");
            }
            let audience_input: Option<Audience> = payload
                .get("audience")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|e| anyhow::anyhow!("invalid audience: {e}"))?;
            let mut viewer = caller
                .as_ref()
                .map(|c| c.viewer(verified_machines.clone()))
                .unwrap_or_default();
            crate::presence::refresh_viewer_groups(storage, &mut viewer).await?;
            let audience = resolve_audience(storage, visibility, audience_input, Some(&viewer))
                .await?
                .map_err(presence_err)?;
            let aliases = caller.as_ref().map(Caller::aliases).unwrap_or_default();
            let registered_at = storage
                .register_node_as(NodeRegistration {
                    node_id,
                    handle,
                    name,
                    endpoints: &endpoints,
                    owner: owner.as_deref(),
                    owner_aliases: &aliases,
                    visibility,
                    audience: Some(&audience),
                })
                .await?;
            tracing::info!(
                handle,
                ?node_id,
                ?owner,
                ?visibility,
                endpoint_count = endpoints.len(),
                "node registered via Unison"
            );
            Ok(json!({
                "node_id": node_id,
                "handle": handle,
                "registered_at": registered_at,
                "endpoints": endpoints,
                "visibility": visibility,
                "name": name,
                "owner": owner,
                "audience": audience,
            }))
        }
        "Discover" => {
            ensure_not_revoked(hub, principal)?;
            authorize_federation(principal, "federation.read", auth_required)?;
            let mut viewer = match principal_existing_caller(storage, principal).await? {
                Some(c) => c.viewer(verified_machines.clone()),
                None => ViewerContext::anonymous(),
            };
            crate::presence::refresh_viewer_groups(storage, &mut viewer).await?;
            let nodes = storage.list_nodes_for(&viewer).await?;
            let list: Vec<Value> = nodes
                .iter()
                .map(|n| {
                    let w = &n.resource;
                    let node_id = w.payload.get("node_id").and_then(|v| v.as_str());
                    let mut entry = json!({
                        "node_id": node_id,
                        "handle": w.handle,
                        "name": w.payload.get("name").and_then(|v| v.as_str()).unwrap_or(&w.handle),
                        "endpoints": w.payload.get("endpoints").cloned().unwrap_or_else(|| json!([])),
                        "registered_at": w.created_at,
                        "visibility": w.visibility,
                        // node_id の無い登録は relay できないため、connected は常に false にする。
                        "connected": node_id.is_some_and(|id| live_nodes.contains(id)),
                    });
                    if viewer.is_owner(w.owner.as_deref()) {
                        entry["audience"] = json!(n.audience);
                    }
                    entry
                })
                .collect();
            Ok(json!({ "nodes": list }))
        }
        "Unregister" => {
            authorize_federation(principal, "federation.register", auth_required)?;
            let node_id = payload.get("node_id").and_then(|v| v.as_str());
            let handle = payload.get("handle").and_then(|v| v.as_str());
            if node_id.is_none() && handle.is_none() {
                return Err(anyhow::anyhow!("field 'node_id' or 'handle' required"));
            }
            if is_revoked_principal(hub, principal) {
                return Ok(json!({
                    "node_id": node_id,
                    "handle": handle,
                    "removed": 0,
                }));
            }
            let aliases = principal_existing_caller(storage, principal)
                .await?
                .map(|c| c.aliases())
                .unwrap_or_default();
            let (removed, removed_node_id) = storage
                .unregister_node_as_detailed(node_id, handle, &aliases)
                .await?;
            let resolved_node_id = node_id.map(str::to_string).or(removed_node_id);
            tracing::info!(
                ?node_id,
                ?resolved_node_id,
                ?handle,
                removed,
                "node unregistered via Unison"
            );
            Ok(json!({
                "node_id": resolved_node_id,
                "handle": handle,
                "removed": removed,
            }))
        }
        other => Err(anyhow::anyhow!(
            "unknown method '{other}' on channel 'nodes'"
        )),
    }
}

// user JWT は身元証明なので scope を要求せず、見える範囲は owner/visibility で絞る。
fn authorize_federation(
    principal: Option<&unison::network::Principal>,
    required_scope: &str,
    auth_required: bool,
) -> Result<()> {
    match principal {
        Some(p) => match auth_principal(Some(p)) {
            Some(crate::auth::Principal::User { .. }) => Ok(()),
            Some(crate::auth::Principal::App { scopes, .. })
                if scopes.iter().any(|s| s == required_scope) =>
            {
                Ok(())
            }
            Some(_) => Err(anyhow::anyhow!(
                "insufficient scope: '{required_scope}' required"
            )),
            None => Err(anyhow::anyhow!("unrecognized principal")),
        },
        None if auth_required => Err(anyhow::anyhow!(
            "authentication required (scope '{required_scope}')"
        )),
        None => {
            tracing::warn!(
                scope = required_scope,
                "federation request without auth (permissive mode)"
            );
            Ok(())
        }
    }
}

async fn relay_target_visible(
    storage: &Storage,
    principal: Option<&unison::network::Principal>,
    verified: BTreeSet<String>,
    to: &str,
) -> Result<bool> {
    let mut viewer = match principal_existing_caller(storage, principal).await? {
        Some(c) => c.viewer(verified),
        None => ViewerContext::anonymous(),
    };
    crate::presence::refresh_viewer_groups(storage, &mut viewer).await?;
    storage.node_visible_to(to, &viewer).await
}

// VP は hostname を handle に使うため、誰の名義でもないラベルは通し、
// claim 済み（予約・改名後の取り置きを含む）の名義だけを本人と団体の担当に限る。
async fn check_node_handle(storage: &Storage, caller: Option<&Caller>, handle: &str) -> Result<()> {
    let name = handle.trim().trim_start_matches('@');
    let name = name.split(['/', '#', '~']).next().unwrap_or_default();
    let Some(canon) = crate::model::canonical_handle(name) else {
        return Ok(());
    };
    let Some(holder) = storage.handle_holder(&canon).await? else {
        return Ok(());
    };
    if caller.is_some_and(|c| c.can_act_for(&holder.usr_id)) {
        return Ok(());
    }
    anyhow::bail!("forbidden: '@{canon}' belongs to another user or organization")
}

// offline 中の payload は Hub に貯めず、送り手側 daemon が再送を管理する。
async fn handle_relay(
    storage: &Storage,
    hub: &PresenceHub,
    registry: &RelayRegistry,
    conn: &ConnState,
    ctx: &Arc<ConnectionContext>,
    auth_required: bool,
    stream: UnisonStream,
) -> std::result::Result<(), unison::network::NetworkError> {
    let principal = ctx.principal().await;
    if authorize_federation(principal.as_ref(), "federation.read", auth_required).is_err()
        || is_revoked_principal(hub, principal.as_ref())
    {
        let _ = stream
            .send_frame(&relay_status("error", "unauthorized"))
            .await;
        return Ok(());
    }
    let open = match stream.recv_frame().await {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    let pv = open.payload_as_value().unwrap_or_default();
    // Register の応答前に届いた open を取りこぼさないよう、検証中の登録を待ってから読む。
    let verified = {
        let _verification = conn.verification_gate.read().await;
        conn.verified()
    };
    let Some(from) = pv
        .get("from")
        .and_then(|v| v.as_str())
        .filter(|f| verified.contains(*f))
        .map(str::to_string)
    else {
        let _ = stream
            .send_frame(&relay_status(
                "error",
                "field 'from' must be a node_id registered on this connection",
            ))
            .await;
        return Ok(());
    };
    let Some(to) = pv.get("to").and_then(|v| v.as_str()).map(str::to_string) else {
        let _ = stream
            .send_frame(&relay_status("error", "field 'to' required"))
            .await;
        return Ok(());
    };
    let visible = {
        let _identity = hub.identity_gate().read().await;
        if is_revoked_principal(hub, principal.as_ref()) {
            None
        } else {
            Some(relay_target_visible(storage, principal.as_ref(), verified, &to).await)
        }
    };
    let Some(visible) = visible else {
        let _ = stream
            .send_frame(&relay_status("error", "unauthorized"))
            .await;
        return Ok(());
    };
    let visible = match visible {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "relay: target visibility check failed");
            if crate::db::is_unavailable(&e) {
                storage.db().kick();
            }
            let _ = stream
                .send_frame(&relay_status("error", "internal error"))
                .await;
            return Ok(());
        }
    };
    // 在席を漏らさないよう、見えない宛先は不在と同じ応答にする。
    let target_ctx = if visible {
        registry.read().await.get(&to).cloned()
    } else {
        None
    };
    let Some(target_ctx) = target_ctx else {
        let _ = stream.send_frame(&relay_status("offline", &to)).await;
        return Ok(());
    };
    let target_principal = target_ctx.principal().await;
    if is_revoked_principal(hub, principal.as_ref())
        || is_revoked_principal(hub, target_principal.as_ref())
    {
        let _ = stream
            .send_frame(&relay_status("error", "unauthorized"))
            .await;
        return Ok(());
    }
    let target_stream = match target_ctx.open_server_stream("relay").await {
        Ok(s) => s,
        Err(e) => {
            let _ = stream
                .send_frame(&relay_status("error", &format!("open: {e}")))
                .await;
            return Ok(());
        }
    };
    if target_stream.send_frame(&relay_open(&from)).await.is_err() {
        let _ = stream
            .send_frame(&relay_status("error", "target unreachable"))
            .await;
        return Ok(());
    }
    let _ = stream.send_frame(&relay_status("established", &to)).await;
    tracing::info!(from = %from, to = %to, "relay established (one-way, reliable)");
    forward_relay_frames(
        hub,
        principal.as_ref(),
        target_principal.as_ref(),
        &stream,
        &target_stream,
    )
    .await;
    tracing::info!(from = %from, to = %to, "relay closed");
    Ok(())
}

async fn forward_relay_frames(
    hub: &PresenceHub,
    principal: Option<&unison::network::Principal>,
    target_principal: Option<&unison::network::Principal>,
    stream: &UnisonStream,
    target_stream: &UnisonStream,
) {
    let mut version_rx = hub.subscribe_version();
    'relay: loop {
        if is_revoked_principal(hub, principal) || is_revoked_principal(hub, target_principal) {
            break;
        }
        // recv_frame() は read_exact を 3 回呼ぶため cancel-safe ではない。
        // 無関係な hub version bump で途中破棄しないよう、完了するまで同一 future を pin し続ける。
        let recv = stream.recv_frame();
        tokio::pin!(recv);
        let msg = loop {
            tokio::select! {
                biased;
                changed = version_rx.changed() => {
                    if changed.is_err()
                        || is_revoked_principal(hub, principal)
                        || is_revoked_principal(hub, target_principal)
                    {
                        break 'relay;
                    }
                }
                res = &mut recv => match res {
                    Ok(m) => break m,
                    Err(_) => break 'relay,
                },
            }
        };
        if is_revoked_principal(hub, principal) || is_revoked_principal(hub, target_principal) {
            break;
        }
        if target_stream.send_frame(&msg).await.is_err() {
            break;
        }
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RoomsRequest {
    room_id: Option<String>,
    body: Option<String>,
    target: Option<String>,
    as_machine: Option<String>,
    after_seq: Option<u64>,
    limit: Option<usize>,
    msg_id: Option<String>,
    handle: Option<String>,
    display_name: Option<String>,
    user: Option<String>,
    role: Option<String>,
    name: Option<String>,
    org: Option<String>,
    node_id: Option<String>,
    // 未指定と明示 null（slug を外す）を区別する。
    #[serde(default, deserialize_with = "present")]
    slug: Option<Option<String>>,
    is_public: Option<bool>,
}

/// 未ログイン（または user でない principal）でも呼べる rooms の読取 RPC。公開 Room にだけ効く。
const GUEST_ROOM_METHODS: &[&str] = &["ResolveRoom", "ListMessages", "SubscribeRoom"];

fn required(field: &Option<String>) -> Result<&str> {
    Ok(field
        .as_deref()
        .ok_or(crate::storage::RoomFault::BadRequest)?)
}

enum RoomStep {
    Message(std::result::Result<ProtocolMessage, NetworkError>),
    Event(anyhow::Result<Option<crate::mailbox::RoomEvent>>),
    ConnectionChanged,
}

async fn next_room_event(
    sub: &mut Option<crate::mailbox::RoomSubscription>,
    machines: &BTreeSet<String>,
) -> anyhow::Result<Option<crate::mailbox::RoomEvent>> {
    match sub {
        Some(s) => s.next_event(machines).await,
        None => std::future::pending().await,
    }
}

async fn serve_rooms(
    storage: Storage,
    hub: PresenceHub,
    conn: Arc<ConnState>,
    ctx: Arc<ConnectionContext>,
    auth_required: bool,
    moderation: Arc<crate::moderation::ModerationPolicy>,
    stream: UnisonStream,
) -> std::result::Result<(), NetworkError> {
    let channel = UnisonChannel::new(stream);
    let mut sub = None;
    let mut changed = conn.changed.subscribe();
    loop {
        let machines = conn.verified();
        let step = tokio::select! {
            biased;
            _ = changed.changed() => RoomStep::ConnectionChanged,
            event = next_room_event(&mut sub, &machines) => RoomStep::Event(event),
            msg = channel.recv() => RoomStep::Message(msg),
        };
        match step {
            RoomStep::ConnectionChanged => continue,
            RoomStep::Event(Ok(Some(event))) => {
                if is_revoked_principal(&hub, ctx.principal().await.as_ref()) {
                    return Ok(());
                }
                let event = if let Some(s) = sub.as_mut() {
                    let mut current_ev = event;
                    loop {
                        let current = conn.verified();
                        match s.refresh_event(current_ev, &current).await {
                            Ok(Some(e)) => {
                                current_ev = e;
                                if current == conn.verified() {
                                    break Some(current_ev);
                                }
                            }
                            Ok(None) => break None,
                            Err(e) => {
                                tracing::warn!(error = %e, "closing Unison mailbox");
                                return Ok(());
                            }
                        }
                    }
                } else {
                    Some(event)
                };
                let Some(event) = event else {
                    continue;
                };
                channel.send_event(event.name, &event.data).await?;
                if event.name == "revoked" {
                    return Ok(());
                }
            }
            RoomStep::Event(Ok(None)) => return Ok(()),
            RoomStep::Event(Err(e)) => {
                tracing::warn!(error = %e, "closing Unison mailbox");
                return Ok(());
            }
            RoomStep::Message(Ok(msg)) if msg.msg_type == MessageType::Request => {
                let reply = async {
                    const ROOM_READ_METHODS: &[&str] = &[
                        "ListRooms",
                        "ListOrgs",
                        "GetOrg",
                        "GetRoom",
                        "ResolveRoom",
                        "ListMessages",
                        "SubscribeRoom",
                    ];
                    let principal = ctx.principal().await;
                    // Serialize verified-identity and account-deletion changes with the DB transaction using it.
                    let _verification = conn.verification_gate.read().await;
                    let _identity = hub.identity_gate().read().await;
                    ensure_not_revoked(&hub, principal.as_ref())?;
                    let is_read = ROOM_READ_METHODS.contains(&msg.method.as_str());
                    let resolved = if is_read {
                        principal_existing_caller(&storage, principal.as_ref()).await?
                    } else {
                        principal_caller(&storage, principal.as_ref()).await?
                    };
                    let caller = match resolved {
                        Some(c) => c,
                        None if is_read
                            && principal_usr_id(principal.as_ref()).is_some()
                            && matches!(msg.method.as_str(), "ListRooms" | "ListOrgs") =>
                        {
                            return Ok(if msg.method == "ListRooms" {
                                json!({ "rooms": [], "invites": [] })
                            } else {
                                json!({ "orgs": [], "invites": [] })
                            });
                        }
                        None if GUEST_ROOM_METHODS.contains(&msg.method.as_str()) => {
                            Caller::guest()
                        }
                        None => {
                            authorize_federation(
                                principal.as_ref(),
                                "federation.read",
                                auth_required,
                            )?;
                            anyhow::bail!("user authentication required")
                        }
                    };
                    let cx = RoomsCx {
                        storage: &storage,
                        hub: &hub,
                        conn: &conn,
                        caller: &caller,
                        moderation: &moderation,
                    };
                    handle_rooms(&cx, &msg.method, msg.payload_as_value()?, &mut sub).await
                }
                .await
                .unwrap_or_else(|e: anyhow::Error| error_reply(&storage, &e));
                channel.send_response(msg.id, &msg.method, &reply).await?;
            }
            RoomStep::Message(Ok(_)) => {}
            RoomStep::Message(Err(e)) if e.is_normal_close() => return Ok(()),
            RoomStep::Message(Err(e)) => return Err(e),
        }
    }
}

struct RoomsCx<'a> {
    storage: &'a Storage,
    hub: &'a PresenceHub,
    conn: &'a ConnState,
    caller: &'a Caller,
    moderation: &'a crate::moderation::ModerationPolicy,
}

async fn handle_rooms(
    cx: &RoomsCx<'_>,
    method: &str,
    payload: Value,
    sub: &mut Option<crate::mailbox::RoomSubscription>,
) -> Result<Value> {
    use crate::rooms::ops;
    use crate::storage::{MembershipScope, MessageDeletion, MessageInput, RoomFault};
    let req: RoomsRequest = serde_json::from_value(payload)?;
    let machines = cx.conn.verified();
    let (st, hub, me) = (cx.storage, cx.hub, cx.caller);
    // Organization と Room 作成は room_id を取らない。HTTP `/v1/orgs/*`・`POST /v1/rooms` と同じ ops を通る。
    match method {
        "ListRooms" => {
            return Ok(json!({
                "rooms": st.accessible_rooms(&me.usr_id).await?,
                "invites": st.pending_invites(false, &me.usr_id).await?,
            }));
        }
        "CreateOrg" => {
            let handle = required(&req.handle)?;
            return ops::create_org(st, hub, me, handle, req.display_name.as_deref()).await;
        }
        "ListOrgs" => return ops::list_orgs(st, me).await,
        "GetOrg" => return ops::org_detail(st, me, required(&req.handle)?).await,
        "InviteOrgMember" => {
            let scope = ops::org_scope(st, required(&req.handle)?).await?;
            let role = req.role.as_deref().unwrap_or("member");
            let invitee = ops::invite(st, me, &scope, required(&req.user)?, role).await?;
            return Ok(json!({ "inviteeUser": invitee }));
        }
        "AcceptOrgInvite" => {
            let scope = ops::org_scope(st, required(&req.handle)?).await?;
            ops::accept(st, hub, me, &scope).await?;
            return Ok(json!({ "accepted": true }));
        }
        "CancelOrgInvite" => {
            let scope = ops::org_scope(st, required(&req.handle)?).await?;
            ops::cancel(st, me, &scope, required(&req.user)?).await?;
            return Ok(json!({ "cancelled": true }));
        }
        "RemoveOrgMember" => {
            let scope = ops::org_scope(st, required(&req.handle)?).await?;
            ops::remove(st, hub, me, &scope, required(&req.user)?).await?;
            return Ok(json!({ "removed": true }));
        }
        "CreateRoom" => {
            let options = crate::storage::RoomOptions {
                slug: req.slug.clone().flatten(),
                is_public: req.is_public.unwrap_or(false),
            };
            let room = ops::create_room(
                st,
                hub,
                me,
                required(&req.name)?,
                req.org.as_deref(),
                options,
            )
            .await?;
            return Ok(json!(room));
        }
        "ResolveRoom" | "JoinPublicRoom" => {
            let room = ops::room_ref(
                st,
                req.room_id.as_deref(),
                req.handle.as_deref(),
                req.slug.clone().flatten().as_deref(),
            )
            .await?;
            if method == "ResolveRoom" {
                return ops::resolve_room(st, me, &room).await;
            }
            return Ok(json!(ops::join_public_room(st, hub, me, &room).await?));
        }
        _ => {}
    }
    const ROOM_METHODS: &[&str] = &[
        "GetRoom",
        "UpdateRoom",
        "InviteRoomMember",
        "AcceptRoomInvite",
        "CancelRoomInvite",
        "RemoveRoomMember",
        "AddMachine",
        "RemoveMachine",
        "SendMessage",
        "ListMessages",
        "DeleteMessage",
        "SubscribeRoom",
    ];
    if !ROOM_METHODS.contains(&method) {
        anyhow::bail!("unknown method '{method}' on channel 'rooms'");
    }
    let room = req.room_id.as_deref().ok_or(RoomFault::BadRequest)?;
    let scope = || MembershipScope::Room(room.to_string());
    match method {
        "GetRoom" => ops::room_detail(st, me, room).await,
        "UpdateRoom" => {
            let patch = crate::storage::RoomPatch {
                name: req.name.clone(),
                slug: req.slug.clone(),
                is_public: req.is_public,
            };
            Ok(json!(ops::update_room(st, hub, me, room, patch).await?))
        }
        "InviteRoomMember" => {
            let invitee = ops::invite(st, me, &scope(), required(&req.user)?, "member").await?;
            Ok(json!({ "inviteeUser": invitee }))
        }
        "AcceptRoomInvite" => {
            ops::accept(st, hub, me, &scope()).await?;
            Ok(json!({ "accepted": true }))
        }
        "CancelRoomInvite" => {
            ops::cancel(st, me, &scope(), required(&req.user)?).await?;
            Ok(json!({ "cancelled": true }))
        }
        "RemoveRoomMember" => {
            ops::remove(st, hub, me, &scope(), required(&req.user)?).await?;
            Ok(json!({ "removed": true }))
        }
        "AddMachine" => {
            let node = required(&req.node_id)?;
            ops::change_machine(st, hub, me, room, node, true).await?;
            Ok(json!({ "nodeId": node }))
        }
        "RemoveMachine" => {
            ops::change_machine(st, hub, me, room, required(&req.node_id)?, false).await?;
            Ok(json!({ "removed": true }))
        }
        "SendMessage" => {
            let body = req.body.ok_or(RoomFault::BadRequest)?;
            if let Err(err) = cx.moderation.check_message(&cx.caller.usr_id, &body) {
                return Ok(json!({ "error": err.to_string(), "reason": err.reason() }));
            }
            let input = MessageInput {
                body,
                target: req.target,
                as_machine: req.as_machine,
            };
            let result = cx
                .storage
                .send_room_message(room, cx.caller, &machines, &input)
                .await?;
            cx.hub.notify_mailbox();
            Ok(json!(result))
        }
        "ListMessages" => Ok(json!(
            cx.storage
                .list_room_messages(
                    room,
                    cx.caller,
                    &machines,
                    req.after_seq.unwrap_or(0),
                    req.limit.unwrap_or(100)
                )
                .await?
        )),
        "DeleteMessage" => {
            let id = req.msg_id.as_deref().ok_or(RoomFault::BadRequest)?;
            let current = cx
                .storage
                .room_message(room, cx.caller, &machines, id)
                .await?;
            let owner = cx.hub.owner_of(PresenceKind::Machine, &current.sender_id);
            let result = cx
                .storage
                .delete_room_message(
                    room,
                    cx.caller,
                    &machines,
                    MessageDeletion {
                        msg_id: id,
                        as_machine: req.as_machine.as_deref(),
                        active_owner: owner.as_deref(),
                    },
                )
                .await?;
            cx.hub.notify_mailbox();
            Ok(json!(result))
        }
        "SubscribeRoom" => {
            let mut subscription = crate::mailbox::RoomSubscription::open(
                cx.storage.clone(),
                cx.hub.clone(),
                room.into(),
                cx.caller.clone(),
                &machines,
                req.after_seq,
            )
            .await?;
            let event = subscription
                .next_event(&machines)
                .await?
                .ok_or_else(|| anyhow::anyhow!("missing snapshot"))?;
            let event = subscription
                .refresh_event(event, &machines)
                .await?
                .ok_or_else(|| anyhow::anyhow!("missing snapshot"))?;
            let mut response = event.data;
            response["event"] = json!(event.name);
            *sub = Some(subscription);
            Ok(response)
        }
        other => anyhow::bail!("unknown method '{other}' on channel 'rooms'"),
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AccountRequest {
    // 未指定と明示 null を区別し、意図しない呼び名の削除を防ぐ。
    #[serde(default, deserialize_with = "present")]
    display_name: Option<Option<String>>,
    handle: Option<String>,
    // SetPersona だけが使う。中身は persona::validate_persona が fail-closed で検証する。
    persona: Option<Value>,
    // AcceptTerms / BlockUser / UnblockUser / ReportContent 用。
    version: Option<String>,
    user: Option<String>,
    target_kind: Option<String>,
    room_id: Option<String>,
    msg_id: Option<String>,
    target_user: Option<String>,
    reason: Option<String>,
    detail: Option<String>,
}

fn present<'de, D>(d: D) -> std::result::Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    <Option<String> as serde::Deserialize>::deserialize(d).map(Some)
}

// 本人プロフィール（Web `/v1/me`・`PUT /v1/me/handle` と同じ検証）。ChangeHandle は改名まで、ClaimInitialHandle は初回だけ。
async fn serve_account(
    storage: Storage,
    hub: PresenceHub,
    conn: Arc<ConnState>,
    ctx: Arc<ConnectionContext>,
    moderation: Arc<crate::moderation::ModerationPolicy>,
    stream: UnisonStream,
) -> std::result::Result<(), NetworkError> {
    let channel = UnisonChannel::new(stream);
    loop {
        match channel.recv().await {
            Ok(msg) if msg.msg_type == MessageType::Request => {
                let reply = async {
                    let principal = ctx.principal().await;
                    let sub = principal_usr_id(principal.as_ref())
                        .ok_or_else(|| anyhow::anyhow!("user authentication required"))?;
                    handle_account(
                        &storage,
                        &hub,
                        &conn,
                        &moderation,
                        principal.as_ref(),
                        &sub,
                        &msg.method,
                        msg.payload_as_value()?,
                    )
                    .await
                }
                .await
                .unwrap_or_else(|e: anyhow::Error| error_reply(&storage, &e));
                channel.send_response(msg.id, &msg.method, &reply).await?;
            }
            Ok(_) => {}
            Err(e) if e.is_normal_close() => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_account(
    storage: &Storage,
    hub: &PresenceHub,
    conn: &ConnState,
    moderation: &crate::moderation::ModerationPolicy,
    principal: Option<&unison::network::Principal>,
    sub: &str,
    method: &str,
    payload: Value,
) -> Result<Value> {
    use crate::account::{self, DeleteAccountResult, HandleChange, InitialClaim};
    use crate::storage::{ReportInput, RoomFault};
    let req: AccountRequest =
        serde_json::from_value(payload).map_err(|e| anyhow::anyhow!("invalid request: {e}"))?;
    if method == "DeleteAccount" {
        return match account::delete_account(storage, hub, sub, principal_auth_epoch(principal))
            .await?
        {
            DeleteAccountResult::Deleted { usr_id } => {
                Ok(json!({ "deleted": true, "usrId": usr_id }))
            }
            DeleteAccountResult::AlreadyDeleted => {
                Ok(json!({ "deleted": true, "alreadyDeleted": true }))
            }
        };
    }
    match method {
        "AcceptTerms" => {
            let version = req
                .version
                .as_deref()
                .unwrap_or(crate::moderation::CURRENT_TERMS_VERSION);
            let _read = hub.identity_gate().read().await;
            ensure_not_revoked(hub, principal)?;
            let me = storage.ensure_user(sub).await?;
            let updated = storage
                .accept_terms(&me.usr_id, version)
                .await?
                .ok_or_else(|| anyhow::anyhow!("user row vanished while accepting terms"))?;
            return account::me_json(storage, &updated).await;
        }
        "BlockUser" => {
            let raw = req.user.as_deref().ok_or(RoomFault::BadRequest)?;
            let blocked = {
                let _read = hub.identity_gate().read().await;
                ensure_not_revoked(hub, principal)?;
                let me = storage.ensure_user(sub).await?;
                let target = storage
                    .resolve_room_account(raw, &me.usr_id)
                    .await?
                    .filter(|u| u.account_type == "user")
                    .ok_or(RoomFault::NotFound)?;
                storage.block_user(&me.usr_id, &target.usr_id).await?
            };
            hub.bump_memberships();
            hub.notify_mailbox();
            return Ok(json!(blocked));
        }
        "UnblockUser" => {
            let raw = req.user.as_deref().ok_or(RoomFault::BadRequest)?;
            let unblocked = {
                let _read = hub.identity_gate().read().await;
                ensure_not_revoked(hub, principal)?;
                let Some(me) = storage.get_user_by_sub(sub).await? else {
                    return Ok(json!({ "unblocked": false }));
                };
                let target_id = storage
                    .resolve_room_account(raw, &me.usr_id)
                    .await?
                    .map(|u| u.usr_id)
                    .unwrap_or_else(|| raw.trim().to_string());
                storage.unblock_user(&me.usr_id, &target_id).await?
            };
            if unblocked {
                hub.bump_memberships();
                hub.notify_mailbox();
            }
            return Ok(json!({ "unblocked": unblocked }));
        }
        "ListBlockedUsers" => {
            let blocked_users = {
                let _read = hub.identity_gate().read().await;
                ensure_not_revoked(hub, principal)?;
                match storage.get_user_by_sub(sub).await? {
                    Some(me) => storage.list_blocked_users(&me.usr_id).await?,
                    None => Vec::new(),
                }
            };
            return Ok(json!({ "blockedUsers": blocked_users }));
        }
        "ReportContent" => {
            let input = ReportInput {
                target_kind: req.target_kind.ok_or(RoomFault::BadRequest)?,
                room_id: req.room_id,
                msg_id: req.msg_id,
                target_user: req.target_user,
                reason: req.reason.ok_or(RoomFault::BadRequest)?,
                detail: req.detail,
            };
            let machines = conn.verified();
            let (report, created) = {
                let _read = hub.identity_gate().read().await;
                ensure_not_revoked(hub, principal)?;
                let caller = crate::presence::resolve_caller(storage, sub).await?;
                storage
                    .create_abuse_report(&caller, &machines, input)
                    .await?
            };
            if created {
                moderation.notify_report(&report);
            }
            return Ok(json!({
                "reportId": report.report_id,
                "status": report.status,
                "createdAt": report.created_at,
                "duplicate": !created,
            }));
        }
        _ => {}
    }
    let _write_guard;
    let _read_guard;
    let me = match method {
        "UpdateDisplayName" | "ClaimInitialHandle" | "ChangeHandle" => {
            _write_guard = hub.identity_gate().write().await;
            ensure_not_revoked(hub, principal)?;
            storage.ensure_user(sub).await?
        }
        "SetPersona" | "DeletePersona" => {
            _read_guard = hub.identity_gate().read().await;
            ensure_not_revoked(hub, principal)?;
            if method == "DeletePersona" {
                match storage.get_user_by_sub(sub).await? {
                    Some(u) => u,
                    None => return Ok(json!({ "removed": false, "persona": Value::Null })),
                }
            } else {
                storage.ensure_user(sub).await?
            }
        }
        "GetMe" | "GetPersona" | "ListPublishers" => {
            ensure_not_revoked(hub, principal)?;
            match storage.get_user_by_sub(sub).await? {
                Some(u) => {
                    ensure_not_revoked(hub, principal)?;
                    u
                }
                None if method == "GetPersona" => {
                    return Ok(json!({ "persona": Value::Null }));
                }
                None if method == "ListPublishers" => {
                    return Ok(json!({ "publishers": [] }));
                }
                None => {
                    _read_guard = hub.identity_gate().read().await;
                    ensure_not_revoked(hub, principal)?;
                    storage.ensure_user(sub).await?
                }
            }
        }
        other => {
            ensure_not_revoked(hub, principal)?;
            anyhow::bail!("unknown method '{other}' on channel 'account'");
        }
    };
    match method {
        "GetMe" => account::me_json(storage, &me).await,
        "UpdateDisplayName" => {
            let name = req
                .display_name
                .ok_or_else(|| anyhow::anyhow!("field 'display_name' required"))?;
            let updated = account::update_display_name(storage, &me, name.as_deref()).await?;
            hub.update_human_identity(
                &updated.usr_id,
                updated.handle.clone(),
                updated.display_name.clone(),
            );
            account::me_json(storage, &updated).await
        }
        "ClaimInitialHandle" => {
            match account::claim_initial_handle(storage, me, req.handle.as_deref()).await? {
                InitialClaim::Claimed(u) => {
                    tracing::info!(usr_id = %u.usr_id, "handle claimed via Unison");
                    hub.update_human_identity(&u.usr_id, u.handle.clone(), u.display_name.clone());
                    account::me_json(storage, &u).await
                }
                InitialClaim::Unchanged(u) => account::me_json(storage, &u).await,
                InitialClaim::AlreadySet => anyhow::bail!(account::HANDLE_ALREADY_SET),
                InitialClaim::Taken => anyhow::bail!(account::HANDLE_TAKEN),
                InitialClaim::Invalid => anyhow::bail!(account::HANDLE_RULE),
            }
        }
        "ChangeHandle" => match account::change_handle(storage, me, req.handle.as_deref()).await? {
            HandleChange::Changed(u) => {
                hub.update_human_identity(&u.usr_id, u.handle.clone(), u.display_name.clone());
                account::me_json(storage, &u).await
            }
            HandleChange::Taken => anyhow::bail!(account::HANDLE_TAKEN),
            HandleChange::Invalid => anyhow::bail!(account::HANDLE_RULE),
            HandleChange::Cooldown { until } => Ok(account::cooldown_json(&until)),
        },
        "ListPublishers" => Ok(json!({
            "publishers": account::publishers_json(storage, &me, true).await?,
        })),
        // CreoPersona v1（protocol 0.13.0、spec 06）。認証した本人の分だけを読み書きする。
        "GetPersona" => Ok(json!({ "persona": storage.get_persona(&me.usr_id).await? })),
        "SetPersona" => {
            let raw = req
                .persona
                .ok_or_else(|| anyhow::anyhow!("field 'persona' required"))?;
            let persona = crate::persona::validate_persona(&raw)?;
            storage.set_persona(&me.usr_id, &persona).await?;
            Ok(json!({ "persona": persona }))
        }
        "DeletePersona" => Ok(json!({
            "removed": storage.delete_persona(&me.usr_id).await?,
            "persona": Value::Null,
        })),
        other => anyhow::bail!("unknown method '{other}' on channel 'account'"),
    }
}

// 公開玄関 `/@{handle}`（protocol 0.11.0）。GetFrontDoor だけは未ログインでも呼べる。
// mem_1Ci1F6wRHYj5EbJ6iQ2Xev
async fn serve_front_door(
    storage: Storage,
    hub: PresenceHub,
    conn: Arc<ConnState>,
    ctx: Arc<ConnectionContext>,
    stream: UnisonStream,
) -> std::result::Result<(), NetworkError> {
    let channel = UnisonChannel::new(stream);
    loop {
        match channel.recv().await {
            Ok(msg) if msg.msg_type == MessageType::Request => {
                let reply = async {
                    let principal = ctx.principal().await;
                    let _verification = conn.verification_gate.read().await;
                    let _identity = hub.identity_gate().read().await;
                    ensure_not_revoked(&hub, principal.as_ref())?;
                    let caller = if msg.method == "GetFrontDoor" {
                        principal_existing_caller(&storage, principal.as_ref()).await?
                    } else {
                        principal_caller(&storage, principal.as_ref()).await?
                    };
                    let payload = msg.payload_as_value()?;
                    handle_front_door(&storage, &hub, &conn, caller.as_ref(), &msg.method, payload)
                        .await
                }
                .await
                .unwrap_or_else(|e: anyhow::Error| error_reply(&storage, &e));
                channel.send_response(msg.id, &msg.method, &reply).await?;
            }
            Ok(_) => {}
            Err(e) if e.is_normal_close() => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

async fn handle_front_door(
    storage: &Storage,
    hub: &PresenceHub,
    conn: &ConnState,
    caller: Option<&Caller>,
    method: &str,
    payload: Value,
) -> Result<Value> {
    use crate::front_door as fd;
    use crate::storage::RoomFault;
    let obj = payload.as_object().cloned().unwrap_or_default();
    let handle = || -> Result<String> {
        Ok(obj
            .get("handle")
            .and_then(Value::as_str)
            .ok_or(RoomFault::BadRequest)?
            .to_string())
    };
    if method == "GetFrontDoor" {
        for k in obj.keys() {
            if !matches!(k.as_str(), "handle" | "activity_limit" | "activity_cursor") {
                return Err(RoomFault::BadRequest.into());
            }
        }
        let limit = match obj.get("activity_limit") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(RoomFault::BadRequest)?,
            ),
        };
        let handle = handle()?;
        return fd::get_front_door(
            storage,
            hub,
            caller,
            &conn.verified(),
            fd::FrontDoorQuery {
                handle: &handle,
                activity_limit: limit,
                activity_cursor: obj.get("activity_cursor").and_then(Value::as_str),
            },
        )
        .await;
    }
    const KNOWN: &[&str] = &[
        "UpdateFrontDoor",
        "Follow",
        "Unfollow",
        "ListFollowing",
        "OpenDirectContact",
    ];
    if !KNOWN.contains(&method) {
        anyhow::bail!("unknown method '{method}' on channel 'frontdoor'");
    }
    let me = caller.ok_or_else(|| anyhow::anyhow!("user authentication required"))?;
    match method {
        "UpdateFrontDoor" => {
            let patch = fd::parse_patch(&obj)?;
            fd::update_front_door(storage, hub, me, &handle()?, patch).await
        }
        "Follow" => fd::follow(storage, me, &handle()?, true).await,
        "Unfollow" => fd::follow(storage, me, &handle()?, false).await,
        "ListFollowing" => fd::list_following(storage, me).await,
        "OpenDirectContact" => fd::open_direct_contact(storage, hub, me, &handle()?).await,
        other => anyhow::bail!("unknown method '{other}' on channel 'frontdoor'"),
    }
}

#[derive(Debug, Clone)]
struct LiveProductToken {
    token_hash: String,
}

async fn serve_fields(
    storage: Storage,
    hub: PresenceHub,
    conn: Arc<ConnState>,
    ctx: Arc<ConnectionContext>,
    stream: UnisonStream,
) -> std::result::Result<(), NetworkError> {
    let channel = UnisonChannel::new(stream);
    let session = hub.new_session();
    let product_tokens = crate::product_token::ProductTokenStore::new(storage.db().clone());
    let result = loop {
        match channel.recv().await {
            Ok(msg) if msg.msg_type == MessageType::Request => {
                let reply = async {
                    let principal = ctx.principal().await;
                    let _verification = conn.verification_gate.read().await;
                    let _identity = hub.identity_gate().read().await;
                    ensure_not_revoked(&hub, principal.as_ref())?;
                    let caller = if matches!(msg.method.as_str(), "GetField" | "ListFields") {
                        principal_existing_caller(&storage, principal.as_ref()).await?
                    } else {
                        principal_caller(&storage, principal.as_ref()).await?
                    };
                    let (app_scopes, product_token_hash) = if let Some(p) = principal.as_ref() {
                        if let Some(crate::auth::Principal::App { scopes, .. }) =
                            auth_principal(Some(p))
                        {
                            (Some(scopes.clone()), None)
                        } else if let Some(live_tok) = p.downcast_ref::<LiveProductToken>() {
                            match product_tokens.verify_hash(&live_tok.token_hash).await? {
                                Some(crate::auth::Principal::App { scopes, .. }) => {
                                    (Some(scopes), Some(live_tok.token_hash.clone()))
                                }
                                _ => (None, None),
                            }
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };
                    let payload = msg.payload_as_value()?;
                    handle_fields(
                        &storage,
                        &hub,
                        &conn,
                        caller.as_ref(),
                        app_scopes.as_deref(),
                        product_token_hash.as_deref(),
                        session,
                        &msg.method,
                        payload,
                    )
                    .await
                }
                .await
                .unwrap_or_else(|e: anyhow::Error| error_reply(&storage, &e));
                if channel
                    .send_response(msg.id, &msg.method, &reply)
                    .await
                    .is_err()
                {
                    break Ok(());
                }
            }
            Ok(_) => {}
            Err(e) if e.is_normal_close() => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    hub.end_session(session);
    result
}

#[allow(clippy::too_many_arguments)]
async fn handle_fields(
    storage: &Storage,
    hub: &PresenceHub,
    conn: &ConnState,
    caller: Option<&Caller>,
    app_scopes: Option<&[String]>,
    product_token_hash: Option<&str>,
    session: SessionId,
    method: &str,
    payload: Value,
) -> Result<Value> {
    use crate::fields::ops;
    use crate::storage::RoomFault;

    let obj = payload.as_object().cloned().unwrap_or_default();
    let verified = conn.verified();

    match method {
        "GetJwks" => ops::get_jwks(storage).await,
        "GetField" => ops::get_field(storage, hub, caller, &verified, None, &obj).await,
        "ListFields" => {
            for k in obj.keys() {
                if k != "handle" {
                    return Err(RoomFault::BadRequest.into());
                }
            }
            ops::list_fields(
                storage,
                hub,
                caller,
                &verified,
                obj.get("handle").and_then(Value::as_str),
            )
            .await
        }
        "Join" => {
            let issuer = ops::resolve_hub_issuer(None);
            ops::join_field(storage, hub, &issuer, caller, &verified, None, &obj).await
        }
        "OpenSession" => {
            if caller.is_none() && app_scopes.is_none() {
                anyhow::bail!("authentication required");
            }
            ops::open_session(
                storage,
                hub,
                caller,
                &verified,
                app_scopes,
                product_token_hash,
                Session::Stream(session),
                None,
                &obj,
            )
            .await
        }
        "CloseSession" => {
            if caller.is_none() && app_scopes.is_none() {
                anyhow::bail!("authentication required");
            }
            ops::close_session(
                storage,
                hub,
                caller,
                &verified,
                app_scopes,
                product_token_hash,
                None,
                &obj,
            )
            .await
        }
        "CreateField" | "UpdateField" | "DeleteField" => {
            let me = caller.ok_or_else(|| anyhow::anyhow!("user authentication required"))?;
            match method {
                "CreateField" => ops::create_field(storage, hub, me, &verified, &obj).await,
                "UpdateField" => ops::update_field(storage, hub, me, &verified, None, &obj).await,
                "DeleteField" => ops::delete_field(storage, hub, me, &verified, None, &obj).await,
                _ => unreachable!(),
            }
        }
        other => anyhow::bail!("unknown method '{other}' on channel 'fields'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unison::network::context::ConnectionContext;

    #[tokio::test]
    async fn get_room_contract_in_hub_protocol_kdl_declares_slug_is_public_and_kind() {
        let server = ProtocolServer::new();
        server
            .enable_discovery(HUB_PROTOCOL_KDL)
            .await
            .expect("hub_protocol.kdl must parse");
        let start = HUB_PROTOCOL_KDL
            .find("request \"GetRoom\"")
            .expect("GetRoom request block");
        let rest = &HUB_PROTOCOL_KDL[start..];
        let end = rest[1..]
            .find("request \"")
            .map(|i| i + 1)
            .unwrap_or(rest.len());
        let block = &rest[..end];
        for expected in [
            "field \"slug\" type=\"json\"",
            "field \"isPublic\" type=\"json\" required=#true",
            "field \"kind\" type=\"string\" required=#true",
        ] {
            assert!(
                block.contains(expected),
                "GetRoom RoomDetail schema missing `{expected}`:\n{block}"
            );
        }
    }

    #[tokio::test]
    async fn relay_registry_register_skip_unregister() {
        let registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));
        let ctx = Arc::new(ConnectionContext::new());
        let mut registered: Vec<String> = Vec::new();

        let reply = json!({ "node_id": "nd_a", "handle": "a", "registered_at": "t" });
        sync_relay_registry(&registry, &ctx, "Register", &reply, &mut registered).await;
        assert!(registry.read().await.contains_key("nd_a"));
        assert_eq!(registered, vec!["nd_a".to_string()]);

        let reply_no_node = json!({ "node_id": null, "handle": "b" });
        sync_relay_registry(&registry, &ctx, "Register", &reply_no_node, &mut registered).await;
        assert_eq!(
            registry.read().await.len(),
            1,
            "node_id 無しは registry に入らない"
        );

        sync_relay_registry(&registry, &ctx, "Register", &reply, &mut registered).await;
        assert_eq!(registered.len(), 1, "registered は node_id 重複しない");

        let unreg = json!({ "node_id": "nd_a", "removed": 1 });
        sync_relay_registry(&registry, &ctx, "Unregister", &unreg, &mut registered).await;
        assert!(!registry.read().await.contains_key("nd_a"));
        assert!(registered.is_empty());
    }

    // Memory: mem_1CiCg1EcR5vtjwQHBEmwH4
    #[tokio::test]
    async fn relay_unregister_requires_positive_removed() {
        for reply in [
            json!({"node_id": "nd_a"}),
            json!({"node_id": "nd_a", "removed": 0}),
        ] {
            let registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));
            let ctx = Arc::new(ConnectionContext::new());
            let mut registered = vec!["nd_a".to_string()];
            registry
                .write()
                .await
                .insert("nd_a".into(), Arc::clone(&ctx));
            sync_relay_registry(&registry, &ctx, "Unregister", &reply, &mut registered).await;
            assert!(registry.read().await.contains_key("nd_a"), "{reply}");
            assert_eq!(registered, vec!["nd_a"]);
        }
    }

    #[tokio::test]
    async fn relay_unregister_preserves_replacement_connection() {
        let registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));
        let old = Arc::new(ConnectionContext::new());
        let new = Arc::new(ConnectionContext::new());
        let mut registered = vec!["nd_a".to_string()];
        registry
            .write()
            .await
            .insert("nd_a".into(), Arc::clone(&new));
        let reply = json!({"node_id": "nd_a", "removed": 1});
        sync_relay_registry(&registry, &old, "Unregister", &reply, &mut registered).await;
        assert!(
            registry
                .read()
                .await
                .get("nd_a")
                .is_some_and(|c| Arc::ptr_eq(c, &new))
        );
        assert!(registered.is_empty());
    }

    #[tokio::test]
    async fn cleanup_relay_registry_only_removes_matching_connection() {
        let registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));
        let ctx_old = Arc::new(ConnectionContext::new());
        let ctx_new = Arc::new(ConnectionContext::new());
        let mut reg_old = Vec::new();
        let mut reg_new = Vec::new();

        let r_shared = json!({ "node_id": "nd_shared", "handle": "s", "registered_at": "t" });
        let r_old_only = json!({ "node_id": "nd_old_only", "handle": "o", "registered_at": "t" });
        sync_relay_registry(&registry, &ctx_old, "Register", &r_shared, &mut reg_old).await;
        sync_relay_registry(&registry, &ctx_old, "Register", &r_old_only, &mut reg_old).await;
        sync_relay_registry(&registry, &ctx_new, "Register", &r_shared, &mut reg_new).await;

        cleanup_relay_registry(&registry, &ctx_old, &reg_old).await;

        let map = registry.read().await;
        assert!(!map.contains_key("nd_old_only"));
        assert!(
            map.get("nd_shared")
                .is_some_and(|c| Arc::ptr_eq(c, &ctx_new))
        );
        drop(map);

        cleanup_relay_registry(&registry, &ctx_new, &reg_new).await;
        assert!(registry.read().await.is_empty());
    }

    #[tokio::test]
    async fn discover_reports_liveness() {
        let db = crate::db::connect_mem("chronista", "hub-unison-liveness")
            .await
            .unwrap();
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../migrations"));
        crate::db::run_pending_migrations(&db, dir).await.unwrap();
        let storage = Storage::new(db);

        for (node_id, handle) in [
            (Some("nd_live"), "live-node"),
            (Some("nd_stale"), "stale-node"),
            (None, "legacy-node"),
        ] {
            storage
                .register_node(node_id, handle, handle, &[], None, Visibility::Public)
                .await
                .unwrap();
        }

        let live: HashSet<String> = HashSet::from(["nd_live".to_string()]);
        let hub = PresenceHub::default();
        let reply = handle_nodes(
            &storage,
            &hub,
            None,
            false,
            "Discover",
            json!({}),
            &live,
            &BTreeSet::new(),
        )
        .await
        .unwrap();
        let nodes = reply["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 3);
        let find = |h: &str| {
            nodes
                .iter()
                .find(|w| w["handle"] == h)
                .unwrap_or_else(|| panic!("node '{h}' not in Discover reply"))
        };
        assert_eq!(find("live-node")["connected"], true);
        assert_eq!(find("stale-node")["connected"], false);
        assert_eq!(
            find("legacy-node")["connected"],
            false,
            "node_id 無し (旧 client) は relay 不能 = 常に false"
        );
    }

    #[tokio::test]
    async fn relay_control_frames() {
        let st = relay_status("established", "nd_b");
        let v = st.payload_as_value().unwrap();
        assert_eq!(v["status"], "established");
        assert_eq!(v["detail"], "nd_b");

        let op = relay_open("nd_a");
        let v = op.payload_as_value().unwrap();
        assert_eq!(v["from"], "nd_a");
    }

    fn user_principal(user_id: &str) -> unison::network::Principal {
        Arc::new(crate::auth::Principal::User {
            user_id: user_id.to_string(),
        })
    }

    fn app_principal(app_id: &str, scopes: Vec<String>) -> unison::network::Principal {
        Arc::new(crate::auth::Principal::App {
            app_id: app_id.to_string(),
            scopes,
        })
    }

    #[test]
    fn authorize_federation_hub_authority() {
        let u = user_principal("usr_a");
        assert!(authorize_federation(Some(&u), "federation.read", true).is_ok());

        let a_ok = app_principal("vp", vec!["federation.read".into()]);
        assert!(authorize_federation(Some(&a_ok), "federation.read", true).is_ok());
        let a_ng = app_principal("vp", vec!["events.write".into()]);
        assert!(authorize_federation(Some(&a_ng), "federation.read", true).is_err());

        assert!(authorize_federation(None, "federation.read", true).is_err());
        assert!(authorize_federation(None, "federation.read", false).is_ok());
    }

    #[test]
    fn principal_usr_id_extraction() {
        let u = user_principal("usr_a");
        assert_eq!(principal_usr_id(Some(&u)), Some("usr_a".to_string()));
        let a = app_principal("vp", vec![]);
        assert_eq!(principal_usr_id(Some(&a)), None);
        assert_eq!(principal_usr_id(None), None);
    }

    #[test]
    fn parse_visibility_rules() {
        let pl = json!({ "visibility": "public" });
        assert_eq!(
            parse_visibility(&pl, Some("usr_a")).unwrap(),
            Visibility::Public
        );
        let pl = json!({ "visibility": "private" });
        assert_eq!(parse_visibility(&pl, None).unwrap(), Visibility::Private);

        let pl = json!({});
        assert_eq!(
            parse_visibility(&pl, Some("usr_a")).unwrap(),
            Visibility::Private
        );
        assert_eq!(parse_visibility(&pl, None).unwrap(), Visibility::Public);

        let pl = json!({ "visibility": "shared" });
        assert_eq!(
            parse_visibility(&pl, Some("usr_a")).unwrap(),
            Visibility::Shared,
            "shared is accepted now that audience exists (spec 01)"
        );
        let pl = json!({ "visibility": "friends" });
        assert!(parse_visibility(&pl, Some("usr_a")).is_err());
    }

    #[tokio::test]
    async fn relay_forwarder_does_not_drop_partial_frame_on_version_bump() {
        use std::pin::Pin;
        use std::task::{Context, Poll};
        use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
        use unison::network::conn::{UnisonRecv, UnisonSend};
        use unison::network::frame::FRAME_TYPE_PROTOCOL;

        struct TestDuplex(tokio::io::DuplexStream);

        impl AsyncRead for TestDuplex {
            fn poll_read(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &mut ReadBuf<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.0).poll_read(cx, buf)
            }
        }

        impl AsyncWrite for TestDuplex {
            fn poll_write(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &[u8],
            ) -> Poll<std::io::Result<usize>> {
                Pin::new(&mut self.0).poll_write(cx, buf)
            }

            fn poll_flush(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.0).poll_flush(cx)
            }

            fn poll_shutdown(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.0).poll_shutdown(cx)
            }
        }

        impl UnisonSend for TestDuplex {
            fn finish(
                &mut self,
            ) -> Pin<Box<dyn std::future::Future<Output = Result<(), NetworkError>> + Send + '_>>
            {
                Box::pin(async { Ok(()) })
            }
        }

        impl UnisonRecv for TestDuplex {
            fn stop(&mut self) -> Result<(), NetworkError> {
                Ok(())
            }
        }

        let hub = PresenceHub::default();
        let (mut src_writer, srv_reader) = tokio::io::duplex(256);
        let (dummy_src_tx, _dummy_src_rx) = tokio::io::duplex(256);
        let (srv_writer, tgt_reader) = tokio::io::duplex(256);
        let (dummy_tgt_tx, _dummy_tgt_rx) = tokio::io::duplex(256);

        let srv_in = UnisonStream::from_streams(
            1,
            "relay".into(),
            Box::new(TestDuplex(dummy_src_tx)),
            Box::new(TestDuplex(srv_reader)),
        );
        let srv_out = UnisonStream::from_streams(
            2,
            "relay".into(),
            Box::new(TestDuplex(srv_writer)),
            Box::new(TestDuplex(dummy_tgt_tx)),
        );
        let (dummy_client_tx, _dummy_client_rx) = tokio::io::duplex(256);
        let tgt_in = UnisonStream::from_streams(
            3,
            "relay".into(),
            Box::new(TestDuplex(dummy_client_tx)),
            Box::new(TestDuplex(tgt_reader)),
        );

        let hub_task = hub.clone();
        let fwd = tokio::spawn(async move {
            forward_relay_frames(&hub_task, None, None, &srv_in, &srv_out).await;
        });

        let msg = ProtocolMessage::new_with_json(
            0,
            "msg".to_string(),
            MessageType::Event,
            json!({ "seq": 42, "note": "split-frame-payload" }),
        )
        .unwrap();
        let payload_bytes = msg.into_frame().unwrap().to_bytes();
        let total_len = (1 + payload_bytes.len()) as u32;
        let mut wire = Vec::with_capacity(5 + payload_bytes.len());
        wire.extend_from_slice(&total_len.to_be_bytes());
        wire.push(FRAME_TYPE_PROTOCOL);
        wire.extend_from_slice(&payload_bytes);

        // Write only 3 bytes of the 4-byte length prefix so read_exact blocks mid-frame.
        src_writer.write_all(&wire[..3]).await.unwrap();
        src_writer.flush().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;

        // Unrelated hub version bumps must not cancel the in-flight recv_frame().
        for _ in 0..5 {
            hub.bump_memberships();
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        // Write the remainder of the frame; target must receive it completely intact.
        src_writer.write_all(&wire[3..]).await.unwrap();
        src_writer.flush().await.unwrap();

        let received = tokio::time::timeout(std::time::Duration::from_secs(2), tgt_in.recv_frame())
            .await
            .expect("target timed out waiting for split frame")
            .expect("relay corrupted split frame after version bump");
        assert_eq!(received.method, "msg");
        assert_eq!(received.payload_as_value().unwrap()["seq"], 42);
        assert_eq!(
            received.payload_as_value().unwrap()["note"],
            "split-frame-payload"
        );

        drop(src_writer);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), fwd).await;
    }
}
