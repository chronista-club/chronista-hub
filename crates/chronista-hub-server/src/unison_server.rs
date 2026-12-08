use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::sync::RwLock;

use unison::ServerHandle;
use unison::network::cert::CertSource;
use unison::network::channel::UnisonChannel;
use unison::network::context::ConnectionContext;
use unison::network::{MessageType, ProtocolMessage, ProtocolServer, UnisonStream};

use crate::auth::Verifier;
use crate::config::UnisonCert;
use crate::model::Visibility;
use crate::storage::Storage;

const HUB_PROTOCOL_KDL: &str = include_str!("hub_protocol.kdl");

type RelayRegistry = Arc<RwLock<HashMap<String, Arc<ConnectionContext>>>>;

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
        ("Unregister", Some(w)) => {
            registry.write().await.remove(w);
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

// ServerHandle は drop で shutdown するため、呼び出し側で生存期間を保持する。
pub async fn spawn_unison(
    addr: &str,
    cert: UnisonCert,
    cert_out: Option<String>,
    verifier: Arc<dyn Verifier>,
    auth_required: bool,
    storage: Storage,
) -> Result<ServerHandle> {
    let server =
        ProtocolServer::with_identity("chronista-hub", crate::VERSION, "club.chronista.hub");
    server.enable_discovery(HUB_PROTOCOL_KDL).await?;

    {
        let verifier = verifier.clone();
        server
            .enable_auth(move |cred: Vec<u8>| {
                let verifier = verifier.clone();
                async move {
                    let jwt = String::from_utf8(cred).ok()?;
                    let hub_principal = verifier.verify_user_token(&jwt)?;
                    let principal: unison::network::Principal = Arc::new(hub_principal);
                    Some(principal)
                }
            })
            .await;
    }

    let relay_registry: RelayRegistry = Arc::new(RwLock::new(HashMap::new()));

    {
        let storage = storage.clone();
        let relay_registry = relay_registry.clone();
        server
            .register_channel("nodes", move |ctx, stream| {
                let storage = storage.clone();
                let relay_registry = relay_registry.clone();
                async move {
                    let channel = UnisonChannel::new(stream);
                    let mut registered: Vec<String> = Vec::new();
                    let result = loop {
                        match channel.recv().await {
                            Ok(msg) if msg.msg_type == MessageType::Request => {
                                let payload = msg.payload_as_value().unwrap_or_default();
                                let principal = ctx.principal().await;
                                let live_nodes: HashSet<String> =
                                    relay_registry.read().await.keys().cloned().collect();
                                let reply = handle_nodes(
                                    &storage,
                                    principal.as_ref(),
                                    auth_required,
                                    &msg.method,
                                    payload,
                                    &live_nodes,
                                )
                                .await
                                .unwrap_or_else(|e| {
                                    // クライアントに DB の内部情報が漏れないよう、生のエラーは返さない。
                                    if crate::db::is_unavailable(&e) {
                                        storage.db().kick();
                                        return json!({ "error": "database unavailable" });
                                    }
                                    json!({ "error": e.to_string() })
                                });
                                sync_relay_registry(
                                    &relay_registry,
                                    &ctx,
                                    &msg.method,
                                    &reply,
                                    &mut registered,
                                )
                                .await;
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
                    result
                }
            })
            .await;
    }

    {
        let relay_registry = relay_registry.clone();
        server
            .register_channel("relay", move |ctx, stream| {
                let relay_registry = relay_registry.clone();
                async move { handle_relay(&relay_registry, &ctx, auth_required, stream).await }
            })
            .await;
    }

    let cert_source = build_cert_source(cert, cert_out.as_deref())?;
    let handle = Arc::new(server)
        .listener(addr)
        .cert(cert_source)
        .spawn()
        .await?;
    tracing::info!(%addr, "Unison surface listening (channels: unison.discovery, nodes, relay)");
    Ok(handle)
}

// listener が CertSource を consume するため、export 用に先に resolve して Provided に詰め直す。
fn build_cert_source(cert: UnisonCert, cert_out: Option<&str>) -> Result<CertSource> {
    match cert {
        UnisonCert::Dev => {
            tracing::info!("Unison cert: dev_localhost (loopback only — DEV)");
            Ok(CertSource::dev_localhost())
        }
        UnisonCert::SelfSigned { sans } => {
            let ck = CertSource::SelfSigned {
                subject_alt_names: sans.clone(),
            }
            .resolve()
            .context("resolve self-signed Unison cert")?;
            if let Some(path) = cert_out
                && let Some(leaf) = ck.cert.first()
            {
                std::fs::write(path, leaf.as_ref())
                    .with_context(|| format!("write Unison cert DER to {path}"))?;
                tracing::info!(
                    path,
                    bytes = leaf.as_ref().len(),
                    "Unison self-signed cert DER exported (clients pin via TrustAnchors::Custom)"
                );
            }
            tracing::info!(?sans, "Unison cert: self-signed (非 loopback 解禁)");
            Ok(CertSource::Provided { certified_key: ck })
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
    principal
        .and_then(|p| p.downcast_ref::<crate::auth::Principal>())
        .and_then(|hp| match hp {
            crate::auth::Principal::User { user_id, .. } => Some(user_id.clone()),
            crate::auth::Principal::App { .. } => None,
        })
}

// shared は audience モデル未対応であり、private へ黙って変えると共有できたと誤認されるため拒否する。
// owner 無しでは private が誰にも見えない entry になるため、未認証登録の既定は public とする。
fn parse_visibility(payload: &Value, owner: Option<&str>) -> Result<Visibility> {
    match payload.get("visibility").and_then(|v| v.as_str()) {
        Some("public") => Ok(Visibility::Public),
        Some("private") => Ok(Visibility::Private),
        Some("shared") => Err(anyhow::anyhow!(
            "visibility 'shared' is not yet supported (audience/group model pending)"
        )),
        Some(other) => Err(anyhow::anyhow!(
            "unknown visibility '{other}' (expected 'public' or 'private')"
        )),
        None if owner.is_some() => Ok(Visibility::Private),
        None => Ok(Visibility::Public),
    }
}

async fn handle_nodes(
    storage: &Storage,
    principal: Option<&unison::network::Principal>,
    auth_required: bool,
    method: &str,
    payload: Value,
    live_nodes: &HashSet<String>,
) -> Result<Value> {
    match method {
        "Register" => {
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
            let owner = principal_usr_id(principal);
            let visibility = parse_visibility(&payload, owner.as_deref())?;
            let registered_at = storage
                .register_node(
                    node_id,
                    handle,
                    name,
                    &endpoints,
                    owner.as_deref(),
                    visibility,
                )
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
            }))
        }
        "Discover" => {
            authorize_federation(principal, "federation.read", auth_required)?;
            let viewer = principal_usr_id(principal);
            let nodes = storage.list_nodes_visible_to(viewer.as_deref()).await?;
            let list: Vec<Value> = nodes
                .iter()
                .map(|w| {
                    let node_id = w.payload.get("node_id").and_then(|v| v.as_str());
                    json!({
                        "node_id": node_id,
                        "handle": w.handle,
                        "name": w.payload.get("name").and_then(|v| v.as_str()).unwrap_or(&w.handle),
                        "endpoints": w.payload.get("endpoints").cloned().unwrap_or_else(|| json!([])),
                        "registered_at": w.created_at,
                        "visibility": w.visibility,
                        // node_id の無い登録は relay できないため、connected は常に false にする。
                        "connected": node_id.is_some_and(|id| live_nodes.contains(id)),
                    })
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
            let requester = principal_usr_id(principal);
            let removed = storage
                .unregister_node(node_id, handle, requester.as_deref())
                .await?;
            tracing::info!(?node_id, ?handle, removed, "node unregistered via Unison");
            Ok(json!({
                "node_id": node_id,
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
        Some(p) => match p.downcast_ref::<crate::auth::Principal>() {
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

// offline 中の payload は Hub に貯めず、送り手側 daemon が再送を管理する。
async fn handle_relay(
    registry: &RelayRegistry,
    ctx: &Arc<ConnectionContext>,
    auth_required: bool,
    stream: UnisonStream,
) -> std::result::Result<(), unison::network::NetworkError> {
    let principal = ctx.principal().await;
    if authorize_federation(principal.as_ref(), "federation.read", auth_required).is_err() {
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
    let from = pv
        .get("from")
        .and_then(|v| v.as_str())
        .unwrap_or("?")
        .to_string();
    let Some(to) = pv.get("to").and_then(|v| v.as_str()).map(str::to_string) else {
        let _ = stream
            .send_frame(&relay_status("error", "field 'to' required"))
            .await;
        return Ok(());
    };
    let target_ctx = registry.read().await.get(&to).cloned();
    let Some(target_ctx) = target_ctx else {
        let _ = stream.send_frame(&relay_status("offline", &to)).await;
        return Ok(());
    };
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
    while let Ok(msg) = stream.recv_frame().await {
        if target_stream.send_frame(&msg).await.is_err() {
            break;
        }
    }
    tracing::info!(from = %from, to = %to, "relay closed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use unison::network::context::ConnectionContext;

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
        let reply = handle_nodes(&storage, None, false, "Discover", json!({}), &live)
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
        assert!(parse_visibility(&pl, Some("usr_a")).is_err());
        let pl = json!({ "visibility": "friends" });
        assert!(parse_visibility(&pl, Some("usr_a")).is_err());
    }
}
