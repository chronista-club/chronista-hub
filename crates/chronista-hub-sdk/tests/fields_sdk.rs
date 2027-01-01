// mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe — Field Rust SDK E2E（モック無し実サーバー）

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use base64::Engine;
use chronista_hub_sdk::{
    CreateFieldRequest, FieldEndpoint, FieldJoinRole, FieldLiveness, FieldUpdate, HttpFieldsClient,
    OpenFieldSessionRequest, UnisonFieldsSession, Visibility,
};
use chronista_hub_server::app::{AppState, build_router_with_presence};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::UnisonCert;
use chronista_hub_server::db::{connect_mem, run_pending_migrations};
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::presence::PresenceHub;
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::unison_server::spawn_unison_with_presence;
use serde_json::json;
use tokio::net::TcpListener;
use unison::{ProtocolClient, ServerHandle};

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
        let db = connect_mem("chronista", "fields-sdk-e2e").await?;
        let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        run_pending_migrations(&db, &migrations).await?;
        let storage = Storage::new(db);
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
async fn sdk_creates_field_opens_live_session_and_issues_join_tickets() -> Result<()> {
    let hub = Hub::spawn().await?;
    hub.person("mako", "mako").await?;
    hub.person("viewer", "viewer").await?;

    let mako = hub.client(Some("mako")).await?;
    let mako_fields = UnisonFieldsSession::open(&mako).await?;

    let created = mako_fields
        .create_field(&CreateFieldRequest {
            handle: None,
            slug: "studio".into(),
            title: "Studio Session".into(),
            description: Some("Local field test".into()),
            visibility: Some(Visibility::Public),
            ..Default::default()
        })
        .await?;
    assert_eq!(created.canonical_address, "@mako~studio");
    assert_eq!(created.liveness, FieldLiveness::Offline);

    let jwks = mako_fields.get_jwks().await?;
    assert!(!jwks.keys.is_empty());

    let live = mako_fields
        .open_session(&OpenFieldSessionRequest {
            field: "@mako~studio".into(),
            endpoints: vec![FieldEndpoint::addr("[::1]:7879")],
            occupancy: Some(1),
            performer: Some("@mako".into()),
        })
        .await?;
    assert_eq!(live.liveness, FieldLiveness::Connected);

    let owner_ticket = mako_fields.join_field("@mako~studio").await?;
    assert_eq!(owner_ticket.role, FieldJoinRole::Performer);
    assert_eq!(owner_ticket.endpoints.len(), 1);
    assert_eq!(owner_ticket.endpoints[0].addr, "[::1]:7879");

    let guest = hub.client(None).await?;
    let guest_fields = UnisonFieldsSession::open(&guest).await?;
    let guest_ticket = guest_fields.join_field("@mako~studio").await?;
    assert_eq!(guest_ticket.role, FieldJoinRole::Audience);

    let updated = mako_fields
        .update_field(
            "@mako~studio",
            &FieldUpdate {
                visibility: Some(Visibility::Private),
                ..Default::default()
            },
        )
        .await?;
    assert_eq!(updated.visibility, Visibility::Private);
    assert!(guest_fields.join_field("@mako~studio").await.is_err());

    assert!(mako_fields.close_session("@mako~studio").await?);
    assert!(mako_fields.delete_field("@mako~studio").await?);
    Ok(())
}

#[tokio::test]
async fn http_fields_client_crud_and_app_token_session() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = connect_mem("chronista", "fields-sdk-http").await?;
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &migrations).await?;
    let storage = Storage::new(db.clone());
    let tokens = ProductTokenStore::new(db.clone());
    let presence = PresenceHub::default();
    let router = build_router_with_presence(
        AppState {
            storage: storage.clone(),
            event_log: EventLog::new(db),
            verifier: Arc::new(StubVerifier),
            product_tokens: tokens.clone(),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.18.0".into(),
            moderation: Default::default(),
        },
        presence,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base_url = format!("http://{}", listener.local_addr()?);
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    let mako_id = storage.ensure_user("mako").await?.usr_id;
    storage.claim_handle(&mako_id, "mako").await?;

    let owner_http = HttpFieldsClient::new(&base_url, Some(user_jwt("mako")))?;
    let created = owner_http
        .create_field(&CreateFieldRequest {
            handle: None,
            slug: "club".into(),
            title: "Club Night".into(),
            visibility: Some(Visibility::Public),
            ..Default::default()
        })
        .await?;
    assert_eq!(created.canonical_address, "@mako~club");

    let listed = owner_http.list_fields(Some("mako")).await?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].canonical_address, "@mako~club");

    let updated = owner_http
        .update_field(
            "@mako~club",
            &FieldUpdate {
                title: Some("Club Night Updated".into()),
                ..Default::default()
            },
        )
        .await?;
    assert_eq!(updated.title, "Club Night Updated");

    let host_tok = tokens
        .issue(
            "club-field",
            &["host_field:@mako~club".into()],
            Some(1),
            None,
        )
        .await?;
    let headless_http = HttpFieldsClient::new(&base_url, None)?.with_app_token(host_tok.token);
    let opened = headless_http
        .open_session(&OpenFieldSessionRequest {
            field: "@mako~club".into(),
            endpoints: vec![FieldEndpoint::addr("127.0.0.1:7879")],
            occupancy: Some(4),
            performer: Some("@mako".into()),
        })
        .await?;
    assert_eq!(opened.liveness, FieldLiveness::Connected);
    assert!(opened.audience.is_none() && opened.performer_users.is_none());

    let guest_http = HttpFieldsClient::new(&base_url, None)?;
    let ticket = guest_http.join_field("@mako~club").await?;
    assert_eq!(ticket.role, FieldJoinRole::Audience);
    assert_eq!(ticket.endpoints[0].addr, "127.0.0.1:7879");

    assert!(headless_http.close_session("@mako~club").await?);
    assert_eq!(
        owner_http.get_field("@mako~club").await?.liveness,
        FieldLiveness::Offline
    );
    assert!(owner_http.delete_field("@mako~club").await?);

    // Optional slug auto-naming (Plan 2): public derives from title, private generates f-<6chars>
    let auto_pub = owner_http
        .create_field(&CreateFieldRequest {
            title: "Friday Groove 2027".into(),
            visibility: Some(Visibility::Public),
            ..Default::default()
        })
        .await?;
    assert_eq!(auto_pub.canonical_address, "@mako~friday-groove-2027");
    let auto_priv = owner_http
        .create_field(&CreateFieldRequest {
            title: "Secret Booth".into(),
            visibility: Some(Visibility::Private),
            ..Default::default()
        })
        .await?;
    assert!(auto_priv.slug.starts_with("f-") && auto_priv.slug.len() == 8);
    Ok(())
}
