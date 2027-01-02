//! Watches `../ui` sources and rebuilds `../ui/dist/index.html` when missing or older than UI inputs.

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

fn inputs_newer_than_dist(inputs: &[PathBuf], dist_html: &Path) -> bool {
    let Some(dist_mtime) = mtime(dist_html) else {
        return true;
    };
    inputs
        .iter()
        .any(|input| mtime(input).is_some_and(|t| t > dist_mtime))
}

enum Bun {
    Built,
    Missing,
    Failed,
}

fn try_build_with_bun(ui_dir: &Path) -> Bun {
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
    if !ui_dir.join("node_modules").is_dir() {
        let installed = Command::new("bun")
            .args(["install", "--frozen-lockfile"])
            .current_dir(ui_dir)
            .status()
            .is_ok_and(|s| s.success());
        if !installed {
            return Bun::Failed;
        }
    }
    let built = Command::new("bun")
        .args(["run", "build"])
        .current_dir(ui_dir)
        .status()
        .is_ok_and(|s| s.success());
    if built { Bun::Built } else { Bun::Failed }
}

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"));
    let ui_dir = manifest_dir.join("../ui");
    let dist_html = ui_dir.join("dist/index.html");

    let mut watched_inputs = Vec::new();
    for file in ["package.json", "bun.lock", "tsconfig.json"] {
        let path = ui_dir.join(file);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
            watched_inputs.push(path);
        }
    }
    collect_and_watch_dir(&ui_dir.join("src"), &mut watched_inputs);
    collect_and_watch_dir(&ui_dir.join("scripts"), &mut watched_inputs);

    let needs_rebuild = !dist_html.is_file() || inputs_newer_than_dist(&watched_inputs, &dist_html);
    if needs_rebuild {
        match try_build_with_bun(&ui_dir) {
            Bun::Built => {}
            Bun::Failed => panic!(
                "`bun` failed in apps/lobby-desktop/ui (see the output above); refusing to embed a stale dist/index.html."
            ),
            Bun::Missing if dist_html.is_file() => {}
            Bun::Missing => panic!(
                "apps/lobby-desktop/ui/dist/index.html is missing and bun is not installed.\n\
                 Run `cd apps/lobby-desktop/ui && bun install --frozen-lockfile && bun run build` first."
            ),
        }
    } else {
        // Watch dist/index.html in steady state so deleting it triggers a rebuild without causing
        // an extra rerun cycle when build.rs itself just wrote dist/index.html.
        println!("cargo:rerun-if-changed={}", dist_html.display());
    }

    assert!(
        dist_html.is_file(),
        "apps/lobby-desktop/ui/dist/index.html was not produced by `bun run build`."
    );
}
