//! macOS & Windows native window, custom-protocol WebView, and system tray shell.

use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::path::Path;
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
use crate::bridge::{
    AuthStatus, HostPush, LobbyBridgeHost, SystemBrowserOpener, encode_host_push_script,
};
use crate::config::DesktopConfig;

pub const APP_SCHEME: &str = "lobby";
pub const INITIAL_URL: &str = "lobby://localhost/";
pub const WEBVIEW_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'";

const SHELL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);

/// Holds an advisory exclusive lock for `data_dir` so two desktop instances never share one state directory.
pub struct DataDirLock {
    _file: File,
}

pub fn acquire_data_dir_lock(data_dir: &Path) -> anyhow::Result<DataDirLock> {
    std::fs::create_dir_all(data_dir)?;
    let lock_path = data_dir.join("chronista-hub.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)?;
    match file.try_lock() {
        Ok(()) => Ok(DataDirLock { _file: file }),
        Err(std::fs::TryLockError::WouldBlock) => anyhow::bail!(
            "Chronista Hub is already running for data_dir {}",
            data_dir.display()
        ),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Coalesces consecutive `HostPush::State` messages into the latest state while keeping strict
/// ordering with intervening `Event` / `CommandResult` messages.
fn drain_coalesced_push(
    first: HostPush,
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<HostPush>,
) -> (HostPush, Option<HostPush>) {
    let HostPush::State { mut state } = first else {
        return (first, None);
    };
    while let Ok(next) = rx.try_recv() {
        match next {
            HostPush::State { state: newer } => state = newer,
            other => return (HostPush::State { state }, Some(other)),
        }
    }
    (HostPush::State { state }, None)
}

fn visibility_script(visible: bool) -> String {
    format!(
        "window.__LOBBY_VISIBILITY__ && window.__LOBBY_VISIBILITY__({});",
        if visible { "true" } else { "false" }
    )
}

fn shutdown_bridge(
    runtime: &tokio::runtime::Runtime,
    bridge_handle: &crate::bridge::LobbyBridgeHandle,
) {
    // Construct tokio::time::timeout inside `async` so non-Tokio UI threads never panic.
    let handle = bridge_handle.clone();
    runtime.block_on(async move {
        let _ = tokio::time::timeout(SHELL_SHUTDOWN_TIMEOUT, handle.shutdown()).await;
    });
}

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

/// Dock / `Cmd+Tab` 用のブランドアイコン（1024 透明キャンバスの (100,100) に 824 角丸 — macOS の寸法補正版）。
/// 生成元は `assets/brand/source.svg`（`python3 scripts/brand_assets.py`）。
#[cfg(target_os = "macos")]
pub const MACOS_DOCK_ICON_PNG: &[u8] = include_bytes!("../assets/icon-macos.png");

/// Windows のウィンドウ（タイトルバー・タスクバー）用 64x64 ブランドアイコン。
pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../assets/icon-window-64.png");

/// 同梱 PNG を `(RGBA8, width, height)` に戻す（`tao::window::Icon::from_rgba` が受け取る形）。
pub fn decode_png_rgba(bytes: &[u8]) -> anyhow::Result<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info()?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| anyhow::anyhow!("PNG output buffer size overflows"))?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf)?;
    anyhow::ensure!(
        info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight,
        "brand icon must decode to RGBA8 (got {:?} / {:?})",
        info.color_type,
        info.bit_depth
    );
    buf.truncate(info.buffer_size());
    Ok((buf, info.width, info.height))
}

/// `cargo run` や素の `./target/debug/chronista-hub` で起動しても、Dock と `Cmd+Tab` に汎用の白いアイコンでなく
/// ブランドアイコンを出す。`.app` バンドル（`CFBundleIconFile`）では同じ絵を上書きするだけ。メインスレッドで呼ぶ。
#[cfg(target_os = "macos")]
fn apply_macos_dock_icon() -> anyhow::Result<()> {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let mtm = MainThreadMarker::new()
        .ok_or_else(|| anyhow::anyhow!("Dock icon must be set on the main thread"))?;
    let data = NSData::with_bytes(MACOS_DOCK_ICON_PNG);
    let image = NSImage::initWithData(NSImage::alloc(), &data)
        .ok_or_else(|| anyhow::anyhow!("NSImage rejected the embedded icon PNG"))?;
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: メインスレッド（mtm で保証）から、生存中の NSImage を渡している。
    unsafe { app.setApplicationIconImage(Some(&image)) };
    Ok(())
}

#[cfg(target_os = "windows")]
fn windows_window_icon() -> Option<tao::window::Icon> {
    let icon = decode_png_rgba(WINDOW_ICON_PNG).and_then(|(rgba, w, h)| {
        tao::window::Icon::from_rgba(rgba, w, h)
            .map_err(|e| anyhow::anyhow!("window icon creation failed: {e}"))
    });
    match icon {
        Ok(icon) => Some(icon),
        Err(e) => {
            tracing::warn!(error = %e, "failed to load window icon; using the default");
            None
        }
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

#[cfg(target_os = "macos")]
fn activate_macos_app() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Returns the updated `AuthStatus` and whether the native window should be brought to the front
/// (when an interactive login attempt finishes, transitioning out of `LoggingIn`).
pub fn should_focus_window_on_push(
    prev: Option<AuthStatus>,
    push: &HostPush,
) -> (Option<AuthStatus>, bool) {
    match push {
        HostPush::State { state } => {
            let next = state.auth.status;
            let focus = prev == Some(AuthStatus::LoggingIn) && next != AuthStatus::LoggingIn;
            (Some(next), focus)
        }
        HostPush::Event { .. } | HostPush::CommandResult { .. } => (prev, false),
    }
}

#[derive(Debug, Clone)]
enum ShellEvent {
    EvalScript(String),
    FocusWindow,
    ToggleWindow,
    Quit,
}

struct TrayHandles {
    _tray: TrayIcon,
    _menu: Menu,
}

fn build_tray(toggle_id: &MenuId, quit_id: &MenuId) -> anyhow::Result<TrayHandles> {
    let menu = Menu::new();
    let toggle_item = MenuItem::with_id(toggle_id.clone(), "Hub を表示 / 隠す", true, None);
    let sep = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id(quit_id.clone(), "Chronista Hub を終了", true, None);
    menu.append(&toggle_item)?;
    menu.append(&sep)?;
    menu.append(&quit_item)?;

    let icon = generate_tray_icon()?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Chronista Hub")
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
        "Chronista Hub を終了",
        true,
        Some(muda::accelerator::Accelerator::new(
            Some(muda::accelerator::Modifiers::SUPER),
            muda::accelerator::Code::KeyQ,
        )),
    );

    let app_submenu = Submenu::with_items(
        "Chronista Hub",
        true,
        &[
            &PredefinedMenuItem::about(Some("About Chronista Hub"), None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide Chronista Hub")),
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
    let _data_dir_lock = acquire_data_dir_lock(&config.data_dir)?;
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
        let mut prev_auth = None;
        let mut send_push = |push: HostPush| -> bool {
            let (next_auth, should_focus) = should_focus_window_on_push(prev_auth, &push);
            prev_auth = next_auth;
            match encode_host_push_script(&push) {
                Ok(script) => {
                    if push_proxy
                        .send_event(ShellEvent::EvalScript(script))
                        .is_err()
                    {
                        return false;
                    }
                    if should_focus && push_proxy.send_event(ShellEvent::FocusWindow).is_err() {
                        return false;
                    }
                }
                Err(e) => tracing::warn!(error = %e, "failed to serialize HostPush"),
            }
            true
        };
        while let Some(first) = push_rx.recv().await {
            let (primary, trailing) = drain_coalesced_push(first, &mut push_rx);
            if !send_push(primary) {
                break;
            }
            if let Some(rest) = trailing
                && !send_push(rest)
            {
                break;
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
        .with_title("Chronista Hub")
        .with_inner_size(LogicalSize::new(980.0, 680.0))
        .with_min_inner_size(LogicalSize::new(360.0, 480.0));
    #[cfg(target_os = "windows")]
    let window = window.with_window_icon(windows_window_icon());
    let window = window.build(&event_loop)?;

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
            Event::NewEvents(StartCause::Init) => {
                // Init は applicationDidFinishLaunching の後に届く。起動処理に上書きされないようここで設定し、
                // 失敗しても起動は止めない。
                #[cfg(target_os = "macos")]
                if let Err(e) = apply_macos_dock_icon() {
                    tracing::warn!(error = %e, "failed to set Dock icon; using the default");
                }
                match build_tray(&toggle_id, &quit_id) {
                    Ok(handles) => {
                        tray_handles = Some(handles);
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "failed to initialize system tray icon");
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(focused),
                ..
            } => {
                #[cfg(not(target_os = "windows"))]
                let _ = webview.evaluate_script(&visibility_script(focused && window.is_visible()));
                #[cfg(target_os = "windows")]
                if focused && window.is_visible() {
                    let _ = webview.evaluate_script(&visibility_script(true));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if tray_handles.is_some() {
                    // Keep LobbyEngine & ambient presence alive in the tray when closing the window.
                    window.set_visible(false);
                    let _ = webview.evaluate_script(&visibility_script(false));
                } else {
                    // Fallback when tray initialization failed: exit cleanly instead of stranding a hidden process.
                    if !shutting_down {
                        shutting_down = true;
                        window.set_visible(false);
                        let _ = webview.evaluate_script(&visibility_script(false));
                        shutdown_bridge(&runtime, &bridge_handle);
                    }
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(ShellEvent::EvalScript(script)) => {
                if let Err(e) = webview.evaluate_script(&script) {
                    tracing::debug!(error = %e, "webview evaluate_script failed");
                }
            }
            Event::UserEvent(ShellEvent::FocusWindow) => {
                window.set_visible(true);
                window.set_focus();
                let _ = webview.evaluate_script(&visibility_script(true));
                #[cfg(target_os = "macos")]
                activate_macos_app();
            }
            Event::UserEvent(ShellEvent::ToggleWindow) => {
                if window.is_visible() {
                    window.set_visible(false);
                    let _ = webview.evaluate_script(&visibility_script(false));
                } else {
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.evaluate_script(&visibility_script(true));
                    #[cfg(target_os = "macos")]
                    activate_macos_app();
                }
            }
            Event::UserEvent(ShellEvent::Quit) => {
                if !shutting_down {
                    shutting_down = true;
                    window.set_visible(false);
                    tray_handles.take();
                    shutdown_bridge(&runtime, &bridge_handle);
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed if !shutting_down => {
                shutting_down = true;
                tray_handles.take();
                shutdown_bridge(&runtime, &bridge_handle);
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_bridge_does_not_panic_from_non_tokio_thread() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!(
            "chronista-shell-shutdown-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cfg = DesktopConfig {
            data_dir: dir.clone(),
            ..DesktopConfig::default()
        };
        let (handle, _rx) = runtime
            .block_on(LobbyBridgeHost::spawn(
                cfg,
                Arc::new(crate::bridge::SystemBrowserOpener),
            ))
            .unwrap();
        shutdown_bridge(&runtime, &handle);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
    fn embedded_brand_icons_decode_to_rgba8() {
        let (rgba, w, h) = decode_png_rgba(WINDOW_ICON_PNG).unwrap();
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let alpha = rgba.iter().skip(3).step_by(4);
        assert!(
            alpha.clone().any(|a| *a == 0) && alpha.clone().any(|a| *a == 255),
            "window icon keeps rounded transparent corners around an opaque body"
        );

        #[cfg(target_os = "macos")]
        {
            let (dock, w, h) = decode_png_rgba(MACOS_DOCK_ICON_PNG).unwrap();
            assert_eq!((w, h), (1024, 1024));
            // Dock 寸法補正: 1024 キャンバスの外周 100px は透明（中身は (100,100) に 824）。
            let alpha_at = |x: usize, y: usize| dock[(y * 1024 + x) * 4 + 3];
            assert_eq!(alpha_at(50, 512), 0);
            assert_eq!(alpha_at(512, 50), 0);
            assert_eq!(alpha_at(512, 512), 255);
        }

        assert!(decode_png_rgba(b"not a png").is_err());
    }

    #[test]
    fn generated_tray_icon_is_valid_rgba() {
        assert!(generate_tray_icon().is_ok());
    }

    #[test]
    fn focuses_window_only_when_leaving_logging_in() {
        let state_push = |status: AuthStatus| HostPush::State {
            state: Box::new(crate::bridge::LobbyHostState {
                auth: crate::bridge::AuthView {
                    status,
                    error: None,
                },
                hub: crate::bridge::HubInfo {
                    unison_endpoint: "hub.chronista.club:12879".into(),
                    public_web_url: "https://hub.chronista.club".into(),
                },
                features: crate::bridge::LobbyFeatures::default(),
                theme: "oldschool-dark".into(),
                snapshot: chronista_hub_lobby_core::LobbySnapshot::default(),
                active_room_detail: None,
                org_details: Default::default(),
                room_progress: Default::default(),
            }),
        };

        assert_eq!(
            should_focus_window_on_push(None, &state_push(AuthStatus::LoggedIn)),
            (Some(AuthStatus::LoggedIn), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggedOut),
                &state_push(AuthStatus::LoggingIn)
            ),
            (Some(AuthStatus::LoggingIn), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggingIn),
                &state_push(AuthStatus::LoggingIn)
            ),
            (Some(AuthStatus::LoggingIn), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggingIn),
                &state_push(AuthStatus::LoggedIn)
            ),
            (Some(AuthStatus::LoggedIn), true)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggingIn),
                &HostPush::Event {
                    event: chronista_hub_lobby_core::LobbyEvent::Connected,
                }
            ),
            (Some(AuthStatus::LoggingIn), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggingIn),
                &state_push(AuthStatus::LoggedOut)
            ),
            (Some(AuthStatus::LoggedOut), true)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggedIn),
                &state_push(AuthStatus::LoggedIn)
            ),
            (Some(AuthStatus::LoggedIn), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggedIn),
                &state_push(AuthStatus::LoggedOut)
            ),
            (Some(AuthStatus::LoggedOut), false)
        );
        assert_eq!(
            should_focus_window_on_push(
                Some(AuthStatus::LoggingIn),
                &HostPush::CommandResult {
                    request_id: "r1".into(),
                    ok: true,
                    error: None,
                }
            ),
            (Some(AuthStatus::LoggingIn), false)
        );
    }

    #[test]
    fn data_dir_lock_prevents_second_instance_and_releases_on_drop() {
        let dir = std::env::temp_dir().join(format!(
            "chronista-lock-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = acquire_data_dir_lock(&dir).expect("first lock succeeds");
        let err = acquire_data_dir_lock(&dir)
            .err()
            .expect("second lock must fail");
        assert!(err.to_string().contains("already running"));
        drop(first);
        assert!(acquire_data_dir_lock(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drain_coalesced_push_keeps_latest_state_before_event() {
        let mk_state = |theme: &str| HostPush::State {
            state: Box::new(crate::bridge::LobbyHostState {
                auth: crate::bridge::AuthView {
                    status: AuthStatus::LoggedIn,
                    error: None,
                },
                hub: crate::bridge::HubInfo {
                    unison_endpoint: "h".into(),
                    public_web_url: "https://h".into(),
                },
                features: crate::bridge::LobbyFeatures::default(),
                theme: theme.into(),
                snapshot: chronista_hub_lobby_core::LobbySnapshot::default(),
                active_room_detail: None,
                org_details: Default::default(),
                room_progress: Default::default(),
            }),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(mk_state("t2")).unwrap();
        tx.send(mk_state("t3")).unwrap();
        tx.send(HostPush::CommandResult {
            request_id: "req_1".into(),
            ok: true,
            error: None,
        })
        .unwrap();
        let (primary, trailing) = drain_coalesced_push(mk_state("t1"), &mut rx);
        match primary {
            HostPush::State { state } => assert_eq!(state.theme, "t3"),
            other => panic!("expected state, got {other:?}"),
        }
        assert!(matches!(
            trailing,
            Some(HostPush::CommandResult { request_id, .. }) if request_id == "req_1"
        ));
    }
}
