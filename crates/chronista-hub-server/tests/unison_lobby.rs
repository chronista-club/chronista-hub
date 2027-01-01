// mem_1ChrGL9eBVKgCicPsq64Lx — Unison protocol 0.10.0: account チャネルと rooms 管理 RPC（HTTP と対称）。
mod common;

use std::{path::Path, sync::Arc, time::Duration};

use base64::Engine;
use chronista_hub_server::{
    auth::StubVerifier, config::UnisonCert, db::run_pending_migrations, presence::PresenceHub,
    storage::Storage, unison_server::spawn_unison_with_presence,
};
use serde_json::{Value, json};
use unison::{ProtocolClient, ServerHandle, network::channel::UnisonChannel};

const WAIT: Duration = Duration::from_secs(5);

fn jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

struct Live {
    st: Storage,
    server: ServerHandle,
}

async fn live(name: &str) -> Live {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await
    .unwrap();
    let st = Storage::new(db);
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        PresenceHub::default(),
    )
    .await
    .unwrap();
    Live { st, server }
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

#[tokio::test]
async fn account_channel_reads_and_claims_initial_handle_only_once() {
    let hub = live("unison_account").await;

    let anon = hub.client(None).await;
    let anon_account = anon.open_channel("account").await.unwrap();
    assert!(
        err(&anon_account, "GetMe", json!({}))
            .await
            .contains("authentication")
    );

    let alice = hub.client(Some("alice")).await;
    let account = alice.open_channel("account").await.unwrap();
    let me = ok(&account, "GetMe", json!({})).await;
    assert!(me["usrId"].as_str().unwrap().starts_with("usr_"), "{me}");
    assert_eq!(me["handle"], Value::Null);
    assert_eq!(me["creoSub"], "alice");
    for key in [
        "displayName",
        "canonicalPath",
        "handleChangedAt",
        "reservedHandle",
    ] {
        assert!(me.get(key).is_some(), "MeProfile lacks {key}: {me}");
    }

    let named = ok(
        &account,
        "UpdateDisplayName",
        json!({ "display_name": "  Alice  " }),
    )
    .await;
    assert_eq!(named["displayName"], "Alice");
    let cleared = ok(
        &account,
        "UpdateDisplayName",
        json!({ "display_name": "   " }),
    )
    .await;
    assert_eq!(cleared["displayName"], Value::Null);
    let long = "あ".repeat(81);
    err(
        &account,
        "UpdateDisplayName",
        json!({ "display_name": long }),
    )
    .await;
    let exact = "あ".repeat(80);
    let fits = ok(
        &account,
        "UpdateDisplayName",
        json!({ "display_name": exact }),
    )
    .await;
    assert_eq!(fits["displayName"], "あ".repeat(80));
    let nulled = ok(
        &account,
        "UpdateDisplayName",
        json!({ "display_name": null }),
    )
    .await;
    assert_eq!(nulled["displayName"], Value::Null);

    err(
        &account,
        "ClaimInitialHandle",
        json!({ "handle": "Not OK!" }),
    )
    .await;
    err(&account, "ClaimInitialHandle", json!({})).await;
    err(&account, "GetMe", json!({ "unexpected": 1 })).await;

    let bob_id = hub.st.ensure_user("bob").await.unwrap().usr_id;
    hub.st.claim_handle(&bob_id, "taken").await.unwrap();
    err(&account, "ClaimInitialHandle", json!({ "handle": "taken" })).await;

    let claimed = ok(&account, "ClaimInitialHandle", json!({ "handle": "alice" })).await;
    assert_eq!(claimed["handle"], "alice");
    assert_eq!(claimed["canonicalPath"], "/@alice");
    let again = ok(&account, "ClaimInitialHandle", json!({ "handle": "alice" })).await;
    assert_eq!(
        again["handle"], "alice",
        "same handle is an idempotent no-op"
    );
    let rename = err(
        &account,
        "ClaimInitialHandle",
        json!({ "handle": "alice2" }),
    )
    .await;
    assert_eq!(rename, "handle already set; use /settings to rename");
    let me = ok(&account, "GetMe", json!({})).await;
    assert_eq!(me["handle"], "alice");
    assert_eq!(me["reservedHandle"], Value::Null, "no rename happened");

    hub.server.shutdown().await.unwrap();
}

#[tokio::test]
async fn rooms_channel_manages_orgs_rooms_and_machines_symmetrically_with_http() {
    let hub = live("unison_rooms_admin").await;
    let alice = hub.client(Some("alice")).await;
    let bob = hub.client(Some("bob")).await;
    let carol = hub.client(Some("carol")).await;
    let a = alice.open_channel("rooms").await.unwrap();
    let b = bob.open_channel("rooms").await.unwrap();
    let c = carol.open_channel("rooms").await.unwrap();

    // Organization creation requires a personal handle; claim it over Unison too.
    let forbidden = err(&a, "CreateOrg", json!({ "handle": "studio" })).await;
    assert_eq!(forbidden, "forbidden");
    for (client, handle) in [(&alice, "alice"), (&bob, "bob"), (&carol, "carol")] {
        let account = client.open_channel("account").await.unwrap();
        ok(&account, "ClaimInitialHandle", json!({ "handle": handle })).await;
    }
    err(
        &a,
        "CreateOrg",
        json!({ "handle": "studio", "display_name": "x".repeat(101) }),
    )
    .await;
    let org = ok(
        &a,
        "CreateOrg",
        json!({ "handle": "studio", "display_name": "Studio" }),
    )
    .await;
    assert_eq!(org["handle"], "studio");
    assert_eq!(org["role"], "owner");
    assert_eq!(org["accountType"], "organization");
    assert_eq!(
        err(&b, "CreateOrg", json!({ "handle": "studio" })).await,
        "conflict"
    );

    let invited = ok(
        &a,
        "InviteOrgMember",
        json!({ "handle": "studio", "user": "@bob" }),
    )
    .await;
    let bob_id = hub.st.ensure_user("bob").await.unwrap().usr_id;
    assert_eq!(invited, json!({ "inviteeUser": bob_id }));
    ok(
        &a,
        "InviteOrgMember",
        json!({ "handle": "studio", "user": "@carol", "role": "admin" }),
    )
    .await;
    let bob_orgs = ok(&b, "ListOrgs", json!({})).await;
    assert_eq!(bob_orgs["orgs"], json!([]));
    assert_eq!(bob_orgs["invites"].as_array().unwrap().len(), 1);
    assert_eq!(bob_orgs["invites"][0]["role"], "member");
    assert_eq!(
        err(&b, "GetOrg", json!({ "handle": "studio" })).await,
        "forbidden"
    );
    assert_eq!(
        ok(&b, "AcceptOrgInvite", json!({ "handle": "studio" })).await,
        json!({ "accepted": true })
    );
    let as_member = ok(&b, "GetOrg", json!({ "handle": "studio" })).await;
    assert_eq!(as_member["role"], "member");
    assert_eq!(as_member["members"].as_array().unwrap().len(), 2);
    assert_eq!(as_member["invites"], json!([]), "members never see invites");
    let as_owner = ok(&a, "GetOrg", json!({ "handle": "studio" })).await;
    assert_eq!(as_owner["invites"].as_array().unwrap().len(), 1);
    assert_eq!(
        err(
            &b,
            "CancelOrgInvite",
            json!({ "handle": "studio", "user": "@carol" })
        )
        .await,
        "forbidden"
    );
    assert_eq!(
        ok(
            &a,
            "CancelOrgInvite",
            json!({ "handle": "studio", "user": "@carol" })
        )
        .await,
        json!({ "cancelled": true })
    );
    assert_eq!(ok(&c, "ListOrgs", json!({})).await["invites"], json!([]));
    let listed = ok(&a, "ListOrgs", json!({})).await;
    assert_eq!(listed["orgs"][0]["handle"], "studio");

    // Rooms: org room visible to org members, independent room by invitation.
    err(&a, "CreateRoom", json!({ "name": "   " })).await;
    let room = ok(
        &a,
        "CreateRoom",
        json!({ "name": " Lobby ", "org": "studio" }),
    )
    .await;
    assert_eq!(room["name"], "Lobby");
    let room_id = room["roomId"].as_str().unwrap().to_string();
    let rooms = ok(&b, "ListRooms", json!({})).await;
    assert_eq!(rooms["rooms"][0]["roomId"], room_id.as_str());
    let detail = ok(&b, "GetRoom", json!({ "room_id": room_id })).await;
    assert_eq!(detail["roomId"], room_id.as_str());
    assert_eq!(detail["orgUser"], org["usrId"]);
    assert!(detail["members"].is_array() && detail["invites"].is_array());
    assert_eq!(detail["machines"], json!([]));
    assert_eq!(
        err(&c, "GetRoom", json!({ "room_id": room_id })).await,
        "forbidden"
    );

    let solo = ok(&a, "CreateRoom", json!({ "name": "Solo" })).await;
    let solo_id = solo["roomId"].as_str().unwrap().to_string();
    let carol_id = hub.st.ensure_user("carol").await.unwrap().usr_id;
    assert_eq!(
        ok(
            &a,
            "InviteRoomMember",
            json!({ "room_id": solo_id, "user": "@carol" })
        )
        .await,
        json!({ "inviteeUser": carol_id })
    );
    assert_eq!(
        ok(&c, "ListRooms", json!({})).await["invites"][0]["roomId"],
        solo_id.as_str()
    );
    assert_eq!(
        ok(
            &a,
            "CancelRoomInvite",
            json!({ "room_id": solo_id, "user": carol_id })
        )
        .await,
        json!({ "cancelled": true })
    );
    assert_eq!(
        err(&c, "AcceptRoomInvite", json!({ "room_id": solo_id })).await,
        "not found"
    );
    ok(
        &a,
        "InviteRoomMember",
        json!({ "room_id": solo_id, "user": "@carol" }),
    )
    .await;
    assert_eq!(
        ok(&c, "AcceptRoomInvite", json!({ "room_id": solo_id })).await,
        json!({ "accepted": true })
    );

    // Live revocation proves the membership generation is bumped by Unison removal.
    let subscription = carol.open_channel("rooms").await.unwrap();
    let snapshot = ok(
        &subscription,
        "SubscribeRoom",
        json!({ "room_id": solo_id, "after_seq": 0 }),
    )
    .await;
    assert_eq!(snapshot["event"], "snapshot");
    assert_eq!(
        ok(
            &a,
            "RemoveRoomMember",
            json!({ "room_id": solo_id, "user": "@carol" })
        )
        .await,
        json!({ "removed": true })
    );
    let revoked = tokio::time::timeout(WAIT, subscription.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(revoked.method, "revoked");
    assert_eq!(
        err(&c, "GetRoom", json!({ "room_id": solo_id })).await,
        "forbidden"
    );

    // Machines: the owner of a verified node enrolls it; leaving the Org evicts personal machines (SEC-1).
    let nodes = bob.open_channel("nodes").await.unwrap();
    ok(
        &nodes,
        "Register",
        json!({ "node_id": "nd_bob_lobby", "handle": "bob-lobby" }),
    )
    .await;
    err(
        &b,
        "AddMachine",
        json!({ "room_id": room_id, "node_id": "bad id" }),
    )
    .await;
    assert_eq!(
        err(
            &c,
            "AddMachine",
            json!({ "room_id": room_id, "node_id": "nd_bob_lobby" })
        )
        .await,
        "forbidden"
    );
    assert_eq!(
        ok(
            &b,
            "AddMachine",
            json!({ "room_id": room_id, "node_id": "nd_bob_lobby" })
        )
        .await,
        json!({ "nodeId": "nd_bob_lobby" })
    );
    assert_eq!(
        ok(&a, "GetRoom", json!({ "room_id": room_id })).await["machines"],
        json!(["nd_bob_lobby"])
    );
    assert_eq!(
        ok(&b, "GetRoom", json!({ "room_id": room_id })).await["machines"],
        json!(["nd_bob_lobby"])
    );
    assert_eq!(
        ok(
            &a,
            "RemoveMachine",
            json!({ "room_id": room_id, "node_id": "nd_bob_lobby" })
        )
        .await,
        json!({ "removed": true })
    );
    assert_eq!(
        ok(&a, "GetRoom", json!({ "room_id": room_id })).await["machines"],
        json!([])
    );
    assert_eq!(
        ok(
            &b,
            "AddMachine",
            json!({ "room_id": room_id, "node_id": "nd_bob_lobby" })
        )
        .await,
        json!({ "nodeId": "nd_bob_lobby" })
    );
    assert_eq!(
        ok(
            &b,
            "RemoveOrgMember",
            json!({ "handle": "studio", "user": "me" })
        )
        .await,
        json!({ "removed": true })
    );
    assert_eq!(
        err(&b, "GetRoom", json!({ "room_id": room_id })).await,
        "forbidden"
    );
    assert_eq!(
        ok(&a, "GetRoom", json!({ "room_id": room_id })).await["machines"],
        json!([])
    );

    // Strict payloads and authentication on the rooms channel.
    err(&a, "CreateRoom", json!({ "name": "x", "bogus": true })).await;
    err(&a, "NoSuchMethod", json!({})).await;
    let anon = hub.client(None).await;
    let anon_rooms = anon.open_channel("rooms").await.unwrap();
    err(&anon_rooms, "ListOrgs", json!({})).await;

    hub.server.shutdown().await.unwrap();
}
