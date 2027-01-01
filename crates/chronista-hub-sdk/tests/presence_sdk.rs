// mem_1ChqHRE7ozQNHJTrHMJsk3 — 共通 Rust SDK の HTTP/SSE・Unison 統合テスト（モック無し実サーバー接続）。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use chronista_hub_sdk::{
    Audience, ClubFieldSummary, HttpPresenceClient, HumanSummary, Liveness, MachineSummary,
    PresenceCard, PresenceDelta, PresenceKind, PresenceStreamEvent, PresenceSummary,
    PresenceUpsertRequest, UnisonPresenceSession, UnisonPresenceSubscription, Visibility,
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
        let db = connect_mem("chronista", "sdk-test").await?;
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

#[test]
fn presence_card_reads_the_identity_and_accepts_older_hubs() {
    let mut raw = json!({
        "kind": "human", "id": "usr_a", "owner": "usr_a", "visibility": "public",
        "summary": {}, "liveness": "connected", "updatedAt": 1,
    });
    let old = PresenceCard::from_value(raw.clone()).unwrap();
    assert_eq!((old.handle, old.display_name), (None, None));
    raw["handle"] = json!("alice");
    raw["displayName"] = json!("Alice");
    let card = PresenceCard::from_value(raw).unwrap();
    assert_eq!(card.handle.as_deref(), Some("alice"));
    assert_eq!(card.display_name.as_deref(), Some("Alice"));
}

#[tokio::test]
async fn http_client_upserts_lists_streams_sse_and_leaves() -> Result<()> {
    let hub = LiveHub::spawn(PresenceConfig::default()).await?;
    let alice_usr = hub.storage.ensure_user("sub|alice").await?.usr_id;
    let bob_usr = hub.storage.ensure_user("sub|bob").await?.usr_id;
    let _carol_usr = hub.storage.ensure_user("sub|carol").await?.usr_id;

    let alice = HttpPresenceClient::new(&hub.http_url, Some(user_jwt("sub|alice")))?;
    let bob = HttpPresenceClient::new(&hub.http_url, Some(user_jwt("sub|bob")))?;
    let carol = HttpPresenceClient::new(&hub.http_url, Some(user_jwt("sub|carol")))?;
    let anon = HttpPresenceClient::new(&hub.http_url, None)?;

    let field = alice
        .upsert(
            &PresenceUpsertRequest::club_field(
                "fld_midnight",
                ClubFieldSummary {
                    title: Some("Midnight Techno #4".into()),
                    occupancy: Some(12),
                    performer: Some("@mako".into()),
                    endpoint: Some("quic://field.example:9443".into()),
                },
            )
            .public(),
        )
        .await?;
    assert_eq!(field.kind, PresenceKind::ClubField);
    assert_eq!(field.id, "fld_midnight");
    assert_eq!(field.owner, alice_usr);
    assert_eq!(field.liveness, Liveness::Connected);
    assert_eq!(
        field.summary,
        PresenceSummary::ClubField(ClubFieldSummary {
            title: Some("Midnight Techno #4".into()),
            occupancy: Some(12),
            performer: Some("@mako".into()),
            endpoint: Some("quic://field.example:9443".into()),
        })
    );

    // Anonymous SSE subscriber sees the public ClubField snapshot, then receives Removed when downgraded to Shared(bob).
    let mut bob_sse = bob.subscribe(None).await?;
    let mut carol_sse = carol.subscribe(None).await?;
    let snap = timeout(WAIT, carol_sse.next_event())
        .await??
        .expect("snapshot");
    assert!(matches!(snap, PresenceStreamEvent::Snapshot(ref cards) if cards.len() == 1));
    let _ = timeout(WAIT, bob_sse.next_event())
        .await??
        .expect("bob snapshot");

    // Downgrade public -> shared with bob only: carol immediately receives Removed, bob receives Upserted!
    alice
        .upsert(
            &PresenceUpsertRequest::club_field(
                "fld_midnight",
                ClubFieldSummary {
                    title: Some("VIP Afterhours".into()),
                    occupancy: Some(18),
                    performer: Some("@mako".into()),
                    endpoint: None,
                },
            )
            .shared_with(Audience {
                users: vec![bob_usr.clone()],
                ..Default::default()
            }),
        )
        .await?;

    let carol_ev = timeout(WAIT, carol_sse.next_event())
        .await??
        .expect("removed");
    assert_eq!(
        carol_ev,
        PresenceStreamEvent::Removed {
            kind: PresenceKind::ClubField,
            id: "fld_midnight".into()
        }
    );
    assert!(anon.list(None).await?.is_empty());
    assert!(carol.list(None).await?.is_empty());

    let bob_ev = timeout(WAIT, bob_sse.next_event())
        .await??
        .expect("upserted");
    match bob_ev {
        PresenceStreamEvent::Upserted(card) => {
            assert_eq!(card.visibility, Visibility::Shared);
            assert!(
                card.audience.is_none(),
                "non-owner never receives audience list"
            );
            assert_eq!(
                card.summary,
                PresenceSummary::ClubField(ClubFieldSummary {
                    title: Some("VIP Afterhours".into()),
                    occupancy: Some(18),
                    performer: Some("@mako".into()),
                    endpoint: None,
                })
            );
        }
        other => panic!("expected Upserted for bob, got {other:?}"),
    }

    assert!(alice.leave(PresenceKind::ClubField, "fld_midnight").await?);
    let bob_removed = timeout(WAIT, bob_sse.next_event())
        .await??
        .expect("bob removed");
    assert_eq!(
        bob_removed,
        PresenceStreamEvent::Removed {
            kind: PresenceKind::ClubField,
            id: "fld_midnight".into()
        }
    );

    hub.shutdown().await
}

#[tokio::test]
async fn unison_sdk_shares_verified_machine_and_cross_notifies_http() -> Result<()> {
    let hub = LiveHub::spawn(PresenceConfig {
        grace: Duration::from_millis(350),
        lease: Duration::from_secs(60),
    })
    .await?;

    // Bob connects via Unison and registers nd_bob on `nodes`, verifying nd_bob on this connection.
    let bob_quic = ProtocolClient::insecure_localhost()?;
    bob_quic
        .connect_with_credential(&hub.unison_addr, user_jwt("sub|bob").as_bytes())
        .await?;
    let bob_nodes: UnisonChannel = bob_quic.open_channel("nodes").await?;
    let _: Value = bob_nodes
        .request(
            "Register",
            &json!({ "node_id": "nd_bob", "handle": "bob-machine" }),
        )
        .await?;

    // Bob subscribes to presence over the SAME ProtocolClient via SDK.
    let (initial, mut bob_sub) = UnisonPresenceSubscription::subscribe(&bob_quic, None).await?;
    assert!(initial.iter().any(|c| c.id == "nd_bob"));

    // Alice connects via Unison SDK and publishes a Machine shared ONLY with machine "nd_bob".
    let alice_quic = ProtocolClient::insecure_localhost()?;
    alice_quic
        .connect_with_credential(&hub.unison_addr, user_jwt("sub|alice").as_bytes())
        .await?;
    let alice_session = UnisonPresenceSession::open(&alice_quic).await?;
    let machine_card = alice_session
        .upsert(
            &PresenceUpsertRequest::machine(
                "nd_alice_studio",
                MachineSummary {
                    name: Some("mako-studio".into()),
                    active_lanes: Some(2),
                    lanes: vec!["chronista-hub".into(), "floor-burst".into()],
                    has_machine_agent: Some(true),
                    endpoints: vec![],
                },
            )
            .shared_with(Audience {
                machines: vec!["nd_bob".into()],
                ..Default::default()
            }),
        )
        .await?;
    assert_eq!(machine_card.visibility, Visibility::Shared);

    // Bob's Unison subscription receives nd_alice_studio because nd_bob is verified on Bob's connection!
    let ev = timeout(WAIT, bob_sub.next_event())
        .await??
        .expect("bob delta");
    assert!(
        matches!(ev, PresenceDelta::Upserted(ref c) if c.id == "nd_alice_studio" && c.liveness == Liveness::Connected)
    );

    // Meanwhile, Bob over HTTP (where no machine is verified on the connection) CANNOT see nd_alice_studio!
    let bob_http = HttpPresenceClient::new(&hub.http_url, Some(user_jwt("sub|bob")))?;
    assert!(
        bob_http
            .list(Some(PresenceKind::Machine))
            .await?
            .iter()
            .all(|c| c.id != "nd_alice_studio")
    );

    // Alice also publishes a public Human card via Unison SDK; HTTP client sees it immediately (shared PresenceHub).
    alice_session
        .upsert(
            &PresenceUpsertRequest::human(HumanSummary {
                app: Some("bikeboy".into()),
                status_text: Some("ライド中".into()),
            })
            .public(),
        )
        .await?;
    let humans = bob_http.list(Some(PresenceKind::Human)).await?;
    assert_eq!(humans.len(), 1);
    assert_eq!(
        humans[0].summary,
        PresenceSummary::Human(HumanSummary {
            app: Some("bikeboy".into()),
            status_text: Some("ライド中".into()),
        })
    );

    // Alice drops Unison connection abruptly without Leave -> enters Grace, then expires to Removed.
    drop(alice_session);
    alice_quic.disconnect().await?;

    let mut saw_grace = false;
    let mut saw_removed = false;
    timeout(WAIT, async {
        while !(saw_grace && saw_removed) {
            if let Some(delta) = bob_sub.next_event().await? {
                match delta {
                    PresenceDelta::Upserted(c)
                        if c.id == "nd_alice_studio" && c.liveness == Liveness::Grace =>
                    {
                        saw_grace = true;
                    }
                    PresenceDelta::Removed { id, .. } if id == "nd_alice_studio" => {
                        saw_removed = true;
                    }
                    _ => {}
                }
            }
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;

    bob_sub.close().await?;
    bob_quic.disconnect().await?;
    hub.shutdown().await
}
