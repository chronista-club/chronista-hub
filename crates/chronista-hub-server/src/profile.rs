// 旧 handle の 301 は期限・奪還があるため、no-store でブラウザへの固定化を防ぐ。

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use serde_json::json;

use crate::app::{AppError, AppState};
use crate::fields::parse_field_address;
use crate::model::{Visibility, canonical_handle, canonical_slug};
use crate::web::{Shell, WebFeatures, escape, render};

fn has_field_tilde(at: &str) -> bool {
    at.contains(['~', '〜', '～'])
}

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

pub async fn profile_slash(
    State(st): State<AppState>,
    features: WebFeatures,
    Path(at): Path<String>,
) -> Response {
    if has_field_tilde(&at) {
        if !features.fields {
            return crate::web::not_found(&st, features).await;
        }
        return match parse_field_address(&at) {
            Some((h, slug)) => moved(format!("/@{h}~{slug}")),
            None => crate::web::not_found(&st, features).await,
        };
    }
    match canonical_path(&at, None) {
        Some(p) => moved(p),
        None => crate::web::not_found(&st, features).await,
    }
}

pub async fn publication_slash(
    State(st): State<AppState>,
    features: WebFeatures,
    Path((at, slug)): Path<(String, String)>,
) -> Response {
    match canonical_path(&at, Some(&slug)) {
        Some(p) => moved(p),
        None => crate::web::not_found(&st, features).await,
    }
}

async fn field_venue(st: &AppState, features: WebFeatures, at: &str) -> Result<Response, AppError> {
    let Some((h, slug)) = parse_field_address(at) else {
        return Ok(crate::web::not_found(st, features).await);
    };
    let canonical = format!("/@{h}~{slug}");
    if canonical != format!("/{at}") {
        return Ok(moved(canonical));
    }
    let Some(u) = st.storage.get_user_by_handle(&h).await? else {
        return Ok(
            match st
                .storage
                .resolve_moved_handle(&h)
                .await?
                .and_then(|u| u.handle)
            {
                Some(new) => moved(format!("/@{new}~{slug}")),
                None => crate::web::not_found(st, features).await,
            },
        );
    };
    let Some(p) = u.public() else {
        return Ok(crate::web::not_found(st, features).await);
    };
    let address = format!("@{}~{}", p.handle, slug);
    let public_field = st
        .storage
        .get_field_by_owner_slug(&u.usr_id, &slug)
        .await?
        .filter(|f| f.visibility == Visibility::Public);

    let (title, description, ssr) = match public_field {
        Some(f) => {
            let title = format!("{} ({address})", f.title);
            let desc = f
                .description
                .clone()
                .unwrap_or_else(|| format!("{address} — Chronista Hub"));
            let desc_html = match f.description.as_deref() {
                Some(d) if !d.is_empty() => format!("<p>{}</p>", escape(d)),
                _ => String::new(),
            };
            let ssr = format!(
                "<h1>{name}</h1><p class=\"note\"><a href=\"/@{handle}\">@{handle}</a> · {addr}</p>{desc_html}",
                name = escape(&f.title),
                handle = escape(&p.handle),
                addr = escape(&address),
            );
            (title, desc, ssr)
        }
        None => {
            let ssr = format!(
                "<h1>{addr}</h1><p class=\"note\"><a href=\"/@{handle}\">@{handle}</a></p>",
                addr = escape(&address),
                handle = escape(&p.handle),
            );
            (address, "Chronista Hub".to_string(), ssr)
        }
    };

    let mut shell = Shell::new(
        StatusCode::OK,
        json!({ "page": "field", "handle": p.handle, "slug": slug }),
        title,
    )
    .with_features(features);
    shell.description = description;
    shell.path = Some(format!("/@{}~{}", p.handle, slug));
    shell.ssr = ssr;
    Ok(render(st, shell).await)
}

pub async fn profile(
    State(st): State<AppState>,
    features: WebFeatures,
    Path(at): Path<String>,
) -> Result<Response, AppError> {
    if has_field_tilde(&at) {
        if !features.fields {
            return Ok(crate::web::not_found(&st, features).await);
        }
        return field_venue(&st, features, &at).await;
    }
    let Some(path) = canonical_path(&at, None) else {
        return Ok(crate::web::not_found(&st, features).await);
    };
    if path != format!("/{at}") {
        return Ok(moved(path));
    }
    let Some(h) = handle_of(&at) else {
        return Ok(crate::web::not_found(&st, features).await);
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
                None => crate::web::not_found(&st, features).await,
            },
        );
    };
    let Some(p) = u.public() else {
        return Ok(crate::web::not_found(&st, features).await);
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
    )
    .with_features(features);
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
    features: WebFeatures,
    Path((at, slug)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let Some(path) = canonical_path(&at, Some(&slug)) else {
        return Ok(crate::web::not_found(&st, features).await);
    };
    if path != format!("/{at}/{slug}") {
        return Ok(moved(path));
    }
    let (Some(h), Some(slug)) = (handle_of(&at), canonical_slug(&slug)) else {
        return Ok(crate::web::not_found(&st, features).await);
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
                None => crate::web::not_found(&st, features).await,
            },
        );
    };
    if u.public().is_none() {
        return Ok(crate::web::not_found(&st, features).await);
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
        None => Ok(crate::web::not_found(&st, features).await),
    }
}
