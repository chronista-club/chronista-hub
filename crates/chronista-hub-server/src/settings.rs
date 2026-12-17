//! `/settings`: Creo ID のログイン（PKCE、token は sessionStorage）、handle の claim / 改名、呼び名。
//! 画面は Creo UI シェル（`apps/hub-web`）、データは Unison の `account` チャネル。Creo ID の戻り先もここ。

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use crate::app::AppState;
use crate::web::{Shell, render};

pub async fn settings(State(st): State<AppState>) -> Response {
    if st.settings.is_none() {
        tracing::debug!("settings: HUB_CLIENT_ID unset");
        let mut shell = Shell::new(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "page": "message" }),
            "設定は準備中です",
        );
        shell.ssr = "<h1>設定は準備中です</h1>\
                     <p>この画面はまだ使えません。お使いのアプリから設定してください。</p>"
            .into();
        return render(&st, shell);
    }
    let mut shell = Shell::new(StatusCode::OK, json!({ "page": "settings" }), "設定");
    shell.path = Some("/settings".into());
    shell.description = "Creo Apps で共通の handle と呼び名".into();
    shell.ssr = "<h1>設定</h1>\
                 <p>Creo Apps で共通の handle と呼び名を設定します。ログインとアカウントは Creo ID が持っています。</p>\
                 <noscript><p>この画面には JavaScript が要ります。</p></noscript>"
        .into();
    render(&st, shell)
}
