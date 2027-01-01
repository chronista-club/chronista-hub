//! Organization, Room and durable mailbox clients. Subscriptions own dedicated channels.
use std::collections::BTreeMap;

use reqwest::{Method, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use unison::{
    ProtocolClient,
    network::{MessageType, channel::UnisonChannel},
};

use crate::{
    HttpPresenceClient, SdkError, check_error_envelope, read_json_response, sse::SseDecoder,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Organization {
    pub usr_id: String,
    pub handle: String,
    pub display_name: Option<String>,
    pub canonical_path: String,
    pub account_type: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub member_user: String,
    pub role: String,
    pub joined_at: String,
    /// Display-only `@handle` of `member_user` (protocol 0.14.0). Absent on older servers
    /// or when the member has no handle; `member_user` stays the identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_handle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub org_user: Option<String>,
    pub room_id: Option<String>,
    pub invitee_user: String,
    pub inviter_user: String,
    pub role: Option<String>,
    pub created_at: String,
    /// Display-only names (protocol 0.14.0). Absent on older servers; commands keep using the ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inviter_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitee_handle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizationList {
    pub orgs: Vec<Organization>,
    pub invites: Vec<Invite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizationDetail {
    #[serde(flatten)]
    pub organization: Organization,
    pub members: Vec<Member>,
    pub invites: Vec<Invite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub room_id: String,
    pub name: String,
    pub org_user: Option<String>,
    pub created_by: String,
    pub created_at: String,
    /// `@handle#slug` (protocol 0.11.0). Absent on older servers.
    #[serde(default)]
    pub slug: Option<String>,
    /// Two-way switch: public rooms are readable by anyone (including guests); posting stays member-only.
    #[serde(default)]
    pub is_public: bool,
    /// `standard` or `direct` (a 1:1 contact window that can never be public).
    #[serde(default = "standard_kind")]
    pub kind: String,
}

fn standard_kind() -> String {
    "standard".into()
}

/// A room resolved by `ResolveRoom`, with the handle it lives under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRoom {
    #[serde(flatten)]
    pub room: Room,
    pub owner_handle: Option<String>,
}

/// Points at a room by id or by `@handle#slug`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomRef {
    Id(String),
    Slug { handle: String, slug: String },
}

impl RoomRef {
    pub fn slug(handle: impl Into<String>, slug: impl Into<String>) -> Self {
        Self::Slug {
            handle: handle.into(),
            slug: slug.into(),
        }
    }
    fn payload(&self) -> Value {
        match self {
            Self::Id(id) => json!({ "room_id": id }),
            Self::Slug { handle, slug } => json!({ "handle": handle, "slug": slug }),
        }
    }
}

/// Optional `CreateRoom` fields.
#[derive(Debug, Clone, Default)]
pub struct NewRoomOptions {
    pub slug: Option<String>,
    pub is_public: bool,
}

/// `UpdateRoom` patch. `slug: Some(None)` removes the slug.
#[derive(Debug, Clone, Default)]
pub struct RoomUpdate {
    pub name: Option<String>,
    pub slug: Option<Option<String>>,
    pub is_public: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomList {
    pub rooms: Vec<Room>,
    pub invites: Vec<Invite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomDetail {
    #[serde(flatten)]
    pub room: Room,
    pub members: Vec<Member>,
    pub machines: Vec<String>,
    /// Display-only `{ node_id: handle }` map for enrolled Machines registered in `nodes`
    /// (protocol 0.16.0). Empty on older servers; `machines` (`nd_...`) stays the identity.
    #[serde(default, rename = "machineHandles")]
    pub machine_handles: BTreeMap<String, String>,
    pub invites: Vec<Invite>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SenderKind {
    #[serde(rename = "human")]
    Human,
    #[serde(rename = "machine")]
    Machine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMessage {
    pub msg_id: String,
    pub room_id: String,
    pub seq: u64,
    pub sender_kind: SenderKind,
    pub sender_id: String,
    pub body: Option<String>,
    pub target: Option<String>,
    pub deleted: bool,
    pub created_at: String,
    pub deleted_at: Option<String>,
    /// Display-only handle of the sender (`user.handle` for Human senders since 0.14.0,
    /// registered `nodes` handle for Machine senders since 0.16.0). `None` when unresolvable
    /// or on older servers; `sender_id` stays the identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_handle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<RoomMessage>,
    pub has_more: bool,
    pub last_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSnapshot {
    pub room_id: String,
    pub last_seq: u64,
    pub messages: Vec<RoomMessage>,
}

#[derive(Debug, Clone)]
pub enum RoomStreamEvent {
    Snapshot(Box<RoomSnapshot>),
    Message(Box<RoomMessage>),
    MessageDeleted(Box<RoomMessage>),
    VisibilityChanged { room_id: String },
    Revoked { room_id: String },
}

pub(crate) fn parse<T: DeserializeOwned>(value: Value) -> Result<T, SdkError> {
    check_error_envelope(&value)?;
    serde_json::from_value(value).map_err(|e| SdkError::Protocol(e.to_string()))
}
fn decode(name: &str, value: Value) -> Result<Option<RoomStreamEvent>, SdkError> {
    Ok(Some(match name {
        "snapshot" => RoomStreamEvent::Snapshot(Box::new(parse(value)?)),
        "message" => RoomStreamEvent::Message(Box::new(parse(value)?)),
        "message_deleted" => RoomStreamEvent::MessageDeleted(Box::new(parse(value)?)),
        "visibility_changed" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct VisibilityChanged {
                room_id: String,
            }
            RoomStreamEvent::VisibilityChanged {
                room_id: parse::<VisibilityChanged>(value)?.room_id,
            }
        }
        "revoked" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Revoked {
                room_id: String,
            }
            RoomStreamEvent::Revoked {
                room_id: parse::<Revoked>(value)?.room_id,
            }
        }
        _ => return Ok(None),
    }))
}

pub struct HttpRoomsClient {
    transport: HttpPresenceClient,
}

impl HttpRoomsClient {
    pub fn new(
        base_url: impl Into<String>,
        bearer_token: Option<String>,
    ) -> Result<Self, SdkError> {
        Ok(Self {
            transport: HttpPresenceClient::new(base_url, bearer_token)?,
        })
    }

    fn url(&self, path: &[&str]) -> Result<Url, SdkError> {
        let mut url = Url::parse(&format!("{}/", self.transport.base_url))
            .map_err(|e| SdkError::Protocol(e.to_string()))?;
        if path
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains('/'))
        {
            return Err(SdkError::Protocol("invalid URL path segment".into()));
        }
        url.path_segments_mut()
            .map_err(|_| SdkError::Protocol("invalid base URL".into()))?
            .pop_if_empty()
            .extend(path);
        Ok(url)
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        body: Option<Value>,
    ) -> Result<T, SdkError> {
        let mut request = self
            .transport
            .apply_auth(self.transport.http.request(method, self.url(path)?));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(read_json_response(response).await?)
    }

    pub async fn create_organization(
        &self,
        handle: &str,
        display_name: Option<&str>,
    ) -> Result<Organization, SdkError> {
        self.request(
            Method::POST,
            &["v1", "orgs"],
            Some(json!({"handle":handle,"displayName":display_name})),
        )
        .await
    }
    pub async fn list_organizations(&self) -> Result<OrganizationList, SdkError> {
        self.request(Method::GET, &["v1", "orgs"], None).await
    }
    pub async fn organization(&self, handle: &str) -> Result<OrganizationDetail, SdkError> {
        self.request(Method::GET, &["v1", "orgs", handle], None)
            .await
    }
    pub async fn invite_organization_member(
        &self,
        handle: &str,
        user: &str,
        role: &str,
    ) -> Result<(), SdkError> {
        self.request::<Value>(
            Method::POST,
            &["v1", "orgs", handle, "invites"],
            Some(json!({"user":user,"role":role})),
        )
        .await
        .map(|_| ())
    }
    pub async fn accept_organization_invite(&self, handle: &str) -> Result<(), SdkError> {
        self.request::<Value>(
            Method::POST,
            &["v1", "orgs", handle, "invites", "accept"],
            Some(json!({})),
        )
        .await
        .map(|_| ())
    }
    pub async fn cancel_organization_invite(
        &self,
        handle: &str,
        user: &str,
    ) -> Result<(), SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "orgs", handle, "invites", user],
            None,
        )
        .await
    }
    pub async fn remove_organization_member(
        &self,
        handle: &str,
        user: &str,
    ) -> Result<(), SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "orgs", handle, "members", user],
            None,
        )
        .await
    }
    pub async fn create_room(&self, name: &str, org: Option<&str>) -> Result<Room, SdkError> {
        self.request(
            Method::POST,
            &["v1", "rooms"],
            Some(json!({"name":name,"org":org})),
        )
        .await
    }
    pub async fn list_rooms(&self) -> Result<RoomList, SdkError> {
        self.request(Method::GET, &["v1", "rooms"], None).await
    }
    pub async fn room(&self, room: &str) -> Result<RoomDetail, SdkError> {
        self.request(Method::GET, &["v1", "rooms", room], None)
            .await
    }
    pub async fn invite_room_member(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.request::<Value>(
            Method::POST,
            &["v1", "rooms", room, "invites"],
            Some(json!({"user":user})),
        )
        .await
        .map(|_| ())
    }
    pub async fn accept_room_invite(&self, room: &str) -> Result<(), SdkError> {
        self.request::<Value>(
            Method::POST,
            &["v1", "rooms", room, "invites", "accept"],
            Some(json!({})),
        )
        .await
        .map(|_| ())
    }
    pub async fn cancel_room_invite(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "rooms", room, "invites", user],
            None,
        )
        .await
    }
    pub async fn remove_room_member(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "rooms", room, "members", user],
            None,
        )
        .await
    }
    pub async fn add_machine(&self, room: &str, node_id: &str) -> Result<(), SdkError> {
        self.request::<Value>(
            Method::POST,
            &["v1", "rooms", room, "machines"],
            Some(json!({"nodeId":node_id})),
        )
        .await
        .map(|_| ())
    }
    pub async fn remove_machine(&self, room: &str, node_id: &str) -> Result<(), SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "rooms", room, "machines", node_id],
            None,
        )
        .await
    }
    pub async fn send_message(
        &self,
        room: &str,
        body: &str,
        target: Option<&str>,
    ) -> Result<RoomMessage, SdkError> {
        self.request(
            Method::POST,
            &["v1", "rooms", room, "messages"],
            Some(json!({"body":body,"target":target})),
        )
        .await
    }
    pub async fn list_messages(
        &self,
        room: &str,
        after_seq: u64,
        limit: usize,
    ) -> Result<MessagePage, SdkError> {
        let request = self
            .transport
            .http
            .get(self.url(&["v1", "rooms", room, "messages"])?)
            .query(&[
                ("after_seq", after_seq.to_string()),
                ("limit", limit.to_string()),
            ]);
        let response = self
            .transport
            .apply_auth(request)
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(read_json_response(response).await?)
    }
    pub async fn delete_message(&self, room: &str, msg_id: &str) -> Result<RoomMessage, SdkError> {
        self.request(
            Method::DELETE,
            &["v1", "rooms", room, "messages", msg_id],
            None,
        )
        .await
    }
    pub async fn subscribe(
        &self,
        room: &str,
        after_seq: Option<u64>,
    ) -> Result<HttpRoomSubscription, SdkError> {
        let mut request = self
            .transport
            .http
            .get(self.url(&["v1", "rooms", room, "events"])?)
            .header(reqwest::header::ACCEPT, "text/event-stream");
        if let Some(seq) = after_seq {
            request = request.query(&[("after_seq", seq)]);
        }
        let response = self
            .transport
            .apply_auth(request)
            .send()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        if !response.status().is_success() {
            read_json_response(response).await?;
            return Err(SdkError::Protocol("unsuccessful room stream".into()));
        }
        Ok(HttpRoomSubscription {
            response,
            decoder: SseDecoder::default(),
            finished: false,
        })
    }
}

pub struct HttpRoomSubscription {
    response: reqwest::Response,
    decoder: SseDecoder,
    finished: bool,
}
impl HttpRoomSubscription {
    pub async fn next_event(&mut self) -> Result<Option<RoomStreamEvent>, SdkError> {
        loop {
            if let Some(frame) = self.decoder.pop_frame() {
                let value = serde_json::from_str(&frame.data)
                    .map_err(|e| SdkError::Protocol(format!("invalid room event: {e}")))?;
                if let Some(event) = decode(&frame.event, value)? {
                    if matches!(event, RoomStreamEvent::Revoked { .. }) {
                        self.finished = true;
                        self.decoder = SseDecoder::default();
                    }
                    return Ok(Some(event));
                }
                continue;
            }
            if self.finished {
                return Ok(None);
            }
            match self
                .response
                .chunk()
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?
            {
                Some(bytes) => self.decoder.push(&bytes)?,
                None => {
                    self.decoder.finish()?;
                    self.finished = true;
                }
            }
        }
    }
}

pub struct UnisonRoomsSession {
    channel: UnisonChannel,
}
impl UnisonRoomsSession {
    pub async fn open(client: &ProtocolClient) -> Result<Self, SdkError> {
        Ok(Self {
            channel: client
                .open_channel("rooms")
                .await
                .map_err(|e| SdkError::Transport(e.to_string()))?,
        })
    }
    async fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        value: Value,
    ) -> Result<T, SdkError> {
        let response: Value = self
            .channel
            .request(method, &value)
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        parse(response)
    }
    pub async fn list_rooms(&self) -> Result<RoomList, SdkError> {
        self.request("ListRooms", json!({})).await
    }
    async fn acknowledge(&self, method: &str, value: Value) -> Result<(), SdkError> {
        self.request::<Value>(method, value).await.map(|_| ())
    }
    pub async fn create_organization(
        &self,
        handle: &str,
        display_name: Option<&str>,
    ) -> Result<Organization, SdkError> {
        self.request(
            "CreateOrg",
            json!({"handle":handle,"display_name":display_name}),
        )
        .await
    }
    pub async fn list_organizations(&self) -> Result<OrganizationList, SdkError> {
        self.request("ListOrgs", json!({})).await
    }
    pub async fn organization(&self, handle: &str) -> Result<OrganizationDetail, SdkError> {
        self.request("GetOrg", json!({"handle":handle})).await
    }
    pub async fn invite_organization_member(
        &self,
        handle: &str,
        user: &str,
        role: &str,
    ) -> Result<(), SdkError> {
        self.acknowledge(
            "InviteOrgMember",
            json!({"handle":handle,"user":user,"role":role}),
        )
        .await
    }
    pub async fn accept_organization_invite(&self, handle: &str) -> Result<(), SdkError> {
        self.acknowledge("AcceptOrgInvite", json!({"handle":handle}))
            .await
    }
    pub async fn cancel_organization_invite(
        &self,
        handle: &str,
        user: &str,
    ) -> Result<(), SdkError> {
        self.acknowledge("CancelOrgInvite", json!({"handle":handle,"user":user}))
            .await
    }
    pub async fn remove_organization_member(
        &self,
        handle: &str,
        user: &str,
    ) -> Result<(), SdkError> {
        self.acknowledge("RemoveOrgMember", json!({"handle":handle,"user":user}))
            .await
    }
    pub async fn create_room(&self, name: &str, org: Option<&str>) -> Result<Room, SdkError> {
        self.request("CreateRoom", json!({"name":name,"org":org}))
            .await
    }
    pub async fn create_room_with(
        &self,
        name: &str,
        org: Option<&str>,
        options: &NewRoomOptions,
    ) -> Result<Room, SdkError> {
        self.request(
            "CreateRoom",
            json!({"name":name,"org":org,"slug":options.slug,"is_public":options.is_public}),
        )
        .await
    }
    /// Room owner or org owner/admin. Turning `is_public` off revokes guest / non-member streams.
    pub async fn update_room(&self, room: &str, update: &RoomUpdate) -> Result<Room, SdkError> {
        let mut payload = json!({ "room_id": room });
        if let Some(name) = &update.name {
            payload["name"] = json!(name);
        }
        if let Some(slug) = &update.slug {
            payload["slug"] = json!(slug);
        }
        if let Some(public) = update.is_public {
            payload["is_public"] = json!(public);
        }
        self.request("UpdateRoom", payload).await
    }
    /// Join a public room without an invitation (idempotent); you can post right after.
    pub async fn join_public_room(&self, room: &RoomRef) -> Result<Room, SdkError> {
        self.request("JoinPublicRoom", room.payload()).await
    }
    /// Guest-safe: public rooms resolve for anyone, others only for those who can read them.
    pub async fn resolve_room(&self, room: &RoomRef) -> Result<ResolvedRoom, SdkError> {
        self.request("ResolveRoom", room.payload()).await
    }
    pub async fn room(&self, room: &str) -> Result<RoomDetail, SdkError> {
        self.request("GetRoom", json!({"room_id":room})).await
    }
    pub async fn invite_room_member(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.acknowledge("InviteRoomMember", json!({"room_id":room,"user":user}))
            .await
    }
    pub async fn accept_room_invite(&self, room: &str) -> Result<(), SdkError> {
        self.acknowledge("AcceptRoomInvite", json!({"room_id":room}))
            .await
    }
    pub async fn cancel_room_invite(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.acknowledge("CancelRoomInvite", json!({"room_id":room,"user":user}))
            .await
    }
    pub async fn remove_room_member(&self, room: &str, user: &str) -> Result<(), SdkError> {
        self.acknowledge("RemoveRoomMember", json!({"room_id":room,"user":user}))
            .await
    }
    pub async fn add_machine(&self, room: &str, node_id: &str) -> Result<(), SdkError> {
        self.acknowledge("AddMachine", json!({"room_id":room,"node_id":node_id}))
            .await
    }
    pub async fn remove_machine(&self, room: &str, node_id: &str) -> Result<(), SdkError> {
        self.acknowledge("RemoveMachine", json!({"room_id":room,"node_id":node_id}))
            .await
    }
    pub async fn send_message(
        &self,
        room: &str,
        body: &str,
        target: Option<&str>,
        as_machine: Option<&str>,
    ) -> Result<RoomMessage, SdkError> {
        self.request(
            "SendMessage",
            json!({"room_id":room,"body":body,"target":target,"as_machine":as_machine}),
        )
        .await
    }
    pub async fn list_messages(
        &self,
        room: &str,
        after_seq: u64,
        limit: usize,
    ) -> Result<MessagePage, SdkError> {
        self.request(
            "ListMessages",
            json!({"room_id":room,"after_seq":after_seq,"limit":limit}),
        )
        .await
    }
    pub async fn delete_message(
        &self,
        room: &str,
        msg_id: &str,
        as_machine: Option<&str>,
    ) -> Result<RoomMessage, SdkError> {
        self.request(
            "DeleteMessage",
            json!({"room_id":room,"msg_id":msg_id,"as_machine":as_machine}),
        )
        .await
    }
    pub async fn close(self) -> Result<(), SdkError> {
        self.channel
            .close()
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))
    }
}

pub struct UnisonRoomSubscription {
    channel: UnisonChannel,
    finished: bool,
}
impl UnisonRoomSubscription {
    pub async fn subscribe(
        client: &ProtocolClient,
        room: &str,
        after_seq: Option<u64>,
    ) -> Result<(RoomSnapshot, Self), SdkError> {
        let channel = client
            .open_channel("rooms")
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        let response: Value = channel
            .request(
                "SubscribeRoom",
                &json!({"room_id":room,"after_seq":after_seq}),
            )
            .await
            .map_err(|e| SdkError::Transport(e.to_string()))?;
        check_error_envelope(&response)?;
        if response.get("event").and_then(Value::as_str) != Some("snapshot") {
            return Err(SdkError::Protocol(
                "room subscription revoked before snapshot".into(),
            ));
        }
        Ok((
            parse(response)?,
            Self {
                channel,
                finished: false,
            },
        ))
    }
    pub async fn next_event(&mut self) -> Result<Option<RoomStreamEvent>, SdkError> {
        loop {
            if self.finished {
                return Ok(None);
            }
            let message = match self.channel.recv().await {
                Ok(m) => m,
                Err(e) if e.is_normal_close() => {
                    self.finished = true;
                    return Ok(None);
                }
                Err(e) => return Err(SdkError::Transport(e.to_string())),
            };
            if message.msg_type != MessageType::Event {
                continue;
            }
            let value = message
                .payload_as_value()
                .map_err(|e| SdkError::Protocol(e.to_string()))?;
            if let Some(event) = decode(&message.method, value)? {
                if matches!(event, RoomStreamEvent::Revoked { .. }) {
                    self.finished = true;
                }
                return Ok(Some(event));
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

#[cfg(test)]
mod display_name_tests {
    use super::*;

    #[test]
    fn older_server_payloads_without_display_names_still_decode() {
        let msg: RoomMessage = serde_json::from_value(json!({
            "msgId":"msg_1","roomId":"rm_1","seq":1,"senderKind":"human","senderId":"usr_1",
            "body":"hi","target":null,"deleted":false,"createdAt":"t","deletedAt":null
        }))
        .unwrap();
        assert_eq!(msg.sender_handle, None);
        let invite: Invite = serde_json::from_value(json!({
            "orgUser":null,"roomId":"rm_1","inviteeUser":"usr_2","inviterUser":"usr_1",
            "role":null,"createdAt":"t"
        }))
        .unwrap();
        assert_eq!(
            (
                invite.org_handle,
                invite.room_name,
                invite.inviter_handle,
                invite.invitee_handle
            ),
            (None, None, None, None)
        );
        let member: Member =
            serde_json::from_value(json!({"memberUser":"usr_1","role":"owner","joinedAt":"t"}))
                .unwrap();
        assert_eq!(member.member_handle, None);
        let detail: RoomDetail = serde_json::from_value(json!({
            "roomId":"rm_1","name":"Studio","orgUser":null,"createdBy":"usr_1","createdAt":"t",
            "members":[],"machines":["nd_1"],"invites":[]
        }))
        .unwrap();
        assert!(detail.machine_handles.is_empty());
    }

    #[test]
    fn display_names_decode_and_are_omitted_when_absent() {
        let msg: RoomMessage = serde_json::from_value(json!({
            "msgId":"msg_1","roomId":"rm_1","seq":1,"senderKind":"human","senderId":"usr_1",
            "body":"hi","target":null,"deleted":false,"createdAt":"t","deletedAt":null,
            "senderHandle":"alice"
        }))
        .unwrap();
        assert_eq!(msg.sender_handle.as_deref(), Some("alice"));
        let invite: Invite = serde_json::from_value(json!({
            "orgUser":"usr_org","roomId":null,"inviteeUser":"usr_2","inviterUser":"usr_1",
            "role":"member","createdAt":"t","orgHandle":"studio","inviterHandle":"alice",
            "inviteeHandle":"bob"
        }))
        .unwrap();
        assert_eq!(invite.org_handle.as_deref(), Some("studio"));
        assert_eq!(invite.room_name, None);
        let back = serde_json::to_value(&invite).unwrap();
        assert!(back.get("roomName").is_none(), "{back}");
    }
}
