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

// ---------------------------------------------------------------------------
// migration 019: world → machine 語彙の引き継ぎ（forward-only・冪等）
// ---------------------------------------------------------------------------

const MACHINE_VOCABULARY: &str = "019_machine_vocabulary";

/// 019 より前の migration だけを使い捨て dir に写す（旧語彙の DB を再現する）。
fn migrations_before_019() -> PathBuf {
    let dir = unique_tmp_dir("pre-019");
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(migrations_dir()).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".surql") && name.as_str() < MACHINE_VOCABULARY {
            std::fs::copy(entry.path(), dir.join(&name)).unwrap();
        }
    }
    dir
}

const LEGACY_ROWS: &str = r#"
CREATE hub_resource:legacy_shared CONTENT {
    rid: 'vp-node:nd_shared', type: 'vp-node', path: '/@alice/vp/nodes/nd_shared',
    handle: 'alice', visibility: 'shared', payload: {}, createdAt: '2026-12-01T00:00:00Z', updatedAt: '2026-12-01T00:00:00Z',
    audience: { users: ['usr_bob'], worlds: ['nd_bob', 'nd_carol'] }
};
CREATE hub_resource:no_audience CONTENT {
    rid: 'vp-node:nd_plain', type: 'vp-node', path: '/@alice/vp/nodes/nd_plain',
    handle: 'alice', visibility: 'public', payload: {}, createdAt: '2026-12-01T00:00:00Z', updatedAt: '2026-12-01T00:00:00Z'
};
CREATE room_world CONTENT { room_id: 'rm_a', node_id: 'nd_bob', added_by: 'usr_alice' };
CREATE room_world CONTENT { room_id: 'rm_a', node_id: 'nd_carol', added_by: 'usr_alice' };
CREATE room_message CONTENT { msg_id: 'msg_w', room_id: 'rm_a', seq: 1, sender_kind: 'vp-world', sender_id: 'nd_bob', body: 'hi' };
CREATE room_message CONTENT { msg_id: 'msg_h', room_id: 'rm_a', seq: 2, sender_kind: 'human', sender_id: 'usr_alice', body: 'yo' };
"#;

async fn assert_machine_vocabulary(db: &chronista_hub_server::db::Db, label: &str) {
    let mut res = db
        .conn()
        .query("SELECT VALUE audience FROM ONLY hub_resource:legacy_shared")
        .query("SELECT VALUE audience FROM ONLY hub_resource:no_audience")
        .query("SELECT room_id, node_id, added_by FROM room_machine ORDER BY node_id")
        .query("SELECT VALUE sender_kind FROM room_message ORDER BY seq")
        .await
        .unwrap()
        .check()
        .unwrap();
    let shared: Option<serde_json::Value> = res.take(0).unwrap();
    let plain: Option<serde_json::Value> = res.take(1).unwrap();
    let enrolled: Vec<serde_json::Value> = res.take(2).unwrap();
    let kinds: Vec<String> = res.take(3).unwrap();
    assert_eq!(
        shared,
        Some(serde_json::json!({ "users": ["usr_bob"], "machines": ["nd_bob", "nd_carol"] })),
        "{label}: audience.worlds moves to audience.machines"
    );
    assert_eq!(plain, None, "{label}: rows without audience stay untouched");
    assert_eq!(
        enrolled,
        vec![
            serde_json::json!({ "room_id": "rm_a", "node_id": "nd_bob", "added_by": "usr_alice" }),
            serde_json::json!({ "room_id": "rm_a", "node_id": "nd_carol", "added_by": "usr_alice" }),
        ],
        "{label}: room_world rows are copied once into room_machine"
    );
    assert_eq!(kinds, vec!["machine", "human"], "{label}: sender_kind");
}

/// 旧語彙のデータを持つ DB に 019 を当て、さらに 019 の本文を 2 回流しても結果が変わらないこと。
async fn check_machine_vocabulary_migration(db: &chronista_hub_server::db::Db, label: &str) {
    let pre = migrations_before_019();
    run_pending_migrations(db, &pre).await.unwrap();
    db.conn().query(LEGACY_ROWS).await.unwrap().check().unwrap();

    let applied = run_pending_migrations(db, migrations_dir()).await.unwrap();
    assert_eq!(
        applied.first().map(String::as_str),
        Some(MACHINE_VOCABULARY),
        "{label}: {applied:?}"
    );
    assert!(
        applied.iter().any(|m| m == "020_fields"),
        "{label}: 020_fields must be applied: {applied:?}"
    );
    assert_machine_vocabulary(db, label).await;

    let body =
        std::fs::read_to_string(migrations_dir().join(format!("{MACHINE_VOCABULARY}.surql")))
            .unwrap();
    for round in 0..2 {
        db.conn()
            .query(body.as_str())
            .await
            .unwrap()
            .check()
            .unwrap_or_else(|e| panic!("{label}: re-run {round} of 019 failed: {e}"));
        assert_machine_vocabulary(db, &format!("{label} re-run {round}")).await;
    }

    let fields_body = std::fs::read_to_string(migrations_dir().join("020_fields.surql")).unwrap();
    for round in 0..2 {
        db.conn()
            .query(fields_body.as_str())
            .await
            .unwrap()
            .check()
            .unwrap_or_else(|e| panic!("{label}: re-run {round} of 020 failed: {e}"));
    }

    let err = db
        .conn()
        .query("CREATE room_message CONTENT { msg_id: 'msg_old', room_id: 'rm_a', seq: 3, sender_kind: 'vp-world', sender_id: 'nd_bob', body: 'old' }")
        .await
        .unwrap()
        .check();
    assert!(
        err.is_err(),
        "{label}: 'vp-world' sender_kind is rejected after 019"
    );

    // 022_room_machine_owner backfill + sender_owner + orphaned Org owner cleanup + idempotency verification.
    let m022 =
        std::fs::read_to_string(migrations_dir().join("022_room_machine_owner.surql")).unwrap();
    db.conn()
        .query(
            "CREATE user:usr_mig_alice CONTENT { usr_id: 'usr_mig_alice', account_type: 'user', handle: 'mig-alice', creo_sub: 'sub_mig_alice', locale: 'ja' };
             CREATE user:usr_mig_bob CONTENT { usr_id: 'usr_mig_bob', account_type: 'user', handle: 'mig-bob', creo_sub: 'sub_mig_bob', locale: 'ja' };
             CREATE user:usr_mig_org CONTENT { usr_id: 'usr_mig_org', account_type: 'organization', handle: 'mig-org', locale: 'ja' };
             CREATE org_membership CONTENT { org_user: 'usr_mig_org', member_user: 'usr_mig_alice', role: 'owner' };
             CREATE room:rm_mig_org CONTENT { room_id: 'rm_mig_org', name: 'Mig Org Room', org_user: 'usr_mig_org', created_by: 'usr_mig_alice' };
             CREATE room:rm_mig_ind CONTENT { room_id: 'rm_mig_ind', name: 'Mig Ind Room', created_by: 'usr_mig_bob' };
             CREATE room_member CONTENT { room_id: 'rm_mig_org', member_user: 'usr_mig_alice', role: 'owner' };
             CREATE room_member CONTENT { room_id: 'rm_mig_org', member_user: 'usr_mig_departed', role: 'owner' };
             CREATE room_member CONTENT { room_id: 'rm_mig_org', member_user: 'usr_mig_guest', role: 'member' };
             CREATE room_member CONTENT { room_id: 'rm_mig_ind', member_user: 'usr_mig_bob', role: 'owner' };
             CREATE hub_resource:`vp-node:nd_by_org` CONTENT { rid: 'vp-node:nd_by_org', type: 'vp-node', path: '/', handle: 'mig-org', owner: 'usr_mig_org', visibility: 'private', payload: {}, createdAt: '2027-01-01T00:00:00Z', updatedAt: '2027-01-01T00:00:00Z' };
             CREATE hub_resource:`vp-node:nd_by_id` CONTENT { rid: 'vp-node:nd_by_id', type: 'vp-node', path: '/', handle: 'mig-alice', owner: 'usr_mig_alice', visibility: 'private', payload: {}, createdAt: '2027-01-01T00:00:00Z', updatedAt: '2027-01-01T00:00:00Z' };
             CREATE hub_resource:`vp-node:nd_by_sub` CONTENT { rid: 'vp-node:nd_by_sub', type: 'vp-node', path: '/', handle: 'mig-bob', owner: 'sub_mig_bob', visibility: 'private', payload: {}, createdAt: '2027-01-01T00:00:00Z', updatedAt: '2027-01-01T00:00:00Z' };
             CREATE hub_resource:`vp-node:nd_hijacked` CONTENT { rid: 'vp-node:nd_hijacked', type: 'vp-node', path: '/', handle: 'mig-bob', owner: 'usr_mig_bob', visibility: 'private', payload: {}, createdAt: '2027-01-01T00:00:00Z', updatedAt: '2027-01-01T00:00:00Z' };
             CREATE room_machine CONTENT { room_id: 'rm_mig', node_id: 'nd_by_org', added_by: 'usr_mig_alice' };
             CREATE room_machine CONTENT { room_id: 'rm_mig', node_id: 'nd_by_id', added_by: 'usr_mig_alice' };
             CREATE room_machine CONTENT { room_id: 'rm_mig', node_id: 'nd_by_sub', added_by: 'usr_mig_bob' };
             CREATE room_machine CONTENT { room_id: 'rm_mig', node_id: 'nd_hijacked', added_by: 'usr_mig_alice' };
             CREATE room_machine CONTENT { room_id: 'rm_mig', node_id: 'nd_fallback', added_by: 'usr_adder' };
             CREATE room_message CONTENT { msg_id: 'msg_so_none', room_id: 'rm_mig_org', seq: 1, sender_kind: 'machine', sender_id: 'nd_by_id', body: 'legacy' };",
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    for round in 0..2 {
        db.conn()
            .query(m022.as_str())
            .await
            .unwrap()
            .check()
            .unwrap_or_else(|e| panic!("{label}: re-run {round} of 022 failed: {e}"));
        let rows: Vec<serde_json::Value> = db
            .conn()
            .query("SELECT node_id, owner_user FROM room_machine WHERE room_id = 'rm_mig' ORDER BY node_id")
            .await
            .unwrap()
            .take(0)
            .unwrap();
        let mapped: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| {
                (
                    r["node_id"].as_str().unwrap(),
                    r["owner_user"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            mapped,
            vec![
                ("nd_by_id", "usr_mig_alice"),
                ("nd_by_org", "usr_mig_org"),
                ("nd_by_sub", "usr_mig_bob"),
                ("nd_fallback", "usr_adder"),
                ("nd_hijacked", "usr_mig_alice"),
            ],
            "{label}: 022 backfill round {round}"
        );
        let members: Vec<serde_json::Value> = db
            .conn()
            .query("SELECT room_id, member_user, role FROM room_member WHERE room_id IN ['rm_mig_org', 'rm_mig_ind'] ORDER BY room_id, member_user")
            .await
            .unwrap()
            .take(0)
            .unwrap();
        let member_rows: Vec<(&str, &str, &str)> = members
            .iter()
            .map(|r| {
                (
                    r["room_id"].as_str().unwrap(),
                    r["member_user"].as_str().unwrap(),
                    r["role"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            member_rows,
            vec![
                ("rm_mig_ind", "usr_mig_bob", "owner"),
                ("rm_mig_org", "usr_mig_alice", "owner"),
                ("rm_mig_org", "usr_mig_guest", "member"),
            ],
            "{label}: 022 orphaned org owner cleanup round {round}"
        );
    }
    db.conn()
        .query("CREATE room_message CONTENT { msg_id: 'msg_so_set', room_id: 'rm_mig_org', seq: 2, sender_kind: 'machine', sender_id: 'nd_by_id', sender_owner: 'usr_mig_alice', body: 'new' };")
        .await
        .unwrap()
        .check()
        .unwrap();
    let msgs: Vec<serde_json::Value> = db
        .conn()
        .query("SELECT msg_id, sender_owner FROM room_message WHERE room_id = 'rm_mig_org' ORDER BY seq")
        .await
        .unwrap()
        .take(0)
        .unwrap();
    assert_eq!(msgs.len(), 2, "{label}: {msgs:?}");
    assert_eq!(msgs[0]["msg_id"], "msg_so_none");
    assert!(
        msgs[0]["sender_owner"].is_null(),
        "{label}: expected legacy sender_owner NONE/null, got {:?}",
        msgs[0]["sender_owner"]
    );
    assert_eq!(msgs[1]["msg_id"], "msg_so_set");
    assert_eq!(msgs[1]["sender_owner"], "usr_mig_alice");
    std::fs::remove_dir_all(&pre).unwrap();
}

#[tokio::test]
async fn embedded_migration_019_moves_world_vocabulary_to_machine_idempotently() {
    let dir = unique_tmp_dir("mig019");
    let url = format!("surrealkv://{}", dir.display());
    let db = connect(&url, None, "chronista", "hub").await.unwrap();
    check_machine_vocabulary_migration(&db, "surrealkv").await;
    db.conn().shutdown().await.unwrap();
    drop(db);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn ws_migration_019_moves_world_vocabulary_to_machine_idempotently() {
    let Ok(url) = std::env::var("CHRONISTA_HUB_SURREAL_TEST_URL") else {
        eprintln!("[skip] ws_migration_019: CHRONISTA_HUB_SURREAL_TEST_URL not set");
        return;
    };
    let _serial = WS_SERIAL.lock().await;
    let auth = DbAuth {
        level: DbAuthLevel::Root,
        username: std::env::var("CHRONISTA_HUB_SURREAL_TEST_USERNAME").unwrap_or("root".into()),
        password: std::env::var("CHRONISTA_HUB_SURREAL_TEST_PASSWORD").unwrap_or("root".into()),
    };
    let dbname = format!("hub_mig019_{}", std::process::id());
    let db = connect(&url, Some(&auth), "chronista_test", &dbname)
        .await
        .unwrap();
    check_machine_vocabulary_migration(&db, "ws").await;
    db.conn()
        .query(format!("REMOVE DATABASE {dbname}"))
        .await
        .unwrap()
        .check()
        .unwrap();
}
