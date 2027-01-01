// mem_1ChqdipcHPGHz7NodRjagE — 共通 Rust SDK の HTTP/SSE・Unison 統合テスト（モック無し実サーバー接続）。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use chronista_hub_sdk::{
    HttpRoomsClient, RoomStreamEvent, SenderKind, UnisonRoomSubscription, UnisonRoomsSession,
};
use chronista_hub_server::app::{AppState, build_router_with_presence};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::presence::{PresenceConfig, PresenceHub};
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::time::timeout;
use unison::ProtocolClient;
use unison::ServerHandle;
use unison::network::channel::UnisonChannel;

const WAIT: Duration = Duration::from_secs(5);

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

struct LiveHub {
    http_url: String,
    unison_addr: String,
    storage: Storage,
    unison_handle: ServerHandle,
    http_task: tokio::task::JoinHandle<()>,
}

impl LiveHub {
    async fn spawn(cfg: PresenceConfig) -> Result<Self> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let db = connect_mem("chronista", "mailbox-sdk-test").await?;
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        run_pending_migrations(&db, &migrations).await?;
        let storage = Storage::new(db.clone());
        let presence = PresenceHub::new(cfg);

        let unison_handle = spawn_unison_with_presence(
            "[::1]:0",
            UnisonCert::Dev,
            None,
            Arc::new(StubVerifier),
            false,
            storage.clone(),
            presence.clone(),
        )
        .await?;
        let u_local = unison_handle.local_addr();
        let unison_addr = format!("[{}]:{}", u_local.ip(), u_local.port());

        let app = build_router_with_presence(
            AppState {
                storage: storage.clone(),
                event_log: EventLog::new(db.clone()),
                verifier: Arc::new(StubVerifier),
                product_tokens: ProductTokenStore::new(db),
                admin_key: None,
                issuer: "https://id.creo-memories.in/".into(),
                settings: None,
                service: "chronista-hub".into(),
                version: "0.11.3".into(),
                moderation: Default::default(),
            },
            presence,
        );
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let http_url = format!("http://{}", listener.local_addr()?);
        let http_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Ok(Self {
            http_url,
            unison_addr,
            storage,
            unison_handle,
            http_task,
        })
    }

    async fn shutdown(self) -> Result<()> {
        self.http_task.abort();
        self.unison_handle.shutdown().await?;
        Ok(())
    }
}

#[tokio::test]
async fn organization_room_machine_mailbox_roundtrip_and_revocation() -> Result<()> {
    let hub = LiveHub::spawn(PresenceConfig::default()).await?;
    let alice_id = hub.storage.ensure_user("alice").await?.usr_id;
    hub.storage.claim_handle(&alice_id, "alice").await?;
    let bob_id = hub.storage.ensure_user("bob").await?.usr_id;
    hub.storage.claim_handle(&bob_id, "bob").await?;
    let alice = HttpRoomsClient::new(&hub.http_url, Some(user_jwt("alice")))?;
    let bob = HttpRoomsClient::new(&hub.http_url, Some(user_jwt("bob")))?;
    let org = alice
        .create_organization("sdk-team", Some("SDK team"))
        .await?;
    assert_eq!(org.handle, "sdk-team");
    alice
        .invite_organization_member("sdk-team", "@bob", "member")
        .await?;
    bob.accept_organization_invite("sdk-team").await?;
    let room = alice.create_room("Mailbox", Some("sdk-team")).await?;
    assert_eq!(bob.list_rooms().await?.rooms.len(), 1);
    let machine = ProtocolClient::insecure_localhost()?;
    machine
        .connect_with_credential(&hub.unison_addr, user_jwt("bob").as_bytes())
        .await?;
    let nodes: UnisonChannel = machine.open_channel("nodes").await?;
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_sdk_bob","handle":"sdk-bob-machine"}),
        )
        .await?;
    assert!(registered.get("error").is_none(), "{registered}");
    bob.add_machine(&room.room_id, "nd_sdk_bob").await?;
    let detail = alice.room(&room.room_id).await?;
    assert_eq!(detail.machines, vec!["nd_sdk_bob"]);
    assert_eq!(
        detail.machine_handles.get("nd_sdk_bob").map(String::as_str),
        Some("sdk-bob-machine")
    );
    let missed = alice
        .send_message(&room.room_id, "while asleep", Some("agent@machine"))
        .await?;
    assert_eq!(missed.sender_handle.as_deref(), Some("alice"));
    let session = UnisonRoomsSession::open(&machine).await?;
    assert_eq!(session.list_rooms().await?.rooms.len(), 1);
    let recovered = session.list_messages(&room.room_id, 0, 100).await?;
    assert_eq!(recovered.messages, vec![missed.clone()]);
    let (snapshot, mut updates) =
        UnisonRoomSubscription::subscribe(&machine, &room.room_id, Some(missed.seq)).await?;
    assert!(snapshot.messages.is_empty());
    let mut human_events = alice.subscribe(&room.room_id, None).await?;
    assert!(matches!(
        timeout(WAIT, human_events.next_event()).await??,
        Some(RoomStreamEvent::Snapshot(_))
    ));
    let response = session
        .send_message(&room.room_id, "awake", None, Some("nd_sdk_bob"))
        .await?;
    assert_eq!(response.sender_kind, SenderKind::Machine);
    assert_eq!(response.sender_id, "nd_sdk_bob");
    assert_eq!(
        response.sender_handle.as_deref(),
        Some("sdk-bob-machine"),
        "registered Machine senders carry their node handle"
    );
    assert!(
        matches!(timeout(WAIT, human_events.next_event()).await??, Some(RoomStreamEvent::Message(m)) if *m == response)
    );
    assert!(
        matches!(timeout(WAIT, updates.next_event()).await??, Some(RoomStreamEvent::Message(m)) if *m == response)
    );
    assert!(
        session
            .send_message(&room.room_id, "spoof", None, Some("nd_fake"))
            .await
            .is_err()
    );
    let tombstone = session
        .delete_message(&room.room_id, &response.msg_id, Some("nd_sdk_bob"))
        .await?;
    assert!(tombstone.deleted && tombstone.body.is_none() && tombstone.target.is_none());
    assert!(
        matches!(timeout(WAIT, human_events.next_event()).await??, Some(RoomStreamEvent::MessageDeleted(m)) if *m == tombstone)
    );
    assert!(
        matches!(timeout(WAIT, updates.next_event()).await??, Some(RoomStreamEvent::MessageDeleted(m)) if *m == tombstone)
    );
    // メンバーが Org を脱退すると、個人 Machine も連動して外れ、購読が revoke される（SEC-1）。
    bob.remove_organization_member("sdk-team", "me").await?;
    assert!(bob.list_messages(&room.room_id, 0, 100).await.is_err());
    assert!(
        matches!(timeout(WAIT, updates.next_event()).await??, Some(RoomStreamEvent::Revoked { room_id }) if room_id == room.room_id)
    );
    assert!(timeout(WAIT, updates.next_event()).await??.is_none());
    assert!(
        session
            .send_message(&room.room_id, "after leave", None, Some("nd_sdk_bob"))
            .await
            .is_err()
    );
    let detail = alice.room(&room.room_id).await?;
    assert!(detail.machines.is_empty());
    session.close().await?;
    let independent = alice.create_room("Invited room", None).await?;
    alice
        .invite_room_member(&independent.room_id, "@bob")
        .await?;
    let invites = bob.list_rooms().await?.invites;
    assert_eq!(invites.len(), 1);
    assert_eq!(
        invites[0].room_id.as_deref(),
        Some(independent.room_id.as_str())
    );
    assert_eq!(invites[0].room_name.as_deref(), Some("Invited room"));
    assert_eq!(invites[0].inviter_handle.as_deref(), Some("alice"));
    assert_eq!(invites[0].invitee_handle.as_deref(), Some("bob"));
    bob.accept_room_invite(&independent.room_id).await?;
    let mut bob_events = bob.subscribe(&independent.room_id, Some(0)).await?;
    assert!(matches!(
        timeout(WAIT, bob_events.next_event()).await??,
        Some(RoomStreamEvent::Snapshot(_))
    ));
    bob.remove_room_member(&independent.room_id, "me").await?;
    assert!(matches!(
        timeout(WAIT, bob_events.next_event()).await??,
        Some(RoomStreamEvent::Revoked { .. })
    ));
    assert!(timeout(WAIT, bob_events.next_event()).await??.is_none());
    hub.shutdown().await?;
    Ok(())
}
