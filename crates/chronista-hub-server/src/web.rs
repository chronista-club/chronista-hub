//! hub.chronista.club の Web 面（`/`・`/remote`・`/start`・`/settings`・`/persona`・`/@{handle}`）と、ブラウザの Unison 入口 `GET /unison`。
//!
//! どのページも同じ Creo UI シェル（`apps/hub-web`、`CUEdgeShell` 基盤）を返す。シェルは
//! - JS 無しでも読める SSR の中身を `#root` の初期内容に持ち、
//! - ページの材料を `<script id="hub-cfg" type="application/json">` に置き（`<` は `\u003c`）、
//! - 実行する JS / CSS は同一オリジンの `/assets/app.<hash>.{js,css}` だけ（CSP `script-src 'self'`）。
//!
//! 画面のデータはブラウザが `/unison`（WebSocket Mux、または WebTransport）で Unison から取る。
//! mem_1Ci23Fpwx2Mv5W1ZM6PRsH

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRequestParts, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt, future};
use serde_json::{Map, Value, json};
use unison::ProtocolServer;
use unison::network::websocket::{
    MAX_MUX_FRAME_SIZE, MuxRole, WEBSOCKET_SUBPROTOCOL, WebSocketMuxConn,
};

use crate::app::AppState;

mod assets {
    include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));
}

/// Web 面で露出する機能フラグ（既定はすべて `false`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WebFeatures {
    pub fields: bool,
}

impl<S> FromRequestParts<S> for WebFeatures
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<WebFeatures>()
            .copied()
            .unwrap_or_default())
    }
}

/// ページの材料。`ssr` はエスケープ済みの HTML 断片。
pub(crate) struct Shell {
    pub status: StatusCode,
    pub route: Value,
    pub title: String,
    pub description: String,
    pub og_type: &'static str,
    pub path: Option<String>,
    pub ssr: String,
    pub features: WebFeatures,
    pub extra: Map<String, Value>,
}

impl Shell {
    pub fn new(status: StatusCode, route: Value, title: impl Into<String>) -> Self {
        Self {
            status,
            route,
            title: title.into(),
            description: "Chronista Hub".into(),
            og_type: "website",
            path: None,
            ssr: String::new(),
            features: WebFeatures::default(),
            extra: Map::new(),
        }
    }

    pub fn with_features(mut self, features: WebFeatures) -> Self {
        self.features = features;
        self
    }
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// `</script>` 脱出と HTML コメント・CDATA の解釈を防ぐため、`<` を逃がした JSON。
fn json_island(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c")
}

/// `scheme://host[:port]` だけを取り出す。CSP の source に混ぜるので、それ以外の文字は拒む。
fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "https" | "http" | "wss" | "ws") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
    ok.then(|| format!("{scheme}://{host}"))
}

pub(crate) fn csp(st: &AppState) -> String {
    let mut connect = vec!["'self'".to_string()];
    if let Some(s) = st.settings.as_ref() {
        // 古い Safari は 'self' を ws(s) に広げないので、公開 URL の wss を明示する。
        if let Some(o) = origin(&s.public_url) {
            connect.push(
                o.replacen("https://", "wss://", 1)
                    .replacen("http://", "ws://", 1),
            );
        }
    }
    if let Some(o) = origin(&st.issuer) {
        connect.push(o);
    }
    if let Some(o) = st
        .settings
        .as_ref()
        .and_then(|s| s.web_transport_url.as_deref())
        .and_then(origin)
    {
        connect.push(o);
    }
    format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' https: data:; \
         font-src 'self' data:; connect-src {}; form-action 'self'; base-uri 'none'; \
         frame-ancestors 'none'",
        connect.join(" ")
    )
}

fn cfg(st: &AppState, shell: &Shell) -> Value {
    let auth = st.settings.as_ref().map(|s| {
        json!({
            "issuer": st.issuer,
            "clientId": s.client_id,
            "audience": s.audience,
            // Creo ID に登録済みの戻り先は /settings。戻ったあと returnTo へ移る。
            "redirectUri": format!("{}/settings", s.public_url),
        })
    });
    let mut v = json!({
        "route": shell.route,
        "auth": auth,
        "unison": {
            "websocketPath": "/unison",
            "webTransportUrl": st.settings.as_ref().and_then(|s| s.web_transport_url.clone()),
        },
        "features": {
            "fields": shell.features.fields,
        },
        "version": st.version,
    });
    for (k, x) in &shell.extra {
        v[k] = x.clone();
    }
    v
}

pub(crate) async fn render(st: &AppState, mut shell: Shell) -> Response {
    // 正常系の画面（`page != "message"`）では upEdge（Creo Apps ダイレクトセレクト）から `/remote` へ飛べるよう名簿を注入する。
    // `/start?iss=<unknown>` 等の拒否・案内メッセージページにはアプリのログイン口を出さない。
    if shell.route["page"] != "message"
        && !shell.extra.contains_key("apps")
        && let Ok(apps) = st.storage.list_active_apps().await
    {
        shell
            .extra
            .insert("apps".into(), crate::start::apps_json(&apps));
    }
    let title = escape(&shell.title);
    let description = escape(&shell.description);
    let og_url = match (st.settings.as_ref(), shell.path.as_deref()) {
        (Some(s), Some(p)) => format!(
            "<meta property=\"og:url\" content=\"{}\">",
            escape(&format!("{}{p}", s.public_url))
        ),
        _ => String::new(),
    };
    let body = format!(
        "<!doctype html><html lang=\"ja\" data-theme=\"oldschool-dark\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title} — Chronista Hub</title>\
         <meta name=\"description\" content=\"{description}\">\
         <meta property=\"og:title\" content=\"{title}\">\
         <meta property=\"og:description\" content=\"{description}\">\
         <meta property=\"og:type\" content=\"{og_type}\">\
         <meta property=\"og:site_name\" content=\"Chronista Hub\">{og_url}\
         <link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"/assets/{favicon}\">\
         <link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"/assets/{apple_touch_icon}\">\
         <link rel=\"stylesheet\" href=\"/assets/{css}\">\
         <script type=\"module\" src=\"/assets/{js}\"></script></head>\
         <body><div id=\"root\"><main class=\"hub-ssr\">{ssr}</main></div>\
         <script id=\"hub-cfg\" type=\"application/json\">{cfg}</script></body></html>",
        og_type = shell.og_type,
        css = assets::APP_CSS,
        js = assets::APP_JS,
        favicon = assets::FAVICON,
        apple_touch_icon = assets::APPLE_TOUCH_ICON,
        ssr = shell.ssr,
        cfg = json_island(&cfg(st, &shell)),
    );
    let mut resp = (
        shell.status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response();
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&csp(st)) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    resp
}

pub(crate) async fn not_found(st: &AppState, features: WebFeatures) -> Response {
    let mut shell = Shell::new(
        StatusCode::NOT_FOUND,
        json!({ "page": "notFound" }),
        "見つかりません",
    )
    .with_features(features);
    shell.ssr = "<h1>見つかりません</h1><p>指定された URL は存在しません。</p>\
                 <p><a href=\"/\">トップへ戻る</a></p>"
        .into();
    render(st, shell).await
}

fn wants_html(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("text/html"))
}

async fn top_shell(st: &AppState, features: WebFeatures, path: &str) -> Response {
    let mut shell = Shell::new(StatusCode::OK, json!({ "page": "top" }), "Chronista Hub")
        .with_features(features);
    shell.path = Some(path.into());
    shell.ssr = format!(
        "<h1>Chronista Hub</h1><p class=\"note\">status: ok · v{}</p>\
         <p><a href=\"/settings\">設定 / ログイン</a></p>",
        escape(&st.version)
    );
    render(st, shell).await
}

/// `/`: ブラウザには Hub トップ（未ログインは稼働ステータス＋ログイン、ログイン済みは自分の Hub）、それ以外（監視・SDK）には従来の `{ service, version }`。
pub async fn top(
    State(st): State<AppState>,
    features: WebFeatures,
    headers: HeaderMap,
) -> Response {
    let mut resp = top_by_accept(&st, features, &headers).await;
    // 同じ URL が Accept で HTML と JSON を出し分けるので、共有キャッシュに混ぜさせない。
    resp.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept"));
    resp
}

async fn top_by_accept(st: &AppState, features: WebFeatures, headers: &HeaderMap) -> Response {
    if !wants_html(headers) {
        return axum::Json(json!({ "service": st.service, "version": st.version })).into_response();
    }
    top_shell(st, features, "/").await
}

/// `/remote`: Creo Apps 共通の WebUI（Remote Screen）用エンドポイント。Accept に依らず常に Web シェルを返す。
pub async fn remote(State(st): State<AppState>, features: WebFeatures) -> Response {
    top_shell(&st, features, "/remote").await
}

/// `/assets/{name}`: ビルド時に埋め込んだファイルだけを返す（ファイル名に hash が入るので immutable）。
pub async fn asset(Path(name): Path<String>) -> Response {
    match assets::ASSETS.iter().find(|(n, _, _)| *n == name) {
        Some((_, ctype, bytes)) => (
            [
                (header::CONTENT_TYPE, *ctype),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- GET /unison: WebSocket Mux（unison-mux.v1）を raw QUIC と同じ ProtocolServer へ ----

/// 無通信の半開き接続を切るための Ping 間隔と、何も届かなくなってから切るまでの上限。
/// WebTransport / raw QUIC の keepalive 10s・idle 60s と同じ桁（design/websocket-mux.md §4.2）。
const PING_EVERY: Duration = Duration::from_secs(20);
const IDLE_LIMIT: Duration = Duration::from_secs(60);
/// Mux から WebSocket writer への待ち行列（Mux 側に 1 MiB の送信 budget があるので小さくてよい）。
const OUTBOUND_QUEUE: usize = 64;

pub fn unison_router(server: Arc<ProtocolServer>) -> Router {
    Router::new()
        .route("/unison", get(unison_ws))
        .with_state(server)
}

async fn unison_ws(State(server): State<Arc<ProtocolServer>>, req: Request) -> Response {
    let (mut parts, _) = req.into_parts();
    // Caddy 配下では前段の address になる（Unison 側では log にしか使わない）。
    let remote = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
        .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0)));
    let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => ws,
        Err(rejection) => return rejection.into_response(),
    };
    let ws = ws
        .protocols([WEBSOCKET_SUBPROTOCOL])
        .max_message_size(MAX_MUX_FRAME_SIZE)
        .max_frame_size(MAX_MUX_FRAME_SIZE);
    // axum は提示が無くても upgrade するので、wire の版を名乗らない client はここで断る。
    if ws.selected_protocol().is_none() {
        return (
            StatusCode::BAD_REQUEST,
            format!("Sec-WebSocket-Protocol: {WEBSOCKET_SUBPROTOCOL} required"),
        )
            .into_response();
    }
    ws.on_upgrade(move |socket| serve_socket(server, socket, remote))
}

async fn serve_socket(server: Arc<ProtocolServer>, socket: WebSocket, remote: SocketAddr) {
    let (mut ws_tx, ws_rx) = socket.split();
    let born = tokio::time::Instant::now();
    let last_seen = Arc::new(AtomicU64::new(0));
    let (dead_tx, dead_rx) = tokio::sync::oneshot::channel::<()>();

    let seen = Arc::clone(&last_seen);
    let incoming = ws_rx
        .inspect(move |_| seen.store(born.elapsed().as_millis() as u64, Ordering::Relaxed))
        .filter_map(|m| {
            future::ready(match m {
                Ok(Message::Binary(b)) => Some(Ok(b)),
                // Text は wire 仕様外 → 接続を閉じる。
                Ok(Message::Text(_)) => Some(Err("text frame is not part of unison-mux.v1")),
                Ok(_) => None,
                Err(_) => Some(Err("websocket transport error")),
            })
        })
        // writer が idle で諦めたら受信側も終える（半開きで Mux が待ち続けないように）。
        .take_until(dead_rx);

    let (out_tx, mut out_rx) = futures_channel::mpsc::channel::<Bytes>(OUTBOUND_QUEUE);
    let writer = async move {
        let mut ping = tokio::time::interval(PING_EVERY);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ping.tick().await;
        loop {
            tokio::select! {
                frame = out_rx.next() => match frame {
                    Some(b) => {
                        if ws_tx.send(Message::Binary(b)).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                },
                _ = ping.tick() => {
                    let idle = born.elapsed().saturating_sub(Duration::from_millis(
                        last_seen.load(Ordering::Relaxed),
                    ));
                    if idle > IDLE_LIMIT {
                        tracing::debug!(%remote, "unison websocket idle; closing");
                        break;
                    }
                    if ws_tx.send(Message::Ping(Bytes::new())).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = ws_tx.close().await;
        let _ = dead_tx.send(());
    };
    tokio::spawn(writer);

    let conn = WebSocketMuxConn::new(incoming, out_tx, remote, MuxRole::Server);
    if let Err(e) = server.serve_connection(Arc::new(conn)).await {
        tracing::debug!(%remote, error = %e, "unison websocket session ended");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_keeps_scheme_host_port_and_rejects_csp_breakers() {
        assert_eq!(
            origin("https://id.creo-memories.in/").as_deref(),
            Some("https://id.creo-memories.in")
        );
        assert_eq!(
            origin("https://hub.chronista.club:4433/x?y").as_deref(),
            Some("https://hub.chronista.club:4433")
        );
        assert_eq!(origin("https://evil.example; script-src *"), None);
        assert_eq!(origin("javascript:alert(1)"), None);
        assert_eq!(origin("ftp://x"), None);
    }

    #[test]
    fn json_island_never_contains_a_raw_less_than() {
        let s = json_island(&json!({ "x": "</script><!--" }));
        assert!(!s.contains('<'), "{s}");
        let back: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(back["x"], "</script><!--");
    }

    #[test]
    fn escape_covers_attribute_quotes() {
        assert_eq!(
            escape("<a href=\"x\">'&"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;"
        );
    }
}
