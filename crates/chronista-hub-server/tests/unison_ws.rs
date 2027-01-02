// mem_1Ci23Fpwx2Mv5W1ZM6PRsH — ブラウザの Unison 入口 `GET /unison`（WebSocket Mux、subprotocol `unison-mux.v1`）。
// raw QUIC と同じ `Arc<ProtocolServer>` に合流し、Guest でも公開玄関と公開 Room の stream が読めることを実 TCP で確かめる。
mod common;

use std::net::SocketAddr;
use std::{path::Path, sync::Arc, time::Duration};

use base64::Engine;
use bytes::Bytes;
use chronista_hub_server::{
    app::{AppState, build_router_with_presence},
    auth::StubVerifier,
    config::{SettingsConfig, UnisonCert},
    db::run_pending_migrations,
    event_log::EventLog,
    presence::PresenceHub,
    product_token::ProductTokenStore,
    storage::Storage,
    unison_server::{build_protocol_server, listen_web_transport_with_addr},
    web::unison_router,
};
use futures_util::{SinkExt, StreamExt, future};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, header};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tower::ServiceExt;
use unison::network::frame::{FRAME_TYPE_PROTOCOL, read_typed_frame, write_typed_frame};
use unison::network::websocket::{MuxRole, WEBSOCKET_SUBPROTOCOL, WebSocketMuxConn};
use unison::network::{MessageType, ProtocolMessage, UnisonChannel, UnisonConn, UnisonStream};
use unison::packet::UnisonPacket;

const WAIT: Duration = Duration::from_secs(10);
const MAKO: &str = "usr_K8r5vy1usBGWuXd4";

async fn within<T>(fut: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, fut).await.expect("timed out")
}

fn jwt(sub: &str) -> String {
    let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
    format!(
        "{}.{}.sig",
        b64(r#"{"alg":"none"}"#),
        b64(&json!({ "sub": sub }).to_string())
    )
}

struct Hub {
    addr: SocketAddr,
    st: Storage,
}

async fn hub(name: &str) -> Hub {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    let st = Storage::new(db.clone());
    let presence = PresenceHub::default();
    let server = build_protocol_server(Arc::new(StubVerifier), true, st.clone(), presence.clone())
        .await
        .unwrap();
    let app = build_router_with_presence(
        AppState {
            storage: st.clone(),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db),
            admin_key: None,
            issuer: "https://id.creo-memories.in/".into(),
            settings: None,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        },
        presence,
    )
    .merge(unison_router(server));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Hub { addr, st }
}

async fn dial(addr: SocketAddr) -> Arc<WebSocketMuxConn> {
    let mut req = format!("ws://{addr}/unison").into_client_request().unwrap();
    req.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static(WEBSOCKET_SUBPROTOCOL),
    );
    let tcp = TcpStream::connect(addr).await.unwrap();
    let (ws, resp) = within(tokio_tungstenite::client_async(req, tcp))
        .await
        .unwrap();
    assert_eq!(
        resp.headers().get(header::SEC_WEBSOCKET_PROTOCOL).unwrap(),
        WEBSOCKET_SUBPROTOCOL
    );
    let (sink, stream) = ws.split();
    let incoming = stream.filter_map(|m| {
        future::ready(match m {
            Ok(Message::Binary(b)) => Some(Ok(b)),
            Ok(_) => None,
            Err(e) => Some(Err(e.to_string())),
        })
    });
    let outgoing = sink.with(|b: Bytes| future::ready(Ok::<_, WsError>(Message::Binary(b))));
    let conn = Arc::new(WebSocketMuxConn::new(
        incoming,
        outgoing,
        addr,
        MuxRole::Client,
    ));
    // 接続直後に server が開く __identity stream を読む。
    let (_s, mut id_recv) = within(conn.accept_bi()).await.unwrap();
    let (_, body) = within(read_typed_frame(&mut id_recv)).await.unwrap();
    let identity = ProtocolMessage::from_frame(&UnisonPacket::from_bytes(&body).unwrap()).unwrap();
    assert_eq!(identity.method, "__identity");
    conn
}

async fn open(conn: &WebSocketMuxConn, name: &str) -> UnisonChannel {
    let (mut send, mut recv) = within(conn.open_bi()).await.unwrap();
    let open = ProtocolMessage::new_with_json(
        1,
        format!("__channel:{name}"),
        MessageType::Request,
        json!({}),
    )
    .unwrap()
    .into_frame()
    .unwrap()
    .to_bytes();
    write_typed_frame(&mut send, FRAME_TYPE_PROTOCOL, &open)
        .await
        .unwrap();
    let (_, body) = within(read_typed_frame(&mut recv)).await.unwrap();
    let ack = ProtocolMessage::from_frame(&UnisonPacket::from_bytes(&body).unwrap()).unwrap();
    assert_eq!(ack.msg_type, MessageType::Response, "open {name}");
    UnisonChannel::new(UnisonStream::from_streams(0, name.into(), send, recv))
}

async fn call(ch: &UnisonChannel, method: &str, payload: Value) -> Value {
    within(ch.request(method, &payload)).await.unwrap()
}

async fn authenticate(conn: &WebSocketMuxConn, sub: &str) {
    let auth = open(conn, "unison.auth").await;
    let credential: Vec<u8> = jwt(sub).into_bytes();
    let r = call(&auth, "Authenticate", json!({ "credential": credential })).await;
    assert_eq!(r["ok"], true, "{r}");
}

#[tokio::test]
async fn guests_read_the_front_door_and_a_public_room_stream_over_websocket() {
    let h = hub("ws_guest_stream").await;
    let guest = dial(h.addr).await;

    let fd = open(&guest, "frontdoor").await;
    let door = call(&fd, "GetFrontDoor", json!({ "handle": "anycreative" })).await;
    assert_eq!(door["handle"], "anycreative", "{door}");
    assert_eq!(door["accountType"], "organization");
    assert!(door["isFollowing"].is_null(), "guest: {door}");
    assert!(
        door["publicRooms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["slug"] == "center"),
        "{door}"
    );

    let rooms = open(&guest, "rooms").await;
    let center = call(
        &rooms,
        "ResolveRoom",
        json!({ "handle": "anycreative", "slug": "center" }),
    )
    .await;
    let room_id = center["roomId"].as_str().unwrap().to_string();

    let stream = open(&guest, "rooms").await;
    let snap = call(&stream, "SubscribeRoom", json!({ "room_id": room_id })).await;
    assert_eq!(snap["event"], "snapshot", "{snap}");
    let before = snap["lastSeq"].as_u64().unwrap_or(0);

    // ログイン済みの別のブラウザ（同じ /unison 入口）が参加して発言する。
    h.st.ensure_user(MAKO).await.unwrap();
    let speaker = dial(h.addr).await;
    authenticate(&speaker, MAKO).await;
    let srooms = open(&speaker, "rooms").await;
    let joined = call(&srooms, "JoinPublicRoom", json!({ "room_id": room_id })).await;
    assert!(joined.get("error").is_none(), "{joined}");
    let sent = call(
        &srooms,
        "SendMessage",
        json!({ "room_id": room_id, "body": "WebSocket からこんにちは" }),
    )
    .await;
    assert!(sent.get("error").is_none(), "{sent}");

    // Guest の購読に新着が push される。
    let pushed = within(async {
        loop {
            let m = stream.recv().await.unwrap();
            if m.msg_type == MessageType::Event {
                return m;
            }
        }
    })
    .await;
    let v: Value = pushed.payload_as_value().unwrap();
    assert_eq!(v["body"], "WebSocket からこんにちは", "{v}");
    assert_eq!(v["seq"].as_u64().unwrap(), before + 1);
}

#[tokio::test]
async fn guests_cannot_post_and_the_websocket_principal_is_per_connection() {
    let h = hub("ws_guest_post").await;
    h.st.ensure_user(MAKO).await.unwrap();
    let authed = dial(h.addr).await;
    authenticate(&authed, MAKO).await;
    let guest = dial(h.addr).await;
    let rooms = open(&guest, "rooms").await;
    let r = call(
        &rooms,
        "JoinPublicRoom",
        json!({ "handle": "anycreative", "slug": "center" }),
    )
    .await;
    // Guest は書き込み系に入れない（認可の文言は auth_required の設定で federation 側になる）。
    assert!(
        r["error"]
            .as_str()
            .is_some_and(|e| e.contains("authentication required")),
        "{r}"
    );
    let account = open(&guest, "account").await;
    let me = call(&account, "GetMe", json!({})).await;
    assert_eq!(me["error"], "user authentication required", "{me}");
}

#[tokio::test]
async fn handshake_without_the_unison_subprotocol_is_rejected() {
    let h = hub("ws_no_subprotocol").await;
    let req = format!("ws://{}/unison", h.addr)
        .into_client_request()
        .unwrap();
    let tcp = TcpStream::connect(h.addr).await.unwrap();
    match within(tokio_tungstenite::client_async(req, tcp)).await {
        Err(WsError::Http(resp)) => assert_eq!(resp.status(), 400),
        other => panic!("expected HTTP 400, got {other:?}"),
    }
}

async fn protocol_server_for_wt(name: &str) -> Arc<unison::network::ProtocolServer> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", name).await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    build_protocol_server(
        Arc::new(StubVerifier),
        true,
        Storage::new(db),
        PresenceHub::default(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn web_transport_surface_binds_ephemeral_port_and_shuts_down_cleanly() {
    let server = protocol_server_for_wt("wt_bind_shutdown").await;
    let (local_addr, shutdown) = listen_web_transport_with_addr(
        server,
        "127.0.0.1:0",
        UnisonCert::SelfSigned {
            sans: vec!["localhost".into()],
        },
    )
    .await
    .expect("WebTransport should bind ephemeral port");
    assert_ne!(local_addr.port(), 0);
    drop(shutdown);

    // Wait for the spawned WebTransport server to stop and release its UDP socket.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        match std::net::UdpSocket::bind(local_addr) {
            Ok(sock) => {
                drop(sock);
                break;
            }
            Err(e) => {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "WebTransport did not release {local_addr} within 2s after shutdown: {e}"
                );
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    }
}

#[tokio::test]
async fn web_transport_surface_rejects_invalid_addr_and_missing_cert_files() {
    let server = protocol_server_for_wt("wt_invalid_inputs").await;
    let err = listen_web_transport_with_addr(
        server.clone(),
        "not-a-socket-addr",
        UnisonCert::SelfSigned {
            sans: vec!["localhost".into()],
        },
    )
    .await
    .expect_err("invalid address must fail");
    assert!(
        err.to_string().contains("HUB_WEBTRANSPORT_ADDR"),
        "unexpected error: {err:#}"
    );

    let err = listen_web_transport_with_addr(
        server,
        "127.0.0.1:0",
        UnisonCert::File {
            cert_path: "/nonexistent/chronista-hub-test-cert.pem".into(),
            key_path: "/nonexistent/chronista-hub-test-key.pem".into(),
        },
    )
    .await
    .expect_err("missing cert files must fail without panicking");
    assert!(!err.to_string().is_empty());
}

#[tokio::test]
async fn web_shell_exposes_web_transport_url_only_when_configured() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let db = common::connect_test("chronista", "wt_web_shell")
        .await
        .unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();

    for (configured, expected) in [
        (
            Some("https://wt.hub.chronista.club:4433/"),
            json!("https://wt.hub.chronista.club:4433/"),
        ),
        (None, Value::Null),
    ] {
        let app = build_router_with_presence(
            AppState {
                storage: Storage::new(db.clone()),
                event_log: EventLog::new(db.clone()),
                verifier: Arc::new(StubVerifier),
                product_tokens: ProductTokenStore::new(db.clone()),
                admin_key: None,
                issuer: "https://id.creo-memories.in/".into(),
                settings: Some(SettingsConfig {
                    client_id: "test-client".into(),
                    public_url: "https://hub.chronista.club".into(),
                    audience: "https://hub.chronista.club".into(),
                    web_transport_url: configured.map(str::to_string),
                }),
                service: "chronista-hub".into(),
                version: "0.0.1".into(),
                moderation: Default::default(),
            },
            PresenceHub::default(),
        );
        let resp = app
            .oneshot(
                axum::http::Request::builder()
                    .uri("/@anycreative")
                    .header(header::ACCEPT, "text/html")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body = String::from_utf8(
            resp.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        let marker = r#"<script id="hub-cfg" type="application/json">"#;
        let start = body.find(marker).expect("hub-cfg script present") + marker.len();
        let end = body[start..].find("</script>").expect("hub-cfg closing") + start;
        let cfg: Value = serde_json::from_str(&body[start..end]).unwrap();
        assert_eq!(cfg["unison"]["webTransportUrl"], expected, "{cfg}");
    }
}
