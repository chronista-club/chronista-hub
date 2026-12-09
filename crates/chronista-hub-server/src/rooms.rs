use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    app::{AppError, AppState, require_user},
    model::UserEntry,
    presence::{Caller, PresenceHub, PresenceKind, is_presence_id, resolve_caller},
    storage::{MembershipScope, MessageDeletion, MessageInput, RoomFault},
};

#[derive(Clone)]
struct RoomsState {
    app: AppState,
    hub: PresenceHub,
}

enum ApiError {
    Auth(Box<Response>),
    Other(anyhow::Error),
}
impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}
impl From<RoomFault> for ApiError {
    fn from(e: RoomFault) -> Self {
        Self::Other(e.into())
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Auth(r) => *r,
            Self::Other(e) => match e.downcast_ref::<RoomFault>() {
                Some(f) => (
                    match f {
                        RoomFault::BadRequest => StatusCode::BAD_REQUEST,
                        RoomFault::Forbidden => StatusCode::FORBIDDEN,
                        RoomFault::NotFound => StatusCode::NOT_FOUND,
                        RoomFault::Conflict => StatusCode::CONFLICT,
                    },
                    Json(json!({"error":f.to_string()})),
                )
                    .into_response(),
                None => AppError::from(e).into_response(),
            },
        }
    }
}
type ApiResult = Result<Response, ApiError>;

pub fn router(app: AppState, hub: PresenceHub) -> Router<AppState> {
    Router::new()
        .route("/v1/orgs", get(list_orgs).post(create_org))
        .route("/v1/orgs/{handle}", get(org_detail))
        .route("/v1/orgs/{handle}/invites", post(org_invite))
        .route("/v1/orgs/{handle}/invites/accept", post(org_accept))
        .route("/v1/orgs/{handle}/invites/{user}", delete(org_cancel))
        .route("/v1/orgs/{handle}/members/{user}", delete(org_remove))
        .route("/v1/rooms", get(list_rooms).post(create_room))
        .route("/v1/rooms/{room}", get(room_detail))
        .route(
            "/v1/rooms/{room}/messages",
            get(messages).post(send_message),
        )
        .route("/v1/rooms/{room}/messages/{msg}", delete(delete_message))
        .route("/v1/rooms/{room}/events", get(events))
        .route("/v1/rooms/{room}/invites", post(room_invite))
        .route("/v1/rooms/{room}/invites/accept", post(room_accept))
        .route("/v1/rooms/{room}/invites/{user}", delete(room_cancel))
        .route("/v1/rooms/{room}/members/{user}", delete(room_remove))
        .route("/v1/rooms/{room}/worlds", post(enroll_world))
        .route("/v1/rooms/{room}/worlds/{node}", delete(remove_world))
        .with_state(RoomsState { app, hub })
}

async fn caller(st: &RoomsState, headers: &HeaderMap) -> Result<Caller, ApiError> {
    let sub = require_user(&st.app, headers)
        .await
        .map_err(ApiError::Auth)?;
    Ok(resolve_caller(&st.app.storage, &sub).await?)
}
async fn org(st: &RoomsState, handle: &str) -> Result<UserEntry, ApiError> {
    st.app
        .storage
        .resolve_room_account(handle, "")
        .await?
        .filter(UserEntry::is_organization)
        .ok_or(RoomFault::NotFound.into())
}
async fn target(st: &RoomsState, input: &str, caller: &Caller) -> Result<String, ApiError> {
    Ok(st
        .app
        .storage
        .resolve_room_account(input, &caller.usr_id)
        .await?
        .filter(|u| u.account_type == "user")
        .ok_or(RoomFault::BadRequest)?
        .usr_id)
}
fn org_json(org: &UserEntry, role: &str) -> Value {
    let mut v = json!(org.public());
    v["role"] = json!(role);
    v
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewOrg {
    handle: String,
    display_name: Option<String>,
}
async fn create_org(
    State(st): State<RoomsState>,
    headers: HeaderMap,
    Json(req): Json<NewOrg>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    if req
        .display_name
        .as_ref()
        .is_some_and(|n| n.chars().count() > 100)
    {
        return Err(RoomFault::BadRequest.into());
    }
    let org = st
        .app
        .storage
        .create_organization(&c.usr_id, &req.handle, req.display_name.as_deref())
        .await?;
    st.hub.bump_memberships();
    Ok((StatusCode::CREATED, Json(org_json(&org, "owner"))).into_response())
}
async fn list_orgs(State(st): State<RoomsState>, headers: HeaderMap) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let orgs: Vec<Value> = st
        .app
        .storage
        .orgs_of(&c.usr_id)
        .await?
        .iter()
        .map(|(o, r)| org_json(o, r))
        .collect();
    let invites = st.app.storage.pending_invites(true, &c.usr_id).await?;
    Ok(Json(json!({"orgs":orgs,"invites":invites})).into_response())
}
async fn org_detail(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org = org(&st, &handle).await?;
    let role = st
        .app
        .storage
        .membership_role(&org.usr_id, &c.usr_id)
        .await?
        .ok_or(RoomFault::Forbidden)?;
    let scope = MembershipScope::Org(org.usr_id.clone());
    let mut v = org_json(&org, &role);
    v["members"] = json!(st.app.storage.scope_members(&scope).await?);
    v["invites"] = if matches!(role.as_str(), "owner" | "admin") {
        json!(st.app.storage.scope_invites(&scope).await?)
    } else {
        json!([])
    };
    Ok(Json(v).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    user: String,
    #[serde(default = "member_role")]
    role: String,
}
fn member_role() -> String {
    "member".into()
}
async fn send_invite(
    st: &RoomsState,
    c: &Caller,
    scope: MembershipScope,
    req: Invite,
) -> ApiResult {
    let target = target(st, &req.user, c).await?;
    st.app
        .storage
        .invite_member(&scope, &c.usr_id, &target, &req.role)
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"inviteeUser":target}))).into_response())
}
async fn org_invite(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Invite>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org = org(&st, &handle).await?;
    send_invite(&st, &c, MembershipScope::Org(org.usr_id), req).await
}
async fn room_invite(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Invite>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    send_invite(&st, &c, MembershipScope::Room(room), req).await
}
async fn accept(st: &RoomsState, c: &Caller, scope: MembershipScope) -> ApiResult {
    st.app.storage.accept_invite(&scope, &c.usr_id).await?;
    st.hub.bump_memberships();
    Ok(Json(json!({"accepted":true})).into_response())
}
async fn org_accept(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org = org(&st, &handle).await?;
    accept(&st, &c, MembershipScope::Org(org.usr_id)).await
}
async fn room_accept(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    accept(&st, &c, MembershipScope::Room(room)).await
}
async fn cancel(st: &RoomsState, c: &Caller, scope: MembershipScope, user: &str) -> ApiResult {
    let target = target(st, user, c).await?;
    st.app
        .storage
        .cancel_invite(&scope, &c.usr_id, &target)
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
async fn org_cancel(
    State(st): State<RoomsState>,
    Path((handle, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org = org(&st, &handle).await?;
    cancel(&st, &c, MembershipScope::Org(org.usr_id), &user).await
}
async fn room_cancel(
    State(st): State<RoomsState>,
    Path((room, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    cancel(&st, &c, MembershipScope::Room(room), &user).await
}
async fn remove(st: &RoomsState, c: &Caller, scope: MembershipScope, user: &str) -> ApiResult {
    let target = target(st, user, c).await?;
    st.app
        .storage
        .remove_member(&scope, &c.usr_id, &target)
        .await?;
    st.hub.bump_memberships();
    Ok(StatusCode::NO_CONTENT.into_response())
}
async fn org_remove(
    State(st): State<RoomsState>,
    Path((handle, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org = org(&st, &handle).await?;
    remove(&st, &c, MembershipScope::Org(org.usr_id), &user).await
}
async fn room_remove(
    State(st): State<RoomsState>,
    Path((room, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    remove(&st, &c, MembershipScope::Room(room), &user).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRoom {
    name: String,
    org: Option<String>,
}
async fn create_room(
    State(st): State<RoomsState>,
    headers: HeaderMap,
    Json(req): Json<NewRoom>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let org_id = match req.org {
        Some(reference) => Some(org(&st, &reference).await?.usr_id),
        None => None,
    };
    let room = st
        .app
        .storage
        .create_room(&c.usr_id, &req.name, org_id.as_deref())
        .await?;
    st.hub.bump_memberships();
    Ok((StatusCode::CREATED, Json(room)).into_response())
}
async fn list_rooms(State(st): State<RoomsState>, headers: HeaderMap) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let rooms = st
        .app
        .storage
        .accessible_rooms(&c.usr_id, &BTreeSet::new())
        .await?;
    let invites = st.app.storage.pending_invites(false, &c.usr_id).await?;
    Ok(Json(json!({"rooms":rooms,"invites":invites})).into_response())
}
async fn room_detail(
    State(st): State<RoomsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let room = st
        .app
        .storage
        .get_room(&id)
        .await?
        .ok_or(RoomFault::NotFound)?;
    if !c.rooms.contains(&id) {
        return Err(RoomFault::Forbidden.into());
    }
    let scope = MembershipScope::Room(id.clone());
    let mut v = json!(room);
    v["members"] = json!(st.app.storage.scope_members(&scope).await?);
    v["invites"] = json!(st.app.storage.scope_invites(&scope).await?);
    v["worlds"] = json!(st.app.storage.room_worlds(&id).await?);
    Ok(Json(v).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct World {
    node_id: String,
}
async fn change_world(
    st: &RoomsState,
    c: &Caller,
    room: &str,
    node: &str,
    enroll: bool,
) -> ApiResult {
    if !node.starts_with("nd_") || !is_presence_id(node) {
        return Err(RoomFault::BadRequest.into());
    }
    let owner = st.hub.owner_of(PresenceKind::VpWorld, node);
    st.app
        .storage
        .change_room_world(room, c, node, owner.as_deref(), enroll)
        .await?;
    st.hub.bump_memberships();
    Ok(if enroll {
        (StatusCode::CREATED, Json(json!({"nodeId":node}))).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    })
}
async fn enroll_world(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Json(req): Json<World>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    change_world(&st, &c, &room, &req.node_id, true).await
}
async fn remove_world(
    State(st): State<RoomsState>,
    Path((room, node)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    change_world(&st, &c, &room, &node, false).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewMessage {
    body: String,
    target: Option<String>,
}

#[derive(Deserialize, Default)]
struct MessageQuery {
    after_seq: Option<u64>,
    limit: Option<usize>,
}

async fn send_message(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Json(req): Json<NewMessage>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let message = st
        .app
        .storage
        .send_room_message(
            &room,
            &c,
            &BTreeSet::new(),
            &MessageInput {
                body: req.body,
                target: req.target,
                as_world: None,
            },
        )
        .await?;
    st.hub.notify_mailbox();
    Ok((StatusCode::CREATED, Json(message)).into_response())
}

async fn messages(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Query(q): Query<MessageQuery>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    Ok(Json(
        st.app
            .storage
            .list_room_messages(
                &room,
                &c,
                &BTreeSet::new(),
                q.after_seq.unwrap_or(0),
                q.limit.unwrap_or(100),
            )
            .await?,
    )
    .into_response())
}

async fn delete_message(
    State(st): State<RoomsState>,
    Path((room, msg)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let worlds = BTreeSet::new();
    let current = st
        .app
        .storage
        .room_message(&room, &c, &worlds, &msg)
        .await?;
    let owner = st.hub.owner_of(PresenceKind::VpWorld, &current.sender_id);
    let message = st
        .app
        .storage
        .delete_room_message(
            &room,
            &c,
            &worlds,
            MessageDeletion {
                msg_id: &msg,
                as_world: None,
                active_owner: owner.as_deref(),
            },
        )
        .await?;
    st.hub.notify_mailbox();
    Ok(Json(message).into_response())
}

async fn events(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Query(q): Query<MessageQuery>,
) -> ApiResult {
    use axum::response::sse::{Event, KeepAlive, Sse};
    let c = caller(&st, &headers).await?;
    if q.after_seq.is_some_and(|s| s > i64::MAX as u64) {
        return Err(RoomFault::BadRequest.into());
    }
    let sub = crate::mailbox::RoomSubscription::open(
        st.app.storage.clone(),
        st.hub.clone(),
        room,
        c,
        &BTreeSet::new(),
        q.after_seq,
    )
    .await?;
    let stream = futures_util::stream::unfold(sub, |mut sub| async move {
        match sub.next_event(&BTreeSet::new()).await {
            Ok(Some(event)) => Some((
                Ok::<_, std::convert::Infallible>(
                    Event::default()
                        .event(event.name)
                        .json_data(event.data)
                        .expect("JSON value"),
                ),
                sub,
            )),
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(error = %e, "closing mailbox subscription");
                None
            }
        }
    });
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}
