use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use surrealdb::Surreal;
use surrealdb::engine::any::{self, Any};
use surrealdb::opt::auth::{Database, Namespace, Root};
use tokio::sync::{Mutex, Notify};

use crate::config::{DbAuth, DbAuthLevel};

pub type Conn = Surreal<Any>;

// Surreal::clone() によるサーバ側セッション増殖を避け、Arc で単一接続を共有する。
#[derive(Clone)]
pub struct Db {
    inner: Arc<Inner>,
}

struct Inner {
    conn: RwLock<Arc<Conn>>,
    target: Target,
    generation: AtomicU64,
    health: RwLock<DbHealth>,
    reconnecting: Mutex<()>,
    kick: Notify,
}

#[derive(Clone, Debug)]
struct Target {
    url: String,
    auth: Option<DbAuth>,
    ns: String,
    db: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbHealth {
    pub ok: bool,
    pub checked_at: Option<i64>,
    // DB の内部情報を公開しないよう、生のエラーは log だけに残す。
    pub last_error: Option<String>,
    pub last_error_at: Option<i64>,
    pub reconnects: u64,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("target", &self.inner.target)
            .field("generation", &self.generation())
            .finish()
    }
}

// RETURN 1 は壊れたセッションでも通るため、認証と ns/db 選択を要する INFO FOR DB で点検する。
const PING: &str = "INFO FOR DB";
const PING_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_CHECK_GAP: Duration = Duration::from_secs(1);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub async fn connect(
    url: &str,
    auth: Option<&DbAuth>,
    ns: &str,
    dbname: &str,
) -> anyhow::Result<Db> {
    let target = Target {
        url: url.to_string(),
        auth: auth.cloned(),
        ns: ns.to_string(),
        db: dbname.to_string(),
    };
    let conn = open(&target).await?;
    Ok(Db {
        inner: Arc::new(Inner {
            conn: RwLock::new(Arc::new(conn)),
            target,
            generation: AtomicU64::new(0),
            health: RwLock::new(DbHealth {
                ok: true,
                checked_at: None,
                last_error: None,
                last_error_at: None,
                reconnects: 0,
            }),
            reconnecting: Mutex::new(()),
            kick: Notify::new(),
        }),
    })
}

async fn open(t: &Target) -> anyhow::Result<Conn> {
    let db = any::connect(t.url.as_str()).await?;
    if let Some(auth) = &t.auth {
        let (username, password) = (auth.username.clone(), auth.password.clone());
        match auth.level {
            DbAuthLevel::Root => db.signin(Root { username, password }).await?,
            DbAuthLevel::Namespace => {
                db.signin(Namespace {
                    namespace: t.ns.clone(),
                    username,
                    password,
                })
                .await?
            }
            DbAuthLevel::Database => {
                db.signin(Database {
                    namespace: t.ns.clone(),
                    database: t.db.clone(),
                    username,
                    password,
                })
                .await?
            }
        };
    }
    db.use_ns(t.ns.as_str()).use_db(t.db.as_str()).await?;
    Ok(db)
}

pub async fn connect_mem(ns: &str, dbname: &str) -> anyhow::Result<Db> {
    connect("mem://", None, ns, dbname).await
}

impl Db {
    // 接続は呼び出し中だけ保持し、再接続後も古い接続を使い続けない。
    pub fn conn(&self) -> Arc<Conn> {
        Arc::clone(&self.inner.conn.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation.load(Ordering::SeqCst)
    }

    // embedded は開き直すと mem のデータが失われるため再接続しない。
    pub fn is_remote(&self) -> bool {
        let url = self.inner.target.url.as_str();
        ["ws://", "wss://", "http://", "https://"]
            .iter()
            .any(|p| url.starts_with(p))
    }

    pub fn health(&self) -> DbHealth {
        self.inner
            .health
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub async fn ping(&self) -> anyhow::Result<()> {
        let conn = self.conn();
        match tokio::time::timeout(PING_TIMEOUT, conn.query(PING)).await {
            Ok(r) => {
                r?.check()?;
                Ok(())
            }
            Err(_) => anyhow::bail!("db ping timed out after {}s", PING_TIMEOUT.as_secs()),
        }
    }

    // generation が進んでいれば、並行する要求による重複再接続を避ける。
    pub async fn reconnect_from(&self, seen: u64) -> anyhow::Result<()> {
        if !self.is_remote() {
            return Ok(());
        }
        let _one_at_a_time = self.inner.reconnecting.lock().await;
        if self.generation() != seen {
            return Ok(());
        }
        let fresh = tokio::time::timeout(CONNECT_TIMEOUT, open(&self.inner.target))
            .await
            .map_err(|_| {
                anyhow::anyhow!(
                    "db reconnect timed out after {}s",
                    CONNECT_TIMEOUT.as_secs()
                )
            })??;
        *self.inner.conn.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(fresh);
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        self.inner
            .health
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .reconnects += 1;
        tracing::warn!(url = %self.inner.target.url, "db: reconnected (new connection and session)");
        Ok(())
    }

    pub async fn check(&self) -> DbHealth {
        let seen = self.generation();
        let result = match self.ping().await {
            Ok(()) => Ok(()),
            Err(e) if self.is_remote() => {
                tracing::warn!(error = %e, "db: ping failed; reconnecting");
                match self.reconnect_from(seen).await {
                    Ok(()) => self.ping().await,
                    Err(re) => Err(re),
                }
            }
            Err(e) => Err(e),
        };
        self.record(result)
    }

    pub(crate) fn record(&self, result: anyhow::Result<()>) -> DbHealth {
        let mut h = self.inner.health.write().unwrap_or_else(|e| e.into_inner());
        let was_ok = h.ok;
        h.checked_at = Some(now_ms());
        match result {
            Ok(()) => {
                h.ok = true;
                if !was_ok {
                    tracing::info!(reconnects = h.reconnects, "db: recovered");
                }
            }
            Err(e) => {
                h.ok = false;
                h.last_error = Some(kind_of(&e).unwrap_or("error").to_string());
                h.last_error_at = h.checked_at;
                if was_ok {
                    tracing::error!(error = %e, "db: unavailable");
                }
            }
        }
        h.clone()
    }

    pub fn kick(&self) {
        self.inner.kick.notify_one();
    }

    pub fn spawn_watchdog(&self, every: Duration) -> tokio::task::JoinHandle<()> {
        let db = self.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(every);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            ticker.tick().await;
            loop {
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = db.inner.kick.notified() => {}
                }
                db.check().await;
                tokio::time::sleep(MIN_CHECK_GAP).await;
            }
        })
    }
}

pub fn is_unavailable(err: &anyhow::Error) -> bool {
    kind_of(err).is_some()
}

fn kind_of(err: &anyhow::Error) -> Option<&'static str> {
    use surrealdb::types::{AuthError, NotAllowedError, NotFoundError};
    for e in err.chain() {
        if let Some(se) = e.downcast_ref::<surrealdb::Error>() {
            if se.is_connection() {
                return Some("connection");
            }
            if matches!(se.not_found_details(), Some(NotFoundError::Session { .. })) {
                return Some("session");
            }
            if matches!(
                se.not_allowed_details(),
                Some(NotAllowedError::Auth(
                    AuthError::SessionExpired | AuthError::TokenExpired
                ))
            ) {
                return Some("auth");
            }
        }
    }
    const MARKERS: &[(&str, &str)] = &[
        ("Session not found", "session"),
        ("The session has expired", "auth"),
        // Anonymous access not allowed はサービス認証の喪失なので、接続破損として扱う。
        ("Anonymous access not allowed", "auth"),
        ("Failed to send command", "connection"),
        ("Connection uninitialised", "connection"),
        ("connection was closed", "connection"),
        ("Connection refused", "connection"),
        ("Connection reset", "connection"),
        ("db ping timed out", "timeout"),
        ("db reconnect timed out", "timeout"),
    ];
    err.chain().map(|e| e.to_string()).find_map(|m| {
        MARKERS
            .iter()
            .find(|(k, _)| m.contains(k))
            .map(|(_, kind)| *kind)
    })
}

// SDK の query 成功だけでは statement error を見逃すため Response::check も必要。
pub async fn run_pending_migrations(db: &Db, migrations_dir: &Path) -> anyhow::Result<Vec<String>> {
    let conn = db.conn();
    let applied = applied_migrations(&conn).await;

    let mut files: Vec<String> = std::fs::read_dir(migrations_dir)
        .map_err(|e| anyhow::anyhow!("read migrations dir {:?}: {e}", migrations_dir))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".surql"))
        .collect();
    files.sort();

    let mut applied_now = Vec::new();
    for file in files {
        let name = file.trim_end_matches(".surql").to_string();
        if applied.contains(&name) {
            continue;
        }
        let path = migrations_dir.join(&file);
        let surql = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("read migration {file}: {e}"))?;

        tracing::info!(migration = %name, "applying migration");
        conn.query(surql)
            .await
            .map_err(|e| anyhow::anyhow!("migration {name} failed: {e}"))?
            .check()
            .map_err(|e| anyhow::anyhow!("migration {name} returned errors: {e}"))?;

        conn.query("CREATE _migrations SET name = $name, applied_at = time::now()")
            .bind(("name", name.clone()))
            .await?
            .check()?;
        applied_now.push(name);
    }

    Ok(applied_now)
}

async fn applied_migrations(conn: &Conn) -> HashSet<String> {
    match conn.query("SELECT VALUE name FROM _migrations").await {
        Ok(mut res) => match res.take::<Vec<String>>(0) {
            Ok(names) => names.into_iter().collect(),
            Err(_) => HashSet::new(),
        },
        Err(_) => HashSet::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_errors_are_told_apart_from_query_errors() {
        use surrealdb::types::{AuthError, ConnectionError, NotAllowedError, NotFoundError};
        let typed: Vec<(anyhow::Error, &str)> = vec![
            (
                surrealdb::Error::not_found(
                    "Session not found: 47a7bd1b".into(),
                    NotFoundError::Session { id: None },
                )
                .into(),
                "session",
            ),
            (
                surrealdb::Error::connection("IO error".into(), ConnectionError::ConnectionFailed)
                    .into(),
                "connection",
            ),
            (
                surrealdb::Error::not_allowed(
                    "The session has expired".into(),
                    NotAllowedError::Auth(AuthError::SessionExpired),
                )
                .into(),
                "auth",
            ),
        ];
        for (e, kind) in typed {
            assert_eq!(kind_of(&e), Some(kind), "{e}");
            assert!(is_unavailable(&e.context("list_active_apps")));
        }
        for (m, kind) in [
            (
                "Session not found: 47a7bd1b-dbd6-4a7f-bc2c-5f258570c2da",
                "session",
            ),
            ("The session has expired", "auth"),
            (
                "Anonymous access not allowed: Not enough permissions to perform this action",
                "auth",
            ),
            ("Failed to send command: channel closed", "connection"),
            ("Connection uninitialised", "connection"),
            ("IO error: Connection refused (os error 61)", "connection"),
            ("db ping timed out after 5s", "timeout"),
        ] {
            assert_eq!(kind_of(&anyhow::anyhow!(m.to_string())), Some(kind), "{m}");
        }
        for m in [
            "Database index `user_handle_idx` already contains 'mito'",
            "Parse error: Unexpected token",
            "IAM error: Not enough permissions to perform this action",
            "Found 'WebSocket' for field `url`, but field must conform to: string::starts_with($value, 'https://')",
        ] {
            assert!(!is_unavailable(&anyhow::anyhow!(m.to_string())), "{m}");
        }
    }

    #[tokio::test]
    async fn clones_share_one_connection() {
        let db = connect_mem("chronista", "t").await.unwrap();
        let a = db.clone();
        assert!(
            Arc::ptr_eq(&db.conn(), &a.conn()),
            "a clone must not open a new SDK session"
        );
        assert!(!db.is_remote());
    }

    #[tokio::test]
    async fn embedded_checks_pass_and_never_reconnect() {
        let db = connect_mem("chronista", "t").await.unwrap();
        assert!(db.health().checked_at.is_none());
        let h = db.check().await;
        assert!(h.ok, "{h:?}");
        assert!(h.checked_at.is_some());
        db.reconnect_from(db.generation()).await.unwrap();
        assert_eq!(db.generation(), 0, "embedded engines are never reopened");
        assert_eq!(db.health().reconnects, 0);
    }
}
