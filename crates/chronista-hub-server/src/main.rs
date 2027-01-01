use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use chronista_hub_server::app::{AppState, WebFeatures, build_router_with_features};
use chronista_hub_server::auth::{JwksVerifier, StubVerifier, Verifier, fetch_jwks};
use chronista_hub_server::config::{AuthConfig, Config};
use chronista_hub_server::consumer::spawn_consumer;
use chronista_hub_server::db::{connect, run_pending_migrations};
use chronista_hub_server::event_log::EventLog;
use chronista_hub_server::presence::PresenceHub;
use chronista_hub_server::product_token::ProductTokenStore;
use chronista_hub_server::storage::Storage;
use chronista_hub_server::{SERVICE_NAME, VERSION};

fn main() -> anyhow::Result<()> {
    // SDK 4 embedded は既定 2 MiB stack で溢れるため、debug 24 MB / release 10 MB を確保する。
    let stack_size = if cfg!(debug_assertions) {
        24_000_000
    } else {
        10_000_000
    };
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(stack_size)
        .build()?
        .block_on(run())
}

async fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    // aws-lc-rs と ring の共存で rustls 自動検出が panic するため、club-unison 既定（耐量子優先）と同じ aws-lc-rs を明示する。
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let cfg = Config::from_env()?;

    let db = connect(
        &cfg.db_url,
        cfg.db_auth.as_ref(),
        &cfg.namespace,
        &cfg.database,
    )
    .await
    .with_context(|| format!("connect SurrealDB {}", cfg.db_url))?;
    tracing::info!(
        ns = %cfg.namespace, db = %cfg.database, url = %cfg.db_url,
        auth = ?cfg.db_auth.as_ref().map(|a| a.level),
        "connected to SurrealDB"
    );

    if cfg.auto_migrate {
        let applied = run_pending_migrations(&db, Path::new(&cfg.migrations_dir)).await?;
        tracing::info!(count = applied.len(), "migrations applied");
    }

    let first = db.check().await;
    tracing::info!(
        ok = first.ok,
        every_secs = cfg.db_check_secs,
        "db watchdog started"
    );
    let _watchdog = db.spawn_watchdog(std::time::Duration::from_secs(cfg.db_check_secs));

    let storage = Storage::new(db.clone());
    let event_log = EventLog::new(db.clone());
    let product_tokens = ProductTokenStore::new(db.clone());
    let consumer = spawn_consumer(event_log.clone(), storage.clone(), 1000);

    let (verifier, jwks_verifier) = build_verifier(&cfg.auth).await?;

    // JWKS 更新失敗時も旧鍵を維持し、一時的な IdP 障害で認証を止めない。
    if let Some(jwks) = jwks_verifier {
        spawn_jwks_refresh(jwks, cfg.auth.jwks_url.clone(), cfg.auth.jwks_refresh_secs);
    }

    // 在席は HTTP と Unison で同じ Hub を共有する（揮発、再起動で消え接続側が再送する）。
    let presence = PresenceHub::default();
    let moderation = Arc::new(chronista_hub_server::moderation::ModerationPolicy::new(
        cfg.moderation.clone(),
    ));

    // raw QUIC・WebTransport・WebSocket `/unison` が同じ ProtocolServer（チャネル・接続規則）を共有する。
    let protocol = chronista_hub_server::unison_server::build_protocol_server_with_moderation(
        verifier.clone(),
        cfg.federation_auth_required,
        storage.clone(),
        presence.clone(),
        moderation.clone(),
    )
    .await
    .context("build Unison protocol server")?;
    // ServerHandle は drop で shutdown するため、プロセスの生存期間保持する。
    let _unison = chronista_hub_server::unison_server::listen_unison(
        protocol.clone(),
        &cfg.unison_addr,
        cfg.unison_cert.clone(),
        cfg.unison_cert_out.clone(),
    )
    .await
    .context("spawn Unison surface")?;
    let _web_transport = match cfg.web_transport_addr.as_deref() {
        Some(addr) => Some(
            chronista_hub_server::unison_server::listen_web_transport(
                protocol.clone(),
                addr,
                cfg.unison_cert.clone(),
            )
            .await
            .context("spawn WebTransport surface")?,
        ),
        None => None,
    };

    if cfg.auth.admin_key.is_some() {
        tracing::info!("admin API enabled (token issue/rotate/revoke)");
    } else {
        tracing::info!("admin API disabled (HUB_ADMIN_KEY unset)");
    }

    let state = AppState {
        storage,
        event_log,
        verifier,
        product_tokens,
        admin_key: cfg.auth.admin_key.clone(),
        issuer: cfg.auth.issuer.clone(),
        settings: cfg.auth.settings.clone(),
        service: SERVICE_NAME.to_string(),
        version: VERSION.to_string(),
        moderation,
    };
    let app = build_router_with_features(
        state,
        presence,
        WebFeatures {
            fields: cfg.fields_ui_enabled,
        },
    )
    .merge(chronista_hub_server::web::unison_router(protocol));

    let addr = format!("0.0.0.0:{}", cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "listening + consumer running");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    consumer.stop().await;
    tracing::info!("shut down cleanly");
    Ok(())
}

// 実認証を要求した起動で IdP に届かなければ、stub に退避せず失敗させる。
async fn build_verifier(
    auth: &AuthConfig,
) -> anyhow::Result<(Arc<dyn Verifier>, Option<Arc<JwksVerifier>>)> {
    if auth.stub_auth_allowed {
        tracing::warn!(
            "auth: StubVerifier 使用中 (STUB_AUTH_ALLOWED=true) — JWT 署名を検証しません。 dev/test 専用、 本番禁止"
        );
        return Ok((Arc::new(StubVerifier), None));
    }

    tracing::info!(jwks_url = %auth.jwks_url, "auth: fetching Creo ID JWKS");
    let jwks_json = fetch_jwks(&auth.jwks_url)
        .await
        .with_context(|| format!("fetch JWKS from {}", auth.jwks_url))?;
    let verifier = Arc::new(JwksVerifier::from_jwks_json(
        &jwks_json,
        auth.issuer.clone(),
        auth.audiences.clone(),
        auth.allow_stub_app_token,
    )?);
    tracing::info!(
        issuer = %auth.issuer, audiences = ?auth.audiences,
        "auth: JwksVerifier ready (user-jwt RS256)"
    );
    if auth.allow_stub_app_token {
        tracing::warn!(
            "auth: 無署名 app-token を受理中 (STUB_APP_TOKEN_ALLOWED=true — dev 専用、 本番は product-token を使う)"
        );
    }
    Ok((verifier.clone(), Some(verifier)))
}

fn spawn_jwks_refresh(jwks: Arc<JwksVerifier>, url: String, interval_secs: u64) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(30)));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match fetch_jwks(&url).await {
                Ok(json) => match jwks.refresh_from_json(&json) {
                    Ok(()) => tracing::debug!("jwks refreshed"),
                    Err(err) => {
                        tracing::warn!(error = %err, "jwks refresh: parse failed — keeping old keys");
                    }
                },
                Err(err) => {
                    tracing::warn!(error = %err, "jwks refresh: fetch failed — keeping old keys");
                }
            }
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
