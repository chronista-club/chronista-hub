// mem_1Ci23Fpwx2Mv5W1ZM6PRsH — Unison protocol 0.12.0: Web `/settings` を Unison だけで賄うための account 追加。
// ChangeHandle（改名: 30 日クールダウン・100 日取り置き、HTTP `PUT /v1/me/handle` と同じ規則）と ListPublishers（名義と公開 URL）。
mod common;

use std::{path::Path, sync::Arc};

use base64::Engine;
use chronista_hub_server::{
    auth::StubVerifier, config::UnisonCert, db::run_pending_migrations, presence::PresenceHub,
    storage::Storage, unison_server::spawn_unison_with_presence,
};
use serde_json::{Value, json};
use unison::{ProtocolClient, ServerHandle, network::channel::UnisonChannel};

const ANYCREATIVE: &str = "usr_vspVZdfCBo2YG3DN";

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
    async fn account(&self, user: Option<&str>) -> (ProtocolClient, UnisonChannel) {
        let client = ProtocolClient::insecure_localhost().unwrap();
        let addr = self.server.local_addr().to_string();
        match user {
            Some(u) => client
                .connect_with_credential(&addr, jwt(u).as_bytes())
                .await
                .unwrap(),
            None => client.connect(&addr).await.unwrap(),
        }
        let ch = client.open_channel("account").await.unwrap();
        (client, ch)
    }
}

async fn call(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    ch.request(method, &payload).await.unwrap()
}

#[tokio::test]
async fn change_handle_claims_renames_and_then_cools_down() {
    let hub = live("acct_change").await;
    let (_g, guest) = hub.account(None).await;
    assert_eq!(
        call(&guest, "ChangeHandle", json!({ "handle": "x" })).await["error"],
        "user authentication required"
    );

    let (_c, me) = hub.account(Some("alice")).await;
    let bad = call(&me, "ChangeHandle", json!({ "handle": "Not OK!" })).await;
    assert_eq!(bad["error"], "handle must match ^[a-z0-9][a-z0-9-]{0,30}$");

    // handle が無ければ初回 claim と同じ。
    let first = call(&me, "ChangeHandle", json!({ "handle": "Alice" })).await;
    assert_eq!(first["handle"], "alice", "{first}");
    assert_eq!(first["reservedHandle"], Value::Null);
    // 同じ handle の再送は no-op。
    let same = call(&me, "ChangeHandle", json!({ "handle": "alice" })).await;
    assert_eq!(same["handle"], "alice");

    let bob = hub.st.ensure_user("bob").await.unwrap().usr_id;
    hub.st.claim_handle(&bob, "taken").await.unwrap();
    let taken = call(&me, "ChangeHandle", json!({ "handle": "taken" })).await;
    assert_eq!(taken["error"], "handle is taken or reserved");

    let renamed = call(&me, "ChangeHandle", json!({ "handle": "alice-2" })).await;
    assert_eq!(renamed["handle"], "alice-2", "{renamed}");
    assert_eq!(renamed["reservedHandle"]["handle"], "alice");
    assert!(renamed["handleChangedAt"].is_string());

    let cooling = call(&me, "ChangeHandle", json!({ "handle": "alice-3" })).await;
    assert_eq!(cooling["reason"], "cooldown", "{cooling}");
    assert!(cooling["until"].is_string(), "{cooling}");
    assert!(cooling["error"].is_string());
    hub.server.shutdown().await.unwrap();
}

#[tokio::test]
async fn list_publishers_names_self_and_orgs_with_roles_and_publications() {
    let hub = live("acct_publishers").await;
    let (_c, me) = hub.account(Some("mito")).await;
    let none = call(&me, "ListPublishers", json!({})).await;
    assert_eq!(none["publishers"], json!([]), "no handle yet: {none}");

    call(&me, "ClaimInitialHandle", json!({ "handle": "mito" })).await;
    let mito = hub.st.ensure_user("mito").await.unwrap().usr_id;
    hub.st
        .add_member(ANYCREATIVE, &mito, "admin")
        .await
        .unwrap();

    let v = call(&me, "ListPublishers", json!({})).await;
    let list = v["publishers"].as_array().unwrap();
    assert_eq!(list[0]["handle"], "mito", "{v}");
    assert_eq!(list[0]["role"], Value::Null);
    assert!(list[0]["publications"].is_array());
    let org = list
        .iter()
        .find(|p| p["handle"] == "anycreative")
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(org["role"], "admin");
    assert_eq!(org["accountType"], "organization");
    assert!(
        org["publications"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["canonicalPath"] == "/@anycreative/ship-log"),
        "{org}"
    );
    hub.server.shutdown().await.unwrap();
}
