// 旧 handle の 301 は期限・奪還があるため、no-store でブラウザへの固定化を防ぐ。

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use serde_json::json;

use crate::app::{AppError, AppState};
use crate::model::{canonical_handle, canonical_slug};
use crate::web::{Shell, escape, render};

fn handle_of(at: &str) -> Option<String> {
    at.strip_prefix('@').and_then(canonical_handle)
}

fn moved(location: String) -> Response {
    (
        StatusCode::MOVED_PERMANENTLY,
        [
            (header::LOCATION, location),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
    )
        .into_response()
}

fn canonical_path(at: &str, slug: Option<&str>) -> Option<String> {
    let h = handle_of(at)?;
    match slug {
        None => Some(format!("/@{h}")),
        Some(s) => canonical_slug(s).map(|s| format!("/@{h}/{s}")),
    }
}

pub async fn profile_slash(State(st): State<AppState>, Path(at): Path<String>) -> Response {
    match canonical_path(&at, None) {
        Some(p) => moved(p),
        None => crate::web::not_found(&st).await,
    }
}

pub async fn publication_slash(
    State(st): State<AppState>,
    Path((at, slug)): Path<(String, String)>,
) -> Response {
    match canonical_path(&at, Some(&slug)) {
        Some(p) => moved(p),
        None => crate::web::not_found(&st).await,
    }
}

pub async fn profile(
    State(st): State<AppState>,
    Path(at): Path<String>,
) -> Result<Response, AppError> {
    let Some(path) = canonical_path(&at, None) else {
        return Ok(crate::web::not_found(&st).await);
    };
    if path != format!("/{at}") {
        return Ok(moved(path));
    }
    let Some(h) = handle_of(&at) else {
        return Ok(crate::web::not_found(&st).await);
    };
    let Some(u) = st.storage.get_user_by_handle(&h).await? else {
        return Ok(
            match st
                .storage
                .resolve_moved_handle(&h)
                .await?
                .and_then(|u| u.handle)
            {
                Some(new) => moved(format!("/@{new}")),
                None => crate::web::not_found(&st).await,
            },
        );
    };
    let Some(p) = u.public() else {
        return Ok(crate::web::not_found(&st).await);
    };
    let kind = if u.is_organization() {
        "団体"
    } else {
        "個人"
    };
    let settings = st.storage.front_settings(&u.usr_id).await?;
    let pubs = st.storage.list_publications(&u.usr_id).await?;
    let list = if pubs.is_empty() {
        "<p class=\"note\">公開しているものはまだありません。</p>".to_string()
    } else {
        let items: String = pubs
            .iter()
            .map(|x| {
                let path = format!("/@{}/{}", p.handle, x.slug);
                format!(
                    "<li><a href=\"{href}\"><strong>{title}</strong> <span>{path}</span></a></li>",
                    href = escape(&path),
                    title = escape(x.title.as_deref().unwrap_or(&x.slug)),
                    path = escape(&format!("@{}/{}", p.handle, x.slug)),
                )
            })
            .collect();
        format!("<ul class=\"hub-ssr-list\">{items}</ul>")
    };
    let links: String = settings
        .pinned_links
        .iter()
        .map(|l| {
            format!(
                "<li><a href=\"{}\" rel=\"noopener noreferrer\">{}</a></li>",
                escape(&l.url),
                escape(&l.label)
            )
        })
        .collect();
    let title = p
        .display_name
        .clone()
        .unwrap_or_else(|| format!("@{}", p.handle));
    let bio = settings.bio.clone().unwrap_or_default();
    let mut shell = Shell::new(
        StatusCode::OK,
        json!({ "page": "frontdoor", "handle": p.handle }),
        title.clone(),
    );
    shell.description = if bio.is_empty() {
        format!("@{} · {kind} — Chronista Hub", p.handle)
    } else {
        bio.clone()
    };
    shell.og_type = "profile";
    shell.path = Some(p.canonical_path.clone());
    shell.ssr = format!(
        "<h1>{name}</h1><p class=\"note\">@{handle} · {kind}</p>{bio}{links}<h2>公開しているもの</h2>{list}",
        name = escape(&title),
        handle = escape(&p.handle),
        bio = if bio.is_empty() {
            String::new()
        } else {
            format!("<p>{}</p>", escape(&bio))
        },
        links = if links.is_empty() {
            String::new()
        } else {
            format!("<ul class=\"hub-ssr-links\">{links}</ul>")
        },
    );
    Ok(render(&st, shell).await)
}

// 公開 URL の案内先は登録で変わるため、302 を記憶させない。
pub async fn publication(
    State(st): State<AppState>,
    Path((at, slug)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let Some(path) = canonical_path(&at, Some(&slug)) else {
        return Ok(crate::web::not_found(&st).await);
    };
    if path != format!("/{at}/{slug}") {
        return Ok(moved(path));
    }
    let (Some(h), Some(slug)) = (handle_of(&at), canonical_slug(&slug)) else {
        return Ok(crate::web::not_found(&st).await);
    };
    let Some(u) = st.storage.get_user_by_handle(&h).await? else {
        return Ok(
            match st
                .storage
                .resolve_moved_handle(&h)
                .await?
                .and_then(|u| u.handle)
            {
                Some(new) => moved(format!("/@{new}/{slug}")),
                None => crate::web::not_found(&st).await,
            },
        );
    };
    if u.public().is_none() {
        return Ok(crate::web::not_found(&st).await);
    }
    match st.storage.get_publication(&u.usr_id, &slug).await? {
        Some(p) => Ok((
            StatusCode::FOUND,
            [
                (header::LOCATION, p.url),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
        )
            .into_response()),
        None => Ok(crate::web::not_found(&st).await),
    }
}
