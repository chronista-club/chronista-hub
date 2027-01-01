// mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開玄関 `/@{handle}` の核。
// Unison `frontdoor` チャネル（unison_server.rs）と、アプリが Activity Stream を投影する HTTP 口
// （`PUT/DELETE /v1/activities/{handle}/{item_key}`）が共有する。
// 純粋な認可核: formal/lean/PublicHubCore.lean（`render` / `canOpenDirect`）。
use std::collections::BTreeSet;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::put,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    app::{AppError, AppState},
    model::{UserEntry, canonical_handle},
    presence::{Caller, PresenceHub, ViewerContext},
    storage::{ActivityItem, FrontSettings, FrontSettingsPatch, RoomFault, Storage},
};

pub const DEFAULT_ACTIVITY_LIMIT: usize = 20;

/// handle（`@` 付き・大文字可）から公開できる名義（人 or 団体）を引く。旧 handle は今の名義へ。
/// 予約名・handle 未設定は not found。
pub async fn publisher(storage: &Storage, handle: &str) -> anyhow::Result<UserEntry> {
    let h = canonical_handle(handle.trim().trim_start_matches('@')).ok_or(RoomFault::NotFound)?;
    let user = match storage.get_user_by_handle(&h).await? {
        Some(u) => Some(u),
        None => storage.resolve_moved_handle(&h).await?,
    };
    Ok(user
        .filter(|u| u.public().is_some())
        .ok_or(RoomFault::NotFound)?)
}

fn toggles_json(s: &FrontSettings) -> Value {
    json!({
        "allowFollow": s.allow_follow,
        "showPublicRooms": s.show_public_rooms,
        "allowDirectContact": s.allow_direct_contact,
        "showPresence": s.show_presence,
        "showActivity": s.show_activity,
    })
}

/// 玄関の表示に使う材料。トグルが OFF のセクションは `None`（キーごと出さない）。
pub struct FrontDoorView {
    pub user: UserEntry,
    pub settings: FrontSettings,
    pub follower_count: u64,
    pub is_following: Option<bool>,
    pub presence: Option<Vec<Value>>,
    pub activity: Option<Value>,
    pub public_rooms: Option<Value>,
    /// CreoPersona v1。未設定（と団体）は `None` → `null`。トグルに関係なく常にキーを出す（spec 06）。
    pub persona: Option<Value>,
}

/// Lean `render`: 出力に含まれるセクション ⇔ トグル ON。
pub fn front_door_json(v: &FrontDoorView) -> Value {
    let mut out = json!(v.user.public());
    out["bio"] = json!(v.settings.bio);
    out["pinnedLinks"] = json!(v.settings.pinned_links);
    out["toggles"] = toggles_json(&v.settings);
    out["followerCount"] = json!(v.follower_count);
    out["isFollowing"] = json!(v.is_following);
    out["persona"] = json!(v.persona);
    let sections: [(&str, bool, &Option<Value>); 2] = [
        ("activity", v.settings.show_activity, &v.activity),
        ("publicRooms", v.settings.show_public_rooms, &v.public_rooms),
    ];
    if v.settings.show_presence
        && let Some(p) = &v.presence
    {
        out["presence"] = json!(p);
    }
    for (key, on, value) in sections {
        if on && let Some(value) = value {
            out[key] = value.clone();
        }
    }
    out
}

pub struct FrontDoorQuery<'a> {
    pub handle: &'a str,
    pub activity_limit: Option<usize>,
    pub activity_cursor: Option<&'a str>,
}

/// 未ログインでも読める。ON のセクションだけ組み立てる（OFF のセクションは読みにも行かない）。
pub async fn get_front_door(
    storage: &Storage,
    hub: &PresenceHub,
    caller: Option<&Caller>,
    verified_machines: &BTreeSet<String>,
    q: FrontDoorQuery<'_>,
) -> anyhow::Result<Value> {
    // トグルに関係なく入力は検証する（OFF の玄関で不正値が素通りしないように）。
    if q.activity_limit
        .is_some_and(|n| !(1..=crate::storage::MAX_ACTIVITY_LIMIT).contains(&n))
    {
        return Err(RoomFault::BadRequest.into());
    }
    let user = publisher(storage, q.handle).await?;
    let settings = storage.front_settings(&user.usr_id).await?;
    let is_following = match caller {
        Some(c) => Some(storage.is_following(&c.usr_id, &user.usr_id).await?),
        None => None,
    };
    let presence = if settings.show_presence {
        let mut viewer = match caller {
            Some(c) => c.viewer(verified_machines.clone()),
            None => ViewerContext::anonymous(),
        };
        crate::presence::refresh_viewer_groups(storage, &mut viewer).await?;
        Some(
            hub.list_visible(&viewer, None)
                .into_iter()
                .filter(|card| card["owner"] == user.usr_id.as_str())
                .collect(),
        )
    } else {
        None
    };
    let activity = if settings.show_activity {
        let page = storage
            .list_activity(
                &user.usr_id,
                q.activity_limit.unwrap_or(DEFAULT_ACTIVITY_LIMIT),
                q.activity_cursor,
            )
            .await?;
        Some(json!(page))
    } else {
        None
    };
    let public_rooms = if settings.show_public_rooms {
        Some(json!(storage.public_rooms_of(&user.usr_id).await?))
    } else {
        None
    };
    // persona は人だけのもの。団体は行の有無に依らず常に null（約束を慣習でなくコードで守る）。
    let persona = if user.account_type == "user" {
        storage.get_persona(&user.usr_id).await?
    } else {
        None
    };
    Ok(front_door_json(&FrontDoorView {
        follower_count: storage.follower_count(&user.usr_id).await?,
        persona,
        user,
        settings,
        is_following,
        presence,
        activity,
        public_rooms,
    }))
}

pub async fn update_front_door(
    storage: &Storage,
    hub: &PresenceHub,
    caller: &Caller,
    handle: &str,
    patch: FrontSettingsPatch,
) -> anyhow::Result<Value> {
    let user = publisher(storage, handle).await?;
    storage
        .update_front_settings(&caller.usr_id, &user, patch)
        .await?;
    get_front_door(
        storage,
        hub,
        Some(caller),
        &BTreeSet::new(),
        FrontDoorQuery {
            handle,
            activity_limit: None,
            activity_cursor: None,
        },
    )
    .await
}

pub async fn follow(
    storage: &Storage,
    caller: &Caller,
    handle: &str,
    on: bool,
) -> anyhow::Result<Value> {
    let user = publisher(storage, handle).await?;
    if on {
        storage.follow(&caller.usr_id, &user.usr_id).await?;
    } else {
        storage.unfollow(&caller.usr_id, &user.usr_id).await?;
    }
    Ok(json!({
        "following": on,
        "followerCount": storage.follower_count(&user.usr_id).await?,
    }))
}

pub async fn list_following(storage: &Storage, caller: &Caller) -> anyhow::Result<Value> {
    let mut out = Vec::new();
    for (usr, at) in storage.following_of(&caller.usr_id).await? {
        if let Some(p) = storage.get_user_by_id(&usr).await?.and_then(|u| u.public()) {
            let mut v = json!(p);
            v["followedAt"] = json!(at);
            out.push(v);
        }
    }
    Ok(json!({ "following": out }))
}

pub async fn open_direct_contact(
    storage: &Storage,
    hub: &PresenceHub,
    caller: &Caller,
    handle: &str,
) -> anyhow::Result<Value> {
    let target = publisher(storage, handle).await?;
    let me = storage.get_user_by_id(&caller.usr_id).await?;
    let label = me
        .and_then(|u| u.handle)
        .map_or_else(|| caller.usr_id.clone(), |h| format!("@{h}"));
    let room = storage
        .open_direct_contact(&caller.usr_id, &label, &target)
        .await?;
    hub.bump_memberships();
    Ok(json!(room))
}

// ---- HTTP: アプリが Activity Stream を投影する口 ----

const ACTIVITY_SCOPES: [&str; 2] = ["register_publication", "register_resource"];

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route(
            "/v1/activities/{handle}/{key}",
            put(put_activity).delete(delete_activity),
        )
        .with_state(state)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PutActivityRequest {
    actor_sub: String,
    title: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActorQuery {
    actor_sub: String,
}

fn status(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({ "error": msg }))).into_response()
}

async fn put_activity(
    State(st): State<AppState>,
    Path((handle, key)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let app_id = match crate::app::require_app_any(&st, &headers, &ACTIVITY_SCOPES).await {
        Ok(a) => a,
        Err(resp) => return Ok(*resp),
    };
    let bad = |msg: &str| Ok(status(StatusCode::BAD_REQUEST, msg));
    let Ok(req) = serde_json::from_slice::<PutActivityRequest>(&body) else {
        return bad("invalid JSON (actorSub, title, summary, kind, url, publishedAt)");
    };
    let (owner, actor) = match crate::app::check_publisher(&st, &handle, &req.actor_sub).await? {
        Ok(v) => v,
        Err(resp) => return Ok(*resp),
    };
    if !crate::storage::valid_item_key(&key) {
        return bad("item key must match ^[a-z0-9][a-z0-9._-]{0,127}$");
    }
    let Some(app) = st.storage.get_active_app(&app_id).await? else {
        return Ok(status(
            StatusCode::FORBIDDEN,
            "the app is not active in the roster",
        ));
    };
    let title = req.title.trim().to_string();
    if !(1..=200).contains(&title.chars().count()) {
        return bad("title must be 1..200 characters");
    }
    let summary = req
        .summary
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if summary.as_ref().is_some_and(|s| s.chars().count() > 1000) {
        return bad("summary must be 1000 characters or fewer");
    }
    let kind = req.kind.unwrap_or_else(|| "note".into());
    if !crate::storage::valid_activity_kind(&kind) {
        return bad("kind must match ^[a-z0-9][a-z0-9-]{0,31}$");
    }
    let url = match req.url.as_deref() {
        None => None,
        Some(u) => match crate::app::app_url(u, &app) {
            Some(u) => Some(u),
            None => return bad("url must be https on the app's own host"),
        },
    };
    let Some(published_at) = st
        .storage
        .normalize_datetime(req.published_at.as_deref())
        .await?
    else {
        return bad("publishedAt must be an RFC 3339 datetime");
    };
    let item = ActivityItem {
        item_key: key.clone(),
        kind,
        title,
        summary,
        url,
        published_at,
        app_id,
    };
    let created = match st.storage.put_activity(&owner.usr_id, &item, &actor).await {
        Ok(created) => created,
        Err(e) if matches!(e.downcast_ref::<RoomFault>(), Some(RoomFault::Forbidden)) => {
            return Ok(status(
                StatusCode::FORBIDDEN,
                "the actor cannot publish under this handle",
            ));
        }
        Err(e) if matches!(e.downcast_ref::<RoomFault>(), Some(RoomFault::Conflict)) => {
            return Ok(status(
                StatusCode::CONFLICT,
                "the item belongs to another app",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    let saved = st
        .storage
        .get_activity(&owner.usr_id, &key)
        .await?
        .ok_or_else(|| anyhow::anyhow!("activity vanished right after put"))?;
    tracing::info!(owner = %owner.usr_id, key, created, "activity projected");
    let code = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((code, Json(saved)).into_response())
}

async fn delete_activity(
    State(st): State<AppState>,
    Path((handle, key)): Path<(String, String)>,
    Query(q): Query<ActorQuery>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let app_id = match crate::app::require_app_any(&st, &headers, &ACTIVITY_SCOPES).await {
        Ok(a) => a,
        Err(resp) => return Ok(*resp),
    };
    let (owner, _actor) = match crate::app::check_publisher(&st, &handle, &q.actor_sub).await? {
        Ok(v) => v,
        Err(resp) => return Ok(*resp),
    };
    match st
        .storage
        .delete_activity(&owner.usr_id, &key, &app_id)
        .await
    {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(e) => match e.downcast_ref::<RoomFault>() {
            Some(RoomFault::NotFound) => Ok(status(StatusCode::NOT_FOUND, "not found")),
            Some(RoomFault::Conflict) => Ok(status(
                StatusCode::CONFLICT,
                "the item belongs to another app",
            )),
            _ => Err(e.into()),
        },
    }
}

/// `UpdateFrontDoor` の生 payload から差分を作る（未指定のキーは変えない、`bio: null` は消す）。
pub fn parse_patch(payload: &Map<String, Value>) -> Result<FrontSettingsPatch, RoomFault> {
    let bool_of = |k: &str| -> Result<Option<bool>, RoomFault> {
        match payload.get(k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(RoomFault::BadRequest),
        }
    };
    let bio = match payload.get("bio") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => return Err(RoomFault::BadRequest),
    };
    let pinned_links = match payload.get("pinned_links") {
        None => None,
        Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| RoomFault::BadRequest)?),
    };
    for k in payload.keys() {
        if !matches!(
            k.as_str(),
            "handle"
                | "bio"
                | "pinned_links"
                | "allow_follow"
                | "show_public_rooms"
                | "allow_direct_contact"
                | "show_presence"
                | "show_activity"
        ) {
            return Err(RoomFault::BadRequest);
        }
    }
    Ok(FrontSettingsPatch {
        bio,
        pinned_links,
        allow_follow: bool_of("allow_follow")?,
        show_public_rooms: bool_of("show_public_rooms")?,
        allow_direct_contact: bool_of("allow_direct_contact")?,
        show_presence: bool_of("show_presence")?,
        show_activity: bool_of("show_activity")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::PinnedLink;

    fn view(settings: FrontSettings) -> FrontDoorView {
        FrontDoorView {
            user: UserEntry {
                usr_id: "usr_a".into(),
                handle: Some("a".into()),
                display_name: None,
                creo_sub: None,
                handle_changed_at: None,
                terms_accepted_at: None,
                terms_version: None,
                account_type: "user".into(),
            },
            settings,
            follower_count: 0,
            is_following: None,
            presence: Some(vec![json!({"owner":"usr_a"})]),
            activity: Some(json!({"items":[]})),
            public_rooms: Some(json!([])),
            persona: None,
        }
    }

    #[test]
    fn persona_key_is_always_present_and_null_when_unset() {
        for bits in 0..8u8 {
            let s = FrontSettings {
                show_presence: bits & 1 != 0,
                show_activity: bits & 2 != 0,
                show_public_rooms: bits & 4 != 0,
                ..Default::default()
            };
            let out = front_door_json(&view(s));
            assert_eq!(out.get("persona"), Some(&Value::Null), "{bits}");
        }
        let mut v = view(FrontSettings::default());
        v.persona = Some(json!({"schemaVersion":1,"name":"Creo"}));
        assert_eq!(front_door_json(&v)["persona"]["name"], "Creo");
    }

    #[test]
    fn sections_follow_the_toggles_exactly() {
        for bits in 0..8u8 {
            let s = FrontSettings {
                show_presence: bits & 1 != 0,
                show_activity: bits & 2 != 0,
                show_public_rooms: bits & 4 != 0,
                ..Default::default()
            };
            let out = front_door_json(&view(s.clone()));
            assert_eq!(out.get("presence").is_some(), s.show_presence, "{bits}");
            assert_eq!(out.get("activity").is_some(), s.show_activity, "{bits}");
            assert_eq!(
                out.get("publicRooms").is_some(),
                s.show_public_rooms,
                "{bits}"
            );
        }
    }

    #[test]
    fn default_front_door_is_minimal() {
        let out = front_door_json(&view(FrontSettings::default()));
        assert!(out.get("presence").is_none() && out.get("activity").is_none());
        assert!(out.get("publicRooms").is_some());
        assert_eq!(out["toggles"]["allowFollow"], true);
        assert_eq!(out["toggles"]["allowDirectContact"], true);
    }

    #[test]
    fn patch_validates_links_and_bio() {
        let link = |url: &str| PinnedLink {
            label: "x".into(),
            url: url.into(),
        };
        let apply = |p: FrontSettingsPatch| p.apply(FrontSettings::default());
        assert!(
            apply(FrontSettingsPatch {
                pinned_links: Some(vec![link("https://discord.gg/x")]),
                ..Default::default()
            })
            .is_ok()
        );
        for url in [
            "http://x.example",
            "javascript:alert(1)",
            "https://u:p@x.example",
        ] {
            assert!(
                apply(FrontSettingsPatch {
                    pinned_links: Some(vec![link(url)]),
                    ..Default::default()
                })
                .is_err(),
                "{url}"
            );
        }
        assert!(
            apply(FrontSettingsPatch {
                bio: Some(Some("あ".repeat(500))),
                ..Default::default()
            })
            .is_ok()
        );
        assert!(
            apply(FrontSettingsPatch {
                bio: Some(Some("あ".repeat(501))),
                ..Default::default()
            })
            .is_err()
        );
    }

    #[test]
    fn parse_patch_distinguishes_absent_and_null() {
        let p = parse_patch(json!({"handle":"a"}).as_object().unwrap()).unwrap();
        assert!(p.bio.is_none() && p.allow_follow.is_none());
        let p = parse_patch(
            json!({"bio":null,"show_activity":true})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(p.bio, Some(None));
        assert_eq!(p.show_activity, Some(true));
        assert!(parse_patch(json!({"show_activity":"yes"}).as_object().unwrap()).is_err());
        assert!(parse_patch(json!({"unknown":1}).as_object().unwrap()).is_err());
    }
}
