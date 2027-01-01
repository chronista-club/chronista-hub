use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::auth::{AuthError, PrincipalKind, Verifier, authenticate};
use crate::config::SettingsConfig;
use crate::event_log::EventLog;
use crate::model::{AppEntry, AppStatus, Visibility, canonical_handle, validate_envelope};
use crate::presence::{
    PresenceError, PresenceHub, PresenceKind, PresenceRequest, Session, ViewerContext,
    check_machine_owner, resolve_caller, resolve_upsert,
};
use crate::product_token::ProductTokenStore;
use crate::storage::{Storage, TreeReadOptions};
pub use crate::web::WebFeatures;

#[derive(Clone)]
pub struct AppState {
    pub storage: Storage,
    pub event_log: EventLog,
    pub verifier: Arc<dyn Verifier>,
    pub product_tokens: ProductTokenStore,
    pub admin_key: Option<String>,
    pub issuer: String,
    pub settings: Option<SettingsConfig>,
    pub service: String,
    pub version: String,
    pub moderation: Arc<crate::moderation::ModerationPolicy>,
}

pub struct AppError(anyhow::Error);

#[derive(Debug, Clone, Copy)]
pub struct DbUnavailable;

pub(crate) fn db_unavailable() -> Response {
    let mut resp = (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "5")],
        Json(json!({ "error": "database unavailable" })),
    )
        .into_response();
    resp.extensions_mut().insert(DbUnavailable);
    resp
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // 内部情報の漏洩を防ぐため、詳細は log にだけ出す。
        if crate::db::is_unavailable(&self.0) {
            tracing::error!(error = %self.0, "database unavailable");
            return db_unavailable();
        }
        tracing::error!(error = %self.0, "internal server error");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal server error" })),
        )
            .into_response()
    }
}

// 切断中の SDK はクエリを抱えるため、要求が際限なく積み上がらないよう時間を制限する。
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

// 書き込みは timeout 後も再接続時に成立し得るため、結果不明の 504 とし Retry-After を付けない。
async fn guard_db(
    State(st): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let read_only = matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    );
    match tokio::time::timeout(REQUEST_TIMEOUT, next.run(req)).await {
        Ok(resp) => {
            if resp.extensions().get::<DbUnavailable>().is_some() {
                st.storage.db().kick();
            }
            resp
        }
        Err(_) => {
            tracing::error!(
                timeout_secs = REQUEST_TIMEOUT.as_secs(),
                read_only,
                "request timed out (database unreachable?)"
            );
            st.storage.db().kick();
            if read_only {
                let mut resp = db_unavailable();
                *resp.body_mut() = axum::body::Body::from(r#"{"error":"timed out"}"#);
                resp
            } else {
                (
                    StatusCode::GATEWAY_TIMEOUT,
                    Json(json!({ "error": "timed out; the result is unknown" })),
                )
                    .into_response()
            }
        }
    }
}

impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        AppError(e.into())
    }
}

// 既存の呼び出し側（テスト含む）はそのまま自前の Hub を持つ。本番は Unison と同じ Hub を渡す。
pub fn build_router(state: AppState) -> Router {
    build_router_with_presence(state, PresenceHub::default())
}

pub fn build_router_with_presence(state: AppState, presence: PresenceHub) -> Router {
    build_router_with_features(state, presence, WebFeatures::default())
}

pub fn build_router_with_features(
    state: AppState,
    presence: PresenceHub,
    features: WebFeatures,
) -> Router {
    let presence_routes = Router::new()
        .route("/v1/presence", get(list_presence).put(put_presence))
        .route("/v1/presence/events", get(presence_events))
        .route(
            "/v1/presence/{kind}/{id}",
            axum::routing::delete(delete_presence),
        )
        // 本人の名前の変更・削除は在席中の human カードにも反映するため、Hub を持つ側に置く。
        .route("/v1/me", axum::routing::patch(patch_me).delete(delete_me))
        .route("/v1/me/handle", axum::routing::put(claim_handle))
        .route("/v1/me/terms", post(accept_terms_http))
        .route("/v1/me/blocks", get(list_blocks_http).post(block_user_http))
        .route(
            "/v1/me/blocks/{user}",
            axum::routing::delete(unblock_user_http),
        )
        .route("/v1/reports", post(create_report_http))
        .route(
            "/v1/admin/reports/{report_id}",
            axum::routing::patch(admin_update_report),
        )
        .with_state(PresenceState {
            app: state.clone(),
            hub: presence.clone(),
        });
    Router::new()
        .route("/", get(crate::web::top))
        .route("/remote", get(crate::web::remote))
        .route("/assets/{name}", get(crate::web::asset))
        .route("/health", get(health))
        .route("/health/deep", get(health_deep))
        .route("/start", get(crate::start::start))
        .route("/settings", get(crate::settings::settings))
        .route("/persona", get(crate::settings::persona))
        .route("/v1/tree/{handle}", get(tree_by_handle))
        .route("/v1/tree/{handle}/{*path}", get(tree_by_path))
        .route("/v1/resources/{id}", get(resource_by_id))
        .route("/v1/apps", get(list_apps))
        .route("/v1/me", get(me))
        .route("/v1/admin/reports", get(admin_list_reports))
        .route("/v1/users/{handle}", get(user_by_handle))
        .route("/v1/me/publishers", get(my_publishers))
        .route("/v1/users/{handle}/publications", get(publications_of))
        .route(
            "/v1/publications/{handle}/{slug}",
            axum::routing::put(put_publication).delete(delete_publication),
        )
        .route("/v1/apps/{app_id}/manifest", get(app_manifest))
        .route("/v1/events", post(post_events))
        .route("/v1/apps/{app_id}", axum::routing::put(put_app))
        .route(
            "/v1/apps/{app_id}/tokens",
            get(list_tokens).post(issue_token),
        )
        .route("/v1/apps/{app_id}/tokens/rotate", post(rotate_token))
        .route(
            "/v1/apps/{app_id}/tokens/{token_id}",
            axum::routing::delete(revoke_token),
        )
        .route("/{at}", get(crate::profile::profile))
        .route("/{at}/", get(crate::profile::profile_slash))
        .route("/{at}/{slug}", get(crate::profile::publication))
        .route("/{at}/{slug}/", get(crate::profile::publication_slash))
        .merge(presence_routes)
        .merge(crate::rooms::router(state.clone(), presence.clone()))
        .merge(crate::fields::router(state.clone(), presence))
        .merge(crate::front_door::router(state.clone()))
        .layer(axum::Extension(features))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard_db,
        ))
        .with_state(state)
}

// プロセス生存と依存先障害を分けるため、浅い health は DB 障害で落とさない。
async fn health(State(st): State<AppState>) -> Response {
    Json(health_body(&st, "ok")).into_response()
}

async fn health_deep(State(st): State<AppState>) -> Response {
    let db = st.storage.db().health();
    if db.ok {
        Json(health_body(&st, "ok")).into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(health_body(&st, "degraded")),
        )
            .into_response()
    }
}

fn health_body(st: &AppState, status: &str) -> serde_json::Value {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    json!({
        "status": status,
        "service": st.service,
        "version": st.version,
        "timestamp": ts,
        "db": st.storage.db().health(),
    })
}

#[derive(Debug, Deserialize)]
struct TreeQuery {
    visibility: Option<String>,
    #[serde(rename = "type")]
    r#type: Option<String>,
    limit: Option<usize>,
}

impl TreeQuery {
    fn into_options(self) -> TreeReadOptions {
        let visibility = match self.visibility.as_deref() {
            Some("public") => Some(Visibility::Public),
            Some("shared") => Some(Visibility::Shared),
            Some("private") => Some(Visibility::Private),
            _ => None,
        };
        TreeReadOptions {
            visibility,
            r#type: self.r#type,
            limit: self.limit,
        }
    }
}

fn strip_handle(handle: &str) -> &str {
    handle.strip_prefix('@').unwrap_or(handle)
}

async fn tree_by_handle(
    State(st): State<AppState>,
    Path(handle): Path<String>,
    Query(q): Query<TreeQuery>,
) -> Result<Response, AppError> {
    let h = strip_handle(&handle);
    let resources = st
        .storage
        .get_resources_by_handle(h, &q.into_options())
        .await?;
    Ok(Json(json!({ "handle": h, "path": "/", "resources": resources })).into_response())
}

async fn tree_by_path(
    State(st): State<AppState>,
    Path((handle, path)): Path<(String, String)>,
    Query(q): Query<TreeQuery>,
) -> Result<Response, AppError> {
    let h = strip_handle(&handle);
    let normalized = format!("/{path}");
    let resources = st
        .storage
        .get_resources_by_path(h, &normalized, &q.into_options())
        .await?;
    Ok(Json(json!({ "handle": h, "path": normalized, "resources": resources })).into_response())
}

async fn resource_by_id(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    match st.storage.get_resource_by_id(&id).await? {
        Some(r) => Ok(Json(r).into_response()),
        None => Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response()),
    }
}

async fn app_manifest(
    State(st): State<AppState>,
    Path(app_id): Path<String>,
) -> Result<Response, AppError> {
    match st.storage.get_app_manifest(&app_id).await? {
        Some(m) => Ok(Json(m).into_response()),
        None => Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response()),
    }
}

async fn list_apps(State(st): State<AppState>) -> Result<Response, AppError> {
    let apps = st.storage.list_active_apps().await?;
    Ok(Json(json!({ "apps": apps })).into_response())
}

async fn post_events(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let app_id = match require_app(&st, &headers, "register_resource").await {
        Ok(id) => id,
        Err(resp) => return Ok(*resp),
    };

    let value: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid JSON" })),
            )
                .into_response());
        }
    };
    let mut envelope = match validate_envelope(&value) {
        Ok(e) => e,
        Err(errors) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "validation failed", "details": errors })),
            )
                .into_response());
        }
    };

    let forbidden =
        |msg: &str| (StatusCode::FORBIDDEN, Json(json!({ "error": msg }))).into_response();
    if envelope.app_id != app_id {
        return Ok(forbidden("app_id does not match the app token"));
    }
    if st.storage.get_active_app(&app_id).await?.is_none() {
        return Ok(forbidden("the app is not active in the roster"));
    }
    let actor_sub = value
        .get("actor_sub")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    match check_publisher(&st, &envelope.resource.handle, actor_sub).await? {
        // tree は handle の完全一致で引くため、保存は現在の正規形に揃える。
        Ok((publisher, _)) => envelope.resource.handle = publisher.handle.unwrap_or_default(),
        Err(resp) => return Ok(*resp),
    }

    let result = st.event_log.append(&envelope).await?;
    if !result.accepted {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": "conflict", "reason": result.reason.unwrap_or_else(|| "duplicate".into()) })),
        )
            .into_response());
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "accepted": true, "event_id": envelope.event_id })),
    )
        .into_response())
}

// 長さの漏洩も防ぐため、SHA-256 同士を定数時間比較する。
fn check_admin(st: &AppState, headers: &HeaderMap) -> Result<(), Box<Response>> {
    use sha2::{Digest, Sha256};
    let Some(expected) = st.admin_key.as_deref() else {
        return Err(Box::new(
            (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        ));
    };
    let provided = headers
        .get("x-admin-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let eq: bool = {
        use subtle::ConstantTimeEq;
        Sha256::digest(provided.as_bytes())
            .ct_eq(&Sha256::digest(expected.as_bytes()))
            .into()
    };
    if !eq {
        return Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "invalid admin key" })),
            )
                .into_response(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize, Default)]
struct TokenRequest {
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    ttl_days: Option<u32>,
}

async fn issue_token(
    State(st): State<AppState>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let req: TokenRequest = if body.is_empty() {
        TokenRequest::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(_) => {
                return Ok((
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid JSON" })),
                )
                    .into_response());
            }
        }
    };
    let issued = st
        .product_tokens
        .issue(&app_id, &req.scopes, req.ttl_days, req.note)
        .await?;
    tracing::info!(app_id = %app_id, token_id = %issued.token_id, "admin: product-token issued");
    Ok((StatusCode::CREATED, Json(issued)).into_response())
}

async fn rotate_token(
    State(st): State<AppState>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let req: TokenRequest = if body.is_empty() {
        TokenRequest::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };
    let issued = st
        .product_tokens
        .rotate(&app_id, &req.scopes, req.note)
        .await?;
    tracing::info!(app_id = %app_id, token_id = %issued.token_id, "admin: product-token rotated (30d overlap)");
    Ok((StatusCode::CREATED, Json(issued)).into_response())
}

async fn revoke_token(
    State(st): State<AppState>,
    Path((app_id, token_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let revoked = st.product_tokens.revoke(&app_id, &token_id).await?;
    if revoked {
        tracing::info!(app_id = %app_id, token_id = %token_id, "admin: product-token revoked");
        Ok((StatusCode::OK, Json(json!({ "revoked": true }))).into_response())
    } else {
        Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response())
    }
}

async fn list_tokens(
    State(st): State<AppState>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let tokens = st.product_tokens.list(&app_id).await?;
    Ok(Json(json!({ "tokens": tokens })).into_response())
}

// camelCase の誤送信で PUT が URL を消さないよう、未知の field を拒否する。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PutAppRequest {
    name: Option<String>,
    description: Option<String>,
    icon_url: Option<String>,
    home_url: Option<String>,
    login_url: Option<String>,
    manifest_url: Option<String>,
    status: Option<AppStatus>,
}

async fn put_app(
    State(st): State<AppState>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let bad =
        |msg: &str| Ok((StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response());
    let req: PutAppRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => {
            return bad(
                "invalid JSON (status must be pending / active / deregistering / deregistered)",
            );
        }
    };
    if !is_app_id(&app_id) {
        return bad(
            "app_id must be 2-40 chars of a-z, 0-9 and '-', starting with a letter or digit",
        );
    }
    let name = req.name.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() || name.chars().count() > 80 {
        return bad("name is required (1-80 chars)");
    }
    for (field, url) in [
        ("icon_url", &req.icon_url),
        ("home_url", &req.home_url),
        ("login_url", &req.login_url),
        ("manifest_url", &req.manifest_url),
    ] {
        if let Some(u) = url
            && !is_https_url(u)
        {
            return bad(&format!("{field} must be an https:// URL"));
        }
    }
    let entry = AppEntry {
        app_id,
        name: name.to_string(),
        description: req.description.filter(|d| !d.trim().is_empty()),
        icon_url: req.icon_url,
        home_url: req.home_url,
        login_url: req.login_url,
        manifest_url: req.manifest_url,
        status: req.status.unwrap_or(AppStatus::Active),
    };
    st.storage.put_app(&entry).await?;
    tracing::info!(app_id = %entry.app_id, status = ?entry.status, "admin: app roster entry put");
    Ok(Json(entry).into_response())
}

fn is_app_id(s: &str) -> bool {
    let len = s.len();
    (2..=40).contains(&len)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
}

// リンクからスクリプトを実行させないよう、名簿の URL は host 付き https に限る。
fn is_https_url(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub(crate) async fn require_user(
    st: &AppState,
    headers: &HeaderMap,
) -> Result<String, Box<Response>> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    match authenticate(
        st.verifier.as_ref(),
        None,
        bearer,
        None,
        &[PrincipalKind::User],
        &[],
    )
    .await
    {
        Ok(crate::auth::Principal::User { user_id, .. }) => Ok(user_id),
        _ => Err(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            )
                .into_response(),
        )),
    }
}

async fn me(State(st): State<AppState>, headers: HeaderMap) -> Result<Response, AppError> {
    let sub = match require_user(&st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let u = st.storage.ensure_user(&sub).await?;
    Ok(Json(me_json(&st, &u).await?).into_response())
}

async fn delete_me(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    match crate::account::delete_account(&st.storage, &ps.hub, &sub, None).await? {
        crate::account::DeleteAccountResult::Deleted { usr_id } => Ok((
            StatusCode::OK,
            Json(json!({ "deleted": true, "usrId": usr_id })),
        )
            .into_response()),
        crate::account::DeleteAccountResult::AlreadyDeleted => Ok((
            StatusCode::OK,
            Json(json!({ "deleted": true, "alreadyDeleted": true })),
        )
            .into_response()),
    }
}

fn room_fault_response(e: anyhow::Error) -> Result<Response, AppError> {
    if let Some(f) = e.downcast_ref::<crate::storage::RoomFault>() {
        let status = match f {
            crate::storage::RoomFault::BadRequest => StatusCode::BAD_REQUEST,
            crate::storage::RoomFault::Forbidden => StatusCode::FORBIDDEN,
            crate::storage::RoomFault::NotFound => StatusCode::NOT_FOUND,
            crate::storage::RoomFault::Conflict => StatusCode::CONFLICT,
        };
        return Ok((status, Json(json!({ "error": f.to_string() }))).into_response());
    }
    if e.to_string().contains("report rate limit exceeded") {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "report rate limit exceeded", "reason": "rate_limited" })),
        )
            .into_response());
    }
    Err(AppError(e))
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AcceptTermsHttpRequest {
    version: Option<String>,
}

async fn accept_terms_http(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let req: AcceptTermsHttpRequest = if body.is_empty() {
        AcceptTermsHttpRequest::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(_) => {
                return Ok((
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid JSON" })),
                )
                    .into_response());
            }
        }
    };
    let version = req
        .version
        .as_deref()
        .unwrap_or(crate::moderation::CURRENT_TERMS_VERSION);
    let me = st.storage.ensure_user(&sub).await?;
    let updated = match st.storage.accept_terms(&me.usr_id, version).await {
        Ok(Some(u)) => u,
        Ok(None) => return Err(AppError(anyhow::anyhow!("user row vanished"))),
        Err(e) => return room_fault_response(e),
    };
    Ok(Json(me_json(st, &updated).await?).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockUserHttpRequest {
    user: String,
}

async fn list_blocks_http(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let blocked = match st.storage.get_user_by_sub(&sub).await? {
        Some(me) => st.storage.list_blocked_users(&me.usr_id).await?,
        None => Vec::new(),
    };
    Ok(Json(json!({ "blockedUsers": blocked })).into_response())
}

async fn block_user_http(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    Json(req): Json<BlockUserHttpRequest>,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let me = st.storage.ensure_user(&sub).await?;
    let Some(target) = st
        .storage
        .resolve_room_account(&req.user, &me.usr_id)
        .await?
        .filter(|u| u.account_type == "user")
    else {
        return Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response());
    };
    let blocked = match st.storage.block_user(&me.usr_id, &target.usr_id).await {
        Ok(b) => b,
        Err(e) => return room_fault_response(e),
    };
    ps.hub.bump_memberships();
    ps.hub.notify_mailbox();
    Ok((StatusCode::CREATED, Json(blocked)).into_response())
}

async fn unblock_user_http(
    State(ps): State<PresenceState>,
    Path(user): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let Some(me) = st.storage.get_user_by_sub(&sub).await? else {
        return Ok(Json(json!({ "unblocked": false })).into_response());
    };
    let target_id = st
        .storage
        .resolve_room_account(&user, &me.usr_id)
        .await?
        .map(|u| u.usr_id)
        .unwrap_or_else(|| user.trim().to_string());
    let unblocked = st.storage.unblock_user(&me.usr_id, &target_id).await?;
    if unblocked {
        ps.hub.bump_memberships();
        ps.hub.notify_mailbox();
    }
    Ok(Json(json!({ "unblocked": unblocked })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateReportHttpRequest {
    target_kind: String,
    room_id: Option<String>,
    msg_id: Option<String>,
    target_user: Option<String>,
    reason: String,
    detail: Option<String>,
}

async fn create_report_http(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    Json(req): Json<CreateReportHttpRequest>,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let input = crate::storage::ReportInput {
        target_kind: req.target_kind,
        room_id: req.room_id,
        msg_id: req.msg_id,
        target_user: req.target_user,
        reason: req.reason,
        detail: req.detail,
    };
    let (report, created) = {
        // Unison と同様に identity_gate(read) で退会処理・匿名化と直列化する。
        let _read = ps.hub.identity_gate().read().await;
        let caller = resolve_caller(&st.storage, &sub).await?;
        match st
            .storage
            .create_abuse_report(&caller, &std::collections::BTreeSet::new(), input)
            .await
        {
            Ok(r) => r,
            Err(e) => return room_fault_response(e),
        }
    };
    if created {
        st.moderation.notify_report(&report);
    }
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({
            "reportId": report.report_id,
            "status": report.status,
            "createdAt": report.created_at,
            "duplicate": !created,
        })),
    )
        .into_response())
}

#[derive(Debug, Deserialize, Default)]
struct AdminReportsQuery {
    status: Option<String>,
    limit: Option<usize>,
}

async fn admin_list_reports(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<AdminReportsQuery>,
) -> Result<Response, AppError> {
    if let Err(resp) = check_admin(&st, &headers) {
        return Ok(*resp);
    }
    let reports = match st
        .storage
        .list_abuse_reports(q.status.as_deref(), q.limit.unwrap_or(50))
        .await
    {
        Ok(r) => r,
        Err(e) => return room_fault_response(e),
    };
    Ok(Json(json!({ "reports": reports })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdminUpdateReportRequest {
    status: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    resolution_note: Option<Option<String>>,
    #[serde(default)]
    delete_message: bool,
}

async fn admin_update_report(
    State(ps): State<PresenceState>,
    Path(report_id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<AdminUpdateReportRequest>,
) -> Result<Response, AppError> {
    let st = &ps.app;
    if let Err(resp) = check_admin(st, &headers) {
        return Ok(*resp);
    }
    let (report, message_deleted) = match st
        .storage
        .update_abuse_report(
            &report_id,
            crate::storage::ReportUpdate {
                status: req.status,
                resolution_note: req.resolution_note,
                delete_message: req.delete_message,
            },
        )
        .await
    {
        Ok(r) => r,
        Err(e) => return room_fault_response(e),
    };
    if message_deleted {
        ps.hub.notify_mailbox();
    }
    Ok(Json(json!({ "report": report, "messageDeleted": message_deleted })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PatchMeRequest {
    #[serde(default, deserialize_with = "double_option")]
    display_name: Option<Option<String>>,
}

// PATCH の未指定と明示 null を区別し、意図しない削除を防ぐ。
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

async fn patch_me(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let bad =
        |msg: &str| Ok((StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response());
    let req: PatchMeRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => return bad("invalid JSON (only displayName is accepted)"),
    };
    let _identity = ps.hub.identity_gate().write().await;
    let u = st.storage.ensure_user(&sub).await?;
    let Some(display_name) = req.display_name else {
        return Ok(Json(me_json(st, &u).await?).into_response());
    };
    match crate::account::update_display_name(&st.storage, &u, display_name.as_deref()).await {
        Ok(u) => {
            ps.hub
                .update_human_identity(&u.usr_id, u.handle.clone(), u.display_name.clone());
            Ok(Json(me_json(st, &u).await?).into_response())
        }
        Err(e) if e.is::<crate::account::DisplayNameTooLong>() => bad(&e.to_string()),
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimRequest {
    handle: Option<String>,
}

async fn claim_handle(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let req: ClaimRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid JSON" })),
            )
                .into_response());
        }
    };
    let Some(handle) = req.handle.as_deref().and_then(canonical_handle) else {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": crate::account::HANDLE_RULE })),
        )
            .into_response());
    };
    // 規則（初回 claim・改名・30 日固定・取り置き）は account::change_handle 一箇所。ここは HTTP の status に写すだけ。
    use crate::account::HandleChange;
    let _identity = ps.hub.identity_gate().write().await;
    let mine = st.storage.ensure_user(&sub).await?;
    let first_claim = mine.handle.is_none();
    match crate::account::change_handle(&st.storage, mine, Some(&handle)).await? {
        HandleChange::Changed(u) => {
            ps.hub
                .update_human_identity(&u.usr_id, u.handle.clone(), u.display_name.clone());
            let status = if first_claim {
                tracing::info!(handle, usr_id = %u.usr_id, "handle claimed");
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            Ok((status, Json(me_json(st, &u).await?)).into_response())
        }
        HandleChange::Taken => Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": crate::account::HANDLE_TAKEN })),
        )
            .into_response()),
        HandleChange::Cooldown { until } => Ok((
            StatusCode::CONFLICT,
            Json(crate::account::cooldown_json(&until)),
        )
            .into_response()),
        HandleChange::Invalid => Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": crate::account::HANDLE_RULE })),
        )
            .into_response()),
    }
}

async fn me_json(st: &AppState, u: &crate::model::UserEntry) -> anyhow::Result<serde_json::Value> {
    crate::account::me_json(&st.storage, u).await
}

async fn user_by_handle(
    State(st): State<AppState>,
    Path(handle): Path<String>,
) -> Result<Response, AppError> {
    let not_found =
        || Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response());
    let Some(h) = canonical_handle(strip_handle(&handle)) else {
        return not_found();
    };
    match st.storage.get_user_by_handle(&h).await? {
        Some(u) => match u.public() {
            Some(p) => Ok(Json(p).into_response()),
            None => not_found(),
        },
        None => match st
            .storage
            .resolve_moved_handle(&h)
            .await?
            .and_then(|u| u.public())
        {
            Some(p) => {
                let mut body = serde_json::to_value(&p)?;
                body["movedFrom"] = json!(h);
                // 301 の取り置きは 100 日期限・奪還があるため、no-store で固定化を防ぐ。
                Ok((
                    StatusCode::MOVED_PERMANENTLY,
                    [
                        (header::LOCATION, format!("/v1/users/@{}", p.handle)),
                        (header::CACHE_CONTROL, "no-store".to_string()),
                    ],
                    Json(body),
                )
                    .into_response())
            }
            None => not_found(),
        },
    }
}

async fn my_publishers(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let sub = match require_user(&st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let me = st.storage.ensure_user(&sub).await?;
    let list = crate::account::publishers_json(&st.storage, &me, false).await?;
    Ok(Json(json!({ "publishers": list })).into_response())
}

async fn publications_of(
    State(st): State<AppState>,
    Path(handle): Path<String>,
) -> Result<Response, AppError> {
    let not_found =
        || Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response());
    let Some(h) = canonical_handle(strip_handle(&handle)) else {
        return not_found();
    };
    let Some(u) = st.storage.get_user_by_handle(&h).await? else {
        return match st
            .storage
            .resolve_moved_handle(&h)
            .await?
            .and_then(|u| u.handle)
        {
            Some(new) => Ok((
                StatusCode::MOVED_PERMANENTLY,
                [
                    (header::LOCATION, format!("/v1/users/@{new}/publications")),
                    (header::CACHE_CONTROL, "no-store".to_string()),
                ],
            )
                .into_response()),
            None => not_found(),
        };
    };
    if u.public().is_none() {
        return not_found();
    }
    let list: Vec<_> = st
        .storage
        .list_publications(&u.usr_id)
        .await?
        .iter()
        .map(|p| crate::account::publication_view(&h, p))
        .collect();
    Ok(Json(json!({ "handle": h, "publications": list })).into_response())
}

const PUBLICATION_SCOPE: &str = "register_publication";

pub(crate) async fn require_app(
    st: &AppState,
    headers: &HeaderMap,
    scope: &str,
) -> Result<String, Box<Response>> {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok());
    let app_token = headers.get("x-app-token").and_then(|v| v.to_str().ok());
    match authenticate(
        st.verifier.as_ref(),
        Some(&st.product_tokens),
        bearer,
        app_token,
        &[PrincipalKind::App],
        &[scope.to_string()],
    )
    .await
    {
        Ok(crate::auth::Principal::App { app_id, .. }) => Ok(app_id),
        Err(AuthError::InsufficientScope { missing }) => Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "insufficient scope", "missing_scopes": missing })),
            )
                .into_response(),
        )),
        Err(AuthError::Unavailable) => Err(Box::new(db_unavailable())),
        _ => Err(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            )
                .into_response(),
        )),
    }
}

/// どれか 1 つの scope を持つ app token を受ける（scope 不足は最後の 403 を返す）。
pub(crate) async fn require_app_any(
    st: &AppState,
    headers: &HeaderMap,
    scopes: &[&str],
) -> Result<String, Box<Response>> {
    let mut last = None;
    for scope in scopes {
        match require_app(st, headers, scope).await {
            Ok(app) => return Ok(app),
            Err(resp) if resp.status() == StatusCode::FORBIDDEN => last = Some(resp),
            Err(resp) => return Err(resp),
        }
    }
    Err(last.unwrap_or_else(|| {
        Box::new(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "insufficient scope" })),
            )
                .into_response(),
        )
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PutPublicationRequest {
    // actor_sub はアプリが本人確認して添える値であり、Hub はアプリの product token を検証する。
    actor_sub: String,
    url: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeletePublicationQuery {
    actor_sub: String,
}

pub(crate) async fn check_publisher(
    st: &AppState,
    handle: &str,
    actor_sub: &str,
) -> Result<Result<(crate::model::UserEntry, String), Box<Response>>, AppError> {
    let err = |status: StatusCode, msg: &str, reason: &str| {
        Err(Box::new(
            (status, Json(json!({ "error": msg, "reason": reason }))).into_response(),
        ))
    };
    let Some(h) = canonical_handle(strip_handle(handle)) else {
        return Ok(err(
            StatusCode::NOT_FOUND,
            "publisher not found",
            "no_publisher",
        ));
    };
    // 索引は usr_id に付くため、旧 handle からの削除も現在の名義へ解決する。
    let publisher = st.storage.handle_holder(&h).await?;
    let Some(publisher) = publisher.filter(|u| u.public().is_some()) else {
        return Ok(err(
            StatusCode::NOT_FOUND,
            "publisher not found",
            "no_publisher",
        ));
    };
    if actor_sub.is_empty() {
        return Ok(err(
            StatusCode::BAD_REQUEST,
            "actorSub is required",
            "no_actor",
        ));
    }
    // アプリ入力で名簿を増やさないよう、既存の人だけを名義の候補にする。
    let Some(actor) = st.storage.get_user_by_sub(actor_sub).await? else {
        return Ok(err(
            StatusCode::FORBIDDEN,
            "the actor cannot publish under this handle",
            "not_member",
        ));
    };
    let allowed = if publisher.is_organization() {
        st.storage
            .membership_role(&publisher.usr_id, &actor.usr_id)
            .await?
            .is_some_and(|r| crate::model::role_can_publish(&r))
    } else {
        publisher.usr_id == actor.usr_id
    };
    if !allowed {
        return Ok(err(
            StatusCode::FORBIDDEN,
            "the actor cannot publish under this handle",
            "not_member",
        ));
    }
    Ok(Ok((publisher, actor.usr_id)))
}

// 読む側で host が変わる生 URL を残さないよう、保存と Location は正規化済みの値に限る。
pub(crate) fn app_url(url: &str, app: &AppEntry) -> Option<String> {
    let u = reqwest::Url::parse(url).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
    {
        return None;
    }
    let host = u.host_str().map(str::to_ascii_lowercase)?;
    let mut allowed: Vec<String> = Vec::new();
    for base in [app.home_url.as_deref(), app.login_url.as_deref()]
        .into_iter()
        .flatten()
    {
        if let Some(h) = reqwest::Url::parse(base)
            .ok()
            .and_then(|b| b.host_str().map(str::to_ascii_lowercase))
        {
            if let Some((_, parent)) = h.split_once('.')
                && parent.contains('.')
            {
                allowed.push(parent.to_string());
            }
            allowed.push(h);
        }
    }
    let normalized = u.as_str().to_string();
    (allowed.contains(&host) && normalized.len() <= 2048).then_some(normalized)
}

// プランの可否はアプリが判断し、Hub は名義と案内先 host を検証する。
async fn put_publication(
    State(st): State<AppState>,
    Path((handle, slug)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let app_id = match require_app(&st, &headers, PUBLICATION_SCOPE).await {
        Ok(a) => a,
        Err(resp) => return Ok(*resp),
    };
    let bad =
        |msg: &str| Ok((StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response());
    let req: PutPublicationRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => return bad("invalid JSON (actorSub, url, title)"),
    };
    let (publisher, actor) = match check_publisher(&st, &handle, &req.actor_sub).await? {
        Ok(v) => v,
        Err(resp) => return Ok(*resp),
    };
    let Some(slug) = crate::model::canonical_slug(&slug) else {
        return bad("slug must match ^[a-z0-9][a-z0-9-]{0,62}$ and not be reserved");
    };
    if st.storage.all_app_ids().await?.contains(&slug) {
        return bad("slug is an app id (reserved for the app tree)");
    }
    let Some(app) = st.storage.get_active_app(&app_id).await? else {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "the app is not active in the roster" })),
        )
            .into_response());
    };
    let Some(url) = app_url(&req.url, &app) else {
        return bad("url must be https on the app's own host");
    };
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    if title.as_ref().is_some_and(|t| t.chars().count() > 120) {
        return bad("title must be 120 characters or fewer");
    }
    if let Some(existing) = st.storage.get_publication(&publisher.usr_id, &slug).await?
        && existing.app_id != app_id
    {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": "the slug belongs to another app" })),
        )
            .into_response());
    }
    let p = crate::model::Publication {
        publisher_usr_id: publisher.usr_id.clone(),
        slug: slug.clone(),
        url,
        title,
        app_id,
        updated_at: None,
    };
    let created = match st.storage.put_publication(&p, &actor).await {
        Ok(created) => created,
        Err(e)
            if matches!(
                e.downcast_ref::<crate::storage::RoomFault>(),
                Some(crate::storage::RoomFault::Forbidden)
            ) =>
        {
            return Ok((
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "the actor cannot publish under this handle",
                    "reason": "not_member",
                })),
            )
                .into_response());
        }
        Err(e) => return Err(e.into()),
    };
    let handle = publisher.handle.clone().unwrap_or_default();
    tracing::info!(handle, slug, created, "publication registered");
    let saved = st
        .storage
        .get_publication(&publisher.usr_id, &slug)
        .await?
        .ok_or_else(|| anyhow::anyhow!("publication vanished right after put"))?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((
        status,
        Json(crate::account::publication_view(&handle, &saved)),
    )
        .into_response())
}

async fn delete_publication(
    State(st): State<AppState>,
    Path((handle, slug)): Path<(String, String)>,
    Query(q): Query<DeletePublicationQuery>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let app_id = match require_app(&st, &headers, PUBLICATION_SCOPE).await {
        Ok(a) => a,
        Err(resp) => return Ok(*resp),
    };
    let (publisher, _actor) = match check_publisher(&st, &handle, &q.actor_sub).await? {
        Ok(v) => v,
        Err(resp) => return Ok(*resp),
    };
    let not_found =
        || Ok((StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response());
    let Some(slug) = crate::model::canonical_slug(&slug) else {
        return not_found();
    };
    let Some(existing) = st.storage.get_publication(&publisher.usr_id, &slug).await? else {
        return not_found();
    };
    if existing.app_id != app_id {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": "the slug belongs to another app" })),
        )
            .into_response());
    }
    st.storage
        .delete_publication(&publisher.usr_id, &slug)
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Clone)]
struct PresenceState {
    app: AppState,
    hub: PresenceHub,
}

fn presence_error(e: PresenceError) -> Response {
    let status = match e {
        PresenceError::BadRequest(_) => StatusCode::BAD_REQUEST,
        PresenceError::Forbidden(_) => StatusCode::FORBIDDEN,
    };
    (status, Json(json!({ "error": e.to_string() }))).into_response()
}

// HTTP ではクエリやヘッダの node_id を verified_machines に入れない（自己申告は machine 共有の根拠にならない）。
async fn presence_viewer(
    st: &AppState,
    headers: &HeaderMap,
) -> Result<Result<ViewerContext, Response>, AppError> {
    if !headers.contains_key(header::AUTHORIZATION) {
        return Ok(Ok(ViewerContext::anonymous()));
    }
    let sub = match require_user(st, headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(Err(*resp)),
    };
    let Some(caller) = crate::presence::resolve_existing_caller(&st.storage, &sub).await? else {
        return Ok(Ok(ViewerContext::anonymous()));
    };
    Ok(Ok(caller.viewer(Default::default())))
}

#[derive(Debug, Deserialize)]
struct PresenceQuery {
    kind: Option<String>,
}

fn presence_kind_filter(q: &PresenceQuery) -> Result<Option<PresenceKind>, Box<Response>> {
    match q.kind.as_deref() {
        None => Ok(None),
        Some(k) => PresenceKind::parse(k).map(Some).ok_or_else(|| {
            Box::new(presence_error(PresenceError::BadRequest(
                "kind must be 'human', 'machine' or 'club-field'".into(),
            )))
        }),
    }
}

async fn put_presence(
    State(ps): State<PresenceState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let req: PresenceRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            return Ok(presence_error(PresenceError::BadRequest(format!(
                "invalid JSON: {e}"
            ))));
        }
    };
    let _identity = ps.hub.identity_gate().read().await;
    let caller = resolve_caller(&st.storage, &sub).await?;
    let input = match resolve_upsert(
        &st.storage,
        &caller,
        req,
        &std::collections::BTreeSet::new(),
    )
    .await?
    {
        Ok(i) => i,
        Err(e) => return Ok(presence_error(e)),
    };
    if let Err(e) = check_machine_owner(&st.storage, &caller, &input).await? {
        return Ok(presence_error(e));
    }
    match ps.hub.upsert(input, Session::Lease) {
        Ok(card) => Ok(Json(card).into_response()),
        Err(e) => Ok(presence_error(e)),
    }
}

async fn delete_presence(
    State(ps): State<PresenceState>,
    Path((kind, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let st = &ps.app;
    let sub = match require_user(st, &headers).await {
        Ok(s) => s,
        Err(resp) => return Ok(*resp),
    };
    let Some(kind) = PresenceKind::parse(&kind) else {
        return Ok(presence_error(PresenceError::BadRequest(
            "kind must be 'human', 'machine' or 'club-field'".into(),
        )));
    };
    let Some(caller) = crate::presence::resolve_existing_caller(&st.storage, &sub).await? else {
        return Ok(Json(json!({ "removed": false })).into_response());
    };
    match ps.hub.leave(kind, &id, |owner| caller.can_act_for(owner)) {
        Ok(removed) => Ok(Json(json!({ "removed": removed })).into_response()),
        Err(e) => Ok(presence_error(e)),
    }
}

async fn list_presence(
    State(ps): State<PresenceState>,
    Query(q): Query<PresenceQuery>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let kind = match presence_kind_filter(&q) {
        Ok(k) => k,
        Err(resp) => return Ok(*resp),
    };
    let viewer = match presence_viewer(&ps.app, &headers).await? {
        Ok(v) => v,
        Err(resp) => return Ok(resp),
    };
    Ok(Json(json!({ "presence": ps.hub.list_visible(&viewer, kind) })).into_response())
}

async fn presence_events(
    State(ps): State<PresenceState>,
    Query(q): Query<PresenceQuery>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use std::collections::VecDeque;

    let kind = match presence_kind_filter(&q) {
        Ok(k) => k,
        Err(resp) => return Ok(*resp),
    };
    let version = ps.hub.membership_version();
    let viewer = match presence_viewer(&ps.app, &headers).await? {
        Ok(v) => v,
        Err(resp) => return Ok(resp),
    };
    let event = |name: &str, data: serde_json::Value| {
        Event::default()
            .event(name)
            .json_data(data)
            .unwrap_or_else(|_| Event::default().event(name))
    };
    let sub = ps.hub.subscribe(kind);
    let stream = futures_util::stream::unfold(
        (sub, viewer, version, VecDeque::new(), false),
        move |(mut sub, mut viewer, mut version, mut pending, mut started)| {
            let ps = ps.clone();
            async move {
                loop {
                    if version != ps.hub.membership_version() {
                        if crate::presence::refresh_memberships(
                            &ps.app.storage,
                            &ps.hub,
                            &mut viewer,
                            &mut version,
                        )
                        .await
                        .is_err()
                        {
                            return None;
                        }
                        pending.clear();
                        if started {
                            pending.extend(sub.pending_events(&viewer));
                        }
                    }
                    if !started {
                        let ev = event("snapshot", json!({"presence":sub.snapshot(&viewer)}));
                        started = true;
                        return Some((
                            Ok::<_, std::convert::Infallible>(ev),
                            (sub, viewer, version, pending, started),
                        ));
                    }
                    if let Some(e) = pending.pop_front() {
                        let ev = event(e.name(), e.payload());
                        sub.event_sent(&e);
                        return Some((
                            Ok::<_, std::convert::Infallible>(ev),
                            (sub, viewer, version, pending, started),
                        ));
                    }
                    sub.changed().await;
                    if crate::presence::refresh_memberships(
                        &ps.app.storage,
                        &ps.hub,
                        &mut viewer,
                        &mut version,
                    )
                    .await
                    .is_err()
                    {
                        return None;
                    }
                    pending.extend(sub.pending_events(&viewer));
                }
            }
        },
    );
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::StubVerifier;
    use crate::db::connect_mem;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn router() -> (Router, crate::db::Db) {
        let db = connect_mem("chronista", "app-tests").await.unwrap();
        let r = build_router(AppState {
            storage: Storage::new(db.clone()),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db.clone()),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        });
        (r, db)
    }

    async fn get(r: &Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let resp = r
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn deep_health_turns_503_when_the_database_is_down_and_shallow_stays_200() {
        let (r, db) = router().await;
        for uri in ["/health", "/health/deep"] {
            let (status, v) = get(&r, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert_eq!(v["status"], "ok");
            assert_eq!(v["db"]["ok"], true);
        }
        db.record(Err(anyhow::anyhow!("Session not found: 47a7bd1b")));
        let (status, v) = get(&r, "/health/deep").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["status"], "degraded");
        assert_eq!(v["db"]["ok"], false);
        assert_eq!(v["db"]["lastError"], "session");
        let (status, v) = get(&r, "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["db"]["ok"], false);
        db.check().await;
        let (status, v) = get(&r, "/health/deep").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["db"]["lastError"], "session");
    }

    #[test]
    fn database_errors_are_503_with_retry_after_and_others_stay_500() {
        let resp = AppError(anyhow::anyhow!("Session not found: 47a7bd1b")).into_response();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(resp.headers()[header::RETRY_AFTER], "5");
        assert!(resp.extensions().get::<DbUnavailable>().is_some());
        let resp = AppError(anyhow::anyhow!("Parse error")).into_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(resp.extensions().get::<DbUnavailable>().is_none());
    }
}
