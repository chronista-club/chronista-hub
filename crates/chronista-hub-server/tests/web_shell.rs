// mem_1Ci23Fpwx2Mv5W1ZM6PRsH — Web 面（`/`・`/start`・`/settings`・`/@{handle}`）の Creo UI シェル。
// JS 無しでも読める SSR の中身、`<title>` / OGP、`hub-cfg` の `\u003c` 逃がし、同一オリジン `/assets/*` と CSP。
mod common;
use common::connect_test;

use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use chronista_hub_server::app::{AppState, WebFeatures, build_router, build_router_with_features};
use chronista_hub_server::auth::StubVerifier;
use chronista_hub_server::config::SettingsConfig;
use chronista_hub_server::db::run_pending_migrations;
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

const ISSUER: &str = "https://id.creo-memories.in/";

struct Web {
    router: axum::Router,
    st: Storage,
}

async fn web(name: &str, settings: Option<SettingsConfig>) -> Web {
    let db = connect_test("chronista", name).await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    let st = Storage::new(db.clone());
    let router = build_router(AppState {
        storage: st.clone(),
        event_log: EventLog::new(db.clone()),
        verifier: Arc::new(StubVerifier),
        product_tokens: ProductTokenStore::new(db),
        admin_key: None,
        issuer: ISSUER.into(),
        settings,
        service: "chronista-hub".into(),
        version: "0.0.1".into(),
        moderation: Default::default(),
    });
    Web { router, st }
}

async fn web_with_features(
    name: &str,
    settings: Option<SettingsConfig>,
    features: WebFeatures,
) -> Web {
    let db = connect_test("chronista", name).await.unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    run_pending_migrations(&db, &dir).await.unwrap();
    let st = Storage::new(db.clone());
    let router = build_router_with_features(
        AppState {
            storage: st.clone(),
            event_log: EventLog::new(db.clone()),
            verifier: Arc::new(StubVerifier),
            product_tokens: ProductTokenStore::new(db),
            admin_key: None,
            issuer: ISSUER.into(),
            settings,
            service: "chronista-hub".into(),
            version: "0.0.1".into(),
            moderation: Default::default(),
        },
        chronista_hub_server::presence::PresenceHub::default(),
        features,
    );
    Web { router, st }
}

fn configured() -> SettingsConfig {
    SettingsConfig {
        client_id: "AbCdEf0123456789".into(),
        public_url: "https://hub.chronista.club".into(),
        audience: "https://id.anycreative.tech".into(),
        web_transport_url: None,
    }
}

impl Web {
    async fn get(&self, uri: &str, accept: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut req = Request::builder().uri(uri);
        if let Some(a) = accept {
            req = req.header(header::ACCEPT, a);
        }
        let resp = self
            .router
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        (status, headers, body.to_vec())
    }

    async fn page(&self, uri: &str) -> (StatusCode, HeaderMap, String) {
        let (s, h, b) = self.get(uri, Some("text/html")).await;
        (s, h, String::from_utf8(b).unwrap())
    }
}

fn cfg_of(body: &str) -> Value {
    let open = "<script id=\"hub-cfg\" type=\"application/json\">";
    let start = body.find(open).expect("hub-cfg present") + open.len();
    let end = body[start..].find("</script>").unwrap() + start;
    serde_json::from_str(&body[start..end]).unwrap()
}

fn asset_paths(body: &str) -> (String, String) {
    let js = body
        .split("<script type=\"module\" src=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("module script")
        .to_string();
    let css = body
        .split("<link rel=\"stylesheet\" href=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("stylesheet")
        .to_string();
    (js, css)
}

fn assert_strict_csp(headers: &HeaderMap) -> String {
    let csp = headers[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_string();
    assert!(csp.contains("default-src 'none'"), "{csp}");
    assert!(csp.contains("script-src 'self';"), "{csp}");
    assert!(!csp.contains("unsafe-inline"), "{csp}");
    assert!(!csp.contains("unsafe-eval"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert!(csp.contains("base-uri 'none'"), "{csp}");
    csp
}

#[tokio::test]
async fn the_front_door_shell_carries_title_og_and_route_for_the_app() {
    let w = web("shell_fd", Some(configured())).await;
    let (status, headers, body) = w.page("/@anycreative").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(headers["cache-control"], "no-store");
    assert!(body.contains("<title>ANYCREATIVE"), "{body}");
    assert!(
        body.contains("<meta property=\"og:title\" content=\"ANYCREATIVE"),
        "{body}"
    );
    assert!(body.contains("<meta property=\"og:description\""), "{body}");
    assert!(
        body.contains(
            "<meta property=\"og:url\" content=\"https://hub.chronista.club/@anycreative\""
        )
    );
    // JS が無くても読める（SSR）中身。
    assert!(body.contains("団体"));
    assert!(body.contains("href=\"/@anycreative/ship-log\""));
    let cfg = cfg_of(&body);
    assert_eq!(cfg["route"]["page"], "frontdoor");
    assert_eq!(cfg["route"]["handle"], "anycreative");
    assert_eq!(cfg["features"]["fields"], false);
    assert_eq!(cfg["unison"]["websocketPath"], "/unison");
    assert!(cfg["unison"]["webTransportUrl"].is_null());
    assert_eq!(cfg["auth"]["clientId"], "AbCdEf0123456789");
    assert_eq!(cfg["auth"]["issuer"], ISSUER);
    assert_eq!(
        cfg["auth"]["redirectUri"],
        "https://hub.chronista.club/settings"
    );
    let csp = assert_strict_csp(&headers);
    assert!(
        csp.contains("connect-src 'self' wss://hub.chronista.club https://id.creo-memories.in;"),
        "{csp}"
    );
    // 実行する script は同一オリジンの外部ファイルだけ（inline は JSON データのみ）。
    assert_eq!(body.matches("<script").count(), 2, "{body}");
}

#[tokio::test]
async fn shell_values_are_escaped_in_html_and_in_the_json_island() {
    let w = web("shell_escape", Some(configured())).await;
    let id = w.st.ensure_user("evil-sub").await.unwrap().usr_id;
    w.st.claim_handle(&id, "evil").await.unwrap();
    w.st.set_display_name(&id, Some("</script><script>alert(1)</script>\"&"))
        .await
        .unwrap();
    let (status, _, body) = w.page("/@evil").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<script>alert(1)"), "{body}");
    assert!(body.contains("&lt;/script&gt;&lt;script&gt;alert(1)&lt;/script&gt;&quot;&amp;"));
    let cfg_start = body.find("id=\"hub-cfg\"").unwrap();
    let island = &body[cfg_start..];
    let island = &island[..island.find("</script>").unwrap()];
    assert!(!island[1..].contains('<'), "{island}");
    assert_eq!(cfg_of(&body)["route"]["handle"], "evil");
}

#[tokio::test]
async fn unknown_and_reserved_handles_are_404_pages_from_the_same_shell() {
    let w = web("shell_404", None).await;
    for uri in ["/@nobody", "/@chronista"] {
        let (status, headers, body) = w.page(uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(
            headers["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        assert_eq!(cfg_of(&body)["route"]["page"], "notFound", "{uri}");
        assert!(body.contains("見つかりません"));
    }
}

#[tokio::test]
async fn redirects_keep_their_contract() {
    let w = web("shell_redirects", None).await;
    for (asked, canonical) in [
        ("/@AnyCreative", "/@anycreative"),
        ("/@anycreative/", "/@anycreative"),
    ] {
        let (status, headers, _) = w.page(asked).await;
        assert_eq!(status, StatusCode::MOVED_PERMANENTLY, "{asked}");
        assert_eq!(headers["location"], canonical);
        assert_eq!(headers["cache-control"], "no-store");
    }
    let (status, headers, _) = w.page("/@anycreative/ship-log").await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers["cache-control"], "no-store");
}

#[tokio::test]
async fn assets_are_same_origin_hashed_and_immutable() {
    let w = web("shell_assets", None).await;
    let (_, _, body) = w.page("/@anycreative").await;
    let (js, css) = asset_paths(&body);
    assert!(
        js.starts_with("/assets/app.") && js.ends_with(".js"),
        "{js}"
    );
    assert!(
        css.starts_with("/assets/app.") && css.ends_with(".css"),
        "{css}"
    );
    let (status, headers, bytes) = w.get(&js, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );
    assert!(
        headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(!bytes.is_empty());
    let (status, headers, _) = w.get(&css, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
    for missing in ["/assets/app.nope.js", "/assets/../Cargo.toml", "/assets/"] {
        assert_eq!(
            w.get(missing, None).await.0,
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }
}

#[tokio::test]
async fn the_top_page_is_html_for_browsers_and_json_for_everyone_else() {
    let w = web("shell_top", None).await;
    let (status, headers, body) = w.page("/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let cfg = cfg_of(&body);
    assert_eq!(cfg["route"]["page"], "top");
    assert!(
        !body.contains("href=\"/@anycreative\""),
        "no public org links on guest top SSR"
    );
    assert!(
        !body.contains("href=\"/@chronista-club\""),
        "no public org links on guest top SSR"
    );
    assert!(!body.contains("名義と玄関"), "no poetic copy in SSR");
    assert!(
        cfg.get("officials").is_none(),
        "no public org list in hub-cfg"
    );
    assert!(cfg["auth"].is_null(), "no login without a client");
    assert!(
        cfg["apps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["remoteUrl"] == "https://app.creo-memories.in/remote"),
        "Creo Apps with /remote endpoint in hub-cfg: {cfg}"
    );
    assert_strict_csp(&headers);
    // 同じ URL が Accept で HTML と JSON を出し分けるので、共有キャッシュに混ぜさせない。
    assert_eq!(headers["vary"], "Accept");
    let (status, jheaders, json) = w.get("/", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(jheaders["vary"], "Accept");
    let v: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(v["service"], "chronista-hub");

    // `/remote` は Accept ヘッダに関わらず常に WebUI シェルを返す WebUI 専用エンドポイント。
    let (rstatus, rheaders, rbytes) = w.get("/remote", None).await;
    assert_eq!(rstatus, StatusCode::OK);
    assert!(
        rheaders["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let rbody = String::from_utf8(rbytes).unwrap();
    assert_eq!(cfg_of(&rbody)["route"]["page"], "top");
    assert_strict_csp(&rheaders);
}

#[tokio::test]
async fn all_web_shells_carry_creo_apps_for_up_edge_direct_select() {
    let w = web("shell_apps_everywhere", Some(configured())).await;
    for uri in ["/@anycreative", "/settings", "/start", "/remote"] {
        let (status, _, body) = w.page(uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        let cfg = cfg_of(&body);
        assert!(
            cfg["apps"].as_array().is_some_and(|a| a
                .iter()
                .any(|x| x["remoteUrl"] == "https://app.creo-memories.in/remote")),
            "apps injected on {uri}: {cfg}"
        );
    }
}

#[tokio::test]
async fn start_and_settings_are_the_same_app_with_their_own_route() {
    let w = web("shell_start_settings", Some(configured())).await;
    let (status, headers, body) = w.page("/start").await;
    assert_eq!(status, StatusCode::OK);
    let cfg = cfg_of(&body);
    assert_eq!(cfg["route"]["page"], "start");
    assert!(
        cfg["apps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["loginUrl"] == "https://app.creo-memories.in/auth/login"),
        "{cfg}"
    );
    assert_strict_csp(&headers);
    let (status, headers, body) = w.page("/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cfg_of(&body)["route"]["page"], "settings");
    assert_strict_csp(&headers);
}

#[tokio::test]
async fn a_web_transport_url_is_offered_and_allowed_by_csp() {
    let mut s = configured();
    s.web_transport_url = Some("https://hub.chronista.club:4433/".into());
    let w = web("shell_wt", Some(s)).await;
    let (_, headers, body) = w.page("/@anycreative").await;
    assert_eq!(
        cfg_of(&body)["unison"]["webTransportUrl"],
        "https://hub.chronista.club:4433/"
    );
    let csp = assert_strict_csp(&headers);
    assert!(csp.contains("https://hub.chronista.club:4433"), "{csp}");
}

// spec 06: `/persona` は未ログインでも編集できる受け皿。ログイン設定が無い環境でも 200 で開き、auth は null。
#[tokio::test]
async fn persona_page_is_the_same_shell_and_opens_without_login_config() {
    for (name, settings) in [
        ("shell_persona_cfg", Some(configured())),
        ("shell_persona_bare", None),
    ] {
        let w = web(name, settings.clone()).await;
        let (status, headers, body) = w.page("/persona").await;
        assert_eq!(status, StatusCode::OK, "{name}");
        let cfg = cfg_of(&body);
        assert_eq!(cfg["route"]["page"], "persona", "{cfg}");
        assert_eq!(cfg["auth"].is_null(), settings.is_none(), "{cfg}");
        assert_strict_csp(&headers);
        // 実行する script は同一オリジンの app.<hash>.js だけ（材料の JSON island は type=application/json）。
        assert_eq!(body.matches("<script").count(), 2, "{body}");
        assert!(body.contains("<script id=\"hub-cfg\" type=\"application/json\">"));
        assert!(body.contains("<h1>キャラクター</h1>"), "{body}");
    }
}

fn link_href(body: &str, prefix: &str) -> String {
    body.split(prefix)
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or_else(|| panic!("missing {prefix} in {body}"))
        .to_string()
}

#[tokio::test]
async fn brand_icons_are_linked_in_head_and_served_as_immutable_png() {
    let w = web("shell_brand_icons", Some(configured())).await;
    let (status, _, body) = w.page("/").await;
    assert_eq!(status, StatusCode::OK);
    let head = body.split("</head>").next().unwrap();

    let favicon = link_href(
        head,
        "<link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"",
    );
    let touch = link_href(
        head,
        "<link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"",
    );
    for (href, stem, px) in [
        (&favicon, "favicon.", 32u32),
        (&touch, "apple-touch-icon.", 180),
    ] {
        // 内容 hash 付きの同一オリジン `/assets/*`（差し替えればファイル名ごと変わる）。
        assert!(href.starts_with(&format!("/assets/{stem}")), "{href}");
        assert!(href.ends_with(".png"), "{href}");
        let (s, h, bytes) = w.get(href, None).await;
        assert_eq!(s, StatusCode::OK, "{href}");
        assert_eq!(h["content-type"], "image/png");
        assert_eq!(h["cache-control"], "public, max-age=31536000, immutable");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        assert_eq!((width, height), (px, px), "{href}");
    }
}

// mem_1CiXPBtgGanDF48EEtqdZ1: 既定（CHRONISTA_HUB_FIELDS_UI_ENABLED=false）では `/@handle~slug` 直打ち（末尾 `/`・大文字・旧 handle・全角チルダ含む）が即 404 を返す。
#[tokio::test]
async fn field_venue_urls_return_404_when_fields_ui_flag_is_disabled_by_default() {
    use chronista_hub_server::model::Visibility;
    use chronista_hub_server::storage::NewField;

    let w = web("shell_field_venue_off", Some(configured())).await;
    let usr = w.st.ensure_user("venue-owner-off").await.unwrap().usr_id;
    w.st.claim_handle(&usr, "oldstage").await.unwrap();
    w.st.create_field(NewField {
        owner_user: usr.clone(),
        slug: "party2027".into(),
        title: "Midnight Burst <Live>".into(),
        description: Some("22:00 開演のオープンフロア".into()),
        visibility: Visibility::Public,
        audience: None,
        room_id: None,
        performer_users: vec![],
        created_by: usr.clone(),
    })
    .await
    .unwrap();
    w.st.rename_handle(&usr, "oldstage", "newstage")
        .await
        .unwrap();

    for uri in [
        "/@newstage~party2027",
        "/@newstage~party2027/",
        "/@NewStage~Party2027",
        "/@newstage%E3%80%9Cparty2027",
        "/@newstage%EF%BD%9Eparty2027",
        "/@oldstage~party2027",
        "/@oldstage~party2027/",
    ] {
        let (status, headers, body) = w.page(uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(headers.get(header::LOCATION).is_none(), "{uri}");
        assert!(!body.contains("Midnight Burst"), "{uri}: {body}");
        let cfg = cfg_of(&body);
        assert_eq!(cfg["route"]["page"], "notFound", "{uri}");
        assert_eq!(cfg["features"]["fields"], false, "{uri}");
    }

    // 通常の名義正面玄関 `/@newstage` と旧 handle `/@oldstage` の 301 は影響を受けない。
    let (s_door, _, b_door) = w.page("/@newstage").await;
    assert_eq!(s_door, StatusCode::OK);
    assert_eq!(cfg_of(&b_door)["route"]["page"], "frontdoor");
    let (s_moved, h_moved, _) = w.page("/@oldstage").await;
    assert_eq!(s_moved, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(h_moved["location"], "/@newstage");
}

// mem_1CiPkzbEzrsoKoV8eSGufr (Slice F3): `WebFeatures { fields: true }` のとき `/@handle~slug` の会場案内シェル・個別 OGP・301 正規化・非公開存在非開示が動く。
#[tokio::test]
async fn field_venue_shell_carries_public_ogp_hides_private_existence_and_redirects_old_handles() {
    use chronista_hub_server::model::Visibility;
    use chronista_hub_server::storage::NewField;

    let w = web_with_features(
        "shell_field_venue",
        Some(configured()),
        WebFeatures { fields: true },
    )
    .await;
    let usr = w.st.ensure_user("venue-owner").await.unwrap().usr_id;
    w.st.claim_handle(&usr, "oldstage").await.unwrap();

    // 公開 Field と非公開 Field を作成
    w.st.create_field(NewField {
        owner_user: usr.clone(),
        slug: "party2027".into(),
        title: "Midnight Burst <Live>".into(),
        description: Some("22:00 開演のオープンフロア".into()),
        visibility: Visibility::Public,
        audience: None,
        room_id: None,
        performer_users: vec![],
        created_by: usr.clone(),
    })
    .await
    .unwrap();
    w.st.create_field(NewField {
        owner_user: usr.clone(),
        slug: "backstage".into(),
        title: "Secret Rehearsal".into(),
        description: Some("非公開リハーサル情報".into()),
        visibility: Visibility::Private,
        audience: None,
        room_id: None,
        performer_users: vec![],
        created_by: usr.clone(),
    })
    .await
    .unwrap();

    // handle 改名（oldstage -> newstage）
    w.st.rename_handle(&usr, "oldstage", "newstage")
        .await
        .unwrap();

    // 1. 旧 handle・大文字・全角チルダ（〜 / ～）・末尾スラッシュは正規 `/@newstage~party2027` へ 301 (no-store)
    for (asked, expected) in [
        ("/@oldstage~party2027", "/@newstage~party2027"),
        ("/@NewStage~Party2027", "/@newstage~party2027"),
        ("/@newstage/%E3%80%9Cparty2027", ""), // sanity: slash stays publication path
        ("/@newstage%E3%80%9Cparty2027", "/@newstage~party2027"),
        ("/@newstage%EF%BD%9Eparty2027", "/@newstage~party2027"),
        ("/@newstage~party2027/", "/@newstage~party2027"),
    ] {
        if expected.is_empty() {
            continue;
        }
        let (status, headers, _) = w.page(asked).await;
        assert_eq!(status, StatusCode::MOVED_PERMANENTLY, "{asked}");
        assert_eq!(headers["location"], expected, "{asked}");
        assert_eq!(headers["cache-control"], "no-store", "{asked}");
    }

    // 2. 公開 Field はイベント個別の OGP（og:title, og:description, og:url）とエスケープ済み SSR を返す
    let (status, headers, body) = w.page("/@newstage~party2027").await;
    assert_eq!(status, StatusCode::OK);
    assert_strict_csp(&headers);
    assert_eq!(body.matches("<script").count(), 2, "{body}");
    assert!(
        body.contains(
            "<meta property=\"og:title\" content=\"Midnight Burst &lt;Live&gt; (@newstage~party2027)\">"
        ),
        "{body}"
    );
    assert!(
        body.contains("<meta property=\"og:description\" content=\"22:00 開演のオープンフロア\">"),
        "{body}"
    );
    assert!(
        body.contains(
            "<meta property=\"og:url\" content=\"https://hub.chronista.club/@newstage~party2027\">"
        ),
        "{body}"
    );
    let cfg = cfg_of(&body);
    assert_eq!(cfg["route"]["page"], "field");
    assert_eq!(cfg["route"]["handle"], "newstage");
    assert_eq!(cfg["route"]["slug"], "party2027");
    assert_eq!(cfg["features"]["fields"], true);

    // 3. 非公開 Field は SSR / OGP にタイトル・説明を一切漏らさず、未作成 slug と同一の汎用シェルを返す
    //    （ブラウザ側でログイン済み Unison GetField が認可を判定でき、未認証 HTTP プローブには存在有無も漏れない）
    let (s_priv, _, b_priv) = w.page("/@newstage~backstage").await;
    let (s_none, _, b_none) = w.page("/@newstage~nonexistent").await;
    assert_eq!(s_priv, StatusCode::OK);
    assert_eq!(s_none, StatusCode::OK);
    assert!(!b_priv.contains("Secret Rehearsal"), "{b_priv}");
    assert!(!b_priv.contains("非公開リハーサル情報"), "{b_priv}");
    assert!(
        b_priv.contains("<meta property=\"og:title\" content=\"@newstage~backstage\">"),
        "{b_priv}"
    );
    assert_eq!(cfg_of(&b_priv)["route"]["page"], "field");
    assert_eq!(cfg_of(&b_none)["route"]["page"], "field");

    // 4. 存在しない owner handle や不正 slug は 404
    for bad in ["/@ghost~party2027", "/@newstage~-bad"] {
        let (s, _, b) = w.page(bad).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{bad}");
        assert_eq!(cfg_of(&b)["route"]["page"], "notFound", "{bad}");
    }
}
