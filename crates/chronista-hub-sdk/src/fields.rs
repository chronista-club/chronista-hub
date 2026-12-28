//! Unison `fields` channel (protocol 0.17.0) and HTTP `/v1/fields` client.
//! Explicit `@handle~slug` field ledger (Plan B), LIVE session hosting (60s grace),
//! and `fields.Join` EdDSA `join_token` + JWKS retrieval.

use reqwest::{Method, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use unison::{ProtocolClient, network::channel::UnisonChannel};

use crate::{Audience, SdkError, Visibility, check_error_envelope, read_json_response};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldLiveness {
    Offline,
    Connected,
    Grace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldJoinRole {
    Performer,
    Audience,
}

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
    pub fn addr(addr: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            cert_sha256: None,
            sni: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldRecord {
    pub field_id: String,
    pub owner_user: String,
    pub owner_handle: String,
    pub slug: String,
    pub canonical_address: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub visibility: Visibility,
    #[serde(default)]
    pub room_id: Option<String>,
    pub liveness: FieldLiveness,
    #[serde(default)]
    pub grace_until: Option<i64>,
    #[serde(default)]
    pub occupancy: Option<u32>,
    #[serde(default)]
    pub performer: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub audience: Option<Audience>,
    #[serde(default)]
    pub performer_users: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CreateFieldRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub slug: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audience: Option<Audience>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performer_users: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct FieldUpdate {
    pub new_slug: Option<String>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub visibility: Option<Visibility>,
    pub audience: Option<Option<Audience>>,
    pub room_id: Option<Option<String>>,
    pub performer_users: Option<Vec<String>>,
}

impl FieldUpdate {
    fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        if let Some(s) = &self.new_slug {
            m.insert("new_slug".into(), json!(s));
        }
        if let Some(t) = &self.title {
            m.insert("title".into(), json!(t));
        }
        if let Some(d) = &self.description {
            m.insert("description".into(), json!(d));
        }
        if let Some(v) = &self.visibility {
            m.insert("visibility".into(), json!(v));
        }
        if let Some(a) = &self.audience {
            m.insert("audience".into(), json!(a));
        }
        if let Some(r) = &self.room_id {
            m.insert("room_id".into(), json!(r));
        }
        if let Some(p) = &self.performer_users {
            m.insert("performer_users".into(), json!(p));
        }
        m
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenFieldSessionRequest {
    pub field: String,
    pub endpoints: Vec<FieldEndpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupancy: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldJoinTicket {
    pub field_id: String,
    pub field: String,
    pub title: String,
    pub role: FieldJoinRole,
    pub endpoints: Vec<FieldEndpoint>,
    pub join_token: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwkKey {
    pub kty: String,
    pub crv: String,
    pub x: String,
    pub kid: String,
    #[serde(rename = "use")]
    pub usage: String,
    pub alg: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwksDocument {
    pub keys: Vec<JwkKey>,
}

fn parse_reply<T: DeserializeOwned>(v: Value) -> Result<T, SdkError> {
    check_error_envelope(&v)?;
    serde_json::from_value(v).map_err(|e| SdkError::Protocol(e.to_string()))
}

pub struct UnisonFieldsSession {
    channel: UnisonChannel,
}

impl UnisonFieldsSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        Ok(Self {
            channel: client
                .open_channel("fields")
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?,
        })
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        payload: Value,
    ) -> Result<T, SdkError> {
        let reply = self
            .channel
            .request(method, &payload)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse_reply(reply)
    }

    pub async fn create_field(&self, req: &CreateFieldRequest) -> Result<FieldRecord, SdkError> {
        let payload = serde_json::to_value(req).map_err(|e| SdkError::Protocol(e.to_string()))?;
        self.request("CreateField", payload).await
    }

    pub async fn update_field(
        &self,
        field: &str,
        patch: &FieldUpdate,
    ) -> Result<FieldRecord, SdkError> {
        let mut m = patch.to_map();
        m.insert("field".into(), json!(field));
        self.request("UpdateField", Value::Object(m)).await
    }

    pub async fn delete_field(&self, field: &str) -> Result<bool, SdkError> {
        #[derive(Deserialize)]
        struct Deleted {
            deleted: bool,
        }
        let d: Deleted = self
            .request("DeleteField", json!({ "field": field }))
            .await?;
        Ok(d.deleted)
    }

    pub async fn get_field(&self, field: &str) -> Result<FieldRecord, SdkError> {
        self.request("GetField", json!({ "field": field })).await
    }

    pub async fn list_fields(&self, handle: Option<&str>) -> Result<Vec<FieldRecord>, SdkError> {
        #[derive(Deserialize)]
        struct List {
            fields: Vec<FieldRecord>,
        }
        let mut m = Map::new();
        if let Some(h) = handle {
            m.insert("handle".into(), json!(h));
        }
        let l: List = self.request("ListFields", Value::Object(m)).await?;
        Ok(l.fields)
    }

    pub async fn open_session(
        &self,
        req: &OpenFieldSessionRequest,
    ) -> Result<FieldRecord, SdkError> {
        let payload = serde_json::to_value(req).map_err(|e| SdkError::Protocol(e.to_string()))?;
        self.request("OpenSession", payload).await
    }

    pub async fn close_session(&self, field: &str) -> Result<bool, SdkError> {
        #[derive(Deserialize)]
        struct Closed {
            closed: bool,
        }
        let c: Closed = self
            .request("CloseSession", json!({ "field": field }))
            .await?;
        Ok(c.closed)
    }

    pub async fn join_field(&self, field: &str) -> Result<FieldJoinTicket, SdkError> {
        self.request("Join", json!({ "field": field })).await
    }

    pub async fn get_jwks(&self) -> Result<JwksDocument, SdkError> {
        self.request("GetJwks", json!({})).await
    }
}

#[derive(Clone)]
pub struct HttpFieldsClient {
    http: reqwest::Client,
    base: Url,
    bearer: Option<String>,
    app_token: Option<String>,
}

impl HttpFieldsClient {
    pub fn new(base_url: &str, bearer: Option<String>) -> Result<Self, SdkError> {
        let mut base =
            Url::parse(base_url).map_err(|e| SdkError::Transport(format!("invalid url: {e}")))?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        Ok(Self {
            http: reqwest::Client::new(),
            base,
            bearer,
            app_token: None,
        })
    }

    pub fn with_app_token(mut self, app_token: impl Into<String>) -> Self {
        self.app_token = Some(app_token.into());
        self
    }

    fn url(&self, path: &str) -> Result<Url, SdkError> {
        self.base
            .join(path.trim_start_matches('/'))
            .map_err(|e| SdkError::Transport(e.to_string()))
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<T, SdkError> {
        let mut req = self.http.request(method, self.url(path)?);
        if let Some(tok) = &self.bearer {
            req = req.bearer_auth(tok);
        }
        if let Some(app) = &self.app_token {
            req = req.header("x-app-token", app);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let val = read_json_response(resp).await?;
        parse_reply(val)
    }

    pub async fn get_jwks(&self) -> Result<JwksDocument, SdkError> {
        self.send(Method::GET, "/.well-known/hub-jwks.json", None)
            .await
    }

    pub async fn create_field(&self, req: &CreateFieldRequest) -> Result<FieldRecord, SdkError> {
        let body = serde_json::to_value(req).map_err(|e| SdkError::Protocol(e.to_string()))?;
        self.send(Method::POST, "/v1/fields", Some(body)).await
    }

    pub async fn list_fields(&self, handle: Option<&str>) -> Result<Vec<FieldRecord>, SdkError> {
        #[derive(Deserialize)]
        struct List {
            fields: Vec<FieldRecord>,
        }
        let mut url = self.url("/v1/fields")?;
        if let Some(h) = handle {
            url.query_pairs_mut().append_pair("handle", h);
        }
        let mut req = self.http.request(Method::GET, url);
        if let Some(tok) = &self.bearer {
            req = req.bearer_auth(tok);
        }
        if let Some(app) = &self.app_token {
            req = req.header("x-app-token", app);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let val = read_json_response(resp).await?;
        let l: List = parse_reply(val)?;
        Ok(l.fields)
    }

    pub async fn get_field(&self, field: &str) -> Result<FieldRecord, SdkError> {
        self.send(Method::GET, &format!("/v1/fields/{field}"), None)
            .await
    }

    pub async fn update_field(
        &self,
        field: &str,
        patch: &FieldUpdate,
    ) -> Result<FieldRecord, SdkError> {
        self.send(
            Method::PATCH,
            &format!("/v1/fields/{field}"),
            Some(Value::Object(patch.to_map())),
        )
        .await
    }

    pub async fn delete_field(&self, field: &str) -> Result<bool, SdkError> {
        #[derive(Deserialize)]
        struct Deleted {
            deleted: bool,
        }
        let d: Deleted = self
            .send(Method::DELETE, &format!("/v1/fields/{field}"), None)
            .await?;
        Ok(d.deleted)
    }

    pub async fn open_session(
        &self,
        req: &OpenFieldSessionRequest,
    ) -> Result<FieldRecord, SdkError> {
        let body = serde_json::to_value(req).map_err(|e| SdkError::Protocol(e.to_string()))?;
        self.send(
            Method::PUT,
            &format!("/v1/fields/{}/session", req.field),
            Some(body),
        )
        .await
    }

    pub async fn close_session(&self, field: &str) -> Result<bool, SdkError> {
        #[derive(Deserialize)]
        struct Closed {
            closed: bool,
        }
        let c: Closed = self
            .send(Method::DELETE, &format!("/v1/fields/{field}/session"), None)
            .await?;
        Ok(c.closed)
    }

    pub async fn join_field(&self, field: &str) -> Result<FieldJoinTicket, SdkError> {
        self.send(Method::POST, &format!("/v1/fields/{field}/join"), None)
            .await
    }
}
