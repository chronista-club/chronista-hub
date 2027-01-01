mod common;
use common::connect_test;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use chronista_hub_server::app::{AppState, build_router};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn router() -> axum::Router {
    router_with_db().await.0
}

async fn router_with_db() -> (axum::Router, chronista_hub_server::db::Db) {
    let db = connect_test("chronista", "hub").await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    let r = build_router(AppState {
        storage: Storage::new(db.clone()),
        event_log: EventLog::new(db.clone()),
        verifier: Arc::new(StubVerifier),
        product_tokens: ProductTokenStore::new(db.clone()),
        admin_key: None,
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    });
    (r, db)
}

fn user_jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

async fn send(router: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let v = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (status, v)
}

async fn get(router: &axum::Router, uri: &str, sub: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::builder().uri(uri);
    if let Some(s) = sub {
        req = req.header("authorization", format!("Bearer {}", user_jwt(s)));
    }
    send(router, req.body(Body::empty()).unwrap()).await
}

async fn claim(router: &axum::Router, sub: Option<&str>, body: Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("PUT")
        .uri("/v1/me/handle")
        .header("content-type", "application/json");
    if let Some(s) = sub {
        req = req.header("authorization", format!("Bearer {}", user_jwt(s)));
    }
    send(router, req.body(Body::from(body.to_string())).unwrap()).await
}

async fn patch_me(router: &axum::Router, sub: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("PATCH")
        .uri("/v1/me")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {}", user_jwt(sub)));
    send(router, req.body(Body::from(body.to_string())).unwrap()).await
}

const MITO: &str = "google-oauth2|1234567890";
const MAKO: &str = "apple|0987654321";

#[tokio::test]
async fn me_needs_a_user_token() {
    let r = router().await;
    let (status, _) = get(&r, "/v1/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = claim(&r, None, json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

async fn fresh_db() -> chronista_hub_server::db::Db {
    let db = connect_test("chronista", "hub").await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    db
}

#[tokio::test]
async fn app_tokens_and_product_tokens_are_not_users() {
    let db = fresh_db().await;
    let pt = ProductTokenStore::new(db.clone());
    let issued = pt.issue("creo-memories", &[], None, None).await.unwrap();
    let r = build_router(AppState {
        storage: Storage::new(db.clone()),
        event_log: EventLog::new(db.clone()),
        verifier: Arc::new(StubVerifier),
        product_tokens: pt,
        admin_key: None,
        issuer: "https://id.creo-memories.in/".into(),
        settings: None,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    });
    let req = Request::builder()
        .uri("/v1/me")
        .header("x-app-token", "app:creo-memories:register_resource")
        .body(Body::empty())
        .unwrap();
    let (status, _) = send(&r, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let req = Request::builder()
        .uri("/v1/me")
        .header("authorization", format!("Bearer {}", issued.token))
        .body(Body::empty())
        .unwrap();
    let (status, _) = send(&r, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_lost_claim_never_returns_someone_elses_row() {
    let st = Storage::new(fresh_db().await);
    let mito = st.ensure_user(MITO).await.unwrap();
    let mako = st.ensure_user(MAKO).await.unwrap();
    assert!(
        st.claim_handle(&mako.usr_id, "foo")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        st.claim_handle(&mito.usr_id, "foo")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        st.claim_handle(&mito.usr_id, "bar")
            .await
            .unwrap()
            .is_some()
    );
    let again = st.claim_handle(&mito.usr_id, "baz").await.unwrap();
    assert!(again.is_none(), "{again:?}");
    let me = st.get_user_by_id(&mito.usr_id).await.unwrap().unwrap();
    assert_eq!(me.handle.as_deref(), Some("bar"));
    assert_eq!(me.creo_sub.as_deref(), Some(MITO));
}

#[tokio::test]
async fn concurrent_first_contact_converges_on_one_row() {
    let st = Storage::new(fresh_db().await);
    let (a, b, c) = tokio::join!(
        st.ensure_user(MITO),
        st.ensure_user(MITO),
        st.ensure_user(MITO)
    );
    let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
    assert_eq!(a.usr_id, b.usr_id);
    assert_eq!(b.usr_id, c.usr_id);
}

#[tokio::test]
async fn first_contact_puts_me_on_the_roster_without_a_handle() {
    let r = router().await;
    let (status, me) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    let usr_id = me["usrId"].as_str().unwrap().to_string();
    assert!(usr_id.starts_with("usr_"), "{usr_id}");
    assert!(usr_id.len() > 8, "{usr_id}");
    assert!(me["handle"].is_null());
    assert!(me["canonicalPath"].is_null());
    assert!(me["displayName"].is_null());
    assert_eq!(me["creoSub"], MITO);

    let (_, again) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(again["usrId"], usr_id);

    let (status, mako) = get(&r, "/v1/me", Some(MAKO)).await;
    assert_eq!(status, StatusCode::OK, "{mako}");
    assert_ne!(mako["usrId"], usr_id);
    assert!(mako["handle"].is_null());
}

#[tokio::test]
async fn display_name_can_be_set_before_claiming_a_handle() {
    let r = router().await;
    let (status, v) = patch_me(&r, MITO, json!({ "displayName": "みと" })).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["displayName"], "みと");
    assert!(v["handle"].is_null());
    let (_, me) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(me["displayName"], "みと");

    let (status, v) = patch_me(&r, MAKO, json!({ "displayName": "みと" })).await;
    assert_eq!(status, StatusCode::OK, "{v}");

    let (status, v) = patch_me(&r, MITO, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["displayName"], "みと");
    let (_, v) = patch_me(&r, MITO, json!({ "displayName": null })).await;
    assert!(v["displayName"].is_null(), "{v}");
    patch_me(&r, MITO, json!({ "displayName": "みと" })).await;
    let (_, v) = patch_me(&r, MITO, json!({ "displayName": "  " })).await;
    assert!(v["displayName"].is_null(), "{v}");
    let (status, _) = patch_me(&r, MITO, json!({ "displayName": "x".repeat(81) })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = patch_me(&r, MITO, json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn claiming_a_handle_keeps_the_usr_id() {
    let r = router().await;
    let (_, before) = get(&r, "/v1/me", Some(MITO)).await;
    let usr_id = before["usrId"].as_str().unwrap().to_string();
    patch_me(&r, MITO, json!({ "displayName": "みと" })).await;

    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    assert_eq!(v["usrId"], usr_id);
    assert_eq!(v["handle"], "mito");
    assert_eq!(v["displayName"], "みと");
    assert_eq!(v["canonicalPath"], "/@mito");

    let (status, me) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["handle"], "mito");
    assert_eq!(me["usrId"], usr_id);

    let (status, pub_) = get(&r, "/v1/users/@mito", None).await;
    assert_eq!(status, StatusCode::OK, "{pub_}");
    assert_eq!(pub_["usrId"], usr_id);
    assert_eq!(pub_["handle"], "mito");
    assert_eq!(pub_["displayName"], "みと");
    assert_eq!(pub_["canonicalPath"], "/@mito");
    assert!(pub_.get("creoSub").is_none());
    assert!(pub_.get("email").is_none());
    let (status, _) = get(&r, "/v1/users/mito", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get(&r, "/v1/users/@Mito", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn claiming_without_prior_contact_also_works() {
    let r = router().await;
    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    assert!(v["usrId"].as_str().unwrap().starts_with("usr_"));
}

#[tokio::test]
async fn unknown_handle_is_404() {
    let r = router().await;
    let (status, _) = get(&r, "/v1/users/@nobody", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_taken_handle_cannot_be_claimed_by_someone_else() {
    let r = router().await;
    let (status, _) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, v) = claim(&r, Some(MAKO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{v}");
    let (status, v) = claim(&r, Some(MAKO), json!({ "handle": "MITO" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{v}");
    let (_, me) = get(&r, "/v1/me", Some(MAKO)).await;
    assert!(me["usrId"].is_string());
    assert!(me["handle"].is_null());
}

#[tokio::test]
async fn reserved_handles_cannot_be_claimed() {
    let r = router().await;
    for h in ["chronista", "creo", "vp", "chronista-hub"] {
        let (status, v) = claim(&r, Some(MITO), json!({ "handle": h })).await;
        assert_eq!(status, StatusCode::CONFLICT, "{h} → {v}");
    }
    let (status, _) = get(&r, "/v1/users/@chronista", None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "reserved rows are not public users"
    );
}

#[tokio::test]
async fn the_same_handle_again_is_idempotent() {
    let r = router().await;
    let (status, first) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, again) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["usrId"], first["usrId"]);
    assert!(
        again["reservedHandle"].is_null(),
        "no rename happened: {again}"
    );
}

async fn after_the_cooldown(db: &chronista_hub_server::db::Db, usr_id: &str) {
    db.conn()
        .query("UPDATE user SET handle_changed_at = time::now() - 31d WHERE usr_id = $usr_id")
        .bind(("usr_id", usr_id.to_string()))
        .await
        .unwrap()
        .check()
        .unwrap();
}

async fn after_the_reserve(db: &chronista_hub_server::db::Db, handle: &str) {
    db.conn()
        .query("UPDATE type::record('handle_reserve', $h) SET expires_at = time::now() - 1d")
        .bind(("h", handle.to_string()))
        .await
        .unwrap()
        .check()
        .unwrap();
}

#[tokio::test]
async fn renaming_keeps_the_usr_id_and_reserves_the_old_handle() {
    let (r, db) = router_with_db().await;
    let (_, first) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    let (status, me) = claim(&r, Some(MITO), json!({ "handle": "mito-2" })).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["usrId"], first["usrId"]);
    assert_eq!(me["handle"], "mito-2");
    assert_eq!(me["canonicalPath"], "/@mito-2");
    assert_eq!(me["reservedHandle"]["handle"], "mito", "{me}");
    assert!(me["reservedHandle"]["expiresAt"].is_string(), "{me}");
    assert!(me["handleChangedAt"].is_string(), "{me}");
    let stored_new_handles: Vec<String> = db
        .conn()
        .query("SELECT VALUE new_handle FROM handle_reserve WHERE handle = 'mito'")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(stored_new_handles, vec!["mito-2"]);
    db.conn()
        .query("UPDATE handle_reserve SET new_handle = 'stale-target' WHERE handle = 'mito'")
        .await
        .unwrap()
        .check()
        .unwrap();
    let (status, pub_new) = get(&r, "/v1/users/@mito-2", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pub_new["usrId"], first["usrId"]);
    let resp = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/users/@mito")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(resp.headers()["location"], "/v1/users/@mito-2");
    assert_eq!(
        resp.headers()["cache-control"],
        "no-store",
        "the 301 has an end date"
    );
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["handle"], "mito-2");
    assert_eq!(v["canonicalPath"], "/@mito-2");
    assert_eq!(v["movedFrom"], "mito");
}

#[tokio::test]
async fn a_reserved_handle_is_not_claimable_by_others_until_it_expires() {
    let (r, db) = router_with_db().await;
    claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    claim(&r, Some(MITO), json!({ "handle": "mito-2" })).await;
    let (status, v) = claim(&r, Some(MAKO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{v}");
    claim(&r, Some(MAKO), json!({ "handle": "mako" })).await;
    let (status, v) = claim(&r, Some(MAKO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{v}");
    after_the_reserve(&db, "mito").await;
    let (status, mako) = claim(&r, Some(MAKO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::OK, "{mako}");
    assert_eq!(mako["handle"], "mito");
    let (status, p) = get(&r, "/v1/users/@mito", None).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(
        p["usrId"], mako["usrId"],
        "the old address now belongs to its new owner"
    );
}

#[tokio::test]
async fn renaming_again_within_30_days_is_refused() {
    let (r, db) = router_with_db().await;
    claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    let (_, me) = claim(&r, Some(MITO), json!({ "handle": "mito-2" })).await;
    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "mito-3" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["reason"], "cooldown");
    assert!(v["until"].is_string(), "{v}");
    let (_, now) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(now["handle"], "mito-2");
    assert_eq!(now["reservedHandle"]["handle"], "mito");
    after_the_cooldown(&db, me["usrId"].as_str().unwrap()).await;
    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "mito-3" })).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["reservedHandle"]["handle"], "mito-2");
    let (status, _) = get(&r, "/v1/users/@mito", None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the older reserve is dropped"
    );
    let (status, mako) = claim(&r, Some(MAKO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::CREATED, "{mako}");
}

#[tokio::test]
async fn the_owner_can_take_back_a_reserved_handle() {
    let (r, db) = router_with_db().await;
    claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    let (_, me) = claim(&r, Some(MITO), json!({ "handle": "mito-2" })).await;
    after_the_cooldown(&db, me["usrId"].as_str().unwrap()).await;
    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["handle"], "mito");
    assert_eq!(v["reservedHandle"]["handle"], "mito-2");
    let (status, p) = get(&r, "/v1/users/@mito", None).await;
    assert_eq!(status, StatusCode::OK, "{p}");
}

#[tokio::test]
async fn a_stale_second_rename_does_not_drop_the_fresh_reserve() {
    let (r, db) = router_with_db().await;
    claim(&r, Some(MITO), json!({ "handle": "aa" })).await;
    let (_, me) = claim(&r, Some(MITO), json!({ "handle": "bb" })).await;
    let usr_id = me["usrId"].as_str().unwrap();
    db.conn()
        .query("UPDATE user SET handle_changed_at = NONE WHERE usr_id = $usr_id")
        .bind(("usr_id", usr_id.to_string()))
        .await
        .unwrap()
        .check()
        .unwrap();
    let st = Storage::new(db.clone());
    let out = st.rename_handle(usr_id, "aa", "cc").await.unwrap();
    assert!(
        matches!(out, chronista_hub_server::model::RenameOutcome::Taken),
        "{out:?}"
    );
    let u = st.get_user_by_id(usr_id).await.unwrap().unwrap();
    assert_eq!(u.handle.as_deref(), Some("bb"));
    let reserve = st
        .get_reserve("aa")
        .await
        .unwrap()
        .expect("reserve on aa survives");
    assert_eq!(reserve.usr_id, usr_id);
    assert!(st.get_reserve("cc").await.unwrap().is_none());
    let (status, _) = get(&r, "/v1/users/@aa", None).await;
    assert_eq!(status, StatusCode::MOVED_PERMANENTLY);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_rename_race_is_409_not_500() {
    for _ in 0..10 {
        let r = router().await;
        claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
        let (a, b) = tokio::join!(
            claim(&r, Some(MITO), json!({ "handle": "same" })),
            claim(&r, Some(MAKO), json!({ "handle": "same" })),
        );
        let ok = [a.0, b.0]
            .iter()
            .filter(|s| **s == StatusCode::OK || **s == StatusCode::CREATED)
            .count();
        assert_eq!(ok, 1, "exactly one winner: {a:?} {b:?}");
        for (status, v) in [&a, &b] {
            assert_ne!(*status, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
            assert!(
                *status == StatusCode::OK
                    || *status == StatusCode::CREATED
                    || *status == StatusCode::CONFLICT,
                "{status} {v}"
            );
        }
        let (status, p) = get(&r, "/v1/users/@same", None).await;
        assert_eq!(status, StatusCode::OK, "{p}");
    }
}

#[tokio::test]
async fn renaming_to_a_taken_or_reserved_name_is_409() {
    let r = router().await;
    claim(&r, Some(MAKO), json!({ "handle": "mako" })).await;
    claim(&r, Some(MITO), json!({ "handle": "mito" })).await;
    for h in ["mako", "chronista"] {
        let (status, v) = claim(&r, Some(MITO), json!({ "handle": h })).await;
        assert_eq!(status, StatusCode::CONFLICT, "{h}: {v}");
    }
    let (_, me) = get(&r, "/v1/me", Some(MITO)).await;
    assert_eq!(me["handle"], "mito");
    assert!(me["reservedHandle"].is_null(), "nothing was reserved: {me}");
}

#[tokio::test]
async fn handle_must_match_the_pattern() {
    let r = router().await;
    for h in [
        "",
        "-mito",
        "mi to",
        "mito_",
        "みと",
        "a".repeat(32).as_str(),
    ] {
        let (status, v) = claim(&r, Some(MITO), json!({ "handle": h })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{h:?} → {v}");
    }
    let (status, v) = claim(&r, Some(MITO), json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{v}");
    let (status, v) = claim(
        &r,
        Some(MITO),
        json!({ "handle": "mito", "displayName": "x" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "unknown field → {v}");
    let (status, v) = claim(&r, Some(MITO), json!({ "handle": "Mito" })).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    assert_eq!(v["handle"], "mito");
}

async fn count_rows(db: &chronista_hub_server::db::Db, sql: &str, binds: Value) -> u64 {
    let rows: Vec<Value> = db
        .conn()
        .query(sql)
        .bind(binds)
        .await
        .unwrap()
        .check()
        .unwrap()
        .take(0)
        .unwrap();
    rows.len() as u64
}

async fn router_with_shared_hub() -> (
    axum::Router,
    chronista_hub_server::db::Db,
    chronista_hub_server::presence::PresenceHub,
) {
    let db = fresh_db().await;
    let hub = chronista_hub_server::presence::PresenceHub::default();
    let r = chronista_hub_server::app::build_router_with_presence(
        AppState {
            storage: Storage::new(db.clone()),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db.clone()),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        },
        hub.clone(),
    );
    (r, db, hub)
}

async fn delete_me_http(router: &axum::Router, sub: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("DELETE")
        .uri("/v1/me")
        .header("authorization", format!("Bearer {}", user_jwt(sub)));
    send(router, req.body(Body::empty()).unwrap()).await
}

async fn call_unison_delete_account(server: &unison::ServerHandle, sub: &str) -> Value {
    let client = unison::ProtocolClient::insecure_localhost().unwrap();
    client
        .connect_with_credential(&server.local_addr().to_string(), user_jwt(sub).as_bytes())
        .await
        .unwrap();
    let ch = client.open_channel("account").await.unwrap();
    ch.request("DeleteAccount", &json!({})).await.unwrap()
}

#[tokio::test]
async fn delete_account_cascades_user_data_anonymizes_messages_transfers_room_and_frees_handle() {
    use chronista_hub_server::fields::{FieldEndpoint, FieldLiveUpsert};
    use chronista_hub_server::model::{Publication, Visibility};
    use chronista_hub_server::presence::{
        Audience, Caller, ClubFieldSummary, HumanSummary, MachineSummary, PresenceKind,
        PresenceSummary, PresenceUpsert, Session, ViewerContext,
    };
    use chronista_hub_server::storage::{
        ActivityItem, FrontSettingsPatch, MembershipScope, MessageInput, NewField, RoomOptions,
    };
    use std::collections::BTreeSet;
    use std::time::Duration;

    let (r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let alice_sub = "auth0|store1-alice";
    let bob_sub = "auth0|store1-bob";
    let carol_sub = "auth0|store1-carol";

    // Create users + handles; rename alice -> alice-new so "alice" sits in handle_reserve.
    claim(&r, Some(alice_sub), json!({ "handle": "alice" })).await;
    let alice = st.get_user_by_sub(alice_sub).await.unwrap().unwrap();
    after_the_cooldown(&db, &alice.usr_id).await;
    let (status, _) = claim(&r, Some(alice_sub), json!({ "handle": "alice-new" })).await;
    assert_eq!(status, StatusCode::OK);
    let alice = st.get_user_by_sub(alice_sub).await.unwrap().unwrap();
    patch_me(&r, alice_sub, json!({ "displayName": "Alice Display" })).await;

    claim(&r, Some(bob_sub), json!({ "handle": "bob" })).await;
    let bob = st.get_user_by_sub(bob_sub).await.unwrap().unwrap();
    claim(&r, Some(carol_sub), json!({ "handle": "carol" })).await;
    let carol = st.get_user_by_sub(carol_sub).await.unwrap().unwrap();

    // Profile, persona, follows (in/out), publication, activity_item.
    st.update_front_settings(
        &alice.usr_id,
        &alice,
        FrontSettingsPatch {
            bio: Some(Some("alice bio".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    st.set_persona(&alice.usr_id, &json!({ "v": 1, "seed": 42 }))
        .await
        .unwrap();
    st.follow(&alice.usr_id, &bob.usr_id).await.unwrap();
    st.follow(&bob.usr_id, &alice.usr_id).await.unwrap();
    st.put_publication(
        &Publication {
            publisher_usr_id: alice.usr_id.clone(),
            slug: "notes".into(),
            url: "https://app.creo-memories.in/r/notes".into(),
            title: Some("Alice Notes".into()),
            app_id: "creo-memories".into(),
            updated_at: None,
        },
        &alice.usr_id,
    )
    .await
    .unwrap();
    st.put_activity(
        &alice.usr_id,
        &ActivityItem {
            item_key: "act-1".into(),
            kind: "note".into(),
            title: "Alice Act".into(),
            summary: None,
            url: Some("https://app.creo-memories.in/a/1".into()),
            published_at: "2026-12-30T00:00:00Z".into(),
            app_id: "creo-memories".into(),
        },
        &alice.usr_id,
    )
    .await
    .unwrap();

    // Fields: alice owns alice_field (started live by performer bob!), bob owns bob_field with alice & carol as performers.
    let alice_field = st
        .create_field(NewField {
            owner_user: alice.usr_id.clone(),
            slug: "alice-stage".into(),
            title: "Alice Stage".into(),
            description: None,
            visibility: Visibility::Public,
            audience: None,
            room_id: None,
            performer_users: vec![bob.usr_id.clone()],
            created_by: alice.usr_id.clone(),
        })
        .await
        .unwrap();
    let bob_field = st
        .create_field(NewField {
            owner_user: bob.usr_id.clone(),
            slug: "bob-stage".into(),
            title: "Bob Stage".into(),
            description: None,
            visibility: Visibility::Public,
            audience: None,
            room_id: None,
            performer_users: vec![alice.usr_id.clone(), carol.usr_id.clone()],
            created_by: bob.usr_id.clone(),
        })
        .await
        .unwrap();
    hub.fields_live().upsert(
        FieldLiveUpsert {
            field_id: alice_field.field_id.clone(),
            presence_card_id: "fld_card_alice".into(),
            endpoints: vec![FieldEndpoint {
                addr: "127.0.0.1:4444".into(),
                cert_sha256: None,
                sni: None,
            }],
            occupancy: Some(2),
            performer: Some(bob.usr_id.clone()),
        },
        Session::Lease,
        chronista_hub_server::presence::PresenceConfig::default(),
    );
    hub.upsert(
        PresenceUpsert {
            kind: PresenceKind::ClubField,
            id: "fld_card_alice".into(),
            owner: bob.usr_id.clone(),
            visibility: Visibility::Public,
            audience: Audience::default(),
            summary: PresenceSummary::ClubField(ClubFieldSummary {
                title: Some("Alice Stage".into()),
                ..Default::default()
            }),
            handle: None,
            display_name: None,
        },
        Session::Lease,
    )
    .unwrap();

    // Non-sole Org shared by alice and bob, plus Org-owned machine.
    let shared_org = st
        .create_organization(&alice.usr_id, "shared-org", Some("Shared Org"))
        .await
        .unwrap();
    st.add_member(&shared_org.usr_id, &bob.usr_id, "owner")
        .await
        .unwrap();
    let org_room = st
        .create_room(
            &alice.usr_id,
            "Org Room",
            Some(&shared_org.usr_id),
            RoomOptions::default(),
        )
        .await
        .unwrap();
    // Pending org invite issued by alice to carol.
    st.invite_member(
        &MembershipScope::Org(shared_org.usr_id.clone()),
        &alice.usr_id,
        &carol.usr_id,
        "member",
    )
    .await
    .unwrap();

    // Resources: usr_id-owned, legacy creo_sub-owned, ownerless current handle, ownerless reserved handle, org-owned.
    st.register_node(
        Some("nd_alice"),
        "alice-new",
        "Alice Mac",
        &["127.0.0.1:5001".into()],
        Some(&alice.usr_id),
        Visibility::Public,
    )
    .await
    .unwrap();
    st.register_node(
        Some("nd_legacy"),
        "alice-legacy",
        "Legacy Mac",
        &["127.0.0.1:5002".into()],
        Some(alice_sub),
        Visibility::Public,
    )
    .await
    .unwrap();
    st.register_node(
        Some("nd_ownerless"),
        "alice-new",
        "Ownerless Cur",
        &[],
        None,
        Visibility::Public,
    )
    .await
    .unwrap();
    st.register_node(
        Some("nd_ownerless_old"),
        "alice",
        "Ownerless Old",
        &[],
        None,
        Visibility::Public,
    )
    .await
    .unwrap();
    st.register_node(
        Some("nd_org"),
        "shared-org",
        "Org Mac",
        &["127.0.0.1:5003".into()],
        Some(&shared_org.usr_id),
        Visibility::Public,
    )
    .await
    .unwrap();

    // Presence cards: alice human, nd_alice, nd_legacy (creo_sub owner), nd_ownerless (unknown owner), nd_org.
    hub.upsert(
        PresenceUpsert {
            kind: PresenceKind::Human,
            id: alice.usr_id.clone(),
            owner: alice.usr_id.clone(),
            visibility: Visibility::Public,
            audience: Audience::default(),
            summary: PresenceSummary::Human(HumanSummary {
                status_text: Some("online".into()),
                ..Default::default()
            }),
            handle: alice.handle.clone(),
            display_name: alice.display_name.clone(),
        },
        Session::Lease,
    )
    .unwrap();
    for (nid, owner) in [
        ("nd_alice", alice.usr_id.as_str()),
        ("nd_legacy", alice_sub),
        ("nd_ownerless", "legacy-unknown"),
        ("nd_org", shared_org.usr_id.as_str()),
    ] {
        hub.upsert(
            PresenceUpsert {
                kind: PresenceKind::Machine,
                id: nid.into(),
                owner: owner.into(),
                visibility: Visibility::Public,
                audience: Audience::default(),
                summary: PresenceSummary::Machine(MachineSummary::default()),
                handle: None,
                display_name: None,
            },
            Session::Lease,
        )
        .unwrap();
    }

    let alice_caller = Caller {
        usr_id: alice.usr_id.clone(),
        sub: alice_sub.into(),
        memberships: vec![],
        rooms: BTreeSet::new(),
        blocked_users: BTreeSet::new(),
        handle: alice.handle.clone(),
        display_name: alice.display_name.clone(),
    };
    let mut alice_machines = BTreeSet::new();
    alice_machines.insert("nd_alice".into());

    // Enroll machines into org room (nd_alice evicted, nd_org survives).
    st.change_room_machine(
        &org_room.room_id,
        &alice_caller,
        "nd_alice",
        Some(&alice.usr_id),
        true,
    )
    .await
    .unwrap();
    st.change_room_machine(
        &org_room.room_id,
        &alice_caller,
        "nd_org",
        Some(&shared_org.usr_id),
        true,
    )
    .await
    .unwrap();
    // Also enroll ownerless machine directly to verify $deleted_resources cleanup on room_machine.
    db.conn()
        .query("CREATE room_machine CONTENT { room_id: $rm, node_id: 'nd_ownerless', added_by: $usr, owner_user: $usr }")
        .bind(("rm", org_room.room_id.clone()))
        .bind(("usr", alice.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();

    // Solo independent Room (with message, invite, machine, ban) -> deleted completely.
    let solo_room = st
        .create_room(&alice.usr_id, "Solo Room", None, RoomOptions::default())
        .await
        .unwrap();
    st.send_room_message(
        &solo_room.room_id,
        &alice_caller,
        &alice_machines,
        &MessageInput {
            body: "solo msg".into(),
            target: None,
            as_machine: None,
        },
    )
    .await
    .unwrap();
    st.change_room_machine(
        &solo_room.room_id,
        &alice_caller,
        "nd_alice",
        Some(&alice.usr_id),
        true,
    )
    .await
    .unwrap();
    st.invite_member(
        &MembershipScope::Room(solo_room.room_id.clone()),
        &alice.usr_id,
        &carol.usr_id,
        "member",
    )
    .await
    .unwrap();
    db.conn()
        .query("CREATE room_ban CONTENT { room_id: $rm, member_user: $bob, banned_by: $alice }")
        .bind(("rm", solo_room.room_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .bind(("alice", alice.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();

    // Shared independent public slugged standard Room (bob oldest -> promoted & slug transferred).
    let shared_room = st
        .create_room(
            &alice.usr_id,
            "Shared Room",
            None,
            RoomOptions {
                slug: Some("shared".into()),
                is_public: true,
            },
        )
        .await
        .unwrap();
    st.join_public_room(&bob.usr_id, &shared_room.room_id)
        .await
        .unwrap();
    st.join_public_room(&carol.usr_id, &shared_room.room_id)
        .await
        .unwrap();
    db.conn()
        .query("UPDATE room_member SET joined_at = <datetime>'2026-01-01T00:00:00Z' WHERE room_id = $rm AND member_user = $bob; UPDATE room_member SET joined_at = <datetime>'2026-06-01T00:00:00Z' WHERE room_id = $rm AND member_user = $carol;")
        .bind(("rm", shared_room.room_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .bind(("carol", carol.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();
    st.change_room_machine(
        &shared_room.room_id,
        &alice_caller,
        "nd_alice",
        Some(&alice.usr_id),
        true,
    )
    .await
    .unwrap();
    let human_msg = st
        .send_room_message(
            &shared_room.room_id,
            &alice_caller,
            &alice_machines,
            &MessageInput {
                body: "alice human message".into(),
                target: None,
                as_machine: None,
            },
        )
        .await
        .unwrap();
    let machine_msg = st
        .send_room_message(
            &shared_room.room_id,
            &alice_caller,
            &alice_machines,
            &MessageInput {
                body: "alice machine message".into(),
                target: None,
                as_machine: Some("nd_alice".into()),
            },
        )
        .await
        .unwrap();

    // Shared independent slugged Room whose slug collides with a Room bob already owns.
    let _bob_collide = st
        .create_room(
            &bob.usr_id,
            "Bob Collide",
            None,
            RoomOptions {
                slug: Some("collide".into()),
                is_public: true,
            },
        )
        .await
        .unwrap();
    let collide_room = st
        .create_room(
            &alice.usr_id,
            "Alice Collide",
            None,
            RoomOptions {
                slug: Some("collide".into()),
                is_public: true,
            },
        )
        .await
        .unwrap();
    st.join_public_room(&bob.usr_id, &collide_room.room_id)
        .await
        .unwrap();

    // Execute deletion over HTTP DELETE /v1/me.
    let (status, body) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], true, "{body}");
    assert_eq!(body["usrId"], alice.usr_id, "{body}");

    // User row & personal records removed.
    assert!(st.get_user_by_id(&alice.usr_id).await.unwrap().is_none());
    assert!(st.get_user_by_sub(alice_sub).await.unwrap().is_none());
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM handle_reserve WHERE usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM hub_profile WHERE usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM user_persona WHERE usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM hub_follow WHERE follower_user = $u OR target_user = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert!(
        st.list_publications(&alice.usr_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM activity_item WHERE owner_usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM org_invite WHERE invitee_user = $u OR inviter_user = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );

    // Owned field deleted (plus live session + performer-started ClubField card); performer stripped from bob's field.
    assert!(
        st.get_field_by_id(&alice_field.field_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        hub.fields_live()
            .get(&alice_field.field_id, Duration::from_secs(1))
            .is_none()
    );
    let updated_bob_field = st
        .get_field_by_id(&bob_field.field_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated_bob_field.performer_users, vec![carol.usr_id]);

    // Owned, legacy creo_sub-owned, and ownerless handle-matched resources removed; org node survives.
    for rid in [
        "vp-node:nd_alice",
        "vp-node:nd_legacy",
        "vp-node:nd_ownerless",
        "vp-node:nd_ownerless_old",
    ] {
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM hub_resource WHERE rid = $rid",
                json!({ "rid": rid })
            )
            .await,
            0,
            "{rid} must be deleted"
        );
    }
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM hub_resource WHERE rid = 'vp-node:nd_org'",
            json!({})
        )
        .await,
        1
    );

    // PresenceHub: human, performer-started ClubField, nd_alice, nd_legacy, nd_ownerless removed; nd_org survives.
    let mut sub_all = hub.subscribe(None);
    let cards = sub_all.snapshot(&ViewerContext::anonymous());
    let ids: BTreeSet<String> = cards
        .iter()
        .filter_map(|c| c.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    for removed in [
        alice.usr_id.as_str(),
        "fld_card_alice",
        "nd_alice",
        "nd_legacy",
        "nd_ownerless",
    ] {
        assert!(!ids.contains(removed), "{removed} must be absent: {ids:?}");
    }
    assert!(ids.contains("nd_org"), "org card must survive: {ids:?}");

    // Solo room deleted with children.
    assert!(st.get_room(&solo_room.room_id).await.unwrap().is_none());
    for tbl in ["room_message", "room_invite", "room_machine", "room_ban"] {
        assert_eq!(
            count_rows(
                &db,
                &format!("SELECT VALUE 1 FROM {tbl} WHERE room_id = $rm"),
                json!({ "rm": solo_room.room_id })
            )
            .await,
            0,
            "{tbl} must be deleted for solo room"
        );
    }

    // Shared standard room promoted bob, transferred created_by & slug_key, anonymized messages.
    let surviving_shared = st.get_room(&shared_room.room_id).await.unwrap().unwrap();
    assert_eq!(surviving_shared.created_by, bob.usr_id);
    assert_eq!(surviving_shared.slug.as_deref(), Some("shared"));
    assert_eq!(
        st.room_by_slug(&bob.usr_id, "shared")
            .await
            .unwrap()
            .map(|rm| rm.room_id),
        Some(shared_room.room_id.clone())
    );
    let bob_role: Vec<String> = db
        .conn()
        .query("SELECT VALUE role FROM room_member WHERE room_id = $rm AND member_user = $bob")
        .bind(("rm", shared_room.room_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(bob_role, vec!["owner"]);
    let raw_msgs: Vec<Value> = db
        .conn()
        .query("SELECT msg_id, sender_kind, sender_id, sender_owner FROM room_message WHERE room_id = $rm ORDER BY seq ASC")
        .bind(("rm", shared_room.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(raw_msgs.len(), 2, "{raw_msgs:?}");
    assert_eq!(raw_msgs[0]["msg_id"], human_msg.msg_id);
    assert_eq!(raw_msgs[0]["sender_id"], "deleted");
    assert_eq!(raw_msgs[1]["msg_id"], machine_msg.msg_id);
    assert!(raw_msgs[1]["sender_owner"].is_null(), "{raw_msgs:?}");

    // Slug-collision shared room transferred created_by & cleared slug/slug_key without conflict.
    let surviving_collide = st.get_room(&collide_room.room_id).await.unwrap().unwrap();
    assert_eq!(surviving_collide.created_by, bob.usr_id);
    assert!(surviving_collide.slug.is_none());
    let stored_slug_key: Vec<Value> = db
        .conn()
        .query("SELECT VALUE slug_key FROM room WHERE room_id = $rm")
        .bind(("rm", collide_room.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert!(stored_slug_key.first().is_none_or(Value::is_null));

    // Non-sole Org survives with bob as owner; nd_alice & nd_ownerless evicted while nd_org remains.
    assert!(
        st.get_user_by_id(&shared_org.usr_id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        st.membership_role(&shared_org.usr_id, &alice.usr_id)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        st.membership_role(&shared_org.usr_id, &bob.usr_id)
            .await
            .unwrap()
            .as_deref(),
        Some("owner")
    );
    assert_eq!(
        st.room_machines(&org_room.room_id).await.unwrap(),
        vec!["nd_org".to_string()]
    );

    // Freed handle and previously reserved handle are immediately claimable.
    let (status, _) = claim(&r, Some(carol_sub), json!({ "handle": "alice-new" })).await;
    assert_eq!(status, StatusCode::OK);
    let new_sub = "auth0|store1-newbie";
    let (status, _) = claim(&r, Some(new_sub), json!({ "handle": "alice" })).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn delete_account_handles_org_succession_solo_org_direct_rooms_expired_reserve_and_performer_live()
 {
    use chronista_hub_server::fields::{FieldEndpoint, FieldLiveUpsert};
    use chronista_hub_server::model::{Publication, Visibility};
    use chronista_hub_server::presence::{
        Audience, ClubFieldSummary, PresenceKind, PresenceSummary, PresenceUpsert, Session,
        ViewerContext,
    };
    use chronista_hub_server::storage::{
        FrontSettingsPatch, MembershipScope, NewField, RoomOptions,
    };
    use std::collections::BTreeSet;
    use std::time::Duration;

    let (r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let alice_sub = "auth0|opt1-alice";
    let bob_sub = "auth0|opt1-bob";
    let carol_sub = "auth0|opt1-carol";
    let dave_sub = "auth0|opt1-dave";

    claim(&r, Some(alice_sub), json!({ "handle": "opt1-alice" })).await;
    let alice = st.get_user_by_sub(alice_sub).await.unwrap().unwrap();
    // Create an expired handle_reserve for "old-expired" that carol later reclaimed.
    db.conn()
        .query("CREATE type::record('handle_reserve', 'old-expired') CONTENT { handle: 'old-expired', usr_id: $usr, new_handle: 'opt1-alice', expires_at: time::now() - 1d }")
        .bind(("usr", alice.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();

    claim(&r, Some(bob_sub), json!({ "handle": "opt1-bob" })).await;
    let bob = st.get_user_by_sub(bob_sub).await.unwrap().unwrap();
    claim(&r, Some(carol_sub), json!({ "handle": "old-expired" })).await;
    let carol = st.get_user_by_sub(carol_sub).await.unwrap().unwrap();
    claim(&r, Some(dave_sub), json!({ "handle": "opt1-dave" })).await;
    let dave = st.get_user_by_sub(dave_sub).await.unwrap().unwrap();

    // Ownerless resource under carol's reclaimed handle MUST survive alice's deletion.
    st.register_node(
        Some("nd_carol_ownerless"),
        "old-expired",
        "Carol Legacy",
        &[],
        None,
        Visibility::Public,
    )
    .await
    .unwrap();

    // 1. Solo Org (alice only) with room, machine, field, publication, profile -> deleted completely.
    let solo_org = st
        .create_organization(&alice.usr_id, "solo-org", Some("Solo Org"))
        .await
        .unwrap();
    let solo_room = st
        .create_room(
            &alice.usr_id,
            "Solo Org Room",
            Some(&solo_org.usr_id),
            RoomOptions::default(),
        )
        .await
        .unwrap();
    st.register_node(
        Some("nd_solo_org"),
        "solo-org",
        "Solo Org Mac",
        &[],
        Some(&solo_org.usr_id),
        Visibility::Public,
    )
    .await
    .unwrap();
    st.update_front_settings(
        &solo_org.usr_id,
        &solo_org,
        FrontSettingsPatch {
            bio: Some(Some("solo bio".into())),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let solo_field = st
        .create_field(NewField {
            owner_user: solo_org.usr_id.clone(),
            slug: "solo-stage".into(),
            title: "Solo Stage".into(),
            description: None,
            visibility: Visibility::Public,
            audience: None,
            room_id: Some(solo_room.room_id.clone()),
            performer_users: vec![],
            created_by: alice.usr_id.clone(),
        })
        .await
        .unwrap();
    st.put_publication(
        &Publication {
            publisher_usr_id: solo_org.usr_id.clone(),
            slug: "solo-pub".into(),
            url: "https://app.creo-memories.in/r/solo".into(),
            title: Some("Solo Pub".into()),
            app_id: "creo-memories".into(),
            updated_at: None,
        },
        &alice.usr_id,
    )
    .await
    .unwrap();

    // 2. Org with admin (carol) + older member (bob) via real invite/accept -> admin (carol) wins!
    let admin_org = st
        .create_organization(&alice.usr_id, "admin-org", Some("Admin Org"))
        .await
        .unwrap();
    st.invite_member(
        &MembershipScope::Org(admin_org.usr_id.clone()),
        &alice.usr_id,
        &bob.usr_id,
        "member",
    )
    .await
    .unwrap();
    st.accept_invite(&MembershipScope::Org(admin_org.usr_id.clone()), &bob.usr_id)
        .await
        .unwrap();
    st.invite_member(
        &MembershipScope::Org(admin_org.usr_id.clone()),
        &alice.usr_id,
        &carol.usr_id,
        "admin",
    )
    .await
    .unwrap();
    st.accept_invite(
        &MembershipScope::Org(admin_org.usr_id.clone()),
        &carol.usr_id,
    )
    .await
    .unwrap();
    db.conn()
        .query("UPDATE org_membership SET joined_at = <datetime>'2026-01-01T00:00:00Z' WHERE org_user = $o AND member_user = $bob; UPDATE org_membership SET joined_at = <datetime>'2026-06-01T00:00:00Z' WHERE org_user = $o AND member_user = $carol;")
        .bind(("o", admin_org.usr_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .bind(("carol", carol.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();

    // 3. Org with members only (bob older than dave) -> oldest member (bob) promoted to owner!
    let member_org = st
        .create_organization(&alice.usr_id, "member-org", Some("Member Org"))
        .await
        .unwrap();
    st.invite_member(
        &MembershipScope::Org(member_org.usr_id.clone()),
        &alice.usr_id,
        &bob.usr_id,
        "member",
    )
    .await
    .unwrap();
    st.accept_invite(
        &MembershipScope::Org(member_org.usr_id.clone()),
        &bob.usr_id,
    )
    .await
    .unwrap();
    st.invite_member(
        &MembershipScope::Org(member_org.usr_id.clone()),
        &alice.usr_id,
        &dave.usr_id,
        "member",
    )
    .await
    .unwrap();
    st.accept_invite(
        &MembershipScope::Org(member_org.usr_id.clone()),
        &dave.usr_id,
    )
    .await
    .unwrap();
    db.conn()
        .query("UPDATE org_membership SET joined_at = <datetime>'2026-01-01T00:00:00Z' WHERE org_user = $o AND member_user = $bob; UPDATE org_membership SET joined_at = <datetime>'2026-06-01T00:00:00Z' WHERE org_user = $o AND member_user = $dave;")
        .bind(("o", member_org.usr_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .bind(("dave", dave.usr_id.clone()))
        .await
        .unwrap()
        .check()
        .unwrap();

    // 4. Direct rooms: personal (bob -> alice) and org (alice -> admin-org).
    let personal_direct = st
        .open_direct_contact(&bob.usr_id, "@opt1-bob", &alice)
        .await
        .unwrap();
    let org_direct = st
        .open_direct_contact(&alice.usr_id, "@opt1-alice", &admin_org)
        .await
        .unwrap();

    // 5. Bob's live Field where alice is the active performer -> FieldLiveHub + card removed!
    let bob_live_field = st
        .create_field(NewField {
            owner_user: bob.usr_id.clone(),
            slug: "bob-live".into(),
            title: "Bob Live".into(),
            description: None,
            visibility: Visibility::Public,
            audience: None,
            room_id: None,
            performer_users: vec![alice.usr_id.clone()],
            created_by: bob.usr_id.clone(),
        })
        .await
        .unwrap();
    hub.fields_live().upsert(
        FieldLiveUpsert {
            field_id: bob_live_field.field_id.clone(),
            presence_card_id: "fld_card_bob_live".into(),
            endpoints: vec![FieldEndpoint {
                addr: "127.0.0.1:4455".into(),
                cert_sha256: None,
                sni: None,
            }],
            occupancy: Some(3),
            performer: Some(alice.usr_id.clone()),
        },
        Session::Lease,
        chronista_hub_server::presence::PresenceConfig::default(),
    );
    hub.upsert(
        PresenceUpsert {
            kind: PresenceKind::ClubField,
            id: "fld_card_bob_live".into(),
            owner: bob.usr_id.clone(),
            visibility: Visibility::Public,
            audience: Audience::default(),
            summary: PresenceSummary::ClubField(ClubFieldSummary {
                title: Some("Bob Live".into()),
                ..Default::default()
            }),
            handle: None,
            display_name: None,
        },
        Session::Lease,
    )
    .unwrap();

    // Delete alice over HTTP DELETE /v1/me (succeeds immediately with Option 1!).
    let (status, body) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], true, "{body}");

    // Solo Org and all its child records deleted; handle immediately claimable.
    assert!(st.get_user_by_id(&solo_org.usr_id).await.unwrap().is_none());
    assert!(st.get_room(&solo_room.room_id).await.unwrap().is_none());
    assert!(
        st.get_field_by_id(&solo_field.field_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        st.list_publications(&solo_org.usr_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM hub_resource WHERE rid = 'vp-node:nd_solo_org'",
            json!({})
        )
        .await,
        0
    );
    let (status, _) = claim(
        &r,
        Some("auth0|claim-solo"),
        json!({ "handle": "solo-org" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Admin Org promoted carol (admin) over older member bob.
    assert_eq!(
        st.membership_role(&admin_org.usr_id, &carol.usr_id)
            .await
            .unwrap()
            .as_deref(),
        Some("owner")
    );
    assert_eq!(
        st.membership_role(&admin_org.usr_id, &bob.usr_id)
            .await
            .unwrap()
            .as_deref(),
        Some("member")
    );

    // Member Org promoted oldest member (bob) to owner.
    assert_eq!(
        st.membership_role(&member_org.usr_id, &bob.usr_id)
            .await
            .unwrap()
            .as_deref(),
        Some("owner")
    );

    // Expired handle_reserve deleted, while carol's reclaimed ownerless resource survived.
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM handle_reserve WHERE handle = 'old-expired'",
            json!({})
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM hub_resource WHERE rid = 'vp-node:nd_carol_ownerless'",
            json!({})
        )
        .await,
        1
    );

    // Performer-live Field session & presence card removed while bob's Field record survives.
    assert!(
        st.get_field_by_id(&bob_live_field.field_id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        hub.fields_live()
            .get(&bob_live_field.field_id, Duration::from_secs(1))
            .is_none()
    );
    let mut sub_all = hub.subscribe(None);
    let card_ids: BTreeSet<String> = sub_all
        .snapshot(&ViewerContext::anonymous())
        .into_iter()
        .filter_map(|c| c.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert!(!card_ids.contains("fld_card_bob_live"), "{card_ids:?}");

    // Direct rooms anonymized.
    let pd_row: Vec<Value> = db
        .conn()
        .query("SELECT name, created_by, direct_user, direct_key FROM room WHERE room_id = $rm")
        .bind(("rm", personal_direct.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(pd_row[0]["name"], "退会済みユーザー", "{pd_row:?}");
    assert!(pd_row[0]["direct_user"].is_null(), "{pd_row:?}");
    assert!(pd_row[0]["direct_key"].is_null(), "{pd_row:?}");
    let pd_role: Vec<String> = db
        .conn()
        .query("SELECT VALUE role FROM room_member WHERE room_id = $rm AND member_user = $bob")
        .bind(("rm", personal_direct.room_id.clone()))
        .bind(("bob", bob.usr_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(pd_role, vec!["owner"]);

    let od_row: Vec<Value> = db
        .conn()
        .query("SELECT name, created_by, direct_key FROM room WHERE room_id = $rm")
        .bind(("rm", org_direct.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(od_row[0]["name"], "退会済みユーザー", "{od_row:?}");
    assert_eq!(od_row[0]["created_by"], admin_org.usr_id, "{od_row:?}");
    assert!(od_row[0]["direct_key"].is_null(), "{od_row:?}");
}

#[tokio::test]
async fn delete_account_fences_existing_connections_and_blocks_post_delete_writes() {
    use chronista_hub_server::model::Publication;
    use chronista_hub_server::storage::RoomOptions;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let unison_server = chronista_hub_server::unison_server::spawn_unison_with_presence(
        "[::1]:0",
        chronista_hub_server::config::UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub,
    )
    .await
    .unwrap();
    let addr = unison_server.local_addr().to_string();
    let alice_sub = "auth0|fence-alice";

    // Connect two clients BEFORE DeleteAccount.
    let c1 = unison::ProtocolClient::insecure_localhost().unwrap();
    c1.connect_with_credential(&addr, user_jwt(alice_sub).as_bytes())
        .await
        .unwrap();
    let c1_acct = c1.open_channel("account").await.unwrap();
    let me: Value = c1_acct.request("GetMe", &json!({})).await.unwrap();
    let old_usr_id = me["usrId"].as_str().unwrap().to_string();

    let c2 = unison::ProtocolClient::insecure_localhost().unwrap();
    c2.connect_with_credential(&addr, user_jwt(alice_sub).as_bytes())
        .await
        .unwrap();
    let c2_acct = c2.open_channel("account").await.unwrap();
    let c2_rooms = c2.open_channel("rooms").await.unwrap();
    let c2_nodes = c2.open_channel("nodes").await.unwrap();
    let c2_pres = c2.open_channel("presence").await.unwrap();

    // Delete on c1.
    let del: Value = c1_acct.request("DeleteAccount", &json!({})).await.unwrap();
    assert_eq!(del["deleted"], true, "{del}");

    // Every pre-deletion connection is fenced without recreating user rows.
    for ch in [&c1_acct, &c2_acct] {
        let gm: Value = ch.request("GetMe", &json!({})).await.unwrap();
        assert!(
            gm["error"]
                .as_str()
                .is_some_and(|e| e.contains("account deleted")),
            "{gm}"
        );
        let sp: Value = ch
            .request("SetPersona", &json!({ "persona": { "v": 1, "seed": 1 } }))
            .await
            .unwrap();
        assert!(
            sp["error"]
                .as_str()
                .is_some_and(|e| e.contains("account deleted")),
            "{sp}"
        );
    }
    let lr: Value = c2_rooms.request("ListOrgs", &json!({})).await.unwrap();
    assert!(
        lr["error"]
            .as_str()
            .is_some_and(|e| e.contains("account deleted")),
        "{lr}"
    );
    let cr: Value = c2_rooms
        .request("CreateRoom", &json!({ "name": "Ghost Room" }))
        .await
        .unwrap();
    assert!(
        cr["error"]
            .as_str()
            .is_some_and(|e| e.contains("account deleted")),
        "{cr}"
    );
    let nd: Value = c2_nodes.request("Discover", &json!({})).await.unwrap();
    assert!(
        nd["error"]
            .as_str()
            .is_some_and(|e| e.contains("account deleted")),
        "{nd}"
    );
    let lv: Value = c2_pres
        .request("Leave", &json!({ "kind": "human" }))
        .await
        .unwrap();
    assert_eq!(lv["removed"], false, "{lv}");
    assert!(st.get_user_by_sub(alice_sub).await.unwrap().is_none());

    // Direct storage writers using pre-resolved old_usr_id fail and leave zero orphans.
    assert!(
        st.set_persona(&old_usr_id, &json!({ "v": 1, "seed": 1 }))
            .await
            .is_err()
    );
    assert!(
        st.create_room(&old_usr_id, "Orphan", None, RoomOptions::default())
            .await
            .is_err()
    );
    assert!(
        st.put_publication(
            &Publication {
                publisher_usr_id: old_usr_id.clone(),
                slug: "orphan".into(),
                url: "https://app.creo-memories.in/r/orphan".into(),
                title: None,
                app_id: "creo-memories".into(),
                updated_at: None,
            },
            &old_usr_id,
        )
        .await
        .is_err()
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM user_persona WHERE usr_id = $u",
            json!({ "u": old_usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM room WHERE created_by = $u",
            json!({ "u": old_usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM publication WHERE publisher_usr_id = $u",
            json!({ "u": old_usr_id })
        )
        .await,
        0
    );

    // Brand-new connection c3 after deletion creates a fresh user row cleanly.
    let c3 = unison::ProtocolClient::insecure_localhost().unwrap();
    c3.connect_with_credential(&addr, user_jwt(alice_sub).as_bytes())
        .await
        .unwrap();
    let c3_acct = c3.open_channel("account").await.unwrap();
    let fresh: Value = c3_acct.request("GetMe", &json!({})).await.unwrap();
    assert_ne!(fresh["usrId"], old_usr_id, "{fresh}");
    assert!(fresh["handle"].is_null(), "{fresh}");
    drop(r);

    unison_server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_account_racing_concurrent_writes_leaves_no_orphans() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (_r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let unison_server = chronista_hub_server::unison_server::spawn_unison_with_presence(
        "[::1]:0",
        chronista_hub_server::config::UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub,
    )
    .await
    .unwrap();
    let addr = unison_server.local_addr().to_string();

    for i in 0..5 {
        let sub = format!("auth0|race-alice-{i}");
        let c_del = unison::ProtocolClient::insecure_localhost().unwrap();
        c_del
            .connect_with_credential(&addr, user_jwt(&sub).as_bytes())
            .await
            .unwrap();
        let ch_del = c_del.open_channel("account").await.unwrap();
        let me: Value = ch_del.request("GetMe", &json!({})).await.unwrap();
        let usr_id = me["usrId"].as_str().unwrap().to_string();

        let c_p = unison::ProtocolClient::insecure_localhost().unwrap();
        c_p.connect_with_credential(&addr, user_jwt(&sub).as_bytes())
            .await
            .unwrap();
        let ch_p = c_p.open_channel("account").await.unwrap();

        let c_r = unison::ProtocolClient::insecure_localhost().unwrap();
        c_r.connect_with_credential(&addr, user_jwt(&sub).as_bytes())
            .await
            .unwrap();
        let ch_r = c_r.open_channel("rooms").await.unwrap();

        let del_payload = json!({});
        let persona_payload = json!({ "persona": { "v": 1, "seed": i + 1 } });
        let room_payload = json!({ "name": "Race Room" });
        let (del_res, persona_res, room_res): (
            Result<Value, _>,
            Result<Value, _>,
            Result<Value, _>,
        ) = tokio::join!(
            ch_del.request("DeleteAccount", &del_payload),
            ch_p.request("SetPersona", &persona_payload),
            ch_r.request("CreateRoom", &room_payload),
        );
        let _ = (persona_res, room_res);
        assert_eq!(del_res.unwrap()["deleted"], true);

        assert!(st.get_user_by_sub(&sub).await.unwrap().is_none());
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM user_persona WHERE usr_id = $u",
                json!({ "u": usr_id })
            )
            .await,
            0
        );
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM room WHERE created_by = $u",
                json!({ "u": usr_id })
            )
            .await,
            0
        );
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM room_member WHERE member_user = $u",
                json!({ "u": usr_id })
            )
            .await,
            0
        );
    }

    unison_server.shutdown().await.unwrap();
}

#[tokio::test]
async fn delete_account_is_idempotent_and_relogin_creates_fresh_user() {
    use chronista_hub_server::storage::RoomOptions;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let unison_server = chronista_hub_server::unison_server::spawn_unison_with_presence(
        "[::1]:0",
        chronista_hub_server::config::UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub,
    )
    .await
    .unwrap();

    // Never-registered sub returns alreadyDeleted without creating a ghost row.
    let ghost_sub = "auth0|never-existed";
    let ghost = call_unison_delete_account(&unison_server, ghost_sub).await;
    assert_eq!(ghost["deleted"], true, "{ghost}");
    assert_eq!(ghost["alreadyDeleted"], true, "{ghost}");
    assert!(st.get_user_by_sub(ghost_sub).await.unwrap().is_none());

    // Registered user with an independent room shared with bob.
    let alice_sub = "auth0|relogin-alice";
    let bob_sub = "auth0|relogin-bob";
    let (status, created) = claim(&r, Some(alice_sub), json!({ "handle": "relogin-alice" })).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let old_usr_id = created["usrId"].as_str().unwrap().to_string();
    let bob = st.ensure_user(bob_sub).await.unwrap();
    let room = st
        .create_room(
            &old_usr_id,
            "Private Old Room",
            None,
            RoomOptions {
                slug: None,
                is_public: true,
            },
        )
        .await
        .unwrap();
    st.join_public_room(&bob.usr_id, &room.room_id)
        .await
        .unwrap();

    let (status, first) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["deleted"], true, "{first}");
    assert_eq!(first["usrId"], old_usr_id);

    // Repeat over HTTP & Unison -> alreadyDeleted without creating a ghost row.
    let (status, second) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["deleted"], true, "{second}");
    assert_eq!(second["alreadyDeleted"], true, "{second}");
    assert!(st.get_user_by_sub(alice_sub).await.unwrap().is_none());

    let third = call_unison_delete_account(&unison_server, alice_sub).await;
    assert_eq!(third["deleted"], true, "{third}");
    assert_eq!(third["alreadyDeleted"], true, "{third}");
    assert!(st.get_user_by_sub(alice_sub).await.unwrap().is_none());

    // Fresh re-login creates a brand-new usr_id with no handle and no old room access.
    let (status, fresh) = get(&r, "/v1/me", Some(alice_sub)).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    let new_usr_id = fresh["usrId"].as_str().unwrap().to_string();
    assert_ne!(new_usr_id, old_usr_id);
    assert!(fresh["handle"].is_null(), "{fresh}");
    assert!(
        st.accessible_rooms(&new_usr_id).await.unwrap().is_empty(),
        "re-logged-in user must not regain old room access"
    );

    unison_server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unison_fields_frontdoor_nodes_presence_do_not_deadlock_with_identity_writer() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let unison_server = chronista_hub_server::unison_server::spawn_unison_with_presence(
        "[::1]:0",
        chronista_hub_server::config::UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st,
        hub,
    )
    .await
    .unwrap();
    let addr = unison_server.local_addr().to_string();
    let alice_sub = "auth0|lock-order-alice";
    let (status, _) = claim(&r, Some(alice_sub), json!({ "handle": "lock-alice" })).await;
    assert_eq!(status, StatusCode::CREATED);

    let c1 = unison::ProtocolClient::insecure_localhost().unwrap();
    c1.connect_with_credential(&addr, user_jwt(alice_sub).as_bytes())
        .await
        .unwrap();
    let ch_fields = c1.open_channel("fields").await.unwrap();
    let ch_front = c1.open_channel("frontdoor").await.unwrap();
    let ch_nodes = c1.open_channel("nodes").await.unwrap();
    let ch_pres = c1.open_channel("presence").await.unwrap();

    let c2 = unison::ProtocolClient::insecure_localhost().unwrap();
    c2.connect_with_credential(&addr, user_jwt(alice_sub).as_bytes())
        .await
        .unwrap();
    let ch_acct = c2.open_channel("account").await.unwrap();

    const ITERS: usize = 25;
    let run = async {
        let t_fields = tokio::spawn(async move {
            for _ in 0..ITERS {
                let res: Value = ch_fields.request("ListFields", &json!({})).await.unwrap();
                assert!(res.get("error").is_none(), "{res}");
            }
        });
        let t_front = tokio::spawn(async move {
            for _ in 0..ITERS {
                let res: Value = ch_front
                    .request("GetFrontDoor", &json!({ "handle": "lock-alice" }))
                    .await
                    .unwrap();
                assert!(res.get("error").is_none(), "{res}");
            }
        });
        let t_nodes = tokio::spawn(async move {
            for _ in 0..ITERS {
                let res: Value = ch_nodes.request("Discover", &json!({})).await.unwrap();
                assert!(res.get("error").is_none(), "{res}");
            }
        });
        let t_pres = tokio::spawn(async move {
            for _ in 0..ITERS {
                let res: Value = ch_pres.request("List", &json!({})).await.unwrap();
                assert!(res.get("error").is_none(), "{res}");
            }
        });
        let t_writer = tokio::spawn(async move {
            for i in 0..ITERS {
                let res: Value = ch_acct
                    .request(
                        "UpdateDisplayName",
                        &json!({ "display_name": format!("Alice {i}") }),
                    )
                    .await
                    .unwrap();
                assert!(res.get("error").is_none(), "{res}");
            }
        });
        let (r1, r2, r3, r4, r5) = tokio::join!(t_fields, t_front, t_nodes, t_pres, t_writer);
        r1.unwrap();
        r2.unwrap();
        r3.unwrap();
        r4.unwrap();
        r5.unwrap();
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), run)
        .await
        .expect("verification_gate / identity_gate deadlock detected");

    unison_server.shutdown().await.unwrap();
}

#[tokio::test]
async fn delete_account_anonymizes_left_and_removed_direct_rooms() {
    use chronista_hub_server::presence::resolve_caller;
    use chronista_hub_server::storage::{MembershipScope, MessageInput};
    use std::collections::BTreeSet;

    let (r, db, _hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let alice_sub = "auth0|left-dm-alice";
    let bob_sub = "auth0|left-dm-bob";

    claim(&r, Some(alice_sub), json!({ "handle": "left-alice" })).await;
    patch_me(&r, alice_sub, json!({ "displayName": "Alice Secret Name" })).await;
    let alice = st.get_user_by_sub(alice_sub).await.unwrap().unwrap();
    claim(&r, Some(bob_sub), json!({ "handle": "left-bob" })).await;
    let bob = st.get_user_by_sub(bob_sub).await.unwrap().unwrap();
    let org = st
        .create_organization(&bob.usr_id, "left-bob-org", Some("Bob Org"))
        .await
        .unwrap();

    // Personal direct room opened by Alice, Alice posts a message, then Alice leaves.
    let personal_dm = st
        .open_direct_contact(&alice.usr_id, "Alice Secret Name (@left-alice)", &bob)
        .await
        .unwrap();
    let alice_caller = resolve_caller(&st, alice_sub).await.unwrap();
    st.send_room_message(
        &personal_dm.room_id,
        &alice_caller,
        &BTreeSet::new(),
        &MessageInput {
            body: "hi bob".into(),
            target: None,
            as_machine: None,
        },
    )
    .await
    .unwrap();
    st.remove_member(
        &MembershipScope::Room(personal_dm.room_id.clone()),
        &alice.usr_id,
        &alice.usr_id,
    )
    .await
    .unwrap();
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM room_member WHERE room_id = $rm AND member_user = $u",
            json!({ "rm": personal_dm.room_id, "u": alice.usr_id })
        )
        .await,
        0
    );

    // Org direct room opened by Alice toward Bob's Org, Alice posts, then Bob removes/bans Alice.
    let org_dm = st
        .open_direct_contact(&alice.usr_id, "Alice Secret Name (@left-alice)", &org)
        .await
        .unwrap();
    st.send_room_message(
        &org_dm.room_id,
        &alice_caller,
        &BTreeSet::new(),
        &MessageInput {
            body: "hi org".into(),
            target: None,
            as_machine: None,
        },
    )
    .await
    .unwrap();
    st.remove_member(
        &MembershipScope::Room(org_dm.room_id.clone()),
        &bob.usr_id,
        &alice.usr_id,
    )
    .await
    .unwrap();
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM room_ban WHERE room_id = $rm AND member_user = $u",
            json!({ "rm": org_dm.room_id, "u": alice.usr_id })
        )
        .await,
        1
    );

    let (status, deleted) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], true, "{deleted}");

    // Both surviving direct rooms must be anonymized despite Alice having no room_member row.
    let pd_row: Vec<Value> = db
        .conn()
        .query("SELECT name, created_by, direct_user, direct_key FROM room WHERE room_id = $rm")
        .bind(("rm", personal_dm.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(pd_row[0]["name"], "退会済みユーザー", "{pd_row:?}");
    assert_eq!(pd_row[0]["created_by"], bob.usr_id, "{pd_row:?}");
    assert_eq!(pd_row[0]["direct_user"], bob.usr_id, "{pd_row:?}");
    assert!(pd_row[0]["direct_key"].is_null(), "{pd_row:?}");

    let od_row: Vec<Value> = db
        .conn()
        .query("SELECT name, created_by, direct_user, direct_key FROM room WHERE room_id = $rm")
        .bind(("rm", org_dm.room_id.clone()))
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(od_row[0]["name"], "退会済みユーザー", "{od_row:?}");
    assert_eq!(od_row[0]["created_by"], org.usr_id, "{od_row:?}");
    assert!(od_row[0]["direct_key"].is_null(), "{od_row:?}");

    // Messages anonymized and room_ban cleared.
    for rid in [&personal_dm.room_id, &org_dm.room_id] {
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM room_message WHERE room_id = $rm AND sender_id = $u",
                json!({ "rm": rid, "u": alice.usr_id })
            )
            .await,
            0
        );
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM room_message WHERE room_id = $rm AND sender_id = 'deleted'",
                json!({ "rm": rid })
            )
            .await,
            1
        );
    }
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM room_ban WHERE member_user = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
}

#[tokio::test]
async fn unison_idle_pre_delete_connection_is_fenced_and_old_delete_resend_preserves_new_account() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (_r, db, hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let unison_server = chronista_hub_server::unison_server::spawn_unison_with_presence(
        "[::1]:0",
        chronista_hub_server::config::UnisonCert::Dev,
        None,
        Arc::new(StubVerifier),
        true,
        st.clone(),
        hub,
    )
    .await
    .unwrap();
    let addr = unison_server.local_addr().to_string();
    let sub = "auth0|idle-epoch-alice";

    // Authenticate both connections BEFORE deletion; conn_idle opens zero channels before deletion.
    let conn_deleter = unison::ProtocolClient::insecure_localhost().unwrap();
    conn_deleter
        .connect_with_credential(&addr, user_jwt(sub).as_bytes())
        .await
        .unwrap();
    let ch_del = conn_deleter.open_channel("account").await.unwrap();
    let me: Value = ch_del.request("GetMe", &json!({})).await.unwrap();
    let old_usr_id = me["usrId"].as_str().unwrap().to_string();

    let conn_idle = unison::ProtocolClient::insecure_localhost().unwrap();
    conn_idle
        .connect_with_credential(&addr, user_jwt(sub).as_bytes())
        .await
        .unwrap();

    // Delete via conn_deleter.
    let del1: Value = ch_del.request("DeleteAccount", &json!({})).await.unwrap();
    assert_eq!(del1["deleted"], true, "{del1}");
    assert_eq!(del1["usrId"], old_usr_id, "{del1}");
    assert!(st.get_user_by_sub(sub).await.unwrap().is_none());

    // conn_idle opens account channel for the first time AFTER deletion -> MUST be fenced!
    let ch_idle = conn_idle.open_channel("account").await.unwrap();
    let idle_me: Value = ch_idle.request("GetMe", &json!({})).await.unwrap();
    assert!(
        idle_me["error"]
            .as_str()
            .is_some_and(|e| e.contains("account deleted")),
        "{idle_me}"
    );
    assert!(st.get_user_by_sub(sub).await.unwrap().is_none());

    // Fresh login on a new connection creates a new usr_id.
    let conn_new = unison::ProtocolClient::insecure_localhost().unwrap();
    conn_new
        .connect_with_credential(&addr, user_jwt(sub).as_bytes())
        .await
        .unwrap();
    let ch_new = conn_new.open_channel("account").await.unwrap();
    let fresh: Value = ch_new.request("GetMe", &json!({})).await.unwrap();
    let new_usr_id = fresh["usrId"].as_str().unwrap().to_string();
    assert_ne!(new_usr_id, old_usr_id, "{fresh}");

    // Resending DeleteAccount on either pre-deletion connection must be a safe no-op.
    let resend_del: Value = ch_del.request("DeleteAccount", &json!({})).await.unwrap();
    assert_eq!(resend_del["deleted"], true, "{resend_del}");
    assert_eq!(resend_del["alreadyDeleted"], true, "{resend_del}");

    let resend_idle: Value = ch_idle.request("DeleteAccount", &json!({})).await.unwrap();
    assert_eq!(resend_idle["deleted"], true, "{resend_idle}");
    assert_eq!(resend_idle["alreadyDeleted"], true, "{resend_idle}");

    let still_here = st.get_user_by_sub(sub).await.unwrap().unwrap();
    assert_eq!(still_here.usr_id, new_usr_id);

    unison_server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_account_races_with_direct_storage_writers_leave_no_orphans() {
    use chronista_hub_server::model::Publication;
    use chronista_hub_server::storage::{ActivityItem, RoomFault, RoomOptions};

    let (r, db, _hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());

    for i in 0..8 {
        let sub = format!("auth0|db-race-alice-{i}");
        let handle = format!("db-race-{i}");
        let (status, _) = claim(&r, Some(&sub), json!({ "handle": handle })).await;
        assert_eq!(status, StatusCode::CREATED);
        let alice = st.get_user_by_sub(&sub).await.unwrap().unwrap();
        let uid = alice.usr_id.clone();

        let pub_item = Publication {
            publisher_usr_id: uid.clone(),
            slug: format!("pub-{i}"),
            url: "https://app.creo-memories.in/r/race".into(),
            title: None,
            app_id: "creo-memories".into(),
            updated_at: None,
        };
        let act_item = ActivityItem {
            item_key: format!("act-{i}"),
            kind: "note".into(),
            title: "Race Act".into(),
            summary: None,
            url: Some("https://app.creo-memories.in/a/race".into()),
            published_at: "2026-12-30T00:00:00Z".into(),
            app_id: "creo-memories".into(),
        };

        let persona_val = json!({ "v": 1, "seed": i + 1 });
        let room_opts = RoomOptions::default();
        let (del_res, pub_res, act_res, persona_res, room_res) = tokio::join!(
            st.delete_account(&alice),
            st.put_publication(&pub_item, &uid),
            st.put_activity(&uid, &act_item, &uid),
            st.set_persona(&uid, &persona_val),
            st.create_room(&uid, "Race Room", None, room_opts),
        );
        assert!(matches!(
            del_res.unwrap(),
            chronista_hub_server::storage::DeleteAccountOutcome::Deleted { .. }
        ));
        let _ = (pub_res, act_res, persona_res, room_res);

        assert!(st.get_user_by_sub(&sub).await.unwrap().is_none());
        for (tbl, col) in [
            ("publication", "publisher_usr_id"),
            ("activity_item", "owner_usr_id"),
            ("user_persona", "usr_id"),
            ("room", "created_by"),
            ("room_member", "member_user"),
        ] {
            assert_eq!(
                count_rows(
                    &db,
                    &format!("SELECT VALUE 1 FROM {tbl} WHERE {col} = $u"),
                    json!({ "u": uid })
                )
                .await,
                0,
                "orphan row in {tbl} for iter {i}"
            );
        }
    }

    // Post-deletion put_activity fails with RoomFault::Forbidden and HTTP rejects cleanly.
    let sub = "auth0|post-del-act-alice";
    claim(&r, Some(sub), json!({ "handle": "post-del-act" })).await;
    let alice = st.get_user_by_sub(sub).await.unwrap().unwrap();
    let (status, _) = delete_me_http(&r, sub).await;
    assert_eq!(status, StatusCode::OK);

    let act_err = st
        .put_activity(
            &alice.usr_id,
            &ActivityItem {
                item_key: "orphan-act".into(),
                kind: "note".into(),
                title: "Should Fail".into(),
                summary: None,
                url: Some("https://app.creo-memories.in/a/orphan".into()),
                published_at: "2026-12-30T00:00:00Z".into(),
                app_id: "creo-memories".into(),
            },
            &alice.usr_id,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            act_err.downcast_ref::<RoomFault>(),
            Some(RoomFault::Forbidden)
        ),
        "expected RoomFault::Forbidden, got: {act_err:?}"
    );

    let req_act = Request::builder()
        .method("PUT")
        .uri("/v1/activities/post-del-act/orphan-act")
        .header("content-type", "application/json")
        .header("x-app-token", "app:creo-memories:register_publication")
        .body(Body::from(
            json!({
                "actorSub": sub,
                "title": "Orphan",
                "url": "https://app.creo-memories.in/a/orphan"
            })
            .to_string(),
        ))
        .unwrap();
    let (act_status, _) = send(&r, req_act).await;
    assert!(
        matches!(act_status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "unexpected HTTP activity status: {act_status}"
    );

    let req_pub = Request::builder()
        .method("PUT")
        .uri("/v1/publications/post-del-act/orphan-pub")
        .header("content-type", "application/json")
        .header("x-app-token", "app:creo-memories:register_publication")
        .body(Body::from(
            json!({
                "actorSub": sub,
                "url": "https://app.creo-memories.in/r/orphan"
            })
            .to_string(),
        ))
        .unwrap();
    let (pub_status, _) = send(&r, req_pub).await;
    assert!(
        matches!(pub_status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "unexpected HTTP publication status: {pub_status}"
    );

    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM activity_item WHERE owner_usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM publication WHERE publisher_usr_id = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_account_races_with_invite_member_leave_no_orphan_invites() {
    use chronista_hub_server::storage::{MembershipScope, RoomOptions};

    let (r, db, _hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let bob_sub = "auth0|inv-race-bob";
    let (status, _) = claim(&r, Some(bob_sub), json!({ "handle": "inv-race-bob" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let bob = st.get_user_by_sub(bob_sub).await.unwrap().unwrap();
    let bob_org = st
        .create_organization(&bob.usr_id, "inv-race-org", Some("Inv Race Org"))
        .await
        .unwrap();
    let bob_room = st
        .create_room(&bob.usr_id, "Inv Race Room", None, RoomOptions::default())
        .await
        .unwrap();

    for i in 0..8 {
        let sub = format!("auth0|inv-race-alice-{i}");
        let handle = format!("inv-alice-{i}");
        let (status, _) = claim(&r, Some(&sub), json!({ "handle": handle })).await;
        assert_eq!(status, StatusCode::CREATED);
        let alice = st.get_user_by_sub(&sub).await.unwrap().unwrap();
        let org_scope = MembershipScope::Org(bob_org.usr_id.clone());
        let room_scope = MembershipScope::Room(bob_room.room_id.clone());

        let (del_res, org_inv, room_inv) = tokio::join!(
            st.delete_account(&alice),
            st.invite_member(&org_scope, &bob.usr_id, &alice.usr_id, "member"),
            st.invite_member(&room_scope, &bob.usr_id, &alice.usr_id, "member"),
        );
        assert!(matches!(
            del_res.unwrap(),
            chronista_hub_server::storage::DeleteAccountOutcome::Deleted { .. }
        ));
        let _ = (org_inv, room_inv);

        assert!(st.get_user_by_sub(&sub).await.unwrap().is_none());
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM org_invite WHERE invitee_user = $u",
                json!({ "u": alice.usr_id })
            )
            .await,
            0,
            "orphan org_invite for iter {i}"
        );
        assert_eq!(
            count_rows(
                &db,
                "SELECT VALUE 1 FROM room_invite WHERE invitee_user = $u",
                json!({ "u": alice.usr_id })
            )
            .await,
            0,
            "orphan room_invite for iter {i}"
        );
    }
}

#[tokio::test]
async fn delete_account_clears_user_blocks_and_anonymizes_abuse_reports() {
    let (r, db, _hub) = router_with_shared_hub().await;
    let st = Storage::new(db.clone());
    let alice_sub = "auth0|mod-del-alice";
    let bob_sub = "auth0|mod-del-bob";
    let alice = st.ensure_user(alice_sub).await.unwrap();
    let bob = st.ensure_user(bob_sub).await.unwrap();

    st.block_user(&alice.usr_id, &bob.usr_id).await.unwrap();
    st.block_user(&bob.usr_id, &alice.usr_id).await.unwrap();
    let alice_caller = chronista_hub_server::presence::resolve_caller(&st, alice_sub)
        .await
        .unwrap();
    let bob_caller = chronista_hub_server::presence::resolve_caller(&st, bob_sub)
        .await
        .unwrap();
    st.create_abuse_report(
        &alice_caller,
        &Default::default(),
        chronista_hub_server::storage::ReportInput {
            target_kind: "user".into(),
            room_id: None,
            msg_id: None,
            target_user: Some(bob.usr_id.clone()),
            reason: "harassment".into(),
            detail: None,
        },
    )
    .await
    .unwrap();
    st.create_abuse_report(
        &bob_caller,
        &Default::default(),
        chronista_hub_server::storage::ReportInput {
            target_kind: "user".into(),
            room_id: None,
            msg_id: None,
            target_user: Some(alice.usr_id.clone()),
            reason: "spam".into(),
            detail: None,
        },
    )
    .await
    .unwrap();

    let (status, deleted) = delete_me_http(&r, alice_sub).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM user_block WHERE blocker_user = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM user_block WHERE blocked_user = $u",
            json!({ "u": alice.usr_id })
        )
        .await,
        0
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM abuse_report WHERE reporter_user = 'deleted'",
            json!({})
        )
        .await,
        1
    );
    assert_eq!(
        count_rows(
            &db,
            "SELECT VALUE 1 FROM abuse_report WHERE target_user = 'deleted'",
            json!({})
        )
        .await,
        1
    );
}
