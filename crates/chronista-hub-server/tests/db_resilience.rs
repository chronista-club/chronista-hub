// namespace/database を作成・削除するため、使い捨てのローカル server 専用。
// SurrealQL INVALIDATE では SDK の認証を外せないため、SDK invalidate() で故障を再現する。

use std::sync::Arc;
use std::time::Duration;

use chronista_hub_server::config::{DbAuth, DbAuthLevel};
use chronista_hub_server::db::{Db, connect, is_unavailable};

// 同じ server への並列 DDL が write conflict になるため直列化する。
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn dbname(label: &str) -> String {
    format!("resilience_{label}_{}", std::process::id())
}

async fn cleanup(db: &Db, label: &str) {
    db.conn()
        .query(format!("REMOVE DATABASE IF EXISTS {}", dbname(label)))
        .await
        .unwrap()
        .check()
        .unwrap();
}

async fn remote(label: &str) -> Option<Db> {
    let url = std::env::var("CHRONISTA_HUB_SURREAL_TEST_URL").ok()?;
    let auth = DbAuth {
        level: DbAuthLevel::Root,
        username: std::env::var("CHRONISTA_HUB_SURREAL_TEST_USERNAME").unwrap_or("root".into()),
        password: std::env::var("CHRONISTA_HUB_SURREAL_TEST_PASSWORD").unwrap_or("root".into()),
    };
    Some(
        connect(&url, Some(&auth), "chronista_test", &dbname(label))
            .await
            .unwrap(),
    )
}

async fn break_the_session(db: &Db) {
    db.conn().invalidate().await.unwrap();
}

#[tokio::test]
async fn a_broken_session_is_replaced_by_a_fresh_connection() {
    let _serial = SERIAL.lock().await;
    let Some(db) = remote("replace").await else {
        eprintln!("skip: CHRONISTA_HUB_SURREAL_TEST_URL unset");
        return;
    };
    assert!(db.is_remote());
    db.ping().await.expect("a fresh connection answers");
    let before = db.conn();

    break_the_session(&db).await;
    let err = db
        .ping()
        .await
        .expect_err("the broken session must fail the ping");
    assert!(
        is_unavailable(&err),
        "a session without auth is a broken connection for the Hub: {err}"
    );

    let h = db.check().await;
    assert!(h.ok, "{h:?}");
    assert_eq!(h.reconnects, 1);
    assert_eq!(db.generation(), 1);
    assert!(
        !Arc::ptr_eq(&before, &db.conn()),
        "a new connection replaced the old one"
    );
    db.ping().await.expect("the new connection answers");

    let h = db.check().await;
    assert!(h.ok);
    assert_eq!(h.reconnects, 1);
    cleanup(&db, "replace").await;
}

#[tokio::test]
async fn concurrent_checks_reconnect_once() {
    let _serial = SERIAL.lock().await;
    let Some(db) = remote("concurrent").await else {
        eprintln!("skip: CHRONISTA_HUB_SURREAL_TEST_URL unset");
        return;
    };
    break_the_session(&db).await;
    let (a, b, c) = tokio::join!(db.check(), db.check(), db.check());
    assert!(a.ok && b.ok && c.ok, "{a:?} {b:?} {c:?}");
    assert_eq!(db.health().reconnects, 1, "one reconnect for one breakage");
    cleanup(&db, "concurrent").await;
}

#[tokio::test]
async fn a_kick_wakes_the_watchdog() {
    let _serial = SERIAL.lock().await;
    let Some(db) = remote("kick").await else {
        eprintln!("skip: CHRONISTA_HUB_SURREAL_TEST_URL unset");
        return;
    };
    let watchdog = db.spawn_watchdog(Duration::from_secs(3600));
    break_the_session(&db).await;
    db.kick();
    for _ in 0..100 {
        if db.health().reconnects == 1 && db.health().ok {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(db.health().reconnects, 1, "{:?}", db.health());
    db.ping().await.unwrap();
    watchdog.abort();
    cleanup(&db, "kick").await;
}
