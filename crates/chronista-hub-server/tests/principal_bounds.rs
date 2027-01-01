//! 主体拘束の回帰テスト（監査 F-01 / F-02 / F-09）。

mod common;
use common::connect_test;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use chronista_hub_server::app::{AppState, build_router};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::consumer::tick;
use chronista_hub_server::db::{Db, run_pending_migrations};
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::model::{EventEnvelope, EventKind, Resource, Visibility};
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::{Storage, TreeReadOptions};
use chronista_hub_server::unison_server::spawn_unison;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tower::ServiceExt;
use unison::network::channel::UnisonChannel;
use unison::{ProtocolClient, ServerHandle};

const APP: &str = "creo-memories";
const APP_TOKEN: &str = "app:creo-memories:register_resource";
const ALICE: &str = "sub|alice";
const BOB: &str = "sub|bob";
const WAIT: Duration = Duration::from_secs(5);

async fn migrated_db() -> Db {
    let db = connect_test("chronista", "hub").await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    db
}

async fn claim(st: &Storage, sub: &str, handle: &str) -> String {
    let usr = st.ensure_user(sub).await.unwrap().usr_id;
    st.claim_handle(&usr, handle).await.unwrap();
    let owner = st.get_user_by_handle(handle).await.unwrap().unwrap();
    assert_eq!(owner.usr_id, usr);
    usr
}

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

// ---------------------------------------------------------------- F-01

struct Events {
    router: Router,
    storage: Storage,
    log: EventLog,
}

impl Events {
    async fn new() -> Self {
        let db = migrated_db().await;
        let storage = Storage::new(db.clone());
        claim(&storage, ALICE, "alice").await;
        claim(&storage, BOB, "bob").await;
        let log = EventLog::new(db.clone());
        let router = build_router(AppState {
            storage: storage.clone(),
            event_log: log.clone(),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        });
        Self {
            router,
            storage,
            log,
        }
    }

    async fn post(&self, header: (&str, &str), body: &Value) -> (StatusCode, Value) {
        let resp = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/events")
                    .header(header.0, header.1)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn publish(&self, body: &Value) -> StatusCode {
        self.post(("x-app-token", APP_TOKEN), body).await.0
    }

    async fn drain(&self) {
        for _ in 0..6 {
            tick(&self.log, &self.storage, 100).await;
        }
    }
}

fn event(n: &str, kind: &str, id: &str, handle: &str, actor: Option<&str>) -> Value {
    let mut v = json!({
        "event_id": format!("ev_{n}"), "app_id": APP, "kind": kind,
        "idempotency": format!("idem_{n}"), "emitted_at": "2026-12-29T00:00:00Z",
        "resource": {
            "id": id, "type": "memories-atlas", "path": format!("/memories/{id}"),
            "handle": handle, "visibility": "public", "payload": { "title": n },
            "createdAt": "2026-12-29T00:00:00Z", "updatedAt": "2026-12-29T00:00:00Z"
        }
    });
    if let Some(a) = actor {
        v["actor_sub"] = json!(a);
    }
    v
}

#[tokio::test]
async fn events_reject_user_jwt() {
    let hub = Events::new().await;
    let bearer = format!("Bearer {}", user_jwt(ALICE));
    let body = event("user", "resource.created", "atlas_1", "alice", Some(ALICE));
    let (status, _) = hub.post(("authorization", &bearer), &body).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn events_require_a_matching_active_app() {
    let hub = Events::new().await;
    let mut other = event("mismatch", "resource.created", "a1", "alice", Some(ALICE));
    other["app_id"] = json!("vantage-point");
    assert_eq!(hub.publish(&other).await, StatusCode::FORBIDDEN);

    let mut ghost = event("ghost", "resource.created", "a2", "alice", Some(ALICE));
    ghost["app_id"] = json!("ghost");
    let (status, _) = hub
        .post(("x-app-token", "app:ghost:register_resource"), &ghost)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "app outside the roster");
}

#[tokio::test]
async fn events_reject_reserved_node_records() {
    let hub = Events::new().await;
    for (n, id, ty) in [
        ("r1", "vp-node:nd_victim", "memories-atlas"),
        ("r2", "vp-world:wld_victim", "memories-atlas"),
        ("r3", "atlas_x", "vp-node"),
        ("r4", "atlas_y", "vp-world"),
    ] {
        for kind in ["resource.created", "resource.updated", "resource.deleted"] {
            let mut body = event(n, kind, id, "alice", Some(ALICE));
            body["resource"]["type"] = json!(ty);
            assert_eq!(
                hub.publish(&body).await,
                StatusCode::BAD_REQUEST,
                "{kind} {id} {ty}"
            );
        }
    }
}

#[tokio::test]
async fn events_are_bound_to_the_actors_handle() {
    let hub = Events::new().await;
    let kind = "resource.created";
    assert_eq!(
        hub.publish(&event("noactor", kind, "a1", "alice", None))
            .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        hub.publish(&event("other", kind, "a1", "alice", Some(BOB)))
            .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        hub.publish(&event("org", kind, "a1", "anycreative", Some(BOB)))
            .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        hub.publish(&event("nobody", kind, "a1", "unclaimed", Some(BOB)))
            .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hub.publish(&event("ok", kind, "a1", "@Alice", Some(ALICE)))
            .await,
        StatusCode::ACCEPTED
    );
    hub.drain().await;
    let tree = hub
        .storage
        .get_resources_by_handle("alice", &TreeReadOptions::default())
        .await
        .unwrap();
    assert_eq!(tree.len(), 1, "handle は正規形で保存する");
}

#[tokio::test]
async fn events_cannot_take_over_a_resource_of_another_handle() {
    let hub = Events::new().await;
    let created = event("mine", "resource.created", "a1", "alice", Some(ALICE));
    assert_eq!(hub.publish(&created).await, StatusCode::ACCEPTED);
    hub.drain().await;

    // bob は自分の名義では正当だが、id は alice の行を指している。
    for (n, kind) in [("upd", "resource.updated"), ("del", "resource.deleted")] {
        hub.publish(&event(n, kind, "a1", "bob", Some(BOB))).await;
        hub.drain().await;
        let row = hub.storage.get_resource_by_id("a1").await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{kind} removed alice's row"));
        assert_eq!(row.handle, "alice", "{kind}");
        assert_eq!(row.payload["title"], "mine", "{kind}");
    }

    let del = event("own-del", "resource.deleted", "a1", "alice", Some(ALICE));
    assert_eq!(hub.publish(&del).await, StatusCode::ACCEPTED);
    hub.drain().await;
    assert!(
        hub.storage
            .get_resource_by_id("a1")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn events_keep_working_on_own_resources_after_a_rename() {
    let hub = Events::new().await;
    let created = event("before", "resource.created", "a1", "alice", Some(ALICE));
    assert_eq!(hub.publish(&created).await, StatusCode::ACCEPTED);
    hub.drain().await;
    let usr = hub.storage.ensure_user(ALICE).await.unwrap().usr_id;
    hub.storage
        .rename_handle(&usr, "alice", "alice2")
        .await
        .unwrap();

    let updated = event("after", "resource.updated", "a1", "alice2", Some(ALICE));
    assert_eq!(hub.publish(&updated).await, StatusCode::ACCEPTED);
    hub.drain().await;
    let row = hub.storage.get_resource_by_id("a1").await.unwrap().unwrap();
    assert_eq!(
        (row.handle.as_str(), row.payload["title"].as_str()),
        ("alice2", Some("after"))
    );
}

// 旧版は誰の handle でも受理していた。その未処理分は名義を確かめようがないので適用しない。
#[tokio::test]
async fn events_queued_before_the_publisher_check_are_dead_lettered() {
    let hub = Events::new().await;
    let created = event("mine", "resource.created", "a1", "alice", Some(ALICE));
    assert_eq!(hub.publish(&created).await, StatusCode::ACCEPTED);
    hub.drain().await;

    for (n, kind) in [
        ("oldupd", "resource.updated"),
        ("olddel", "resource.deleted"),
    ] {
        let mut row = event(n, kind, "a1", "alice", None);
        row["received_at"] = json!(1);
        hub.storage
            .db()
            .conn()
            .query("CREATE type::record('hub_event', $id) CONTENT $row")
            .bind(("id", format!("ev_{n}")))
            .bind(("row", row))
            .await
            .unwrap()
            .check()
            .unwrap();
    }
    hub.drain().await;
    let row = hub.storage.get_resource_by_id("a1").await.unwrap().unwrap();
    assert_eq!(row.payload["title"], "mine");
    assert!(hub.log.unprocessed(None).await.unwrap().is_empty());
}

// 検査を通らずに hub_event へ入った行や将来の別経路でも、storage が最後の砦になる。
#[tokio::test]
async fn storage_never_applies_events_to_federation_rows() {
    let hub = Events::new().await;
    let owner = hub.storage.ensure_user(ALICE).await.unwrap().usr_id;
    for (node, row_owner) in [("nd_owned", Some(owner.as_str())), ("nd_legacy", None)] {
        hub.storage
            .register_node(
                Some(node),
                "alice",
                node,
                &[],
                row_owner,
                Visibility::Public,
            )
            .await
            .unwrap();
    }
    let mut n = 0;
    for node in ["nd_owned", "nd_legacy", "nd_new"] {
        for kind in [EventKind::ResourceUpdated, EventKind::ResourceDeleted] {
            for ty in ["memories-atlas", "vp-node"] {
                n += 1;
                hub.log
                    .append(&EventEnvelope {
                        event_id: format!("raw_{n}"),
                        app_id: APP.into(),
                        kind,
                        resource: Resource {
                            id: format!("vp-node:{node}"),
                            r#type: ty.into(),
                            path: "/".into(),
                            handle: "alice".into(),
                            owner: None,
                            visibility: Visibility::Public,
                            payload: json!({}),
                            created_at: "2026-12-29T00:00:00Z".into(),
                            updated_at: "2026-12-29T00:00:00Z".into(),
                        },
                        idempotency: format!("raw_idem_{n}"),
                        emitted_at: "2026-12-29T00:00:00Z".into(),
                    })
                    .await
                    .unwrap();
            }
        }
    }
    hub.drain().await;
    let owner_of = async |node: &str| hub.storage.vp_node_owner(node).await.unwrap();
    assert_eq!(owner_of("nd_owned").await, Some(Some(owner.clone())));
    assert_eq!(owner_of("nd_legacy").await, Some(None));
    assert_eq!(owner_of("nd_new").await, None, "予約 id の新規作成も拒否");
    let kept = hub
        .storage
        .get_resource_by_id("vp-node:nd_owned")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.r#type, "vp-node");
    assert_eq!(kept.payload["node_id"], "nd_owned");
}

// ---------------------------------------------------------- F-02 / F-09

async fn spawn_hub() -> Result<(ServerHandle, String, Storage)> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let st = Storage::new(migrated_db().await);
    let handle = spawn_unison(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
    )
    .await?;
    let local = handle.local_addr();
    Ok((handle, format!("[{}]:{}", local.ip(), local.port()), st))
}

struct Peer {
    client: ProtocolClient,
    nodes: UnisonChannel,
    inbound: mpsc::UnboundedReceiver<Value>,
}

async fn peer(addr: &str, sub: &str) -> Result<Peer> {
    let (tx, inbound) = mpsc::unbounded_channel();
    let client = ProtocolClient::insecure_localhost()?;
    client
        .register_server_channel("relay", move |stream| {
            let tx = tx.clone();
            async move {
                while let Ok(msg) = stream.recv_frame().await {
                    let _ = tx.send(msg.payload_as_value().unwrap_or_default());
                }
                Ok(())
            }
        })
        .await;
    client
        .connect_with_credential(addr, user_jwt(sub).as_bytes())
        .await?;
    let nodes = client.open_channel("nodes").await?;
    Ok(Peer {
        client,
        nodes,
        inbound,
    })
}

impl Peer {
    async fn register(&self, body: Value) -> Result<Value> {
        Ok(self.nodes.request("Register", &body).await?)
    }

    async fn relay(&self, open: Value) -> Result<(UnisonChannel, Value)> {
        let ch = self.client.open_channel("relay").await?;
        ch.send_event("open", &open).await?;
        let status = timeout(WAIT, ch.recv()).await??.payload_as_value()?;
        Ok((ch, status))
    }
}

#[tokio::test]
async fn relay_binds_from_to_a_node_verified_on_the_same_connection() -> Result<()> {
    let (server, addr, _st) = spawn_hub().await?;
    let mut target = peer(&addr, ALICE).await?;
    target
        .register(
            json!({ "node_id": "nd_target", "handle": "target.local", "visibility": "public" }),
        )
        .await?;
    let trusted = peer(&addr, ALICE).await?;
    trusted
        .register(json!({ "node_id": "nd_trusted", "handle": "trusted.local" }))
        .await?;
    let sender = peer(&addr, BOB).await?;
    sender
        .register(json!({ "node_id": "nd_bob", "handle": "bob.local" }))
        .await?;

    for open in [
        json!({ "to": "nd_target" }),
        json!({ "to": "nd_target", "from": "" }),
        json!({ "to": "nd_target", "from": "nd_trusted" }),
        json!({ "to": "nd_target", "from": "nd_nobody" }),
    ] {
        let (_ch, status) = sender.relay(open.clone()).await?;
        assert_eq!(status["status"], "error", "{open} -> {status}");
    }

    let (ch, status) = sender
        .relay(json!({ "to": "nd_target", "from": "nd_bob" }))
        .await?;
    assert_eq!(status["status"], "established", "{status}");
    ch.send_event("msg", &json!({ "hello": 1 })).await?;
    // 拒否された open が 1 つでも届いていれば、先頭がここでずれる。
    let first = timeout(WAIT, target.inbound.recv()).await?.unwrap();
    assert_eq!(first["from"], "nd_bob");
    let second = timeout(WAIT, target.inbound.recv()).await?.unwrap();
    assert_eq!(second["hello"], 1);

    // 外した node_id はもう名乗れない。
    let _: Value = sender
        .nodes
        .request("Unregister", &json!({ "node_id": "nd_bob" }))
        .await?;
    let (_ch, status) = sender
        .relay(json!({ "to": "nd_target", "from": "nd_bob" }))
        .await?;
    assert_eq!(status["status"], "error");
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn relay_to_invisible_nodes_looks_exactly_like_offline() -> Result<()> {
    let (server, addr, st) = spawn_hub().await?;
    let bob = st.ensure_user(BOB).await?.usr_id;
    let carol = st.ensure_user("sub|carol").await?.usr_id;
    let mut target = peer(&addr, ALICE).await?;
    for (id, visibility, audience) in [
        ("nd_private", "private", Value::Null),
        ("nd_shared_carol", "shared", json!({ "users": [carol] })),
        ("nd_shared_bob", "shared", json!({ "users": [bob] })),
    ] {
        let r = target
            .register(json!({
                "node_id": id, "handle": "target.local",
                "visibility": visibility, "audience": audience
            }))
            .await?;
        assert!(r.get("error").is_none(), "{r}");
    }
    let sender = peer(&addr, BOB).await?;
    sender
        .register(json!({ "node_id": "nd_bob", "handle": "bob.local" }))
        .await?;

    for to in ["nd_private", "nd_shared_carol", "nd_absent"] {
        let (_ch, status) = sender.relay(json!({ "to": to, "from": "nd_bob" })).await?;
        assert_eq!(status, json!({ "status": "offline", "detail": to }));
    }

    let (_ch, status) = sender
        .relay(json!({ "to": "nd_shared_bob", "from": "nd_bob" }))
        .await?;
    assert_eq!(status["status"], "established", "{status}");
    let first = timeout(WAIT, target.inbound.recv()).await?.unwrap();
    assert_eq!(first["from"], "nd_bob");
    assert!(
        target.inbound.try_recv().is_err(),
        "不可視宛ての open は届かない"
    );

    // 所有者自身は自分の private Node へ別接続から中継できる。
    let own = peer(&addr, ALICE).await?;
    own.register(json!({ "node_id": "nd_alice2", "handle": "alice2.local" }))
        .await?;
    let (_ch, status) = own
        .relay(json!({ "to": "nd_private", "from": "nd_alice2" }))
        .await?;
    assert_eq!(status["status"], "established", "{status}");
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn register_rejects_handles_claimed_by_someone_else() -> Result<()> {
    let (server, addr, st) = spawn_hub().await?;
    let alice = claim(&st, ALICE, "alice").await;
    let bob = claim(&st, BOB, "bob").await;
    let org = st.get_user_by_handle("anycreative").await?.unwrap().usr_id;
    let p = peer(&addr, BOB).await?;
    let register = async |handle: &str| {
        p.register(json!({ "node_id": "nd_b", "handle": handle, "visibility": "public" }))
            .await
    };

    for handle in [
        "alice",
        "@alice",
        " Alice ",
        "alice/mac",
        "@alice#room",
        "alice~field",
        "anycreative",
        "@AnyCreative",
    ] {
        let r = register(handle).await?;
        assert!(r["error"].is_string(), "{handle}: {r}");
    }
    let leaked = st
        .get_resources_by_handle("alice", &TreeReadOptions::default())
        .await?;
    assert!(leaked.is_empty());

    // VP は hostname を handle に使う。誰の名義でもないラベルは通す。
    for handle in ["bob", "@bob", "Bobs-MacBook-Pro.local", "vp-disco"] {
        let r = register(handle).await?;
        assert!(r.get("error").is_none(), "{handle}: {r}");
        assert_eq!(r["handle"], handle, "応答の handle は送った値のまま");
    }

    // 読むだけの役割では団体を名乗れない。名義を出せる役割なら名乗れる。
    st.add_member(&org, &bob, "guest").await?;
    assert!(register("anycreative").await?["error"].is_string());
    let member = peer(&addr, ALICE).await?;
    st.add_member(&org, &alice, "member").await?;
    let r = member
        .register(json!({ "node_id": "nd_a", "handle": "anycreative" }))
        .await?;
    assert!(r.get("error").is_none(), "{r}");

    // 改名後の取り置き中の旧 handle も本人のもの。
    st.rename_handle(&alice, "alice", "alice2").await?;
    assert!(register("alice").await?["error"].is_string());
    server.shutdown().await?;
    Ok(())
}
