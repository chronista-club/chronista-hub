#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use chronista_hub_lobby_desktop::config::DesktopConfig;
use chronista_hub_lobby_desktop::verify_baked_bundle;

fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("chronista-lobby {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--check-bundle") {
        let len = verify_baked_bundle()?;
        let cfg = DesktopConfig::from_env()?;
        println!(
            "chronista-lobby {}: baked UI bundle OK ({} bytes, endpoint={})",
            env!("CARGO_PKG_VERSION"),
            len,
            cfg.unison_endpoint
        );
        return Ok(());
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        anyhow::ensure!(
            args.is_empty(),
            "unknown arguments: {:?} (supported: --version, --check-bundle)",
            args
        );
        chronista_hub_lobby_desktop::shell::run()
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        anyhow::bail!(
            "chronista-lobby native GUI shell is only supported on macOS and Windows (use --check-bundle to verify the embedded bundle)"
        )
    }
}
