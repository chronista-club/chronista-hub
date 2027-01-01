mod common;
use common::connect_test;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chronista_hub_server::app::{AppState, build_router};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::consumer::{spawn_consumer, tick};
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::model::{EventEnvelope, EventKind, Resource, Visibility};
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::{Storage, TreeReadOptions};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn migrations_dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../migrations"))
}

fn sample_resource(id: &str, handle: &str) -> Resource {
    Resource {
        id: id.into(),
        r#type: "memories-atlas".into(),
        path: format!("/creo-memories/{id}"),
        handle: handle.into(),
        owner: None,
        visibility: Visibility::Public,
        payload: serde_json::json!({ "title": "Atlas" }),
        created_at: "2026-06-11T00:00:00Z".into(),
        updated_at: "2026-06-11T00:00:00Z".into(),
    }
}

fn sample_event(event_id: &str, idem: &str, res: Resource) -> EventEnvelope {
    EventEnvelope {
        event_id: event_id.into(),
        app_id: "creo-memories".into(),
        kind: EventKind::ResourceCreated,
        resource: res,
        idempotency: idem.into(),
        emitted_at: "2026-06-11T00:00:00Z".into(),
    }
}

const MITO_SUB: &str = "sub|mito";

async fn claim_mito(storage: &Storage) {
    let usr = storage.ensure_user(MITO_SUB).await.unwrap().usr_id;
    let claimed = storage.claim_handle(&usr, "mito").await.unwrap();
    assert!(claimed.is_some());
}

async fn setup_test() -> (Storage, EventLog, ProductTokenStore) {
    let db = connect_test("chronista", "hub").await.unwrap();
    let applied = run_pending_migrations(&db, migrations_dir()).await.unwrap();
    let expected = std::fs::read_dir(migrations_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".surql"))
        .count();
    assert_eq!(
        applied.len(),
        expected,
        "expected every migration applied, got {applied:?}"
    );
    (
        Storage::new(db.clone()),
        EventLog::new(db.clone()),
        ProductTokenStore::new(db),
    )
}

#[tokio::test]
async fn migrations_seed_reserved_handles() {
    let db = connect_test("chronista", "hub").await.unwrap();
    run_pending_migrations(&db, migrations_dir()).await.unwrap();
    let again = run_pending_migrations(&db, migrations_dir()).await.unwrap();
    assert!(
        again.is_empty(),
        "second run should be no-op, got {again:?}"
    );

    let count: Vec<i64> = db
        .conn()
        .query("SELECT VALUE count() FROM user WHERE account_type = 'reserved' GROUP ALL")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    // 004 は 12 件を予約し、017 が chronista-club を公式の団体へ解放する（固定 usr_id）。
    assert_eq!(
        count.first().copied().unwrap_or(0),
        11,
        "reserved handles seeded"
    );
    let club: Vec<String> = db
        .conn()
        .query("SELECT VALUE account_type FROM user WHERE handle = 'chronista-club'")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(club, vec!["organization".to_string()]);
}

#[tokio::test]
async fn storage_crud() {
    let (storage, _log, _pt) = setup_test().await;
    let opts = TreeReadOptions::default();

    storage
        .upsert_resource(&sample_resource("atlas_1", "mito"))
        .await
        .unwrap();
    let got = storage.get_resource_by_id("atlas_1").await.unwrap();
    assert_eq!(got.as_ref().unwrap().handle, "mito");
    assert_eq!(got.unwrap().payload["title"], "Atlas");

    storage
        .upsert_resource(&Resource {
            visibility: Visibility::Private,
            ..sample_resource("atlas_2", "mito")
        })
        .await
        .unwrap();
    assert_eq!(
        storage
            .get_resources_by_handle("mito", &opts)
            .await
            .unwrap()
            .len(),
        1,
        "private resource must be hidden from unauthenticated REST tree"
    );
    let pub_only = storage
        .get_resources_by_handle(
            "mito",
            &TreeReadOptions {
                visibility: Some(Visibility::Public),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(pub_only.len(), 1);
    assert_eq!(pub_only[0].id, "atlas_1");

    let by_path = storage
        .get_resources_by_path("mito", "/creo-memories", &opts)
        .await
        .unwrap();
    assert_eq!(by_path.len(), 1);
    assert_eq!(by_path[0].id, "atlas_1");

    storage
        .upsert_resource(&Resource {
            payload: serde_json::json!({"title":"v2"}),
            ..sample_resource("atlas_1", "mito")
        })
        .await
        .unwrap();
    assert_eq!(
        storage
            .get_resource_by_id("atlas_1")
            .await
            .unwrap()
            .unwrap()
            .payload["title"],
        "v2"
    );
    storage
        .delete_resource(&sample_resource("atlas_1", "mito"))
        .await
        .unwrap();
    assert!(
        storage
            .get_resource_by_id("atlas_1")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn node_register_discover_unregister() {
    let (storage, _log, _pt) = setup_test().await;

    let reg_at = storage
        .register_node(
            Some("nd_test1"),
            "test-node",
            "Test Node",
            &["[2400:4150::1]:32000".to_string()],
            None,
            Visibility::Public,
        )
        .await
        .unwrap();
    assert!(!reg_at.is_empty(), "registered_at should be set");

    let nodes = storage.list_nodes_visible_to(None).await.unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].handle, "test-node");
    assert_eq!(nodes[0].payload["node_id"], "nd_test1");
    assert_eq!(nodes[0].payload["endpoints"][0], "[2400:4150::1]:32000");

    let removed = storage
        .unregister_node(Some("nd_test1"), None, None)
        .await
        .unwrap();
    assert_eq!(removed, 1, "one entry removed");
    assert!(
        storage
            .list_nodes_visible_to(None)
            .await
            .unwrap()
            .is_empty(),
        "registry empty after unregister"
    );

    let removed2 = storage
        .unregister_node(Some("nd_test1"), None, None)
        .await
        .unwrap();
    assert_eq!(removed2, 0, "idempotent: nothing to remove");
}

#[tokio::test]
async fn node_owner_visibility_isolation() {
    let (storage, _log, _pt) = setup_test().await;

    storage
        .register_node(
            Some("nd_a_priv"),
            "a-private",
            "A Private",
            &[],
            Some("usr_a"),
            Visibility::Private,
        )
        .await
        .unwrap();
    storage
        .register_node(
            Some("nd_a_pub"),
            "a-public",
            "A Public",
            &[],
            Some("usr_a"),
            Visibility::Public,
        )
        .await
        .unwrap();
    storage
        .register_node(
            Some("nd_b_priv"),
            "b-private",
            "B Private",
            &[],
            Some("usr_b"),
            Visibility::Private,
        )
        .await
        .unwrap();
    storage
        .register_node(
            Some("nd_legacy"),
            "legacy",
            "Legacy",
            &[],
            None,
            Visibility::Public,
        )
        .await
        .unwrap();

    let seen_by_a = storage.list_nodes_visible_to(Some("usr_a")).await.unwrap();
    let ids_a: Vec<&str> = seen_by_a.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        ids_a,
        vec!["vp-node:nd_a_priv", "vp-node:nd_a_pub", "vp-node:nd_legacy"],
        "A sees own nodes + public only"
    );

    let seen_by_b = storage.list_nodes_visible_to(Some("usr_b")).await.unwrap();
    let ids_b: Vec<&str> = seen_by_b.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        ids_b,
        vec!["vp-node:nd_a_pub", "vp-node:nd_b_priv", "vp-node:nd_legacy"],
        "B sees own nodes + public only"
    );

    let seen_anon = storage.list_nodes_visible_to(None).await.unwrap();
    let ids_anon: Vec<&str> = seen_anon.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        ids_anon,
        vec!["vp-node:nd_a_pub", "vp-node:nd_legacy"],
        "anonymous sees public only"
    );

    let removed = storage
        .unregister_node(Some("nd_a_priv"), None, Some("usr_b"))
        .await
        .unwrap();
    assert_eq!(removed, 0, "B cannot remove A's node");

    let removed = storage
        .unregister_node(Some("nd_a_priv"), None, Some("usr_a"))
        .await
        .unwrap();
    assert_eq!(removed, 1, "owner can remove own node");

    let removed = storage
        .unregister_node(Some("nd_legacy"), None, Some("usr_b"))
        .await
        .unwrap();
    assert_eq!(
        removed, 1,
        "ownerless legacy entry is removable by any user"
    );
}

#[tokio::test]
async fn node_register_hijack_and_delete_guards() {
    let (storage, _log, _pt) = setup_test().await;

    storage
        .register_node(
            Some("nd_x"),
            "x",
            "X",
            &["[2400:4150::1]:32000".to_string()],
            Some("usr_a"),
            Visibility::Private,
        )
        .await
        .unwrap();

    let hijack = storage
        .register_node(
            Some("nd_x"),
            "x-evil",
            "X Evil",
            &["[dead:beef::1]:1".to_string()],
            Some("usr_b"),
            Visibility::Public,
        )
        .await;
    assert!(hijack.is_err(), "B cannot hijack A's node_id via Register");

    let hijack_anon = storage
        .register_node(
            Some("nd_x"),
            "x-anon",
            "X Anon",
            &["[dead:beef::2]:2".to_string()],
            None,
            Visibility::Public,
        )
        .await;
    assert!(
        hijack_anon.is_err(),
        "anonymous cannot hijack A's owned node_id"
    );

    let nodes = storage.list_nodes_visible_to(Some("usr_a")).await.unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].owner.as_deref(), Some("usr_a"));
    assert_eq!(nodes[0].visibility, Visibility::Private);
    assert_eq!(nodes[0].payload["endpoints"][0], "[2400:4150::1]:32000");

    storage
        .register_node(
            Some("nd_x"),
            "x",
            "X",
            &["[2400:4150::1]:33000".to_string()],
            Some("usr_a"),
            Visibility::Public,
        )
        .await
        .unwrap();
    let nodes = storage.list_nodes_visible_to(Some("usr_a")).await.unwrap();
    assert_eq!(
        nodes[0].visibility,
        Visibility::Public,
        "owner self-update ok"
    );
    assert_eq!(nodes[0].payload["endpoints"][0], "[2400:4150::1]:33000");

    let removed = storage
        .unregister_node(Some("nd_x"), None, None)
        .await
        .unwrap();
    assert_eq!(removed, 0, "anonymous cannot delete an owned node");

    storage
        .register_node(
            Some("nd_free"),
            "free",
            "Free",
            &[],
            None,
            Visibility::Public,
        )
        .await
        .unwrap();
    let removed = storage
        .unregister_node(Some("nd_free"), None, None)
        .await
        .unwrap();
    assert_eq!(removed, 1, "anonymous can still clean ownerless entries");
}

#[tokio::test]
async fn rest_read_hides_nonpublic_vp_nodes() {
    let (storage, log, product_tokens) = setup_test().await;
    let opts = TreeReadOptions::default();

    storage
        .register_node(
            Some("nd_pub"),
            "alice",
            "Alice Public",
            &["[2400:4150::1]:32000".to_string()],
            Some("usr_a"),
            Visibility::Public,
        )
        .await
        .unwrap();
    storage
        .register_node(
            Some("nd_priv"),
            "alice",
            "Alice Private",
            &["[2400:4150::9]:32000".to_string()],
            Some("usr_a"),
            Visibility::Private,
        )
        .await
        .unwrap();
    storage
        .upsert_resource(&Resource {
            visibility: Visibility::Private,
            ..sample_resource("atlas_p", "alice")
        })
        .await
        .unwrap();
    storage
        .upsert_resource(&Resource {
            visibility: Visibility::Shared,
            ..sample_resource("atlas_s", "alice")
        })
        .await
        .unwrap();

    let tree = storage
        .get_resources_by_handle("alice", &opts)
        .await
        .unwrap();
    let ids: Vec<&str> = tree.iter().map(|r| r.id.as_str()).collect();
    assert!(ids.contains(&"vp-node:nd_pub"), "public node visible");
    assert!(
        !ids.contains(&"vp-node:nd_priv"),
        "private node hidden from REST tree"
    );
    assert!(
        !ids.contains(&"atlas_p"),
        "private resource hidden from unauthenticated REST tree (SEC-4)"
    );
    assert!(
        !ids.contains(&"atlas_s"),
        "shared resource hidden from unauthenticated REST tree (SEC-4)"
    );

    let by_path = storage
        .get_resources_by_path("alice", "/", &opts)
        .await
        .unwrap();
    assert!(!by_path.iter().any(|r| r.id == "vp-node:nd_priv"));
    assert!(!by_path.iter().any(|r| r.id == "atlas_p"));
    assert!(!by_path.iter().any(|r| r.id == "atlas_s"));

    assert!(
        storage
            .get_resource_by_id("vp-node:nd_priv")
            .await
            .unwrap()
            .is_none(),
        "private node hidden by id"
    );
    assert!(
        storage
            .get_resource_by_id("vp-node:nd_pub")
            .await
            .unwrap()
            .is_some(),
        "public node readable by id"
    );
    assert!(
        storage
            .get_resource_by_id("atlas_p")
            .await
            .unwrap()
            .is_none(),
        "private resource hidden by id (SEC-4)"
    );
    assert!(
        storage
            .get_resource_by_id("atlas_s")
            .await
            .unwrap()
            .is_none(),
        "shared resource hidden by id (SEC-4)"
    );

    // HTTP 経由で ?visibility=private / ?visibility=shared や id 直指定でも非公開リソースが漏れないこと。
    let router = build_router(AppState {
        storage: storage.clone(),
        event_log: log,
        verifier: Arc::new(StubVerifier),
        product_tokens,
        admin_key: None,
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    });
    for vis in ["private", "shared"] {
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/tree/@alice?visibility={vis}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["resources"], serde_json::json!([]), "{vis}: {body}");
    }
    for hidden_id in ["atlas_p", "atlas_s", "vp-node:nd_priv"] {
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/resources/{hidden_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{hidden_id}");
    }
}

#[tokio::test]
async fn rest_read_hides_nonpublic_legacy_vp_world_rows() {
    let (storage, _log, _pt) = setup_test().await;
    let opts = TreeReadOptions::default();

    let legacy = |id: &str, visibility| Resource {
        id: id.into(),
        r#type: "vp-world".into(),
        path: format!("/vp/{id}"),
        handle: "vp-disco".into(),
        owner: None,
        visibility,
        payload: serde_json::json!({
            "name": "legacy",
            "wld_id": "wld_x",
            "endpoints": ["[2400:4150::9]:32000"],
        }),
        created_at: "2026-07-11T00:00:00Z".into(),
        updated_at: "2026-07-23T00:00:00Z".into(),
    };
    // イベント経路は vp-world を書けないので、旧版が残した行は DB へ直接置く。
    for row in [
        legacy("vp-world:wld_priv", Visibility::Private),
        legacy("vp-world:wld_pub", Visibility::Public),
    ] {
        let mut content = serde_json::to_value(&row).unwrap();
        let id = content.as_object_mut().unwrap().remove("id").unwrap();
        content["rid"] = id;
        storage
            .db()
            .conn()
            .query("CREATE type::record('hub_resource', $rid) CONTENT $content")
            .bind(("rid", row.id.clone()))
            .bind(("content", content))
            .await
            .unwrap()
            .check()
            .unwrap();
    }

    let tree = storage
        .get_resources_by_handle("vp-disco", &opts)
        .await
        .unwrap();
    let ids: Vec<&str> = tree.iter().map(|r| r.id.as_str()).collect();
    assert!(
        !ids.contains(&"vp-world:wld_priv"),
        "private legacy row hidden from REST tree"
    );
    assert!(
        ids.contains(&"vp-world:wld_pub"),
        "public legacy row visible"
    );

    let by_path = storage
        .get_resources_by_path("vp-disco", "/", &opts)
        .await
        .unwrap();
    assert!(
        !by_path.iter().any(|r| r.id == "vp-world:wld_priv"),
        "private legacy row hidden from path read"
    );

    assert!(
        storage
            .get_resource_by_id("vp-world:wld_priv")
            .await
            .unwrap()
            .is_none(),
        "private legacy row hidden by id"
    );
}

#[tokio::test]
async fn event_log_append_and_dedup() {
    let (_storage, log, _pt) = setup_test().await;
    let res = sample_resource("atlas_1", "mito");

    assert!(
        log.append(&sample_event("ev_1", "i1", res.clone()))
            .await
            .unwrap()
            .accepted
    );
    let dup = log
        .append(&sample_event("ev_2", "i1", res.clone()))
        .await
        .unwrap();
    assert!(!dup.accepted);
    assert!(dup.reason.unwrap().contains("idempotency"));
    let dup2 = log
        .append(&sample_event("ev_1", "i2", res.clone()))
        .await
        .unwrap();
    assert!(!dup2.accepted);
    assert!(dup2.reason.unwrap().contains("event_id"));

    let pending = log.unprocessed(None).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].envelope.event_id, "ev_1");

    log.mark_processed("ev_1").await.unwrap();
    assert_eq!(log.unprocessed(None).await.unwrap().len(), 0);
}

#[tokio::test]
async fn event_log_dlq_after_max_retries() {
    let (_storage, log, _pt) = setup_test().await;
    log.append(&sample_event("ev_x", "ix", sample_resource("a", "mito")))
        .await
        .unwrap();

    log.record_failure("ev_x", "boom", 5).await.unwrap();
    assert_eq!(log.unprocessed(None).await.unwrap().len(), 1);

    for _ in 0..4 {
        log.record_failure("ev_x", "boom", 5).await.unwrap();
    }
    assert_eq!(log.unprocessed(None).await.unwrap().len(), 0);
}

#[tokio::test]
async fn consumer_applies_event_to_storage() {
    let (storage, log, _pt) = setup_test().await;
    log.append(&sample_event(
        "ev_1",
        "i1",
        sample_resource("atlas_1", "mito"),
    ))
    .await
    .unwrap();

    let (processed, errors) = tick(&log, &storage, 100).await;
    assert_eq!((processed, errors), (1, 0));

    let got = storage.get_resource_by_id("atlas_1").await.unwrap();
    assert_eq!(got.unwrap().handle, "mito");
}

#[tokio::test]
async fn http_publish_then_read() {
    let (storage, log, product_tokens) = setup_test().await;
    claim_mito(&storage).await;
    let consumer = spawn_consumer(log.clone(), storage.clone(), 50);
    let state = AppState {
        storage,
        event_log: log,
        verifier: Arc::new(StubVerifier),
        product_tokens,
        admin_key: None,
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    };
    let router = build_router(state);

    let body = serde_json::to_string(&serde_json::json!({
        "event_id": "ev_http_1",
        "app_id": "creo-memories",
        "kind": "resource.created",
        "idempotency": "idem_http_1",
        "emitted_at": "2026-06-11T00:00:00Z",
        "actor_sub": MITO_SUB,
        "resource": sample_resource("atlas_http", "mito"),
    }))
    .unwrap();
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/events")
                .header("x-app-token", "app:creo-memories:register_resource")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED);

    let mut found = false;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        let r = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/tree/@mito")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if v["resources"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false)
        {
            assert_eq!(v["resources"][0]["id"], "atlas_http");
            assert_eq!(v["resources"][0]["createdAt"], "2026-06-11T00:00:00Z");
            found = true;
            break;
        }
    }
    assert!(
        found,
        "resource should appear in tree after consumer applies event"
    );

    let unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/events")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    consumer.stop().await;
}

// RocksDB の LOCK が同一プロセスで解放されないため、再起動の永続化検証は binary E2E で行う。

#[tokio::test]
async fn product_token_issue_verify_revoke() {
    let (_storage, _log, pt) = setup_test().await;

    let issued = pt
        .issue(
            "creo-memories",
            &["register_resource".into()],
            None,
            Some("test".into()),
        )
        .await
        .unwrap();
    assert!(issued.token.starts_with("cht_"));

    let p = pt.verify(&issued.token).await.unwrap();
    match p {
        Some(chronista_hub_server::auth::Principal::App { app_id, scopes }) => {
            assert_eq!(app_id, "creo-memories");
            assert_eq!(scopes, vec!["register_resource".to_string()]);
        }
        other => panic!("expected App principal, got {other:?}"),
    }

    assert!(pt.verify("cht_deadbeef").await.unwrap().is_none());
    assert!(pt.verify("not-a-token").await.unwrap().is_none());

    assert!(pt.revoke("creo-memories", &issued.token_id).await.unwrap());
    assert!(pt.verify(&issued.token).await.unwrap().is_none());
    assert!(!pt.revoke("creo-memories", &issued.token_id).await.unwrap());
    let issued2 = pt.issue("creo-memories", &[], None, None).await.unwrap();
    assert!(!pt.revoke("other-app", &issued2.token_id).await.unwrap());
    assert!(pt.verify(&issued2.token).await.unwrap().is_some());
}

#[tokio::test]
async fn product_token_rotate_overlap() {
    let (_storage, _log, pt) = setup_test().await;

    let old = pt
        .issue("vp", &["register_resource".into()], None, None)
        .await
        .unwrap();
    let new = pt
        .rotate("vp", &["register_resource".into()], None)
        .await
        .unwrap();

    assert!(pt.verify(&old.token).await.unwrap().is_some());
    assert!(pt.verify(&new.token).await.unwrap().is_some());

    let metas = pt.list("vp").await.unwrap();
    assert_eq!(metas.len(), 2);
    let old_meta = metas.iter().find(|m| m.token_id == old.token_id).unwrap();
    let new_meta = metas.iter().find(|m| m.token_id == new.token_id).unwrap();
    assert!(
        old_meta.expires_at < new_meta.expires_at,
        "rotated-out token must expire before the new one: {} vs {}",
        old_meta.expires_at,
        new_meta.expires_at
    );
}

#[tokio::test]
async fn admin_endpoints_gated_and_issue_flow() {
    let (storage, log, product_tokens) = setup_test().await;
    claim_mito(&storage).await;

    let state_no_admin = AppState {
        storage: storage.clone(),
        event_log: log.clone(),
        verifier: Arc::new(StubVerifier),
        product_tokens: product_tokens.clone(),
        admin_key: None,
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    };
    let router = build_router(state_no_admin);
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/apps/creo-memories/tokens")
                .header("x-admin-key", "whatever")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let state = AppState {
        storage,
        event_log: log,
        verifier: Arc::new(StubVerifier),
        product_tokens,
        admin_key: Some("sekrit-admin".into()),
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    };
    let router = build_router(state);

    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/apps/creo-memories/tokens")
                .header("x-admin-key", "wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/apps/creo-memories/tokens")
                .header("x-admin-key", "sekrit-admin")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"scopes":["register_resource"]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let issued: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let token = issued["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("cht_"));

    let now = "2026-06-12T00:00:00Z";
    let event = serde_json::json!({
        "event_id": "ev_pt_1", "app_id": "creo-memories", "kind": "resource.created",
        "idempotency": "idem_pt_1", "emitted_at": now,
        "actor_sub": MITO_SUB,
        "resource": sample_resource("atlas_pt", "mito"),
    });
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/events")
                .header("x-app-token", &token)
                .header("content-type", "application/json")
                .body(Body::from(event.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED);

    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/apps/creo-memories/tokens")
                .header("x-admin-key", "sekrit-admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let listed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let token_id = listed["tokens"][0]["token_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        listed["tokens"][0].get("token").is_none(),
        "plaintext must not be listed"
    );

    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/v1/apps/creo-memories/tokens/{token_id}"))
                .header("x-admin-key", "sekrit-admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/events")
                .header("x-app-token", &token)
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "revoked token must be rejected"
    );
}

#[tokio::test]
async fn product_token_rotate_inherits_scopes_when_empty() {
    let (_storage, _log, pt) = setup_test().await;

    pt.issue(
        "gfp",
        &["register_resource".into(), "events.read".into()],
        None,
        None,
    )
    .await
    .unwrap();
    let rotated = pt.rotate("gfp", &[], None).await.unwrap();
    assert_eq!(
        rotated.scopes,
        vec!["register_resource".to_string(), "events.read".to_string()]
    );

    let rotated2 = pt.rotate("gfp", &["only.this".into()], None).await.unwrap();
    assert_eq!(rotated2.scopes, vec!["only.this".to_string()]);
}
