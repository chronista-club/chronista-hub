// mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe
// Field (@handle~slug) 台帳管理・LIVE セッション点灯・入場認可・EdDSA join_token 発行・JWKS 配布。
// 純粋認可核は formal/lean/FieldAuthzCore.lean、状態機械は formal/quint/fields.qnt に対応する。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::{
    app::{AppError, AppState, require_user},
    auth::{Principal, PrincipalKind, authenticate},
    model::{UserEntry, Visibility, canonical_handle, canonical_room_slug},
    presence::{
        Audience, Caller, ClubFieldSummary, Liveness, PresenceHub, PresenceKind, PresenceSummary,
        PresenceUpsert, Session, SessionId, resolve_audience, resolve_caller,
    },
    storage::{FieldPatch, FieldRow, NewField, RoomFault, Storage},
};

pub const MAX_PERFORMERS: usize = 32;
pub const MAX_ENDPOINTS: usize = 16;
pub const JOIN_TOKEN_TTL_SECS: i64 = 300;
pub const JOIN_TOKEN_AUDIENCE: &str = "club-field";

#[derive(Debug, Clone)]
pub enum FieldFault {
    Room(RoomFault),
    NotLive,
    Message(StatusCode, String),
}

impl std::fmt::Display for FieldFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Room(r) => r.fmt(f),
            Self::NotLive => f.write_str("field is not live"),
            Self::Message(_, m) => f.write_str(m),
        }
    }
}

impl std::error::Error for FieldFault {}

impl From<RoomFault> for FieldFault {
    fn from(r: RoomFault) -> Self {
        Self::Room(r)
    }
}

// ───────────────────────── Pure Calculations (FieldAuthzCore) ─────────────────────────

/// 全角チルダ `〜`（U+301C）/ `～`（U+FF5E）を半角 `~` に正規化する。
pub fn normalize_field_tilde(raw: &str) -> String {
    raw.trim().replace(['〜', '～'], "~")
}

/// `@handle~slug`（全角チルダ可）を `(canonical_handle, canonical_slug)` に分解する。
pub fn parse_field_address(raw: &str) -> Option<(String, String)> {
    let norm = normalize_field_tilde(raw);
    let body = norm.strip_prefix('@')?;
    let (handle_part, slug_part) = body.split_once('~')?;
    if slug_part.contains('~') || handle_part.contains('#') || slug_part.contains('#') {
        return None;
    }
    let handle = canonical_handle(handle_part)?;
    let slug = canonical_room_slug(slug_part)?;
    Some((handle, slug))
}

/// 明示指定された Field slug（先頭 `~` / `〜` / `～` 付きも許容）を正規 slug に変換する。
pub fn normalize_explicit_field_slug(raw: &str) -> Option<String> {
    let norm = normalize_field_tilde(raw);
    let body = norm.strip_prefix('~').unwrap_or(&norm).trim();
    canonical_room_slug(body)
}

/// `public` Field で slug 未指定のとき、タイトルの ASCII 英数字列から kebab-case slug（最大 55 文字）を抽出する。
pub fn slugify_field_title(title: &str) -> Option<String> {
    let mut out = String::new();
    let mut prev_sep = true;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            if out.len() >= 55 {
                break;
            }
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && out.len() < 54 {
            out.push('-');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('-');
    canonical_room_slug(trimmed)
}

fn random_base36(len: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut buf = vec![0u8; len];
    rand::rng().fill_bytes(&mut buf);
    buf.into_iter()
        .map(|b| CHARS[(b as usize) % CHARS.len()] as char)
        .collect()
}

pub fn random_field_slug() -> String {
    format!("f-{}", random_base36(6))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldOwner {
    Personal(String),
    Org(String),
}

impl FieldOwner {
    pub fn from_user(owner: &UserEntry) -> Self {
        if owner.is_organization() {
            Self::Org(owner.usr_id.clone())
        } else {
            Self::Personal(owner.usr_id.clone())
        }
    }

    pub fn usr_id(&self) -> &str {
        match self {
            Self::Personal(u) | Self::Org(u) => u,
        }
    }
}

pub fn is_org_manager(role: Option<&str>) -> bool {
    matches!(role, Some("owner" | "admin"))
}

pub fn is_org_active(role: Option<&str>) -> bool {
    matches!(role, Some("owner" | "admin" | "member"))
}

pub fn is_owner_side(owner: &FieldOwner, usr_id: &str, org_role: Option<&str>) -> bool {
    match owner {
        FieldOwner::Personal(o) => usr_id == o,
        FieldOwner::Org(_) => is_org_active(org_role),
    }
}

#[derive(Debug, Clone)]
pub enum FieldViewer<'a> {
    Anonymous,
    Authenticated {
        usr_id: &'a str,
        org_role: Option<&'a str>,
        verified_machines: &'a BTreeSet<String>,
        member_groups: &'a BTreeSet<String>,
        member_rooms: &'a BTreeSet<String>,
    },
}

#[derive(Debug, Clone)]
pub enum HostActor<'a> {
    Anonymous,
    Human {
        usr_id: &'a str,
        org_role: Option<&'a str>,
    },
    HostToken {
        scopes: &'a [String],
    },
}

#[derive(Debug, Clone)]
pub struct FieldAuthzPolicy<'a> {
    pub owner: FieldOwner,
    pub visibility: Visibility,
    pub audience: &'a Audience,
    pub linked_room: Option<&'a str>,
    pub performer_users: &'a [String],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JoinRole {
    Performer,
    Audience,
}

impl JoinRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Performer => "performer",
            Self::Audience => "audience",
        }
    }
}

/// Lean `FieldAuthzCore.canManageField`
pub fn can_manage_field(owner: &FieldOwner, viewer: &FieldViewer<'_>) -> bool {
    match viewer {
        FieldViewer::Anonymous => false,
        FieldViewer::Authenticated {
            usr_id, org_role, ..
        } => match owner {
            FieldOwner::Personal(o) => *usr_id == o,
            FieldOwner::Org(_) => is_org_manager(*org_role),
        },
    }
}

/// Lean `FieldAuthzCore.canHostField`
pub fn can_host_field(
    owner: &FieldOwner,
    owner_handle: &str,
    slug: &str,
    actor: &HostActor<'_>,
) -> bool {
    match actor {
        HostActor::Anonymous => false,
        HostActor::Human { usr_id, org_role } => is_owner_side(owner, usr_id, *org_role),
        HostActor::HostToken { scopes } => {
            let scoped_owner = format!("host_field:@{owner_handle}");
            let scoped_field = format!("host_field:@{owner_handle}~{slug}");
            scopes
                .iter()
                .any(|s| s == "host_field" || s == &scoped_owner || s == &scoped_field)
        }
    }
}

/// Lean `FieldAuthzCore.canAccessField`
pub fn can_access_field(policy: &FieldAuthzPolicy<'_>, viewer: &FieldViewer<'_>) -> bool {
    match viewer {
        FieldViewer::Anonymous => matches!(policy.visibility, Visibility::Public),
        FieldViewer::Authenticated {
            usr_id,
            org_role,
            verified_machines,
            member_groups,
            member_rooms,
        } => match policy.visibility {
            Visibility::Public => true,
            Visibility::Private => is_owner_side(&policy.owner, usr_id, *org_role),
            Visibility::Shared => {
                is_owner_side(&policy.owner, usr_id, *org_role)
                    || policy.performer_users.iter().any(|u| u == usr_id)
                    || policy
                        .linked_room
                        .is_some_and(|rid| member_rooms.contains(rid))
                    || policy.audience.users.iter().any(|u| u == usr_id)
                    || policy
                        .audience
                        .machines
                        .iter()
                        .any(|m| verified_machines.contains(m))
                    || policy
                        .audience
                        .groups
                        .iter()
                        .any(|g| member_groups.contains(g))
            }
        },
    }
}

/// Lean `FieldAuthzCore.deriveJoinRole`
pub fn derive_join_role(policy: &FieldAuthzPolicy<'_>, viewer: &FieldViewer<'_>) -> JoinRole {
    match viewer {
        FieldViewer::Anonymous => JoinRole::Audience,
        FieldViewer::Authenticated {
            usr_id, org_role, ..
        } => {
            if is_owner_side(&policy.owner, usr_id, *org_role)
                || policy.performer_users.iter().any(|u| u == usr_id)
            {
                JoinRole::Performer
            } else {
                JoinRole::Audience
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldJoinDeny {
    NotFound,
    NotLive,
}

/// Lean `FieldAuthzCore.admitJoin`
pub fn admit_join(
    policy: &FieldAuthzPolicy<'_>,
    is_live: bool,
    viewer: &FieldViewer<'_>,
) -> Result<JoinRole, FieldJoinDeny> {
    if !can_access_field(policy, viewer) {
        return Err(FieldJoinDeny::NotFound);
    }
    if !is_live {
        return Err(FieldJoinDeny::NotLive);
    }
    Ok(derive_join_role(policy, viewer))
}

// ───────────────────────── Endpoints & LIVE Hub ─────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldEndpoint {
    pub addr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
}

impl FieldEndpoint {
    pub fn parse_list(raw: Option<&Value>) -> Result<Vec<Self>, FieldFault> {
        let Some(arr) = raw.and_then(Value::as_array) else {
            return Err(FieldFault::Message(
                StatusCode::BAD_REQUEST,
                "endpoints must be a non-empty array".into(),
            ));
        };
        if arr.is_empty() || arr.len() > MAX_ENDPOINTS {
            return Err(FieldFault::Message(
                StatusCode::BAD_REQUEST,
                format!("endpoints must contain 1..={MAX_ENDPOINTS} items"),
            ));
        }
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            out.push(Self::parse_one(item)?);
        }
        Ok(out)
    }

    fn parse_one(v: &Value) -> Result<Self, FieldFault> {
        if let Some(s) = v.as_str() {
            return Self::validated(s, None, None);
        }
        let Some(obj) = v.as_object() else {
            return Err(FieldFault::Message(
                StatusCode::BAD_REQUEST,
                "endpoint must be an object or string".into(),
            ));
        };
        for k in obj.keys() {
            if !matches!(k.as_str(), "addr" | "cert_sha256" | "certSha256" | "sni") {
                return Err(FieldFault::Message(
                    StatusCode::BAD_REQUEST,
                    format!("unknown endpoint key '{k}'"),
                ));
            }
        }
        let Some(addr) = obj.get("addr").and_then(Value::as_str) else {
            return Err(FieldFault::Message(
                StatusCode::BAD_REQUEST,
                "endpoint.addr is required".into(),
            ));
        };
        let cert = match obj.get("cert_sha256").or_else(|| obj.get("certSha256")) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };
        let sni = match obj.get("sni") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };
        Self::validated(addr, cert, sni)
    }

    fn validated(
        addr: &str,
        cert_sha256: Option<&str>,
        sni: Option<&str>,
    ) -> Result<Self, FieldFault> {
        let addr = addr.trim();
        if addr.is_empty() || addr.chars().count() > 256 || addr.chars().any(char::is_control) {
            return Err(FieldFault::Message(
                StatusCode::BAD_REQUEST,
                "invalid endpoint.addr".into(),
            ));
        }
        let cert_sha256 = match cert_sha256.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(hex) if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Some(hex.to_ascii_lowercase())
            }
            Some(_) => {
                return Err(FieldFault::Message(
                    StatusCode::BAD_REQUEST,
                    "cert_sha256 must be 64 hex characters".into(),
                ));
            }
        };
        let sni = match sni.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(host)
                if host.len() <= 253
                    && !host.chars().any(|c| c.is_whitespace() || c.is_control()) =>
            {
                Some(host.to_string())
            }
            Some(_) => {
                return Err(FieldFault::Message(
                    StatusCode::BAD_REQUEST,
                    "invalid endpoint.sni".into(),
                ));
            }
        };
        Ok(Self {
            addr: addr.to_string(),
            cert_sha256,
            sni,
        })
    }
}

#[derive(Debug, Clone)]
pub struct FieldLiveSnapshot {
    pub liveness: Liveness,
    pub endpoints: Vec<FieldEndpoint>,
    pub occupancy: Option<u32>,
    pub performer: Option<String>,
    pub presence_card_id: String,
}

#[derive(Debug, Clone)]
struct LiveEntry {
    endpoints: Vec<FieldEndpoint>,
    occupancy: Option<u32>,
    performer: Option<String>,
    presence_card_id: String,
    streams: HashSet<SessionId>,
    lease_until: Option<Instant>,
    last_end: Option<Instant>,
}

impl LiveEntry {
    fn liveness_at(&self, now: Instant, grace: Duration) -> Option<Liveness> {
        if !self.streams.is_empty() || self.lease_until.is_some_and(|l| now < l) {
            return Some(Liveness::Connected);
        }
        let ended = match (self.last_end, self.lease_until) {
            (Some(a), Some(b)) => a.max(b),
            (a, b) => a.or(b)?,
        };
        let until = ended + grace;
        (now < until).then_some(Liveness::Grace { until })
    }
}

#[derive(Clone, Default)]
pub struct FieldLiveHub {
    entries: Arc<Mutex<HashMap<String, LiveEntry>>>,
    lifecycle_gate: Arc<tokio::sync::RwLock<()>>,
}

#[derive(Debug, Clone)]
pub struct FieldLiveUpsert {
    pub field_id: String,
    pub presence_card_id: String,
    pub endpoints: Vec<FieldEndpoint>,
    pub occupancy: Option<u32>,
    pub performer: Option<String>,
}

impl FieldLiveHub {
    /// 台帳の更新・削除と LIVE セッションの点灯・消灯・Presence 投影を排他直列化する。
    pub async fn lock_lifecycle(&self) -> tokio::sync::RwLockWriteGuard<'_, ()> {
        self.lifecycle_gate.write().await
    }

    /// `GetField` / `ListFields` / `Join` が台帳認可と LIVE 状態を一貫したスナップショットとして読むための共有ロック。
    pub async fn read_lifecycle(&self) -> tokio::sync::RwLockReadGuard<'_, ()> {
        self.lifecycle_gate.read().await
    }

    pub fn upsert(
        &self,
        input: FieldLiveUpsert,
        session: Session,
        cfg: crate::presence::PresenceConfig,
    ) -> (Option<String>, FieldLiveSnapshot) {
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, e| e.liveness_at(now, cfg.grace).is_some());
        let old_card_id = map
            .get(&input.field_id)
            .map(|e| e.presence_card_id.clone())
            .filter(|old| old != &input.presence_card_id);
        let entry = map.entry(input.field_id).or_insert_with(|| LiveEntry {
            endpoints: Vec::new(),
            occupancy: None,
            performer: None,
            presence_card_id: input.presence_card_id.clone(),
            streams: HashSet::new(),
            lease_until: None,
            last_end: None,
        });
        entry.endpoints = input.endpoints;
        entry.occupancy = input.occupancy;
        entry.performer = input.performer;
        entry.presence_card_id = input.presence_card_id;
        match session {
            Session::Lease => entry.lease_until = Some(now + cfg.lease),
            Session::Stream(s) => {
                entry.streams.insert(s);
            }
        }
        let liveness = entry
            .liveness_at(now, cfg.grace)
            .unwrap_or(Liveness::Connected);
        let snap = FieldLiveSnapshot {
            liveness,
            endpoints: entry.endpoints.clone(),
            occupancy: entry.occupancy,
            performer: entry.performer.clone(),
            presence_card_id: entry.presence_card_id.clone(),
        };
        (old_card_id, snap)
    }

    pub fn get(&self, field_id: &str, grace: Duration) -> Option<FieldLiveSnapshot> {
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, e| e.liveness_at(now, grace).is_some());
        let entry = map.get(field_id)?;
        let liveness = entry.liveness_at(now, grace)?;
        Some(FieldLiveSnapshot {
            liveness,
            endpoints: entry.endpoints.clone(),
            occupancy: entry.occupancy,
            performer: entry.performer.clone(),
            presence_card_id: entry.presence_card_id.clone(),
        })
    }

    pub fn rebind_card_id(
        &self,
        field_id: &str,
        new_card_id: &str,
        grace: Duration,
    ) -> Option<String> {
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, e| e.liveness_at(now, grace).is_some());
        let entry = map.get_mut(field_id)?;
        let prev = std::mem::replace(&mut entry.presence_card_id, new_card_id.to_string());
        Some(prev)
    }

    pub fn remove(&self, field_id: &str) -> Option<String> {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.remove(field_id).map(|e| e.presence_card_id)
    }

    pub fn remove_by_performer(&self, usr_id: &str) -> Vec<String> {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let mut removed_cards = Vec::new();
        map.retain(|_, e| {
            if e.performer.as_deref() == Some(usr_id) {
                removed_cards.push(e.presence_card_id.clone());
                false
            } else {
                true
            }
        });
        removed_cards
    }

    pub(crate) fn end_session(&self, session: SessionId, now: Instant, grace: Duration) {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        for entry in map.values_mut() {
            if entry.streams.remove(&session) && entry.streams.is_empty() {
                entry.last_end = Some(now);
            }
        }
        map.retain(|_, e| e.liveness_at(now, grace).is_some());
    }
}

// ───────────────────────── Ed25519 Join Token Signer ─────────────────────────

pub struct FieldSigner {
    kid: String,
    pair: Ed25519KeyPair,
}

#[derive(Debug, Clone, Serialize)]
pub struct PersonaClaim {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone)]
pub struct JoinTokenInput {
    pub issuer: String,
    pub sub: String,
    pub field: String,
    pub field_id: String,
    pub role: JoinRole,
    pub handle: Option<String>,
    pub persona: Option<PersonaClaim>,
    pub now_unix: i64,
    pub ttl_secs: i64,
}

impl FieldSigner {
    pub fn from_seed(kid: String, seed: [u8; 32]) -> anyhow::Result<Self> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed)
            .map_err(|_| anyhow::anyhow!("failed to construct Ed25519KeyPair from seed"))?;
        Ok(Self { kid, pair })
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    pub fn jwks_value(&self) -> Value {
        json!({
            "keys": [{
                "kty": "OKP",
                "crv": "Ed25519",
                "x": URL_SAFE_NO_PAD.encode(self.pair.public_key().as_ref()),
                "kid": self.kid,
                "use": "sig",
                "alg": "EdDSA",
            }]
        })
    }

    pub fn issue_join_token(&self, input: &JoinTokenInput) -> (String, i64) {
        let exp = input.now_unix.saturating_add(input.ttl_secs);
        let header = json!({
            "alg": "EdDSA",
            "typ": "JWT",
            "kid": self.kid,
        });
        let mut claims = json!({
            "iss": input.issuer,
            "aud": JOIN_TOKEN_AUDIENCE,
            "sub": input.sub,
            "nbf": input.now_unix,
            "exp": exp,
            "field": input.field,
            "field_id": input.field_id,
            "role": input.role.as_str(),
            "handle": input.handle,
        });
        if let Some(persona) = &input.persona {
            claims["persona"] = json!(persona);
        }
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let sig = self.pair.sign(signed.as_bytes());
        (
            format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())),
            exp,
        )
    }
}

pub fn extract_persona_claim(persona_json: Option<&Value>) -> Option<PersonaClaim> {
    let p = persona_json?;
    let display_name = p
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let color = p
        .get("style")
        .and_then(|s| s.get("accent"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if display_name.is_none() && color.is_none() {
        return None;
    }
    Some(PersonaClaim {
        display_name,
        color,
    })
}

fn new_guest_subject() -> String {
    let mut bytes = [0u8; 8];
    rand::rng().fill_bytes(&mut bytes);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("guest:{hex}")
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

// ───────────────────────── Shared Operations (HTTP & Unison) ─────────────────────────

pub mod ops {
    use super::*;

    pub const DEFAULT_ISSUER: &str = "https://hub.chronista.club";

    /// `join_token` の `iss` クレームに載せる Hub の正規 URL を解決する（IdP の `CREO_ID_ISSUER` とは混同しない）。
    pub fn resolve_hub_issuer(settings: Option<&crate::config::SettingsConfig>) -> String {
        if let Some(s) = settings
            && !s.public_url.trim().is_empty()
        {
            return s.public_url.trim().trim_end_matches('/').to_string();
        }
        std::env::var("HUB_PUBLIC_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_ISSUER.to_string())
    }

    pub struct ResolvedField {
        pub row: FieldRow,
        pub owner: UserEntry,
        pub owner_handle: String,
    }

    impl ResolvedField {
        pub fn canonical_address(&self) -> String {
            format!("@{}~{}", self.owner_handle, self.row.slug)
        }

        pub fn field_owner(&self) -> FieldOwner {
            FieldOwner::from_user(&self.owner)
        }
    }

    async fn fresh_caller(
        storage: &Storage,
        caller: &Caller,
        _verified_machines: &BTreeSet<String>,
    ) -> anyhow::Result<Caller> {
        if caller.is_guest() {
            return Ok(caller.clone());
        }
        let memberships = storage
            .orgs_of(&caller.usr_id)
            .await?
            .into_iter()
            .map(|(org, role)| (org.usr_id, role))
            .collect();
        let rooms = storage.room_groups(&caller.usr_id).await?;
        let blocked_users = storage.blocked_peer_ids(&caller.usr_id).await?;
        Ok(Caller {
            usr_id: caller.usr_id.clone(),
            sub: caller.sub.clone(),
            memberships,
            rooms,
            blocked_users,
            handle: caller.handle.clone(),
            display_name: caller.display_name.clone(),
        })
    }

    async fn fresh_optional_caller(
        storage: &Storage,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
    ) -> anyhow::Result<Option<Caller>> {
        match caller {
            None => Ok(None),
            Some(c) => Ok(Some(fresh_caller(storage, c, verified_machines).await?)),
        }
    }

    fn org_role_for<'a>(caller: &'a Caller, owner_usr_id: &str) -> Option<&'a str> {
        caller
            .memberships
            .iter()
            .find(|(org, _)| org == owner_usr_id)
            .map(|(_, role)| role.as_str())
    }

    fn build_viewer<'a>(
        caller: Option<&'a Caller>,
        owner_usr_id: &str,
        verified_machines: &'a BTreeSet<String>,
        member_groups: &'a BTreeSet<String>,
    ) -> FieldViewer<'a> {
        match caller {
            None => FieldViewer::Anonymous,
            Some(c) if c.is_guest() => FieldViewer::Anonymous,
            Some(c) => FieldViewer::Authenticated {
                usr_id: &c.usr_id,
                org_role: org_role_for(c, owner_usr_id),
                verified_machines,
                member_groups,
                member_rooms: &c.rooms,
            },
        }
    }

    fn member_groups_for(caller: Option<&Caller>) -> BTreeSet<String> {
        match caller {
            None => BTreeSet::new(),
            Some(c) => c
                .memberships
                .iter()
                .map(|(org, _)| org.clone())
                .chain(c.rooms.iter().cloned())
                .collect(),
        }
    }

    /// `PresenceHub` に投影するための実効的な `(Visibility, Audience)` を導出する。
    /// 団体名義のオーナー側アクセスは `org_active:<org_usr_id>` を使うことで、`spec 01` の通常団体グループ共有
    /// （`guest` ロールを含む）を壊さずに、団体 Field の閲覧を active メンバー（`owner` / `admin` / `member`）のみに絞る。
    pub fn effective_presence_policy(resolved: &ResolvedField) -> (Visibility, Audience) {
        match resolved.row.visibility {
            Visibility::Public => (Visibility::Public, Audience::default()),
            Visibility::Private => {
                if resolved.owner.is_organization() {
                    let mut aud = Audience::default();
                    aud.groups
                        .push(crate::presence::org_active_group_id(&resolved.owner.usr_id));
                    (Visibility::Shared, aud)
                } else {
                    (Visibility::Private, Audience::default())
                }
            }
            Visibility::Shared => {
                let mut aud = resolved.row.audience.clone().unwrap_or_default();
                for p in &resolved.row.performer_users {
                    if !aud.users.contains(p) {
                        aud.users.push(p.clone());
                    }
                }
                if let Some(rid) = &resolved.row.room_id
                    && !aud.groups.contains(rid)
                {
                    aud.groups.push(rid.clone());
                }
                if resolved.owner.is_organization() {
                    let active_grp = crate::presence::org_active_group_id(&resolved.owner.usr_id);
                    if !aud.groups.contains(&active_grp) {
                        aud.groups.push(active_grp);
                    }
                }
                (Visibility::Shared, aud)
            }
        }
    }

    pub fn field_json(
        resolved: &ResolvedField,
        hub: &PresenceHub,
        include_owner_details: bool,
    ) -> Value {
        let live = hub
            .fields_live()
            .get(&resolved.row.field_id, hub.config().grace);
        let (liveness_str, grace_until, occupancy, performer) = match live {
            None => ("offline", Value::Null, Value::Null, Value::Null),
            Some(snap) => {
                let (lv, gu) = match snap.liveness {
                    Liveness::Connected => ("connected", Value::Null),
                    Liveness::Grace { until } => ("grace", json!(hub.instant_to_ms(until))),
                };
                (lv, gu, json!(snap.occupancy), json!(snap.performer))
            }
        };
        let mut out = json!({
            "fieldId": resolved.row.field_id,
            "ownerUser": resolved.row.owner_user,
            "ownerHandle": resolved.owner_handle,
            "slug": resolved.row.slug,
            "canonicalAddress": resolved.canonical_address(),
            "title": resolved.row.title,
            "description": resolved.row.description,
            "visibility": resolved.row.visibility,
            "roomId": resolved.row.room_id,
            "liveness": liveness_str,
            "graceUntil": grace_until,
            "occupancy": occupancy,
            "performer": performer,
            "createdBy": resolved.row.created_by,
            "createdAt": resolved.row.created_at,
            "updatedAt": resolved.row.updated_at,
        });
        if include_owner_details {
            out["audience"] = json!(resolved.row.audience.clone().unwrap_or_default());
            out["performerUsers"] = json!(resolved.row.performer_users);
        }
        out
    }

    pub async fn resolve_target(
        storage: &Storage,
        field_ref: Option<&str>,
        handle_opt: Option<&str>,
        slug_opt: Option<&str>,
    ) -> anyhow::Result<ResolvedField> {
        let row = if let Some(raw) = field_ref.map(str::trim).filter(|s| !s.is_empty()) {
            let norm = normalize_field_tilde(raw);
            if norm.starts_with("fld_") {
                storage
                    .get_field_by_id(&norm)
                    .await?
                    .ok_or(RoomFault::NotFound)?
            } else if let Some((handle, slug)) = parse_field_address(&norm) {
                let owner = storage
                    .resolve_publisher_handle(&handle)
                    .await?
                    .ok_or(RoomFault::NotFound)?;
                storage
                    .get_field_by_owner_slug(&owner.usr_id, &slug)
                    .await?
                    .ok_or(RoomFault::NotFound)?
            } else {
                return Err(RoomFault::BadRequest.into());
            }
        } else if let (Some(h), Some(s)) = (handle_opt, slug_opt) {
            let owner = storage
                .resolve_publisher_handle(h)
                .await?
                .ok_or(RoomFault::NotFound)?;
            let slug = canonical_room_slug(s).ok_or(RoomFault::BadRequest)?;
            storage
                .get_field_by_owner_slug(&owner.usr_id, &slug)
                .await?
                .ok_or(RoomFault::NotFound)?
        } else {
            return Err(RoomFault::BadRequest.into());
        };

        let owner = storage
            .get_user_by_id(&row.owner_user)
            .await?
            .ok_or(RoomFault::NotFound)?;
        let owner_handle = owner.handle.clone().ok_or(RoomFault::NotFound)?;
        Ok(ResolvedField {
            row,
            owner,
            owner_handle,
        })
    }

    pub async fn create_field(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        verified_machines: &BTreeSet<String>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "handle"
                    | "slug"
                    | "title"
                    | "description"
                    | "visibility"
                    | "audience"
                    | "room_id"
                    | "performer_users"
            ) {
                return Err(RoomFault::BadRequest.into());
            }
        }
        let _gate = hub.fields_live().lock_lifecycle().await;
        let (owner, refreshed_caller) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_caller(storage, caller, verified_machines).await?;
            let o = match obj.get("handle").and_then(Value::as_str) {
                None => storage
                    .get_user_by_id(&c.usr_id)
                    .await?
                    .filter(|u| u.handle.is_some())
                    .ok_or(RoomFault::Forbidden)?,
                Some(h) if h.trim().is_empty() => storage
                    .get_user_by_id(&c.usr_id)
                    .await?
                    .filter(|u| u.handle.is_some())
                    .ok_or(RoomFault::Forbidden)?,
                Some(h) => storage
                    .resolve_publisher_handle(h)
                    .await?
                    .ok_or(RoomFault::NotFound)?,
            };
            if hub.membership_version() == mem_ver {
                break (o, c);
            }
        };
        let caller = &refreshed_caller;
        let owner_handle = owner.handle.clone().ok_or(RoomFault::Forbidden)?;
        let field_owner = FieldOwner::from_user(&owner);
        let groups = member_groups_for(Some(caller));
        let viewer = build_viewer(Some(caller), &owner.usr_id, verified_machines, &groups);
        if !can_manage_field(&field_owner, &viewer) {
            return Err(RoomFault::Forbidden.into());
        }

        let explicit_slug: Option<String> = match obj.get("slug") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => {
                Some(super::normalize_explicit_field_slug(s).ok_or(RoomFault::BadRequest)?)
            }
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .ok_or(RoomFault::BadRequest)?;
        crate::storage::validate_field_title(title)?;
        let description = match obj.get("description") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };
        let visibility = parse_field_visibility(obj.get("visibility"))?;
        let raw_aud: Option<Audience> = match obj.get("audience") {
            None | Some(Value::Null) => None,
            Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| RoomFault::BadRequest)?),
        };
        let presence_viewer = caller.viewer(verified_machines.clone());
        let audience =
            match resolve_audience(storage, visibility, raw_aud, Some(&presence_viewer)).await? {
                Ok(a) => Some(a),
                Err(crate::presence::PresenceError::Forbidden(_)) => {
                    return Err(RoomFault::Forbidden.into());
                }
                Err(crate::presence::PresenceError::BadRequest(_)) => {
                    return Err(RoomFault::BadRequest.into());
                }
            };
        let room_id = match obj.get("room_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(Value::String(_)) => None,
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };
        let raw_performers: Vec<String> = match obj.get("performer_users") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => serde_json::from_value(v.clone()).map_err(|_| RoomFault::BadRequest)?,
        };
        let performer_users = storage
            .resolve_performer_users(&raw_performers, &caller.usr_id)
            .await?;

        let row = match explicit_slug {
            Some(slug) => {
                storage
                    .create_field(NewField {
                        owner_user: owner.usr_id.clone(),
                        slug,
                        title: title.to_string(),
                        description,
                        visibility,
                        audience,
                        room_id,
                        performer_users,
                        created_by: caller.usr_id.clone(),
                    })
                    .await?
            }
            None => {
                let public_base = (visibility == Visibility::Public)
                    .then(|| super::slugify_field_title(title))
                    .flatten();
                let mut last_err: Option<anyhow::Error> = None;
                let mut created_row = None;
                for attempt in 0..8usize {
                    let candidate = match (&public_base, attempt) {
                        (Some(base), 0) => base.clone(),
                        (Some(base), 1..=6) => format!("{base}-{}", super::random_base36(4)),
                        _ => super::random_field_slug(),
                    };
                    match storage
                        .create_field(NewField {
                            owner_user: owner.usr_id.clone(),
                            slug: candidate,
                            title: title.to_string(),
                            description: description.clone(),
                            visibility,
                            audience: audience.clone(),
                            room_id: room_id.clone(),
                            performer_users: performer_users.clone(),
                            created_by: caller.usr_id.clone(),
                        })
                        .await
                    {
                        Ok(r) => {
                            created_row = Some(r);
                            break;
                        }
                        Err(e)
                            if matches!(
                                e.downcast_ref::<RoomFault>(),
                                Some(RoomFault::Conflict)
                            ) =>
                        {
                            last_err = Some(e);
                        }
                        Err(e) => return Err(e),
                    }
                }
                match created_row {
                    Some(r) => r,
                    None => return Err(last_err.unwrap_or_else(|| RoomFault::Conflict.into())),
                }
            }
        };

        let resolved = ResolvedField {
            row,
            owner,
            owner_handle,
        };
        hub.bump_memberships();
        Ok(field_json(&resolved, hub, true))
    }

    pub async fn update_field(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        verified_machines: &BTreeSet<String>,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "field"
                    | "field_id"
                    | "handle"
                    | "slug"
                    | "new_slug"
                    | "title"
                    | "description"
                    | "visibility"
                    | "audience"
                    | "room_id"
                    | "performer_users"
            ) {
                return Err(RoomFault::BadRequest.into());
            }
        }
        let _gate = hub.fields_live().lock_lifecycle().await;
        let target_str = field_target.or_else(|| {
            obj.get("field")
                .or_else(|| obj.get("field_id"))
                .and_then(Value::as_str)
        });
        let (resolved, refreshed_caller) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_caller(storage, caller, verified_machines).await?;
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                if target_str.is_none() {
                    obj.get("slug").and_then(Value::as_str)
                } else {
                    None
                },
            )
            .await?;
            if hub.membership_version() == mem_ver {
                break (r, c);
            }
        };
        let caller = &refreshed_caller;

        let groups = member_groups_for(Some(caller));
        let viewer = build_viewer(
            Some(caller),
            &resolved.owner.usr_id,
            verified_machines,
            &groups,
        );
        let cur_aud = resolved.row.audience.clone().unwrap_or_default();
        let policy = FieldAuthzPolicy {
            owner: resolved.field_owner(),
            visibility: resolved.row.visibility,
            audience: &cur_aud,
            linked_room: resolved.row.room_id.as_deref(),
            performer_users: &resolved.row.performer_users,
        };
        if !can_access_field(&policy, &viewer) {
            return Err(RoomFault::NotFound.into());
        }
        if !can_manage_field(&resolved.field_owner(), &viewer) {
            return Err(RoomFault::Forbidden.into());
        }

        let mut patch = FieldPatch::default();
        if let Some(ns) = obj.get("new_slug").or_else(|| {
            if target_str.is_some() {
                obj.get("slug")
            } else {
                None
            }
        }) {
            let s = ns.as_str().ok_or(RoomFault::BadRequest)?;
            patch.slug = Some(s.to_string());
        }
        if let Some(t) = obj.get("title") {
            patch.title = Some(t.as_str().ok_or(RoomFault::BadRequest)?.to_string());
        }
        if let Some(d) = obj.get("description") {
            patch.description = match d {
                Value::Null => Some(None),
                Value::String(s) => Some(Some(s.clone())),
                _ => return Err(RoomFault::BadRequest.into()),
            };
        }
        if let Some(v) = obj.get("visibility") {
            if v.is_null() {
                return Err(RoomFault::BadRequest.into());
            }
            patch.visibility = Some(parse_field_visibility(Some(v))?);
        }
        let effective_vis = patch.visibility.unwrap_or(resolved.row.visibility);
        if let Some(a) = obj.get("audience") {
            match a {
                Value::Null => patch.audience = Some(None),
                other => {
                    let raw: Audience =
                        serde_json::from_value(other.clone()).map_err(|_| RoomFault::BadRequest)?;
                    let presence_viewer = caller.viewer(verified_machines.clone());
                    let resolved_aud = match resolve_audience(
                        storage,
                        effective_vis,
                        Some(raw),
                        Some(&presence_viewer),
                    )
                    .await?
                    {
                        Ok(aud) => aud,
                        Err(crate::presence::PresenceError::Forbidden(_)) => {
                            return Err(RoomFault::Forbidden.into());
                        }
                        Err(crate::presence::PresenceError::BadRequest(_)) => {
                            return Err(RoomFault::BadRequest.into());
                        }
                    };
                    patch.audience = Some(Some(resolved_aud));
                }
            }
        }
        if let Some(r) = obj.get("room_id") {
            patch.room_id = match r {
                Value::Null => Some(None),
                Value::String(s) if s.trim().is_empty() => Some(None),
                Value::String(s) => Some(Some(s.trim().to_string())),
                _ => return Err(RoomFault::BadRequest.into()),
            };
        }
        if let Some(p) = obj.get("performer_users") {
            let raw: Vec<String> =
                serde_json::from_value(p.clone()).map_err(|_| RoomFault::BadRequest)?;
            patch.performer_users = Some(
                storage
                    .resolve_performer_users(&raw, &caller.usr_id)
                    .await?,
            );
        }

        let updated_row = storage.update_field(&resolved.row.field_id, patch).await?;
        let updated = ResolvedField {
            row: updated_row,
            owner: resolved.owner,
            owner_handle: resolved.owner_handle,
        };

        // LIVE 点灯中または grace 中なら、grace 残り時間を変えずに PresenceHub のポリシーとサマリーを即時更新
        let new_card_id = updated.canonical_address();
        if let Some(old_card_id) = hub.fields_live().rebind_card_id(
            &updated.row.field_id,
            &new_card_id,
            hub.config().grace,
        ) && let Some(snap) = hub
            .fields_live()
            .get(&updated.row.field_id, hub.config().grace)
        {
            let (p_vis, p_aud) = effective_presence_policy(&updated);
            let summary = PresenceSummary::ClubField(ClubFieldSummary {
                title: Some(updated.row.title.clone()),
                occupancy: snap.occupancy,
                performer: snap.performer,
                endpoint: None,
            });
            hub.rebind_existing_card(
                PresenceKind::ClubField,
                &old_card_id,
                &new_card_id,
                p_vis,
                p_aud,
                summary,
            );
        }
        hub.bump_memberships();
        Ok(field_json(&updated, hub, true))
    }

    pub async fn delete_field(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        verified_machines: &BTreeSet<String>,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        let _gate = hub.fields_live().lock_lifecycle().await;
        let target_str = field_target.or_else(|| {
            obj.get("field")
                .or_else(|| obj.get("field_id"))
                .and_then(Value::as_str)
        });
        let (resolved, refreshed_caller) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_caller(storage, caller, verified_machines).await?;
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                obj.get("slug").and_then(Value::as_str),
            )
            .await?;
            if hub.membership_version() == mem_ver {
                break (r, c);
            }
        };
        let caller = &refreshed_caller;
        let groups = member_groups_for(Some(caller));
        let viewer = build_viewer(
            Some(caller),
            &resolved.owner.usr_id,
            verified_machines,
            &groups,
        );
        let cur_aud = resolved.row.audience.clone().unwrap_or_default();
        let policy = FieldAuthzPolicy {
            owner: resolved.field_owner(),
            visibility: resolved.row.visibility,
            audience: &cur_aud,
            linked_room: resolved.row.room_id.as_deref(),
            performer_users: &resolved.row.performer_users,
        };
        if !can_access_field(&policy, &viewer) {
            return Err(RoomFault::NotFound.into());
        }
        if !can_manage_field(&resolved.field_owner(), &viewer) {
            return Err(RoomFault::Forbidden.into());
        }

        let removed = storage.delete_field(&resolved.row.field_id).await?;
        if let Some(card_id) = hub.fields_live().remove(&resolved.row.field_id) {
            hub.remove(PresenceKind::ClubField, &card_id);
        } else {
            hub.remove(PresenceKind::ClubField, &resolved.canonical_address());
        }
        hub.bump_memberships();
        Ok(json!({
            "fieldId": resolved.row.field_id,
            "deleted": removed,
        }))
    }

    pub async fn get_field(
        storage: &Storage,
        hub: &PresenceHub,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        let _gate = hub.fields_live().read_lifecycle().await;
        let (resolved, refreshed_caller) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_optional_caller(storage, caller, verified_machines).await?;
            let target_str = field_target.or_else(|| {
                obj.get("field")
                    .or_else(|| obj.get("field_id"))
                    .and_then(Value::as_str)
            });
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                obj.get("slug").and_then(Value::as_str),
            )
            .await?;
            if hub.membership_version() == mem_ver {
                break (r, c);
            }
        };
        let caller = refreshed_caller.as_ref();
        let groups = member_groups_for(caller);
        let viewer = build_viewer(caller, &resolved.owner.usr_id, verified_machines, &groups);
        let aud = resolved.row.audience.clone().unwrap_or_default();
        let policy = FieldAuthzPolicy {
            owner: resolved.field_owner(),
            visibility: resolved.row.visibility,
            audience: &aud,
            linked_room: resolved.row.room_id.as_deref(),
            performer_users: &resolved.row.performer_users,
        };
        if !can_access_field(&policy, &viewer) {
            return Err(RoomFault::NotFound.into());
        }
        let is_manager = can_manage_field(&resolved.field_owner(), &viewer);
        Ok(field_json(&resolved, hub, is_manager))
    }

    pub async fn list_fields(
        storage: &Storage,
        hub: &PresenceHub,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
        handle_filter: Option<&str>,
    ) -> anyhow::Result<Value> {
        let _gate = hub.fields_live().read_lifecycle().await;
        let (rows, refreshed_caller, mut owner_cache) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_optional_caller(storage, caller, verified_machines).await?;
            let rs = match handle_filter.map(str::trim).filter(|s| !s.is_empty()) {
                Some(h) => {
                    let owner = storage
                        .resolve_publisher_handle(h)
                        .await?
                        .ok_or(RoomFault::NotFound)?;
                    storage.list_fields_of_owner(&owner.usr_id).await?
                }
                None => storage.list_all_fields().await?,
            };
            let mut cache: HashMap<String, Option<UserEntry>> = HashMap::new();
            for row in &rs {
                if !cache.contains_key(&row.owner_user) {
                    let fetched = storage.get_user_by_id(&row.owner_user).await?;
                    cache.insert(row.owner_user.clone(), fetched);
                }
            }
            if hub.membership_version() == mem_ver {
                break (rs, c, cache);
            }
        };
        let caller = refreshed_caller.as_ref();
        let groups = member_groups_for(caller);
        let mut fields = Vec::new();

        for row in rows {
            let owner_opt = owner_cache.get_mut(&row.owner_user).and_then(|o| o.clone());
            let Some(owner) = owner_opt else { continue };
            let Some(owner_handle) = owner.handle.clone() else {
                continue;
            };
            let resolved = ResolvedField {
                row,
                owner,
                owner_handle,
            };
            let viewer = build_viewer(caller, &resolved.owner.usr_id, verified_machines, &groups);
            let aud = resolved.row.audience.clone().unwrap_or_default();
            let policy = FieldAuthzPolicy {
                owner: resolved.field_owner(),
                visibility: resolved.row.visibility,
                audience: &aud,
                linked_room: resolved.row.room_id.as_deref(),
                performer_users: &resolved.row.performer_users,
            };
            if can_access_field(&policy, &viewer) {
                let is_manager = can_manage_field(&resolved.field_owner(), &viewer);
                fields.push(field_json(&resolved, hub, is_manager));
            }
        }

        Ok(json!({ "fields": fields }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn open_session(
        storage: &Storage,
        hub: &PresenceHub,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
        app_scopes: Option<&[String]>,
        product_token_hash: Option<&str>,
        session: Session,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "field" | "field_id" | "handle" | "slug" | "endpoints" | "occupancy" | "performer"
            ) {
                return Err(RoomFault::BadRequest.into());
            }
        }
        let endpoints = FieldEndpoint::parse_list(obj.get("endpoints"))?;
        let occupancy = match obj.get("occupancy") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(RoomFault::BadRequest)?,
            ),
        };
        let performer = match obj.get("performer") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.chars().count() > 256 || t.chars().any(char::is_control) {
                    return Err(RoomFault::BadRequest.into());
                }
                (!t.is_empty()).then(|| t.to_string())
            }
            Some(_) => return Err(RoomFault::BadRequest.into()),
        };

        let _gate = hub.fields_live().lock_lifecycle().await;
        let target_str = field_target.or_else(|| {
            obj.get("field")
                .or_else(|| obj.get("field_id"))
                .and_then(Value::as_str)
        });
        let (resolved, refreshed_caller, live_scopes) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_optional_caller(storage, caller, verified_machines).await?;
            let ls = if let Some(hash) = product_token_hash {
                match crate::product_token::ProductTokenStore::new(storage.db().clone())
                    .verify_hash(hash)
                    .await?
                {
                    Some(Principal::App { scopes, .. }) => Some(scopes),
                    _ => anyhow::bail!("authentication required"),
                }
            } else {
                app_scopes.map(|s| s.to_vec())
            };
            // 案 B: 未登録の Field は自動作成せず RoomFault::NotFound を返す
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                obj.get("slug").and_then(Value::as_str),
            )
            .await?;
            if hub.membership_version() == mem_ver {
                break (r, c, ls);
            }
        };
        let caller = refreshed_caller.as_ref();
        let app_scopes = live_scopes.as_deref();

        let groups = member_groups_for(caller);
        let viewer = build_viewer(caller, &resolved.owner.usr_id, verified_machines, &groups);
        let cur_aud = resolved.row.audience.clone().unwrap_or_default();
        let policy = FieldAuthzPolicy {
            owner: resolved.field_owner(),
            visibility: resolved.row.visibility,
            audience: &cur_aud,
            linked_room: resolved.row.room_id.as_deref(),
            performer_users: &resolved.row.performer_users,
        };
        let host_actor = match (caller, app_scopes) {
            (Some(c), _) if !c.is_guest() => HostActor::Human {
                usr_id: &c.usr_id,
                org_role: org_role_for(c, &resolved.owner.usr_id),
            },
            (_, Some(scopes)) => HostActor::HostToken { scopes },
            _ => HostActor::Anonymous,
        };
        if !can_host_field(
            &resolved.field_owner(),
            &resolved.owner_handle,
            &resolved.row.slug,
            &host_actor,
        ) {
            if !can_access_field(&policy, &viewer) {
                return Err(RoomFault::NotFound.into());
            }
            return Err(RoomFault::Forbidden.into());
        }

        let card_id = resolved.canonical_address();
        let cfg = hub.config();
        let (old_card_id, snap) = hub.fields_live().upsert(
            FieldLiveUpsert {
                field_id: resolved.row.field_id.clone(),
                presence_card_id: card_id.clone(),
                endpoints,
                occupancy,
                performer: performer.clone(),
            },
            session,
            cfg,
        );
        let (p_vis, p_aud) = effective_presence_policy(&resolved);
        let summary = PresenceSummary::ClubField(ClubFieldSummary {
            title: Some(resolved.row.title.clone()),
            occupancy: snap.occupancy,
            performer: snap.performer,
            endpoint: None,
        });
        if let Some(old_id) = old_card_id {
            hub.rebind_existing_card(
                PresenceKind::ClubField,
                &old_id,
                &card_id,
                p_vis,
                p_aud.clone(),
                summary.clone(),
            );
        }
        hub.upsert_authoritative(
            PresenceUpsert {
                kind: PresenceKind::ClubField,
                id: card_id,
                owner: resolved.row.owner_user.clone(),
                visibility: p_vis,
                audience: p_aud,
                summary,
                handle: None,
                display_name: None,
            },
            session,
        );
        let is_manager = can_manage_field(&resolved.field_owner(), &viewer);
        Ok(field_json(&resolved, hub, is_manager))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn close_session(
        storage: &Storage,
        hub: &PresenceHub,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
        app_scopes: Option<&[String]>,
        product_token_hash: Option<&str>,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        let _gate = hub.fields_live().lock_lifecycle().await;
        let target_str = field_target.or_else(|| {
            obj.get("field")
                .or_else(|| obj.get("field_id"))
                .and_then(Value::as_str)
        });
        let (resolved, refreshed_caller, live_scopes) = loop {
            let mem_ver = hub.membership_version();
            let c = fresh_optional_caller(storage, caller, verified_machines).await?;
            let ls = if let Some(hash) = product_token_hash {
                match crate::product_token::ProductTokenStore::new(storage.db().clone())
                    .verify_hash(hash)
                    .await?
                {
                    Some(Principal::App { scopes, .. }) => Some(scopes),
                    _ => anyhow::bail!("authentication required"),
                }
            } else {
                app_scopes.map(|s| s.to_vec())
            };
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                obj.get("slug").and_then(Value::as_str),
            )
            .await?;
            if hub.membership_version() == mem_ver {
                break (r, c, ls);
            }
        };
        let caller = refreshed_caller.as_ref();
        let app_scopes = live_scopes.as_deref();

        let groups = member_groups_for(caller);
        let viewer = build_viewer(caller, &resolved.owner.usr_id, verified_machines, &groups);
        let cur_aud = resolved.row.audience.clone().unwrap_or_default();
        let policy = FieldAuthzPolicy {
            owner: resolved.field_owner(),
            visibility: resolved.row.visibility,
            audience: &cur_aud,
            linked_room: resolved.row.room_id.as_deref(),
            performer_users: &resolved.row.performer_users,
        };
        let host_actor = match (caller, app_scopes) {
            (Some(c), _) if !c.is_guest() => HostActor::Human {
                usr_id: &c.usr_id,
                org_role: org_role_for(c, &resolved.owner.usr_id),
            },
            (_, Some(scopes)) => HostActor::HostToken { scopes },
            _ => HostActor::Anonymous,
        };
        if !can_host_field(
            &resolved.field_owner(),
            &resolved.owner_handle,
            &resolved.row.slug,
            &host_actor,
        ) {
            if !can_access_field(&policy, &viewer) {
                return Err(RoomFault::NotFound.into());
            }
            return Err(RoomFault::Forbidden.into());
        }

        let closed = if let Some(card_id) = hub.fields_live().remove(&resolved.row.field_id) {
            hub.remove(PresenceKind::ClubField, &card_id);
            true
        } else {
            hub.remove(PresenceKind::ClubField, &resolved.canonical_address())
        };
        Ok(json!({
            "fieldId": resolved.row.field_id,
            "canonicalAddress": resolved.canonical_address(),
            "closed": closed,
        }))
    }

    pub async fn join_field(
        storage: &Storage,
        hub: &PresenceHub,
        issuer: &str,
        caller: Option<&Caller>,
        verified_machines: &BTreeSet<String>,
        field_target: Option<&str>,
        obj: &Map<String, Value>,
    ) -> anyhow::Result<Value> {
        for k in obj.keys() {
            if !matches!(k.as_str(), "field" | "field_id" | "handle" | "slug") {
                return Err(RoomFault::BadRequest.into());
            }
        }
        let _gate = hub.fields_live().read_lifecycle().await;
        let (resolved, refreshed_caller, live, role) = loop {
            let mem_ver = hub.membership_version();
            let refreshed = fresh_optional_caller(storage, caller, verified_machines).await?;
            let c = refreshed.as_ref();
            let target_str = field_target.or_else(|| {
                obj.get("field")
                    .or_else(|| obj.get("field_id"))
                    .and_then(Value::as_str)
            });
            let r = resolve_target(
                storage,
                target_str,
                obj.get("handle").and_then(Value::as_str),
                obj.get("slug").and_then(Value::as_str),
            )
            .await?;

            let groups = member_groups_for(c);
            let viewer = build_viewer(c, &r.owner.usr_id, verified_machines, &groups);
            let aud = r.row.audience.clone().unwrap_or_default();
            let policy = FieldAuthzPolicy {
                owner: r.field_owner(),
                visibility: r.row.visibility,
                audience: &aud,
                linked_room: r.row.room_id.as_deref(),
                performer_users: &r.row.performer_users,
            };
            let lv = hub.fields_live().get(&r.row.field_id, hub.config().grace);
            if hub.membership_version() != mem_ver {
                continue;
            }
            let role = match admit_join(&policy, lv.is_some(), &viewer) {
                Ok(role) => role,
                Err(FieldJoinDeny::NotFound) => return Err(RoomFault::NotFound.into()),
                Err(FieldJoinDeny::NotLive) => return Err(FieldFault::NotLive.into()),
            };
            break (r, refreshed, lv.expect("checked lv.is_some()"), role);
        };
        let caller = refreshed_caller.as_ref();

        let (sub, caller_handle, persona) = match caller {
            Some(c) if !c.is_guest() => {
                let me = storage.get_user_by_id(&c.usr_id).await?;
                let handle = me.and_then(|u| u.handle);
                let persona_val = storage.get_persona(&c.usr_id).await?;
                (
                    c.usr_id.clone(),
                    handle,
                    extract_persona_claim(persona_val.as_ref()),
                )
            }
            _ => (new_guest_subject(), None, None),
        };

        let canonical_addr = resolved.canonical_address();
        let signer = storage.field_signer().await?;
        let (join_token, exp) = signer.issue_join_token(&JoinTokenInput {
            issuer: issuer.to_string(),
            sub,
            field: canonical_addr.clone(),
            field_id: resolved.row.field_id.clone(),
            role,
            handle: caller_handle,
            persona,
            now_unix: unix_now(),
            ttl_secs: JOIN_TOKEN_TTL_SECS,
        });

        Ok(json!({
            "fieldId": resolved.row.field_id,
            "field": canonical_addr,
            "title": resolved.row.title,
            "role": role.as_str(),
            "endpoints": live.endpoints,
            "joinToken": join_token,
            "expiresAt": exp,
        }))
    }

    pub async fn get_jwks(storage: &Storage) -> anyhow::Result<Value> {
        Ok(storage.field_signer().await?.jwks_value())
    }

    fn parse_field_visibility(v: Option<&Value>) -> Result<Visibility, RoomFault> {
        match v {
            None | Some(Value::Null) => Ok(Visibility::Private),
            Some(Value::String(s)) => match s.as_str() {
                "private" => Ok(Visibility::Private),
                "shared" => Ok(Visibility::Shared),
                "public" => Ok(Visibility::Public),
                _ => Err(RoomFault::BadRequest),
            },
            Some(_) => Err(RoomFault::BadRequest),
        }
    }
}

// ───────────────────────── HTTP Router (/.well-known/hub-jwks.json & /v1/fields) ─────────────────────────

#[derive(Clone)]
struct FieldsHttpState {
    app: AppState,
    hub: PresenceHub,
}

enum FieldsApiError {
    Auth(Box<Response>),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for FieldsApiError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

impl From<RoomFault> for FieldsApiError {
    fn from(e: RoomFault) -> Self {
        Self::Other(e.into())
    }
}

impl IntoResponse for FieldsApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Auth(r) => *r,
            Self::Other(e) => {
                if let Some(f) = e.downcast_ref::<RoomFault>() {
                    let status = match f {
                        RoomFault::BadRequest => StatusCode::BAD_REQUEST,
                        RoomFault::Forbidden => StatusCode::FORBIDDEN,
                        RoomFault::NotFound => StatusCode::NOT_FOUND,
                        RoomFault::Conflict => StatusCode::CONFLICT,
                    };
                    return (status, Json(json!({ "error": f.to_string() }))).into_response();
                }
                if let Some(f) = e.downcast_ref::<FieldFault>() {
                    let (status, msg) = match f {
                        FieldFault::Room(r) => (
                            match r {
                                RoomFault::BadRequest => StatusCode::BAD_REQUEST,
                                RoomFault::Forbidden => StatusCode::FORBIDDEN,
                                RoomFault::NotFound => StatusCode::NOT_FOUND,
                                RoomFault::Conflict => StatusCode::CONFLICT,
                            },
                            r.to_string(),
                        ),
                        FieldFault::NotLive => (StatusCode::CONFLICT, f.to_string()),
                        FieldFault::Message(st, m) => (*st, m.clone()),
                    };
                    return (status, Json(json!({ "error": msg }))).into_response();
                }
                AppError::from(e).into_response()
            }
        }
    }
}

type FieldsApiResult = Result<Response, FieldsApiError>;

pub fn router(app: AppState, hub: PresenceHub) -> Router<AppState> {
    Router::new()
        .route("/.well-known/hub-jwks.json", get(http_get_jwks))
        .route("/v1/fields", get(http_list_fields).post(http_create_field))
        .route(
            "/v1/fields/{field}",
            get(http_get_field)
                .patch(http_update_field)
                .delete(http_delete_field),
        )
        .route(
            "/v1/fields/{field}/session",
            put(http_open_session).delete(http_close_session),
        )
        .route("/v1/fields/{field}/join", post(http_join_field))
        .with_state(FieldsHttpState { app, hub })
}

async fn require_caller(
    st: &FieldsHttpState,
    headers: &HeaderMap,
) -> Result<Caller, FieldsApiError> {
    let sub = require_user(&st.app, headers)
        .await
        .map_err(FieldsApiError::Auth)?;
    Ok(resolve_caller(&st.app.storage, &sub).await?)
}

async fn optional_caller(
    st: &FieldsHttpState,
    headers: &HeaderMap,
) -> Result<Option<Caller>, FieldsApiError> {
    let Some(bearer) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return Ok(None);
    };
    match authenticate(
        st.app.verifier.as_ref(),
        None,
        Some(bearer),
        None,
        &[PrincipalKind::User],
        &[],
    )
    .await
    {
        Ok(Principal::User { user_id }) => {
            Ok(Some(resolve_caller(&st.app.storage, &user_id).await?))
        }
        _ => Err(FieldsApiError::Auth(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            )
                .into_response(),
        ))),
    }
}

async fn host_auth(
    st: &FieldsHttpState,
    headers: &HeaderMap,
) -> Result<(Option<Caller>, Option<Vec<String>>, Option<String>), FieldsApiError> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    let app_token = headers.get("x-app-token").and_then(|v| v.to_str().ok());
    match authenticate(
        st.app.verifier.as_ref(),
        Some(&st.app.product_tokens),
        bearer,
        app_token,
        &[PrincipalKind::User, PrincipalKind::App],
        &[],
    )
    .await
    {
        Ok(Principal::User { user_id }) => Ok((
            Some(resolve_caller(&st.app.storage, &user_id).await?),
            None,
            None,
        )),
        Ok(Principal::App { scopes, .. }) => {
            let hash = app_token.and_then(crate::product_token::ProductTokenStore::hash_of);
            Ok((None, Some(scopes), hash))
        }
        Err(crate::auth::AuthError::Unavailable) => {
            Err(FieldsApiError::Auth(Box::new(crate::app::db_unavailable())))
        }
        Err(_) => Err(FieldsApiError::Auth(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            )
                .into_response(),
        ))),
    }
}

async fn http_get_jwks(State(st): State<FieldsHttpState>) -> FieldsApiResult {
    let jwks = ops::get_jwks(&st.app.storage).await?;
    Ok(Json(jwks).into_response())
}

#[derive(Deserialize, Default)]
struct ListFieldsQuery {
    handle: Option<String>,
}

async fn http_list_fields(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Query(q): Query<ListFieldsQuery>,
) -> FieldsApiResult {
    let caller = optional_caller(&st, &headers).await?;
    let empty = BTreeSet::new();
    let v = ops::list_fields(
        &st.app.storage,
        &st.hub,
        caller.as_ref(),
        &empty,
        q.handle.as_deref(),
    )
    .await?;
    Ok(Json(v).into_response())
}

async fn http_create_field(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> FieldsApiResult {
    let caller = require_caller(&st, &headers).await?;
    let obj = body.as_object().ok_or(RoomFault::BadRequest)?;
    let empty = BTreeSet::new();
    let v = ops::create_field(&st.app.storage, &st.hub, &caller, &empty, obj).await?;
    Ok((StatusCode::CREATED, Json(v)).into_response())
}

async fn http_get_field(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
) -> FieldsApiResult {
    let caller = optional_caller(&st, &headers).await?;
    let empty = BTreeSet::new();
    let v = ops::get_field(
        &st.app.storage,
        &st.hub,
        caller.as_ref(),
        &empty,
        Some(&field),
        &Map::new(),
    )
    .await?;
    Ok(Json(v).into_response())
}

async fn http_update_field(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
    Json(body): Json<Value>,
) -> FieldsApiResult {
    let caller = require_caller(&st, &headers).await?;
    let obj = body.as_object().ok_or(RoomFault::BadRequest)?;
    let empty = BTreeSet::new();
    let v = ops::update_field(&st.app.storage, &st.hub, &caller, &empty, Some(&field), obj).await?;
    Ok(Json(v).into_response())
}

async fn http_delete_field(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
) -> FieldsApiResult {
    let caller = require_caller(&st, &headers).await?;
    let empty = BTreeSet::new();
    let v = ops::delete_field(
        &st.app.storage,
        &st.hub,
        &caller,
        &empty,
        Some(&field),
        &Map::new(),
    )
    .await?;
    Ok(Json(v).into_response())
}

async fn http_open_session(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
    Json(body): Json<Value>,
) -> FieldsApiResult {
    let (caller, scopes, tok_hash) = host_auth(&st, &headers).await?;
    let obj = body.as_object().ok_or(RoomFault::BadRequest)?;
    let empty = BTreeSet::new();
    let v = ops::open_session(
        &st.app.storage,
        &st.hub,
        caller.as_ref(),
        &empty,
        scopes.as_deref(),
        tok_hash.as_deref(),
        Session::Lease,
        Some(&field),
        obj,
    )
    .await?;
    Ok(Json(v).into_response())
}

async fn http_close_session(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
) -> FieldsApiResult {
    let (caller, scopes, tok_hash) = host_auth(&st, &headers).await?;
    let empty = BTreeSet::new();
    let v = ops::close_session(
        &st.app.storage,
        &st.hub,
        caller.as_ref(),
        &empty,
        scopes.as_deref(),
        tok_hash.as_deref(),
        Some(&field),
        &Map::new(),
    )
    .await?;
    Ok(Json(v).into_response())
}

async fn http_join_field(
    State(st): State<FieldsHttpState>,
    headers: HeaderMap,
    Path(field): Path<String>,
) -> FieldsApiResult {
    let caller = optional_caller(&st, &headers).await?;
    let empty = BTreeSet::new();
    let issuer = ops::resolve_hub_issuer(st.app.settings.as_ref());
    let v = ops::join_field(
        &st.app.storage,
        &st.hub,
        &issuer,
        caller.as_ref(),
        &empty,
        Some(&field),
        &Map::new(),
    )
    .await?;
    Ok(Json(v).into_response())
}
