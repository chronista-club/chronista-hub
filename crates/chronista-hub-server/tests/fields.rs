// mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe — Field (@handle~slug) 台帳・LIVE セッション・Join EdDSA join_token・JWKS 統合テスト
mod common;

use std::{path::Path, sync::Arc, time::Duration};

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chronista_hub_server::{
    app::{AppState, build_router_with_presence},
    auth::StubVerifier,
    config::UnisonCert,
    db::{Db, run_pending_migrations},
    event_log::EventLog,
    presence::PresenceHub,
    product_token::ProductTokenStore,
    storage::Storage,
    unison_server::spawn_unison_with_presence,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::time::timeout;
use tower::ServiceExt;
use unison::{ProtocolClient, ServerHandle, network::channel::UnisonChannel};

const WAIT: Duration = Duration::from_secs(5);
const ANYCREATIVE: &str = "usr_vspVZdfCBo2YG3DN";

fn jwt(sub: &str) -> String {
    let b64 = |s: &str| URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

fn migrations() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations")
}

struct Live {
    st: Storage,
    db: Db,
    tokens: ProductTokenStore,
    hub: PresenceHub,
    router: axum::Router,
    server: ServerHandle,
}

async fn live(name: &str) -> Live {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    run_pending_migrations(&db, &migrations()).await.unwrap();
    let st = Storage::new(db.clone());
    let tokens = ProductTokenStore::new(db.clone());
    let hub = PresenceHub::default();
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub.clone(),
    )
    .await
    .unwrap();
    let router = build_router_with_presence(
        AppState {
            storage: st.clone(),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: tokens.clone(),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.18.0".into(),
            moderation: Default::default(),
        },
        hub.clone(),
    );
    Live {
        st,
        db,
        tokens,
        hub,
        router,
        server,
    }
}

impl Live {
    async fn client(&self, cred: Option<&str>) -> ProtocolClient {
        let client = ProtocolClient::insecure_localhost().unwrap();
        let addr = self.server.local_addr().to_string();
        match cred {
            Some(c) if c.starts_with("cht_") || c.starts_with("app:") => client
                .connect_with_credential(&addr, c.as_bytes())
                .await
                .unwrap(),
            Some(u) => client
                .connect_with_credential(&addr, jwt(u).as_bytes())
                .await
                .unwrap(),
            None => client.connect(&addr).await.unwrap(),
        }
        client
    }

    async fn person(&self, sub: &str, handle: &str) -> String {
        let id = self.st.ensure_user(sub).await.unwrap().usr_id;
        self.st.claim_handle(&id, handle).await.unwrap();
        id
    }

    async fn http(
        &self,
        method: &str,
        uri: &str,
        bearer_sub: Option<&str>,
        app_token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(sub) = bearer_sub {
            req = req.header("authorization", format!("Bearer {}", jwt(sub)));
        }
        if let Some(tok) = app_token {
            req = req.header("x-app-token", tok);
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
        };
        (status, val)
    }
}

async fn call(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    timeout(WAIT, ch.request(method, &payload))
        .await
        .unwrap()
        .unwrap()
}

/// club-field `src/auth.rs` と同じ契約で EdDSA `join_token` を JWKS だけでオフライン検証する。
fn verify_club_field_join_token(jwks: &Value, token: &str, expected_field: &str) -> Value {
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3, "JWT must have 3 segments");
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    assert_eq!(header["alg"], "EdDSA");
    assert!(header.get("crit").is_none());
    let kid = header["kid"].as_str().expect("JWT header must carry kid");

    let keys = jwks["keys"].as_array().expect("JWKS keys array");
    let jwk = keys
        .iter()
        .find(|k| k["kid"].as_str() == Some(kid))
        .expect("matching kid in JWKS");
    assert_eq!(jwk["kty"], "OKP");
    assert_eq!(jwk["crv"], "Ed25519");
    assert_eq!(jwk["alg"], "EdDSA");
    assert_eq!(jwk["use"], "sig");
    let pub_bytes = URL_SAFE_NO_PAD.decode(jwk["x"].as_str().unwrap()).unwrap();
    assert_eq!(pub_bytes.len(), 32);

    let signed = format!("{}.{}", parts[0], parts[1]);
    let sig = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
    UnparsedPublicKey::new(&ED25519, &pub_bytes)
        .verify(signed.as_bytes(), &sig)
        .expect("Ed25519 signature must verify");

    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], "club-field");
    assert_eq!(claims["field"], expected_field);
    let sub = claims["sub"].as_str().expect("sub string");
    assert!(
        !sub.is_empty()
            && !sub
                .chars()
                .any(|c| c == '.' || c.is_whitespace() || c.is_control()),
        "sub must satisfy club-field slot boundary rule: {sub}"
    );
    assert!(claims["exp"].as_i64().unwrap() > claims["nbf"].as_i64().unwrap_or(0));
    claims
}

#[tokio::test]
async fn plan_b_rejects_unregistered_open_session_and_normalizes_fullwidth_tilde() {
    let h = live("fields-plan-b").await;
    let _alice = h.person("sub|alice", "alice").await;

    let c = h.client(Some("sub|alice")).await;
    let ch = c.open_channel("fields").await.unwrap();

    // 案 B: 未登録の @alice~studio に対する OpenSession は自動作成せず not found
    let denied = call(
        &ch,
        "OpenSession",
        json!({
            "field": "@alice~studio",
            "endpoints": [{ "addr": "[::1]:7879" }]
        }),
    )
    .await;
    assert_eq!(denied["error"], "not found");

    // 明示作成後は全角チルダ（〜 / ～）でも参照・OpenSession が通る
    let created = call(
        &ch,
        "CreateField",
        json!({
            "slug": "studio",
            "title": "Alice Studio"
        }),
    )
    .await;
    assert!(created.get("error").is_none(), "{created}");
    assert_eq!(created["canonicalAddress"], "@alice~studio");
    assert_eq!(created["visibility"], "private");
    assert_eq!(created["liveness"], "offline");

    let got = call(&ch, "GetField", json!({ "field": "@alice〜studio" })).await;
    assert_eq!(got["fieldId"], created["fieldId"]);
    let got_fw = call(&ch, "GetField", json!({ "field": "@alice～studio" })).await;
    assert_eq!(got_fw["fieldId"], created["fieldId"]);
}

#[tokio::test]
async fn live_lifecycle_grace_close_presence_sync_and_join_roles() {
    let h = live("fields-lifecycle-join").await;
    let alice = h.person("sub|alice", "alice").await;
    let perf = h.person("sub|perf", "perf").await;
    let listener = h.person("sub|listener", "listener").await;
    let _outsider = h.person("sub|outsider", "outsider").await;

    // Alice に CreoPersona を設定して join_token の persona 要約も確かめる
    let alice_client = h.client(Some("sub|alice")).await;
    let acct = alice_client.open_channel("account").await.unwrap();
    let persona_res = call(
        &acct,
        "SetPersona",
        json!({
            "persona": {
                "schemaVersion": 1,
                "typeId": "creo-cloud",
                "name": "Alice Cloud",
                "style": {
                    "cloud": { "body": "#ffffff", "face": "#f5f5f5", "back": "#dddddd" },
                    "eye": { "iris": "#223344", "pupil": "#111111", "size": 1.0, "pupilSize": 0.5, "highlightOpacity": 0.5 },
                    "mouth": { "style": "smile", "color": "#332211", "size": 1.0 },
                    "cheek": { "color": "#ff99aa", "opacity": 0.4 },
                    "accent": "#ff8800",
                    "scale": 1.0
                },
                "temperament": { "kimochi": 0.6, "tension": 0.5, "natsuki": 0.7 },
                "seed": 42
            }
        }),
    )
    .await;
    assert!(persona_res.get("error").is_none(), "{persona_res}");

    // 同じ名義の #room を作成し、listener を招待・承認させる
    let rooms_ch = alice_client.open_channel("rooms").await.unwrap();
    let room = call(
        &rooms_ch,
        "CreateRoom",
        json!({ "name": "Studio Chat", "slug": "chat" }),
    )
    .await;
    let room_id = room["roomId"].as_str().unwrap().to_string();
    call(
        &rooms_ch,
        "InviteRoomMember",
        json!({ "room_id": room_id, "user": "@listener" }),
    )
    .await;
    let listener_client = h.client(Some("sub|listener")).await;
    let listener_rooms = listener_client.open_channel("rooms").await.unwrap();
    call(
        &listener_rooms,
        "AcceptRoomInvite",
        json!({ "room_id": room_id }),
    )
    .await;

    // @alice~jam を shared（関連 room + 指名演者 @perf）で作成
    let alice_fields = alice_client.open_channel("fields").await.unwrap();
    let field = call(
        &alice_fields,
        "CreateField",
        json!({
            "slug": "jam",
            "title": "Late Night Jam",
            "description": "24/48 spatial session",
            "visibility": "shared",
            "room_id": room_id,
            "performer_users": ["@perf"]
        }),
    )
    .await;
    assert!(field.get("error").is_none(), "{field}");
    assert_eq!(field["canonicalAddress"], "@alice~jam");

    // 休止中の Join は拒否される
    let offline_join = call(&alice_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert!(
        offline_join["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not live"),
        "{offline_join}"
    );

    // 指名演者 @perf は演奏はできるが OpenSession（会場ホスト乗っ取り）は forbidden
    let perf_client = h.client(Some("sub|perf")).await;
    let perf_fields = perf_client.open_channel("fields").await.unwrap();
    let hijack = call(
        &perf_fields,
        "OpenSession",
        json!({
            "field": "@alice~jam",
            "endpoints": [{ "addr": "198.51.100.9:7879" }]
        }),
    )
    .await;
    assert_eq!(hijack["error"], "forbidden");

    // オーナー Alice が別接続（ホスト用チャネル）で OpenSession → LIVE 点灯
    let host_client = h.client(Some("sub|alice")).await;
    let host_ch = host_client.open_channel("fields").await.unwrap();
    let opened = call(
        &host_ch,
        "OpenSession",
        json!({
            "field": "@alice~jam",
            "endpoints": [
                { "addr": "100.64.0.10:7879", "cert_sha256": "aa".repeat(32) },
                { "addr": "[::1]:7879" }
            ],
            "occupancy": 2,
            "performer": "@alice + @perf"
        }),
    )
    .await;
    assert!(opened.get("error").is_none(), "{opened}");
    assert_eq!(opened["liveness"], "connected");

    // GetField および Presence カードには LIVE が出るが、生 endpoints は露出しない
    let listener_fields = listener_client.open_channel("fields").await.unwrap();
    let view = call(
        &listener_fields,
        "GetField",
        json!({ "field": "@alice~jam" }),
    )
    .await;
    assert_eq!(view["liveness"], "connected");
    assert_eq!(view["occupancy"], 2);
    assert!(
        view.get("endpoints").is_none(),
        "GetField must not leak raw endpoints"
    );

    let pres_ch = listener_client.open_channel("presence").await.unwrap();
    let pres_list = call(&pres_ch, "List", json!({ "kind": "club-field" })).await;
    let cards = pres_list["presence"].as_array().unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["id"], "@alice~jam");
    assert!(
        cards[0]["summary"].get("endpoint").is_none() || cards[0]["summary"]["endpoint"].is_null()
    );

    // HTTP JWKS と Unison GetJwks が一致し、Join トークンが Ed25519 オフライン検証を通る
    let (jwks_status, http_jwks) = h
        .http("GET", "/.well-known/hub-jwks.json", None, None, None)
        .await;
    assert_eq!(jwks_status, StatusCode::OK);
    let unison_jwks = call(&alice_fields, "GetJwks", json!({})).await;
    assert_eq!(http_jwks, unison_jwks);

    // 1) Alice (owner) -> performer + persona 要約付き
    let t_alice = call(&alice_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert_eq!(t_alice["role"], "performer");
    assert_eq!(t_alice["endpoints"].as_array().unwrap().len(), 2);
    let c_alice = verify_club_field_join_token(
        &http_jwks,
        t_alice["joinToken"].as_str().unwrap(),
        "@alice~jam",
    );
    assert_eq!(c_alice["sub"], alice);
    assert_eq!(c_alice["role"], "performer");
    assert_eq!(c_alice["handle"], "alice");
    assert_eq!(c_alice["persona"]["display_name"], "Alice Cloud");
    assert_eq!(c_alice["persona"]["color"], "#ff8800");

    // 2) @perf (指名演者、同時複数 Performer 発行 OK) -> performer
    let t_perf = call(&perf_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert_eq!(t_perf["role"], "performer");
    let c_perf = verify_club_field_join_token(
        &http_jwks,
        t_perf["joinToken"].as_str().unwrap(),
        "@alice~jam",
    );
    assert_eq!(c_perf["sub"], perf);
    assert_eq!(c_perf["role"], "performer");

    // 3) @listener (関連 #room メンバー) -> audience
    let t_listener = call(&listener_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert_eq!(t_listener["role"], "audience");
    let c_listener = verify_club_field_join_token(
        &http_jwks,
        t_listener["joinToken"].as_str().unwrap(),
        "@alice~jam",
    );
    assert_eq!(c_listener["sub"], listener);
    assert_eq!(c_listener["role"], "audience");

    // 4) @outsider & Guest -> not found (shared のため遮断)
    let outsider_client = h.client(Some("sub|outsider")).await;
    let outsider_fields = outsider_client.open_channel("fields").await.unwrap();
    let denied_out = call(&outsider_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert_eq!(denied_out["error"], "not found");

    // ホスト接続が不意に切れると grace に入り、grace 中は引き続き Join 可能
    drop(host_ch);
    host_client.disconnect().await.unwrap();
    let in_grace = timeout(WAIT, async {
        loop {
            let v = call(&alice_fields, "GetField", json!({ "field": "@alice~jam" })).await;
            if v["liveness"] == "grace" {
                break v;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("session enters grace after disconnect");
    assert_eq!(in_grace["liveness"], "grace");
    let grace_join = call(&listener_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert_eq!(grace_join["role"], "audience");

    // grace 中でも visibility を private に降格した瞬間、外部の @perf も @listener も即遮断される
    let updated = call(
        &alice_fields,
        "UpdateField",
        json!({ "field": "@alice~jam", "visibility": "private" }),
    )
    .await;
    assert_eq!(updated["visibility"], "private");
    assert_eq!(
        call(&perf_fields, "Join", json!({ "field": "@alice~jam" })).await["error"],
        "not found"
    );
    assert_eq!(
        call(&listener_fields, "Join", json!({ "field": "@alice~jam" })).await["error"],
        "not found"
    );

    // 明示的な CloseSession は grace を即座に消して offline にする
    let closed = call(
        &alice_fields,
        "CloseSession",
        json!({ "field": "@alice~jam" }),
    )
    .await;
    assert_eq!(closed["closed"], true);
    let after_close = call(&alice_fields, "GetField", json!({ "field": "@alice~jam" })).await;
    assert_eq!(after_close["liveness"], "offline");
    let closed_join = call(&alice_fields, "Join", json!({ "field": "@alice~jam" })).await;
    assert!(closed_join["error"].as_str().unwrap().contains("not live"));
}

#[tokio::test]
async fn org_field_roles_public_guest_join_and_host_token_scopes() {
    let h = live("fields-org-guest-host-token").await;
    let owner = h.person("sub|owner", "mako").await;
    let member = h.person("sub|member", "bob").await;
    h.st.add_member(ANYCREATIVE, &owner, "owner").await.unwrap();
    h.st.add_member(ANYCREATIVE, &member, "member")
        .await
        .unwrap();

    let owner_c = h.client(Some("sub|owner")).await;
    let owner_f = owner_c.open_channel("fields").await.unwrap();
    let member_c = h.client(Some("sub|member")).await;
    let member_f = member_c.open_channel("fields").await.unwrap();

    // Org の一般 member は @anycreative~arena 台帳を作成できない
    let member_create = call(
        &member_f,
        "CreateField",
        json!({ "handle": "anycreative", "slug": "arena", "title": "Arena", "visibility": "public" }),
    )
    .await;
    assert_eq!(member_create["error"], "forbidden");

    // Org owner は作成できる
    let arena = call(
        &owner_f,
        "CreateField",
        json!({ "handle": "anycreative", "slug": "arena", "title": "Arena", "visibility": "public" }),
    )
    .await;
    assert_eq!(arena["canonicalAddress"], "@anycreative~arena");

    // ヘッドレス Product Token: 別スコープは forbidden、一致スコープは OpenSession 成功
    let wrong_tok = h
        .tokens
        .issue(
            "club-field",
            &["host_field:@anycreative~other".into()],
            Some(1),
            None,
        )
        .await
        .unwrap();
    let (st_wrong, _) = h
        .http(
            "PUT",
            "/v1/fields/@anycreative~arena/session",
            None,
            Some(&wrong_tok.token),
            Some(json!({ "endpoints": [{ "addr": "203.0.113.10:7879" }] })),
        )
        .await;
    assert_eq!(st_wrong, StatusCode::FORBIDDEN);

    let right_tok = h
        .tokens
        .issue(
            "club-field",
            &["host_field:@anycreative~arena".into()],
            Some(1),
            None,
        )
        .await
        .unwrap();
    let headless_c = h.client(Some(&right_tok.token)).await;
    let headless_f = headless_c.open_channel("fields").await.unwrap();
    let live_res = call(
        &headless_f,
        "OpenSession",
        json!({
            "field": "@anycreative~arena",
            "endpoints": [{ "addr": "203.0.113.10:7879" }],
            "occupancy": 10
        }),
    )
    .await;
    assert_eq!(live_res["liveness"], "connected");

    let (_, jwks) = h
        .http("GET", "/.well-known/hub-jwks.json", None, None, None)
        .await;

    // Org の一般 member は Join すると performer ロールになる
    let member_ticket = call(&member_f, "Join", json!({ "field": "@anycreative~arena" })).await;
    assert_eq!(member_ticket["role"], "performer");
    verify_club_field_join_token(
        &jwks,
        member_ticket["joinToken"].as_str().unwrap(),
        "@anycreative~arena",
    );

    // 未ログイン Guest は public 会場に Join でき、必ず audience ロール・handle=null になる
    let guest_c = h.client(None).await;
    let guest_f = guest_c.open_channel("fields").await.unwrap();
    let guest_ticket = call(&guest_f, "Join", json!({ "field": "@anycreative~arena" })).await;
    assert_eq!(guest_ticket["role"], "audience");
    let guest_claims = verify_club_field_join_token(
        &jwks,
        guest_ticket["joinToken"].as_str().unwrap(),
        "@anycreative~arena",
    );
    assert!(guest_claims["sub"].as_str().unwrap().starts_with("guest:"));
    assert!(guest_claims["handle"].is_null() || guest_claims.get("handle").is_none());
    assert_eq!(guest_claims["role"], "audience");

    // DB の hub_signing_key が永続化されているため別 Storage インスタンスでも同じ kid の JWKS になる
    let st2 = Storage::new(h.db.clone());
    let jwks2 = st2.field_jwks_json().await.unwrap();
    let parsed2: Value = serde_json::from_str(&jwks2).unwrap();
    assert_eq!(parsed2, jwks);

    // @handle 改名後も取り置き中の旧 @mako~personal で解決・Join でき、正規アドレスが @mako-new~personal になる
    let personal = call(
        &owner_f,
        "CreateField",
        json!({ "slug": "personal", "title": "Personal Stage", "visibility": "public" }),
    )
    .await;
    assert_eq!(personal["canonicalAddress"], "@mako~personal");
    let opened_p = call(
        &owner_f,
        "OpenSession",
        json!({ "field": "@mako~personal", "endpoints": ["[::1]:7879"] }),
    )
    .await;
    assert_eq!(opened_p["liveness"], "connected");

    let acct = owner_c.open_channel("account").await.unwrap();
    let renamed = call(&acct, "ChangeHandle", json!({ "handle": "mako-new" })).await;
    assert_eq!(renamed["handle"], "mako-new");

    let via_old = call(&guest_f, "GetField", json!({ "field": "@mako~personal" })).await;
    assert_eq!(via_old["canonicalAddress"], "@mako-new~personal");

    let ticket_via_old = call(&guest_f, "Join", json!({ "field": "@mako~personal" })).await;
    assert_eq!(ticket_via_old["field"], "@mako-new~personal");
    verify_club_field_join_token(
        &jwks,
        ticket_via_old["joinToken"].as_str().unwrap(),
        "@mako-new~personal",
    );
}

#[tokio::test]
async fn linked_room_deletion_does_not_block_visibility_downgrade_or_title_update() {
    let h = live("fields-deleted-linked-room").await;
    let _alice = h.person("sub|alice", "alice").await;

    let alice_c = h.client(Some("sub|alice")).await;
    let rooms_ch = alice_c.open_channel("rooms").await.unwrap();
    let room = call(
        &rooms_ch,
        "CreateRoom",
        json!({ "name": "Temp Room", "slug": "temp" }),
    )
    .await;
    let room_id = room["roomId"].as_str().unwrap().to_string();

    let fields_ch = alice_c.open_channel("fields").await.unwrap();
    let created = call(
        &fields_ch,
        "CreateField",
        json!({
            "slug": "stage",
            "title": "Public Stage",
            "visibility": "public",
            "room_id": room_id
        }),
    )
    .await;
    assert!(created.get("error").is_none(), "{created}");
    let opened = call(
        &fields_ch,
        "OpenSession",
        json!({ "field": "@alice~stage", "endpoints": ["[::1]:7879"] }),
    )
    .await;
    assert_eq!(opened["liveness"], "connected");

    // 最後のオーナーが退出して関連 Room が削除される
    let left = call(
        &rooms_ch,
        "RemoveRoomMember",
        json!({ "room_id": room_id, "user": "me" }),
    )
    .await;
    assert!(left.get("error").is_none(), "{left}");
    assert!(h.st.get_room(&room_id).await.unwrap().is_none());

    // room_id に触れずに visibility=private への降格および title 変更ができること
    let (st_priv, body_priv) = h
        .http(
            "PATCH",
            "/v1/fields/@alice~stage",
            Some("sub|alice"),
            None,
            Some(json!({ "visibility": "private" })),
        )
        .await;
    assert_eq!(st_priv, StatusCode::OK, "{body_priv}");
    assert_eq!(body_priv["visibility"], "private");

    let (st_title, body_title) = h
        .http(
            "PATCH",
            "/v1/fields/@alice~stage",
            Some("sub|alice"),
            None,
            Some(json!({ "title": "Closed Stage" })),
        )
        .await;
    assert_eq!(st_title, StatusCode::OK, "{body_title}");
    assert_eq!(body_title["title"], "Closed Stage");

    // Guest の Join は即遮断される
    let (st_guest_join, _) = h
        .http("POST", "/v1/fields/@alice~stage/join", None, None, None)
        .await;
    assert_eq!(st_guest_join, StatusCode::NOT_FOUND);

    // 新たに存在しない room_id を明示指定した場合は 400、null での解除は 200
    let (st_bad_room, _) = h
        .http(
            "PATCH",
            "/v1/fields/@alice~stage",
            Some("sub|alice"),
            None,
            Some(json!({ "room_id": "rm_nonexistent" })),
        )
        .await;
    assert_eq!(st_bad_room, StatusCode::BAD_REQUEST);

    let (st_clear_room, cleared) = h
        .http(
            "PATCH",
            "/v1/fields/@alice~stage",
            Some("sub|alice"),
            None,
            Some(json!({ "room_id": null })),
        )
        .await;
    assert_eq!(st_clear_room, StatusCode::OK);
    assert!(cleared["roomId"].is_null());
}

#[tokio::test]
async fn existence_non_disclosure_and_owner_detail_redaction() {
    let h = live("fields-existence-nondisclosure").await;
    let alice = h.person("sub|alice", "alice").await;
    let bob = h.person("sub|bob", "bob").await;
    let _perf = h.person("sub|perf", "perf").await;
    let _outsider = h.person("sub|outsider", "outsider").await;
    h.st.add_member(ANYCREATIVE, &alice, "owner").await.unwrap();
    h.st.add_member(ANYCREATIVE, &bob, "member").await.unwrap();

    // 1) private 会場 @alice~secret と shared 会場 @alice~band (performer: @perf)
    let (st_c1, _) = h
        .http(
            "POST",
            "/v1/fields",
            Some("sub|alice"),
            None,
            Some(json!({ "slug": "secret", "title": "Secret", "visibility": "private" })),
        )
        .await;
    assert_eq!(st_c1, StatusCode::CREATED);

    let (st_c2, _) = h
        .http(
            "POST",
            "/v1/fields",
            Some("sub|alice"),
            None,
            Some(json!({
                "slug": "band",
                "title": "Band",
                "visibility": "shared",
                "performer_users": ["@perf"]
            })),
        )
        .await;
    assert_eq!(st_c2, StatusCode::CREATED);

    // 2) Org の private 会場 @anycreative~vault (performer: @perf)
    let (st_c3, _) = h
        .http(
            "POST",
            "/v1/fields",
            Some("sub|alice"),
            None,
            Some(json!({
                "handle": "anycreative",
                "slug": "vault",
                "title": "Org Vault",
                "visibility": "private",
                "performer_users": ["@perf"]
            })),
        )
        .await;
    assert_eq!(st_c3, StatusCode::CREATED);

    // 閲覧権のない部外者は PATCH / DELETE / PUT session / DELETE session でも 404 (未登録と区別不能)
    for target in ["@alice~secret", "@alice~band", "@anycreative~vault"] {
        let (st_patch, _) = h
            .http(
                "PATCH",
                &format!("/v1/fields/{target}"),
                Some("sub|outsider"),
                None,
                Some(json!({ "title": "Probe" })),
            )
            .await;
        assert_eq!(st_patch, StatusCode::NOT_FOUND, "PATCH {target}");

        let (st_del, _) = h
            .http(
                "DELETE",
                &format!("/v1/fields/{target}"),
                Some("sub|outsider"),
                None,
                None,
            )
            .await;
        assert_eq!(st_del, StatusCode::NOT_FOUND, "DELETE {target}");

        let (st_open, _) = h
            .http(
                "PUT",
                &format!("/v1/fields/{target}/session"),
                Some("sub|outsider"),
                None,
                Some(json!({ "endpoints": ["[::1]:7879"] })),
            )
            .await;
        assert_eq!(st_open, StatusCode::NOT_FOUND, "PUT session {target}");

        let (st_close, _) = h
            .http(
                "DELETE",
                &format!("/v1/fields/{target}/session"),
                Some("sub|outsider"),
                None,
                None,
            )
            .await;
        assert_eq!(st_close, StatusCode::NOT_FOUND, "DELETE session {target}");
    }

    // 別スコープの Product Token も非公開 Field に対しては 404 を返す
    let wrong_tok = h
        .tokens
        .issue(
            "club-field",
            &["host_field:@anycreative~other".into()],
            Some(1),
            None,
        )
        .await
        .unwrap();
    let (st_tok_secret, _) = h
        .http(
            "PUT",
            "/v1/fields/@alice~secret/session",
            None,
            Some(&wrong_tok.token),
            Some(json!({ "endpoints": ["[::1]:7879"] })),
        )
        .await;
    assert_eq!(st_tok_secret, StatusCode::NOT_FOUND);

    // 閲覧権はあるが管理・ホスト権がない @perf は @alice~band に対して 403 Forbidden
    for (method, path, body) in [
        (
            "PATCH",
            "/v1/fields/@alice~band",
            Some(json!({ "title": "X" })),
        ),
        ("DELETE", "/v1/fields/@alice~band", None),
        (
            "PUT",
            "/v1/fields/@alice~band/session",
            Some(json!({ "endpoints": ["[::1]:7879"] })),
        ),
        ("DELETE", "/v1/fields/@alice~band/session", None),
    ] {
        let (st, _) = h.http(method, path, Some("sub|perf"), None, body).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{method} {path}");
    }

    // Org の一般 member @bob と host_field Product Token は OpenSession 成功時に管理詳細 (audience / performerUsers) を見ない
    let (st_bob_open, bob_opened) = h
        .http(
            "PUT",
            "/v1/fields/@anycreative~vault/session",
            Some("sub|bob"),
            None,
            Some(json!({ "endpoints": ["[::1]:7879"] })),
        )
        .await;
    assert_eq!(st_bob_open, StatusCode::OK);
    assert!(
        bob_opened.get("audience").is_none() && bob_opened.get("performerUsers").is_none(),
        "non-manager org member must not receive owner details: {bob_opened}"
    );

    let vault_tok = h
        .tokens
        .issue(
            "club-field",
            &["host_field:@anycreative~vault".into()],
            Some(1),
            None,
        )
        .await
        .unwrap();
    let (st_tok_open, tok_opened) = h
        .http(
            "PUT",
            "/v1/fields/@anycreative~vault/session",
            None,
            Some(&vault_tok.token),
            Some(json!({ "endpoints": ["[::1]:7879"] })),
        )
        .await;
    assert_eq!(st_tok_open, StatusCode::OK);
    assert!(
        tok_opened.get("audience").is_none() && tok_opened.get("performerUsers").is_none(),
        "headless host token must not receive owner details: {tok_opened}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_partial_patch_handle_rename_multi_stream_and_http_join_issuer() {
    use chronista_hub_server::model::Visibility;
    use chronista_hub_server::storage::FieldPatch;

    let h = live("fields-concurrency-rename-issuer").await;
    let _dana = h.person("sub|dana", "dana").await;

    let dana_a = h.client(Some("sub|dana")).await;
    let rooms_ch = dana_a.open_channel("rooms").await.unwrap();
    let room = call(
        &rooms_ch,
        "CreateRoom",
        json!({ "name": "Dana Room", "slug": "chat" }),
    )
    .await;
    let room_id = room["roomId"].as_str().unwrap().to_string();

    let fields_a = dana_a.open_channel("fields").await.unwrap();
    let created = call(
        &fields_a,
        "CreateField",
        json!({
            "slug": "stage",
            "title": "Initial Title",
            "visibility": "public",
            "room_id": room_id
        }),
    )
    .await;
    let field_id = created["fieldId"].as_str().unwrap().to_string();

    // 1) 並行する部分更新 (visibility -> private と title 更新) が互いを巻き戻さないこと
    let (r_priv, r_title) = tokio::join!(
        h.st.update_field(
            &field_id,
            FieldPatch {
                visibility: Some(Visibility::Private),
                ..Default::default()
            },
        ),
        h.st.update_field(
            &field_id,
            FieldPatch {
                title: Some("Updated Concurrently".into()),
                ..Default::default()
            },
        )
    );
    r_priv.unwrap();
    r_title.unwrap();
    let after_concurrent = h.st.get_field_by_id(&field_id).await.unwrap().unwrap();
    assert_eq!(after_concurrent.visibility, Visibility::Private);
    assert_eq!(after_concurrent.title, "Updated Concurrently");

    // public に戻して LIVE マルチストリーム + handle 改名を検証する
    call(
        &fields_a,
        "UpdateField",
        json!({ "field": "@dana~stage", "visibility": "public" }),
    )
    .await;

    // 2) Stream A が LIVE 中に handle を改名し、その後 Stream B が新 handle で OpenSession して切断しても
    //    Stream A が生きている限り PresenceHub のカードも connected を保つこと
    let open_a = call(
        &fields_a,
        "OpenSession",
        json!({ "field": "@dana~stage", "endpoints": ["[::1]:7879"] }),
    )
    .await;
    assert_eq!(open_a["liveness"], "connected");

    let acct = dana_a.open_channel("account").await.unwrap();
    let renamed = call(&acct, "ChangeHandle", json!({ "handle": "dana-renamed" })).await;
    assert_eq!(renamed["handle"], "dana-renamed");

    let dana_b = h.client(Some("sub|dana")).await;
    let fields_b = dana_b.open_channel("fields").await.unwrap();
    let open_b = call(
        &fields_b,
        "OpenSession",
        json!({ "field": "@dana-renamed~stage", "endpoints": ["[::1]:7880"] }),
    )
    .await;
    assert_eq!(open_b["liveness"], "connected");
    // dana_b の切断処理完了を決定的に観測するためのマーカー Presence を同じ接続で張る
    let pres_b = dana_b.open_channel("presence").await.unwrap();
    let marker = call(
        &pres_b,
        "Upsert",
        json!({ "kind": "machine", "id": "nd_dana_b_marker", "visibility": "private" }),
    )
    .await;
    assert_eq!(marker["liveness"], "connected");

    // Stream B を切断し、マーカーが grace に入った（= end_session が完了した）ことを確認する
    drop(pres_b);
    drop(fields_b);
    dana_b.disconnect().await.unwrap();

    let pres_ch = dana_a.open_channel("presence").await.unwrap();
    timeout(WAIT, async {
        loop {
            let all = call(&pres_ch, "List", json!({ "kind": "machine" })).await;
            let in_grace = all["presence"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["id"] == "nd_dana_b_marker" && c["liveness"] == "grace");
            if in_grace {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("dana_b end_session must transition marker to grace");

    let pres_list = call(&pres_ch, "List", json!({ "kind": "club-field" })).await;
    let cards = pres_list["presence"].as_array().unwrap();
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0]["id"], "@dana-renamed~stage");
    assert_eq!(
        cards[0]["liveness"], "connected",
        "Stream A is still alive so PresenceHub card must remain connected: {cards:?}"
    );

    // 3) HTTP Join の iss が IdP (st.app.issuer) ではなく Hub の正規 URL になること
    let (_, jwks) = h
        .http("GET", "/.well-known/hub-jwks.json", None, None, None)
        .await;
    let (st_join, http_ticket) = h
        .http(
            "POST",
            "/v1/fields/@dana-renamed~stage/join",
            None,
            None,
            None,
        )
        .await;
    assert_eq!(st_join, StatusCode::OK, "{http_ticket}");
    let claims = verify_club_field_join_token(
        &jwks,
        http_ticket["joinToken"].as_str().unwrap(),
        "@dana-renamed~stage",
    );
    assert_eq!(claims["iss"], "https://hub.chronista.club");

    // 4) OpenSession と DeleteField が並行しても削除後に孤児 LIVE カードが残らないこと
    let (_r_open, (st_del, _)) = tokio::join!(
        h.http(
            "PUT",
            "/v1/fields/@dana-renamed~stage/session",
            Some("sub|dana"),
            None,
            Some(json!({ "endpoints": ["[::1]:7881"] })),
        ),
        h.http(
            "DELETE",
            "/v1/fields/@dana-renamed~stage",
            Some("sub|dana"),
            None,
            None,
        )
    );
    assert_eq!(st_del, StatusCode::OK);
    let pres_after_del = call(&pres_ch, "List", json!({ "kind": "club-field" })).await;
    assert!(
        pres_after_del["presence"].as_array().unwrap().is_empty(),
        "deleted field must never leave an orphan LIVE presence card: {pres_after_del}"
    );
}

#[tokio::test]
async fn revoked_product_token_presence_leave_guard_and_join_lifecycle_gate() {
    use chronista_hub_server::fields::{FieldEndpoint, FieldLiveUpsert};
    use chronista_hub_server::model::Visibility;
    use chronista_hub_server::presence::Session;
    use chronista_hub_server::storage::FieldPatch;

    let h = live("fields-round2-hardening").await;
    let _alice = h.person("sub|alice", "alice").await;

    let alice_c = h.client(Some("sub|alice")).await;
    let alice_f = alice_c.open_channel("fields").await.unwrap();
    let created = call(
        &alice_f,
        "CreateField",
        json!({
            "slug": "live",
            "title": "Alice Live",
            "visibility": "public"
        }),
    )
    .await;
    let field_id = created["fieldId"].as_str().unwrap().to_string();

    // 1) 既存 Unison 接続の Product Token が revoke された後は OpenSession / CloseSession を拒否すること
    let tok = h
        .tokens
        .issue(
            "club-field",
            &["host_field:@alice~live".into()],
            Some(1),
            None,
        )
        .await
        .unwrap();
    let headless_c = h.client(Some(&tok.token)).await;
    let headless_f = headless_c.open_channel("fields").await.unwrap();
    let opened = call(
        &headless_f,
        "OpenSession",
        json!({ "field": "@alice~live", "endpoints": ["[::1]:7879"] }),
    )
    .await;
    assert_eq!(opened["liveness"], "connected");

    // 2) presence.Leave / DELETE /v1/presence/club-field/@alice~live は台帳由来カードを壊さず拒否すること
    let alice_pres = alice_c.open_channel("presence").await.unwrap();
    let leave_unison = call(
        &alice_pres,
        "Leave",
        json!({ "kind": "club-field", "id": "@alice~live" }),
    )
    .await;
    assert!(
        leave_unison["error"]
            .as_str()
            .unwrap_or_default()
            .contains("CloseSession"),
        "presence.Leave must reject ledger field cards: {leave_unison}"
    );
    let (st_http_leave, _) = h
        .http(
            "DELETE",
            "/v1/presence/club-field/@alice~live",
            Some("sub|alice"),
            None,
            None,
        )
        .await;
    assert_eq!(st_http_leave, StatusCode::BAD_REQUEST);
    let pres_cards = call(&alice_pres, "List", json!({ "kind": "club-field" })).await;
    assert_eq!(pres_cards["presence"].as_array().unwrap().len(), 1);

    // トークン失効前なら CloseSession 成功、失効後は同一 Unison 接続のままでも OpenSession 拒否
    let closed = call(
        &headless_f,
        "CloseSession",
        json!({ "field": "@alice~live" }),
    )
    .await;
    assert_eq!(closed["closed"], true);
    assert!(h.tokens.revoke("club-field", &tok.token_id).await.unwrap());
    let reopened_after_revoke = call(
        &headless_f,
        "OpenSession",
        json!({ "field": "@alice~live", "endpoints": ["[::1]:7879"] }),
    )
    .await;
    assert!(
        reopened_after_revoke.get("error").is_some(),
        "revoked product token must not open session over existing Unison connection: {reopened_after_revoke}"
    );

    // 3) Join が lifecycle gate を待ち、public+offline → private+LIVE 遷移の途中で古い public と新しい LIVE を混合しないこと
    let write_guard = h.hub.fields_live().lock_lifecycle().await;
    let router = h.router.clone();
    let mut join_task = tokio::spawn(async move {
        let req = Request::builder()
            .method("POST")
            .uri("/v1/fields/@alice~live/join")
            .body(Body::empty())
            .unwrap();
        let resp = router.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, bytes)
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut join_task)
            .await
            .is_err(),
        "Join must block while lifecycle write gate is held"
    );

    // write gate 保持中に private 降格 + 新 LIVE エンドポイント点灯を完了してから解放する
    h.st.update_field(
        &field_id,
        FieldPatch {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    h.hub.fields_live().upsert(
        FieldLiveUpsert {
            field_id: field_id.clone(),
            presence_card_id: "@alice~live".into(),
            endpoints: vec![FieldEndpoint {
                addr: "10.0.0.99:7879".into(),
                cert_sha256: None,
                sni: None,
            }],
            occupancy: None,
            performer: None,
        },
        Session::Lease,
        h.hub.config(),
    );
    drop(write_guard);

    let (st_guest_join, body_bytes) = join_task.await.unwrap();
    assert_eq!(
        st_guest_join,
        StatusCode::NOT_FOUND,
        "Guest Join must never observe stale public with post-transition private LIVE endpoints: {}",
        String::from_utf8_lossy(&body_bytes)
    );
}

#[tokio::test]
async fn stale_pre_gate_membership_cannot_join_private_org_field_opened_after_removal() {
    use chronista_hub_server::fields::{FieldEndpoint, FieldLiveUpsert};
    use chronista_hub_server::presence::Session;
    use chronista_hub_server::storage::MembershipScope;

    let h = live("fields-membership-recheck-in-gate").await;
    let alice = h.person("sub|alice", "alice").await;
    let bob = h.person("sub|bob", "bob").await;
    h.st.add_member(ANYCREATIVE, &alice, "owner").await.unwrap();
    h.st.add_member(ANYCREATIVE, &bob, "member").await.unwrap();

    let (_, created) = h
        .http(
            "POST",
            "/v1/fields",
            Some("sub|alice"),
            None,
            Some(json!({
                "handle": "anycreative",
                "slug": "hq",
                "title": "Org HQ",
                "visibility": "private"
            })),
        )
        .await;
    let field_id = created["fieldId"].as_str().unwrap().to_string();

    // write gate を握った状態で Bob が HTTP Join を開始すると、optional_caller は先に解決されてから
    // read_lifecycle で待機する。待機中に Bob の除名と LIVE 点灯が完了したとき、古い Caller で入場できてはならない。
    let write_guard = h.hub.fields_live().lock_lifecycle().await;
    let router = h.router.clone();
    let bob_bearer = format!("Bearer {}", jwt("sub|bob"));
    let mut bob_join = tokio::spawn(async move {
        let req = Request::builder()
            .method("POST")
            .uri("/v1/fields/@anycreative~hq/join")
            .header("authorization", bob_bearer)
            .body(Body::empty())
            .unwrap();
        let resp = router.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, bytes)
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut bob_join)
            .await
            .is_err(),
        "Bob Join must block on read_lifecycle after pre-gate optional_caller resolution"
    );

    // Bob を Org から除名してから Field を LIVE 点灯する（Bob が有効メンバーかつ LIVE だった瞬間は一度もない）
    h.st.remove_member(&MembershipScope::Org(ANYCREATIVE.into()), &alice, &bob)
        .await
        .unwrap();
    h.hub.bump_memberships();
    h.hub.fields_live().upsert(
        FieldLiveUpsert {
            field_id,
            presence_card_id: "@anycreative~hq".into(),
            endpoints: vec![FieldEndpoint {
                addr: "10.0.0.88:7879".into(),
                cert_sha256: None,
                sni: None,
            }],
            occupancy: None,
            performer: None,
        },
        Session::Lease,
        h.hub.config(),
    );
    drop(write_guard);

    let (st_bob_join, body) = bob_join.await.unwrap();
    assert_eq!(
        st_bob_join,
        StatusCode::NOT_FOUND,
        "Removed org member must not get join_token from pre-gate Caller snapshot: {}",
        String::from_utf8_lossy(&body)
    );
}

#[tokio::test]
async fn org_guest_cannot_see_private_or_unshared_org_fields_in_presence_and_create_is_gated() {
    use chronista_hub_server::storage::{MembershipScope, NewField};

    let h = live("fields-org-guest-presence-and-create-gate").await;
    let alice = h.person("sub|alice", "alice").await;
    let bob = h.person("sub|bob", "bob").await;
    let guest_member = h.person("sub|org_guest", "orgguest").await;
    h.st.add_member(ANYCREATIVE, &alice, "owner").await.unwrap();
    h.st.add_member(ANYCREATIVE, &bob, "member").await.unwrap();
    h.st.add_member(ANYCREATIVE, &guest_member, "guest")
        .await
        .unwrap();

    // Org の private Field と (org 全体を audience.groups に入れていない) shared Field を作成し LIVE 点灯
    let alice_c = h.client(Some("sub|alice")).await;
    let alice_f = alice_c.open_channel("fields").await.unwrap();
    for (slug, vis) in [("secret-stage", "private"), ("staff-stage", "shared")] {
        let created = call(
            &alice_f,
            "CreateField",
            json!({
                "handle": "anycreative",
                "slug": slug,
                "title": slug,
                "visibility": vis
            }),
        )
        .await;
        assert!(created.get("error").is_none(), "{created}");
        let opened = call(
            &alice_f,
            "OpenSession",
            json!({
                "field": format!("@anycreative~{slug}"),
                "endpoints": ["[::1]:7879"]
            }),
        )
        .await;
        assert_eq!(opened["liveness"], "connected");
    }

    // active member (@bob) には Presence でも両方見える
    let bob_c = h.client(Some("sub|bob")).await;
    let bob_pres = bob_c.open_channel("presence").await.unwrap();
    let bob_cards = call(&bob_pres, "List", json!({ "kind": "club-field" })).await;
    assert_eq!(bob_cards["presence"].as_array().unwrap().len(), 2);

    // Org の guest ロール (@orgguest) には GetField と同じく Presence でも見えてはならない
    let guest_c = h.client(Some("sub|org_guest")).await;
    let guest_pres = guest_c.open_channel("presence").await.unwrap();
    let guest_field_cards = call(&guest_pres, "List", json!({ "kind": "club-field" })).await;
    assert!(
        guest_field_cards["presence"].as_array().unwrap().is_empty(),
        "org guest role must not see private/owner-only org field cards in Presence: {guest_field_cards}"
    );

    // 一方で spec 01 の通常 Presence group 共有 (audience.groups = ["@anycreative"]) は guest を含む仕様を維持する
    let alice_pres = alice_c.open_channel("presence").await.unwrap();
    let shared_human = call(
        &alice_pres,
        "Upsert",
        json!({
            "kind": "human",
            "visibility": "shared",
            "audience": { "groups": ["@anycreative"] },
            "summary": { "app": "lobby" }
        }),
    )
    .await;
    assert_eq!(shared_human["visibility"], "shared");
    let guest_human_cards = call(&guest_pres, "List", json!({ "kind": "human" })).await;
    assert_eq!(
        guest_human_cards["presence"].as_array().unwrap().len(),
        1,
        "spec 01 org group sharing for non-field presence must remain intact for org guest"
    );

    // ListFields / OpenSession が gate 待機中に Bob 除名 + 新規 private Org Field 作成が起きた場合も露出・ホストできないこと
    let write_guard = h.hub.fields_live().lock_lifecycle().await;
    let router_list = h.router.clone();
    let bob_auth_1 = format!("Bearer {}", jwt("sub|bob"));
    let mut list_task = tokio::spawn(async move {
        let req = Request::builder()
            .method("GET")
            .uri("/v1/fields?handle=anycreative")
            .header("authorization", bob_auth_1)
            .body(Body::empty())
            .unwrap();
        let resp = router_list.oneshot(req).await.unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice::<Value>(&bytes).unwrap()
    });
    let router_open = h.router.clone();
    let bob_auth_2 = format!("Bearer {}", jwt("sub|bob"));
    let mut open_task = tokio::spawn(async move {
        let req = Request::builder()
            .method("PUT")
            .uri("/v1/fields/@anycreative~after-removal/session")
            .header("authorization", bob_auth_2)
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "endpoints": ["[::1]:7879"] }).to_string(),
            ))
            .unwrap();
        router_open.oneshot(req).await.unwrap().status()
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut list_task)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut open_task)
            .await
            .is_err()
    );

    h.st.remove_member(&MembershipScope::Org(ANYCREATIVE.into()), &alice, &bob)
        .await
        .unwrap();
    h.hub.bump_memberships();
    h.st.create_field(NewField {
        owner_user: ANYCREATIVE.into(),
        slug: "after-removal".into(),
        title: "Created After Removal".into(),
        description: None,
        visibility: chronista_hub_server::model::Visibility::Private,
        audience: None,
        room_id: None,
        performer_users: Vec::new(),
        created_by: alice.clone(),
    })
    .await
    .unwrap();
    drop(write_guard);

    let list_val = list_task.await.unwrap();
    assert!(
        list_val["fields"].as_array().unwrap().is_empty(),
        "removed member must not list private org fields created after removal: {list_val}"
    );
    assert_eq!(open_task.await.unwrap(), StatusCode::NOT_FOUND);
}

// mem_1CiTn5p6RY5oG7LKLsMiwA: CreateField の optional slug 自動採番（案 2：public=タイトル由来 / private・shared=ランダム ID）と先頭チルダ吸収
#[tokio::test]
async fn create_field_auto_names_optional_slug_by_visibility_and_normalizes_leading_tilde() {
    let h = live("fields-optional-slug-auto-naming").await;
    let _alice = h.person("sub|alice", "alice").await;
    let alice_c = h.client(Some("sub|alice")).await;
    let ch = alice_c.open_channel("fields").await.unwrap();

    let is_random_slug = |s: &str| -> bool {
        s.strip_prefix("f-").is_some_and(|tail| {
            tail.len() == 6
                && tail
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
    };

    // 1. private（既定）で slug 省略 -> タイトルを URL に出さず f-xxxxxx を自動採番
    let priv_auto = call(
        &ch,
        "CreateField",
        json!({
            "title": "Secret Rehearsal 2027"
        }),
    )
    .await;
    assert!(priv_auto.get("error").is_none(), "{priv_auto}");
    let priv_slug = priv_auto["slug"].as_str().unwrap();
    assert!(is_random_slug(priv_slug), "got {priv_slug}");
    assert!(!priv_slug.contains("secret"));

    // 2. shared で空文字 slug -> 同じく f-xxxxxx を自動採番
    let shared_auto = call(
        &ch,
        "CreateField",
        json!({
            "slug": "   ",
            "title": "Members Jam",
            "visibility": "shared"
        }),
    )
    .await;
    assert!(shared_auto.get("error").is_none(), "{shared_auto}");
    let shared_slug = shared_auto["slug"].as_str().unwrap();
    assert!(is_random_slug(shared_slug), "got {shared_slug}");
    assert_ne!(priv_slug, shared_slug);

    // 3. public で slug 省略（英数字タイトル）-> kebab-case 自動変換、2 回目の同名タイトルもサフィックスで衝突回避
    let pub1 = call(
        &ch,
        "CreateField",
        json!({
            "title": "Midnight Burst 2027!",
            "visibility": "public"
        }),
    )
    .await;
    assert!(pub1.get("error").is_none(), "{pub1}");
    assert_eq!(pub1["slug"], "midnight-burst-2027");
    assert_eq!(pub1["canonicalAddress"], "@alice~midnight-burst-2027");

    let pub2 = call(
        &ch,
        "CreateField",
        json!({
            "slug": null,
            "title": "Midnight Burst 2027!",
            "visibility": "public"
        }),
    )
    .await;
    assert!(pub2.get("error").is_none(), "{pub2}");
    let pub2_slug = pub2["slug"].as_str().unwrap();
    assert!(
        pub2_slug.starts_with("midnight-burst-2027-")
            && pub2_slug.len() == "midnight-burst-2027-".len() + 4,
        "duplicate public title gets 4-char suffix: {pub2_slug}"
    );

    // 4. public で日本語のみのタイトル -> 英数字候補が無いため f-xxxxxx にフォールバック
    let pub_ja = call(
        &ch,
        "CreateField",
        json!({
            "title": "日曜セッション",
            "visibility": "public"
        }),
    )
    .await;
    assert!(pub_ja.get("error").is_none(), "{pub_ja}");
    assert!(is_random_slug(pub_ja["slug"].as_str().unwrap()), "{pub_ja}");

    // 5. 明示指定時の先頭 `~` / `〜` 吸収（CreateField & UpdateField）と不正値の拒否
    let tilde_explicit = call(
        &ch,
        "CreateField",
        json!({
            "slug": "〜Party-Night",
            "title": "Party Night",
            "visibility": "public"
        }),
    )
    .await;
    assert!(tilde_explicit.get("error").is_none(), "{tilde_explicit}");
    assert_eq!(tilde_explicit["slug"], "party-night");

    let renamed = call(
        &ch,
        "UpdateField",
        json!({
            "field": tilde_explicit["fieldId"],
            "new_slug": "~party-after"
        }),
    )
    .await;
    assert!(renamed.get("error").is_none(), "{renamed}");
    assert_eq!(renamed["slug"], "party-after");

    for bad in ["-bad", "~-bad", "bad_slug"] {
        let rejected = call(
            &ch,
            "CreateField",
            json!({
                "slug": bad,
                "title": "Bad"
            }),
        )
        .await;
        assert!(
            rejected.get("error").is_some(),
            "must reject {bad}: {rejected}"
        );
    }
}
