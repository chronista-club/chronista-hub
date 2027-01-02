//! `apps/hub-web` を（bun があれば）ビルドし、`dist/assets/*` をバイナリへ埋め込む表を `OUT_DIR/web_assets.rs` に書く。
//!
//! - dist が無い・入力より古いとき: bun で `bun install --frozen-lockfile && bun run build`。
//! - bun が無い環境（Docker の rust stage 等）: 既にある dist をそのまま使う（Dockerfile は web-builder stage で作って渡す）。
//! - bun があるのに build が失敗した・dist も bun も無い: 止まる（古い UI や UI の無いバイナリを黙って出さない）。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn collect_and_watch_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_and_watch_dir(&path, out);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
            out.push(path);
        }
    }
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn inputs_newer_than(inputs: &[PathBuf], output: &Path) -> bool {
    let Some(built) = mtime(output) else {
        return true;
    };
    inputs
        .iter()
        .any(|input| mtime(input).is_some_and(|t| t > built))
}

enum Bun {
    Built,
    Missing,
    Failed,
}

fn try_build_with_bun(web_dir: &Path) -> Bun {
    match Command::new("bun").arg("--version").output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            eprintln!(
                "bun --version exited with {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr)
            );
            return Bun::Failed;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Bun::Missing,
        Err(e) => {
            eprintln!("failed to run `bun --version`: {e}");
            return Bun::Failed;
        }
    }
    if !web_dir.join("node_modules").is_dir() {
        let installed = Command::new("bun")
            .args(["install", "--frozen-lockfile"])
            .current_dir(web_dir)
            .status()
            .is_ok_and(|s| s.success());
        if !installed {
            return Bun::Failed;
        }
    }
    let built = Command::new("bun")
        .args(["run", "build"])
        .current_dir(web_dir)
        .status()
        .is_ok_and(|s| s.success());
    if built { Bun::Built } else { Bun::Failed }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// manifest.json は `{"js":"app.<hash>.js","css":"app.<hash>.css","favicon":…,"appleTouchIcon":…}` の平たい JSON。
fn manifest_value(manifest: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let at = manifest
        .find(&needle)
        .unwrap_or_else(|| panic!("apps/hub-web/dist/manifest.json lacks \"{key}\""));
    let rest = &manifest[at + needle.len()..];
    let start = rest.find('"').expect("manifest value") + 1;
    let end = rest[start..].find('"').expect("manifest value end") + start;
    rest[start..end].to_string()
}

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"));
    let web_dir = manifest_dir.join("../../apps/hub-web");
    let dist = web_dir.join("dist");
    let manifest = dist.join("manifest.json");

    let mut inputs = Vec::new();
    for file in ["package.json", "bun.lock", "tsconfig.json"] {
        let path = web_dir.join(file);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
            inputs.push(path);
        }
    }
    for dir in ["src", "scripts", "vendor"] {
        collect_and_watch_dir(&web_dir.join(dir), &mut inputs);
    }
    // テーマ一覧・メニュー UI・CSS はロビーと共有している（Dockerfile / apps/hub-web/scripts/build.mjs 参照）。
    for rel in [
        "../../apps/lobby-desktop/ui/src/theme.ts",
        "../../apps/lobby-desktop/ui/src/theme-menu.css",
        "../../apps/lobby-desktop/ui/src/components/ThemeMenu.tsx",
    ] {
        let path = manifest_dir.join(rel);
        println!("cargo:rerun-if-changed={}", path.display());
        inputs.push(path);
    }
    // ブランドアイコン（scripts/brand_assets.py の生成物）は hub-web の build.mjs が dist/assets へ写す。
    for icon in ["favicon.png", "apple-touch-icon.png"] {
        let path = manifest_dir.join("../../assets/brand/generated").join(icon);
        println!("cargo:rerun-if-changed={}", path.display());
        inputs.push(path);
    }

    if !manifest.is_file() || inputs_newer_than(&inputs, &manifest) {
        match try_build_with_bun(&web_dir) {
            Bun::Built => {}
            // bun があるのに作れないなら、古い dist を黙って埋め込まない。
            Bun::Failed => panic!(
                "`bun` failed in apps/hub-web (see the output above); refusing to embed a stale dist."
            ),
            Bun::Missing if manifest.is_file() => {}
            Bun::Missing => panic!(
                "apps/hub-web/dist is missing and bun is not installed.\n\
                 Run `cd apps/hub-web && bun install --frozen-lockfile && bun run build` first."
            ),
        }
    }
    println!("cargo:rerun-if-changed={}", manifest.display());

    let manifest_text = std::fs::read_to_string(&manifest).expect("read dist/manifest.json");
    let js = manifest_value(&manifest_text, "js");
    let css = manifest_value(&manifest_text, "css");
    let favicon = manifest_value(&manifest_text, "favicon");
    let apple_touch_icon = manifest_value(&manifest_text, "appleTouchIcon");

    let assets_dir = dist.join("assets");
    let mut files: Vec<_> = std::fs::read_dir(&assets_dir)
        .expect("apps/hub-web/dist/assets")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    for name in [&js, &css, &favicon, &apple_touch_icon] {
        assert!(
            assets_dir.join(name).is_file(),
            "dist/manifest.json names {name}, but dist/assets/{name} is missing"
        );
    }

    let mut code = String::new();
    writeln!(code, "pub const APP_JS: &str = {js:?};").unwrap();
    writeln!(code, "pub const APP_CSS: &str = {css:?};").unwrap();
    writeln!(code, "pub const FAVICON: &str = {favicon:?};").unwrap();
    writeln!(
        code,
        "pub const APPLE_TOUCH_ICON: &str = {apple_touch_icon:?};"
    )
    .unwrap();
    writeln!(code, "pub static ASSETS: &[(&str, &str, &[u8])] = &[").unwrap();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let abs = path.canonicalize().expect("canonical asset path");
        writeln!(
            code,
            "    ({name:?}, {ctype:?}, include_bytes!({abs:?})),",
            ctype = content_type(&name),
            abs = abs.display().to_string()
        )
        .unwrap();
    }
    writeln!(code, "];").unwrap();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("web_assets.rs");
    std::fs::write(out, code).expect("write web_assets.rs");
}
