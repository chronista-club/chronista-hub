// mem_1ChqHRE7ozQNHJTrHMJsk3 — Chronista Hub 共通クライアント SDK（HTTP/SSE & Unison）。
// mem_1ChrGL9eBVKgCicPsq64Lx — Unison 0.10.0 の account チャネルと rooms 管理 RPC。

mod account;
mod fields;
mod front_door;
mod nodes;
mod rooms;
mod sse;
pub use account::*;
pub use fields::*;
pub use front_door::*;
pub use nodes::*;
pub use rooms::*;

use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use unison::ProtocolClient;
use unison::network::MessageType;
use unison::network::channel::UnisonChannel;

use crate::sse::SseDecoder;

#[derive(Debug)]
pub enum SdkError {
    Http { status: u16, message: String },
    Transport(String),
    Protocol(String),
}

impl std::fmt::Display for SdkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SdkError::Http { status, message } => write!(f, "HTTP {status}: {message}"),
            SdkError::Transport(m) | SdkError::Protocol(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for SdkError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Public,
    Shared,
    Private,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audience {
    #[serde(default)]
    pub users: Vec<String>,
    #[serde(default)]
    pub machines: Vec<String>,
    #[serde(default)]
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceSummary {
    Human(HumanSummary),
    Machine(MachineSummary),
    ClubField(ClubFieldSummary),
}

impl PresenceSummary {
    fn to_value(&self) -> Result<Value, SdkError> {
        let res = match self {
            PresenceSummary::Human(h) => serde_json::to_value(h),
            PresenceSummary::Machine(w) => serde_json::to_value(w),
            PresenceSummary::ClubField(c) => serde_json::to_value(c),
        };
        res.map_err(|e| SdkError::Protocol(format!("serialize summary: {e}")))
    }

    fn from_value(kind: PresenceKind, value: Value) -> Result<Self, SdkError> {
        let parse_err = |e| SdkError::Protocol(format!("invalid {kind:?} summary: {e}"));
        match kind {
            PresenceKind::Human => serde_json::from_value(value)
                .map(PresenceSummary::Human)
                .map_err(parse_err),
            PresenceKind::Machine => serde_json::from_value(value)
                .map(PresenceSummary::Machine)
                .map_err(parse_err),
            PresenceKind::ClubField => serde_json::from_value(value)
                .map(PresenceSummary::ClubField)
                .map_err(parse_err),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Liveness {
    Connected,
    Grace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceCard {
    pub kind: PresenceKind,
    pub id: String,
    pub owner: String,
    pub visibility: Visibility,
    pub audience: Option<Audience>,
    pub summary: PresenceSummary,
    pub liveness: Liveness,
    pub grace_until: Option<i64>,
    pub updated_at: i64,
    /// `Human` の表示用 `@handle`（`@` なし）。未取得、または protocol 0.19.0 より前の Hub では `None`。
    pub handle: Option<String>,
    /// `Human` の表示名。`handle` と同じく表示専用で、同一性は `id` で判定する。
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPresenceCard {
    kind: PresenceKind,
    id: String,
    owner: String,
    visibility: Visibility,
    #[serde(default)]
    audience: Option<Audience>,
    #[serde(default)]
    summary: Value,
    liveness: Liveness,
    #[serde(default)]
    grace_until: Option<i64>,
    updated_at: i64,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

impl PresenceCard {
    pub fn from_value(v: Value) -> Result<Self, SdkError> {
        check_error_envelope(&v)?;
        let raw: RawPresenceCard = serde_json::from_value(v)
            .map_err(|e| SdkError::Protocol(format!("invalid presence card: {e}")))?;
        let summary = PresenceSummary::from_value(raw.kind, raw.summary)?;
        Ok(Self {
            kind: raw.kind,
            id: raw.id,
            owner: raw.owner,
            visibility: raw.visibility,
            audience: raw.audience,
            summary,
            liveness: raw.liveness,
            grace_until: raw.grace_until,
            updated_at: raw.updated_at,
            handle: raw.handle,
            display_name: raw.display_name,
        })
    }
}

fn parse_card_list(v: &Value) -> Result<Vec<PresenceCard>, SdkError> {
    check_error_envelope(v)?;
    let arr = v
        .get("presence")
        .and_then(|p| p.as_array())
        .ok_or_else(|| SdkError::Protocol("missing 'presence' array in response".into()))?;
    arr.iter().cloned().map(PresenceCard::from_value).collect()
}

fn parse_removed(v: Value) -> Result<(PresenceKind, String), SdkError> {
    #[derive(Deserialize)]
    struct RawRemoved {
        kind: PresenceKind,
        id: String,
    }
    let r: RawRemoved = serde_json::from_value(v)
        .map_err(|e| SdkError::Protocol(format!("invalid removed event: {e}")))?;
    Ok((r.kind, r.id))
}

fn check_error_envelope(v: &Value) -> Result<(), SdkError> {
    if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
        return Err(SdkError::Protocol(err.to_string()));
    }
    Ok(())
}

fn is_valid_id(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

#[derive(Debug, Clone)]
pub struct PresenceUpsertRequest {
    pub kind: PresenceKind,
    pub id: Option<String>,
    pub owner: Option<String>,
    pub visibility: Visibility,
    pub audience: Option<Audience>,
    pub summary: PresenceSummary,
}

impl PresenceUpsertRequest {
    pub fn human(summary: HumanSummary) -> Self {
        Self {
            kind: PresenceKind::Human,
            id: None,
            owner: None,
            visibility: Visibility::Private,
            audience: None,
            summary: PresenceSummary::Human(summary),
        }
    }

    pub fn machine(id: impl Into<String>, summary: MachineSummary) -> Self {
        Self {
            kind: PresenceKind::Machine,
            id: Some(id.into()),
            owner: None,
            visibility: Visibility::Private,
            audience: None,
            summary: PresenceSummary::Machine(summary),
        }
    }

    pub fn club_field(id: impl Into<String>, summary: ClubFieldSummary) -> Self {
        Self {
            kind: PresenceKind::ClubField,
            id: Some(id.into()),
            owner: None,
            visibility: Visibility::Private,
            audience: None,
            summary: PresenceSummary::ClubField(summary),
        }
    }

    pub fn public(mut self) -> Self {
        self.visibility = Visibility::Public;
        self.audience = None;
        self
    }

    pub fn private(mut self) -> Self {
        self.visibility = Visibility::Private;
        self.audience = None;
        self
    }

    pub fn shared_with(mut self, audience: Audience) -> Self {
        self.visibility = Visibility::Shared;
        self.audience = Some(audience);
        self
    }

    pub fn with_owner(mut self, owner: impl Into<String>) -> Self {
        self.owner = Some(owner.into());
        self
    }

    pub fn to_value(&self) -> Result<Value, SdkError> {
        let mut obj = Map::new();
        obj.insert("kind".into(), json!(self.kind));
        if let Some(id) = &self.id {
            obj.insert("id".into(), json!(id));
        }
        if let Some(owner) = &self.owner {
            obj.insert("owner".into(), json!(owner));
        }
        obj.insert("visibility".into(), json!(self.visibility));
        if let Some(aud) = &self.audience {
            obj.insert(
                "audience".into(),
                serde_json::to_value(aud)
                    .map_err(|e| SdkError::Protocol(format!("serialize audience: {e}")))?,
            );
        }
        obj.insert("summary".into(), self.summary.to_value()?);
        Ok(Value::Object(obj))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceStreamEvent {
    Snapshot(Vec<PresenceCard>),
    Upserted(Box<PresenceCard>),
    Removed { kind: PresenceKind, id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenceDelta {
    Upserted(Box<PresenceCard>),
    Removed { kind: PresenceKind, id: String },
}

#[derive(Clone)]
pub struct HttpPresenceClient {
    base_url: String,
    auth_header: Option<HeaderValue>,
    http: reqwest::Client,
}

impl HttpPresenceClient {
    pub fn new(
        base_url: impl Into<String>,
        bearer_token: Option<String>,
    ) -> Result<Self, SdkError> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            return Err(SdkError::Protocol(
                "base_url must start with http:// or https://".into(),
            ));
        }
        let auth_header = match bearer_token {
            Some(tok) => Some(
                HeaderValue::from_str(&format!("Bearer {tok}"))
                    .map_err(|_| SdkError::Protocol("invalid characters in bearer token".into()))?,
            ),
            None => None,
        };
        let http = reqwest::Client::builder()
            .build()
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        Ok(Self {
            base_url,
            auth_header,
            http,
        })
    }

    fn apply_auth(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.auth_header {
            Some(h) => builder.header(AUTHORIZATION, h.clone()),
            None => builder,
        }
    }

    pub async fn upsert(&self, req: &PresenceUpsertRequest) -> Result<PresenceCard, SdkError> {
        let body = req.to_value()?;
        let url = format!("{}/v1/presence", self.base_url);
        let resp = self
            .apply_auth(self.http.put(url))
            .json(&body)
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let val = read_json_response(resp).await?;
        PresenceCard::from_value(val)
    }

    pub async fn leave(&self, kind: PresenceKind, id: &str) -> Result<bool, SdkError> {
        if !is_valid_id(id) {
            return Err(SdkError::Protocol(
                "presence id must be 1-128 chars of A-Z a-z 0-9 _ . : -".into(),
            ));
        }
        let url = format!("{}/v1/presence/{}/{}", self.base_url, kind.as_str(), id);
        let resp = self
            .apply_auth(self.http.delete(url))
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let val = read_json_response(resp).await?;
        Ok(val
            .get("removed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false))
    }

    pub async fn list(&self, kind: Option<PresenceKind>) -> Result<Vec<PresenceCard>, SdkError> {
        let mut req = self.apply_auth(self.http.get(format!("{}/v1/presence", self.base_url)));
        if let Some(k) = kind {
            req = req.query(&[("kind", k.as_str())]);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let val = read_json_response(resp).await?;
        parse_card_list(&val)
    }

    pub async fn subscribe(
        &self,
        kind: Option<PresenceKind>,
    ) -> Result<HttpPresenceSubscription, SdkError> {
        let mut req = self
            .apply_auth(
                self.http
                    .get(format!("{}/v1/presence/events", self.base_url)),
            )
            .header(ACCEPT, "text/event-stream");
        if let Some(k) = kind {
            req = req.query(&[("kind", k.as_str())]);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        if !resp.status().is_success() {
            let _ = read_json_response(resp).await?;
            return Err(SdkError::Protocol(
                "unexpected non-success SSE response".into(),
            ));
        }
        Ok(HttpPresenceSubscription {
            resp,
            decoder: SseDecoder::default(),
            finished: false,
        })
    }
}

async fn read_json_response(resp: reqwest::Response) -> Result<Value, SdkError> {
    let status = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| SdkError::Transport(e.to_string()))?;
    let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if !status.is_success() {
        let message = val
            .get("error")
            .and_then(|e| e.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| status.to_string());
        return Err(SdkError::Http {
            status: status.as_u16(),
            message,
        });
    }
    Ok(val)
}

pub struct HttpPresenceSubscription {
    resp: reqwest::Response,
    decoder: SseDecoder,
    finished: bool,
}

impl HttpPresenceSubscription {
    pub async fn next_event(&mut self) -> Result<Option<PresenceStreamEvent>, SdkError> {
        loop {
            if let Some(frame) = self.decoder.pop_frame() {
                if let Some(ev) = decode_sse_event(&frame.event, &frame.data)? {
                    return Ok(Some(ev));
                }
                continue;
            }
            if self.finished {
                return Ok(None);
            }
            match self
                .resp
                .chunk()
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?
            {
                Some(chunk) => self.decoder.push(&chunk)?,
                None => {
                    self.finished = true;
                    self.decoder.finish()?;
                }
            }
        }
    }
}

fn decode_sse_event(event: &str, data: &str) -> Result<Option<PresenceStreamEvent>, SdkError> {
    let v: Value = serde_json::from_str(data)
        .map_err(|e| SdkError::Protocol(format!("invalid JSON in SSE '{event}': {e}")))?;
    match event {
        "snapshot" => Ok(Some(PresenceStreamEvent::Snapshot(parse_card_list(&v)?))),
        "upserted" => Ok(Some(PresenceStreamEvent::Upserted(Box::new(
            PresenceCard::from_value(v)?,
        )))),
        "removed" => {
            let (kind, id) = parse_removed(v)?;
            Ok(Some(PresenceStreamEvent::Removed { kind, id }))
        }
        _ => Ok(None),
    }
}

pub struct UnisonPresenceSession {
    channel: UnisonChannel,
}

impl UnisonPresenceSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        let channel = client
            .open_channel("presence")
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        Ok(Self { channel })
    }

    pub async fn upsert(&self, req: &PresenceUpsertRequest) -> Result<PresenceCard, SdkError> {
        let payload = req.to_value()?;
        let reply: Value = self
            .channel
            .request("Upsert", &payload)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        PresenceCard::from_value(reply)
    }

    pub async fn leave(&self, kind: PresenceKind, id: Option<&str>) -> Result<bool, SdkError> {
        let mut payload = Map::new();
        payload.insert("kind".into(), json!(kind));
        if let Some(id) = id {
            payload.insert("id".into(), json!(id));
        }
        let reply: Value = self
            .channel
            .request("Leave", &Value::Object(payload))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        check_error_envelope(&reply)?;
        Ok(reply
            .get("removed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false))
    }

    pub async fn list(&self, kind: Option<PresenceKind>) -> Result<Vec<PresenceCard>, SdkError> {
        let payload = kind_payload(kind);
        let reply: Value = self
            .channel
            .request("List", &payload)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse_card_list(&reply)
    }

    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}

// Subscribe は同一 ProtocolClient 上の専用 stream を使い、request/response とのフレーム混線を構造的に防ぐ。
pub struct UnisonPresenceSubscription {
    channel: UnisonChannel,
}

impl UnisonPresenceSubscription {
    pub async fn subscribe(
        client: &ProtocolClient,
        kind: Option<PresenceKind>,
    ) -> Result<(Vec<PresenceCard>, Self), SdkError> {
        let channel = client
            .open_channel("presence")
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let reply: Value = channel
            .request("Subscribe", &kind_payload(kind))
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let snapshot = parse_card_list(&reply)?;
        Ok((snapshot, Self { channel }))
    }

    pub async fn next_event(&mut self) -> Result<Option<PresenceDelta>, SdkError> {
        loop {
            let msg = match self.channel.recv().await {
                Ok(m) => m,
                Err(e) if e.is_normal_close() => return Ok(None),
                Err(e) => return Err(SdkError::Transport(e.to_string())),
            };
            if msg.msg_type != MessageType::Event {
                continue;
            }
            let payload = msg
                .payload_as_value()
                .map_err(|e| SdkError::Protocol(format!("invalid event payload: {e}")))?;
            match msg.method.as_str() {
                "upserted" => {
                    return Ok(Some(PresenceDelta::Upserted(Box::new(
                        PresenceCard::from_value(payload)?,
                    ))));
                }
                "removed" => {
                    let (kind, id) = parse_removed(payload)?;
                    return Ok(Some(PresenceDelta::Removed { kind, id }));
                }
                _ => continue,
            }
        }
    }

    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}

fn kind_payload(kind: Option<PresenceKind>) -> Value {
    match kind {
        Some(k) => json!({ "kind": k }),
        None => json!({}),
    }
}
