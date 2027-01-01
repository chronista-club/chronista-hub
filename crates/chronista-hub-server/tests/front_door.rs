// mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開玄関 (Unison protocol 0.11.0): frontdoor チャネル、公開 Room、1 対 1 窓口、
// Follow、導出 Activity Stream の HTTP 投影口、migration 017。
mod common;

use std::{path::Path, sync::Arc, time::Duration};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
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
use unison::{ProtocolClient, ServerHandle, network::MessageType, network::channel::UnisonChannel};

const WAIT: Duration = Duration::from_secs(5);
const ANYCREATIVE: &str = "usr_vspVZdfCBo2YG3DN";
const CLUB: &str = "usr_chronistaclub0001";
const MAKO: &str = "usr_K8r5vy1usBGWuXd4";

fn jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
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
    router: axum::Router,
    server: ServerHandle,
}

async fn live(name: &str) -> Live {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    run_pending_migrations(&db, &migrations()).await.unwrap();
    let st = Storage::new(db.clone());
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
            product_tokens: ProductTokenStore::new(db.clone()),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        },
        hub,
    );
    Live {
        st,
        db,
        router,
        server,
    }
}

impl Live {
    async fn client(&self, user: Option<&str>) -> ProtocolClient {
        let client = ProtocolClient::insecure_localhost().unwrap();
        let addr = self.server.local_addr().to_string();
        match user {
            Some(u) => client
                .connect_with_credential(&addr, jwt(u).as_bytes())
                .await
                .unwrap(),
            None => client.connect(&addr).await.unwrap(),
        }
        client
    }

    /// handle を claim した人を作り、その usr_id を返す。
    async fn person(&self, sub: &str, handle: &str) -> String {
        let id = self.st.ensure_user(sub).await.unwrap().usr_id;
        self.st.claim_handle(&id, handle).await.unwrap();
        id
    }

    async fn http(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("x-app-token", t);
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
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn token(&self, app: &str, scopes: &[&str]) -> String {
        let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
        ProductTokenStore::new(self.db.clone())
            .issue(app, &scopes, None, None)
            .await
            .unwrap()
            .token
    }
}

async fn call(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    ch.request(method, &payload).await.unwrap()
}

async fn ok(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    let v = call(ch, method, payload).await;
    assert!(v.get("error").is_none(), "{method}: {v}");
    v
}

async fn err(ch: &UnisonChannel, method: &str, payload: Value) -> String {
    let v = call(ch, method, payload).await;
    v.get("error")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{method} must fail: {v}"))
        .to_string()
}

async fn next_event(ch: &UnisonChannel) -> (String, Value) {
    loop {
        let m = timeout(WAIT, ch.recv()).await.unwrap().unwrap();
        if m.msg_type == MessageType::Event {
            return (m.method.clone(), m.payload_as_value().unwrap());
        }
    }
}

#[tokio::test]
async fn migration_017_opens_the_two_front_doors() {
    let hub = live("fd_migration").await;
    let club = hub
        .st
        .get_user_by_handle("chronista-club")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(club.usr_id, CLUB);
    assert_eq!(club.account_type, "organization");
    let by_id = hub.st.get_user_by_id(CLUB).await.unwrap().unwrap();
    assert_eq!(by_id.handle.as_deref(), Some("chronista-club"));
    let record: Vec<Value> = hub
        .db
        .conn()
        .query("SELECT VALUE usr_id FROM type::record('user', 'usr_chronistaclub0001')")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(
        record,
        vec![json!(CLUB)],
        "record id is type::record('user', usr_id)"
    );
    let reserved: Vec<i64> = hub
        .db
        .conn()
        .query("SELECT VALUE count() FROM user WHERE account_type = 'reserved' GROUP ALL")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(reserved, vec![11], "chronista-club left the reserved list");
    let again = run_pending_migrations(&hub.db, &migrations())
        .await
        .unwrap();
    assert!(again.is_empty());

    let guest = hub.client(None).await;
    let fd = guest.open_channel("frontdoor").await.unwrap();
    for (handle, usr) in [("anycreative", ANYCREATIVE), ("chronista-club", CLUB)] {
        let v = ok(&fd, "GetFrontDoor", json!({"handle": handle})).await;
        assert_eq!(v["usrId"], usr, "{v}");
        assert_eq!(v["accountType"], "organization");
        assert_eq!(
            v["toggles"],
            json!({"allowFollow":true,"showPublicRooms":true,"allowDirectContact":true,
                   "showPresence":true,"showActivity":true})
        );
        assert!(
            v["presence"].is_array() && v["activity"]["items"].is_array(),
            "{v}"
        );
        assert!(v["publicRooms"].is_array());
        assert_eq!(v["followerCount"], 0);
        assert!(v["isFollowing"].is_null(), "guest has no follow state");
    }
    let any = ok(&fd, "GetFrontDoor", json!({"handle": "@AnyCreative"})).await;
    assert_eq!(any["activity"]["items"][0]["itemKey"], "ship-log");
    assert_eq!(any["activity"]["items"][0]["title"], "Weekly Ship Log");
    assert_eq!(any["publicRooms"][0]["roomId"], "rm_anycreativecenter");
    assert_eq!(any["publicRooms"][0]["slug"], "center");
    assert_eq!(any["publicRooms"][0]["isPublic"], true);
    assert!(
        err(&fd, "GetFrontDoor", json!({"handle":"chronista"}))
            .await
            .contains("not found"),
        "reserved names have no front door"
    );
    let rooms = guest.open_channel("rooms").await.unwrap();
    let center = ok(
        &rooms,
        "ResolveRoom",
        json!({"handle":"anycreative","slug":"center"}),
    )
    .await;
    assert_eq!(center["roomId"], "rm_anycreativecenter");
    assert_eq!(center["ownerHandle"], "anycreative");
}

#[tokio::test]
async fn migration_017_backfills_rooms_and_links_mako_as_club_owner() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", "fd_backfill")
        .await
        .unwrap();
    let before = tempdir_with_migrations_until("016");
    run_pending_migrations(&db, before.path()).await.unwrap();
    db.conn()
        .query("CREATE type::record('user', $id) CONTENT { usr_id: $id, handle: 'mako', account_type: 'user', creo_sub: 'mako-sub', locale: 'ja' }")
        .bind(("id", MAKO))
        .await
        .unwrap()
        .check()
        .unwrap();
    db.conn()
        .query("CREATE type::record('room', 'rm_before017') CONTENT { room_id: 'rm_before017', name: 'Before 017', created_by: $id }")
        .bind(("id", MAKO))
        .await
        .unwrap()
        .check()
        .unwrap();
    let st = Storage::new(db.clone());
    run_pending_migrations(&db, &migrations()).await.unwrap();
    let room = st.get_room("rm_before017").await.unwrap().unwrap();
    assert!(!room.is_public);
    assert_eq!(room.kind, "standard");
    assert!(room.slug.is_none());
    assert_eq!(
        st.membership_role(CLUB, MAKO).await.unwrap().as_deref(),
        Some("owner")
    );
    assert!(
        run_pending_migrations(&db, &migrations())
            .await
            .unwrap()
            .is_empty()
    );
}

struct TempMigrations(std::path::PathBuf);
impl TempMigrations {
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempMigrations {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tempdir_with_migrations_until(last: &str) -> TempMigrations {
    let dir = std::env::temp_dir().join(format!("hub-migrations-{}-{}", std::process::id(), last));
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(migrations()).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().into_string().unwrap();
        if name.ends_with(".surql") && name[..3] <= *last {
            std::fs::copy(e.path(), dir.join(&name)).unwrap();
        }
    }
    TempMigrations(dir)
}

#[tokio::test]
async fn front_door_shows_only_sections_the_owner_turned_on() {
    let hub = live("fd_toggles").await;
    hub.person("alice", "alice").await;
    hub.person("bob", "bob").await;
    let guest = hub.client(None).await;
    let gfd = guest.open_channel("frontdoor").await.unwrap();
    let v = ok(&gfd, "GetFrontDoor", json!({"handle":"alice"})).await;
    assert_eq!(
        v["toggles"],
        json!({"allowFollow":true,"showPublicRooms":true,"allowDirectContact":true,
               "showPresence":false,"showActivity":false}),
        "default is minimal"
    );
    assert!(v.get("presence").is_none(), "{v}");
    assert!(v.get("activity").is_none(), "{v}");
    assert!(
        err(
            &gfd,
            "GetFrontDoor",
            json!({"handle":"alice","activity_limit":0})
        )
        .await
        .contains("invalid"),
        "inputs are validated even when the section is off"
    );
    assert_eq!(v["publicRooms"], json!([]));
    assert!(v["bio"].is_null());
    assert_eq!(v["pinnedLinks"], json!([]));
    assert!(
        err(&gfd, "UpdateFrontDoor", json!({"handle":"alice","bio":"x"}))
            .await
            .contains("authentication")
    );

    let alice = hub.client(Some("alice")).await;
    let afd = alice.open_channel("frontdoor").await.unwrap();
    let updated = ok(
        &afd,
        "UpdateFrontDoor",
        json!({"handle":"alice","bio":"作り手です",
               "pinned_links":[{"label":"Discord","url":"https://discord.gg/chronista"}],
               "show_activity":true,"show_public_rooms":false}),
    )
    .await;
    assert_eq!(updated["bio"], "作り手です");
    assert_eq!(updated["toggles"]["showActivity"], true);
    let v = ok(&gfd, "GetFrontDoor", json!({"handle":"alice"})).await;
    assert_eq!(v["pinnedLinks"][0]["url"], "https://discord.gg/chronista");
    assert_eq!(v["activity"]["items"], json!([]));
    assert!(v.get("publicRooms").is_none(), "turned off: {v}");
    assert!(v.get("presence").is_none());
    // 未指定のフィールドは変えない。bio は null で消える
    let v = ok(
        &afd,
        "UpdateFrontDoor",
        json!({"handle":"alice","bio":null}),
    )
    .await;
    assert!(v["bio"].is_null());
    assert_eq!(v["pinnedLinks"][0]["label"], "Discord");
    assert_eq!(v["toggles"]["showActivity"], true);
    for bad in [
        json!({"handle":"alice","pinned_links":[{"label":"x","url":"http://insecure.example"}]}),
        json!({"handle":"alice","pinned_links":[{"label":"","url":"https://ok.example"}]}),
        json!({"handle":"alice","bio":"a".repeat(501)}),
        json!({"handle":"alice","pinned_links":(0..11).map(|i| json!({"label":format!("l{i}"),"url":"https://ok.example"})).collect::<Vec<_>>()}),
    ] {
        assert!(
            err(&afd, "UpdateFrontDoor", bad).await.contains("invalid"),
            "rejected"
        );
    }
    let bob = hub.client(Some("bob")).await;
    let bfd = bob.open_channel("frontdoor").await.unwrap();
    assert!(
        err(
            &bfd,
            "UpdateFrontDoor",
            json!({"handle":"alice","bio":"hijack"})
        )
        .await
        .contains("forbidden")
    );

    // 団体の玄関は owner / admin が変える。member は変えられない
    let arooms = alice.open_channel("rooms").await.unwrap();
    ok(&arooms, "CreateOrg", json!({"handle":"alice-co"})).await;
    ok(
        &arooms,
        "InviteOrgMember",
        json!({"handle":"alice-co","user":"@bob"}),
    )
    .await;
    let brooms = bob.open_channel("rooms").await.unwrap();
    ok(&brooms, "AcceptOrgInvite", json!({"handle":"alice-co"})).await;
    ok(
        &afd,
        "UpdateFrontDoor",
        json!({"handle":"alice-co","show_presence":true}),
    )
    .await;
    assert!(
        err(
            &bfd,
            "UpdateFrontDoor",
            json!({"handle":"alice-co","show_presence":false})
        )
        .await
        .contains("forbidden")
    );
    let v = ok(&gfd, "GetFrontDoor", json!({"handle":"alice-co"})).await;
    assert_eq!(v["presence"], json!([]));
}

#[tokio::test]
async fn follow_respects_the_owners_toggle_and_unfollow_always_works() {
    let hub = live("fd_follow").await;
    let alice_id = hub.person("alice", "alice").await;
    hub.person("bob", "bob").await;
    hub.person("carol", "carol").await;
    let guest = hub.client(None).await;
    let gfd = guest.open_channel("frontdoor").await.unwrap();
    assert!(
        err(&gfd, "Follow", json!({"handle":"alice"}))
            .await
            .contains("authentication")
    );
    let bob = hub.client(Some("bob")).await;
    let bfd = bob.open_channel("frontdoor").await.unwrap();
    let v = ok(&bfd, "Follow", json!({"handle":"@alice"})).await;
    assert_eq!(v, json!({"following":true,"followerCount":1}));
    let again = ok(&bfd, "Follow", json!({"handle":"alice"})).await;
    assert_eq!(again["followerCount"], 1, "idempotent");
    let door = ok(&bfd, "GetFrontDoor", json!({"handle":"alice"})).await;
    assert_eq!(door["isFollowing"], true);
    assert_eq!(door["followerCount"], 1);
    let list = ok(&bfd, "ListFollowing", json!({})).await;
    assert_eq!(list["following"][0]["usrId"], alice_id);
    assert_eq!(list["following"][0]["handle"], "alice");
    assert!(list["following"][0]["followedAt"].is_string());
    assert!(
        err(&bfd, "Follow", json!({"handle":"bob"}))
            .await
            .contains("invalid"),
        "self follow"
    );
    assert!(
        err(&bfd, "Follow", json!({"handle":"chronista"}))
            .await
            .contains("not found")
    );

    let alice = hub.client(Some("alice")).await;
    let afd = alice.open_channel("frontdoor").await.unwrap();
    ok(
        &afd,
        "UpdateFrontDoor",
        json!({"handle":"alice","allow_follow":false}),
    )
    .await;
    let carol = hub.client(Some("carol")).await;
    let cfd = carol.open_channel("frontdoor").await.unwrap();
    assert!(
        err(&cfd, "Follow", json!({"handle":"alice"}))
            .await
            .contains("forbidden")
    );
    let v = ok(&bfd, "Unfollow", json!({"handle":"alice"})).await;
    assert_eq!(v, json!({"following":false,"followerCount":0}));
    let v = ok(&bfd, "Unfollow", json!({"handle":"alice"})).await;
    assert_eq!(v["following"], false, "idempotent");
    assert_eq!(
        ok(&bfd, "ListFollowing", json!({})).await["following"],
        json!([])
    );
}

#[tokio::test]
async fn public_room_is_readable_by_guests_until_it_is_unpublished() {
    let hub = live("fd_public_room").await;
    hub.person("alice", "alice").await;
    hub.person("bob", "bob").await;
    hub.person("carol", "carol").await;
    let alice = hub.client(Some("alice")).await;
    let arooms = alice.open_channel("rooms").await.unwrap();
    let room = ok(
        &arooms,
        "CreateRoom",
        json!({"name":"Lounge","slug":"lounge","is_public":true}),
    )
    .await;
    let rid = room["roomId"].as_str().unwrap().to_string();
    assert_eq!(room["isPublic"], true);
    assert_eq!(room["kind"], "standard");
    assert!(
        err(&arooms, "CreateRoom", json!({"name":"Dup","slug":"lounge"}))
            .await
            .contains("conflict")
    );
    assert!(
        err(
            &arooms,
            "CreateRoom",
            json!({"name":"Bad","slug":"Bad Slug!"})
        )
        .await
        .contains("invalid")
    );
    let first = ok(
        &arooms,
        "SendMessage",
        json!({"room_id":rid,"body":"ようこそ"}),
    )
    .await;

    // Guest (未ログイン): 解決・履歴・購読はできる、投稿・参加はできない
    let guest = hub.client(None).await;
    let grooms = guest.open_channel("rooms").await.unwrap();
    let resolved = ok(
        &grooms,
        "ResolveRoom",
        json!({"handle":"alice","slug":"lounge"}),
    )
    .await;
    assert_eq!(resolved["roomId"], rid);
    let page = ok(&grooms, "ListMessages", json!({"room_id":rid})).await;
    assert_eq!(page["messages"][0]["msgId"], first["msgId"]);
    assert!(
        err(&grooms, "SendMessage", json!({"room_id":rid,"body":"spam"}))
            .await
            .contains("authentication")
    );
    assert!(
        err(&grooms, "JoinPublicRoom", json!({"room_id":rid}))
            .await
            .contains("authentication")
    );
    assert!(
        err(&grooms, "GetRoom", json!({"room_id":rid}))
            .await
            .contains("authentication"),
        "member list stays private"
    );
    let gsub = guest.open_channel("rooms").await.unwrap();
    let snap = ok(&gsub, "SubscribeRoom", json!({"room_id":rid,"after_seq":0})).await;
    assert_eq!(snap["event"], "snapshot");
    assert_eq!(snap["messages"].as_array().unwrap().len(), 1);

    // 非メンバー carol も読める (購読)
    let carol = hub.client(Some("carol")).await;
    let csub = carol.open_channel("rooms").await.unwrap();
    ok(&csub, "SubscribeRoom", json!({"room_id":rid})).await;

    // bob は招待なしで参加して投稿できる
    let bob = hub.client(Some("bob")).await;
    let brooms = bob.open_channel("rooms").await.unwrap();
    assert!(
        err(
            &brooms,
            "SendMessage",
            json!({"room_id":rid,"body":"before join"})
        )
        .await
        .contains("forbidden")
    );
    let joined = ok(
        &brooms,
        "JoinPublicRoom",
        json!({"handle":"@alice","slug":"lounge"}),
    )
    .await;
    assert_eq!(joined["roomId"], rid);
    ok(&brooms, "JoinPublicRoom", json!({"room_id":rid})).await;
    let hello = ok(
        &brooms,
        "SendMessage",
        json!({"room_id":rid,"body":"こんにちは"}),
    )
    .await;
    let (name, data) = next_event(&gsub).await;
    assert_eq!(
        (name.as_str(), &data["msgId"]),
        ("message", &hello["msgId"])
    );
    let bsub = bob.open_channel("rooms").await.unwrap();
    ok(&bsub, "SubscribeRoom", json!({"room_id":rid})).await;
    assert!(
        err(
            &brooms,
            "UpdateRoom",
            json!({"room_id":rid,"is_public":false})
        )
        .await
        .contains("forbidden"),
        "only managers"
    );

    // 非公開へ: Guest と非メンバーの購読は即 revoked、メンバーは続く
    let updated = ok(
        &arooms,
        "UpdateRoom",
        json!({"room_id":rid,"is_public":false}),
    )
    .await;
    assert_eq!(updated["isPublic"], false);
    let (name, data) = next_event(&gsub).await;
    assert_eq!(
        (name.as_str(), &data["roomId"]),
        ("revoked", &json!(rid)),
        "{data}"
    );
    // carol の stream には公開中に届いた hello が先に積まれている。その次が revoked
    let (name, data) = next_event(&csub).await;
    assert_eq!(
        (name.as_str(), &data["msgId"]),
        ("message", &hello["msgId"])
    );
    let (name, _) = next_event(&csub).await;
    assert_eq!(name, "revoked");
    let after = ok(&arooms, "SendMessage", json!({"room_id":rid,"body":"内輪"})).await;
    let (name, data) = next_event(&bsub).await;
    assert_eq!(
        (name.as_str(), &data["msgId"]),
        ("message", &after["msgId"])
    );
    let grooms2 = guest.open_channel("rooms").await.unwrap();
    assert!(
        err(
            &grooms2,
            "ResolveRoom",
            json!({"handle":"alice","slug":"lounge"})
        )
        .await
        .contains("not found")
    );
    assert!(
        err(&grooms2, "ListMessages", json!({"room_id":rid}))
            .await
            .contains("forbidden")
    );
    let crooms = carol.open_channel("rooms").await.unwrap();
    assert!(
        err(&crooms, "JoinPublicRoom", json!({"room_id":rid}))
            .await
            .contains("not found")
    );
    // slug の付け替え・名前の変更
    let renamed = ok(
        &arooms,
        "UpdateRoom",
        json!({"room_id":rid,"name":"Back room","slug":null}),
    )
    .await;
    assert_eq!(renamed["name"], "Back room");
    assert!(renamed["slug"].is_null());
}

#[tokio::test]
async fn direct_contact_is_private_to_its_parties() {
    let hub = live("fd_direct").await;
    hub.person("alice", "alice").await;
    hub.person("bob", "bob").await;
    hub.person("carol", "carol").await;
    let bob = hub.client(Some("bob")).await;
    let bfd = bob.open_channel("frontdoor").await.unwrap();
    let room = ok(&bfd, "OpenDirectContact", json!({"handle":"alice"})).await;
    let rid = room["roomId"].as_str().unwrap().to_string();
    assert_eq!(room["kind"], "direct");
    assert_eq!(room["isPublic"], false);
    let again = ok(&bfd, "OpenDirectContact", json!({"handle":"@alice"})).await;
    assert_eq!(again["roomId"], rid, "one window per pair");
    assert!(
        err(&bfd, "OpenDirectContact", json!({"handle":"bob"}))
            .await
            .contains("invalid")
    );
    let guest = hub.client(None).await;
    let gfd = guest.open_channel("frontdoor").await.unwrap();
    assert!(
        err(&gfd, "OpenDirectContact", json!({"handle":"alice"}))
            .await
            .contains("authentication")
    );

    let brooms = bob.open_channel("rooms").await.unwrap();
    ok(
        &brooms,
        "SendMessage",
        json!({"room_id":rid,"body":"相談です"}),
    )
    .await;
    let alice = hub.client(Some("alice")).await;
    let arooms = alice.open_channel("rooms").await.unwrap();
    let page = ok(&arooms, "ListMessages", json!({"room_id":rid})).await;
    assert_eq!(page["messages"][0]["body"], "相談です");
    ok(
        &arooms,
        "SendMessage",
        json!({"room_id":rid,"body":"どうぞ"}),
    )
    .await;
    assert!(
        err(
            &arooms,
            "UpdateRoom",
            json!({"room_id":rid,"is_public":true})
        )
        .await
        .contains("invalid"),
        "a direct room never goes public"
    );
    assert!(
        err(
            &arooms,
            "UpdateRoom",
            json!({"room_id":rid,"slug":"window"})
        )
        .await
        .contains("invalid"),
        "a direct room is not addressable by @handle#slug"
    );
    assert!(
        err(
            &arooms,
            "InviteRoomMember",
            json!({"room_id":rid,"user":"@carol"})
        )
        .await
        .contains("forbidden"),
        "no third party can be invited"
    );
    let carol = hub.client(Some("carol")).await;
    let crooms = carol.open_channel("rooms").await.unwrap();
    for (method, payload) in [
        ("ListMessages", json!({"room_id":rid})),
        ("GetRoom", json!({"room_id":rid})),
        ("SendMessage", json!({"room_id":rid,"body":"割り込み"})),
        ("JoinPublicRoom", json!({"room_id":rid})),
    ] {
        let e = err(&crooms, method, payload).await;
        assert!(
            e.contains("forbidden") || e.contains("not found"),
            "{method}: {e}"
        );
    }
    let grooms = guest.open_channel("rooms").await.unwrap();
    assert!(
        err(&grooms, "ListMessages", json!({"room_id":rid}))
            .await
            .contains("forbidden")
    );

    // 扉を閉じると新規は開けない。既存の窓口はそのまま
    let afd = alice.open_channel("frontdoor").await.unwrap();
    ok(
        &afd,
        "UpdateFrontDoor",
        json!({"handle":"alice","allow_direct_contact":false}),
    )
    .await;
    let cfd = carol.open_channel("frontdoor").await.unwrap();
    assert!(
        err(&cfd, "OpenDirectContact", json!({"handle":"alice"}))
            .await
            .contains("forbidden")
    );
    ok(
        &brooms,
        "SendMessage",
        json!({"room_id":rid,"body":"まだ話せる"}),
    )
    .await;
    assert!(
        err(&bfd, "OpenDirectContact", json!({"handle":"alice"}))
            .await
            .contains("forbidden"),
        "re-opening also needs the door open"
    );

    // 団体宛て: 開いた人と団体の active メンバーだけ
    ok(&arooms, "CreateOrg", json!({"handle":"alice-co"})).await;
    let org_room = ok(&cfd, "OpenDirectContact", json!({"handle":"alice-co"})).await;
    let orid = org_room["roomId"].as_str().unwrap();
    assert!(org_room["orgUser"].is_string());
    ok(
        &crooms,
        "SendMessage",
        json!({"room_id":orid,"body":"団体さんへ"}),
    )
    .await;
    let page = ok(&arooms, "ListMessages", json!({"room_id":orid})).await;
    assert_eq!(page["messages"][0]["body"], "団体さんへ");
    assert!(
        err(&brooms, "ListMessages", json!({"room_id":orid}))
            .await
            .contains("forbidden")
    );
}

#[tokio::test]
async fn apps_project_activity_items_onto_the_front_door() {
    let hub = live("fd_activity").await;
    let mito = hub.person("mito-sub", "mito").await;
    let token = hub.token("creo-memories", &["register_publication"]).await;
    let item = json!({
        "actorSub": "mito-sub",
        "title": "S2 を出荷",
        "summary": "公開玄関の核",
        "kind": "memory",
        "url": "https://app.creo-memories.in/r/mem_x",
        "publishedAt": "2026-12-14T09:00:00Z"
    });
    let (status, v) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-ship",
            Some(&token),
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{v}");
    hub.st
        .add_member(ANYCREATIVE, &mito, "member")
        .await
        .unwrap();
    let (status, v) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-ship",
            Some(&token),
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    assert_eq!(v["itemKey"], "s2-ship");
    assert_eq!(v["appId"], "creo-memories");
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-ship",
            Some(&token),
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "idempotent upsert");
    let mut bad = item.clone();
    bad["url"] = json!("https://evil.example/x");
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-other",
            Some(&token),
            Some(bad),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/BadKey",
            Some(&token),
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let resource_token = hub.token("creo-memories", &["register_resource"]).await;
    let mut second = item.clone();
    second["title"] = json!("second");
    second["publishedAt"] = json!("2026-12-15T00:00:00Z");
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-second",
            Some(&resource_token),
            Some(second),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "register_resource also projects"
    );
    let none = hub.token("creo-memories", &["events.write"]).await;
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-x",
            Some(&none),
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = hub
        .http(
            "PUT",
            "/v1/activities/@anycreative/s2-x",
            None,
            Some(item.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let guest = hub.client(None).await;
    let fd = guest.open_channel("frontdoor").await.unwrap();
    let v = ok(
        &fd,
        "GetFrontDoor",
        json!({"handle":"anycreative","activity_limit":2}),
    )
    .await;
    let keys: Vec<_> = v["activity"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["itemKey"].clone())
        .collect();
    assert_eq!(
        keys,
        vec![json!("s2-second"), json!("s2-ship")],
        "newest first"
    );
    let cursor = v["activity"]["nextCursor"].as_str().unwrap().to_string();
    let rest = ok(
        &fd,
        "GetFrontDoor",
        json!({"handle":"anycreative","activity_limit":2,"activity_cursor":cursor}),
    )
    .await;
    assert_eq!(rest["activity"]["items"][0]["itemKey"], "ship-log");
    assert!(rest["activity"]["nextCursor"].is_null());

    let other = hub.token("other-app", &["register_publication"]).await;
    let (status, _) = hub
        .http(
            "DELETE",
            "/v1/activities/@anycreative/s2-ship?actorSub=mito-sub",
            Some(&other),
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "only the registering app may delete"
    );
    let (status, _) = hub
        .http(
            "DELETE",
            "/v1/activities/@anycreative/s2-ship?actorSub=mito-sub",
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = hub
        .http(
            "DELETE",
            "/v1/activities/@anycreative/s2-ship?actorSub=mito-sub",
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn concurrent_front_door_updates_keep_both_changes() {
    use chronista_hub_server::storage::FrontSettingsPatch;
    let hub = live("fd_concurrent").await;
    let alice = hub.person("alice", "alice").await;
    let bob = hub.person("bob", "bob").await;
    let rooms = hub
        .client(Some("alice"))
        .await
        .open_channel("rooms")
        .await
        .unwrap();
    let org = ok(&rooms, "CreateOrg", json!({"handle":"alice-co"})).await;
    let org_id = org["usrId"].as_str().unwrap().to_string();
    hub.st.add_member(&org_id, &bob, "admin").await.unwrap();
    let target = hub.st.get_user_by_id(&org_id).await.unwrap().unwrap();
    for round in 0..5 {
        let on = round % 2 == 0;
        let (a, b) = tokio::join!(
            hub.st.update_front_settings(
                &alice,
                &target,
                FrontSettingsPatch {
                    show_activity: Some(on),
                    ..Default::default()
                }
            ),
            hub.st.update_front_settings(
                &bob,
                &target,
                FrontSettingsPatch {
                    allow_follow: Some(!on),
                    ..Default::default()
                }
            ),
        );
        a.unwrap();
        b.unwrap();
        let s = hub.st.front_settings(&org_id).await.unwrap();
        assert_eq!(
            (s.show_activity, s.allow_follow),
            (on, !on),
            "round {round}: neither patch is lost"
        );
    }
}

#[tokio::test]
async fn removed_people_stay_out_and_only_org_managers_publish() {
    let hub = live("fd_bans").await;
    hub.person("alice", "alice").await;
    hub.person("bob", "bob").await;
    hub.person("carol", "carol").await;
    let alice = hub.client(Some("alice")).await;
    let arooms = alice.open_channel("rooms").await.unwrap();
    let bob = hub.client(Some("bob")).await;
    let brooms = bob.open_channel("rooms").await.unwrap();

    // 公開 Room: 管理者に外された人は自由参加で戻れない。本人の退出なら戻れる。招待 → 承認で解除
    let room = ok(
        &arooms,
        "CreateRoom",
        json!({"name":"Open","slug":"open","is_public":true}),
    )
    .await;
    let rid = room["roomId"].as_str().unwrap().to_string();
    ok(&brooms, "JoinPublicRoom", json!({"room_id":rid})).await;
    ok(
        &brooms,
        "RemoveRoomMember",
        json!({"room_id":rid,"user":"me"}),
    )
    .await;
    ok(&brooms, "JoinPublicRoom", json!({"room_id":rid})).await;
    ok(
        &arooms,
        "RemoveRoomMember",
        json!({"room_id":rid,"user":"@bob"}),
    )
    .await;
    assert!(
        err(&brooms, "JoinPublicRoom", json!({"room_id":rid}))
            .await
            .contains("forbidden"),
        "a removed member cannot self-join back"
    );
    assert!(
        err(
            &brooms,
            "SendMessage",
            json!({"room_id":rid,"body":"back?"})
        )
        .await
        .contains("forbidden")
    );
    let crooms = hub
        .client(Some("carol"))
        .await
        .open_channel("rooms")
        .await
        .unwrap();
    ok(&crooms, "JoinPublicRoom", json!({"room_id":rid})).await;
    assert!(
        err(
            &crooms,
            "InviteRoomMember",
            json!({"room_id":rid,"user":"@bob"})
        )
        .await
        .contains("forbidden"),
        "only managers can call a removed member back"
    );
    ok(
        &arooms,
        "InviteRoomMember",
        json!({"room_id":rid,"user":"@bob"}),
    )
    .await;
    ok(&brooms, "AcceptRoomInvite", json!({"room_id":rid})).await;
    ok(
        &brooms,
        "SendMessage",
        json!({"room_id":rid,"body":"ただいま"}),
    )
    .await;
    ok(
        &brooms,
        "RemoveRoomMember",
        json!({"room_id":rid,"user":"me"}),
    )
    .await;
    ok(&brooms, "JoinPublicRoom", json!({"room_id":rid})).await;

    // 1 対 1 窓口: 相手に外された人は扉が開いていても開き直せない
    let bfd = bob.open_channel("frontdoor").await.unwrap();
    let window = ok(&bfd, "OpenDirectContact", json!({"handle":"alice"})).await;
    let wid = window["roomId"].as_str().unwrap();
    ok(
        &arooms,
        "RemoveRoomMember",
        json!({"room_id":wid,"user":"@bob"}),
    )
    .await;
    assert!(
        err(&bfd, "OpenDirectContact", json!({"handle":"alice"}))
            .await
            .contains("forbidden")
    );
    assert!(
        err(&brooms, "ListMessages", json!({"room_id":wid}))
            .await
            .contains("forbidden")
    );

    // 団体名義の公開・slug は団体の owner/admin だけ
    ok(&arooms, "CreateOrg", json!({"handle":"alice-co"})).await;
    ok(
        &arooms,
        "InviteOrgMember",
        json!({"handle":"alice-co","user":"@carol"}),
    )
    .await;
    ok(&crooms, "AcceptOrgInvite", json!({"handle":"alice-co"})).await;
    for payload in [
        json!({"name":"Front","org":"alice-co","is_public":true}),
        json!({"name":"Front","org":"alice-co","slug":"front"}),
    ] {
        assert!(
            err(&crooms, "CreateRoom", payload)
                .await
                .contains("forbidden"),
            "plain org members cannot speak for the org"
        );
    }
    let inner = ok(
        &crooms,
        "CreateRoom",
        json!({"name":"Inner","org":"alice-co"}),
    )
    .await;
    let iid = inner["roomId"].as_str().unwrap();
    assert!(
        err(
            &crooms,
            "UpdateRoom",
            json!({"room_id":iid,"is_public":true})
        )
        .await
        .contains("forbidden"),
        "room ownership alone does not publish an org room"
    );
    ok(
        &crooms,
        "UpdateRoom",
        json!({"room_id":iid,"name":"Inner circle"}),
    )
    .await;
    ok(
        &arooms,
        "UpdateRoom",
        json!({"room_id":iid,"is_public":true,"slug":"inner"}),
    )
    .await;
    ok(
        &arooms,
        "CreateRoom",
        json!({"name":"Hall","org":"alice-co","slug":"hall","is_public":true}),
    )
    .await;
}
