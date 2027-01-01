// mem_1ChrGL9eBVKgCicPsq64Lx — 実 chronista-hub-server（Unison QUIC + SurrealDB）をインプロセスで起動し、
// Alice と Bob の LobbyEngine が Unison だけで 初回 handle → Org/Room → 気配 3 セクション → チャット/tombstone →
// 一時切断中の投稿 → 自動再接続（自己気配の復元・after_seq 回収）→ 除名による RoomRevoked パージ までを通す。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use base64::Engine;
use chronista_hub_lobby_core::auth::StaticToken;
use chronista_hub_lobby_core::cursor::{CursorStore, FileCursorStore};
use chronista_hub_lobby_core::presence::{FilePresencePrefStore, PresencePrefStore};
use chronista_hub_lobby_core::{
    Audience, ConnectionStatus, CreateFieldRequest, FieldLiveness, HumanSummary, LobbyConfig,
    LobbyEngine, LobbyEvent, LobbySnapshot, ReconnectPolicy, TrustAnchors, Visibility,
};
use chronista_hub_sdk::{
    ClubFieldSummary, FieldEndpoint, FrontDoorUpdate, OpenFieldSessionRequest,
    PresenceUpsertRequest, UnisonFieldsSession, UnisonFrontDoorSession, UnisonPresenceSession,
};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::presence::{PresenceConfig, PresenceHub, resolve_caller};
use chronista_hub_server::storage::{MessageInput, Storage};
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::timeout;
use unison::network::channel::UnisonChannel;
use unison::{ProtocolClient, ServerHandle};

const WAIT: Duration = Duration::from_secs(10);
const GRACE: Duration = Duration::from_millis(300);

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

async fn spawn_hub(addr: &str, storage: &Storage, presence: &PresenceHub) -> Result<ServerHandle> {
    spawn_unison_with_presence(
        addr,
        UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        storage.clone(),
        presence.clone(),
    )
    .await
}

fn engine(addr: &str, sub: &str, cursors: Arc<dyn CursorStore>) -> LobbyEngine {
    LobbyEngine::start(
        LobbyConfig::new(addr, Arc::new(StaticToken(user_jwt(sub))))
            .with_trust(TrustAnchors::SkipVerification)
            .with_cursors(cursors)
            .with_connect_timeout(Duration::from_secs(2))
            .with_reconnect(ReconnectPolicy {
                initial: Duration::from_millis(50),
                max: Duration::from_millis(400),
                jitter: 0.2,
            }),
    )
}

async fn until(
    engine: &LobbyEngine,
    what: &str,
    pred: impl Fn(&LobbySnapshot) -> bool,
) -> Result<LobbySnapshot> {
    let mut rx = engine.subscribe();
    match timeout(WAIT, rx.wait_for(|s| pred(s))).await {
        Ok(Ok(s)) => Ok(s.clone()),
        _ => anyhow::bail!("timed out waiting for {what}: {:#?}", engine.snapshot()),
    }
}

async fn event(
    rx: &mut broadcast::Receiver<LobbyEvent>,
    pred: impl Fn(&LobbyEvent) -> bool,
) -> Result<LobbyEvent> {
    timeout(WAIT, async {
        loop {
            match rx.recv().await {
                Ok(e) if pred(&e) => return Ok(e),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => return Err(anyhow::anyhow!("event stream closed: {e}")),
            }
        }
    })
    .await?
}

fn connected(s: &LobbySnapshot) -> bool {
    s.connection == ConnectionStatus::Connected
}

fn bodies(s: &LobbySnapshot) -> Vec<Option<String>> {
    s.active_room
        .as_ref()
        .map(|r| r.messages.iter().map(|m| m.body.clone()).collect())
        .unwrap_or_default()
}

fn temp_cursor_file(label: &str) -> PathBuf {
    std::env::temp_dir()
        .join(format!(
            "chronista-lobby-e2e-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
        .join("cursors.json")
}

#[tokio::test]
async fn two_lobby_engines_live_entirely_on_unison() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-engine-e2e").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::new(PresenceConfig {
        grace: GRACE,
        ..PresenceConfig::default()
    });
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();
    let bob_cursor_path = temp_cursor_file("bob");
    let bob_cursors: Arc<FileCursorStore> = Arc::new(FileCursorStore::open(&bob_cursor_path)?);
    let alice_cursors = Arc::new(FileCursorStore::open(temp_cursor_file("alice"))?);

    let alice = engine(&addr, "alice-sub", alice_cursors.clone());
    let bob = engine(&addr, "bob-sub", bob_cursors.clone());
    let mut bob_events = bob.events();

    // 1. Connect and claim the first handle over Unison.
    let a = until(&alice, "alice connected", connected).await?;
    until(&bob, "bob connected", connected).await?;
    assert_eq!(a.me.as_ref().unwrap().handle, None);
    let alice_me = alice.claim_initial_handle("alice").await?;
    assert_eq!(alice.snapshot().me, Some(alice_me.clone()));
    let bob_me = bob.claim_initial_handle("bob").await?;
    let named = bob.update_display_name(Some("Bob")).await?;
    assert_eq!(named.display_name.as_deref(), Some("Bob"));
    assert!(alice.claim_initial_handle("alice-again").await.is_err());

    // 2. Organization, invitation and an org room.
    let org = alice
        .create_organization("lobby-team", Some("Lobby team"))
        .await?;
    assert_eq!(alice.snapshot().orgs, vec![org.clone()]);
    alice
        .invite_org_member("lobby-team", "@bob", "member")
        .await?;
    bob.refresh().await?;
    assert_eq!(bob.snapshot().org_invites.len(), 1);
    bob.accept_org_invite("lobby-team").await?;
    let b = bob.snapshot();
    assert!(b.org_invites.is_empty());
    assert_eq!(b.orgs[0].handle, "lobby-team");
    let room = alice.create_room("Lobby", Some("lobby-team")).await?;
    bob.refresh().await?;
    assert_eq!(bob.snapshot().rooms, vec![room.clone()]);
    assert_eq!(alice.organization("lobby-team").await?.members.len(), 2);

    // 3. Presence in three sections: Human (doors), Machine (Bob's VP node), Field (Alice's stage).
    alice
        .set_my_presence(
            HumanSummary {
                app: Some("lobby".into()),
                status_text: Some("in the lobby".into()),
            },
            Visibility::Shared,
            Some(Audience {
                groups: vec![room.room_id.clone()],
                ..Default::default()
            }),
        )
        .await?;
    bob.set_my_presence(
        HumanSummary {
            app: Some("lobby".into()),
            status_text: Some("bob here".into()),
        },
        Visibility::Public,
        None,
    )
    .await?;
    assert!(
        bob.set_my_presence(HumanSummary::default(), Visibility::Shared, None)
            .await
            .is_err(),
        "shared needs an audience"
    );
    let machine = ProtocolClient::insecure_localhost()?;
    machine
        .connect_with_credential(&addr, user_jwt("bob-sub").as_bytes())
        .await?;
    let nodes: UnisonChannel = machine.open_channel("nodes").await?;
    let registered: Value = nodes
        .request(
            "Register",
            &json!({"node_id":"nd_bob_machine","handle":"bob-machine","name":"Bob Machine"}),
        )
        .await?;
    ensure!(registered.get("error").is_none(), "{registered}");
    let stage = ProtocolClient::insecure_localhost()?;
    stage
        .connect_with_credential(&addr, user_jwt("alice-sub").as_bytes())
        .await?;
    let field = UnisonPresenceSession::open(&stage).await?;
    field
        .upsert(
            &PresenceUpsertRequest::club_field(
                "fld_stage",
                ClubFieldSummary {
                    title: Some("Stage".into()),
                    ..Default::default()
                },
            )
            .public(),
        )
        .await?;
    let b = until(&bob, "bob sees all three sections", |s| {
        s.humans.iter().any(|h| h.id == alice_me.usr_id)
            && s.humans.iter().any(|h| h.id == bob_me.usr_id)
            && s.machines.iter().any(|w| w.id == "nd_bob_machine")
            && s.fields.iter().any(|f| f.id == "fld_stage")
    })
    .await?;
    let alice_card = b.humans.iter().find(|h| h.id == alice_me.usr_id).unwrap();
    assert_eq!(
        alice_card.summary.status_text.as_deref(),
        Some("in the lobby")
    );
    assert_eq!(b.machines[0].summary.name.as_deref(), Some("Bob Machine"));
    until(&alice, "alice sees bob and the field", |s| {
        s.humans.iter().any(|h| h.id == bob_me.usr_id)
            && s.fields.iter().any(|f| f.id == "fld_stage")
            && s.machines.is_empty()
    })
    .await?;
    bob.add_machine(&room.room_id, "nd_bob_machine").await?;
    assert_eq!(
        alice.room_detail(&room.room_id).await?.machines,
        vec!["nd_bob_machine"]
    );
    let bob_snap = bob.snapshot();
    let discovered_bob = bob_snap
        .discovered_nodes
        .iter()
        .find(|n| n.node_id.as_deref() == Some("nd_bob_machine"))
        .expect("bob's registered machine appears in discovered_nodes");
    assert_eq!(discovered_bob.handle, "bob-machine");
    assert!(discovered_bob.connected);
    assert_eq!(
        bob_snap.room_machines.get(&room.room_id),
        Some(&vec!["nd_bob_machine".to_string()])
    );

    // 3b. Field ledger (Plan B): create_field -> snapshot().field_records + live overlay -> delete_field.
    let created_field = alice
        .create_field(&CreateFieldRequest {
            handle: Some("lobby-team".into()),
            slug: "party2027".into(),
            title: "Midnight Burst".into(),
            description: Some("Open floor".into()),
            visibility: Some(Visibility::Public),
            room_id: Some(room.room_id.clone()),
            ..Default::default()
        })
        .await?;
    assert_eq!(created_field.canonical_address, "@lobby-team~party2027");
    assert!(
        alice
            .snapshot()
            .field_records
            .iter()
            .any(|f| f.field_id == created_field.field_id && f.liveness == FieldLiveness::Offline)
    );
    let stage_fields = UnisonFieldsSession::open(&stage).await?;
    stage_fields
        .open_session(&OpenFieldSessionRequest {
            field: "@lobby-team~party2027".into(),
            endpoints: vec![FieldEndpoint::addr("[::1]:7879")],
            occupancy: Some(7),
            performer: Some("@alice".into()),
        })
        .await?;
    let a_live = until(&alice, "alice sees live overlay on field_records", |s| {
        s.field_records.iter().any(|f| {
            f.canonical_address == "@lobby-team~party2027"
                && f.liveness == FieldLiveness::Connected
                && f.occupancy == Some(7)
        })
    })
    .await?;
    assert_eq!(
        a_live
            .field_records
            .iter()
            .find(|f| f.canonical_address == "@lobby-team~party2027")
            .and_then(|f| f.performer.as_deref()),
        Some("@alice")
    );
    // Without calling bob.refresh(), Bob's engine sees the unknown ClubField presence upsert
    // and auto-syncs `field_records` so `@lobby-team~party2027` appears immediately as a FieldRecord.
    until(
        &bob,
        "bob auto-syncs newly live field into field_records without manual refresh",
        |s| {
            s.field_records.iter().any(|f| {
                f.canonical_address == "@lobby-team~party2027"
                    && f.liveness == FieldLiveness::Connected
                    && f.occupancy == Some(7)
            })
        },
    )
    .await?;
    assert!(alice.delete_field(&created_field.field_id).await?);
    assert!(
        alice
            .snapshot()
            .field_records
            .iter()
            .all(|f| f.field_id != created_field.field_id)
    );

    // 4. Room chat: live delivery, read cursor, tombstone replacement.
    alice.select_room(Some(&room.room_id)).await?;
    bob.select_room(Some(&room.room_id)).await?;
    let hello = alice.send_message(&room.room_id, "hello", None).await?;
    let second = alice
        .send_message(&room.room_id, "second", Some("agent@machine"))
        .await?;
    event(
        &mut bob_events,
        |e| matches!(e, LobbyEvent::MessageReceived { message, .. } if message.seq == second.seq),
    )
    .await?;
    let b = until(&bob, "bob has both messages", |s| bodies(s).len() == 2).await?;
    assert_eq!(
        bodies(&b),
        vec![Some("hello".into()), Some("second".into())]
    );
    assert_eq!(bob.mark_active_room_read(hello.seq).await?, hello.seq);
    assert_eq!(
        bob.mark_active_room_read(0).await?,
        hello.seq,
        "never rewinds"
    );
    assert_eq!(
        bob_cursors.get(&bob_me.usr_id, &room.room_id)?,
        Some(hello.seq)
    );
    let tombstone = alice.delete_message(&room.room_id, &hello.msg_id).await?;
    let b = until(&bob, "tombstone replaces hello", |s| {
        s.active_room
            .as_ref()
            .is_some_and(|r| r.messages.first().is_some_and(|m| m.deleted))
    })
    .await?;
    let active = b.active_room.unwrap();
    assert_eq!(active.messages.len(), 2);
    assert_eq!(active.messages[0], tombstone);
    assert!(active.messages[0].body.is_none());

    // 5. Temporary disconnect: Alice posts while Bob is away; Bob's door goes dark after the grace.
    bob.suspend().await?;
    assert_eq!(bob.snapshot().connection, ConnectionStatus::Disconnected);
    assert!(bob.send_message(&room.room_id, "x", None).await.is_err());
    until(&alice, "bob's door expires after grace", |s| {
        !s.humans.iter().any(|h| h.id == bob_me.usr_id)
    })
    .await?;
    for body in ["offline-1", "offline-2", "offline-3"] {
        alice.send_message(&room.room_id, body, None).await?;
    }
    bob.resume().await?;
    let b = until(&bob, "bob catches up after resume", |s| {
        connected(s) && bodies(s).len() == 5
    })
    .await?;
    let active = b.active_room.unwrap();
    let seqs: Vec<u64> = active.messages.iter().map(|m| m.seq).collect();
    assert_eq!(
        seqs,
        vec![1, 2, 3, 4, 5],
        "ascending, no gaps, no duplicates"
    );
    assert_eq!(active.read_seq, hello.seq);
    assert!(active.subscribed);
    until(&alice, "bob's door is restored", |s| {
        s.humans.iter().any(|h| h.id == bob_me.usr_id)
    })
    .await?;

    // 6. Automatic reconnect after the hub goes away; offline posts arrive via after_seq.
    let port = server.local_addr().port();
    server.shutdown().await?;
    until(&bob, "bob notices the outage", |s| {
        matches!(s.connection, ConnectionStatus::Reconnecting { .. })
    })
    .await?;
    let alice_caller = resolve_caller(&storage, "alice-sub").await?;
    let missed = storage
        .send_room_message(
            &room.room_id,
            &alice_caller,
            &BTreeSet::new(),
            &MessageInput {
                body: "while the hub restarted".into(),
                target: None,
                as_machine: None,
            },
        )
        .await?;
    tokio::time::sleep(GRACE * 2).await;
    // The closed QUIC endpoint drains its connections before releasing the UDP port.
    let mut restarted = None;
    for _ in 0..100 {
        match spawn_hub(&format!("[::1]:{port}"), &storage, &presence).await {
            Ok(s) => {
                restarted = Some(s);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    let server = restarted.ok_or_else(|| anyhow::anyhow!("port {port} was not released"))?;
    let b = until(&bob, "bob reconnects by himself", |s| {
        connected(s) && bodies(s).len() == 6
    })
    .await?;
    assert_eq!(
        b.active_room.unwrap().messages.last().unwrap().seq,
        missed.seq
    );
    until(
        &alice,
        "alice reconnects and sees bob's restored door",
        |s| connected(s) && s.humans.iter().any(|h| h.id == bob_me.usr_id),
    )
    .await?;

    // 7. Closing the door is immediate and survives a reconnect.
    bob.clear_my_presence().await?;
    until(&alice, "bob's door closes at once", |s| {
        !s.humans.iter().any(|h| h.id == bob_me.usr_id)
    })
    .await?;
    bob.suspend().await?;
    bob.resume().await?;
    until(&bob, "bob back online", connected).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !alice
            .snapshot()
            .humans
            .iter()
            .any(|h| h.id == bob_me.usr_id),
        "a closed door is not re-lit by reconnecting"
    );
    assert_eq!(bob.snapshot().my_presence, None);

    // 8. Revocation detected at reconnect: Bob loses an independent room while suspended.
    let side = alice.create_room("Side", None).await?;
    alice.invite_room_member(&side.room_id, "@bob").await?;
    bob.refresh().await?;
    bob.accept_room_invite(&side.room_id).await?;
    bob.select_room(Some(&side.room_id)).await?;
    alice.send_message(&side.room_id, "side note", None).await?;
    let b = until(&bob, "side message", |s| bodies(s).len() == 1).await?;
    let side_seq = b.active_room.unwrap().messages[0].seq;
    bob.mark_active_room_read(side_seq).await?;
    bob.suspend().await?;
    alice.remove_room_member(&side.room_id, "@bob").await?;
    bob.resume().await?;
    event(
        &mut bob_events,
        |e| matches!(e, LobbyEvent::RoomRevoked { room_id } if *room_id == side.room_id),
    )
    .await?;
    let b = until(&bob, "side room purged", |s| {
        connected(s) && s.active_room.is_none()
    })
    .await?;
    assert!(b.rooms.iter().all(|r| r.room_id != side.room_id));
    assert_eq!(bob_cursors.get(&bob_me.usr_id, &side.room_id)?, None);

    // 9. Live revocation: removal from the org purges the active room cache and cursor at once.
    bob.select_room(Some(&room.room_id)).await?;
    until(&bob, "lobby room resubscribed", |s| {
        s.active_room.as_ref().is_some_and(|r| r.subscribed)
    })
    .await?;
    assert!(bob_cursors.get(&bob_me.usr_id, &room.room_id)?.is_some());
    alice
        .remove_org_member("lobby-team", &bob_me.usr_id)
        .await?;
    event(
        &mut bob_events,
        |e| matches!(e, LobbyEvent::RoomRevoked { room_id } if *room_id == room.room_id),
    )
    .await?;
    let b = bob.snapshot();
    assert!(b.active_room.is_none());
    assert!(b.rooms.iter().all(|r| r.room_id != room.room_id));
    assert_eq!(bob_cursors.get(&bob_me.usr_id, &room.room_id)?, None);
    let reopened = FileCursorStore::open(&bob_cursor_path)?;
    assert_eq!(reopened.get(&bob_me.usr_id, &room.room_id)?, None);
    assert!(matches!(
        bob.select_room(Some(&room.room_id)).await,
        Err(chronista_hub_lobby_core::LobbyError::RoomRevoked { .. })
    ));
    // The machine is still enrolled, but Bob's human connection never verified it.
    assert!(bob.room_detail(&room.room_id).await.is_err());

    alice.shutdown().await?;
    bob.shutdown().await?;
    assert_eq!(bob.snapshot().connection, ConnectionStatus::Disconnected);
    assert!(bob.refresh().await.is_err());
    server.shutdown().await?;
    let _ = std::fs::remove_dir_all(bob_cursor_path.parent().unwrap());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_default_presence_persists_explicit_choices_and_reads_front_door_toggle() -> Result<()>
{
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-presence-default").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::new(PresenceConfig {
        grace: GRACE,
        ..PresenceConfig::default()
    });
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();
    let dir = temp_cursor_file("presence-default")
        .parent()
        .unwrap()
        .to_path_buf();
    let prefs_path = dir.join("presence-prefs.json");
    let cursors = Arc::new(FileCursorStore::open(dir.join("cursors.json"))?);
    let prefs = Arc::new(FilePresencePrefStore::open(&prefs_path)?);

    let start = |prefs: Arc<FilePresencePrefStore>| {
        LobbyEngine::start(
            LobbyConfig::new(addr.clone(), Arc::new(StaticToken(user_jwt("carol-sub"))))
                .with_trust(TrustAnchors::SkipVerification)
                .with_cursors(cursors.clone())
                .with_presence_prefs(prefs as Arc<dyn PresencePrefStore>)
                .with_auto_default_presence(true)
                .with_reconnect(ReconnectPolicy {
                    initial: Duration::from_millis(50),
                    max: Duration::from_millis(200),
                    jitter: 0.0,
                }),
        )
    };

    // 1. First launch with no orgs/rooms defaults to Private (not persisted yet).
    let carol = start(prefs.clone());
    let snap = until(&carol, "carol default private", |s| {
        connected(s) && s.my_presence.is_some()
    })
    .await?;
    let me = carol.claim_initial_handle("carol").await?;
    assert_eq!(
        snap.my_presence.as_ref().unwrap().visibility,
        Visibility::Private
    );
    assert_eq!(prefs.get(&me.usr_id)?, None);

    // 2. Creating an org + refresh automatically upgrades unset default to Shared(all groups).
    let org = carol
        .create_organization("carol-org", Some("Carol Org"))
        .await?;
    let snap = until(&carol, "carol upgraded to shared", |s| {
        s.my_presence.as_ref().is_some_and(|p| {
            p.visibility == Visibility::Shared
                && p.audience
                    .as_ref()
                    .is_some_and(|a| a.groups.contains(&org.usr_id))
        })
    })
    .await?;
    assert_eq!(snap.front_door_show_presence, Some(false));

    // Toggle frontdoor show_presence ON and verify LobbySnapshot picks it up on refresh.
    let raw = ProtocolClient::insecure_localhost()?;
    raw.connect_with_credential(&addr, user_jwt("carol-sub").as_bytes())
        .await?;
    let fd = UnisonFrontDoorSession::open(&raw).await?;
    fd.update_front_door(
        "carol",
        &FrontDoorUpdate {
            show_presence: Some(true),
            ..Default::default()
        },
    )
    .await?;
    carol.refresh().await?;
    until(&carol, "front_door_show_presence updated", |s| {
        s.front_door_show_presence == Some(true)
    })
    .await?;

    // 3. Explicit Off persists across engine restart (never auto-re-lit).
    carol.clear_my_presence().await?;
    assert_eq!(prefs.get(&me.usr_id)?, Some(None));
    carol.shutdown().await?;

    let reopened = Arc::new(FilePresencePrefStore::open(&prefs_path)?);
    let carol2 = start(reopened);
    let s2 = until(&carol2, "carol2 stays off", connected).await?;
    assert_eq!(s2.my_presence, None);

    // 4. Logout leave clears live card without overwriting saved Public choice.
    carol2
        .set_my_presence(
            HumanSummary {
                app: Some("hub".into()),
                status_text: Some("back online".into()),
            },
            Visibility::Public,
            None,
        )
        .await?;
    carol2.leave_my_presence_for_logout().await?;
    assert_eq!(carol2.snapshot().my_presence, None);
    carol2.shutdown().await?;

    let reopened2 = Arc::new(FilePresencePrefStore::open(&prefs_path)?);
    let carol3 = start(reopened2);
    let s3 = until(&carol3, "carol3 restores public after logout", |s| {
        connected(s)
            && s.my_presence.as_ref().is_some_and(|p| {
                p.visibility == Visibility::Public
                    && p.summary.status_text.as_deref() == Some("back online")
            })
    })
    .await?;
    assert_eq!(s3.my_presence.unwrap().summary.app.as_deref(), Some("hub"));

    carol3.shutdown().await?;
    let _ = raw.disconnect().await;
    server.shutdown().await?;
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}

#[tokio::test]
async fn corrupt_presence_prefs_fails_closed_without_publishing_shared() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-presence-corrupt-fail-closed").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::new(PresenceConfig {
        grace: GRACE,
        ..PresenceConfig::default()
    });
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();
    let dir = temp_cursor_file("presence-corrupt-fail-closed")
        .parent()
        .unwrap()
        .to_path_buf();
    let prefs_path = dir.join("presence-prefs.json");
    let cursors = Arc::new(FileCursorStore::open(dir.join("cursors.json"))?);

    let start = |prefs: Arc<FilePresencePrefStore>| {
        LobbyEngine::start(
            LobbyConfig::new(
                addr.clone(),
                Arc::new(StaticToken(user_jwt("dave-corrupt-sub"))),
            )
            .with_trust(TrustAnchors::SkipVerification)
            .with_cursors(cursors.clone())
            .with_presence_prefs(prefs as Arc<dyn PresencePrefStore>)
            .with_auto_default_presence(true)
            .with_reconnect(ReconnectPolicy {
                initial: Duration::from_millis(50),
                max: Duration::from_millis(200),
                jitter: 0.0,
            }),
        )
    };

    let setup_prefs = Arc::new(FilePresencePrefStore::open(&prefs_path)?);
    let dave = start(setup_prefs);
    until(&dave, "dave connected", connected).await?;
    dave.claim_initial_handle("dave-corrupt").await?;
    dave.create_organization("dave-org", Some("Dave Org"))
        .await?;
    dave.clear_my_presence().await?;
    dave.shutdown().await?;

    // Corrupt presence-prefs.json and boot twice via open_recovering without calling set().
    std::fs::write(&prefs_path, b"{not json")?;
    for boot in ["boot1", "boot2"] {
        let recovering = Arc::new(FilePresencePrefStore::open_recovering(&prefs_path)?);
        let engine = start(recovering);
        until(&engine, boot, connected).await?;
        engine.refresh().await?;
        assert_eq!(
            engine.snapshot().my_presence,
            None,
            "{boot}: corrupt presence-prefs must stay fail-closed and never publish Shared"
        );
        engine.shutdown().await?;
    }

    server.shutdown().await?;
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}

#[tokio::test]
async fn stale_device_claiming_already_set_handle_refreshes_me() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-engine-stale-handle").await?;
    run_pending_migrations(
        &db,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
    )
    .await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::new(PresenceConfig {
        grace: GRACE,
        ..PresenceConfig::default()
    });
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();

    let dev1 = engine(
        &addr,
        "shared-sub",
        Arc::new(FileCursorStore::open(temp_cursor_file("stale-dev1"))?),
    );
    let dev2 = engine(
        &addr,
        "shared-sub",
        Arc::new(FileCursorStore::open(temp_cursor_file("stale-dev2"))?),
    );

    let s1 = until(&dev1, "dev1 connected", connected).await?;
    let s2 = until(&dev2, "dev2 connected", connected).await?;
    assert_eq!(s1.me.as_ref().and_then(|m| m.handle.as_deref()), None);
    assert_eq!(s2.me.as_ref().and_then(|m| m.handle.as_deref()), None);

    let claimed = dev1.claim_initial_handle("alice").await?;
    assert_eq!(claimed.handle.as_deref(), Some("alice"));

    let err = dev2
        .claim_initial_handle("other")
        .await
        .expect_err("second device must receive already-set error");
    assert!(
        err.to_string()
            .to_ascii_lowercase()
            .contains("handle already set"),
        "unexpected error: {err}"
    );
    assert_eq!(
        dev2.snapshot()
            .me
            .as_ref()
            .and_then(|m| m.handle.as_deref()),
        Some("alice"),
        "stale device must refresh me to unlock Step 2 onboarding"
    );

    dev1.shutdown().await?;
    dev2.shutdown().await?;
    server.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lobby_engine_shutdown_interrupts_stalled_token_refresh_promptly() -> Result<()> {
    struct StalledTokenSource {
        entered: Arc<tokio::sync::Notify>,
    }

    impl chronista_hub_lobby_core::auth::AccessTokenSource for StalledTokenSource {
        fn access_token(&self) -> chronista_hub_lobby_core::auth::TokenFuture<'_> {
            let entered = Arc::clone(&self.entered);
            Box::pin(async move {
                entered.notify_waiters();
                std::future::pending::<Result<String, _>>().await
            })
        }
    }

    let entered = Arc::new(tokio::sync::Notify::new());
    let entered_wait = entered.notified();
    let eng = LobbyEngine::start(
        LobbyConfig::new(
            "127.0.0.1:1",
            Arc::new(StalledTokenSource {
                entered: Arc::clone(&entered),
            }),
        )
        .with_connect_timeout(Duration::from_secs(15)),
    );
    entered_wait.await;

    let res = tokio::time::timeout(Duration::from_millis(500), eng.shutdown()).await;
    assert!(
        matches!(res, Ok(Ok(()))),
        "shutdown must interrupt stalled try_connect promptly, got: {res:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_after_delete_account_stays_disconnected_without_ghost_user() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-deleted-resume").await?;
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &migrations).await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::default();
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();

    let sub = "alice-deleted-resume";
    let eng = engine(
        &addr,
        sub,
        Arc::new(chronista_hub_lobby_core::cursor::MemoryCursorStore::new()),
    );
    until(&eng, "alice connected", |s| connected(s) && s.me.is_some()).await?;

    eng.delete_account().await?;
    assert_eq!(eng.snapshot().connection, ConnectionStatus::Disconnected);
    assert!(storage.get_user_by_sub(sub).await?.is_none());

    // Calling resume() after delete_account() must be a no-op (Phase::Deleted).
    eng.resume().await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(eng.snapshot().connection, ConnectionStatus::Disconnected);
    assert!(
        storage.get_user_by_sub(sub).await?.is_none(),
        "resume after delete_account must not reconnect or recreate a ghost user row"
    );

    eng.shutdown().await?;
    server.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reconnect_and_select_room_resync_block_visibility() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "lobby-block-resync").await?;
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &migrations).await?;
    let storage = Storage::new(db);
    let presence = PresenceHub::default();
    let server = spawn_hub("[::1]:0", &storage, &presence).await?;
    let addr = server.local_addr().to_string();

    let alice = engine(
        &addr,
        "alice-blk-sub",
        Arc::new(FileCursorStore::open(temp_cursor_file("blk-alice"))?),
    );
    let bob = engine(
        &addr,
        "bob-blk-sub",
        Arc::new(FileCursorStore::open(temp_cursor_file("blk-bob"))?),
    );

    until(&alice, "alice connected", connected).await?;
    until(&bob, "bob connected", connected).await?;
    let alice_me = alice.claim_initial_handle("aliceblk").await?;
    let bob_me = bob.claim_initial_handle("bobblk").await?;

    let room = alice.create_room("BlockSync", None).await?;
    alice.invite_room_member(&room.room_id, "@bobblk").await?;
    bob.refresh().await?;
    bob.accept_room_invite(&room.room_id).await?;
    alice.select_room(Some(&room.room_id)).await?;
    bob.select_room(Some(&room.room_id)).await?;

    let first = bob
        .send_message(&room.room_id, "before-block", None)
        .await?;
    until(&alice, "alice sees bob's initial message", |s| {
        bodies(s).contains(&Some("before-block".into()))
    })
    .await?;
    alice.mark_active_room_read(first.seq).await?;

    // Codex R5 #1: While Alice is offline, Bob blocks Alice. On reconnect, Alice's RoomBuffer
    // must be rebuilt from server-filtered history so Bob's past message disappears.
    alice.suspend().await?;
    until(&alice, "alice disconnected", |s| {
        s.connection == ConnectionStatus::Disconnected
    })
    .await?;
    bob.block_user(&alice_me.usr_id).await?;
    alice.resume().await?;
    let a_reconnected = until(&alice, "alice reconnected and rebuilt buffer", |s| {
        connected(s)
            && s.active_room
                .as_ref()
                .is_some_and(|r| r.room_id == room.room_id && r.subscribed)
    })
    .await?;
    assert!(
        a_reconnected
            .active_room
            .as_ref()
            .unwrap()
            .messages
            .iter()
            .all(|m| m.sender_id != bob_me.usr_id),
        "bob's messages must be dropped after reconnecting while blocked"
    );

    // Codex R5 #2: Alice blocks Bob, deselects the room, then both blocks are lifted out-of-band.
    // Re-selecting the room must refresh blocked_users so Bob's new human messages are not dropped.
    alice.block_user(&bob_me.usr_id).await?;
    until(&alice, "alice cached bob in blocked_users", |s| {
        s.blocked_users.iter().any(|u| u.usr_id == bob_me.usr_id)
    })
    .await?;
    alice.select_room(None).await?;
    storage
        .unblock_user(&alice_me.usr_id, &bob_me.usr_id)
        .await?;
    storage
        .unblock_user(&bob_me.usr_id, &alice_me.usr_id)
        .await?;
    alice.select_room(Some(&room.room_id)).await?;
    assert!(
        alice
            .snapshot()
            .blocked_users
            .iter()
            .all(|u| u.usr_id != bob_me.usr_id),
        "select_room must refresh blocked_users"
    );
    bob.send_message(&room.room_id, "after-unblock", None)
        .await?;
    until(&alice, "alice receives bob's post-unblock message", |s| {
        bodies(s).contains(&Some("after-unblock".into()))
    })
    .await?;

    alice.shutdown().await?;
    bob.shutdown().await?;
    server.shutdown().await?;
    Ok(())
}
