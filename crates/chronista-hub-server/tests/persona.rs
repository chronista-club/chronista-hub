// mem_1ChqJ1Jg7SrShK94jh4Tf3 — CreoPersona v1（Unison protocol 0.13.0、migration 018、spec 06）。
// account.GetPersona / SetPersona / DeletePersona は認証した本人だけ、frontdoor.GetFrontDoor は未ログインにも persona を見せる。
mod common;

use std::{path::Path, sync::Arc};

use base64::Engine;
use chronista_hub_server::{
    auth::StubVerifier, config::UnisonCert, db::run_pending_migrations, presence::PresenceHub,
    storage::Storage, unison_server::spawn_unison_with_presence,
};
use serde_json::{Value, json};
use unison::{ProtocolClient, ServerHandle, network::channel::UnisonChannel};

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
    async fn open(&self, user: Option<&str>, channel: &str) -> (ProtocolClient, UnisonChannel) {
        let client = ProtocolClient::insecure_localhost().unwrap();
        let addr = self.server.local_addr().to_string();
        match user {
            Some(u) => client
                .connect_with_credential(&addr, jwt(u).as_bytes())
                .await
                .unwrap(),
            None => client.connect(&addr).await.unwrap(),
        }
        let ch = client.open_channel(channel).await.unwrap();
        (client, ch)
    }
}

async fn call(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    ch.request(method, &payload).await.unwrap()
}

fn persona() -> Value {
    json!({
        "schemaVersion": 1,
        "typeId": "creo-cat",
        "name": "  Mochi  ",
        "style": {
            "cloud": { "body": "#f5d0a9", "face": "#fff3e0", "back": "#c68b59" },
            "eye": { "iris": "#2e7d32", "pupil": "#102010", "size": 0.16, "pupilSize": 0.05, "highlightOpacity": 0.95 },
            "mouth": { "style": "cat", "color": "#4e342e", "size": 0.3 },
            "cheek": { "color": "#ffab91", "opacity": 0.5 },
            "accent": "#ffb6c1",
            "scale": 4.6
        },
        "temperament": { "kimochi": 0.8, "tension": 0.2, "natsuki": 1 },
        "seed": 4294967295u64
    })
}

#[tokio::test]
async fn persona_is_saved_by_its_owner_and_shown_on_the_front_door() {
    let hub = live("persona_flow").await;

    let (_g, guest) = hub.open(None, "account").await;
    for m in ["GetPersona", "SetPersona", "DeletePersona"] {
        let r = call(&guest, m, json!({ "persona": persona() })).await;
        assert_eq!(r["error"], "user authentication required", "{m}: {r}");
    }

    let (_a, alice) = hub.open(Some("alice"), "account").await;
    call(&alice, "ClaimInitialHandle", json!({ "handle": "alice" })).await;
    assert_eq!(
        call(&alice, "GetPersona", json!({})).await,
        json!({ "persona": null })
    );

    // 契約外は全部拒否し、何も保存しない。
    let mut bad = persona();
    bad["temperament"]["kimochi"] = json!(1.5);
    bad["style"]["shader"] = json!("x");
    let r = call(&alice, "SetPersona", json!({ "persona": bad })).await;
    let err = r["error"].as_str().unwrap_or_else(|| panic!("{r}"));
    assert!(err.starts_with("invalid persona: "), "{err}");
    assert!(err.contains("temperament.kimochi") && err.contains("style.shader is unknown"));
    let big = json!({ "pad": "x".repeat(16 * 1024) });
    let r = call(&alice, "SetPersona", json!({ "persona": big })).await;
    assert!(
        r["error"].as_str().unwrap().contains("exceeds 16384 bytes"),
        "{r}"
    );
    let r = call(&alice, "SetPersona", json!({})).await;
    assert_eq!(r["error"], "field 'persona' required");
    assert_eq!(
        call(&alice, "GetPersona", json!({})).await["persona"],
        Value::Null
    );

    // 正規化して保存し、同じ形で読み戻す（seed は u32 の上端まで崩れない）。
    let saved = call(&alice, "SetPersona", json!({ "persona": persona() })).await;
    assert_eq!(saved["persona"]["name"], "Mochi", "{saved}");
    assert_eq!(saved["persona"]["seed"], json!(4294967295u64));
    assert_eq!(saved["persona"]["typeId"], "creo-cat");
    assert_eq!(call(&alice, "GetPersona", json!({})).await, saved);

    // 他人の account からは自分の分しか見えない。
    let (_b, bob) = hub.open(Some("bob"), "account").await;
    assert_eq!(
        call(&bob, "GetPersona", json!({})).await["persona"],
        Value::Null
    );

    // 公開玄関は未ログインにも persona を見せる。団体は常に null。
    let (_f, door) = hub.open(None, "frontdoor").await;
    let fd = call(&door, "GetFrontDoor", json!({ "handle": "alice" })).await;
    assert_eq!(fd["persona"], saved["persona"], "{fd}");
    let org = call(&door, "GetFrontDoor", json!({ "handle": "anycreative" })).await;
    assert_eq!(org.get("persona"), Some(&Value::Null), "{org}");

    // 置き換え → 削除（冪等）→ 玄関は null に戻る。
    let mut next = persona();
    next["name"] = json!("Creo");
    next.as_object_mut().unwrap().remove("typeId");
    let replaced = call(&alice, "SetPersona", json!({ "persona": next })).await;
    assert_eq!(replaced["persona"]["typeId"], "creo-cloud");
    assert_eq!(
        call(&alice, "DeletePersona", json!({})).await,
        json!({ "removed": true, "persona": null })
    );
    assert_eq!(
        call(&alice, "DeletePersona", json!({})).await,
        json!({ "removed": false, "persona": null })
    );
    let fd = call(&door, "GetFrontDoor", json!({ "handle": "alice" })).await;
    assert_eq!(fd["persona"], Value::Null);
    hub.server.shutdown().await.unwrap();
}

#[tokio::test]
async fn unreadable_stored_rows_are_reported_as_unset() {
    let hub = live("persona_corrupt").await;
    let usr = hub.st.ensure_user("carol").await.unwrap().usr_id;
    // 手で壊された行（契約外の JSON）は外へ出さない。
    hub.st
        .db()
        .conn()
        .query("UPSERT type::record('user_persona', $u) SET usr_id = $u, persona_json = '{\"schemaVersion\":9}'")
        .bind(("u", usr.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    assert_eq!(hub.st.get_persona(&usr).await.unwrap(), None);
    hub.server.shutdown().await.unwrap();
}
