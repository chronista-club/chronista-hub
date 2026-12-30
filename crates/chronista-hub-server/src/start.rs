use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::AppState;
use crate::model::AppEntry;
use crate::web::{Shell, WebFeatures, escape, render};

#[derive(Debug, Deserialize)]
pub struct StartQuery {
    iss: Option<String>,
}

fn message(status: StatusCode, title: &str, body: &str) -> Shell {
    let mut shell = Shell::new(status, json!({ "page": "message" }), title);
    shell.ssr = format!("<h1>{}</h1>{body}", escape(title));
    shell
}

pub async fn start(
    State(st): State<AppState>,
    features: WebFeatures,
    Query(q): Query<StartQuery>,
) -> Response {
    if let Some(iss) = q.iss.as_deref()
        && iss != st.issuer
    {
        // 知らない発行元から来た人をアプリのログインに誘導しない。
        tracing::debug!(iss, "start: unknown issuer");
        return render(
            &st,
            message(
                StatusCode::BAD_REQUEST,
                "ログインの発行元が違います",
                "<p>このページは Creo ID からだけ使えます。お使いのアプリからログインし直してください。</p>",
            )
            .with_features(features),
        )
        .await;
    }
    match st.storage.list_active_apps().await {
        Ok(apps) => {
            let mut shell = Shell::new(
                StatusCode::OK,
                json!({ "page": "start" }),
                "Creo ID でログイン",
            )
            .with_features(features);
            shell.path = Some("/start".into());
            shell.description = "Creo ID で使うアプリを選ぶ".into();
            shell.ssr = format!("<h1>Creo ID でログイン</h1>{}", app_list(&apps));
            shell.extra.insert("apps".into(), apps_json(&apps));
            render(&st, shell).await
        }
        Err(e) => {
            tracing::error!(error = %e, "start: app roster unavailable");
            if crate::db::is_unavailable(&e) {
                st.storage.db().kick();
            }
            let mut shell = message(
                StatusCode::SERVICE_UNAVAILABLE,
                "アプリの一覧を読めませんでした",
                "<p>お使いのアプリからログインし直してください。</p>",
            )
            .with_features(features);
            shell.extra.insert("apps".into(), json!([]));
            render(&st, shell).await
        }
    }
}

/// ランチャーおよび upEdge ダイレクトセレクトの材料（ログイン口を持つアプリだけ）。
pub(crate) fn apps_json(apps: &[AppEntry]) -> Value {
    apps.iter()
        .filter_map(|a| {
            let remote_url = a
                .home_url
                .as_deref()
                .filter(|u| u.starts_with("https://"))
                .map(|u| format!("{}/remote", u.trim_end_matches('/')));
            Some(json!({
                "appId": a.app_id,
                "name": a.name,
                "description": a.description,
                "iconUrl": a.icon_url,
                "homeUrl": a.home_url,
                "remoteUrl": remote_url,
                "loginUrl": a.login_url.as_deref()?,
            }))
        })
        .collect()
}

fn app_list(apps: &[AppEntry]) -> String {
    let mut items = String::new();
    for app in apps {
        let Some(login_url) = app.login_url.as_deref() else {
            continue;
        };
        let icon = match app.icon_url.as_deref() {
            Some(u) => format!(
                "<img class=\"icon\" src=\"{}\" alt=\"\" width=\"40\" height=\"40\">",
                escape(u)
            ),
            None => format!(
                "<span class=\"icon placeholder\" aria-hidden=\"true\">{}</span>",
                escape(
                    &app.name
                        .chars()
                        .next()
                        .map(|c| c.to_string())
                        .unwrap_or_default()
                )
            ),
        };
        items.push_str(&format!(
            "<li><a href=\"{url}\">{icon}<span class=\"text\"><strong>{name}</strong><span>{desc}</span></span></a></li>",
            url = escape(login_url),
            name = escape(&app.name),
            desc = escape(app.description.as_deref().unwrap_or("")),
        ));
    }
    format!(
        "<p>使うアプリを選んでください。どのアプリも同じ Creo ID でログインできます。</p>\
         <ul class=\"apps\">{items}</ul>\
         <p class=\"note\">Vantage Point は端末で <code>vp auth login</code> を実行してください。</p>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppStatus;

    fn entry(name: &str, icon_url: Option<&str>) -> AppEntry {
        AppEntry {
            app_id: "x".into(),
            name: name.into(),
            description: None,
            icon_url: icon_url.map(String::from),
            home_url: None,
            login_url: Some("https://x.example/login".into()),
            manifest_url: None,
            status: AppStatus::Active,
        }
    }

    #[test]
    fn official_icon_is_an_img_and_a_missing_one_is_an_escaped_initial() {
        let html = app_list(&[
            entry("Creo", Some("https://creo-memories.in/creo-logo-v2.svg")),
            entry("<X&Y", None),
        ]);
        assert!(
            html.contains("<img class=\"icon\" src=\"https://creo-memories.in/creo-logo-v2.svg\"")
        );
        assert!(
            html.contains("placeholder\" aria-hidden=\"true\">&lt;</span>"),
            "{html}"
        );
        assert!(!html.contains(">&lt;X&amp;Y</strong>") || html.contains("&lt;X&amp;Y"));
    }
}
