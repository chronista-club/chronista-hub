//! macOS & Windows native window, custom-protocol WebView, and system tray shell.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "macos")]
use muda::Submenu;
use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use reqwest::Url;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use wry::{WebContext, WebViewBuilder};

use crate::MAIN_HTML;
use crate::bridge::{LobbyBridgeHost, SystemBrowserOpener, encode_host_push_script};
use crate::config::DesktopConfig;

pub const APP_SCHEME: &str = "lobby";
pub const INITIAL_URL: &str = "lobby://localhost/";
pub const WEBVIEW_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'";

const SHELL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

const INIT_CONSOLE_BRIDGE_JS: &str = r#"
(function () {
  const forward = (level, parts) => {
    try {
      if (!window.ipc || !window.ipc.postMessage) return;
      const msg = Array.from(parts).map((p) => {
        if (typeof p === "string") return p;
        try { return JSON.stringify(p); } catch (_) { return String(p); }
      }).join(" ");
      window.ipc.postMessage(JSON.stringify({ cmd: "console", level, msg }));
    } catch (_) {}
  };
  for (const level of ["warn", "error"]) {
    const orig = console[level].bind(console);
    console[level] = (...args) => { forward(level, args); orig(...args); };
  }
  window.addEventListener("error", (e) => forward("error", [e.message, e.filename, e.lineno]));
  window.addEventListener("unhandledrejection", (e) => forward("error", ["unhandledrejection", String(e.reason)]));
})();
"#;

/// Strict navigation lock: allows ONLY the baked custom-protocol origin
/// (`lobby://localhost/...` on macOS, `http://lobby.localhost/...` on Windows).
pub fn is_allowed_navigation_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    matches!(
        (url.scheme(), url.host_str(), url.port()),
        ("lobby", Some("localhost"), None) | ("http" | "https", Some("lobby.localhost"), None)
    )
}

/// Builds the custom-protocol HTTP response: serves `MAIN_HTML` with strict CSP on `/` and
/// `/index.html`, and returns `404` for all other asset paths (such as `/favicon.ico`).
pub fn build_protocol_response(path: &str) -> wry::http::Response<Cow<'static, [u8]>> {
    if matches!(path, "" | "/" | "/index.html") {
        wry::http::Response::builder()
            .status(200)
            .header(wry::http::header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(wry::http::header::CACHE_CONTROL, "no-store")
            .header("Content-Security-Policy", WEBVIEW_CSP)
            .body(Cow::Borrowed(MAIN_HTML.as_bytes()))
            .unwrap_or_else(|_| {
                wry::http::Response::builder()
                    .status(500)
                    .body(Cow::Borrowed(&b"internal error"[..]))
                    .unwrap()
            })
    } else {
        wry::http::Response::builder()
            .status(404)
            .header(wry::http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(wry::http::header::CACHE_CONTROL, "no-store")
            .body(Cow::Borrowed(&b"not found"[..]))
            .unwrap()
    }
}

/// Generates a 32x32 RGBA ambient lamp icon in memory so runtime tray setup
/// never depends on external `.ico` / `.png` file paths.
pub fn generate_tray_icon() -> anyhow::Result<Icon> {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) * 0.5;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;

            if dist <= 13.5 {
                // Smooth outer edge anti-aliasing
                let edge_alpha = ((13.5 - dist) / 1.2).clamp(0.0, 1.0);
                // Warm dark ring with a calm sage/amber core glow
                let core = (1.0 - (dist / 10.5)).clamp(0.0, 1.0);
                let r = (38.0 + core * 124.0) as u8;
                let g = (44.0 + core * 158.0) as u8;
                let b = (40.0 + core * 116.0) as u8;
                let a = (edge_alpha * 255.0) as u8;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|e| anyhow::anyhow!("tray icon creation failed: {e}"))
}

#[derive(Debug, Clone)]
enum ShellEvent {
    EvalScript(String),
    ToggleWindow,
    Quit,
}

struct TrayHandles {
    _tray: TrayIcon,
    _menu: Menu,
}

fn build_tray(toggle_id: &MenuId, quit_id: &MenuId) -> anyhow::Result<TrayHandles> {
    let menu = Menu::new();
    let toggle_item = MenuItem::with_id(toggle_id.clone(), "ロビーを表示 / 隠す", true, None);
    let sep = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id(quit_id.clone(), "Chronista Lobby を終了", true, None);
    menu.append(&toggle_item)?;
    menu.append(&sep)?;
    menu.append(&quit_item)?;

    let icon = generate_tray_icon()?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Chronista Lobby")
        .with_icon(icon)
        .with_menu(Box::new(menu.clone()))
        .build()?;

    Ok(TrayHandles {
        _tray: tray,
        _menu: menu,
    })
}

#[cfg(target_os = "macos")]
fn build_macos_app_menu(quit_id: &MenuId) -> anyhow::Result<Menu> {
    let bar = Menu::new();

    let quit_item = MenuItem::with_id(
        quit_id.clone(),
        "Chronista Lobby を終了",
        true,
        Some(muda::accelerator::Accelerator::new(
            Some(muda::accelerator::Modifiers::SUPER),
            muda::accelerator::Code::KeyQ,
        )),
    );

    let app_submenu = Submenu::with_items(
        "Chronista Lobby",
        true,
        &[
            &PredefinedMenuItem::about(Some("About Chronista Lobby"), None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide Chronista Lobby")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::separator(),
            &quit_item,
        ],
    )?;

    // Standard Edit selectors are required on macOS so WKWebView receives Cmd+C/V/X/A.
    let edit_submenu = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::select_all(None),
        ],
    )?;

    let window_submenu = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::close_window(Some("Close Window")),
        ],
    )?;

    bar.append(&app_submenu)?;
    bar.append(&edit_submenu)?;
    bar.append(&window_submenu)?;
    bar.init_for_nsapp();
    Ok(bar)
}

pub fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    crate::verify_baked_bundle()?;
    let config = DesktopConfig::from_env()?;
    let webview_data_dir = config.data_dir.join("webview");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let (bridge_handle, mut push_rx) = runtime.block_on(LobbyBridgeHost::spawn(
        config,
        Arc::new(SystemBrowserOpener),
    ))?;

    let event_loop = EventLoopBuilder::<ShellEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Forward HostPush envelopes from LobbyBridgeHost to the main-thread WebView.
    let push_proxy = proxy.clone();
    runtime.spawn(async move {
        while let Some(push) = push_rx.recv().await {
            match encode_host_push_script(&push) {
                Ok(script) => {
                    if push_proxy
                        .send_event(ShellEvent::EvalScript(script))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(e) => tracing::warn!(error = %e, "failed to serialize HostPush"),
            }
        }
    });

    let toggle_id = MenuId::new("lobby.tray.toggle");
    let quit_id = MenuId::new("lobby.tray.quit");

    #[cfg(target_os = "macos")]
    let _macos_menu = build_macos_app_menu(&quit_id)?;

    let menu_proxy = proxy.clone();
    let toggle_for_handler = toggle_id.clone();
    let quit_for_handler = quit_id.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == toggle_for_handler {
            let _ = menu_proxy.send_event(ShellEvent::ToggleWindow);
        } else if event.id == quit_for_handler {
            let _ = menu_proxy.send_event(ShellEvent::Quit);
        }
    }));

    let window = WindowBuilder::new()
        .with_title("Chronista Lobby")
        .with_inner_size(LogicalSize::new(980.0, 680.0))
        .with_min_inner_size(LogicalSize::new(360.0, 480.0))
        .build(&event_loop)?;

    // Store WebView2 / WKWebView user data under `<data_dir>/webview` rather than beside the binary.
    let mut web_context = WebContext::new(Some(webview_data_dir));
    let ipc_bridge = bridge_handle.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_initialization_script(INIT_CONSOLE_BRIDGE_JS)
        .with_custom_protocol(APP_SCHEME.to_string(), move |_webview_id, request| {
            build_protocol_response(request.uri().path())
        })
        .with_navigation_handler(|url| {
            let allowed = is_allowed_navigation_url(&url);
            if !allowed {
                tracing::warn!(target: "webview", %url, "blocked external WebView navigation");
            }
            allowed
        })
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            ipc_bridge.dispatch_json(&req.into_body());
        })
        .with_url(INITIAL_URL)
        .build(&window)?;

    let mut tray_handles: Option<TrayHandles> = None;
    let mut shutting_down = false;

    event_loop.run(move |event, _, control_flow| {
        // Keep WebContext alive for the full lifetime of the WebView.
        let _ = &web_context;
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => match build_tray(&toggle_id, &quit_id) {
                Ok(handles) => {
                    tray_handles = Some(handles);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "failed to initialize system tray icon");
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if tray_handles.is_some() {
                    // Keep LobbyEngine & ambient presence alive in the tray when closing the window.
                    window.set_visible(false);
                } else {
                    // Fallback when tray initialization failed: exit cleanly instead of stranding a hidden process.
                    if !shutting_down {
                        shutting_down = true;
                        window.set_visible(false);
                        let _ = runtime.block_on(tokio::time::timeout(
                            SHELL_SHUTDOWN_TIMEOUT,
                            bridge_handle.shutdown(),
                        ));
                    }
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(ShellEvent::EvalScript(script)) => {
                if let Err(e) = webview.evaluate_script(&script) {
                    tracing::debug!(error = %e, "webview evaluate_script failed");
                }
            }
            Event::UserEvent(ShellEvent::ToggleWindow) => {
                if window.is_visible() {
                    window.set_visible(false);
                } else {
                    window.set_visible(true);
                    window.set_focus();
                }
            }
            Event::UserEvent(ShellEvent::Quit) => {
                if !shutting_down {
                    shutting_down = true;
                    window.set_visible(false);
                    tray_handles.take();
                    let _ = runtime.block_on(tokio::time::timeout(
                        SHELL_SHUTDOWN_TIMEOUT,
                        bridge_handle.shutdown(),
                    ));
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed if !shutting_down => {
                shutting_down = true;
                tray_handles.take();
                let _ = runtime.block_on(tokio::time::timeout(
                    SHELL_SHUTDOWN_TIMEOUT,
                    bridge_handle.shutdown(),
                ));
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_handler_locks_to_custom_protocol_origin_only() {
        assert!(is_allowed_navigation_url("lobby://localhost/"));
        assert!(is_allowed_navigation_url(
            "lobby://localhost/index.html#room"
        ));
        assert!(is_allowed_navigation_url("http://lobby.localhost/"));
        assert!(is_allowed_navigation_url("https://lobby.localhost/"));

        for blocked in [
            "https://hub.chronista.club/settings",
            "http://127.0.0.1:32800/callback",
            "http://lobby.localhost.evil.example/",
            "http://lobby.localhost:8080/",
            "lobby://evil.example/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
        ] {
            assert!(
                !is_allowed_navigation_url(blocked),
                "must block navigation to: {blocked}"
            );
        }
    }

    #[test]
    fn custom_protocol_serves_html_with_csp_for_index_and_404_for_other_paths() {
        for index_path in ["", "/", "/index.html"] {
            let resp = build_protocol_response(index_path);
            assert_eq!(resp.status().as_u16(), 200);
            assert_eq!(
                resp.headers()
                    .get("Content-Security-Policy")
                    .and_then(|h| h.to_str().ok()),
                Some(WEBVIEW_CSP)
            );
            assert_eq!(resp.body().len(), MAIN_HTML.len());
        }

        for miss in ["/favicon.ico", "/other.js", "/../Cargo.toml"] {
            let resp = build_protocol_response(miss);
            assert_eq!(resp.status().as_u16(), 404, "expected 404 for {miss}");
        }
    }

    #[test]
    fn generated_tray_icon_is_valid_rgba() {
        assert!(generate_tray_icon().is_ok());
    }
}
