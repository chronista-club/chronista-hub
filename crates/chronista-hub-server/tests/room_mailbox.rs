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
    let db = common::connect_test("chronista", "room_mailbox")
        .await
        .unwrap();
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
async fn mailbox_orders_parallel_posts_and_recovers_offline_pages() {
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let url = format!("/v1/rooms/{room}/messages");
    let posts = (0..12).map(|n| {
        h.call(
            "POST",
            &url,
            "alice",
            json!({"body":format!(" message {n} "),"target":"agent@machine"}),
        )
    });
    let mut seqs = Vec::new();
    for (status, msg) in futures_util::future::join_all(posts).await {
        assert_eq!(status, StatusCode::CREATED, "{msg}");
        seqs.push(msg["seq"].as_u64().unwrap());
        assert_eq!(msg["target"], "agent@machine");
    }
    seqs.sort();
    assert_eq!(seqs, (1..=12).collect::<Vec<_>>());
    let page = h
        .expect(
            "GET",
            &format!("{url}?after_seq=3&limit=4"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(page["lastSeq"], 12);
    assert_eq!(page["hasMore"], true);
    assert_eq!(
        page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["seq"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![4, 5, 6, 7]
    );
    let tail = h
        .expect(
            "GET",
            &format!("{url}?after_seq=7"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(tail["hasMore"], false);
    assert_eq!(tail["messages"].as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn mailbox_auth_validation_and_tombstone_erasure() {
    let h = hub().await;
    let alice = h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");
    let url = format!("{base}/messages");
    h.expect("GET", &url, "", Value::Null, StatusCode::UNAUTHORIZED)
        .await;
    h.expect(
        "GET",
        "/v1/rooms/rm_absent/messages",
        "alice",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    h.user("bob").await;
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":"@bob"}),
        StatusCode::CREATED,
    )
    .await;
    for method in ["GET", "POST"] {
        h.expect(
            method,
            &url,
            "bob",
            json!({"body":"hidden"}),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    h.expect(
        "POST",
        &format!("{base}/invites/accept"),
        "bob",
        json!({}),
        StatusCode::OK,
    )
    .await;
    for body in [
        json!({"body":"  "}),
        json!({"body":"x".repeat(4001)}),
        json!({"body":"x","target":" "}),
        json!({"body":"x","target":"a\nb"}),
        json!({"body":"x","target":"a".repeat(129)}),
    ] {
        h.expect("POST", &url, "alice", body, StatusCode::BAD_REQUEST)
            .await;
    }
    for query in ["limit=0", "limit=201", "after_seq=-1"] {
        h.expect(
            "GET",
            &format!("{url}?{query}"),
            "alice",
            Value::Null,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let msg = h
        .expect(
            "POST",
            &url,
            "alice",
            json!({"body":" secret ","target":" agent@machine "}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(msg["body"], "secret");
    assert_eq!(msg["senderId"], alice);
    let del = format!("{url}/{}", msg["msgId"].as_str().unwrap());
    h.expect("DELETE", &del, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
    let tomb = h
        .expect("DELETE", &del, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(tomb["deleted"], true);
    assert_eq!(tomb["seq"], 1);
    assert!(tomb["body"].is_null() && tomb["target"].is_null());
    assert_eq!(
        h.expect("DELETE", &del, "alice", Value::Null, StatusCode::OK)
            .await,
        tomb
    );
    let mut res =
        h.st.db()
            .conn()
            .query("SELECT body, target FROM room_message")
            .await
            .unwrap()
            .check()
            .unwrap();
    let rows: Vec<Value> = res.take(0).unwrap();
    assert_eq!(rows[0]["body"], "");
    assert!(rows[0]["target"].is_null());
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect("GET", &url, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let mut res =
        h.st.db()
            .conn()
            .query("SELECT * FROM room_message")
            .await
            .unwrap()
            .check()
            .unwrap();
    let rows: Vec<Value> = res.take(0).unwrap();
    assert!(rows.is_empty());
}

#[tokio::test]
async fn mailbox_sse_delivers_then_revokes_without_further_posts() {
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");
    h.member(&base, "bob").await;
    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events?after_seq=0"),
                "bob",
                Value::Null,
            ))
            .await
            .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    async fn frame(body: &mut Body) -> String {
        let f = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        String::from_utf8(f.into_data().unwrap().to_vec()).unwrap()
    }
    assert!(frame(&mut body).await.contains("event: snapshot"));
    let msg = h
        .expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":"hello"}),
            StatusCode::CREATED,
        )
        .await;
    assert!(frame(&mut body).await.contains("event: message\n"));
    h.expect(
        "DELETE",
        &format!("{base}/messages/{}", msg["msgId"].as_str().unwrap()),
        "alice",
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let deleted = frame(&mut body).await;
    assert!(deleted.contains("event: message_deleted") && !deleted.contains("hello"));
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect(
        "POST",
        &format!("{base}/messages"),
        "alice",
        json!({"body":"must not leak"}),
        StatusCode::CREATED,
    )
    .await;
    assert!(frame(&mut body).await.contains("event: revoked"));
    assert!(
        tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn verified_machine_recovers_sends_and_revokes_on_exclusion() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    h.org("studio").await;
    h.member("/v1/orgs/studio", "bob").await;
    let bob = h.st.ensure_user("bob").await.unwrap().usr_id;
    h.machine("nd_bob", &bob).await;
    let room = h.room(Some("studio")).await;
    let base = format!("/v1/rooms/{room}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    let msg = h
        .expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":"while asleep","target":"agent@machine"}),
            StatusCode::CREATED,
        )
        .await;
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let client = ProtocolClient::insecure_localhost().unwrap();
    client
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await
        .unwrap();
    let rooms = client.open_channel("rooms").await.unwrap();
    let denied: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"spoof","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert!(denied.get("error").is_some());
    let nodes = client.open_channel("nodes").await.unwrap();
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob-machine"}),
        )
        .await
        .unwrap();
    assert!(registered.get("error").is_none(), "{registered}");
    let listed: Value = rooms.request("ListRooms", &json!({})).await.unwrap();
    assert!(
        listed["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == room)
    );
    let recovered: Value = rooms
        .request("ListMessages", &json!({"room_id":room,"after_seq":0}))
        .await
        .unwrap();
    assert_eq!(recovered["messages"][0], msg);
    let sent: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"awake","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert_eq!(sent["senderKind"], "machine", "{sent}");
    assert_eq!(sent["senderId"], "nd_bob");
    let spoof_alice: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"spoof","as_machine":"nd_alice"}),
        )
        .await
        .unwrap();
    assert!(spoof_alice.get("error").is_some(), "{spoof_alice}");
    let deleted: Value = rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":room,"msg_id":sent["msgId"],"as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert_eq!(deleted["deleted"], true, "{deleted}");
    let sub = client.open_channel("rooms").await.unwrap();
    let snapshot: Value = sub
        .request("SubscribeRoom", &json!({"room_id":room,"after_seq":0}))
        .await
        .unwrap();
    assert_eq!(snapshot["event"], "snapshot", "{snapshot}");
    assert_eq!(snapshot["messages"].as_array().unwrap().len(), 2);
    // Unregister は room_machine も同時に外す（SEC-3）。
    let unregistered: Value = nodes
        .request("Unregister", &json!({"node_id":"nd_bob"}))
        .await
        .unwrap();
    assert!(unregistered.get("error").is_none(), "{unregistered}");
    let denied: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"verification gone","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert!(denied.get("error").is_some(), "{denied}");
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!([]), "{detail}");
    // 再登録・再在籍させた上で、DELETE /machines/{node} による除外後は as_machine 投稿が拒否されること。
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob-machine"}),
        )
        .await
        .unwrap();
    assert!(registered.get("error").is_none(), "{registered}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{base}/machines/nd_bob"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let denied: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"excluded","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert!(denied.get("error").is_some(), "{denied}");
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn queued_messages_are_redacted_and_room_deletion_revokes_snapshot() {
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");
    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events"),
                "alice",
                Value::Null,
            ))
            .await
            .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body();
    let snapshot = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(
        String::from_utf8(snapshot.to_vec())
            .unwrap()
            .contains("\"messages\":[]")
    );
    let first = h
        .expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":"first"}),
            StatusCode::CREATED,
        )
        .await;
    let second = h
        .expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":"erase before draining","target":"agent@secret"}),
            StatusCode::CREATED,
        )
        .await;
    let first_event = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(
        String::from_utf8(first_event.to_vec())
            .unwrap()
            .contains(first["msgId"].as_str().unwrap())
    );
    h.expect(
        "DELETE",
        &format!("{base}/messages/{}", second["msgId"].as_str().unwrap()),
        "alice",
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let next = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    let next = String::from_utf8(next.to_vec()).unwrap();
    assert!(
        next.contains("event: message_deleted")
            && !next.contains("erase before draining")
            && !next.contains("agent@secret"),
        "{next}"
    );
    let unopened =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events?after_seq=0"),
                "alice",
                Value::Null,
            ))
            .await
            .unwrap();
    h.expect(
        "DELETE",
        &format!("{base}/members/me"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    for mut body in [stream, unopened.into_body()] {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        assert!(
            String::from_utf8(frame.to_vec())
                .unwrap()
                .contains("event: revoked")
        );
        assert!(body.frame().await.is_none());
    }
}

#[tokio::test]
async fn mailbox_org_admin_can_delete_and_removal_revokes_sse() {
    let h = hub().await;
    h.org("studio").await;
    h.user("bob").await;
    h.expect(
        "POST",
        "/v1/orgs/studio/invites",
        "alice",
        json!({"user":"@bob", "role":"admin"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "POST",
        "/v1/orgs/studio/invites/accept",
        "bob",
        json!({}),
        StatusCode::OK,
    )
    .await;
    let room = h.room(Some("studio")).await;
    let base = format!("/v1/rooms/{room}");
    let message = h
        .expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":"moderate"}),
            StatusCode::CREATED,
        )
        .await;
    let deleted = h
        .expect(
            "DELETE",
            &format!("{base}/messages/{}", message["msgId"].as_str().unwrap()),
            "bob",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(deleted["deleted"], true);
    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events?after_seq=0"),
                "bob",
                Value::Null,
            ))
            .await
            .unwrap();
    let mut stream = response.into_body();
    let snapshot = String::from_utf8(
        stream
            .frame()
            .await
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(snapshot.contains("event: snapshot") && !snapshot.contains("moderate"));
    h.expect(
        "DELETE",
        "/v1/orgs/studio/members/bob",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let revoked = tokio::time::timeout(Duration::from_secs(2), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(
        String::from_utf8(revoked.to_vec())
            .unwrap()
            .contains("event: revoked")
    );
    h.expect(
        "POST",
        &format!("{base}/messages"),
        "bob",
        json!({"body":"after removal"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    h.expect(
        "POST",
        &format!("{base}/messages"),
        "alice",
        json!({"body":"no seq gap"}),
        StatusCode::CREATED,
    )
    .await;
    let page = h
        .expect(
            "GET",
            &format!("{base}/messages"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(page["lastSeq"], 2);
}

#[tokio::test]
async fn mailbox_migration_is_idempotent_with_existing_messages() {
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let url = format!("/v1/rooms/{room}/messages");
    let message = h
        .expect(
            "POST",
            &url,
            "alice",
            json!({"body":"persist"}),
            StatusCode::CREATED,
        )
        .await;
    h.st.db()
        .conn()
        .query(include_str!("../../../migrations/016_room_mailbox.surql"))
        .await
        .unwrap()
        .check()
        .unwrap();
    let page = h
        .expect("GET", &url, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(page["messages"][0], message);
    assert_eq!(
        h.expect(
            "POST",
            &url,
            "alice",
            json!({"body":"next"}),
            StatusCode::CREATED
        )
        .await["seq"],
        2
    );
}

#[tokio::test]
async fn http_machine_owner_can_delete_but_another_member_cannot() {
    use chronista_hub_server::{presence::resolve_caller, storage::MessageInput};
    use std::collections::BTreeSet;
    let h = hub().await;
    h.org("studio").await;
    h.member("/v1/orgs/studio", "bob").await;
    h.member("/v1/orgs/studio", "carol").await;
    let bob = resolve_caller(&h.st, "bob").await.unwrap();
    h.machine("nd_bob", &bob.usr_id).await;
    let room = h.room(Some("studio")).await;
    let base = format!("/v1/rooms/{room}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    let message =
        h.st.send_room_message(
            &room,
            &bob,
            &BTreeSet::from(["nd_bob".into()]),
            &MessageInput {
                body: "from machine".into(),
                target: Some("agent@machine".into()),
                as_machine: Some("nd_bob".into()),
            },
        )
        .await
        .unwrap();
    let url = format!("{base}/messages/{}", message.msg_id);
    h.expect("DELETE", &url, "carol", Value::Null, StatusCode::FORBIDDEN)
        .await;
    let deleted = h
        .expect("DELETE", &url, "bob", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(deleted["deleted"], true);
    assert_eq!(deleted["senderKind"], "machine");
    assert_eq!(deleted["seq"], 1);
    assert!(deleted["body"].is_null() && deleted["target"].is_null());
}

#[tokio::test]
async fn future_cursor_never_rewinds_on_http_or_unison_snapshot() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");
    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events?after_seq=2"),
                "alice",
                Value::Null,
            ))
            .await
            .unwrap();
    let mut body = response.into_body();
    assert!(
        String::from_utf8(
            body.frame()
                .await
                .unwrap()
                .unwrap()
                .into_data()
                .unwrap()
                .to_vec()
        )
        .unwrap()
        .contains("event: snapshot")
    );
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let client = ProtocolClient::insecure_localhost().unwrap();
    client
        .connect_with_credential(&server.local_addr().to_string(), jwt("alice").as_bytes())
        .await
        .unwrap();
    let channel = client.open_channel("rooms").await.unwrap();
    let snapshot: Value = channel
        .request("SubscribeRoom", &json!({"room_id":room,"after_seq":2}))
        .await
        .unwrap();
    assert_eq!(snapshot["lastSeq"], 0);
    for n in 1..=2 {
        h.expect(
            "POST",
            &format!("{base}/messages"),
            "alice",
            json!({"body":format!("before cursor {n}")}),
            StatusCode::CREATED,
        )
        .await;
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(150), body.frame())
            .await
            .is_err(),
        "HTTP rewound future cursor"
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(150), channel.recv())
            .await
            .is_err(),
        "Unison rewound future cursor"
    );
    h.expect(
        "POST",
        &format!("{base}/messages"),
        "alice",
        json!({"body":"after cursor"}),
        StatusCode::CREATED,
    )
    .await;
    let frame = tokio::time::timeout(Duration::from_secs(3), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert!(
        String::from_utf8(frame.to_vec())
            .unwrap()
            .contains("\"seq\":3")
    );
    let event = tokio::time::timeout(Duration::from_secs(3), channel.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event.payload_as_value().unwrap()["seq"], 3);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn bounded_snapshot_streams_large_backlog_without_skipping() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    let actor = h.user("alice").await;
    let room = h.room(None).await;
    // Legal stored messages whose all-at-once snapshot exceeds Unison's decoded frame limit.
    let body = "🦀".repeat(4000);
    h.st.db().conn().query("BEGIN TRANSACTION;
        FOR $n IN $seqs {
            CREATE room_message CONTENT { msg_id: 'msg_seed_' + <string> $n, room_id: $room, seq: $n, sender_kind: 'human', sender_id: $actor, body: $body };
        };
        UPDATE type::record('room', $room) SET last_seq = 1100;
        COMMIT TRANSACTION;")
        .bind(("seqs", (1..=1100).collect::<Vec<i64>>()))
        .bind(("room", room.clone())).bind(("actor", actor)).bind(("body", body))
        .await.unwrap().check().unwrap();
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let client = ProtocolClient::insecure_localhost().unwrap();
    client
        .connect_with_credential(&server.local_addr().to_string(), jwt("alice").as_bytes())
        .await
        .unwrap();
    let channel = client.open_channel("rooms").await.unwrap();
    let snapshot: Value = tokio::time::timeout(
        Duration::from_secs(30),
        channel.request("SubscribeRoom", &json!({"room_id":room,"after_seq":0})),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(snapshot["messages"].as_array().unwrap().len(), 200);
    assert_eq!(snapshot["messages"][0]["seq"], 1);
    assert_eq!(snapshot["messages"][199]["seq"], 200);
    assert_eq!(snapshot["lastSeq"], 1100);
    // One delta proves continuation after the capped initial frame; a short tail checks exhaustion.
    let event = tokio::time::timeout(Duration::from_secs(10), channel.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event.payload_as_value().unwrap()["seq"], 201);
    channel.close().await.unwrap();
    let channel = client.open_channel("rooms").await.unwrap();
    let snapshot: Value = channel
        .request("SubscribeRoom", &json!({"room_id":room,"after_seq":895}))
        .await
        .unwrap();
    assert_eq!(snapshot["messages"].as_array().unwrap().len(), 200);
    assert_eq!(snapshot["messages"][199]["seq"], 1095);
    for seq in 1096..=1100 {
        let event = tokio::time::timeout(Duration::from_secs(10), channel.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.payload_as_value().unwrap()["seq"], seq);
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(150), channel.recv())
            .await
            .is_err()
    );
    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("/v1/rooms/{room}/events?after_seq=895"),
                "alice",
                Value::Null,
            ))
            .await
            .unwrap();
    let mut stream = response.into_body();
    let text = String::from_utf8(
        stream
            .frame()
            .await
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let data = text
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    let snapshot: Value = serde_json::from_str(data).unwrap();
    assert_eq!(snapshot["messages"].as_array().unwrap().len(), 200);
    assert_eq!(snapshot["lastSeq"], 1100);
    for seq in 1096..=1100 {
        let text = String::from_utf8(
            stream
                .frame()
                .await
                .unwrap()
                .unwrap()
                .into_data()
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        let event: Value = serde_json::from_str(
            text.lines()
                .find_map(|line| line.strip_prefix("data: "))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(event["seq"], seq);
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(150), stream.frame())
            .await
            .is_err()
    );
    server.shutdown().await.unwrap();
}

/// 送信者の `@handle` は表示用に添えるだけ。`senderId` は正本のまま、Machine 送信には付かない。
#[tokio::test]
async fn messages_carry_sender_handle_on_every_read_path() {
    let h = hub().await;
    let alice = h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");
    h.member(&base, "bob").await;
    let url = format!("{base}/messages");
    let posted = h
        .expect(
            "POST",
            &url,
            "alice",
            json!({"body":"hi"}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(posted["senderId"], alice.as_str());
    assert_eq!(posted["senderHandle"], "alice", "{posted}");
    h.expect(
        "POST",
        &url,
        "bob",
        json!({"body":"yo"}),
        StatusCode::CREATED,
    )
    .await;
    let page = h
        .expect("GET", &url, "bob", Value::Null, StatusCode::OK)
        .await;
    let handles: Vec<_> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["senderHandle"].clone())
        .collect();
    assert_eq!(handles, vec![json!("alice"), json!("bob")], "{page}");

    let deleted = h
        .expect(
            "DELETE",
            &format!("{url}/{}", posted["msgId"].as_str().unwrap()),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(deleted["deleted"], true);
    assert_eq!(deleted["senderHandle"], "alice", "{deleted}");

    let response =
        h.r.clone()
            .oneshot(request(
                "GET",
                &format!("{base}/events?after_seq=0"),
                "bob",
                Value::Null,
            ))
            .await
            .unwrap();
    let mut body = response.into_body();
    let snapshot = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let snapshot = String::from_utf8(snapshot.into_data().unwrap().to_vec()).unwrap();
    assert!(snapshot.contains(r#""senderHandle":"bob""#), "{snapshot}");
    h.expect(
        "POST",
        &url,
        "alice",
        json!({"body":"live"}),
        StatusCode::CREATED,
    )
    .await;
    let live = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let live = String::from_utf8(live.into_data().unwrap().to_vec()).unwrap();
    assert!(live.contains(r#""senderHandle":"alice""#), "{live}");
}

/// handle が引けない発言（handle 未取得・登録削除済み Machine）は key ごと省く。
/// 登録済み Machine の発言と GetRoom には handle が付く（mem_1CiRN8bc8K9sTKcW4HMh9X）。
#[tokio::test]
async fn sender_handle_is_omitted_when_unresolvable_and_present_on_public_reads() {
    let h = hub().await;
    h.org("studio").await;
    h.member("/v1/orgs/studio", "bob").await;
    let bob = h.st.ensure_user("bob").await.unwrap().usr_id;
    h.machine("nd_bob", &bob).await;
    let room = h.room(Some("studio")).await;
    let base = format!("/v1/rooms/{room}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    let nameless = h.st.ensure_user("nameless").await.unwrap().usr_id;
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":nameless}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "POST",
        &format!("{base}/invites/accept"),
        "nameless",
        json!({}),
        StatusCode::OK,
    )
    .await;
    let url = format!("{base}/messages");
    let silent = h
        .expect(
            "POST",
            &url,
            "nameless",
            json!({"body":"no handle yet"}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(silent["senderId"], nameless.as_str());
    assert!(silent.get("senderHandle").is_none(), "{silent}");

    // 登録済み Machine の発言（Unison の as_machine）には nodes 登録の handle が付く。
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let client = ProtocolClient::insecure_localhost().unwrap();
    client
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await
        .unwrap();
    let nodes = client.open_channel("nodes").await.unwrap();
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob-machine"}),
        )
        .await
        .unwrap();
    assert!(registered.get("error").is_none(), "{registered}");

    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(
        detail["machineHandles"],
        json!({"nd_bob": "bob-machine"}),
        "{detail}"
    );

    let rooms = client.open_channel("rooms").await.unwrap();
    let machine: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"from machine","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert_eq!(machine["senderKind"], "machine", "{machine}");
    assert_eq!(machine["senderHandle"], "bob-machine", "{machine}");
    let human: Value = rooms
        .request("SendMessage", &json!({"room_id":room,"body":"from bob"}))
        .await
        .unwrap();
    assert_eq!(human["senderHandle"], "bob", "{human}");

    // 公開 Room は非メンバーも読める。読取経路でも Machine と Human の handle が付く。
    let alice = h.st.ensure_user("alice").await.unwrap().usr_id;
    h.st.update_room(
        &alice,
        &room,
        chronista_hub_server::storage::RoomPatch {
            is_public: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    h.user("carol").await;
    let page = h
        .expect("GET", &url, "carol", Value::Null, StatusCode::OK)
        .await;
    let by_seq: Vec<_> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.get("senderHandle").cloned())
        .collect();
    assert_eq!(
        by_seq,
        vec![None, Some(json!("bob-machine")), Some(json!("bob"))],
        "{page}"
    );

    // Machine が Unregister されて hub_resource から消えた後は key ごと省かれる。
    let unreg: Value = nodes
        .request("Unregister", &json!({"node_id":"nd_bob"}))
        .await
        .unwrap();
    assert!(unreg.get("error").is_none(), "{unreg}");
    let detail_after = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail_after["machineHandles"], json!({}), "{detail_after}");
    let page_after = h
        .expect("GET", &url, "carol", Value::Null, StatusCode::OK)
        .await;
    assert!(
        page_after["messages"][1].get("senderHandle").is_none(),
        "{page_after}"
    );
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn sec1_removed_or_departed_member_loses_machine_room_access() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    let org = h.org("sec1").await;
    let org_id = org["usrId"].as_str().unwrap().to_string();
    h.member("/v1/orgs/sec1", "bob").await;
    let bob = h.st.get_user_by_sub("bob").await.unwrap().unwrap().usr_id;
    h.machine("nd_bob", &bob).await;
    h.machine("nd_team", &org_id).await;
    let org_room = h.room(Some("@sec1")).await;
    let org_base = format!("/v1/rooms/{org_room}");
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "bob",
        json!({"nodeId":"nd_team"}),
        StatusCode::CREATED,
    )
    .await;

    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let bob_cli = ProtocolClient::insecure_localhost().unwrap();
    bob_cli
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await
        .unwrap();
    let nodes = bob_cli.open_channel("nodes").await.unwrap();
    let reg: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob","handle":"bob-machine"}),
        )
        .await
        .unwrap();
    assert!(reg.get("error").is_none(), "{reg}");
    let rooms = bob_cli.open_channel("rooms").await.unwrap();
    let sub = bob_cli.open_channel("rooms").await.unwrap();
    let snap: Value = sub
        .request("SubscribeRoom", &json!({"room_id":org_room}))
        .await
        .unwrap();
    assert_eq!(snap["event"], "snapshot", "{snap}");

    // Case A: Org kick removes personal machine nd_bob, revokes subscription, preserves Org machine nd_team.
    h.expect(
        "DELETE",
        "/v1/orgs/sec1/members/@bob",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let ev = tokio::time::timeout(Duration::from_secs(3), sub.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ev.method, "revoked");
    let detail = h
        .expect("GET", &org_base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!(["nd_team"]), "{detail}");
    for (method, payload) in [
        ("GetRoom", json!({"room_id":org_room})),
        ("ListMessages", json!({"room_id":org_room,"after_seq":0})),
        ("SubscribeRoom", json!({"room_id":org_room})),
        (
            "SendMessage",
            json!({"room_id":org_room,"body":"leak","as_machine":"nd_bob"}),
        ),
    ] {
        let res: Value = rooms.request(method, &payload).await.unwrap();
        assert!(res.get("error").is_some(), "{method} must fail: {res}");
    }
    let listed: Value = rooms.request("ListRooms", &json!({})).await.unwrap();
    assert!(
        !listed["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == org_room),
        "{listed}"
    );

    // Case B: Re-invite bob, enroll nd_bob, then Org self-leave also evicts nd_bob.
    h.member("/v1/orgs/sec1", "bob").await;
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "DELETE",
        "/v1/orgs/sec1/members/me",
        "bob",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let detail = h
        .expect("GET", &org_base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!(["nd_team"]), "{detail}");

    // Case C: Independent Room kick/ban evicts nd_bob and blocks machine access.
    let ind_room = h.room(None).await;
    let ind_base = format!("/v1/rooms/{ind_room}");
    h.member(&ind_base, "bob").await;
    h.st.db()
        .conn()
        .query("CREATE room_machine CONTENT { room_id: $room, node_id: 'nd_bob', added_by: $bob, owner_user: $bob };")
        .bind(("room", ind_room.clone()))
        .bind(("bob", bob.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    h.expect(
        "DELETE",
        &format!("{ind_base}/members/@bob"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let detail = h
        .expect("GET", &ind_base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!([]), "{detail}");
    let denied: Value = rooms
        .request(
            "SendMessage",
            &json!({"room_id":ind_room,"body":"after kick","as_machine":"nd_bob"}),
        )
        .await
        .unwrap();
    assert!(denied.get("error").is_some(), "{denied}");
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn sec2_org_removal_revokes_creator_room_owner_and_room_removal_preserves_org_room() {
    let h = hub().await;
    h.org("sec2").await;
    h.member("/v1/orgs/sec2", "bob").await;

    let rm1 = h
        .expect(
            "POST",
            "/v1/rooms",
            "bob",
            json!({"name":"Bob Org Room 1", "org":"@sec2"}),
            StatusCode::CREATED,
        )
        .await["roomId"]
        .as_str()
        .unwrap()
        .to_string();
    let rm2 = h
        .expect(
            "POST",
            "/v1/rooms",
            "bob",
            json!({"name":"Bob Org Room 2", "org":"@sec2"}),
            StatusCode::CREATED,
        )
        .await["roomId"]
        .as_str()
        .unwrap()
        .to_string();
    h.expect(
        "POST",
        &format!("/v1/rooms/{rm1}/messages"),
        "bob",
        json!({"body":"hello 1"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "POST",
        &format!("/v1/rooms/{rm2}/messages"),
        "bob",
        json!({"body":"hello 2"}),
        StatusCode::CREATED,
    )
    .await;
    h.user("carol").await;

    // (b) Room 側から Org Room 作成者 bob を除名しても 204 で Room と履歴が保持される（409 にも削除にもならない）。
    h.expect(
        "DELETE",
        &format!("/v1/rooms/{rm2}/members/@bob"),
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let detail2 = h
        .expect(
            "GET",
            &format!("/v1/rooms/{rm2}"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert!(
        !detail2["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["memberHandle"] == "bob"),
        "{detail2}"
    );
    let msgs2 = h
        .expect(
            "GET",
            &format!("/v1/rooms/{rm2}/messages?after_seq=0"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(msgs2["messages"].as_array().unwrap().len(), 1, "{msgs2}");

    // (a) Org から bob を除名すると、bob が作成した Org Room (rm1) の権限も即座に失われる。
    h.expect(
        "DELETE",
        "/v1/orgs/sec2/members/@bob",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    for (method, path, body) in [
        ("GET", format!("/v1/rooms/{rm1}"), Value::Null),
        (
            "POST",
            format!("/v1/rooms/{rm1}/messages"),
            json!({"body":"after removal"}),
        ),
        (
            "POST",
            format!("/v1/rooms/{rm1}/invites"),
            json!({"user":"@carol"}),
        ),
    ] {
        h.expect(method, &path, "bob", body, StatusCode::FORBIDDEN)
            .await;
    }
    let msgs1 = h
        .expect(
            "GET",
            &format!("/v1/rooms/{rm1}/messages?after_seq=0"),
            "alice",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(msgs1["messages"].as_array().unwrap().len(), 1, "{msgs1}");
}

#[tokio::test]
async fn sec3_unregistered_node_reregistered_by_other_user_cannot_inherit_room_access() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    let alice_id = h.user("alice").await;
    h.user("mallory").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");

    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let alice_cli = ProtocolClient::insecure_localhost().unwrap();
    alice_cli
        .connect_with_credential(&server.local_addr().to_string(), jwt("alice").as_bytes())
        .await
        .unwrap();
    let alice_nodes = alice_cli.open_channel("nodes").await.unwrap();
    let reg: Value = alice_nodes
        .request("Register", &json!({"node_id":"nd_hijack","handle":"alice"}))
        .await
        .unwrap();
    assert!(reg.get("error").is_none(), "{reg}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "alice",
        json!({"nodeId":"nd_hijack"}),
        StatusCode::CREATED,
    )
    .await;
    let unreg: Value = alice_nodes
        .request("Unregister", &json!({"node_id":"nd_hijack"}))
        .await
        .unwrap();
    assert_eq!(unreg["removed"], 1, "{unreg}");
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!([]), "{detail}");

    let mallory_cli = ProtocolClient::insecure_localhost().unwrap();
    mallory_cli
        .connect_with_credential(&server.local_addr().to_string(), jwt("mallory").as_bytes())
        .await
        .unwrap();
    let mallory_nodes = mallory_cli.open_channel("nodes").await.unwrap();
    let hijacked: Value = mallory_nodes
        .request(
            "Register",
            &json!({"node_id":"nd_hijack","handle":"mallory"}),
        )
        .await
        .unwrap();
    assert!(hijacked.get("error").is_none(), "{hijacked}");
    let mallory_rooms = mallory_cli.open_channel("rooms").await.unwrap();
    let listed: Value = mallory_rooms
        .request("ListRooms", &json!({}))
        .await
        .unwrap();
    assert_eq!(listed["rooms"], json!([]), "{listed}");
    for (method, payload) in [
        ("ListMessages", json!({"room_id":room,"after_seq":0})),
        ("SubscribeRoom", json!({"room_id":room})),
        (
            "SendMessage",
            json!({"room_id":room,"body":"hijack","as_machine":"nd_hijack"}),
        ),
    ] {
        let res: Value = mallory_rooms.request(method, &payload).await.unwrap();
        assert!(res.get("error").is_some(), "{method} must fail: {res}");
    }

    // 仮に古い room_machine 行 (owner_user = alice) が残っていても、Room メンバー mallory が
    // 再登録した同名 node_id からの SendMessage / DeleteMessage(as_machine) は owner_user 不一致で拒否する。
    h.member(&base, "mallory").await;
    let alice_rooms = alice_cli.open_channel("rooms").await.unwrap();
    let reg_stale: Value = alice_nodes
        .request("Register", &json!({"node_id":"nd_stale","handle":"alice"}))
        .await
        .unwrap();
    assert!(reg_stale.get("error").is_none(), "{reg_stale}");
    h.expect(
        "POST",
        &format!("{base}/machines"),
        "alice",
        json!({"nodeId":"nd_stale"}),
        StatusCode::CREATED,
    )
    .await;
    let alice_msg: Value = alice_rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"from alice","as_machine":"nd_stale"}),
        )
        .await
        .unwrap();
    assert_eq!(alice_msg["senderKind"], "machine", "{alice_msg}");
    // DB 直接操作で旧 owner_user 行だけを残し、別人が再登録した状態を再現。
    h.st.db()
        .conn()
        .query("DELETE hub_resource:`vp-node:nd_stale`;")
        .await
        .unwrap()
        .check()
        .unwrap();
    let mallory_stale: Value = mallory_nodes
        .request(
            "Register",
            &json!({"node_id":"nd_stale","handle":"mallory"}),
        )
        .await
        .unwrap();
    assert!(mallory_stale.get("error").is_none(), "{mallory_stale}");
    let denied_send: Value = mallory_rooms
        .request(
            "SendMessage",
            &json!({"room_id":room,"body":"spoof stale","as_machine":"nd_stale"}),
        )
        .await
        .unwrap();
    assert!(denied_send.get("error").is_some(), "{denied_send}");
    let denied_del: Value = mallory_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":room,"msg_id":alice_msg["msgId"],"as_machine":"nd_stale"}),
        )
        .await
        .unwrap();
    assert!(denied_del.get("error").is_some(), "{denied_del}");
    let rows: Vec<Value> = h
        .st
        .db()
        .conn()
        .query("SELECT owner_user FROM room_machine WHERE room_id = $room AND node_id = 'nd_stale'")
        .bind(("room", room.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(rows[0]["owner_user"], json!(alice_id));

    // Org Room でも、通常メンバー mallory が Unregister 後の同名 node_id を再登録・再 enroll しても、
    // alice の過去 Machine 発言を HTTP / Unison (as_machine 省略) / Unison (as_machine 指定) のいずれでも削除できない。
    h.org("sec3org").await;
    h.member("/v1/orgs/sec3org", "mallory").await;
    let org_room = h.room(Some("@sec3org")).await;
    let org_base = format!("/v1/rooms/{org_room}");
    let reg_org_node: Value = alice_nodes
        .request("Register", &json!({"node_id":"nd_reown","handle":"alice"}))
        .await
        .unwrap();
    assert!(reg_org_node.get("error").is_none(), "{reg_org_node}");
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "alice",
        json!({"nodeId":"nd_reown"}),
        StatusCode::CREATED,
    )
    .await;
    let org_msg: Value = alice_rooms
        .request(
            "SendMessage",
            &json!({"room_id":org_room,"body":"alice machine msg","as_machine":"nd_reown"}),
        )
        .await
        .unwrap();
    let org_msg_id = org_msg["msgId"].as_str().unwrap().to_string();
    let unreg_org: Value = alice_nodes
        .request("Unregister", &json!({"node_id":"nd_reown"}))
        .await
        .unwrap();
    assert_eq!(unreg_org["removed"], 1, "{unreg_org}");
    let mallory_reown: Value = mallory_nodes
        .request(
            "Register",
            &json!({"node_id":"nd_reown","handle":"mallory"}),
        )
        .await
        .unwrap();
    assert!(mallory_reown.get("error").is_none(), "{mallory_reown}");
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "mallory",
        json!({"nodeId":"nd_reown"}),
        StatusCode::CREATED,
    )
    .await;
    h.expect(
        "DELETE",
        &format!("{org_base}/messages/{org_msg_id}"),
        "mallory",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let denied_omit: Value = mallory_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":org_room,"msg_id":org_msg_id}),
        )
        .await
        .unwrap();
    assert!(denied_omit.get("error").is_some(), "{denied_omit}");
    let denied_as: Value = mallory_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":org_room,"msg_id":org_msg_id,"as_machine":"nd_reown"}),
        )
        .await
        .unwrap();
    assert!(denied_as.get("error").is_some(), "{denied_as}");
    // 元の所有者 alice は削除できる。
    h.expect(
        "DELETE",
        &format!("{org_base}/messages/{org_msg_id}"),
        "alice",
        Value::Null,
        StatusCode::OK,
    )
    .await;

    // Pre-022 互換: sender_owner = NONE の過去 Machine 発言は、再登録・再 enroll した一般メンバーでは削除不可、Room 管理者なら削除可。
    h.st.db()
        .conn()
        .query("CREATE type::record('room_message', 'msg_legacy_ownerless') CONTENT { msg_id: 'msg_legacy_ownerless', room_id: $room, seq: 99, sender_kind: 'machine', sender_id: 'nd_reown', body: 'legacy' };")
        .bind(("room", org_room.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    h.expect(
        "DELETE",
        &format!("{org_base}/messages/msg_legacy_ownerless"),
        "mallory",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let denied_legacy_as: Value = mallory_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":org_room,"msg_id":"msg_legacy_ownerless","as_machine":"nd_reown"}),
        )
        .await
        .unwrap();
    assert!(
        denied_legacy_as.get("error").is_some(),
        "{denied_legacy_as}"
    );
    h.expect(
        "DELETE",
        &format!("{org_base}/messages/msg_legacy_ownerless"),
        "alice",
        Value::Null,
        StatusCode::OK,
    )
    .await;
    // Room 管理者 alice が自身が所有・検証・在籍させた Machine で as_machine 指定した場合も、sender_owner = NONE の過去行を削除できる。
    h.st.db()
        .conn()
        .query("CREATE type::record('room_message', 'msg_legacy_mgr_as') CONTENT { msg_id: 'msg_legacy_mgr_as', room_id: $room, seq: 100, sender_kind: 'machine', sender_id: 'nd_mgr_legacy', body: 'legacy mgr' };")
        .bind(("room", org_room.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    let reg_mgr: Value = alice_nodes
        .request(
            "Register",
            &json!({"node_id":"nd_mgr_legacy","handle":"alice"}),
        )
        .await
        .unwrap();
    assert!(reg_mgr.get("error").is_none(), "{reg_mgr}");
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "alice",
        json!({"nodeId":"nd_mgr_legacy"}),
        StatusCode::CREATED,
    )
    .await;
    let mgr_del: Value = alice_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":org_room,"msg_id":"msg_legacy_mgr_as","as_machine":"nd_mgr_legacy"}),
        )
        .await
        .unwrap();
    assert_eq!(mgr_del["deleted"], true, "{mgr_del}");

    // DeleteMessage(as_machine) は sender_owner と hub_resource.owner が本人でも、room_machine.owner_user 不一致なら拒否する。
    let alice_own_msg: Value = alice_rooms
        .request(
            "SendMessage",
            &json!({"room_id":org_room,"body":"alice own machine","as_machine":"nd_mgr_legacy"}),
        )
        .await
        .unwrap();
    h.st.db()
        .conn()
        .query("UPDATE room_machine SET owner_user = 'usr_other' WHERE room_id = $room AND node_id = 'nd_mgr_legacy';")
        .bind(("room", org_room.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    let denied_rm_owner: Value = alice_rooms
        .request(
            "DeleteMessage",
            &json!({"room_id":org_room,"msg_id":alice_own_msg["msgId"],"as_machine":"nd_mgr_legacy"}),
        )
        .await
        .unwrap();
    assert!(denied_rm_owner.get("error").is_some(), "{denied_rm_owner}");
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn sec1_room_machine_row_alone_never_grants_room_access_without_membership() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    let org = h.org("sec1bypass").await;
    let org_id = org["usrId"].as_str().unwrap().to_string();
    h.member("/v1/orgs/sec1bypass", "bob").await;
    let bob = h.st.get_user_by_sub("bob").await.unwrap().unwrap().usr_id;
    let org_room = h.room(Some("@sec1bypass")).await;
    let org_base = format!("/v1/rooms/{org_room}");

    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let bob_cli = ProtocolClient::insecure_localhost().unwrap();
    bob_cli
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await
        .unwrap();
    let nodes = bob_cli.open_channel("nodes").await.unwrap();
    let reg: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob_bypass","handle":"bob-bypass"}),
        )
        .await
        .unwrap();
    assert!(reg.get("error").is_none(), "{reg}");
    h.expect(
        "POST",
        &format!("{org_base}/machines"),
        "bob",
        json!({"nodeId":"nd_bob_bypass"}),
        StatusCode::CREATED,
    )
    .await;
    let rooms = bob_cli.open_channel("rooms").await.unwrap();
    let before: Value = rooms
        .request("GetRoom", &json!({"room_id":org_room}))
        .await
        .unwrap();
    assert_eq!(before["roomId"], org_room, "{before}");

    // room_machine 行と検証済み Unison 接続を残したまま、org_membership 行だけを直接削除する。
    h.st.db()
        .conn()
        .query("DELETE org_membership WHERE org_user = $org AND member_user = $bob;")
        .bind(("org", org_id))
        .bind(("bob", bob))
        .await
        .unwrap()
        .check()
        .unwrap();
    h.presence.bump_memberships();

    let listed: Value = rooms.request("ListRooms", &json!({})).await.unwrap();
    assert!(
        !listed["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == org_room),
        "{listed}"
    );
    for (method, payload) in [
        ("GetRoom", json!({"room_id":org_room})),
        ("ResolveRoom", json!({"room_id":org_room})),
        ("ListMessages", json!({"room_id":org_room,"after_seq":0})),
        ("SubscribeRoom", json!({"room_id":org_room})),
        (
            "SendMessage",
            json!({"room_id":org_room,"body":"bypass","as_machine":"nd_bob_bypass"}),
        ),
    ] {
        let res: Value = rooms.request(method, &payload).await.unwrap();
        assert!(res.get("error").is_some(), "{method} must fail: {res}");
    }
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn sec2_stale_org_room_owner_row_without_org_membership_has_no_privilege() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    let org = h.org("sec2stale").await;
    let org_id = org["usrId"].as_str().unwrap().to_string();
    h.member("/v1/orgs/sec2stale", "bob").await;
    let bob = h.st.get_user_by_sub("bob").await.unwrap().unwrap().usr_id;
    h.user("carol").await;

    let rm = h
        .expect(
            "POST",
            "/v1/rooms",
            "bob",
            json!({"name":"Stale Owner Room","org":"@sec2stale"}),
            StatusCode::CREATED,
        )
        .await["roomId"]
        .as_str()
        .unwrap()
        .to_string();
    let base = format!("/v1/rooms/{rm}");
    h.expect(
        "POST",
        &format!("{base}/invites"),
        "alice",
        json!({"user":"@carol"}),
        StatusCode::CREATED,
    )
    .await;

    // 修正前データの再現: room_member{role:'owner'} を残したまま org_membership 行だけを直接削除する。
    h.st.db()
        .conn()
        .query("DELETE org_membership WHERE org_user = $org AND member_user = $bob;")
        .bind(("org", org_id))
        .bind(("bob", bob))
        .await
        .unwrap()
        .check()
        .unwrap();

    let listed = h
        .expect("GET", "/v1/rooms", "bob", Value::Null, StatusCode::OK)
        .await;
    assert!(
        !listed["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == rm),
        "{listed}"
    );
    for (method, path, body) in [
        ("GET", base.clone(), Value::Null),
        ("POST", format!("{base}/messages"), json!({"body":"stale"})),
        ("DELETE", format!("{base}/invites/@carol"), Value::Null),
    ] {
        h.expect(method, &path, "bob", body, StatusCode::FORBIDDEN)
            .await;
    }

    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let bob_cli = ProtocolClient::insecure_localhost().unwrap();
    bob_cli
        .connect_with_credential(&server.local_addr().to_string(), jwt("bob").as_bytes())
        .await
        .unwrap();
    let rooms = bob_cli.open_channel("rooms").await.unwrap();
    let u_list: Value = rooms.request("ListRooms", &json!({})).await.unwrap();
    assert!(
        !u_list["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == rm),
        "{u_list}"
    );
    for (method, payload) in [
        ("GetRoom", json!({"room_id": rm})),
        ("UpdateRoom", json!({"room_id": rm, "name": "Renamed"})),
        ("CancelRoomInvite", json!({"room_id": rm, "user": "@carol"})),
    ] {
        let res: Value = rooms.request(method, &payload).await.unwrap();
        assert!(res.get("error").is_some(), "{method} must fail: {res}");
    }
    server.shutdown().await.unwrap();

    // carol の招待が残っていること。
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert!(
        detail["invites"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["inviteeHandle"] == "carol"),
        "{detail}"
    );
}

#[tokio::test]
async fn sec3_handle_only_unregister_cleans_room_machine_presence_and_bumps_membership() {
    use chronista_hub_server::{config::UnisonCert, unison_server::spawn_unison_with_presence};
    use unison::ProtocolClient;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let h = hub().await;
    h.user("alice").await;
    let room = h.room(None).await;
    let base = format!("/v1/rooms/{room}");

    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        h.st.clone(),
        h.presence.clone(),
    )
    .await
    .unwrap();
    let cli = ProtocolClient::insecure_localhost().unwrap();
    cli.connect_with_credential(&server.local_addr().to_string(), jwt("alice").as_bytes())
        .await
        .unwrap();
    let nodes = cli.open_channel("nodes").await.unwrap();
    let presence = cli.open_channel("presence").await.unwrap();
    let sub: Value = presence
        .request("Subscribe", &json!({"kind":"machine"}))
        .await
        .unwrap();
    assert_eq!(sub["event"], "snapshot", "{sub}");

    let reg: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_by_handle","handle":"nd_by_handle"}),
        )
        .await
        .unwrap();
    assert!(reg.get("error").is_none(), "{reg}");
    let up = tokio::time::timeout(Duration::from_secs(3), presence.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(up.method, "upserted");
    assert_eq!(up.payload_as_value().unwrap()["id"], "nd_by_handle");

    h.expect(
        "POST",
        &format!("{base}/machines"),
        "alice",
        json!({"nodeId":"nd_by_handle"}),
        StatusCode::CREATED,
    )
    .await;
    let v_before = h.presence.membership_version();

    // Case 1: node_id を指定せず、登録レコードキーに一致する handle だけで Unregister。
    let unreg: Value = nodes
        .request("Unregister", &json!({"handle":"nd_by_handle"}))
        .await
        .unwrap();
    assert_eq!(unreg["removed"], 1, "{unreg}");
    assert_eq!(unreg["node_id"], "nd_by_handle", "{unreg}");
    let detail = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail["machines"], json!([]), "{detail}");
    let removed = tokio::time::timeout(Duration::from_secs(3), presence.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(removed.method, "removed");
    assert_eq!(removed.payload_as_value().unwrap()["id"], "nd_by_handle");
    let list: Value = presence
        .request("List", &json!({"kind":"machine"}))
        .await
        .unwrap();
    assert!(
        !list["presence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "nd_by_handle"),
        "{list}"
    );
    assert!(
        h.presence.membership_version() > v_before,
        "membership_version did not advance"
    );

    // Case 2: node_id なしの旧互換登録（rid = vp-node:<handle>, payload.node_id = null）を handle のみで Unregister。
    let reg_legacy: Value = nodes
        .request("Register", &json!({"handle":"nd_legacy_key"}))
        .await
        .unwrap();
    assert!(reg_legacy.get("error").is_none(), "{reg_legacy}");
    let alice_id = h.st.get_user_by_sub("alice").await.unwrap().unwrap().usr_id;
    h.st.db()
        .conn()
        .query("CREATE room_machine CONTENT { room_id: $room, node_id: 'nd_legacy_key', added_by: $alice, owner_user: $alice };")
        .bind(("room", room.clone()))
        .bind(("alice", alice_id))
        .await
        .unwrap()
        .check()
        .unwrap();
    let v_before2 = h.presence.membership_version();
    let unreg_legacy: Value = nodes
        .request("Unregister", &json!({"handle":"nd_legacy_key"}))
        .await
        .unwrap();
    assert_eq!(unreg_legacy["removed"], 1, "{unreg_legacy}");
    let detail2 = h
        .expect("GET", &base, "alice", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(detail2["machines"], json!([]), "{detail2}");
    assert!(
        h.presence.membership_version() > v_before2,
        "membership_version did not advance for legacy key unregister"
    );

    // Case 3: Presence ID 形式外（alice/legacy）の node_id なし旧登録でも、応答に解決済み node_id を返し世代を進める。
    let reg_non_presence: Value = nodes
        .request("Register", &json!({"handle":"alice/legacy"}))
        .await
        .unwrap();
    assert!(
        reg_non_presence.get("error").is_none(),
        "{reg_non_presence}"
    );
    let v_before3 = h.presence.membership_version();
    let unreg_non_presence: Value = nodes
        .request("Unregister", &json!({"handle":"alice/legacy"}))
        .await
        .unwrap();
    assert_eq!(unreg_non_presence["removed"], 1, "{unreg_non_presence}");
    assert_eq!(
        unreg_non_presence["node_id"], "alice/legacy",
        "{unreg_non_presence}"
    );
    assert!(
        h.presence.membership_version() > v_before3,
        "membership_version did not advance for non-presence-id handle unregister"
    );
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn sec2_org_removal_cascades_direct_room_member_and_pending_invite() {
    let h = hub().await;
    h.org("sec2cascade").await;
    let rm_c = h.room(Some("@sec2cascade")).await;
    let rm_inv = h.room(Some("@sec2cascade")).await;
    let base_c = format!("/v1/rooms/{rm_c}");
    let base_inv = format!("/v1/rooms/{rm_inv}");

    // bob は外部ゲスト（直接 role='member'）として参加後に Org へ加入し、その後 Org から除名される。
    h.user("bob").await;
    h.member(&base_c, "bob").await;
    h.member("/v1/orgs/sec2cascade", "bob").await;
    h.expect(
        "DELETE",
        "/v1/orgs/sec2cascade/members/@bob",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let listed = h
        .expect("GET", "/v1/rooms", "bob", Value::Null, StatusCode::OK)
        .await;
    assert!(
        !listed["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["roomId"] == rm_c),
        "{listed}"
    );
    h.expect("GET", &base_c, "bob", Value::Null, StatusCode::FORBIDDEN)
        .await;
    h.expect(
        "POST",
        &format!("{base_c}/messages"),
        "bob",
        json!({"body":"should fail"}),
        StatusCode::FORBIDDEN,
    )
    .await;

    // carol は pending room_invite を持ったまま Org へ加入し、その後 Org から除名される。
    h.user("carol").await;
    h.expect(
        "POST",
        &format!("{base_inv}/invites"),
        "alice",
        json!({"user":"@carol"}),
        StatusCode::CREATED,
    )
    .await;
    h.member("/v1/orgs/sec2cascade", "carol").await;
    h.expect(
        "DELETE",
        "/v1/orgs/sec2cascade/members/@carol",
        "alice",
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    h.expect(
        "POST",
        &format!("{base_inv}/invites/accept"),
        "carol",
        json!({}),
        StatusCode::NOT_FOUND,
    )
    .await;
    h.expect(
        "GET",
        &base_inv,
        "carol",
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
}
