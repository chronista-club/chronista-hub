// mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開玄関の Rust SDK E2E（Unison 0.11.0、モック無し実サーバー）。
// Guest 閲覧 → 非公開化で即 revoked、@anycreative#center への JoinPublicRoom → 投稿、トグル OFF のセクション非露出、
// Follow、1 対 1 窓口の開設と第三者遮断。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use chronista_hub_sdk::{
    FrontDoorUpdate, RoomRef, RoomStreamEvent, RoomUpdate, UnisonFrontDoorSession,
    UnisonRoomSubscription, UnisonRoomsSession,
};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::presence::PresenceHub;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use serde_json::json;
use tokio::time::timeout;
use unison::{ProtocolClient, ServerHandle};

const WAIT: Duration = Duration::from_secs(5);
const ANYCREATIVE: &str = "usr_vspVZdfCBo2YG3DN";
const CENTER: &str = "rm_anycreativecenter";

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

struct Hub {
    storage: Storage,
    server: ServerHandle,
}

impl Hub {
    async fn spawn() -> Result<Self> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let db = connect_mem("chronista", "public-hub-sdk").await?;
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        run_pending_migrations(&db, &migrations).await?;
        let storage = Storage::new(db);
        // 本番と同じく auth_required = true。Guest は公開の読取 RPC だけ通る。
        let server = spawn_unison_with_presence(
            "[::1]:0",
            UnisonCert::Dev,
            None,
            Arc::new(StubVerifier),
            true,
            storage.clone(),
            PresenceHub::default(),
        )
        .await?;
        Ok(Self { storage, server })
    }

    async fn client(&self, sub: Option<&str>) -> Result<ProtocolClient> {
        let client = ProtocolClient::insecure_localhost()?;
        let addr = self.server.local_addr().to_string();
        match sub {
            Some(s) => {
                client
                    .connect_with_credential(&addr, user_jwt(s).as_bytes())
                    .await?
            }
            None => client.connect(&addr).await?,
        }
        Ok(client)
    }

    async fn person(&self, sub: &str, handle: &str) -> Result<String> {
        let id = self.storage.ensure_user(sub).await?.usr_id;
        self.storage.claim_handle(&id, handle).await?;
        Ok(id)
    }
}

#[tokio::test]
async fn guest_reads_the_front_door_and_center_then_members_take_over() -> Result<()> {
    let hub = Hub::spawn().await?;
    let alice = hub.person("alice", "alice").await?;
    hub.person("bob", "bob").await?;
    hub.person("carol", "carol").await?;
    hub.storage.add_member(ANYCREATIVE, &alice, "owner").await?;

    // Guest: 玄関と #center を読む
    let guest = hub.client(None).await?;
    let guest_door = UnisonFrontDoorSession::open(&guest).await?;
    let door = guest_door
        .get_front_door("@anycreative", None, None)
        .await?;
    assert_eq!(door.account_type, "organization");
    assert!(door.toggles.show_presence && door.toggles.show_activity);
    assert!(door.presence.is_some());
    let activity = door.activity.expect("activity section is on");
    assert_eq!(activity.items[0].item_key, "ship-log");
    let rooms = door.public_rooms.expect("public rooms section is on");
    assert_eq!(rooms[0].room_id, CENTER);
    assert_eq!(door.is_following, None);
    let club = guest_door
        .get_front_door("chronista-club", None, None)
        .await?;
    assert_eq!(club.account_type, "organization");
    assert!(
        guest_door
            .follow("anycreative")
            .await
            .unwrap_err()
            .to_string()
            .contains("authentication")
    );

    let guest_rooms = UnisonRoomsSession::open(&guest).await?;
    let center = guest_rooms
        .resolve_room(&RoomRef::slug("anycreative", "center"))
        .await?;
    assert_eq!(center.room.room_id, CENTER);
    assert!(center.room.is_public);
    assert_eq!(center.owner_handle.as_deref(), Some("anycreative"));
    let (snapshot, mut guest_stream) =
        UnisonRoomSubscription::subscribe(&guest, CENTER, Some(0)).await?;
    assert!(snapshot.messages.is_empty());
    assert!(
        guest_rooms
            .send_message(CENTER, "guest cannot post", None, None)
            .await
            .is_err()
    );

    // bob: 招待なしで参加 → 投稿。Guest にも届く
    let bob = hub.client(Some("bob")).await?;
    let bob_rooms = UnisonRoomsSession::open(&bob).await?;
    let joined = bob_rooms
        .join_public_room(&RoomRef::slug("@anycreative", "center"))
        .await?;
    assert_eq!(joined.room_id, CENTER);
    let hello = bob_rooms
        .send_message(CENTER, "はじめまして", None, None)
        .await?;
    assert!(
        matches!(timeout(WAIT, guest_stream.next_event()).await??, Some(RoomStreamEvent::Message(m)) if *m == hello)
    );
    let (_, mut bob_stream) = UnisonRoomSubscription::subscribe(&bob, CENTER, None).await?;

    // Follow
    let bob_door = UnisonFrontDoorSession::open(&bob).await?;
    let state = bob_door.follow("anycreative").await?;
    assert!(state.following);
    assert_eq!(state.follower_count, 1);
    assert_eq!(
        bob_door
            .get_front_door("anycreative", None, None)
            .await?
            .is_following,
        Some(true)
    );
    assert_eq!(bob_door.list_following().await?[0].handle, "anycreative");

    // トグル OFF のセクションは出ない
    let alice_client = hub.client(Some("alice")).await?;
    let alice_door = UnisonFrontDoorSession::open(&alice_client).await?;
    let updated = alice_door
        .update_front_door(
            "anycreative",
            &FrontDoorUpdate {
                show_presence: Some(false),
                show_activity: Some(false),
                ..Default::default()
            },
        )
        .await?;
    assert!(!updated.toggles.show_presence && !updated.toggles.show_activity);
    let door = guest_door.get_front_door("anycreative", None, None).await?;
    assert!(door.presence.is_none() && door.activity.is_none());
    assert!(door.public_rooms.is_some());

    // 非公開化: Guest の stream は即 revoked、メンバーの bob は続く
    let alice_rooms = UnisonRoomsSession::open(&alice_client).await?;
    let private = alice_rooms
        .update_room(
            CENTER,
            &RoomUpdate {
                is_public: Some(false),
                ..Default::default()
            },
        )
        .await?;
    assert!(!private.is_public);
    assert!(
        matches!(timeout(WAIT, guest_stream.next_event()).await??, Some(RoomStreamEvent::Revoked { room_id }) if room_id == CENTER)
    );
    assert!(timeout(WAIT, guest_stream.next_event()).await??.is_none());
    let inner = alice_rooms
        .send_message(CENTER, "メンバーだけ", None, None)
        .await?;
    assert!(
        matches!(timeout(WAIT, bob_stream.next_event()).await??, Some(RoomStreamEvent::Message(m)) if *m == inner)
    );
    assert!(guest_rooms.list_messages(CENTER, 0, 10).await.is_err());

    // 1 対 1 窓口: 開いた人と相手だけ
    let window = bob_door.open_direct_contact("alice").await?;
    assert_eq!(window.kind, "direct");
    assert!(!window.is_public);
    assert_eq!(
        bob_door.open_direct_contact("@alice").await?.room_id,
        window.room_id
    );
    alice_rooms
        .send_message(&window.room_id, "ご相談どうぞ", None, None)
        .await?;
    assert_eq!(
        bob_rooms
            .list_messages(&window.room_id, 0, 10)
            .await?
            .messages
            .len(),
        1
    );
    let carol = hub.client(Some("carol")).await?;
    let carol_rooms = UnisonRoomsSession::open(&carol).await?;
    assert!(
        carol_rooms
            .list_messages(&window.room_id, 0, 10)
            .await
            .is_err()
    );
    assert!(
        carol_rooms
            .join_public_room(&RoomRef::Id(window.room_id.clone()))
            .await
            .is_err()
    );
    assert!(
        guest_rooms
            .list_messages(&window.room_id, 0, 10)
            .await
            .is_err()
    );
    assert!(
        alice_rooms
            .update_room(
                &window.room_id,
                &RoomUpdate {
                    is_public: Some(true),
                    ..Default::default()
                }
            )
            .await
            .is_err()
    );
    hub.server.shutdown().await?;
    Ok(())
}
