// bootstrap が共有 namespace の DDL を発行するため、使い捨てのローカル server 専用。

use std::path::{Path, PathBuf};

use chronista_hub_server::config::{DbAuth, DbAuthLevel};
use chronista_hub_server::db::{connect, run_pending_migrations};

fn migrations_dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../migrations"))
}

fn migration_count() -> usize {
    std::fs::read_dir(migrations_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".surql"))
        .count()
}

// 同じ server への bootstrap DDL が write conflict になるため、ws テストを直列化する。
static WS_SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn unique_tmp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("hub-{label}-{}-{nanos}", std::process::id()))
}

#[tokio::test]
async fn embedded_urls_persist_across_reopen() {
    for scheme in ["surrealkv", "rocksdb"] {
        let dir = unique_tmp_dir(scheme);
        let url = format!("{scheme}://{}", dir.display());
        let db = connect(&url, None, "chronista", "hub").await.unwrap();
        let applied = run_pending_migrations(&db, migrations_dir()).await.unwrap();
        assert_eq!(applied.len(), migration_count());
        db.conn()
            .query("CREATE persistence_probe:one SET marker = 'persisted'")
            .await
            .unwrap()
            .check()
            .unwrap();
        db.conn().shutdown().await.unwrap();
        drop(db);

        let reopened = connect(&url, None, "chronista", "hub").await.unwrap();
        let again = run_pending_migrations(&reopened, migrations_dir())
            .await
            .unwrap();
        assert!(
            again.is_empty(),
            "{scheme}: migrations re-applied: {again:?}"
        );
        let markers: Vec<String> = reopened
            .conn()
            .query("SELECT VALUE marker FROM persistence_probe")
            .await
            .unwrap()
            .take(0)
            .unwrap();
        assert_eq!(markers, vec!["persisted"], "{scheme}");
        reopened.conn().shutdown().await.unwrap();
        drop(reopened);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[tokio::test]
async fn ws_url_connects_signs_in_and_migrates() {
    let Ok(url) = std::env::var("CHRONISTA_HUB_SURREAL_TEST_URL") else {
        eprintln!(
            "[skip] ws_url_connects_signs_in_and_migrates: CHRONISTA_HUB_SURREAL_TEST_URL not set"
        );
        return;
    };
    let _serial = WS_SERIAL.lock().await;
    let auth = DbAuth {
        level: DbAuthLevel::Root,
        username: std::env::var("CHRONISTA_HUB_SURREAL_TEST_USERNAME").unwrap_or("root".into()),
        password: std::env::var("CHRONISTA_HUB_SURREAL_TEST_PASSWORD").unwrap_or("root".into()),
    };
    let dbname = format!("hub_test_{}", std::process::id());

    let db = connect(&url, Some(&auth), "chronista_test", &dbname)
        .await
        .unwrap();
    let applied = run_pending_migrations(&db, migrations_dir()).await.unwrap();
    assert_eq!(
        applied.len(),
        migration_count(),
        "remote DB applies all migrations: {applied:?}"
    );

    db.conn()
        .query(format!("REMOVE DATABASE {dbname}"))
        .await
        .unwrap()
        .check()
        .unwrap();
}

#[tokio::test]
async fn ws_database_user_applies_later_migrations() {
    let Ok(url) = std::env::var("CHRONISTA_HUB_SURREAL_TEST_URL") else {
        eprintln!(
            "[skip] ws_database_user_applies_later_migrations: CHRONISTA_HUB_SURREAL_TEST_URL not set"
        );
        return;
    };
    let _serial = WS_SERIAL.lock().await;
    let root = DbAuth {
        level: DbAuthLevel::Root,
        username: std::env::var("CHRONISTA_HUB_SURREAL_TEST_USERNAME").unwrap_or("root".into()),
        password: std::env::var("CHRONISTA_HUB_SURREAL_TEST_PASSWORD").unwrap_or("root".into()),
    };
    let dbname = format!("hub_dbuser_{}", std::process::id());

    let admin = connect(&url, Some(&root), "chronista_test", &dbname)
        .await
        .unwrap();
    run_pending_migrations(&admin, migrations_dir())
        .await
        .unwrap();
    admin
        .conn()
        .query("DEFINE USER OVERWRITE hubsvc ON DATABASE PASSWORD 'pw-test' ROLES OWNER")
        .await
        .unwrap()
        .check()
        .unwrap();

    let dir = unique_tmp_dir("migrations");
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(migrations_dir()).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
    }
    std::fs::write(
        dir.join("008_test_probe.surql"),
        "DEFINE TABLE OVERWRITE probe SCHEMALESS;",
    )
    .unwrap();

    let svc = DbAuth {
        level: DbAuthLevel::Database,
        username: "hubsvc".into(),
        password: "pw-test".into(),
    };
    let db = connect(&url, Some(&svc), "chronista_test", &dbname)
        .await
        .unwrap();
    let applied = run_pending_migrations(&db, &dir).await.unwrap();
    assert_eq!(applied, vec!["008_test_probe".to_string()]);

    let _ = std::fs::remove_dir_all(&dir);
    admin
        .conn()
        .query(format!("REMOVE DATABASE {dbname}"))
        .await
        .unwrap()
        .check()
        .unwrap();
}
