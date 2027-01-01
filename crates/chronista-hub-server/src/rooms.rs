use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    app::{AppError, AppState, require_user},
    presence::{Caller, PresenceHub, PresenceKind, resolve_caller},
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
        .route("/v1/rooms/{room}/machines", post(enroll_machine))
        .route("/v1/rooms/{room}/machines/{node}", delete(remove_machine))
        .with_state(RoomsState { app, hub })
}

async fn caller(st: &RoomsState, headers: &HeaderMap) -> Result<Caller, ApiError> {
    let sub = require_user(&st.app, headers)
        .await
        .map_err(ApiError::Auth)?;
    Ok(resolve_caller(&st.app.storage, &sub).await?)
}

// HTTP `/v1/orgs/*`・`/v1/rooms/*` と Unison `rooms` チャネルが共有する管理操作。
// 認可とトランザクションは storage、membership 世代の更新（bump_memberships）はここで一度だけ行う。
// Related: mem_1ChrGL9eBVKgCicPsq64Lx
pub mod ops {
    use serde_json::{Value, json};

    use crate::{
        model::UserEntry,
        presence::{Caller, PresenceHub, PresenceKind, is_presence_id},
        storage::{MembershipScope, Room, RoomFault, RoomOptions, RoomPatch, Storage},
    };

    pub const MAX_ORG_DISPLAY_NAME_CHARS: usize = 100;

    pub async fn org(storage: &Storage, handle: &str) -> anyhow::Result<UserEntry> {
        Ok(storage
            .resolve_room_account(handle, "")
            .await?
            .filter(UserEntry::is_organization)
            .ok_or(RoomFault::NotFound)?)
    }

    pub async fn org_scope(storage: &Storage, handle: &str) -> anyhow::Result<MembershipScope> {
        Ok(MembershipScope::Org(org(storage, handle).await?.usr_id))
    }

    async fn target(storage: &Storage, input: &str, caller: &Caller) -> anyhow::Result<String> {
        Ok(storage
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

    pub async fn create_org(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        handle: &str,
        display_name: Option<&str>,
    ) -> anyhow::Result<Value> {
        if display_name.is_some_and(|n| n.chars().count() > MAX_ORG_DISPLAY_NAME_CHARS) {
            return Err(RoomFault::BadRequest.into());
        }
        let org = storage
            .create_organization(&caller.usr_id, handle, display_name)
            .await?;
        hub.bump_memberships();
        Ok(org_json(&org, "owner"))
    }

    pub async fn list_orgs(storage: &Storage, caller: &Caller) -> anyhow::Result<Value> {
        let orgs: Vec<Value> = storage
            .orgs_of(&caller.usr_id)
            .await?
            .iter()
            .map(|(o, r)| org_json(o, r))
            .collect();
        let invites = storage.pending_invites(true, &caller.usr_id).await?;
        Ok(json!({ "orgs": orgs, "invites": invites }))
    }

    pub async fn org_detail(
        storage: &Storage,
        caller: &Caller,
        handle: &str,
    ) -> anyhow::Result<Value> {
        let org = org(storage, handle).await?;
        let role = storage
            .membership_role(&org.usr_id, &caller.usr_id)
            .await?
            .ok_or(RoomFault::Forbidden)?;
        let scope = MembershipScope::Org(org.usr_id.clone());
        let mut v = org_json(&org, &role);
        let manager = matches!(role.as_str(), "owner" | "admin");
        let (members, invites) = storage.scope_roster(&scope, manager).await?;
        v["members"] = json!(members);
        v["invites"] = json!(invites);
        Ok(v)
    }

    /// 招待相手の `usr_id` を返す。招待だけでは権限が増えないため membership 世代は変えない。
    pub async fn invite(
        storage: &Storage,
        caller: &Caller,
        scope: &MembershipScope,
        user: &str,
        role: &str,
    ) -> anyhow::Result<String> {
        let target = target(storage, user, caller).await?;
        storage
            .invite_member(scope, &caller.usr_id, &target, role)
            .await?;
        Ok(target)
    }

    pub async fn accept(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        scope: &MembershipScope,
    ) -> anyhow::Result<()> {
        storage.accept_invite(scope, &caller.usr_id).await?;
        hub.bump_memberships();
        Ok(())
    }

    pub async fn cancel(
        storage: &Storage,
        caller: &Caller,
        scope: &MembershipScope,
        user: &str,
    ) -> anyhow::Result<()> {
        let target = target(storage, user, caller).await?;
        storage.cancel_invite(scope, &caller.usr_id, &target).await
    }

    pub async fn remove(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        scope: &MembershipScope,
        user: &str,
    ) -> anyhow::Result<()> {
        let target = target(storage, user, caller).await?;
        storage
            .remove_member(scope, &caller.usr_id, &target)
            .await?;
        hub.bump_memberships();
        Ok(())
    }

    pub async fn create_room(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        name: &str,
        org_ref: Option<&str>,
        options: RoomOptions,
    ) -> anyhow::Result<Room> {
        let org_id = match org_ref {
            Some(reference) => Some(org(storage, reference).await?.usr_id),
            None => None,
        };
        let room = storage
            .create_room(&caller.usr_id, name, org_id.as_deref(), options)
            .await?;
        hub.bump_memberships();
        Ok(room)
    }

    /// `is_public` の切替は membership と同じ世代更新で購読を再評価させる（非公開化で Guest・非メンバーは revoked）。
    pub async fn update_room(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        room: &str,
        patch: RoomPatch,
    ) -> anyhow::Result<Room> {
        let room = storage.update_room(&caller.usr_id, room, patch).await?;
        hub.bump_memberships();
        Ok(room)
    }

    pub async fn join_public_room(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        room: &str,
    ) -> anyhow::Result<Room> {
        let room = storage.join_public_room(&caller.usr_id, room).await?;
        hub.bump_memberships();
        Ok(room)
    }

    /// `room_id` か `@handle#slug` で Room を指す。
    pub async fn room_ref(
        storage: &Storage,
        room_id: Option<&str>,
        handle: Option<&str>,
        slug: Option<&str>,
    ) -> anyhow::Result<String> {
        match (room_id, handle, slug) {
            (Some(id), None, None) => Ok(id.to_string()),
            (None, Some(h), Some(s)) => {
                let owner = crate::front_door::publisher(storage, h).await?;
                Ok(storage
                    .room_by_slug(&owner.usr_id, s)
                    .await?
                    .ok_or(RoomFault::NotFound)?
                    .room_id)
            }
            _ => Err(RoomFault::BadRequest.into()),
        }
    }

    /// 公開 standard Room は誰にでも、それ以外は読める人（active membership）にだけ解決する。
    /// 見えない Room は存在を明かさず not found。
    pub async fn resolve_room(
        storage: &Storage,
        caller: &Caller,
        room: &str,
    ) -> anyhow::Result<Value> {
        let found = storage.get_room(room).await?.ok_or(RoomFault::NotFound)?;
        let public = found.is_public && found.kind == "standard";
        let visible = public
            || (!caller.is_guest() && storage.room_groups(&caller.usr_id).await?.contains(room));
        if !visible {
            return Err(RoomFault::NotFound.into());
        }
        let owner = found.org_user.as_deref().unwrap_or(&found.created_by);
        let owner_handle = storage.get_user_by_id(owner).await?.and_then(|u| u.handle);
        let mut v = json!(found);
        v["ownerHandle"] = json!(owner_handle);
        Ok(v)
    }

    /// 直接/Org の active member が読める（Machine 所属だけでは読めない — SEC-1）。
    pub async fn room_detail(
        storage: &Storage,
        caller: &Caller,
        room: &str,
    ) -> anyhow::Result<Value> {
        let found = storage.get_room(room).await?.ok_or(RoomFault::NotFound)?;
        let allowed = storage.room_groups(&caller.usr_id).await?.contains(room);
        if !allowed {
            return Err(RoomFault::Forbidden.into());
        }
        let scope = MembershipScope::Room(room.to_string());
        let mut v = json!(found);
        let (members, invites) = storage.scope_roster(&scope, true).await?;
        let machine_ids = storage.room_machines(room).await?;
        let machine_handles = storage
            .handles_by_node_id(machine_ids.iter().cloned().collect())
            .await?;
        v["members"] = json!(members);
        v["invites"] = json!(invites);
        v["machines"] = json!(machine_ids);
        v["machineHandles"] = json!(machine_handles);
        Ok(v)
    }

    pub async fn change_machine(
        storage: &Storage,
        hub: &PresenceHub,
        caller: &Caller,
        room: &str,
        node: &str,
        enroll: bool,
    ) -> anyhow::Result<()> {
        if !node.starts_with("nd_") || !is_presence_id(node) {
            return Err(RoomFault::BadRequest.into());
        }
        let owner = hub.owner_of(PresenceKind::Machine, node);
        storage
            .change_room_machine(room, caller, node, owner.as_deref(), enroll)
            .await?;
        hub.bump_memberships();
        Ok(())
    }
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
    let org = ops::create_org(
        &st.app.storage,
        &st.hub,
        &c,
        &req.handle,
        req.display_name.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(org)).into_response())
}
async fn list_orgs(State(st): State<RoomsState>, headers: HeaderMap) -> ApiResult {
    let c = caller(&st, &headers).await?;
    Ok(Json(ops::list_orgs(&st.app.storage, &c).await?).into_response())
}
async fn org_detail(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    Ok(Json(ops::org_detail(&st.app.storage, &c, &handle).await?).into_response())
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
    let target = ops::invite(&st.app.storage, c, &scope, &req.user, &req.role).await?;
    Ok((StatusCode::CREATED, Json(json!({"inviteeUser":target}))).into_response())
}
async fn org_invite(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Invite>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let scope = ops::org_scope(&st.app.storage, &handle).await?;
    send_invite(&st, &c, scope, req).await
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
    ops::accept(&st.app.storage, &st.hub, c, &scope).await?;
    Ok(Json(json!({"accepted":true})).into_response())
}
async fn org_accept(
    State(st): State<RoomsState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let scope = ops::org_scope(&st.app.storage, &handle).await?;
    accept(&st, &c, scope).await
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
    ops::cancel(&st.app.storage, c, &scope, user).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
async fn org_cancel(
    State(st): State<RoomsState>,
    Path((handle, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let scope = ops::org_scope(&st.app.storage, &handle).await?;
    cancel(&st, &c, scope, &user).await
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
    ops::remove(&st.app.storage, &st.hub, c, &scope, user).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
async fn org_remove(
    State(st): State<RoomsState>,
    Path((handle, user)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let scope = ops::org_scope(&st.app.storage, &handle).await?;
    remove(&st, &c, scope, &user).await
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
    slug: Option<String>,
    #[serde(default, rename = "isPublic")]
    is_public: bool,
}
async fn create_room(
    State(st): State<RoomsState>,
    headers: HeaderMap,
    Json(req): Json<NewRoom>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let room = ops::create_room(
        &st.app.storage,
        &st.hub,
        &c,
        &req.name,
        req.org.as_deref(),
        crate::storage::RoomOptions {
            slug: req.slug,
            is_public: req.is_public,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(room)).into_response())
}
async fn list_rooms(State(st): State<RoomsState>, headers: HeaderMap) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let rooms = st.app.storage.accessible_rooms(&c.usr_id).await?;
    let invites = st.app.storage.pending_invites(false, &c.usr_id).await?;
    Ok(Json(json!({"rooms":rooms,"invites":invites})).into_response())
}
async fn room_detail(
    State(st): State<RoomsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    let detail = ops::room_detail(&st.app.storage, &c, &id).await?;
    Ok(Json(detail).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Machine {
    node_id: String,
}
async fn change_machine(
    st: &RoomsState,
    c: &Caller,
    room: &str,
    node: &str,
    enroll: bool,
) -> ApiResult {
    ops::change_machine(&st.app.storage, &st.hub, c, room, node, enroll).await?;
    Ok(if enroll {
        (StatusCode::CREATED, Json(json!({"nodeId":node}))).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    })
}
async fn enroll_machine(
    State(st): State<RoomsState>,
    Path(room): Path<String>,
    headers: HeaderMap,
    Json(req): Json<Machine>,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    change_machine(&st, &c, &room, &req.node_id, true).await
}
async fn remove_machine(
    State(st): State<RoomsState>,
    Path((room, node)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult {
    let c = caller(&st, &headers).await?;
    change_machine(&st, &c, &room, &node, false).await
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
    if let Err(err) = st.app.moderation.check_message(&c.usr_id, &req.body) {
        let code = match err {
            crate::moderation::ContentFilterError::Filtered(_) => StatusCode::BAD_REQUEST,
            crate::moderation::ContentFilterError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        };
        return Ok((
            code,
            Json(json!({ "error": err.to_string(), "reason": err.reason() })),
        )
            .into_response());
    }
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
                as_machine: None,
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
    let machines = BTreeSet::new();
    let current = st
        .app
        .storage
        .room_message(&room, &c, &machines, &msg)
        .await?;
    let owner = st.hub.owner_of(PresenceKind::Machine, &current.sender_id);
    let message = st
        .app
        .storage
        .delete_room_message(
            &room,
            &c,
            &machines,
            MessageDeletion {
                msg_id: &msg,
                as_machine: None,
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
