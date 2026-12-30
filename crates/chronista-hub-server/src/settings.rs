//! `/settings` と `/persona`。`/settings`: Creo ID のログイン（PKCE、token は sessionStorage）、handle の claim / 改名、呼び名。
//! 画面は Creo UI シェル（`apps/hub-web`）、データは Unison の `account` チャネル。Creo ID の戻り先もここ。

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use crate::app::AppState;
use crate::web::{Shell, WebFeatures, render};

pub async fn settings(State(st): State<AppState>, features: WebFeatures) -> Response {
    if st.settings.is_none() {
        tracing::debug!("settings: HUB_CLIENT_ID unset");
        let mut shell = Shell::new(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "page": "message" }),
            "設定は準備中です",
        )
        .with_features(features);
        shell.ssr = "<h1>設定は準備中です</h1>\
                     <p>この画面はまだ使えません。お使いのアプリから設定してください。</p>"
            .into();
        return render(&st, shell).await;
    }
    let mut shell =
        Shell::new(StatusCode::OK, json!({ "page": "settings" }), "設定").with_features(features);
    shell.path = Some("/settings".into());
    shell.description = "Creo ID と handle・表示名の設定".into();
    shell.ssr = "<h1>設定</h1>\
                 <p>Creo ID アカウントで handle と表示名を設定します。</p>\
                 <noscript><p>この画面には JavaScript が要ります。</p></noscript>"
        .into();
    render(&st, shell).await
}

/// `/persona`: CreoPersona v1 の編集受け皿（spec 06）。未ログインでも編集・JSON コピー・URL 持ち帰りができるので、
/// Creo ID の設定が無い環境でも開く（そのときは cfg の `auth` が null になり、Hub への保存だけ出ない）。
/// 保存・読み出しは Unison の `account.GetPersona` / `SetPersona` / `DeletePersona`。
pub async fn persona(State(st): State<AppState>, features: WebFeatures) -> Response {
    let mut shell = Shell::new(StatusCode::OK, json!({ "page": "persona" }), "キャラクター")
        .with_features(features);
    shell.path = Some("/persona".into());
    shell.description = "@handle に紐づく Creo キャラクター（CreoPersona）の編集".into();
    shell.ssr = "<h1>キャラクター</h1>\
                 <p>@handle に紐づく Creo キャラクターを作ります。ログインすると Hub に保存できます。</p>\
                 <noscript><p>この画面には JavaScript が要ります。</p></noscript>"
        .into();
    render(&st, shell).await
}
