mod account;
pub use account::DeleteAccountOutcome;
mod mailbox;
pub(crate) use mailbox::RoomMessageWithOwner;
pub use mailbox::{MailboxSnapshot, MessageDeletion, MessageInput, MessagePage, RoomMessage};
mod display;
mod rooms;
pub use rooms::{MAX_OWNED_ORGS, MembershipScope, Room, RoomFault, RoomOptions, RoomPatch};
mod fields;
mod front_door;
mod moderation;
mod persona;
pub use fields::{
    FieldPatch, FieldRow, NewField, validate_field_description, validate_field_title,
};
pub use front_door::{
    ActivityItem, ActivityPage, FrontSettings, FrontSettingsPatch, MAX_ACTIVITY_LIMIT, PinnedLink,
    valid_activity_kind, valid_item_key,
};
pub use moderation::{
    AbuseReport, BlockedUser, MAX_REPORT_DETAIL_CHARS, MAX_REPORTS_PER_HOUR, REPORT_REASONS,
    REPORT_STATUSES, ReportInput, ReportUpdate,
};

// SurrealDB の id は予約名なので、product の resource id は rid に保持する。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::db::Db;
use crate::model::{
    AppEntry, AppManifest, AppStatus, HandleReserve, Publication, RenameOutcome, Resource,
    UserEntry, Visibility,
};
use crate::presence::{Audience, ViewerContext, can_view_presence};

// 未認証 REST への非 public endpoints 漏洩を防ぐため、旧 'vp-world' も guard に含める。
const VP_NODE_REST_GUARD: &str =
    " AND NOT (type IN ['vp-node', 'vp-world'] AND visibility != 'public')";
// 未認証 REST 読取は種別を問わず visibility = 'public' のみに限定する（SEC-4）。
const REST_PUBLIC_GUARD: &str = " AND visibility = 'public'";

const EVENT_WRITABLE_GUARD: &str = "(owner = NONE OR owner = NULL)
    AND type NOT IN ['vp-node', 'vp-world'] AND handle IN $handles";

fn reject_reserved(r: &Resource) -> anyhow::Result<()> {
    anyhow::ensure!(
        !crate::model::is_reserved_resource(&r.id, &r.r#type),
        "resource '{}' is reserved for federation",
        r.id
    );
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct TreeReadOptions {
    pub visibility: Option<Visibility>,
    pub r#type: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct NodeRegistration<'a> {
    pub node_id: Option<&'a str>,
    pub handle: &'a str,
    pub name: &'a str,
    pub endpoints: &'a [String],
    pub owner: Option<&'a str>,
    // 旧版が owner に生の sub を書いた行を同じ人が再登録できるよう、usr_id と sub の両方を渡す。
    pub owner_aliases: &'a [String],
    pub visibility: Visibility,
    pub audience: Option<&'a Audience>,
}

#[derive(Debug, Clone)]
pub struct NodeView {
    pub resource: Resource,
    pub audience: Audience,
}

#[derive(Debug, Serialize, Deserialize)]
struct ResourceRow {
    rid: String,
    #[serde(rename = "type")]
    r#type: String,
    path: String,
    handle: String,
    // 旧行には owner 列自体が無いため、serde default で None を受ける。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    visibility: Visibility,
    payload: Value,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "updatedAt")]
    updated_at: String,
}

impl From<ResourceRow> for Resource {
    fn from(r: ResourceRow) -> Self {
        Resource {
            id: r.rid,
            r#type: r.r#type,
            path: r.path,
            handle: r.handle,
            owner: r.owner,
            visibility: r.visibility,
            payload: r.payload,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl ResourceRow {
    fn from_resource(r: &Resource) -> Self {
        ResourceRow {
            rid: r.id.clone(),
            r#type: r.r#type.clone(),
            path: r.path.clone(),
            handle: r.handle.clone(),
            owner: r.owner.clone(),
            visibility: r.visibility,
            payload: r.payload.clone(),
            created_at: r.created_at.clone(),
            updated_at: r.updated_at.clone(),
        }
    }
}

const APP_FIELDS_KEPT_ON_PUT: &[&str] = &[
    "scopes",
    "verified",
    "manifest_version",
    "public_key_jwks_uri",
];

#[derive(Debug, Serialize, Deserialize)]
struct AppRow {
    app_id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    home_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest_url: Option<String>,
    status: AppStatus,
}

impl From<AppRow> for AppEntry {
    fn from(r: AppRow) -> Self {
        AppEntry {
            app_id: r.app_id,
            name: r.name,
            description: r.description,
            icon_url: r.icon_url,
            home_url: r.home_url,
            login_url: r.login_url,
            manifest_url: r.manifest_url,
            status: r.status,
        }
    }
}

impl From<AppEntry> for AppRow {
    fn from(e: AppEntry) -> Self {
        AppRow {
            app_id: e.app_id,
            name: e.name,
            description: e.description,
            icon_url: e.icon_url,
            home_url: e.home_url,
            login_url: e.login_url,
            manifest_url: e.manifest_url,
            status: e.status,
        }
    }
}

#[derive(Clone)]
pub struct Storage {
    db: Db,
    signer_cache: std::sync::Arc<tokio::sync::OnceCell<std::sync::Arc<crate::fields::FieldSigner>>>,
}

impl Storage {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            signer_cache: std::sync::Arc::new(tokio::sync::OnceCell::new()),
        }
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub async fn get_resources_by_handle(
        &self,
        handle: &str,
        options: &TreeReadOptions,
    ) -> anyhow::Result<Vec<Resource>> {
        let (clause, limit) = filter_clause(options);
        let sql = format!(
            "SELECT * FROM hub_resource WHERE handle = $handle{VP_NODE_REST_GUARD}{REST_PUBLIC_GUARD}{clause} ORDER BY createdAt{limit}"
        );
        let mut binds = Map::new();
        binds.insert("handle".into(), json!(handle));
        add_filter_binds(&mut binds, options);
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(Value::Object(binds))
            .await?
            .take(0)?;
        rows_to_resources(rows)
    }

    pub async fn get_resources_by_path(
        &self,
        handle: &str,
        path: &str,
        options: &TreeReadOptions,
    ) -> anyhow::Result<Vec<Resource>> {
        let normalized = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        let (clause, limit) = filter_clause(options);
        let sql = format!(
            "SELECT * FROM hub_resource WHERE handle = $handle AND string::starts_with(path, $path){VP_NODE_REST_GUARD}{REST_PUBLIC_GUARD}{clause} ORDER BY createdAt{limit}"
        );
        let mut binds = Map::new();
        binds.insert("handle".into(), json!(handle));
        binds.insert("path".into(), json!(normalized));
        add_filter_binds(&mut binds, options);
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(Value::Object(binds))
            .await?
            .take(0)?;
        rows_to_resources(rows)
    }

    pub async fn get_resource_by_id(&self, id: &str) -> anyhow::Result<Option<Resource>> {
        let sql = format!(
            "SELECT * FROM hub_resource WHERE rid = $id{VP_NODE_REST_GUARD}{REST_PUBLIC_GUARD} LIMIT 1"
        );
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(("id", id.to_string()))
            .await?
            .take(0)?;
        Ok(rows_to_resources(rows)?.into_iter().next())
    }

    pub async fn get_app_manifest(&self, app_id: &str) -> anyhow::Result<Option<AppManifest>> {
        let row: Option<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM ONLY type::record('app', $id)")
            .bind(("id", app_id.to_string()))
            .await?
            .take(0)?;
        let Some(p) = row else {
            return Ok(None);
        };
        Ok(Some(AppManifest {
            app_id: app_id.to_string(),
            name: p
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(app_id)
                .to_string(),
            version: p
                .get("manifest_version")
                .and_then(|v| v.as_str())
                .unwrap_or("0.0.0")
                .to_string(),
            permissions: p.get("scopes").and_then(|v| v.as_array()).map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            }),
        }))
    }

    pub async fn list_active_apps(&self) -> anyhow::Result<Vec<AppEntry>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM app WHERE status = 'active' ORDER BY app_id")
            .await?
            .take(0)?;
        rows.into_iter()
            .map(|v| {
                serde_json::from_value::<AppRow>(v)
                    .map(AppEntry::from)
                    .map_err(anyhow::Error::from)
            })
            .collect()
    }

    // scope や verified は名簿管理 API の外で決まるため、PUT でも保持する。
    pub async fn put_app(&self, entry: &AppEntry) -> anyhow::Result<()> {
        let existing: Option<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM ONLY type::record('app', $id)")
            .bind(("id", entry.app_id.clone()))
            .await?
            .take(0)?;
        let mut content = Map::new();
        if let Some(Value::Object(old)) = existing {
            for key in APP_FIELDS_KEPT_ON_PUT {
                if let Some(v) = old.get(*key) {
                    content.insert((*key).to_string(), v.clone());
                }
            }
        }
        let Value::Object(new) = serde_json::to_value(AppRow::from(entry.clone()))? else {
            anyhow::bail!("AppRow must serialize to an object");
        };
        content.extend(new);
        self.db
            .conn()
            .query("UPSERT type::record('app', $id) CONTENT $content")
            .bind(("id", entry.app_id.clone()))
            .bind(("content", Value::Object(content)))
            .await?
            .check()?;
        Ok(())
    }

    pub async fn get_user_by_sub(&self, sub: &str) -> anyhow::Result<Option<UserEntry>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM user WHERE creo_sub = $sub LIMIT 1")
            .bind(("sub", sub.to_string()))
            .await?
            .take(0)?;
        rows_to_users(rows).map(|v| v.into_iter().next())
    }

    // 同時の初回接触は creo_sub の unique index で 1 行に収束させる。
    pub async fn ensure_user(&self, sub: &str) -> anyhow::Result<UserEntry> {
        retry_on_conflict("ensure_user", || self.ensure_user_once(sub)).await
    }

    async fn ensure_user_once(&self, sub: &str) -> anyhow::Result<UserEntry> {
        if let Some(u) = self.get_user_by_sub(sub).await? {
            return Ok(u);
        }
        let usr_id = new_usr_id();
        let created = self
            .db
            .conn()
            .query(
                "CREATE type::record('user', $usr_id) CONTENT {
                    usr_id: $usr_id, creo_sub: $sub, account_type: 'user', locale: 'ja'
                }",
            )
            .bind(("usr_id", usr_id.clone()))
            .bind(("sub", sub.to_string()))
            .await?
            .check();
        match created {
            Ok(_) => tracing::info!(usr_id, "user joined the roster"),
            Err(e) if is_unique_violation(&e) => {
                tracing::info!("ensure_user: lost the race on creo_sub, reusing the row");
            }
            Err(e) => return Err(e.into()),
        }
        self.get_user_by_sub(sub)
            .await?
            .ok_or_else(|| anyhow::anyhow!("user row vanished right after ensure_user"))
    }

    pub async fn get_user_by_handle(&self, handle: &str) -> anyhow::Result<Option<UserEntry>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM user WHERE handle = $handle LIMIT 1")
            .bind(("handle", handle.to_string()))
            .await?
            .take(0)?;
        rows_to_users(rows).map(|v| v.into_iter().next())
    }

    pub async fn claim_handle(
        &self,
        usr_id: &str,
        handle: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        retry_on_conflict("claim_handle", || self.claim_handle_once(usr_id, handle)).await
    }

    async fn claim_handle_once(
        &self,
        usr_id: &str,
        handle: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        if self.get_user_by_handle(handle).await?.is_some() {
            return Ok(None);
        }
        if self
            .get_reserve(handle)
            .await?
            .is_some_and(|r| r.usr_id != usr_id)
        {
            return Ok(None);
        }
        let updated = self
            .db
            .conn()
            .query(
                "UPDATE type::record('user', $usr_id) SET handle = $handle
                 WHERE handle = NONE AND account_type = 'user'",
            )
            .bind(("usr_id", usr_id.to_string()))
            .bind(("handle", handle.to_string()))
            .await?
            .check();
        match updated {
            // WHERE 不一致でも UPDATE は成功するため、要求した handle が自分の行に付いたことを再確認する。
            Ok(_) => Ok(self
                .get_user_by_id(usr_id)
                .await?
                .filter(|u| u.handle.as_deref() == Some(handle))),
            Err(e) if is_unique_violation(&e) => {
                tracing::info!(handle, "claim_handle: lost the race on the unique index");
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub async fn get_reserve(&self, handle: &str) -> anyhow::Result<Option<HandleReserve>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(
                "SELECT handle, usr_id, <string> expires_at AS expires_at
                 FROM handle_reserve WHERE handle = $handle AND expires_at > time::now() LIMIT 1",
            )
            .bind(("handle", handle.to_string()))
            .await?
            .take(0)?;
        rows_to_reserves(rows).map(|v| v.into_iter().next())
    }

    pub async fn get_reserve_of(&self, usr_id: &str) -> anyhow::Result<Option<HandleReserve>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(
                "SELECT handle, usr_id, <string> expires_at AS expires_at
                 FROM handle_reserve WHERE usr_id = $usr_id AND expires_at > time::now() LIMIT 1",
            )
            .bind(("usr_id", usr_id.to_string()))
            .await?
            .take(0)?;
        rows_to_reserves(rows).map(|v| v.into_iter().next())
    }

    pub async fn resolve_moved_handle(&self, old: &str) -> anyhow::Result<Option<UserEntry>> {
        let Some(r) = self.get_reserve(old).await? else {
            return Ok(None);
        };
        Ok(self
            .get_user_by_id(&r.usr_id)
            .await?
            .filter(|u| u.handle.is_some() && u.account_type == "user"))
    }

    // claim/rename の競合は事前確認でなく unique index と transaction 内の条件で決着させる。
    pub async fn rename_handle(
        &self,
        usr_id: &str,
        old: &str,
        new: &str,
    ) -> anyhow::Result<RenameOutcome> {
        // write conflict の再試行で競合の勝敗を確定し、上限後は Taken とする。
        for attempt in 0..3 {
            match self.rename_handle_once(usr_id, old, new).await? {
                None => {
                    tracing::info!(usr_id, new, attempt, "rename_handle: conflict, retrying");
                    tokio::time::sleep(std::time::Duration::from_millis(10 * (attempt + 1))).await;
                }
                Some(outcome) => return Ok(outcome),
            }
        }
        Ok(RenameOutcome::Taken)
    }

    async fn rename_handle_once(
        &self,
        usr_id: &str,
        old: &str,
        new: &str,
    ) -> anyhow::Result<Option<RenameOutcome>> {
        let until: Vec<String> = self
            .db
            .conn()
            .query(
                "SELECT VALUE <string> (handle_changed_at + 30d) FROM user
                 WHERE usr_id = $usr_id AND handle_changed_at != NONE
                   AND handle_changed_at > time::now() - 30d",
            )
            .bind(("usr_id", usr_id.to_string()))
            .await?
            .take(0)?;
        if let Some(until) = until.into_iter().next() {
            return Ok(Some(RenameOutcome::Cooldown { until }));
        }
        if self
            .get_reserve(new)
            .await?
            .is_some_and(|r| r.usr_id != usr_id)
        {
            return Ok(Some(RenameOutcome::Taken));
        }
        // new_handle は Rust 側で未使用でも SCHEMAFULL の ASSERT $value != NONE と downgrade 互換のため必須。
        let mut resp = self
            .db
            .conn()
            .query(
                "BEGIN TRANSACTION;
                 LET $u = (UPDATE type::record('user', $usr_id)
                     SET handle = $new, handle_changed_at = time::now()
                     WHERE handle = $old AND account_type = 'user'
                       AND (handle_changed_at = NONE OR handle_changed_at <= time::now() - 30d)
                     RETURN AFTER);
                 IF array::len($u) = 0 { THROW 'stale' };
                 DELETE handle_reserve WHERE usr_id = $usr_id;
                 UPSERT type::record('handle_reserve', $old) CONTENT {
                     handle: $old, usr_id: $usr_id, new_handle: $new,
                     expires_at: time::now() + 100d
                 };
                 COMMIT TRANSACTION;",
            )
            .bind(("usr_id", usr_id.to_string()))
            .bind(("old", old.to_string()))
            .bind(("new", new.to_string()))
            .await?;
        // transaction 失敗時は他の statement が not executed になるため、原因のエラーを探す。
        let errors = resp.take_errors();
        if !errors.is_empty() {
            let msgs: Vec<String> = errors.values().map(|e| e.to_string()).collect();
            if msgs.iter().any(|m| m.contains("already contains")) {
                tracing::info!(new, "rename_handle: handle is taken (unique index)");
                return Ok(Some(RenameOutcome::Taken));
            }
            if msgs.iter().any(|m| m.contains("stale")) {
                tracing::info!(usr_id, old, new, "rename_handle: row did not match (stale)");
                return Ok(Some(RenameOutcome::Taken));
            }
            // 原因の statement が無い transaction 自体の競合だけを再試行する。
            let is_conflict = |m: &String| {
                m.contains("not executed") || m.contains("Cannot COMMIT") || is_conflict_msg(m)
            };
            if msgs.iter().all(is_conflict) {
                return Ok(None);
            }
            let real = msgs
                .iter()
                .find(|m| !is_conflict(m))
                .cloned()
                .unwrap_or_default();
            anyhow::bail!("rename_handle failed: {real}");
        }
        match self.get_user_by_id(usr_id).await? {
            Some(u) if u.handle.as_deref() == Some(new) => {
                tracing::info!(usr_id, old, new, "handle renamed, old one reserved 100d");
                Ok(Some(RenameOutcome::Renamed(u)))
            }
            _ => anyhow::bail!("rename_handle: committed but the row does not show the new handle"),
        }
    }

    pub async fn get_active_app(&self, app_id: &str) -> anyhow::Result<Option<AppEntry>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM app WHERE app_id = $id AND status = 'active' LIMIT 1")
            .bind(("id", app_id.to_string()))
            .await?
            .take(0)?;
        rows.into_iter()
            .next()
            .map(|v| {
                serde_json::from_value::<AppRow>(v)
                    .map(AppEntry::from)
                    .map_err(anyhow::Error::from)
            })
            .transpose()
    }

    pub async fn all_app_ids(&self) -> anyhow::Result<Vec<String>> {
        let ids: Vec<String> = self
            .db
            .conn()
            .query("SELECT VALUE app_id FROM app")
            .await?
            .take(0)?;
        Ok(ids)
    }

    pub async fn membership_role(
        &self,
        org_usr_id: &str,
        member_usr_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let roles: Vec<String> = self
            .db
            .conn()
            .query(
                "SELECT VALUE role FROM org_membership
                 WHERE org_user = $org AND member_user = $member LIMIT 1",
            )
            .bind(("org", org_usr_id.to_string()))
            .bind(("member", member_usr_id.to_string()))
            .await?
            .take(0)?;
        Ok(roles.into_iter().next())
    }

    pub async fn add_member(
        &self,
        org_usr_id: &str,
        member_usr_id: &str,
        role: &str,
    ) -> anyhow::Result<()> {
        self.db
            .conn()
            .query(
                "CREATE org_membership CONTENT {
                    org_user: $org, member_user: $member, role: $role
                }",
            )
            .bind(("org", org_usr_id.to_string()))
            .bind(("member", member_usr_id.to_string()))
            .bind(("role", role.to_string()))
            .await?
            .check()?;
        Ok(())
    }

    pub async fn orgs_of(&self, member_usr_id: &str) -> anyhow::Result<Vec<(UserEntry, String)>> {
        #[derive(serde::Deserialize)]
        struct Row {
            org_user: String,
            role: String,
        }
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(
                // SurrealDB は ORDER BY joined_at のために SELECT にも joined_at を要求する。
                "SELECT org_user, role, joined_at FROM org_membership
                 WHERE member_user = $member ORDER BY joined_at",
            )
            .bind(("member", member_usr_id.to_string()))
            .await?
            .take(0)?;
        let mut out = Vec::new();
        for v in rows {
            let r: Row = serde_json::from_value(v)?;
            if let Some(org) = self.get_user_by_id(&r.org_user).await?
                && org.is_organization()
                && org.handle.is_some()
            {
                out.push((org, r.role));
            }
        }
        Ok(out)
    }

    pub async fn list_publications(
        &self,
        publisher_usr_id: &str,
    ) -> anyhow::Result<Vec<Publication>> {
        let rows: Vec<Value> = self
            .db.conn()
            .query(
                "SELECT publisher_usr_id, slug, url, title, app_id, <string> updated_at AS updated_at
                 FROM publication WHERE publisher_usr_id = $p ORDER BY slug",
            )
            .bind(("p", publisher_usr_id.to_string()))
            .await?
            .take(0)?;
        rows.into_iter()
            .map(|v| Ok(serde_json::from_value(v)?))
            .collect()
    }

    pub async fn get_publication(
        &self,
        publisher_usr_id: &str,
        slug: &str,
    ) -> anyhow::Result<Option<Publication>> {
        let rows: Vec<Value> = self
            .db.conn()
            .query(
                "SELECT publisher_usr_id, slug, url, title, app_id, <string> updated_at AS updated_at
                 FROM publication WHERE publisher_usr_id = $p AND slug = $s LIMIT 1",
            )
            .bind(("p", publisher_usr_id.to_string()))
            .bind(("s", slug.to_string()))
            .await?
            .take(0)?;
        rows.into_iter()
            .next()
            .map(|v| Ok(serde_json::from_value(v)?))
            .transpose()
    }

    pub async fn put_publication(
        &self,
        p: &Publication,
        actor_usr_id: &str,
    ) -> anyhow::Result<bool> {
        retry_on_conflict("put_publication", || async {
            let existed = self
                .get_publication(&p.publisher_usr_id, &p.slug)
                .await?
                .is_some();
            self.room_transaction(
                "BEGIN TRANSACTION;
                UPDATE type::record('user', $actor) SET membership_revision = (membership_revision ?? 0) + 1;
                IF array::len((SELECT VALUE usr_id FROM type::record('user', $actor) WHERE account_type = 'user')) = 0 {
                    THROW 'rooms:forbidden';
                };
                IF $p != $actor {
                    UPDATE type::record('user', $p) SET membership_revision = (membership_revision ?? 0) + 1;
                    IF array::len((SELECT VALUE usr_id FROM type::record('user', $p))) = 0 {
                        THROW 'rooms:forbidden';
                    };
                };
                UPSERT type::record('publication', [$p, $s]) SET
                    publisher_usr_id = $p, slug = $s, url = $url,
                    title = IF $title = NULL { NONE } ELSE { $title },
                    app_id = $app, updated_by = $actor, updated_at = time::now();
                COMMIT TRANSACTION;",
                json!({
                    "p": p.publisher_usr_id,
                    "s": p.slug,
                    "url": p.url,
                    "title": p.title,
                    "app": p.app_id,
                    "actor": actor_usr_id,
                }),
            )
            .await?;
            Ok(!existed)
        })
        .await
    }

    pub async fn delete_publication(
        &self,
        publisher_usr_id: &str,
        slug: &str,
    ) -> anyhow::Result<bool> {
        let gone: Vec<Value> = self
            .db
            .conn()
            .query("DELETE type::record('publication', [$p, $s]) RETURN BEFORE")
            .bind(("p", publisher_usr_id.to_string()))
            .bind(("s", slug.to_string()))
            .await?
            .take(0)?;
        Ok(!gone.is_empty())
    }

    pub async fn get_user_by_id(&self, usr_id: &str) -> anyhow::Result<Option<UserEntry>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT * OMIT id FROM user WHERE usr_id = $usr_id LIMIT 1")
            .bind(("usr_id", usr_id.to_string()))
            .await?
            .take(0)?;
        rows_to_users(rows).map(|v| v.into_iter().next())
    }

    pub async fn set_display_name(
        &self,
        usr_id: &str,
        display_name: Option<&str>,
    ) -> anyhow::Result<Option<UserEntry>> {
        retry_on_conflict("set_display_name", || {
            self.set_display_name_once(usr_id, display_name)
        })
        .await
    }

    async fn set_display_name_once(
        &self,
        usr_id: &str,
        display_name: Option<&str>,
    ) -> anyhow::Result<Option<UserEntry>> {
        self.db
            .conn()
            .query(
                "UPDATE type::record('user', $usr_id) SET display_name = $display_name
                 WHERE account_type = 'user'",
            )
            .bind(("usr_id", usr_id.to_string()))
            .bind(("display_name", display_name.map(str::to_string)))
            .await?
            .check()?;
        self.get_user_by_id(usr_id).await
    }

    // イベント取り込み専用。federation の行・owner 付きの行・別名義の行には触れない。
    pub async fn upsert_resource(&self, resource: &Resource) -> anyhow::Result<()> {
        reject_reserved(resource)?;
        let row = ResourceRow::from_resource(resource);
        let sql = format!(
            "UPSERT type::record('hub_resource', $rid) CONTENT $content
             WHERE rid = NONE OR ({EVENT_WRITABLE_GUARD})"
        );
        let written: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(("rid", resource.id.clone()))
            .bind(("content", serde_json::to_value(&row)?))
            .bind(("handles", self.event_handles(&resource.handle).await?))
            .await?
            .take(0)?;
        anyhow::ensure!(
            !written.is_empty(),
            "resource '{}' is not writable by events under this handle",
            resource.id
        );
        Ok(())
    }

    pub async fn delete_resource(&self, resource: &Resource) -> anyhow::Result<()> {
        reject_reserved(resource)?;
        let sql = format!(
            "DELETE type::record('hub_resource', $rid) WHERE {EVENT_WRITABLE_GUARD};
             SELECT VALUE rid FROM type::record('hub_resource', $rid);"
        );
        let mut resp = self
            .db
            .conn()
            .query(sql)
            .bind(("rid", resource.id.clone()))
            .bind(("handles", self.event_handles(&resource.handle).await?))
            .await?
            .check()?;
        // 元から無い行の削除は再送として成功扱い、残った行は拒否されたもの。
        let left: Vec<String> = resp.take(1)?;
        anyhow::ensure!(
            left.is_empty(),
            "resource '{}' is not deletable by events under this handle",
            resource.id
        );
        Ok(())
    }

    // 改名しても行は旧 handle のまま残るため、取り置き中の旧 handle も同じ名義とみなす。
    async fn event_handles(&self, handle: &str) -> anyhow::Result<Vec<String>> {
        let mut handles = vec![handle.to_string()];
        if let Some(u) = self.get_user_by_handle(handle).await?
            && let Some(old) = self.get_reserve_of(&u.usr_id).await?
        {
            handles.push(old.handle);
        }
        Ok(handles)
    }

    /// `handle` を現に持つ、または改名後の取り置きとして持つ名義。
    pub async fn handle_holder(&self, handle: &str) -> anyhow::Result<Option<UserEntry>> {
        match self.get_user_by_handle(handle).await? {
            Some(u) => Ok(Some(u)),
            None => self.resolve_moved_handle(handle).await,
        }
    }

    pub async fn register_node(
        &self,
        node_id: Option<&str>,
        handle: &str,
        name: &str,
        endpoints: &[String],
        owner: Option<&str>,
        visibility: Visibility,
    ) -> anyhow::Result<String> {
        let aliases: Vec<String> = owner.map(str::to_string).into_iter().collect();
        self.register_node_as(NodeRegistration {
            node_id,
            handle,
            name,
            endpoints,
            owner,
            owner_aliases: &aliases,
            visibility,
            audience: None,
        })
        .await
    }

    // handle 改名で番地が変わらないよう、registry の record id は node_id を使う。
    // 他人の node の owner/endpoints を奪えないよう、UPSERT 自体に owner 条件を付ける。
    pub async fn register_node_as(&self, reg: NodeRegistration<'_>) -> anyhow::Result<String> {
        let rid = match reg.node_id {
            Some(w) => format!("vp-node:{w}"),
            None => format!("vp-node:{}", reg.handle),
        };
        let audience = reg
            .audience
            .filter(|_| reg.visibility == Visibility::Shared)
            .cloned()
            .unwrap_or_default();
        // CONTENT は行を丸ごと置き換えるため、shared でない登録では audience を書かず前回分を消す。
        let audience_field = if reg.visibility == Visibility::Shared {
            "audience: $audience,"
        } else {
            ""
        };
        let sql = format!(
            "UPSERT type::record('hub_resource', $rid) CONTENT {{
                rid: $rid, type: 'vp-node', path: '/', handle: $handle,
                owner: $owner,
                visibility: $visibility,
                {audience_field}
                payload: {{ name: $name, node_id: $node_id, endpoints: $endpoints }},
                createdAt: <string> time::now(), updatedAt: <string> time::now()
            }}
            WHERE owner = NONE OR owner = NULL OR owner IN $aliases;"
        );
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(("rid", rid))
            .bind(("handle", reg.handle.to_string()))
            .bind(("name", reg.name.to_string()))
            .bind(("node_id", reg.node_id.map(str::to_string)))
            .bind(("endpoints", reg.endpoints.to_vec()))
            .bind(("owner", reg.owner.map(str::to_string)))
            .bind(("aliases", reg.owner_aliases.to_vec()))
            .bind(("visibility", serde_json::to_value(reg.visibility)?))
            .bind(("audience", serde_json::to_value(&audience)?))
            .await?
            .take(0)?;
        match rows
            .first()
            .and_then(|r| r.get("createdAt"))
            .and_then(|v| v.as_str())
        {
            Some(at) => Ok(at.to_string()),
            None => anyhow::bail!("node_id is already registered by another owner"),
        }
    }

    pub async fn unregister_node(
        &self,
        node_id: Option<&str>,
        handle: Option<&str>,
        requester: Option<&str>,
    ) -> anyhow::Result<usize> {
        let aliases: Vec<String> = requester.map(str::to_string).into_iter().collect();
        self.unregister_node_as(node_id, handle, &aliases).await
    }

    pub async fn unregister_node_as(
        &self,
        node_id: Option<&str>,
        handle: Option<&str>,
        requester_aliases: &[String],
    ) -> anyhow::Result<usize> {
        let (removed, _) = self
            .unregister_node_as_detailed(node_id, handle, requester_aliases)
            .await?;
        Ok(removed)
    }

    pub async fn unregister_node_as_detailed(
        &self,
        node_id: Option<&str>,
        handle: Option<&str>,
        requester_aliases: &[String],
    ) -> anyhow::Result<(usize, Option<String>)> {
        let rid_key = match (node_id, handle) {
            (Some(w), _) => w.to_string(),
            (None, Some(h)) => h.to_string(),
            (None, None) => anyhow::bail!("node_id or handle required for unregister"),
        };
        let rid = format!("vp-node:{rid_key}");
        let node_id_owned = node_id.map(str::to_string);
        let aliases_owned = requester_aliases.to_vec();
        // owner 無しは列不在の NONE と、Option::None を bind した NULL の両方がある。
        // 登録解除された node_id の再登録による Room 権限引き継ぎを防ぐため、同じ transaction で room_machine も消す（SEC-3）。
        retry_on_conflict("unregister_node_as", || async {
            let mut response = self
                .db
                .conn()
                .query(
                    "BEGIN TRANSACTION;
                     LET $removed = (
                         DELETE type::record('hub_resource', $rid)
                         WHERE owner = NONE OR owner = NULL OR owner IN $aliases
                         RETURN BEFORE
                     );
                     IF array::len($removed) > 0 {
                         LET $payload_nid = $removed[0].payload.node_id;
                         LET $nid = IF $node_id != NONE AND $node_id != NULL {
                             $node_id
                         } ELSE IF $payload_nid != NONE AND $payload_nid != NULL {
                             $payload_nid
                         } ELSE {
                             $rid_key
                         };
                         DELETE room_machine WHERE node_id = $nid;
                     };
                     RETURN $removed;
                     COMMIT TRANSACTION;",
                )
                .bind(("rid", rid.clone()))
                .bind(("rid_key", rid_key.clone()))
                .bind(("node_id", node_id_owned.clone()))
                .bind(("aliases", aliases_owned.clone()))
                .await?;
            let errors = response.take_errors();
            if !errors.is_empty() {
                let message = errors
                    .values()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                anyhow::bail!("{message}");
            }
            for index in (0..response.num_statements()).rev() {
                let value: surrealdb::types::Value = response.take(index)?;
                if matches!(
                    value,
                    surrealdb::types::Value::None | surrealdb::types::Value::Null
                ) {
                    continue;
                }
                let removed: Vec<Value> = serde_json::from_value(value.into_json_value())?;
                let removed_node_id = removed.first().and_then(|row| {
                    row.get("payload")
                        .and_then(|p| p.get("node_id"))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            row.get("rid")
                                .and_then(Value::as_str)
                                .and_then(|r| r.strip_prefix("vp-node:"))
                        })
                        .map(str::to_string)
                });
                return Ok((removed.len(), removed_node_id));
            }
            Ok((0, None))
        })
        .await
    }

    pub async fn vp_node_owner(&self, node_id: &str) -> anyhow::Result<Option<Option<String>>> {
        let rows: Vec<Value> = self
            .db
            .conn()
            .query("SELECT owner FROM hub_resource WHERE rid = $rid LIMIT 1")
            .bind(("rid", format!("vp-node:{node_id}")))
            .await?
            .take(0)?;
        Ok(rows
            .into_iter()
            .next()
            .map(|r| r.get("owner").and_then(|v| v.as_str()).map(str::to_string)))
    }

    pub async fn list_nodes_visible_to(
        &self,
        viewer: Option<&str>,
    ) -> anyhow::Result<Vec<Resource>> {
        let viewer = ViewerContext {
            usr_id: viewer.map(str::to_string),
            ..Default::default()
        };
        Ok(self
            .list_nodes_for(&viewer)
            .await?
            .into_iter()
            .map(|n| n.resource)
            .collect())
    }

    /// 1 つの node が viewer に見えるか。未登録も見えないものとして `false`。
    pub async fn node_visible_to(
        &self,
        node_id: &str,
        viewer: &ViewerContext,
    ) -> anyhow::Result<bool> {
        #[derive(Deserialize)]
        struct Row {
            #[serde(default)]
            owner: Option<String>,
            visibility: Visibility,
            #[serde(default)]
            audience: Option<Audience>,
        }
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(
                "SELECT owner, visibility, audience FROM hub_resource
                 WHERE rid = $rid AND type = 'vp-node' LIMIT 1",
            )
            .bind(("rid", format!("vp-node:{node_id}")))
            .await?
            .take(0)?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(false);
        };
        let row: Row = serde_json::from_value(row)?;
        Ok(can_view_presence(
            row.owner.as_deref(),
            row.visibility,
            &row.audience.unwrap_or_default(),
            viewer,
        ))
    }

    // shared の絞り込みは Presence と同じ can_view_presence 一本に任せる。
    pub async fn list_nodes_for(&self, viewer: &ViewerContext) -> anyhow::Result<Vec<NodeView>> {
        let aliases: Vec<String> = viewer
            .usr_id
            .iter()
            .chain(viewer.legacy_sub.iter().filter(|_| viewer.usr_id.is_some()))
            .cloned()
            .collect();
        let sql = if aliases.is_empty() {
            "SELECT * FROM hub_resource
             WHERE type = 'vp-node' AND visibility = 'public'
             ORDER BY createdAt"
        } else {
            "SELECT * FROM hub_resource
             WHERE type = 'vp-node'
               AND (visibility = 'public' OR visibility = 'shared' OR owner IN $aliases)
             ORDER BY createdAt"
        };
        let rows: Vec<Value> = self
            .db
            .conn()
            .query(sql)
            .bind(("aliases", aliases))
            .await?
            .take(0)?;
        let mut out = Vec::new();
        for row in rows {
            let audience = row
                .get("audience")
                .filter(|v| v.is_object())
                .map(|v| serde_json::from_value::<Audience>(v.clone()))
                .transpose()?
                .unwrap_or_default();
            let resource: Resource = serde_json::from_value::<ResourceRow>(row)?.into();
            if can_view_presence(
                resource.owner.as_deref(),
                resource.visibility,
                &audience,
                viewer,
            ) {
                out.push(NodeView { resource, audience });
            }
        }
        Ok(out)
    }
}

fn rows_to_resources(rows: Vec<Value>) -> anyhow::Result<Vec<Resource>> {
    rows.into_iter()
        .map(|v| {
            serde_json::from_value::<ResourceRow>(v)
                .map(Resource::from)
                .map_err(anyhow::Error::from)
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct UserRow {
    #[serde(default)]
    usr_id: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    creo_sub: Option<String>,
    #[serde(default)]
    handle_changed_at: Option<String>,
    #[serde(default)]
    terms_accepted_at: Option<String>,
    #[serde(default)]
    terms_version: Option<String>,
    account_type: String,
}

fn rows_to_users(rows: Vec<Value>) -> anyhow::Result<Vec<UserEntry>> {
    rows.into_iter()
        .map(|v| {
            let r: UserRow = serde_json::from_value(v)?;
            Ok(UserEntry {
                // 予約名の行には usr_id が無く公開もしないため、空の値として受ける。
                usr_id: r.usr_id.unwrap_or_default(),
                handle: r.handle,
                display_name: r.display_name,
                creo_sub: r.creo_sub,
                handle_changed_at: r.handle_changed_at,
                terms_accepted_at: r.terms_accepted_at,
                terms_version: r.terms_version,
                account_type: r.account_type,
            })
        })
        .collect()
}

fn rows_to_reserves(rows: Vec<Value>) -> anyhow::Result<Vec<HandleReserve>> {
    rows.into_iter()
        .map(|v| Ok(serde_json::from_value(v)?))
        .collect()
}

fn is_unique_violation(e: &surrealdb::Error) -> bool {
    e.to_string().contains("already contains")
}

fn is_conflict_msg(m: &str) -> bool {
    m.contains("Transaction conflict") || m.contains("can be retried")
}

async fn retry_on_conflict<T, F, Fut>(what: &str, f: F) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    retry_on_conflict_with_limit(what, 2, f).await
}

async fn retry_on_conflict_with_limit<T, F, Fut>(
    what: &str,
    retries: u64,
    mut f: F,
) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    let mut attempt = 0;
    loop {
        match f().await {
            Err(e) if attempt < retries && is_conflict_msg(&e.to_string()) => {
                attempt += 1;
                tracing::info!(what, attempt, "transaction conflict, retrying");
                let delay = if retries > 2 {
                    // Mailbox bursts should not retry every contending writer in lockstep.
                    rand::random_range(5..=20) * attempt.min(8)
                } else {
                    10 * attempt
                };
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            r => return r,
        }
    }
}

fn new_usr_id() -> String {
    use rand::RngCore;
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let body: String = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!("usr_{body}")
}

fn filter_clause(options: &TreeReadOptions) -> (String, String) {
    let mut clause = String::new();
    if options.visibility.is_some() {
        clause.push_str(" AND visibility = $visibility");
    }
    if options.r#type.is_some() {
        clause.push_str(" AND type = $rtype");
    }
    let limit = match options.limit {
        Some(l) => format!(" LIMIT {l}"),
        None => String::new(),
    };
    (clause, limit)
}

fn add_filter_binds(binds: &mut Map<String, Value>, options: &TreeReadOptions) {
    if let Some(v) = options.visibility {
        binds.insert("visibility".into(), serde_json::to_value(v).unwrap());
    }
    if let Some(t) = &options.r#type {
        binds.insert("rtype".into(), json!(t));
    }
}
