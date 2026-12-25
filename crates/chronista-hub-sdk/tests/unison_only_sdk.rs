// mem_1ChrGL9eBVKgCicPsq64Lx — HTTP を一度も使わず、Unison 接続だけで初回 handle → Org → Room → Machine → Presence → Mailbox を完結させる。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use chronista_hub_sdk::{
    Audience, HumanSummary, PresenceDelta, PresenceKind, PresenceUpsertRequest, RoomStreamEvent,
    SenderKind, UnisonAccountSession, UnisonPresenceSession, UnisonPresenceSubscription,
    UnisonRoomSubscription, UnisonRoomsSession,
};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::presence::{PresenceConfig, PresenceHub};
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use serde_json::{Value, json};
use tokio::time::timeout;
use unison::ProtocolClient;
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

async fn connect(addr: &str, sub: &str) -> Result<ProtocolClient> {
    let client = ProtocolClient::insecure_localhost()?;
    client
        .connect_with_credential(addr, user_jwt(sub).as_bytes())
        .await?;
    Ok(client)
}

#[tokio::test]
async fn unison_only_onboarding_org_room_machine_presence_and_mailbox() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "unison-only-sdk").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let server = spawn_unison_with_presence(
        "[::1]:0",
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        Storage::new(db),
        PresenceHub::new(PresenceConfig::default()),
    )
    .await?;
    let addr = server.local_addr().to_string();
    let alice = connect(&addr, "alice-sub").await?;
    let bob = connect(&addr, "bob-sub").await?;

    // 1. New users obtain their first @handle without visiting the browser.
    let alice_account = UnisonAccountSession::open(&alice).await?;
    let fresh = alice_account.get_me().await?;
    assert_eq!(fresh.handle, None);
    assert_eq!(fresh.creo_sub.as_deref(), Some("alice-sub"));
    let alice_me = alice_account.claim_initial_handle("alice").await?;
    assert_eq!(alice_me.handle.as_deref(), Some("alice"));
    assert_eq!(alice_me.canonical_path.as_deref(), Some("/@alice"));
    let renamed = alice_account.claim_initial_handle("alice-two").await;
    assert!(
        matches!(&renamed, Err(e) if e.to_string().contains("/settings")),
        "{renamed:?}"
    );
    let named = alice_account.update_display_name(Some(" Alice ")).await?;
    assert_eq!(named.display_name.as_deref(), Some("Alice"));
    let bob_account = UnisonAccountSession::open(&bob).await?;
    let bob_me = bob_account.claim_initial_handle("bob").await?;
    alice_account.close().await?;
    bob_account.close().await?;

    // 2. Organization and invitation over Unison only.
    let alice_rooms = UnisonRoomsSession::open(&alice).await?;
    let bob_rooms = UnisonRoomsSession::open(&bob).await?;
    let org = alice_rooms
        .create_organization("unison-team", Some("Unison team"))
        .await?;
    assert_eq!(org.role, "owner");
    alice_rooms
        .invite_organization_member("unison-team", "@bob", "member")
        .await?;
    let invites = bob_rooms.list_organizations().await?;
    assert_eq!(invites.invites.len(), 1);
    assert_eq!(
        invites.invites[0].org_user.as_deref(),
        Some(org.usr_id.as_str())
    );
    bob_rooms.accept_organization_invite("unison-team").await?;
    let detail = bob_rooms.organization("unison-team").await?;
    assert_eq!(detail.organization.role, "member");
    assert_eq!(detail.members.len(), 2);
    assert!(detail.invites.is_empty());

    // 3. Room plus a Machine enrolled by its verified owner.
    let room = alice_rooms
        .create_room("Unison room", Some("unison-team"))
        .await?;
    assert_eq!(bob_rooms.list_rooms().await?.rooms, vec![room.clone()]);
    let machine = connect(&addr, "bob-sub").await?;
    let nodes: UnisonChannel = machine.open_channel("nodes").await?;
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_unison_bob","handle":"unison-bob-machine"}),
        )
        .await?;
    assert!(registered.get("error").is_none(), "{registered}");
    bob_rooms
        .add_machine(&room.room_id, "nd_unison_bob")
        .await?;
    let room_detail = alice_rooms.room(&room.room_id).await?;
    assert_eq!(room_detail.machines, vec!["nd_unison_bob"]);
    assert_eq!(room_detail.members.len(), 1);

    // 4. Presence shared with the room group.
    let (snapshot, mut bob_presence) =
        UnisonPresenceSubscription::subscribe(&bob, Some(PresenceKind::Human)).await?;
    assert!(snapshot.iter().all(|c| c.owner != alice_me.usr_id));
    let alice_presence = UnisonPresenceSession::open(&alice).await?;
    let card = alice_presence
        .upsert(
            &PresenceUpsertRequest::human(HumanSummary {
                app: Some("lobby".into()),
                status_text: Some("here".into()),
            })
            .shared_with(Audience {
                groups: vec![room.room_id.clone()],
                ..Default::default()
            }),
        )
        .await?;
    // The audience is only echoed to the owner; viewers get the card without it.
    assert!(matches!(
        timeout(WAIT, bob_presence.next_event()).await??,
        Some(PresenceDelta::Upserted(c))
            if c.id == card.id && c.summary == card.summary && c.audience.is_none()
    ));

    // 5. Mailbox send / receive / tombstone, then live revocation.
    let (room_snapshot, mut bob_mail) =
        UnisonRoomSubscription::subscribe(&bob, &room.room_id, Some(0)).await?;
    assert!(room_snapshot.messages.is_empty());
    let sent = alice_rooms
        .send_message(&room.room_id, "hello over QUIC", None, None)
        .await?;
    assert_eq!(sent.sender_kind, SenderKind::Human);
    assert!(matches!(
        timeout(WAIT, bob_mail.next_event()).await??,
        Some(RoomStreamEvent::Message(m)) if *m == sent
    ));
    let tombstone = alice_rooms
        .delete_message(&room.room_id, &sent.msg_id, None)
        .await?;
    assert!(matches!(
        timeout(WAIT, bob_mail.next_event()).await??,
        Some(RoomStreamEvent::MessageDeleted(m)) if *m == tombstone
    ));

    alice_rooms
        .remove_organization_member("unison-team", &bob_me.usr_id)
        .await?;
    assert!(matches!(
        timeout(WAIT, bob_mail.next_event()).await??,
        Some(RoomStreamEvent::Revoked { room_id }) if room_id == room.room_id
    ));
    assert!(timeout(WAIT, bob_mail.next_event()).await??.is_none());
    assert!(matches!(
        timeout(WAIT, bob_presence.next_event()).await??,
        Some(PresenceDelta::Removed { kind: PresenceKind::Human, id }) if id == card.id
    ));
    assert!(bob_rooms.room(&room.room_id).await.is_err());
    assert!(bob_rooms.list_rooms().await?.rooms.is_empty());

    // Remaining admin calls: Machine removal, invite cancel and an invited independent room.
    alice_rooms
        .remove_machine(&room.room_id, "nd_unison_bob")
        .await?;
    assert!(alice_rooms.room(&room.room_id).await?.machines.is_empty());
    let solo = alice_rooms.create_room("Solo", None).await?;
    alice_rooms
        .invite_room_member(&solo.room_id, "@bob")
        .await?;
    alice_rooms
        .cancel_room_invite(&solo.room_id, "@bob")
        .await?;
    assert!(bob_rooms.accept_room_invite(&solo.room_id).await.is_err());
    alice_rooms
        .invite_room_member(&solo.room_id, "@bob")
        .await?;
    bob_rooms.accept_room_invite(&solo.room_id).await?;
    alice_rooms
        .remove_room_member(&solo.room_id, "@bob")
        .await?;
    alice_rooms
        .invite_organization_member("unison-team", "@bob", "admin")
        .await?;
    alice_rooms
        .cancel_organization_invite("unison-team", "@bob")
        .await?;
    assert!(bob_rooms.list_organizations().await?.invites.is_empty());

    alice_presence.close().await?;
    bob_presence.close().await?;
    alice_rooms.close().await?;
    bob_rooms.close().await?;
    server.shutdown().await?;
    Ok(())
}
