//! STORE-2 (App Store Guideline 1.2) UGC モデレーション統合テスト:
//! - 利用規約同意（Unison `account.AcceptTerms` / HTTP `POST /v1/me/terms`）
//! - 双方向ユーザーブロック（メッセージ/Machine/Presence 非表示、Subscription 非失効、DM/招待/Follow 遮断、解除復元）
//! - 通報受理（DB 確認済み snapshot、自己通報拒否、権限外拒否、削除済み拒否、重複冪等、1h 上限、Webhook 通知）
//! - Admin API（`GET /v1/admin/reports`、`PATCH /v1/admin/reports/{id}` の `deleteMessage: true` と認証保護）
//! - 軽量コンテンツフィルタ（制御文字 / BiDi / Zalgo / 重大禁止語 / カスタム禁止語 / 連投制限）
mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::{Json, Router, extract::State, routing::post};
use base64::Engine;
use chronista_hub_server::app::{AppState, build_router_with_presence};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::{ModerationConfig, UnisonCert};
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::moderation::ModerationPolicy;
use chronista_hub_server::presence::PresenceHub;
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::{build_protocol_server_with_moderation, listen_unison};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tower::ServiceExt;
use unison::ProtocolClient;
use unison::network::{MessageType, UnisonChannel};

const ADMIN_KEY: &str = "test-admin-secret-key";

fn jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

async fn http_json(
    r: &Router,
    method: &str,
    uri: &str,
    bearer: Option<&str>,
    admin_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(tok) = bearer {
        b = b.header("authorization", format!("Bearer {tok}"));
    }
    if let Some(key) = admin_key {
        b = b.header("x-admin-key", key);
    }
    let req = match body {
        Some(v) => b
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = r.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

struct Env {
    router: Router,
    st: Storage,
    addr: String,
    _unison: unison::network::ServerHandle,
}

async fn setup(name: &str, mod_cfg: ModerationConfig) -> Env {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    let st = Storage::new(db.clone());
    let hub = PresenceHub::default();
    let policy = Arc::new(ModerationPolicy::new(mod_cfg));
    let protocol = build_protocol_server_with_moderation(
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub.clone(),
        policy.clone(),
    )
    .await
    .unwrap();
    let unison = listen_unison(protocol, "[::1]:0", UnisonCert::Dev, None)
        .await
        .unwrap();
    let addr = unison.local_addr().to_string();
    let router = build_router_with_presence(
        AppState {
            storage: st.clone(),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db),
            admin_key: Some(ADMIN_KEY.into()),
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: policy,
        },
        hub,
    );
    Env {
        router,
        st,
        addr,
        _unison: unison,
    }
}

async fn connect_user(addr: &str, sub: &str) -> ProtocolClient {
    let c = ProtocolClient::insecure_localhost().unwrap();
    c.connect_with_credential(addr, jwt(sub).as_bytes())
        .await
        .unwrap();
    c
}

async fn wait_event(ch: &UnisonChannel, expected: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let msg = ch.recv().await.unwrap();
            if msg.msg_type == MessageType::Event && msg.method == expected {
                return msg.payload_as_value().unwrap();
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for event '{expected}'"))
}

#[tokio::test]
async fn terms_acceptance_works_over_unison_and_http_and_rejects_wrong_version() {
    let env = setup("mod-terms", ModerationConfig::default()).await;
    let alice = connect_user(&env.addr, "sub_alice_terms").await;
    let acc = alice.open_channel("account").await.unwrap();
    let me0: Value = acc.request("GetMe", &json!({})).await.unwrap();
    assert_eq!(me0["requiredTermsVersion"], "1.0");
    assert!(me0["termsAcceptedAt"].is_null());

    let bad: Value = acc
        .request("AcceptTerms", &json!({ "version": "99.0" }))
        .await
        .unwrap();
    assert!(bad["error"].is_string(), "{bad}");

    let ok_u: Value = acc.request("AcceptTerms", &json!({})).await.unwrap();
    assert_eq!(ok_u["termsVersion"], "1.0", "{ok_u}");
    assert!(ok_u["termsAcceptedAt"].is_string(), "{ok_u}");

    let tok_bob = jwt("sub_bob_terms");
    let (st_bad, _) = http_json(
        &env.router,
        "POST",
        "/v1/me/terms",
        Some(&tok_bob),
        None,
        Some(json!({ "version": "0.1" })),
    )
    .await;
    assert_eq!(st_bad, StatusCode::BAD_REQUEST);

    let (st_ok, body) = http_json(
        &env.router,
        "POST",
        "/v1/me/terms",
        Some(&tok_bob),
        None,
        Some(json!({ "version": "1.0" })),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK, "{body}");
    assert_eq!(body["termsVersion"], "1.0");
    assert!(body["termsAcceptedAt"].is_string());

    let (st_me, me_http) =
        http_json(&env.router, "GET", "/v1/me", Some(&tok_bob), None, None).await;
    assert_eq!(st_me, StatusCode::OK);
    assert_eq!(me_http["termsVersion"], "1.0");
}

#[tokio::test]
async fn bidirectional_block_filters_messages_presence_follows_invites_and_dms_without_revoking_stream()
 {
    let env = setup("mod-block", ModerationConfig::default()).await;
    let alice = connect_user(&env.addr, "sub_alice_blk").await;
    let bob = connect_user(&env.addr, "sub_bob_blk").await;
    let carol = connect_user(&env.addr, "sub_carol_blk").await;

    let a_acc = alice.open_channel("account").await.unwrap();
    let b_acc = bob.open_channel("account").await.unwrap();
    let c_acc = carol.open_channel("account").await.unwrap();
    let a_me: Value = a_acc
        .request("ClaimInitialHandle", &json!({ "handle": "alice-blk" }))
        .await
        .unwrap();
    let b_me: Value = b_acc
        .request("ClaimInitialHandle", &json!({ "handle": "bob-blk" }))
        .await
        .unwrap();
    let _c_me: Value = c_acc
        .request("ClaimInitialHandle", &json!({ "handle": "carol-blk" }))
        .await
        .unwrap();
    let alice_id = a_me["usrId"].as_str().unwrap().to_string();
    let bob_id = b_me["usrId"].as_str().unwrap().to_string();

    // Bob registers a machine node.
    let b_nodes = bob.open_channel("nodes").await.unwrap();
    let b_node: Value = b_nodes
        .request(
            "Register",
            &json!({ "handle": "bob-mac", "node_id": "nd_bob_blk", "visibility": "public" }),
        )
        .await
        .unwrap();
    assert_eq!(b_node["node_id"], "nd_bob_blk");

    // Mutual follow + pending org invite + shared room + personal DM.
    let a_fd = alice.open_channel("frontdoor").await.unwrap();
    let b_fd = bob.open_channel("frontdoor").await.unwrap();
    let _ = a_fd
        .request::<_, Value>("Follow", &json!({ "handle": "bob-blk" }))
        .await
        .unwrap();
    let _ = b_fd
        .request::<_, Value>("Follow", &json!({ "handle": "alice-blk" }))
        .await
        .unwrap();
    let dm: Value = a_fd
        .request("OpenDirectContact", &json!({ "handle": "bob-blk" }))
        .await
        .unwrap();
    let dm_id = dm["roomId"].as_str().unwrap().to_string();

    let a_rooms = alice.open_channel("rooms").await.unwrap();
    let b_rooms = bob.open_channel("rooms").await.unwrap();
    let c_rooms = carol.open_channel("rooms").await.unwrap();
    let _org: Value = a_rooms
        .request("CreateOrg", &json!({ "handle": "blk-org" }))
        .await
        .unwrap();
    let _inv: Value = a_rooms
        .request(
            "InviteOrgMember",
            &json!({ "handle": "blk-org", "user": "bob-blk" }),
        )
        .await
        .unwrap();
    let room: Value = b_rooms
        .request("CreateRoom", &json!({ "name": "shared-blk" }))
        .await
        .unwrap();
    let room_id = room["roomId"].as_str().unwrap().to_string();
    for u in ["alice-blk", "carol-blk"] {
        let _: Value = b_rooms
            .request(
                "InviteRoomMember",
                &json!({ "room_id": room_id, "user": u }),
            )
            .await
            .unwrap();
    }
    let _: Value = a_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let _: Value = c_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let added: Value = b_rooms
        .request(
            "AddMachine",
            &json!({ "room_id": room_id, "node_id": "nd_bob_blk" }),
        )
        .await
        .unwrap();
    assert_eq!(added["nodeId"], "nd_bob_blk", "{added}");

    // Messages before block: Alice, Bob human, Bob machine, Carol.
    let m_a1: Value = a_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "a1" }))
        .await
        .unwrap();
    assert!(m_a1["msgId"].is_string(), "{m_a1}");
    let m_b1: Value = b_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "b1" }))
        .await
        .unwrap();
    assert!(m_b1["msgId"].is_string(), "{m_b1}");
    let m_bm1: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "bm1", "as_machine": "nd_bob_blk" }),
        )
        .await
        .unwrap();
    assert!(m_bm1["msgId"].is_string(), "{m_bm1}");
    let m_c1: Value = c_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "c1" }))
        .await
        .unwrap();
    assert!(m_c1["msgId"].is_string(), "{m_c1}");

    // Presence upserts & live subscriptions.
    let a_pres = alice.open_channel("presence").await.unwrap();
    let b_pres = bob.open_channel("presence").await.unwrap();
    let _: Value = b_pres
        .request(
            "Upsert",
            &json!({ "kind": "human", "visibility": "public", "summary": { "statusText": "hi" } }),
        )
        .await
        .unwrap();
    let pres_sub = alice.open_channel("presence").await.unwrap();
    let snap_p: Value = pres_sub.request("Subscribe", &json!({})).await.unwrap();
    assert!(
        snap_p["presence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["owner"] == bob_id),
        "bob visible before block: {snap_p}"
    );

    // Live room subscription for Alice.
    let room_sub = alice.open_channel("rooms").await.unwrap();
    let snap_r: Value = room_sub
        .request(
            "SubscribeRoom",
            &json!({ "room_id": room_id, "after_seq": 0 }),
        )
        .await
        .unwrap();
    assert_eq!(snap_r["messages"].as_array().unwrap().len(), 4);

    // Alice blocks Bob!
    let blk: Value = a_acc
        .request("BlockUser", &json!({ "user": "bob-blk" }))
        .await
        .unwrap();
    assert_eq!(blk["usrId"], bob_id, "{blk}");

    // Presence live subscription pushes `removed` for Bob immediately.
    let removed_ev = wait_event(&pres_sub, "removed").await;
    assert_eq!(removed_ev["id"], bob_id, "{removed_ev}");
    let list_p: Value = a_pres.request("List", &json!({})).await.unwrap();
    assert!(
        !list_p["presence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["owner"] == bob_id),
        "bob and bob's machine hidden from List: {list_p}"
    );

    // Mutual follows and pending org invite removed.
    let a_flw: Value = a_fd.request("ListFollowing", &json!({})).await.unwrap();
    let b_flw: Value = b_fd.request("ListFollowing", &json!({})).await.unwrap();
    assert!(a_flw["following"].as_array().unwrap().is_empty());
    assert!(b_flw["following"].as_array().unwrap().is_empty());
    let b_orgs: Value = b_rooms.request("ListOrgs", &json!({})).await.unwrap();
    assert!(b_orgs["invites"].as_array().unwrap().is_empty());

    // Blocked in both directions: DM open, existing DM send, Follow, InviteOrgMember, InviteRoomMember.
    let dm_err_b: Value = b_fd
        .request("OpenDirectContact", &json!({ "handle": "alice-blk" }))
        .await
        .unwrap();
    assert_eq!(dm_err_b["error"], "forbidden", "{dm_err_b}");
    let dm_send_a: Value = a_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": dm_id, "body": "blocked" }),
        )
        .await
        .unwrap();
    assert_eq!(dm_send_a["error"], "forbidden", "{dm_send_a}");
    let dm_send_b: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": dm_id, "body": "blocked" }),
        )
        .await
        .unwrap();
    assert_eq!(dm_send_b["error"], "forbidden", "{dm_send_b}");
    let flw_err: Value = b_fd
        .request("Follow", &json!({ "handle": "alice-blk" }))
        .await
        .unwrap();
    assert_eq!(flw_err["error"], "forbidden", "{flw_err}");
    let org_inv_err: Value = a_rooms
        .request(
            "InviteOrgMember",
            &json!({ "handle": "blk-org", "user": "bob-blk" }),
        )
        .await
        .unwrap();
    assert_eq!(org_inv_err["error"], "forbidden", "{org_inv_err}");
    let room2: Value = b_rooms
        .request("CreateRoom", &json!({ "name": "b-private" }))
        .await
        .unwrap();
    let r2_inv_err: Value = b_rooms
        .request(
            "InviteRoomMember",
            &json!({ "room_id": room2["roomId"], "user": "alice-blk" }),
        )
        .await
        .unwrap();
    assert_eq!(r2_inv_err["error"], "forbidden", "{r2_inv_err}");

    // ListMessages & fresh SubscribeRoom snapshot hide Bob's human AND machine messages for Alice.
    let list_m: Value = a_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let bodies: Vec<&str> = list_m["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap())
        .collect();
    assert_eq!(bodies, vec!["a1", "c1"], "{list_m}");

    // Live SubscribeRoom skips Bob's new message AND stays open (delivers Carol's next message without revoked!).
    let _: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "b2-hidden" }),
        )
        .await
        .unwrap();
    let _: Value = c_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "c2-visible" }),
        )
        .await
        .unwrap();
    let next_ev = wait_event(&room_sub, "message").await;
    assert_eq!(next_ev["body"], "c2-visible", "{next_ev}");

    // Also Bob's perspective hides Alice's messages.
    let b_list_m: Value = b_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    assert!(
        !b_list_m["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["senderId"] == alice_id),
        "alice hidden from bob: {b_list_m}"
    );

    // Unblock restores visibility and DM sending.
    let unb: Value = a_acc
        .request("UnblockUser", &json!({ "user": bob_id }))
        .await
        .unwrap();
    assert_eq!(unb["unblocked"], true, "{unb}");
    let list_after: Value = a_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    assert!(
        list_after["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["body"] == "b2-hidden"),
        "bob messages visible again after unblock: {list_after}"
    );
    let dm_ok: Value = a_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": dm_id, "body": "welcome back" }),
        )
        .await
        .unwrap();
    assert_eq!(dm_ok["body"], "welcome back", "{dm_ok}");
    let _ = env.st;
}

#[tokio::test]
async fn abuse_reports_webhook_admin_api_and_content_filter_work_end_to_end() {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let hook_app = Router::new()
        .route(
            "/hook",
            post({
                let seen = seen.clone();
                move |State(tx): State<mpsc::UnboundedSender<Value>>, Json(v): Json<Value>| {
                    let seen = seen.clone();
                    async move {
                        seen.lock().unwrap().push(v.clone());
                        let _ = tx.send(v);
                        StatusCode::OK
                    }
                }
            }),
        )
        .with_state(tx);
    let hook_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_addr = hook_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(hook_listener, hook_app).await.unwrap();
    });

    let env = setup(
        "mod-reports-filter",
        ModerationConfig {
            webhook_url: Some(format!("http://127.0.0.1:{}/hook", hook_addr.port())),
            blocked_terms: vec!["forbiddenword".into()],
            burst_limit: 30,
        },
    )
    .await;

    let alice = connect_user(&env.addr, "sub_alice_rpt").await;
    let bob = connect_user(&env.addr, "sub_bob_rpt").await;
    let carol = connect_user(&env.addr, "sub_carol_rpt").await;
    let a_acc = alice.open_channel("account").await.unwrap();
    let b_acc = bob.open_channel("account").await.unwrap();
    let c_acc = carol.open_channel("account").await.unwrap();
    let _ = a_acc
        .request::<_, Value>("ClaimInitialHandle", &json!({ "handle": "alice-rpt" }))
        .await
        .unwrap();
    let _ = b_acc
        .request::<_, Value>("ClaimInitialHandle", &json!({ "handle": "bob-rpt" }))
        .await
        .unwrap();
    let _ = c_acc
        .request::<_, Value>("ClaimInitialHandle", &json!({ "handle": "carol-rpt" }))
        .await
        .unwrap();

    let a_rooms = alice.open_channel("rooms").await.unwrap();
    let b_rooms = bob.open_channel("rooms").await.unwrap();
    let room: Value = a_rooms
        .request("CreateRoom", &json!({ "name": "rpt-room" }))
        .await
        .unwrap();
    let room_id = room["roomId"].as_str().unwrap().to_string();
    let _: Value = a_rooms
        .request(
            "InviteRoomMember",
            &json!({ "room_id": room_id, "user": "bob-rpt" }),
        )
        .await
        .unwrap();
    let _: Value = b_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();

    // Content filter checks (control, BiDi, Zalgo, default severe, custom word, burst limit).
    for bad_body in [
        "bad\u{0000}char",
        "spoof\u{202E}bidi",
        "zalgo\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}",
        "kill yourself",
        "this contains ForbiddenWord!",
    ] {
        let res: Value = b_rooms
            .request(
                "SendMessage",
                &json!({ "room_id": room_id, "body": bad_body }),
            )
            .await
            .unwrap();
        assert_eq!(res["reason"], "content_filtered", "{bad_body}: {res}");
    }

    // Bob posts 1 clean message to report.
    let msg: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "reportable content" }),
        )
        .await
        .unwrap();
    let msg_id = msg["msgId"].as_str().unwrap().to_string();

    // Unauthorized Carol cannot report private room message.
    let unauth: Value = c_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "harassment"
            }),
        )
        .await
        .unwrap();
    assert_eq!(unauth["error"], "forbidden", "{unauth}");

    // Bob cannot self-report.
    let self_r: Value = b_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "spam"
            }),
        )
        .await
        .unwrap();
    assert!(self_r["error"].is_string(), "{self_r}");

    // Alice reports Bob's message -> webhook fires + DB snapshot verified + duplicate dedup works.
    let rpt1: Value = a_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "inappropriate",
                "detail": "please check"
            }),
        )
        .await
        .unwrap();
    let report_id = rpt1["reportId"].as_str().unwrap().to_string();
    assert_eq!(rpt1["duplicate"], false, "{rpt1}");

    let hook_payload = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hook_payload["reportId"], report_id, "{hook_payload}");

    let dup: Value = a_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "inappropriate"
            }),
        )
        .await
        .unwrap();
    assert_eq!(dup["reportId"], report_id);
    assert_eq!(dup["duplicate"], true);

    // Admin API requires x-admin-key.
    let (st_no_key, _) = http_json(&env.router, "GET", "/v1/admin/reports", None, None, None).await;
    assert_eq!(st_no_key, StatusCode::FORBIDDEN);
    let (st_list, list_val) = http_json(
        &env.router,
        "GET",
        "/v1/admin/reports?status=open",
        None,
        Some(ADMIN_KEY),
        None,
    )
    .await;
    assert_eq!(st_list, StatusCode::OK, "{list_val}");
    assert_eq!(
        list_val["reports"][0]["messageSnapshot"],
        "reportable content"
    );

    // Admin resolves report AND deletes offending message; live subscriber receives message_deleted.
    let sub = alice.open_channel("rooms").await.unwrap();
    let _snap: Value = sub
        .request(
            "SubscribeRoom",
            &json!({ "room_id": room_id, "after_seq": 0 }),
        )
        .await
        .unwrap();
    let (st_patch, patch_val) = http_json(
        &env.router,
        "PATCH",
        &format!("/v1/admin/reports/{report_id}"),
        None,
        Some(ADMIN_KEY),
        Some(json!({ "status": "resolved", "resolutionNote": "removed", "deleteMessage": true })),
    )
    .await;
    assert_eq!(st_patch, StatusCode::OK, "{patch_val}");
    assert_eq!(patch_val["messageDeleted"], true);
    assert_eq!(patch_val["report"]["status"], "resolved");
    let del_ev = wait_event(&sub, "message_deleted").await;
    assert_eq!(del_ev["msgId"], msg_id, "{del_ev}");

    // Deleted message cannot be newly reported.
    let del_rpt: Value = a_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "spam"
            }),
        )
        .await
        .unwrap();
    assert!(del_rpt["error"].is_string(), "{del_rpt}");

    // User report works and rate limit rejects the 21st report within 1 hour.
    let (st_user_rpt, ur) = http_json(
        &env.router,
        "POST",
        "/v1/reports",
        Some(&jwt("sub_alice_rpt")),
        None,
        Some(json!({
            "targetKind": "user",
            "targetUser": "bob-rpt",
            "reason": "harassment"
        })),
    )
    .await;
    assert_eq!(st_user_rpt, StatusCode::CREATED, "{ur}");
    for i in 0..18 {
        let m: Value = a_rooms
            .request(
                "SendMessage",
                &json!({ "room_id": room_id, "body": format!("a-{i}") }),
            )
            .await
            .unwrap();
        let _: Value = b_acc
            .request(
                "ReportContent",
                &json!({
                    "target_kind": "message",
                    "room_id": room_id,
                    "msg_id": m["msgId"],
                    "reason": "spam"
                }),
            )
            .await
            .unwrap();
    }
    let m19: Value = a_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "a-19" }),
        )
        .await
        .unwrap();
    let _: Value = b_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": m19["msgId"],
                "reason": "spam"
            }),
        )
        .await
        .unwrap();
    let m20: Value = a_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "a-20" }),
        )
        .await
        .unwrap();
    let _: Value = b_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": m20["msgId"],
                "reason": "spam"
            }),
        )
        .await
        .unwrap();
    let m21: Value = a_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "a-21" }),
        )
        .await
        .unwrap();
    let limited: Value = b_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": m21["msgId"],
                "reason": "spam"
            }),
        )
        .await
        .unwrap();
    assert_eq!(limited["error"], "report rate limit exceeded", "{limited}");
    assert!(!seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn content_filter_burst_limit_enforced_over_unison_and_http() {
    let env = setup(
        "mod-burst",
        ModerationConfig {
            webhook_url: None,
            blocked_terms: vec!["customban".into()],
            burst_limit: 3,
        },
    )
    .await;
    let tok = jwt("sub_alice_burst");
    let alice = connect_user(&env.addr, "sub_alice_burst").await;
    let rooms = alice.open_channel("rooms").await.unwrap();
    let room: Value = rooms
        .request("CreateRoom", &json!({ "name": "burst-room" }))
        .await
        .unwrap();
    let room_id = room["roomId"].as_str().unwrap().to_string();

    for i in 1..=3 {
        let ok: Value = rooms
            .request(
                "SendMessage",
                &json!({ "room_id": room_id, "body": format!("m-{i}") }),
            )
            .await
            .unwrap();
        assert!(ok["msgId"].is_string(), "{ok}");
    }
    let unison_limited: Value = rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "over-unison" }),
        )
        .await
        .unwrap();
    assert_eq!(unison_limited["reason"], "rate_limited", "{unison_limited}");

    let (st_http_429, body_429) = http_json(
        &env.router,
        "POST",
        &format!("/v1/rooms/{room_id}/messages"),
        Some(&tok),
        None,
        Some(json!({ "body": "over-http" })),
    )
    .await;
    assert_eq!(st_http_429, StatusCode::TOO_MANY_REQUESTS, "{body_429}");
    assert_eq!(body_429["reason"], "rate_limited", "{body_429}");

    let (st_http_400, body_400) = http_json(
        &env.router,
        "POST",
        &format!("/v1/rooms/{room_id}/messages"),
        Some(&tok),
        None,
        Some(json!({ "body": "contains customban here" })),
    )
    .await;
    assert_eq!(st_http_400, StatusCode::BAD_REQUEST, "{body_400}");
    assert_eq!(body_400["reason"], "content_filtered", "{body_400}");
}

#[tokio::test]
async fn admin_patch_without_status_user_dedup_after_24h_and_blocked_backlog_drain() {
    use chronista_hub_server::storage::MessageInput;

    // 1. Webhook redirect must NOT be followed.
    let target_hit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let target_hit_cl = target_hit.clone();
    let target_app = Router::new().route(
        "/internal",
        post(move || {
            let target_hit_cl = target_hit_cl.clone();
            async move {
                target_hit_cl.store(true, std::sync::atomic::Ordering::SeqCst);
                StatusCode::OK
            }
        }),
    );
    let target_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target_port = target_listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(target_listener, target_app).await.unwrap() });

    let (redir_tx, mut redir_rx) = mpsc::unbounded_channel::<()>();
    let redir_app = Router::new().route(
        "/hook",
        post(move || {
            let redir_tx = redir_tx.clone();
            async move {
                let _ = redir_tx.send(());
                (
                    StatusCode::TEMPORARY_REDIRECT,
                    [(
                        axum::http::header::LOCATION,
                        format!("http://127.0.0.1:{target_port}/internal"),
                    )],
                )
            }
        }),
    );
    let redir_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redir_port = redir_listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(redir_listener, redir_app).await.unwrap() });

    let env = setup(
        "mod-santa-r1",
        ModerationConfig {
            webhook_url: Some(format!("http://127.0.0.1:{redir_port}/hook")),
            blocked_terms: vec![],
            burst_limit: 500,
        },
    )
    .await;

    let alice = connect_user(&env.addr, "sub_alice_sr1").await;
    let bob = connect_user(&env.addr, "sub_bob_sr1").await;
    let carol = connect_user(&env.addr, "sub_carol_sr1").await;
    let a_acc = alice.open_channel("account").await.unwrap();
    let b_acc = bob.open_channel("account").await.unwrap();
    let c_acc = carol.open_channel("account").await.unwrap();
    for (acc, handle) in [
        (&a_acc, "alice-sr1"),
        (&b_acc, "bob-sr1"),
        (&c_acc, "carol-sr1"),
    ] {
        let _: Value = acc
            .request("ClaimInitialHandle", &json!({ "handle": handle }))
            .await
            .unwrap();
    }
    let a_rooms = alice.open_channel("rooms").await.unwrap();
    let b_rooms = bob.open_channel("rooms").await.unwrap();
    let c_rooms = carol.open_channel("rooms").await.unwrap();
    let room: Value = a_rooms
        .request("CreateRoom", &json!({ "name": "sr1-room" }))
        .await
        .unwrap();
    let room_id = room["roomId"].as_str().unwrap().to_string();
    for u in ["bob-sr1", "carol-sr1"] {
        let _: Value = a_rooms
            .request(
                "InviteRoomMember",
                &json!({ "room_id": room_id, "user": u }),
            )
            .await
            .unwrap();
    }
    let _: Value = b_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let _: Value = c_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();

    // 2. Admin PATCH without `status` preserves existing status and deletes message.
    let msg: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "patch-without-status" }),
        )
        .await
        .unwrap();
    let msg_id = msg["msgId"].as_str().unwrap().to_string();
    let rpt: Value = a_acc
        .request(
            "ReportContent",
            &json!({
                "target_kind": "message",
                "room_id": room_id,
                "msg_id": msg_id,
                "reason": "inappropriate"
            }),
        )
        .await
        .unwrap();
    let report_id = rpt["reportId"].as_str().unwrap().to_string();

    // Confirm webhook hit redirect endpoint, did NOT follow redirect to /internal.
    tokio::time::timeout(Duration::from_secs(5), redir_rx.recv())
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        !target_hit.load(std::sync::atomic::Ordering::SeqCst),
        "webhook must not follow redirects"
    );

    let (st_note, note_val) = http_json(
        &env.router,
        "PATCH",
        &format!("/v1/admin/reports/{report_id}"),
        None,
        Some(ADMIN_KEY),
        Some(json!({ "resolutionNote": "note only" })),
    )
    .await;
    assert_eq!(st_note, StatusCode::OK, "{note_val}");
    assert_eq!(note_val["report"]["status"], "open", "{note_val}");
    assert_eq!(note_val["report"]["resolutionNote"], "note only");

    let (st_del, del_val) = http_json(
        &env.router,
        "PATCH",
        &format!("/v1/admin/reports/{report_id}"),
        None,
        Some(ADMIN_KEY),
        Some(json!({ "deleteMessage": true })),
    )
    .await;
    assert_eq!(st_del, StatusCode::OK, "{del_val}");
    assert_eq!(del_val["report"]["status"], "open", "{del_val}");
    assert_eq!(del_val["messageDeleted"], true, "{del_val}");

    // 3. Open user report dedup holds even after > 24 hours.
    let (st_u1, u1) = http_json(
        &env.router,
        "POST",
        "/v1/reports",
        Some(&jwt("sub_alice_sr1")),
        None,
        Some(json!({ "targetKind": "user", "targetUser": "bob-sr1", "reason": "harassment" })),
    )
    .await;
    assert_eq!(st_u1, StatusCode::CREATED, "{u1}");
    let urid = u1["reportId"].as_str().unwrap().to_string();
    env.st
        .db()
        .conn()
        .query("UPDATE type::record('abuse_report', $id) SET created_at = time::now() - 25h")
        .bind(("id", urid.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    let (st_u2, u2) = http_json(
        &env.router,
        "POST",
        "/v1/reports",
        Some(&jwt("sub_alice_sr1")),
        None,
        Some(json!({ "targetKind": "user", "targetUser": "bob-sr1", "reason": "harassment" })),
    )
    .await;
    assert_eq!(st_u2, StatusCode::OK, "{u2}");
    assert_eq!(u2["reportId"], urid, "{u2}");
    assert_eq!(u2["duplicate"], true, "{u2}");

    // 4. Blocked backlog > 200 messages drains cleanly in SubscribeRoom without stalling.
    let _: Value = a_acc
        .request("BlockUser", &json!({ "user": "bob-sr1" }))
        .await
        .unwrap();
    let bob_caller = chronista_hub_server::presence::resolve_caller(&env.st, "sub_bob_sr1")
        .await
        .unwrap();
    let empty = std::collections::BTreeSet::new();
    for i in 0..205 {
        env.st
            .send_room_message(
                &room_id,
                &bob_caller,
                &empty,
                &MessageInput {
                    body: format!("blocked-{i}"),
                    target: None,
                    as_machine: None,
                },
            )
            .await
            .unwrap();
    }
    let _: Value = c_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "after-blocked-page" }),
        )
        .await
        .unwrap();
    let sub = alice.open_channel("rooms").await.unwrap();
    let snap: Value = sub
        .request(
            "SubscribeRoom",
            &json!({ "room_id": room_id, "after_seq": 0 }),
        )
        .await
        .unwrap();
    assert!(
        snap["messages"].as_array().unwrap().is_empty(),
        "initial 200-seq page contains only blocked msgs: {snap}"
    );
    let ev = wait_event(&sub, "message").await;
    assert_eq!(ev["body"], "after-blocked-page", "{ev}");
}

#[tokio::test]
async fn cross_device_and_peer_subscriptions_resync_snapshot_and_visible_last_seq_on_block_unblock()
{
    let env = setup("mod-live-resync", ModerationConfig::default()).await;
    let alice1 = connect_user(&env.addr, "sub_alice_lr").await;
    let alice2 = connect_user(&env.addr, "sub_alice_lr").await;
    let bob = connect_user(&env.addr, "sub_bob_lr").await;

    let a1_acc = alice1.open_channel("account").await.unwrap();
    let a2_acc = alice2.open_channel("account").await.unwrap();
    let b_acc = bob.open_channel("account").await.unwrap();
    let a_me: Value = a1_acc
        .request("ClaimInitialHandle", &json!({ "handle": "alice-lr" }))
        .await
        .unwrap();
    let b_me: Value = b_acc
        .request("ClaimInitialHandle", &json!({ "handle": "bob-lr" }))
        .await
        .unwrap();
    let alice_id = a_me["usrId"].as_str().unwrap().to_string();
    let bob_id = b_me["usrId"].as_str().unwrap().to_string();

    let b_nodes = bob.open_channel("nodes").await.unwrap();
    let b_node: Value = b_nodes
        .request(
            "Register",
            &json!({ "handle": "bob-mac-lr", "node_id": "nd_bob_lr", "visibility": "public" }),
        )
        .await
        .unwrap();
    assert_eq!(b_node["node_id"], "nd_bob_lr");

    let a_rooms = alice1.open_channel("rooms").await.unwrap();
    let b_rooms = bob.open_channel("rooms").await.unwrap();
    let room: Value = b_rooms
        .request("CreateRoom", &json!({ "name": "lr-room" }))
        .await
        .unwrap();
    let room_id = room["roomId"].as_str().unwrap().to_string();
    let _: Value = b_rooms
        .request(
            "InviteRoomMember",
            &json!({ "room_id": room_id, "user": "alice-lr" }),
        )
        .await
        .unwrap();
    let _: Value = a_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let added: Value = b_rooms
        .request(
            "AddMachine",
            &json!({ "room_id": room_id, "node_id": "nd_bob_lr" }),
        )
        .await
        .unwrap();
    assert_eq!(added["nodeId"], "nd_bob_lr", "{added}");

    // seq 1: Alice human, seq 2: Bob human, seq 3: Bob machine.
    let m1: Value = a_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "a-1" }))
        .await
        .unwrap();
    assert_eq!(m1["seq"], 1);
    let m2: Value = b_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "b-2" }))
        .await
        .unwrap();
    assert_eq!(m2["seq"], 2);
    let m3: Value = b_rooms
        .request(
            "SendMessage",
            &json!({ "room_id": room_id, "body": "bm-3", "as_machine": "nd_bob_lr" }),
        )
        .await
        .unwrap();
    assert_eq!(m3["seq"], 3);

    // Both Alice's other device AND Bob hold live subscriptions.
    let a1_sub = alice1.open_channel("rooms").await.unwrap();
    let b_sub = bob.open_channel("rooms").await.unwrap();
    let a_snap0: Value = a1_sub
        .request(
            "SubscribeRoom",
            &json!({ "room_id": room_id, "after_seq": 0 }),
        )
        .await
        .unwrap();
    let b_snap0: Value = b_sub
        .request(
            "SubscribeRoom",
            &json!({ "room_id": room_id, "after_seq": 0 }),
        )
        .await
        .unwrap();
    assert_eq!(a_snap0["messages"].as_array().unwrap().len(), 3);
    assert_eq!(b_snap0["messages"].as_array().unwrap().len(), 3);

    // Alice's second device blocks Bob -> both Alice1 and Bob receive non-rewinding visibility_changed.
    let _: Value = a2_acc
        .request("BlockUser", &json!({ "user": bob_id }))
        .await
        .unwrap();
    let a_vc = wait_event(&a1_sub, "visibility_changed").await;
    assert_eq!(a_vc["roomId"], room_id, "{a_vc}");
    assert_eq!(a_vc["reason"], "block_changed", "{a_vc}");
    let b_vc = wait_event(&b_sub, "visibility_changed").await;
    assert_eq!(b_vc["roomId"], room_id, "{b_vc}");
    assert_eq!(b_vc["reason"], "block_changed", "{b_vc}");

    // Fresh ListMessages reflects filtered messages and visible lastSeq = 1 (no ghost unread).
    let a_list_blocked: Value = a_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    assert_eq!(a_list_blocked["lastSeq"], 1, "{a_list_blocked}");
    let a_msgs = a_list_blocked["messages"].as_array().unwrap();
    assert_eq!(a_msgs.len(), 1, "bob human+machine gone: {a_list_blocked}");
    assert_eq!(a_msgs[0]["body"], "a-1");

    let b_list_blocked: Value = b_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    assert!(
        b_list_blocked["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["senderId"] != alice_id),
        "alice gone from bob: {b_list_blocked}"
    );
    assert_eq!(b_list_blocked["messages"].as_array().unwrap().len(), 2);

    // Cursor was NOT rewound: Carol's next message (seq 4) arrives next, NOT old seq 1.
    let carol = connect_user(&env.addr, "sub_carol_lr").await;
    let c_acc = carol.open_channel("account").await.unwrap();
    let _: Value = c_acc
        .request("ClaimInitialHandle", &json!({ "handle": "carol-lr" }))
        .await
        .unwrap();
    let c_rooms = carol.open_channel("rooms").await.unwrap();
    let _: Value = b_rooms
        .request(
            "InviteRoomMember",
            &json!({ "room_id": room_id, "user": "carol-lr" }),
        )
        .await
        .unwrap();
    let _: Value = c_rooms
        .request("AcceptRoomInvite", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    let m4: Value = c_rooms
        .request("SendMessage", &json!({ "room_id": room_id, "body": "c-4" }))
        .await
        .unwrap();
    assert_eq!(m4["seq"], 4);
    let a_next = wait_event(&a1_sub, "message").await;
    assert_eq!(
        a_next["seq"], 4,
        "must not rewind/redeliver seq 1: {a_next}"
    );
    assert_eq!(a_next["body"], "c-4");

    // Unblock from Alice's second device -> both streams receive visibility_changed and history restores.
    let _: Value = a2_acc
        .request("UnblockUser", &json!({ "user": bob_id }))
        .await
        .unwrap();
    let a_vc2 = wait_event(&a1_sub, "visibility_changed").await;
    assert_eq!(a_vc2["reason"], "block_changed", "{a_vc2}");
    let b_vc2 = wait_event(&b_sub, "visibility_changed").await;
    assert_eq!(b_vc2["reason"], "block_changed", "{b_vc2}");

    let a_restored: Value = a_rooms
        .request("ListMessages", &json!({ "room_id": room_id }))
        .await
        .unwrap();
    assert_eq!(a_restored["messages"].as_array().unwrap().len(), 4);
    assert_eq!(a_restored["lastSeq"], 4);
}
