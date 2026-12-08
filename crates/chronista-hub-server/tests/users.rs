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
