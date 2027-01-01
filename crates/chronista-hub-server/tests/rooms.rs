// mem_1ChqdipcHPGHz7NodRjagE
mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use base64::Engine;
use chronista_hub_server::{
    app::{AppState, build_router_with_presence},
    auth::StubVerifier,
    db::run_pending_migrations,
    event_log::EventLog,
    model::Visibility,
    presence::PresenceHub,
    product_token::ProductTokenStore,
    storage::{NodeRegistration, Storage},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tower::ServiceExt;

struct Hub {
    r: axum::Router,
    st: Storage,
    presence: PresenceHub,
}
fn jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({"sub": sub}).to_string())
    )
}
fn request(method: &str, url: &str, user: &str, body: Value) -> Request<Body> {
    let mut r = Request::builder()
        .method(method)
        .uri(url)
        .header("content-type", "application/json");
    if !user.is_empty() {
        r = r.header("authorization", format!("Bearer {}", jwt(user)));
    }
    r.body(if body.is_null() {
        Body::empty()
    } else {
        Body::from(body.to_string())
    })
    .unwrap()
}
async fn hub() -> Hub {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let db = common::connect_test("chronista", "rooms").await.unwrap();
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await
    .unwrap();
    let st = Storage::new(db.clone());
    let presence = PresenceHub::default();
    let r = build_router_with_presence(
        AppState {
            storage: st.clone(),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "test".into(),
            version: "0".into(),
            moderation: Default::default(),
        },
        presence.clone(),
    );
    Hub { r, st, presence }
}
impl Hub {
    async fn call(&self, method: &str, url: &str, user: &str, body: Value) -> (StatusCode, Value) {
        let r = self
            .r
            .clone()
            .oneshot(request(method, url, user, body))
            .await
            .unwrap();
        let status = r.status();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
    async fn expect(
        &self,
        method: &str,
        url: &str,
        user: &str,
        body: Value,
        status: StatusCode,
    ) -> Value {
        let (s, v) = self.call(method, url, user, body).await;
        assert_eq!(s, status, "{method} {url}: {v}");
        v
    }
    async fn user(&self, name: &str) -> String {
        let u = self.st.ensure_user(name).await.unwrap();
        self.st.claim_handle(&u.usr_id, name).await.unwrap();
        u.usr_id
    }
    async fn org(&self, name: &str) -> Value {
        self.user("alice").await;
        self.expect(
            "POST",
            "/v1/orgs",
            "alice",
            json!({"handle": name, "displayName":"Team"}),
            StatusCode::CREATED,
        )
        .await
    }
    async fn room(&self, org: Option<&str>) -> String {
        let v = self
            .expect(
                "POST",
                "/v1/rooms",
                "alice",
                json!({"name":" Studio ", "org":org}),
                StatusCode::CREATED,
            )
            .await;
        assert_eq!(v["name"], "Studio");
        v["roomId"].as_str().unwrap().into()
    }
    async fn member(&self, base: &str, name: &str) {
        self.user(name).await;
        self.expect(
            "POST",
            &format!("{base}/invites"),
            "alice",
            json!({"user":format!("@{name}")}),
            StatusCode::CREATED,
        )
        .await;
        self.expect(
            "POST",
            &format!("{base}/invites/accept"),
            name,
            json!({}),
            StatusCode::OK,
        )
        .await;
    }
    async fn machine(&self, node: &str, owner: &str) {
        self.st
            .register_node_as(NodeRegistration {
                node_id: Some(node),
                handle: node,
                name: node,
                endpoints: &[],
                owner: Some(owner),
                owner_aliases: &[owner.into()],
                visibility: Visibility::Private,
                audience: None,
            })
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn org_creation_requires_personal_handle_and_caps_concurrent_owners() {
    let h = hub().await;
    h.expect(
        "POST",
        "/v1/orgs",
        "",
        json!({"handle":"team"}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"team"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    h.user("alice").await;
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"chronista"}),
        StatusCode::CONFLICT,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"bad handle"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    h.org("team-one").await;
    h.org("team-two").await;
    let (a, b) = tokio::join!(
        h.call("POST", "/v1/orgs", "alice", json!({"handle":"team-three"})),
        h.call("POST", "/v1/orgs", "alice", json!({"handle":"team-four"})),
    );
    assert!(
        matches!(
            (a.0, b.0),
            (StatusCode::CREATED, StatusCode::FORBIDDEN)
                | (StatusCode::FORBIDDEN, StatusCode::CREATED)
        ),
        "{a:?} {b:?}"
    );
    let v = h
        .expect("GET", "/v1/orgs", "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(v["orgs"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn organization_uses_shared_handle_namespace_and_live_reserves() {
    let h = hub().await;
    let bob = h.user("bob").await;
    h.user("alice").await;
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"bob"}),
        StatusCode::CONFLICT,
    )
    .await;
    h.st.rename_handle(&bob, "bob", "bobby").await.unwrap();
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"bob"}),
        StatusCode::CONFLICT,
    )
    .await;
    h.org("studio").await;
    h.expect(
        "POST",
        "/v1/orgs",
        "alice",
        json!({"handle":"studio"}),
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn org_invite_requires_acceptance_and_protects_last_owner() {
    let h = hub().await;
    h.org("team").await;
    h.user("bob").await;
    h.user("carol").await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "bob",
        json!({"user":"@carol"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@bob","role":"owner"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@team"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@bob","role":"admin"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "GET",
        "/v1/orgs/team",
        "bob",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let pending = h
        .expect("GET", "/v1/orgs", "bob", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(pending["orgs"], json!([]));
    assert_eq!(pending["invites"].as_array().unwrap().len(), 1);
    h.expect(
        "POST",
        "/v1/orgs/team/invites/accept",
        "carol",
        json!({}),
        StatusCode::NOT_FOUND,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites/accept",
        "bob",
        json!({}),
        StatusCode::OK,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CONFLICT,
    )
    .await;
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/@alice",
        "bob",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/me",
        "alice",
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/me",
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect(
        "GET",
        "/v1/orgs/team",
        "bob",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
}

#[tokio::test]
async fn independent_room_invite_accept_leave_and_cancel() {
    let h = hub().await;
    h.user("alice").await;
    h.user("bob").await;
    h.user("carol").await;
    let rm = h.room(None).await;
    let base = format!("/v1/rooms/{rm}");
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect("GET", &base, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
    h.expect(
        "DELETE",
        &format!("{base}/invites/@bob"),
        "carol",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{base}/invites/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.member(&base, "bob").await;
    h.expect("GET", &base, "bob", Value::Null, StatusCode::OK)
        .await;
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "alice",
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect("GET", &base, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect("GET", &base, "alice", Value::Null, StatusCode::NOT_FOUND)
        .await;
}

#[tokio::test]
async fn org_room_access_follows_active_membership_and_room_name_is_validated() {
    let h = hub().await;
    h.org("team").await;
    h.user("bob").await;
    h.expect(
        "POST",
        "/v1/rooms",
        "bob",
        json!({"name":"x", "org":"@team"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    for name in ["".into(), " ".into(), "猫".repeat(101)] {
        h.expect(
            "POST",
            "/v1/rooms",
            "alice",
            json!({"name":name}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    h.member("/v1/orgs/team", "bob").await;
    let rm = h.room(Some("@team")).await;
    let base = format!("/v1/rooms/{rm}");
    h.expect("GET", &base, "bob", Value::Null, StatusCode::OK)
        .await;
    let list = h
        .expect("GET", "/v1/rooms", "bob", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(list["rooms"][0]["roomId"], rm);
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/me",
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect("GET", &base, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
}

#[tokio::test]
async fn room_machine_requires_both_room_authority_and_known_ownership() {
    let h = hub().await;
    let alice = h.user("alice").await;
    let bob = h.user("bob").await;
    let rm = h.room(None).await;
    let machines = format!("/v1/rooms/{rm}/machines");
    h.machine("nd_alice", &alice).await;
    h.machine("nd_bob", &bob).await;
    h.expect(
        "POST",
        &machines,
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    for id in ["nd_unknown", "nd_bob"] {
        h.expect(
            "POST",
            &machines,
            "alice",
            json!({"nodeId":id}),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    h.expect(
        "POST",
        &machines,
        "alice",
        json!({"nodeId":"nd_alice"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{machines}/nd_alice"),
        "bob",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{machines}/nd_alice"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
}

#[tokio::test]
async fn presence_room_audience_rejects_outsiders_and_retracts_open_sse_on_leave() {
    let h = hub().await;
    h.user("alice").await;
    h.user("bob").await;
    let rm = h.room(None).await;
    let base = format!("/v1/rooms/{rm}");
    let card = json!({"kind":"human", "visibility":"shared", "audience":{"groups":[rm]}, "summary":{"statusText":"Alice"}});
    h.expect(
        "PUT",
        "/v1/presence",
        "bob",
        card.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "PUT",
        "/v1/presence",
        "alice",
        json!({"kind":"human","visibility":"shared","audience":{"groups":["rm_missing"]}}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    h.member(&base, "bob").await;
    h.expect("PUT", "/v1/presence", "alice", card, StatusCode::OK)
        .await;
    let r =
        h.r.clone()
            .oneshot(request("GET", "/v1/presence/events", "bob", Value::Null))
            .await
            .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let mut body = r.into_body();
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(String::from_utf8_lossy(&frame).contains("Alice"));
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let ev = String::from_utf8_lossy(&frame);
    assert!(ev.contains("removed"), "{ev}");
    assert!(!ev.contains("Alice"));
    let v = h
        .expect("GET", "/v1/presence", "bob", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(v["presence"], json!([]));
}

#[tokio::test]
async fn org_invite_can_be_declined_and_concurrent_accept_is_single_membership() {
    let h = hub().await;
    h.org("team").await;
    h.user("bob").await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "DELETE",
        "/v1/orgs/team/invites/me",
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites/accept",
        "bob",
        json!({}),
        StatusCode::NOT_FOUND,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/team/invites",
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    let (a, b) = tokio::join!(
        h.call("POST", "/v1/orgs/team/invites/accept", "bob", json!({})),
        h.call("POST", "/v1/orgs/team/invites/accept", "bob", json!({})),
    );
    assert!(
        matches!(
            (a.0, b.0),
            (StatusCode::OK, StatusCode::NOT_FOUND) | (StatusCode::NOT_FOUND, StatusCode::OK)
        ),
        "{a:?} {b:?}"
    );
    let v = h
        .expect("GET", "/v1/orgs/team", "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(v["members"].as_array().unwrap().len(), 2);
    assert_eq!(v["invites"], json!([]));
}

#[tokio::test]
async fn org_removal_retracts_room_presence_and_org_owned_machine_can_be_enrolled() {
    let h = hub().await;
    let org = h.org("team").await;
    h.member("/v1/orgs/team", "bob").await;
    let rm = h.room(Some("@team")).await;
    h.machine("nd_team", org["usrId"].as_str().unwrap()).await;
    h.expect(
        "POST",
        &format!("/v1/rooms/{rm}/machines"),
        "bob",
        json!({"nodeId":"nd_team"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "PUT",
        "/v1/presence",
        "alice",
        json!({"kind":"human", "visibility":"shared", "audience":{"groups":[rm]}}),
        StatusCode::OK,
    )
    .await;
    let r =
        h.r.clone()
            .oneshot(request("GET", "/v1/presence/events", "bob", Value::Null))
            .await
            .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let mut body = r.into_body();
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(String::from_utf8_lossy(&frame).contains("human"));
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/@bob",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(String::from_utf8_lossy(&frame).contains("removed"));
    // Org 所有 Machine (nd_team) は bob 除名後も Room に残り続ける（SEC-1）。
    let detail = h
        .expect(
            "GET",
            &format!("/v1/rooms/{rm}"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(detail["machines"], json!(["nd_team"]), "{detail}");
    h.expect(
        "POST",
        &format!("/v1/rooms/{rm}/machines"),
        "bob",
        json!({"nodeId":"nd_team"}),
        StatusCode::FORBIDDEN,
    )
    .await;
}

#[tokio::test]
async fn membership_refresh_between_sse_frames_keeps_all_pending_removals() {
    let h = hub().await;
    h.user("alice").await;
    let rm = h.room(None).await;
    let base = format!("/v1/rooms/{rm}");
    h.member(&base, "bob").await;
    for card in [
        json!({"kind":"human","visibility":"shared","audience":{"groups":[rm]}}),
        json!({"kind":"club-field","id":"cf_test","visibility":"shared","audience":{"groups":[rm]}}),
    ] {
        h.expect("PUT", "/v1/presence", "alice", card, StatusCode::OK)
            .await;
    }
    let mut body =
        h.r.clone()
            .oneshot(request("GET", "/v1/presence/events", "bob", Value::Null))
            .await
            .unwrap()
            .into_body();
    body.frame().await.unwrap().unwrap();
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let first = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(String::from_utf8_lossy(&first).contains("removed"));
    h.room(None).await;
    let second = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(String::from_utf8_lossy(&second).contains("removed"));
    assert_ne!(first, second);
}

#[tokio::test]
async fn unison_verified_machine_updates_room_groups_and_removal_retracts_subscription()
-> anyhow::Result<()> {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::{ProtocolClient, network::channel::UnisonChannel};
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    h.org("team").await;
    h.member("/v1/orgs/team", "bob").await;
    let bob_id = h.st.get_user_by_sub("bob").await?.unwrap().usr_id;
    let rm = h.room(Some("@team")).await;
    h.machine("nd_bob", &bob_id).await;
    let machine_url = format!("/v1/rooms/{rm}/machines");
    h.expect(
        "POST",
        &machine_url,
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "PUT",
        "/v1/presence",
        "alice",
        json!({"kind":"human","visibility":"shared","audience":{"groups":[rm]}}),
        StatusCode::OK,
    )
    .await;
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        false,
        h.st.clone(),
        h.presence.clone(),
    )
    .await?;
    let alice = ProtocolClient::insecure_localhost()?;
    alice
        .connect_with_credential(&server.local_addr().to_string(), jwt("alice").as_bytes())
        .await?;
    let alice_nodes: UnisonChannel = alice.open_channel("nodes").await?;
    let shared_node: Value = alice_nodes
        .request(
            "Register",
            &json!({
                "node_id":"nd_shared", "handle":"alice", "name":"Shared", "endpoints":[],
                "visibility":"shared", "audience":{"groups":[rm]}
            }),
        )
        .await?;
    assert!(shared_node.get("error").is_none(), "{shared_node}");
    let client = ProtocolClient::insecure_localhost()?;
    client
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await?;
    let presence: UnisonChannel = client.open_channel("presence").await?;
    let snapshot: Value = presence
        .request("Subscribe", &json!({"kind":"human"}))
        .await?;
    assert_eq!(
        snapshot["presence"].as_array().unwrap().len(),
        1,
        "active member sees Room-shared human presence"
    );
    let nodes: UnisonChannel = client.open_channel("nodes").await?;
    let visible: Value = nodes.request("Discover", &json!({})).await?;
    assert!(
        visible["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["node_id"] == "nd_shared")
    );
    let reply: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob","name":"Bob","endpoints":[]}),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");
    // Org を離脱すると、個人 Machine (nd_bob) も room_machine から外れ、購読・Discover から即座に消える（SEC-1）。
    h.expect(
        "DELETE",
        "/v1/orgs/team/members/me",
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let event = tokio::time::timeout(Duration::from_secs(5), presence.recv()).await??;
    assert_eq!(event.method, "removed");
    let data = event.payload_as_value()?;
    assert_eq!(data["kind"], "human");
    assert!(data.get("summary").is_none());
    let hidden: Value = nodes.request("Discover", &json!({})).await?;
    assert!(
        !hidden["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["node_id"] == "nd_shared")
    );
    // 離脱後に nd_bob を再登録しても Room 共有権限は復活しない。
    let reply: Value = nodes
        .request("Unregister", &json!({"node_id":"nd_bob"}))
        .await?;
    assert_eq!(reply["removed"], 1);
    let reply: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob","name":"Bob","endpoints":[]}),
        )
        .await?;
    assert!(reply.get("error").is_none(), "{reply}");
    let still_hidden: Value = nodes.request("Discover", &json!({})).await?;
    assert!(
        !still_hidden["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["node_id"] == "nd_shared")
    );
    let own: UnisonChannel = client.open_channel("presence").await?;
    let denied: Value = own
        .request(
            "Upsert",
            &json!({"kind":"human","visibility":"shared","audience":{"groups":[rm]}}),
        )
        .await?;
    assert!(
        denied.get("error").is_some(),
        "re-registered Machine must NOT grant Room audience after Org leave: {denied}"
    );
    let detail = h
        .expect(
            "GET",
            &format!("/v1/rooms/{rm}"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(detail["machines"], json!([]), "{detail}");
    client.disconnect().await?;
    alice.disconnect().await?;
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn concurrent_owner_departures_keep_one_org_owner() {
    let h = hub().await;
    let org = h.org("team").await;
    let bob = h.user("bob").await;
    h.st.add_member(org["usrId"].as_str().unwrap(), &bob, "owner")
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        h.call("DELETE", "/v1/orgs/team/members/me", "alice", Value::Null),
        h.call("DELETE", "/v1/orgs/team/members/me", "bob", Value::Null),
    );
    assert!(
        matches!(
            (a.0, b.0),
            (StatusCode::NO_CONTENT, StatusCode::CONFLICT)
                | (StatusCode::CONFLICT, StatusCode::NO_CONTENT)
        ),
        "{a:?} {b:?}"
    );
}

#[tokio::test]
async fn guest_cannot_enter_org_room_and_migration_is_idempotent_with_rows() {
    let h = hub().await;
    let org = h.org("team").await;
    let bob = h.user("bob").await;
    h.st.add_member(org["usrId"].as_str().unwrap(), &bob, "guest")
        .await
        .unwrap();
    let rm = h.room(Some("@team")).await;
    h.expect(
        "GET",
        &format!("/v1/rooms/{rm}"),
        "bob",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "POST",
        "/v1/rooms",
        "bob",
        json!({"name":"guest room","org":"@team"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    h.st.db()
        .conn()
        .query(include_str!("../../../migrations/015_orgs_and_rooms.surql"))
        .await
        .unwrap()
        .check()
        .unwrap();
    h.expect(
        "GET",
        &format!("/v1/rooms/{rm}"),
        "alice",
        Value::Null,
        StatusCode::OK,
    )
    .await;
}

#[tokio::test]
async fn active_machine_and_legacy_owner_can_be_enrolled_but_ownerless_cannot() {
    let h = hub().await;
    h.user("alice").await;
    let rm = h.room(None).await;
    let url = format!("/v1/rooms/{rm}/machines");
    h.expect(
        "PUT",
        "/v1/presence",
        "alice",
        json!({"kind":"machine","id":"nd_ephemeral"}),
        StatusCode::OK,
    )
    .await;
    h.expect(
        "POST",
        &url,
        "alice",
        json!({"nodeId":"nd_ephemeral"}),
        StatusCode::CREATED,
    )
    .await;
    h.machine("nd_legacy", "alice").await;
    h.expect(
        "POST",
        &url,
        "alice",
        json!({"nodeId":"nd_legacy"}),
        StatusCode::CREATED,
    )
    .await;
    h.st.register_node_as(NodeRegistration {
        node_id: Some("nd_ownerless"),
        handle: "none",
        name: "none",
        endpoints: &[],
        owner: None,
        owner_aliases: &[],
        visibility: Visibility::Private,
        audience: None,
    })
    .await
    .unwrap();
    h.expect(
        "POST",
        &url,
        "alice",
        json!({"nodeId":"nd_ownerless"}),
        StatusCode::FORBIDDEN,
    )
    .await;
}

/// 表示用の handle / room 名は additive に添える。ID（コマンド・認可の正本）は変えない。
#[tokio::test]
async fn invites_and_members_carry_display_handles_alongside_ids() {
    let h = hub().await;
    h.org("studio").await;
    let bob = h.user("bob").await;
    let org_id = h
        .expect(
            "GET",
            "/v1/orgs/studio",
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await["usrId"]
        .as_str()
        .unwrap()
        .to_string();
    h.expect(
        "POST",
        "/v1/orgs/studio/invites",
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    let orgs = h
        .expect("GET", "/v1/orgs", "bob", Value::Null, StatusCode::OK)
        .await;
    let inv = &orgs["invites"][0];
    assert_eq!(inv["orgUser"], org_id.as_str(), "{orgs}");
    assert_eq!(inv["orgHandle"], "studio", "{orgs}");
    assert_eq!(inv["inviterHandle"], "alice", "{orgs}");
    assert_eq!(inv["inviteeUser"], bob.as_str(), "{orgs}");
    assert_eq!(inv["inviteeHandle"], "bob", "{orgs}");
    assert!(inv.get("roomName").is_none(), "{orgs}");
    let detail = h
        .expect(
            "GET",
            "/v1/orgs/studio",
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(detail["members"][0]["memberHandle"], "alice", "{detail}");
    assert_eq!(detail["invites"][0]["inviteeHandle"], "bob", "{detail}");

    let rm = h.room(None).await;
    let base = format!("/v1/rooms/{rm}");
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    let rooms = h
        .expect("GET", "/v1/rooms", "bob", Value::Null, StatusCode::OK)
        .await;
    let inv = &rooms["invites"][0];
    assert_eq!(inv["roomId"], rm.as_str(), "{rooms}");
    assert_eq!(inv["roomName"], "Studio", "{rooms}");
    assert_eq!(inv["inviterHandle"], "alice", "{rooms}");
    assert_eq!(inv["inviteeHandle"], "bob", "{rooms}");
    assert!(inv.get("orgHandle").is_none(), "{rooms}");
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(
        detail["members"][0]["memberUser"]
            .as_str()
            .map(|s| s.starts_with("usr_")),
        Some(true)
    );
    assert_eq!(detail["members"][0]["memberHandle"], "alice", "{detail}");
    assert_eq!(detail["invites"][0]["inviteeHandle"], "bob", "{detail}");

    // handle 未取得の人は key 自体を出さない（旧クライアントにも無害な optional）。
    let nameless = h.st.ensure_user("nameless").await.unwrap().usr_id;
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":nameless}),
        StatusCode::CREATED,
    )
    .await;
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    let row = detail["invites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["inviteeUser"] == nameless.as_str())
        .unwrap();
    assert!(row.get("inviteeHandle").is_none(), "{detail}");
}
