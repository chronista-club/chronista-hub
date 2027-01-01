// mem_1ChqHRE7ozQNHJTrHMJsk3 — 設計は docs/design/01-presence-hub.md、認可核は formal/lean/PresenceCore.lean。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::model::{Visibility, canonical_handle, role_can_publish};
use crate::storage::Storage;

pub const DEFAULT_GRACE: Duration = Duration::from_secs(60);
pub const DEFAULT_LEASE: Duration = Duration::from_secs(60);
pub const MAX_TEXT: usize = 256;
pub const MAX_ITEMS: usize = 32;
const MAX_ID: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PresenceKind {
    #[serde(rename = "human")]
    Human,
    #[serde(rename = "machine")]
    Machine,
    #[serde(rename = "club-field")]
    ClubField,
}

impl PresenceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PresenceKind::Human => "human",
            PresenceKind::Machine => "machine",
            PresenceKind::ClubField => "club-field",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "human" => Some(PresenceKind::Human),
            "machine" => Some(PresenceKind::Machine),
            "club-field" => Some(PresenceKind::ClubField),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audience {
    #[serde(default)]
    pub users: Vec<String>,
    #[serde(default)]
    pub machines: Vec<String>,
    #[serde(default)]
    pub groups: Vec<String>,
}

impl Audience {
    pub fn is_empty(&self) -> bool {
        self.users.is_empty() && self.machines.is_empty() && self.groups.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceError {
    BadRequest(String),
    Forbidden(String),
}

impl std::fmt::Display for PresenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PresenceError::BadRequest(m) | PresenceError::Forbidden(m) => f.write_str(m),
        }
    }
}

fn bad(msg: impl Into<String>) -> PresenceError {
    PresenceError::BadRequest(msg.into())
}

fn forbidden(msg: impl Into<String>) -> PresenceError {
    PresenceError::Forbidden(msg.into())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HumanSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MachineSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_lanes: Option<u32>,
    #[serde(default)]
    pub lanes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_machine_agent: Option<bool>,
    #[serde(default)]
    pub endpoints: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClubFieldSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupancy: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PresenceSummary {
    Human(HumanSummary),
    Machine(MachineSummary),
    ClubField(ClubFieldSummary),
}

impl PresenceSummary {
    pub fn empty(kind: PresenceKind) -> Self {
        match kind {
            PresenceKind::Human => PresenceSummary::Human(HumanSummary::default()),
            PresenceKind::Machine => PresenceSummary::Machine(MachineSummary::default()),
            PresenceKind::ClubField => PresenceSummary::ClubField(ClubFieldSummary::default()),
        }
    }

    pub fn parse(kind: PresenceKind, value: Option<&Value>) -> Result<Self, PresenceError> {
        let v = match value {
            None | Some(Value::Null) => return Ok(Self::empty(kind)),
            Some(v) if v.is_object() => v.clone(),
            Some(_) => return Err(bad("summary must be an object")),
        };
        fn de<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, PresenceError> {
            serde_json::from_value(v).map_err(|e| bad(format!("invalid summary: {e}")))
        }
        let s = match kind {
            PresenceKind::Human => PresenceSummary::Human(de(v)?),
            PresenceKind::Machine => PresenceSummary::Machine(de(v)?),
            PresenceKind::ClubField => PresenceSummary::ClubField(de(v)?),
        };
        s.validate()?;
        Ok(s)
    }

    fn validate(&self) -> Result<(), PresenceError> {
        type TextField<'a> = (&'a str, &'a Option<String>);
        type ListField<'a> = (&'a str, &'a Vec<String>);
        let (texts, lists): (Vec<TextField<'_>>, Vec<ListField<'_>>) = match self {
            PresenceSummary::Human(h) => (
                vec![("app", &h.app), ("statusText", &h.status_text)],
                vec![],
            ),
            PresenceSummary::Machine(w) => (
                vec![("name", &w.name)],
                vec![("lanes", &w.lanes), ("endpoints", &w.endpoints)],
            ),
            PresenceSummary::ClubField(c) => (
                vec![
                    ("title", &c.title),
                    ("performer", &c.performer),
                    ("endpoint", &c.endpoint),
                ],
                vec![],
            ),
        };
        for (field, text) in texts {
            check_text(field, text.as_deref())?;
        }
        for (field, list) in lists {
            check_list(field, list)?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        let v = match self {
            PresenceSummary::Human(h) => serde_json::to_value(h),
            PresenceSummary::Machine(w) => serde_json::to_value(w),
            PresenceSummary::ClubField(c) => serde_json::to_value(c),
        };
        v.unwrap_or_else(|_| json!({}))
    }
}

fn check_text(field: &str, text: Option<&str>) -> Result<(), PresenceError> {
    match text {
        Some(t) if t.chars().count() > MAX_TEXT => Err(bad(format!(
            "{field} must be {MAX_TEXT} characters or fewer"
        ))),
        _ => Ok(()),
    }
}

fn check_list(field: &str, list: &[String]) -> Result<(), PresenceError> {
    if list.len() > MAX_ITEMS {
        return Err(bad(format!("{field} must have {MAX_ITEMS} items or fewer")));
    }
    list.iter().try_for_each(|t| check_text(field, Some(t)))
}

pub fn is_presence_id(s: &str) -> bool {
    (1..=MAX_ID).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewerContext {
    pub usr_id: Option<String>,
    // 旧版 nodes.Register が hub_resource.owner に生の sub を書いた行のためだけに持つ。
    pub legacy_sub: Option<String>,
    pub groups: BTreeSet<String>,
    pub verified_machines: BTreeSet<String>,
    pub blocked_users: BTreeSet<String>,
}

impl ViewerContext {
    pub fn anonymous() -> Self {
        Self::default()
    }

    pub fn is_owner(&self, owner: Option<&str>) -> bool {
        let (Some(owner), Some(me)) = (owner, self.usr_id.as_deref()) else {
            return false;
        };
        owner == me || self.legacy_sub.as_deref() == Some(owner)
    }
}

// 分岐順は Lean の canView と揃える（formal/lean/README.md の対応表）。
// `user_block` は Lean モデル（可視性・audience 格子）の外側で評価する直交プリフィルタ。
pub fn can_view_presence(
    owner: Option<&str>,
    visibility: Visibility,
    audience: &Audience,
    viewer: &ViewerContext,
) -> bool {
    let Some(me) = viewer.usr_id.as_deref() else {
        return visibility == Visibility::Public;
    };
    if !viewer.is_owner(owner) && owner.is_some_and(|o| viewer.blocked_users.contains(o)) {
        return false;
    }
    match visibility {
        Visibility::Public => true,
        _ if viewer.is_owner(owner) => true,
        Visibility::Private => false,
        Visibility::Shared => {
            audience.users.iter().any(|u| u == me)
                || audience
                    .machines
                    .iter()
                    .any(|w| viewer.verified_machines.contains(w))
                || audience.groups.iter().any(|g| viewer.groups.contains(g))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenceUpsert {
    pub kind: PresenceKind,
    pub id: String,
    pub owner: String,
    pub visibility: Visibility,
    pub audience: Audience,
    pub summary: PresenceSummary,
    // human だけが持つ表示名。呼び出し手の user 行から詰め、クライアントの申告は受け取らない。
    pub handle: Option<String>,
    pub display_name: Option<String>,
}

// 認証済みの呼び出し手。JWT の sub は creo_sub であり、Hub の owner / audience は usr_id で持つ。
#[derive(Debug, Clone)]
pub struct Caller {
    pub usr_id: String,
    pub sub: String,
    pub memberships: Vec<(String, String)>,
    pub rooms: BTreeSet<String>,
    pub blocked_users: BTreeSet<String>,
    pub handle: Option<String>,
    pub display_name: Option<String>,
}

impl Caller {
    /// 未ログインの閲覧者。公開 Room の読取系（`storage/mailbox.rs` の `$public_read`）にだけ渡す。
    /// usr_id / sub は空で、どの membership・owner とも一致しない。
    pub fn guest() -> Self {
        Self {
            usr_id: String::new(),
            sub: String::new(),
            memberships: Vec::new(),
            rooms: BTreeSet::new(),
            blocked_users: BTreeSet::new(),
            handle: None,
            display_name: None,
        }
    }

    pub fn is_guest(&self) -> bool {
        self.usr_id.is_empty()
    }

    pub fn viewer(&self, verified_machines: BTreeSet<String>) -> ViewerContext {
        let mut groups: BTreeSet<String> = self
            .memberships
            .iter()
            .map(|(org, _)| org.clone())
            .chain(self.rooms.iter().cloned())
            .collect();
        for (org, role) in &self.memberships {
            if crate::fields::is_org_active(Some(role.as_str())) {
                groups.insert(org_active_group_id(org));
            }
        }
        ViewerContext {
            usr_id: Some(self.usr_id.clone()),
            legacy_sub: Some(self.sub.clone()),
            groups,
            verified_machines,
            blocked_users: self.blocked_users.clone(),
        }
    }

    pub fn aliases(&self) -> Vec<String> {
        vec![self.usr_id.clone(), self.sub.clone()]
    }

    pub fn can_act_for(&self, owner: &str) -> bool {
        owner == self.usr_id
            || self
                .memberships
                .iter()
                .any(|(org, role)| org == owner && role_can_publish(role))
    }
}

pub async fn resolve_caller(storage: &Storage, sub: &str) -> anyhow::Result<Caller> {
    let me = storage.ensure_user(sub).await?;
    caller_from_user(storage, sub, me).await
}

pub async fn resolve_existing_caller(
    storage: &Storage,
    sub: &str,
) -> anyhow::Result<Option<Caller>> {
    let Some(me) = storage.get_user_by_sub(sub).await? else {
        return Ok(None);
    };
    Ok(Some(caller_from_user(storage, sub, me).await?))
}

async fn caller_from_user(
    storage: &Storage,
    sub: &str,
    me: crate::model::UserEntry,
) -> anyhow::Result<Caller> {
    let memberships = storage
        .orgs_of(&me.usr_id)
        .await?
        .into_iter()
        .map(|(org, role)| (org.usr_id, role))
        .collect();
    let rooms = storage.room_groups(&me.usr_id).await?;
    let blocked_users = storage.blocked_peer_ids(&me.usr_id).await?;
    Ok(Caller {
        rooms,
        blocked_users,
        usr_id: me.usr_id,
        sub: sub.to_string(),
        memberships,
        handle: me.handle,
        display_name: me.display_name,
    })
}

pub fn org_active_group_id(org_usr_id: &str) -> String {
    format!("org_active:{org_usr_id}")
}

pub async fn refresh_viewer_groups(
    storage: &Storage,
    viewer: &mut ViewerContext,
) -> anyhow::Result<()> {
    let Some(user) = viewer.usr_id.as_deref() else {
        viewer.groups.clear();
        viewer.blocked_users.clear();
        return Ok(());
    };
    let mut groups = BTreeSet::new();
    for (org, role) in storage.orgs_of(user).await? {
        if crate::fields::is_org_active(Some(role.as_str())) {
            groups.insert(org_active_group_id(&org.usr_id));
        }
        groups.insert(org.usr_id);
    }
    groups.extend(storage.room_groups(user).await?);
    viewer.groups = groups;
    viewer.blocked_users = storage.blocked_peer_ids(user).await?;
    Ok(())
}

pub async fn refresh_memberships(
    storage: &Storage,
    hub: &PresenceHub,
    viewer: &mut ViewerContext,
    version: &mut u64,
) -> anyhow::Result<()> {
    loop {
        let current = hub.membership_version();
        if current == *version {
            return Ok(());
        }
        refresh_viewer_groups(storage, viewer).await?;
        *version = current;
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceRequest {
    pub kind: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub audience: Option<Audience>,
    #[serde(default)]
    pub summary: Option<Value>,
}

pub fn parse_visibility(s: Option<&str>) -> Result<Visibility, PresenceError> {
    match s {
        None | Some("private") => Ok(Visibility::Private),
        Some("shared") => Ok(Visibility::Shared),
        Some("public") => Ok(Visibility::Public),
        Some(other) => Err(bad(format!(
            "unknown visibility '{other}' (expected 'public', 'shared' or 'private')"
        ))),
    }
}

pub async fn resolve_audience(
    storage: &Storage,
    visibility: Visibility,
    input: Option<Audience>,
    viewer: Option<&ViewerContext>,
) -> anyhow::Result<Result<Audience, PresenceError>> {
    let input = input.unwrap_or_default();
    if visibility != Visibility::Shared {
        // 黙って捨てると共有できたと誤認させるため、shared 以外の audience は拒否する。
        return Ok(if input.is_empty() {
            Ok(Audience::default())
        } else {
            Err(bad("audience is only allowed with visibility 'shared'"))
        });
    }
    for (field, list) in [
        ("audience.users", &input.users),
        ("audience.machines", &input.machines),
        ("audience.groups", &input.groups),
    ] {
        if list.len() > MAX_ITEMS {
            return Ok(Err(bad(format!(
                "{field} must have {MAX_ITEMS} items or fewer"
            ))));
        }
    }
    let mut out = Audience::default();
    for u in &input.users {
        match resolve_account(storage, u, false).await? {
            Some(id) => push_unique(&mut out.users, id),
            None => return Ok(Err(bad(format!("audience.users: unknown user '{u}'")))),
        }
    }
    for g in &input.groups {
        if g.starts_with("rm_") {
            if storage.get_room(g).await?.is_none() {
                return Ok(Err(bad("audience.groups: unknown room")));
            }
            if !viewer.is_some_and(|v| v.usr_id.is_some() && v.groups.contains(g)) {
                return Ok(Err(forbidden("audience.groups: room access required")));
            }
            push_unique(&mut out.groups, g.clone());
            continue;
        }
        match resolve_account(storage, g, true).await? {
            Some(id) => push_unique(&mut out.groups, id),
            None => {
                return Ok(Err(bad(format!(
                    "audience.groups: unknown organization '{g}'"
                ))));
            }
        }
    }
    for w in &input.machines {
        if !is_presence_id(w) {
            return Ok(Err(bad(format!(
                "audience.machines: invalid node id '{w}'"
            ))));
        }
        push_unique(&mut out.machines, w.clone());
    }
    Ok(Ok(out))
}

fn push_unique(list: &mut Vec<String>, v: String) {
    if !list.contains(&v) {
        list.push(v);
    }
}

// usr_... と @handle / handle を受け、種別（人 / 団体）が合う実在行の usr_id だけを返す。
async fn resolve_account(
    storage: &Storage,
    input: &str,
    organization: bool,
) -> anyhow::Result<Option<String>> {
    let row = if input.starts_with("usr_") {
        storage.get_user_by_id(input).await?
    } else {
        match canonical_handle(input.strip_prefix('@').unwrap_or(input)) {
            Some(h) => storage.get_user_by_handle(&h).await?,
            None => None,
        }
    };
    let want = if organization { "organization" } else { "user" };
    Ok(row
        .filter(|u| u.account_type == want && !u.usr_id.is_empty())
        .map(|u| u.usr_id))
}

pub async fn resolve_upsert(
    storage: &Storage,
    caller: &Caller,
    req: PresenceRequest,
    verified_machines: &BTreeSet<String>,
) -> anyhow::Result<Result<PresenceUpsert, PresenceError>> {
    let Some(kind) = PresenceKind::parse(&req.kind) else {
        return Ok(Err(bad("kind must be 'human', 'machine' or 'club-field'")));
    };
    let visibility = match parse_visibility(req.visibility.as_deref()) {
        Ok(v) => v,
        Err(e) => return Ok(Err(e)),
    };
    let (id, owner) = if kind == PresenceKind::Human {
        let id = req.id.unwrap_or_else(|| caller.usr_id.clone());
        if id != caller.usr_id || req.owner.as_deref().is_some_and(|o| o != caller.usr_id) {
            return Ok(Err(forbidden(
                "a human presence can only describe the caller",
            )));
        }
        (id, caller.usr_id.clone())
    } else {
        let Some(id) = req.id.filter(|i| is_presence_id(i)) else {
            return Ok(Err(bad(
                "id is required (1-128 chars of A-Z a-z 0-9 _ . : -)",
            )));
        };
        let owner = match req.owner.as_deref() {
            None => caller.usr_id.clone(),
            Some(o) => match resolve_owner(storage, o).await? {
                Some(owner) => owner,
                None => return Ok(Err(bad(format!("unknown owner '{o}'")))),
            },
        };
        if !caller.can_act_for(&owner) {
            return Ok(Err(forbidden("the caller cannot act for this owner")));
        }
        (id, owner)
    };
    let mut viewer = caller.viewer(verified_machines.clone());
    if !verified_machines.is_empty() {
        refresh_viewer_groups(storage, &mut viewer).await?;
    }
    let audience = match resolve_audience(storage, visibility, req.audience, Some(&viewer)).await? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
    let summary = match PresenceSummary::parse(kind, req.summary.as_ref()) {
        Ok(s) => s,
        Err(e) => return Ok(Err(e)),
    };
    let (handle, display_name) = match kind {
        PresenceKind::Human => (caller.handle.clone(), caller.display_name.clone()),
        PresenceKind::Machine | PresenceKind::ClubField => (None, None),
    };
    Ok(Ok(PresenceUpsert {
        kind,
        id,
        owner,
        visibility,
        audience,
        summary,
        handle,
        display_name,
    }))
}

async fn resolve_owner(storage: &Storage, input: &str) -> anyhow::Result<Option<String>> {
    if let Some(id) = resolve_account(storage, input, false).await? {
        return Ok(Some(id));
    }
    resolve_account(storage, input, true).await
}

// machine の id は hub_resource の vp-node 登録が正。別オーナーの登録済み node_id は名乗れない。
// Ok(true) は「登録行がこの呼び出し手のもの」＝ Unison 接続で verified_machines に入れてよい。
pub async fn check_machine_owner(
    storage: &Storage,
    caller: &Caller,
    input: &PresenceUpsert,
) -> anyhow::Result<Result<bool, PresenceError>> {
    if input.kind != PresenceKind::Machine {
        return Ok(Ok(false));
    }
    let Some(Some(row_owner)) = storage.vp_node_owner(&input.id).await? else {
        return Ok(Ok(false));
    };
    let matches =
        row_owner == input.owner || (input.owner == caller.usr_id && row_owner == caller.sub);
    if !matches {
        return Ok(Err(forbidden(
            "this node_id is registered by another owner",
        )));
    }
    Ok(Ok(input.owner == caller.usr_id))
}

#[derive(Debug, Clone, Copy)]
pub struct PresenceConfig {
    pub grace: Duration,
    pub lease: Duration,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            grace: DEFAULT_GRACE,
            lease: DEFAULT_LEASE,
        }
    }
}

pub type SessionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Lease,
    Stream(SessionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    Connected,
    Grace { until: Instant },
}

type Key = (PresenceKind, String);

#[derive(Debug, Clone)]
struct Entry {
    owner: String,
    visibility: Visibility,
    audience: Audience,
    summary: PresenceSummary,
    handle: Option<String>,
    display_name: Option<String>,
    streams: HashSet<SessionId>,
    lease_until: Option<Instant>,
    last_end: Option<Instant>,
    updated_at: Instant,
}

impl Entry {
    fn liveness_at(&self, now: Instant, grace: Duration) -> Option<Liveness> {
        if !self.streams.is_empty() || self.lease_until.is_some_and(|l| now < l) {
            return Some(Liveness::Connected);
        }
        // lease の期限切れは、その時刻にセッションが不意に終わったものとして猶予に入れる。
        let ended = match (self.last_end, self.lease_until) {
            (Some(a), Some(b)) => a.max(b),
            (a, b) => a.or(b)?,
        };
        let until = ended + grace;
        (now < until).then_some(Liveness::Grace { until })
    }

    fn next_deadline(&self, now: Instant, grace: Duration) -> Option<Instant> {
        match self.liveness_at(now, grace)? {
            Liveness::Connected if self.streams.is_empty() => self.lease_until,
            Liveness::Connected => None,
            Liveness::Grace { until } => Some(until),
        }
    }
}

fn sweep(map: &mut HashMap<Key, Entry>, now: Instant, grace: Duration) -> bool {
    let before = map.len();
    map.retain(|_, e| e.liveness_at(now, grace).is_some());
    before != map.len()
}

struct HubInner {
    cfg: PresenceConfig,
    entries: Mutex<HashMap<Key, Entry>>,
    fields_live: crate::fields::FieldLiveHub,
    version: watch::Sender<u64>,
    identity_gate: tokio::sync::RwLock<()>,
    next_session: AtomicU64,
    membership_version: AtomicU64,
    account_deletion_epoch: AtomicU64,
    deleted_subs: Mutex<HashMap<String, u64>>,
    anchor: (Instant, SystemTime),
}

#[derive(Clone)]
pub struct PresenceHub {
    inner: Arc<HubInner>,
}

impl Default for PresenceHub {
    fn default() -> Self {
        Self::new(PresenceConfig::default())
    }
}

impl PresenceHub {
    pub fn new(cfg: PresenceConfig) -> Self {
        Self {
            inner: Arc::new(HubInner {
                cfg,
                entries: Mutex::new(HashMap::new()),
                fields_live: crate::fields::FieldLiveHub::default(),
                version: watch::channel(0).0,
                identity_gate: tokio::sync::RwLock::new(()),
                next_session: AtomicU64::new(1),
                membership_version: AtomicU64::new(0),
                account_deletion_epoch: AtomicU64::new(0),
                deleted_subs: Mutex::new(HashMap::new()),
                anchor: (Instant::now(), SystemTime::now()),
            }),
        }
    }

    pub fn fields_live(&self) -> &crate::fields::FieldLiveHub {
        &self.inner.fields_live
    }

    pub fn instant_to_ms(&self, t: Instant) -> i64 {
        self.ms(t)
    }

    pub fn rebind_existing_card(
        &self,
        kind: PresenceKind,
        old_id: &str,
        new_id: &str,
        visibility: Visibility,
        audience: Audience,
        summary: PresenceSummary,
    ) {
        let now = Instant::now();
        let mut map = self.lock();
        sweep(&mut map, now, self.inner.cfg.grace);
        let old_key = (kind, old_id.to_string());
        let Some(mut entry) = map.remove(&old_key) else {
            return;
        };
        entry.visibility = visibility;
        entry.audience = if visibility == Visibility::Shared {
            audience
        } else {
            Audience::default()
        };
        entry.summary = summary;
        entry.updated_at = now;
        map.insert((kind, new_id.to_string()), entry);
        drop(map);
        self.bump();
    }

    pub fn mailbox_watch(&self) -> watch::Receiver<u64> {
        self.inner.version.subscribe()
    }

    pub fn notify_mailbox(&self) {
        self.bump();
    }

    pub fn membership_version(&self) -> u64 {
        self.inner.membership_version.load(Ordering::SeqCst)
    }

    pub fn subscribe_version(&self) -> watch::Receiver<u64> {
        self.inner.version.subscribe()
    }

    pub fn bump_memberships(&self) {
        self.inner.membership_version.fetch_add(1, Ordering::SeqCst);
        self.bump();
    }

    pub fn config(&self) -> PresenceConfig {
        self.inner.cfg
    }

    pub fn new_session(&self) -> SessionId {
        self.inner.next_session.fetch_add(1, Ordering::Relaxed)
    }

    pub fn upsert(&self, input: PresenceUpsert, session: Session) -> Result<Value, PresenceError> {
        let now = Instant::now();
        let mut map = self.lock();
        let swept = sweep(&mut map, now, self.inner.cfg.grace);
        let key = (input.kind, input.id.clone());
        if map.get(&key).is_some_and(|e| e.owner != input.owner) {
            drop(map);
            if swept {
                self.bump();
            }
            return Err(forbidden("this presence belongs to another owner"));
        }
        let card = self.write_locked(&mut map, key, input, session, now);
        drop(map);
        self.bump();
        Ok(card)
    }

    // DB のオーナー条件を通った nodes.Register 用。Hub に残る別オーナーの古いエントリを置き換える。
    pub fn upsert_authoritative(&self, input: PresenceUpsert, session: Session) -> Value {
        let now = Instant::now();
        let mut map = self.lock();
        sweep(&mut map, now, self.inner.cfg.grace);
        let key = (input.kind, input.id.clone());
        if map.get(&key).is_some_and(|e| e.owner != input.owner) {
            map.remove(&key);
        }
        let card = self.write_locked(&mut map, key, input, session, now);
        drop(map);
        self.bump();
        card
    }

    fn write_locked(
        &self,
        map: &mut HashMap<Key, Entry>,
        key: Key,
        input: PresenceUpsert,
        session: Session,
        now: Instant,
    ) -> Value {
        let audience = if input.visibility == Visibility::Shared {
            input.audience
        } else {
            Audience::default()
        };
        let entry = map.entry(key.clone()).or_insert_with(|| Entry {
            owner: input.owner.clone(),
            visibility: input.visibility,
            audience: Audience::default(),
            summary: input.summary.clone(),
            handle: None,
            display_name: None,
            streams: HashSet::new(),
            lease_until: None,
            last_end: None,
            updated_at: now,
        });
        entry.owner = input.owner;
        entry.visibility = input.visibility;
        entry.audience = audience;
        entry.summary = input.summary;
        entry.handle = input.handle;
        entry.display_name = input.display_name;
        entry.updated_at = now;
        match session {
            Session::Lease => entry.lease_until = Some(now + self.inner.cfg.lease),
            Session::Stream(s) => {
                entry.streams.insert(s);
            }
        }
        let liveness = entry
            .liveness_at(now, self.inner.cfg.grace)
            .unwrap_or(Liveness::Connected);
        self.card_json(&key, entry, liveness, true)
    }

    /// `user` 行の読み取りからカードへの書き込みまでを順序づける。在席の Upsert は read、名前の変更は write で、
    /// どちらも行を読む前に取る。取らないと、変更前に行を読んだ側が後から古い名前を書き戻す。
    pub fn identity_gate(&self) -> &tokio::sync::RwLock<()> {
        &self.inner.identity_gate
    }

    pub fn account_deletion_epoch(&self) -> u64 {
        self.inner.account_deletion_epoch.load(Ordering::Acquire)
    }

    pub fn mark_sub_deleted(&self, sub: &str) -> u64 {
        let mut map = self
            .inner
            .deleted_subs
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let epoch = self
            .inner
            .account_deletion_epoch
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        map.insert(sub.to_string(), epoch);
        drop(map);
        self.bump_memberships();
        epoch
    }

    pub fn is_connection_revoked_for_sub(&self, sub: &str, conn_epoch: u64) -> bool {
        self.inner
            .deleted_subs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(sub)
            .is_some_and(|&deleted_epoch| conn_epoch < deleted_epoch)
    }

    /// 本人の改名・表示名変更を、在席中（猶予を含む）の human カードへ反映する。
    /// 在席の更新ではないので `updatedAt` と lease は動かさない。
    pub fn update_human_identity(
        &self,
        usr_id: &str,
        handle: Option<String>,
        display_name: Option<String>,
    ) {
        let now = Instant::now();
        let mut map = self.lock();
        let mut changed = sweep(&mut map, now, self.inner.cfg.grace);
        if let Some(e) = map.get_mut(&(PresenceKind::Human, usr_id.to_string()))
            && (e.handle != handle || e.display_name != display_name)
        {
            e.handle = handle;
            e.display_name = display_name;
            changed = true;
        }
        drop(map);
        if changed {
            self.bump();
        }
    }

    pub fn leave(
        &self,
        kind: PresenceKind,
        id: &str,
        may_act_for: impl Fn(&str) -> bool,
    ) -> Result<bool, PresenceError> {
        if kind == PresenceKind::ClubField && crate::fields::parse_field_address(id).is_some() {
            return Err(bad(
                "ledger field presence is managed via fields.CloseSession",
            ));
        }
        let now = Instant::now();
        let mut map = self.lock();
        let swept = sweep(&mut map, now, self.inner.cfg.grace);
        let key = (kind, id.to_string());
        let result = match map.get(&key) {
            None => Ok(false),
            Some(e) if !may_act_for(&e.owner) => {
                Err(forbidden("this presence belongs to another owner"))
            }
            Some(_) => {
                map.remove(&key);
                Ok(true)
            }
        };
        drop(map);
        if swept || result == Ok(true) {
            self.bump();
        }
        result
    }

    pub fn remove(&self, kind: PresenceKind, id: &str) -> bool {
        let now = Instant::now();
        let mut map = self.lock();
        let swept = sweep(&mut map, now, self.inner.cfg.grace);
        let removed = map.remove(&(kind, id.to_string())).is_some();
        drop(map);
        if swept || removed {
            self.bump();
        }
        removed
    }

    /// アカウント削除時、本人の human カードおよび本人が所有する全カード（Machine / ClubField）を即削除し、
    /// 購読を再評価させるため membership 世代も必ず進める。
    pub fn remove_by_owner(&self, usr_id: &str) -> usize {
        let now = Instant::now();
        let mut map = self.lock();
        let swept = sweep(&mut map, now, self.inner.cfg.grace);
        let before = map.len();
        map.retain(|(kind, id), e| {
            !((*kind == PresenceKind::Human && id == usr_id) || e.owner == usr_id)
        });
        let removed = before.saturating_sub(map.len());
        drop(map);
        if swept || removed > 0 {
            self.bump();
        }
        self.bump_memberships();
        removed
    }

    pub fn end_session(&self, session: SessionId) {
        let now = Instant::now();
        let mut map = self.lock();
        let mut changed = false;
        for e in map.values_mut() {
            if e.streams.remove(&session) {
                changed = true;
                if e.streams.is_empty() {
                    e.last_end = Some(now);
                }
            }
        }
        changed |= sweep(&mut map, now, self.inner.cfg.grace);
        drop(map);
        self.inner
            .fields_live
            .end_session(session, now, self.inner.cfg.grace);
        if changed {
            self.bump();
        }
    }

    pub fn owner_of(&self, kind: PresenceKind, id: &str) -> Option<String> {
        let now = Instant::now();
        self.lock()
            .get(&(kind, id.to_string()))
            .filter(|e| e.liveness_at(now, self.inner.cfg.grace).is_some())
            .map(|e| e.owner.clone())
    }

    pub fn list_visible(&self, viewer: &ViewerContext, kind: Option<PresenceKind>) -> Vec<Value> {
        self.visible_map(viewer, kind).into_values().collect()
    }

    // 可視性はキャッシュせず、毎回 liveness_at と can_view_presence を両方評価する。
    fn visible_map(
        &self,
        viewer: &ViewerContext,
        kind: Option<PresenceKind>,
    ) -> BTreeMap<Key, Value> {
        let now = Instant::now();
        let grace = self.inner.cfg.grace;
        let mut map = self.lock();
        let swept = sweep(&mut map, now, grace);
        let out = map
            .iter()
            .filter(|(k, _)| kind.is_none_or(|kd| k.0 == kd))
            .filter_map(|(k, e)| {
                let liveness = e.liveness_at(now, grace)?;
                can_view_presence(Some(&e.owner), e.visibility, &e.audience, viewer).then(|| {
                    let card = self.card_json(k, e, liveness, viewer.is_owner(Some(&e.owner)));
                    (k.clone(), card)
                })
            })
            .collect();
        drop(map);
        if swept {
            self.bump();
        }
        out
    }

    fn card_json(&self, key: &Key, e: &Entry, liveness: Liveness, is_owner: bool) -> Value {
        let mut card = json!({
            "kind": key.0,
            "id": key.1,
            "owner": e.owner,
            "visibility": e.visibility,
            "summary": e.summary.to_json(),
            "liveness": match liveness {
                Liveness::Connected => "connected",
                Liveness::Grace { .. } => "grace",
            },
            "updatedAt": self.ms(e.updated_at),
        });
        if let Liveness::Grace { until } = liveness {
            card["graceUntil"] = json!(self.ms(until));
        }
        if key.0 == PresenceKind::Human {
            for (field, value) in [("handle", &e.handle), ("displayName", &e.display_name)] {
                if let Some(v) = value.as_deref().filter(|v| !v.trim().is_empty()) {
                    card[field] = json!(v);
                }
            }
        }
        // 共有相手の一覧は第三者に見せない。
        if is_owner {
            card["audience"] = serde_json::to_value(&e.audience).unwrap_or_else(|_| json!({}));
        }
        card
    }

    // 同じ状態なら同じ値になるよう、Hub 作成時のアンカーから換算する（購読の差分判定が揺れない）。
    fn ms(&self, t: Instant) -> i64 {
        let (base, base_sys) = self.inner.anchor;
        let sys = if t >= base {
            base_sys + (t - base)
        } else {
            base_sys - (base - t)
        };
        epoch_ms(sys)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Key, Entry>> {
        self.inner
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn bump(&self) {
        self.inner.version.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub fn subscribe(&self, kind: Option<PresenceKind>) -> PresenceSubscription {
        PresenceSubscription {
            hub: self.clone(),
            rx: self.inner.version.subscribe(),
            kind,
            visible: BTreeMap::new(),
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        let grace = self.inner.cfg.grace;
        self.lock()
            .values()
            .filter_map(|e| e.next_deadline(now, grace))
            .min()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PresenceEvent {
    Upserted(Value),
    Removed { kind: PresenceKind, id: String },
}

impl PresenceEvent {
    pub fn name(&self) -> &'static str {
        match self {
            PresenceEvent::Upserted(_) => "upserted",
            PresenceEvent::Removed { .. } => "removed",
        }
    }

    pub fn payload(&self) -> Value {
        match self {
            PresenceEvent::Upserted(card) => card.clone(),
            PresenceEvent::Removed { kind, id } => json!({ "kind": kind, "id": id }),
        }
    }
}

pub struct PresenceSubscription {
    hub: PresenceHub,
    rx: watch::Receiver<u64>,
    kind: Option<PresenceKind>,
    visible: BTreeMap<Key, Value>,
}

impl PresenceSubscription {
    pub fn snapshot(&mut self, viewer: &ViewerContext) -> Vec<Value> {
        self.rx.borrow_and_update();
        self.visible = self.hub.visible_map(viewer, self.kind);
        self.visible.values().cloned().collect()
    }

    // 降格・猶予切れ・退出・verified_machines の変化を、種別ごとの特別扱いなしに差分で拾う。
    pub fn reconcile(&mut self, viewer: &ViewerContext) -> Vec<PresenceEvent> {
        let events = self.pending_events(viewer);
        for event in &events {
            self.event_sent(event);
        }
        events
    }

    pub(crate) fn pending_events(&mut self, viewer: &ViewerContext) -> Vec<PresenceEvent> {
        self.rx.borrow_and_update();
        let next = self.hub.visible_map(viewer, self.kind);
        let mut events: Vec<PresenceEvent> = self
            .visible
            .keys()
            .filter(|k| !next.contains_key(*k))
            .map(|(kind, id)| PresenceEvent::Removed {
                kind: *kind,
                id: id.clone(),
            })
            .collect();
        events.extend(
            next.iter()
                .filter(|(k, v)| self.visible.get(*k) != Some(*v))
                .map(|(_, v)| PresenceEvent::Upserted(v.clone())),
        );
        events
    }

    // 権限変更で未送信キューを作り直しても、未送信の removed を見失わない。
    pub(crate) fn event_sent(&mut self, event: &PresenceEvent) {
        match event {
            PresenceEvent::Removed { kind, id } => {
                self.visible.remove(&(*kind, id.clone()));
            }
            PresenceEvent::Upserted(card) => {
                if let (Some(kind), Some(id)) = (
                    card["kind"].as_str().and_then(PresenceKind::parse),
                    card["id"].as_str(),
                ) {
                    self.visible.insert((kind, id.to_string()), card.clone());
                }
            }
        }
    }

    // Hub の変更か、次の期限（lease 切れ・猶予切れ）まで待つ。
    pub async fn changed(&mut self) {
        let deadline = self.hub.next_deadline();
        let expiry = async move {
            match deadline {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = self.rx.changed() => {}
            _ = expiry => {}
        }
    }
}

fn epoch_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: &str = "usr_alice";
    const BOB: &str = "usr_bob";
    const CAROL: &str = "usr_carol";
    const ORG: &str = "usr_org";

    fn viewer(usr: &str) -> ViewerContext {
        ViewerContext {
            usr_id: Some(usr.to_string()),
            legacy_sub: Some(format!("sub|{usr}")),
            ..Default::default()
        }
    }

    fn audience(users: &[&str], machines: &[&str], groups: &[&str]) -> Audience {
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect();
        Audience {
            users: v(users),
            machines: v(machines),
            groups: v(groups),
        }
    }

    fn card(
        kind: PresenceKind,
        id: &str,
        owner: &str,
        vis: Visibility,
        aud: Audience,
    ) -> PresenceUpsert {
        let summary = match kind {
            PresenceKind::Human => PresenceSummary::Human(HumanSummary::default()),
            PresenceKind::Machine => PresenceSummary::Machine(MachineSummary::default()),
            PresenceKind::ClubField => PresenceSummary::ClubField(ClubFieldSummary::default()),
        };
        PresenceUpsert {
            kind,
            id: id.to_string(),
            owner: owner.to_string(),
            visibility: vis,
            audience: aud,
            summary,
            handle: None,
            display_name: None,
        }
    }

    fn machine(id: &str, owner: &str, vis: Visibility) -> PresenceUpsert {
        card(PresenceKind::Machine, id, owner, vis, Audience::default())
    }

    fn ids(list: &[Value]) -> Vec<String> {
        list.iter()
            .map(|c| c["id"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    fn hub() -> PresenceHub {
        PresenceHub::new(PresenceConfig {
            grace: Duration::from_secs(60),
            lease: Duration::from_secs(30),
        })
    }

    // Lean: owner_always_can_view / private_hides_from_non_owner / anonymous_sees_only_public / shared_exact_audience
    #[test]
    fn can_view_matches_the_lean_kernel() {
        let anon = ViewerContext::anonymous();
        let alice = viewer(ALICE);
        let bob = viewer(BOB);
        let carol = viewer(CAROL);
        let none = Audience::default();
        for vis in [Visibility::Public, Visibility::Shared, Visibility::Private] {
            assert!(
                can_view_presence(Some(ALICE), vis, &none, &alice),
                "owner sees {vis:?}"
            );
        }
        assert!(can_view_presence(
            Some(ALICE),
            Visibility::Public,
            &none,
            &anon
        ));
        assert!(!can_view_presence(
            Some(ALICE),
            Visibility::Private,
            &none,
            &anon
        ));
        assert!(!can_view_presence(
            Some(ALICE),
            Visibility::Private,
            &none,
            &bob
        ));
        let everyone = audience(&[BOB, CAROL], &["nd_x"], &[ORG]);
        assert!(
            !can_view_presence(Some(ALICE), Visibility::Shared, &everyone, &anon),
            "anonymous sees public only"
        );

        let users = audience(&[BOB], &[], &[]);
        assert!(can_view_presence(
            Some(ALICE),
            Visibility::Shared,
            &users,
            &bob
        ));
        assert!(!can_view_presence(
            Some(ALICE),
            Visibility::Shared,
            &users,
            &carol
        ));

        let machines = audience(&[], &["nd_bob"], &[]);
        let mut bob_verified = viewer(BOB);
        bob_verified.verified_machines.insert("nd_bob".into());
        assert!(can_view_presence(
            Some(ALICE),
            Visibility::Shared,
            &machines,
            &bob_verified
        ));
        assert!(
            !can_view_presence(Some(ALICE), Visibility::Shared, &machines, &bob),
            "a machine only counts when verified on the connection"
        );

        let groups = audience(&[], &[], &[ORG]);
        let mut carol_member = viewer(CAROL);
        carol_member.groups.insert(ORG.into());
        assert!(can_view_presence(
            Some(ALICE),
            Visibility::Shared,
            &groups,
            &carol_member
        ));
        assert!(!can_view_presence(
            Some(ALICE),
            Visibility::Shared,
            &groups,
            &carol
        ));
    }

    #[test]
    fn legacy_sub_owner_rows_and_ownerless_rows() {
        let alice = viewer(ALICE);
        let none = Audience::default();
        assert!(can_view_presence(
            Some("sub|usr_alice"),
            Visibility::Private,
            &none,
            &alice
        ));
        assert!(!can_view_presence(None, Visibility::Private, &none, &alice));
        let mut anon_with_sub = ViewerContext::anonymous();
        anon_with_sub.legacy_sub = Some("sub|x".into());
        assert!(
            !anon_with_sub.is_owner(Some("sub|x")),
            "anonymous is never an owner"
        );
    }

    #[test]
    fn liveness_follows_sessions_lease_and_grace() {
        let t0 = Instant::now();
        let grace = Duration::from_secs(60);
        let mut e = Entry {
            owner: ALICE.into(),
            visibility: Visibility::Public,
            audience: Audience::default(),
            summary: PresenceSummary::Human(HumanSummary::default()),
            handle: None,
            display_name: None,
            streams: HashSet::from([1]),
            lease_until: None,
            last_end: None,
            updated_at: t0,
        };
        assert_eq!(e.liveness_at(t0, grace), Some(Liveness::Connected));

        e.streams.clear();
        e.last_end = Some(t0);
        let until = t0 + grace;
        assert_eq!(
            e.liveness_at(t0 + Duration::from_secs(59), grace),
            Some(Liveness::Grace { until })
        );
        assert_eq!(
            e.liveness_at(until, grace),
            None,
            "grace ends exactly at until"
        );

        e.lease_until = Some(t0 + Duration::from_secs(30));
        assert_eq!(
            e.liveness_at(t0 + Duration::from_secs(10), grace),
            Some(Liveness::Connected),
            "a live lease keeps the entry connected"
        );
        assert_eq!(
            e.liveness_at(t0 + Duration::from_secs(31), grace),
            Some(Liveness::Grace {
                until: t0 + Duration::from_secs(90)
            }),
            "lease expiry counts as an abrupt session end"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn abrupt_disconnect_enters_grace_then_expires() {
        let hub = hub();
        let s = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s),
        )
        .unwrap();
        let anon = ViewerContext::anonymous();
        assert_eq!(hub.list_visible(&anon, None)[0]["liveness"], "connected");

        hub.end_session(s);
        let list = hub.list_visible(&anon, None);
        assert_eq!(list[0]["liveness"], "grace");
        assert!(list[0]["graceUntil"].as_i64().is_some());

        tokio::time::advance(Duration::from_secs(59)).await;
        assert_eq!(
            ids(&hub.list_visible(&anon, None)),
            vec!["nd_a"],
            "no flap within grace"
        );
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(hub.list_visible(&anon, None).is_empty());
        assert_eq!(hub.owner_of(PresenceKind::Machine, "nd_a"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn grace_starts_only_after_the_last_session_ends() {
        let hub = hub();
        let (s1, s2) = (hub.new_session(), hub.new_session());
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s1),
        )
        .unwrap();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s2),
        )
        .unwrap();
        hub.end_session(s1);
        let anon = ViewerContext::anonymous();
        assert_eq!(hub.list_visible(&anon, None)[0]["liveness"], "connected");
        tokio::time::advance(Duration::from_secs(120)).await;
        assert_eq!(hub.list_visible(&anon, None)[0]["liveness"], "connected");
    }

    #[tokio::test(start_paused = true)]
    async fn reconnect_within_grace_returns_to_connected() {
        let hub = hub();
        let s1 = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s1),
        )
        .unwrap();
        hub.end_session(s1);
        tokio::time::advance(Duration::from_secs(30)).await;
        let s2 = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s2),
        )
        .unwrap();
        tokio::time::advance(Duration::from_secs(300)).await;
        assert_eq!(
            hub.list_visible(&ViewerContext::anonymous(), None)[0]["liveness"],
            "connected"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn explicit_leave_is_immediate_even_with_live_sessions() {
        let hub = hub();
        let s = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s),
        )
        .unwrap();
        hub.upsert(machine("nd_a", ALICE, Visibility::Public), Session::Lease)
            .unwrap();
        assert_eq!(
            hub.leave(PresenceKind::Machine, "nd_a", |o| o == ALICE),
            Ok(true)
        );
        assert!(
            hub.list_visible(&ViewerContext::anonymous(), None)
                .is_empty()
        );
        assert_eq!(
            hub.leave(PresenceKind::Machine, "nd_a", |o| o == ALICE),
            Ok(false)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn lease_expiry_goes_through_grace() {
        let hub = hub();
        hub.upsert(machine("nd_a", ALICE, Visibility::Public), Session::Lease)
            .unwrap();
        let anon = ViewerContext::anonymous();
        tokio::time::advance(Duration::from_secs(29)).await;
        assert_eq!(hub.list_visible(&anon, None)[0]["liveness"], "connected");
        tokio::time::advance(Duration::from_secs(2)).await;
        assert_eq!(hub.list_visible(&anon, None)[0]["liveness"], "grace");
        tokio::time::advance(Duration::from_secs(60)).await;
        assert!(hub.list_visible(&anon, None).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn another_owner_cannot_take_over_or_remove_an_active_entry() {
        let hub = hub();
        let s = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s),
        )
        .unwrap();
        assert!(matches!(
            hub.upsert(machine("nd_a", BOB, Visibility::Public), Session::Lease),
            Err(PresenceError::Forbidden(_))
        ));
        assert!(matches!(
            hub.leave(PresenceKind::Machine, "nd_a", |o| o == BOB),
            Err(PresenceError::Forbidden(_))
        ));
        hub.end_session(s);
        assert!(
            hub.upsert(machine("nd_a", BOB, Visibility::Public), Session::Lease)
                .is_err(),
            "grace still belongs to the owner"
        );
        tokio::time::advance(Duration::from_secs(61)).await;
        assert!(
            hub.upsert(machine("nd_a", BOB, Visibility::Public), Session::Lease)
                .is_ok(),
            "an expired entry is free"
        );
        hub.upsert_authoritative(machine("nd_a", ALICE, Visibility::Private), Session::Lease);
        assert_eq!(
            hub.owner_of(PresenceKind::Machine, "nd_a").as_deref(),
            Some(ALICE)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn identity_updates_reach_connected_and_grace_cards_only_when_changed() {
        let hub = hub();
        let anon = ViewerContext::anonymous();
        let some = |s: &str| Some(s.to_string());
        let s = hub.new_session();
        let mut input = card(
            PresenceKind::Human,
            ALICE,
            ALICE,
            Visibility::Public,
            Audience::default(),
        );
        input.handle = some("alice");
        input.display_name = some("  ");
        hub.upsert(input, Session::Stream(s)).unwrap();
        hub.upsert(machine("nd_a", ALICE, Visibility::Public), Session::Lease)
            .unwrap();

        let mut sub = hub.subscribe(None);
        let first = sub.snapshot(&anon);
        assert_eq!(first[0]["handle"], "alice");
        assert!(
            first[0].get("displayName").is_none(),
            "blank names are omitted"
        );

        hub.update_human_identity(ALICE, some("alice"), some("Alice"));
        let events = sub.reconcile(&anon);
        assert_eq!(events.len(), 1, "the machine card is untouched: {events:?}");
        let PresenceEvent::Upserted(named) = &events[0] else {
            panic!("expected upserted: {events:?}");
        };
        assert_eq!(named["displayName"], "Alice");
        assert_eq!(named["updatedAt"], first[0]["updatedAt"]);

        let version = *hub.mailbox_watch().borrow();
        hub.update_human_identity(ALICE, some("alice"), some("Alice"));
        hub.update_human_identity(BOB, some("bob"), None);
        assert_eq!(*hub.mailbox_watch().borrow(), version, "no-ops do not wake");

        hub.end_session(s);
        hub.update_human_identity(ALICE, some("alice2"), None);
        let list = hub.list_visible(&anon, Some(PresenceKind::Human));
        assert_eq!(list[0]["liveness"], "grace");
        assert_eq!(list[0]["handle"], "alice2");
        assert!(list[0].get("displayName").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn audience_is_returned_only_to_the_owner() {
        let hub = hub();
        let aud = audience(&[BOB], &[], &[]);
        let owner_view = hub
            .upsert(
                card(
                    PresenceKind::Human,
                    ALICE,
                    ALICE,
                    Visibility::Shared,
                    aud.clone(),
                ),
                Session::Lease,
            )
            .unwrap();
        assert_eq!(owner_view["audience"]["users"], json!([BOB]));
        let seen_by_bob = hub.list_visible(&viewer(BOB), None);
        assert_eq!(seen_by_bob.len(), 1);
        assert!(seen_by_bob[0].get("audience").is_none());
        assert!(hub.list_visible(&viewer(CAROL), None).is_empty());
        assert_eq!(
            hub.list_visible(&viewer(ALICE), None)[0]["audience"]["users"],
            json!([BOB])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn kind_filter() {
        let hub = hub();
        hub.upsert(
            card(
                PresenceKind::Human,
                ALICE,
                ALICE,
                Visibility::Public,
                Audience::default(),
            ),
            Session::Lease,
        )
        .unwrap();
        hub.upsert(machine("nd_a", ALICE, Visibility::Public), Session::Lease)
            .unwrap();
        let anon = ViewerContext::anonymous();
        assert_eq!(
            ids(&hub.list_visible(&anon, Some(PresenceKind::Machine))),
            vec!["nd_a"]
        );
        assert_eq!(hub.list_visible(&anon, None).len(), 2);
    }

    // Lean: downgrade_to_private_revokes_during_grace / Quint: inv_downgrade_revokes_immediately
    #[tokio::test(start_paused = true)]
    async fn downgrade_during_grace_emits_removed_without_summary() {
        let hub = hub();
        let s = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s),
        )
        .unwrap();
        let carol = viewer(CAROL);
        let alice = viewer(ALICE);
        let mut sub_carol = hub.subscribe(None);
        let mut sub_alice = hub.subscribe(None);
        assert_eq!(ids(&sub_carol.snapshot(&carol)), vec!["nd_a"]);
        assert_eq!(ids(&sub_alice.snapshot(&alice)), vec!["nd_a"]);

        hub.end_session(s);
        sub_carol.changed().await;
        let evs = sub_carol.reconcile(&carol);
        assert!(matches!(&evs[..], [PresenceEvent::Upserted(c)] if c["liveness"] == "grace"));

        hub.upsert(
            machine("nd_a", ALICE, Visibility::Private),
            Session::Stream(s),
        )
        .unwrap();
        hub.end_session(s);
        sub_carol.changed().await;
        let evs = sub_carol.reconcile(&carol);
        assert_eq!(
            evs,
            vec![PresenceEvent::Removed {
                kind: PresenceKind::Machine,
                id: "nd_a".into()
            }]
        );
        assert_eq!(evs[0].payload(), json!({ "kind": "machine", "id": "nd_a" }));
        let evs = sub_alice.reconcile(&alice);
        assert!(
            evs.iter().all(|e| matches!(e, PresenceEvent::Upserted(_))),
            "the owner keeps seeing the card"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn subscription_wakes_at_grace_expiry() {
        let hub = hub();
        let s = hub.new_session();
        hub.upsert(
            machine("nd_a", ALICE, Visibility::Public),
            Session::Stream(s),
        )
        .unwrap();
        let anon = ViewerContext::anonymous();
        let mut sub = hub.subscribe(None);
        sub.snapshot(&anon);
        hub.end_session(s);
        sub.changed().await;
        sub.reconcile(&anon);
        let started = Instant::now();
        sub.changed().await;
        assert_eq!(Instant::now() - started, Duration::from_secs(60));
        assert_eq!(
            sub.reconcile(&anon),
            vec![PresenceEvent::Removed {
                kind: PresenceKind::Machine,
                id: "nd_a".into()
            }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn verified_machine_change_is_picked_up_by_reconcile() {
        let hub = hub();
        let aud = audience(&[], &["nd_bob"], &[]);
        hub.upsert(
            card(
                PresenceKind::Machine,
                "nd_a",
                ALICE,
                Visibility::Shared,
                aud,
            ),
            Session::Lease,
        )
        .unwrap();
        let mut bob = viewer(BOB);
        let mut sub = hub.subscribe(None);
        assert!(sub.snapshot(&bob).is_empty());
        bob.verified_machines.insert("nd_bob".into());
        assert!(matches!(
            &sub.reconcile(&bob)[..],
            [PresenceEvent::Upserted(_)]
        ));
        bob.verified_machines.clear();
        assert!(matches!(
            &sub.reconcile(&bob)[..],
            [PresenceEvent::Removed { .. }]
        ));
    }

    #[test]
    fn summary_validation() {
        let ok = PresenceSummary::parse(
            PresenceKind::Machine,
            Some(
                &json!({ "name": "w", "activeLanes": 2, "lanes": ["a"], "hasMachineAgent": true }),
            ),
        )
        .unwrap();
        assert_eq!(ok.to_json()["activeLanes"], 2);
        assert_eq!(
            PresenceSummary::parse(PresenceKind::Human, None).unwrap(),
            PresenceSummary::Human(HumanSummary::default())
        );
        let long = "x".repeat(MAX_TEXT + 1);
        assert!(
            PresenceSummary::parse(PresenceKind::Human, Some(&json!({ "statusText": long })))
                .is_err()
        );
        assert!(
            PresenceSummary::parse(PresenceKind::Human, Some(&json!({ "status_text": "x" })))
                .is_err()
        );
        let many: Vec<String> = (0..=MAX_ITEMS).map(|i| i.to_string()).collect();
        assert!(
            PresenceSummary::parse(PresenceKind::Machine, Some(&json!({ "lanes": many }))).is_err()
        );
        assert!(
            PresenceSummary::parse(
                PresenceKind::ClubField,
                Some(&json!({ "title": "t", "occupancy": 3 }))
            )
            .is_ok()
        );
        assert!(PresenceSummary::parse(PresenceKind::ClubField, Some(&json!("x"))).is_err());
    }
}
