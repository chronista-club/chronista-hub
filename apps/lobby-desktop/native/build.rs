//! Watches `../ui` sources and ensures `../ui/dist/index.html` exists before compiling.

use std::path::Path;
use std::process::Command;

fn watch_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            watch_dir(&path);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn try_build_with_bun(ui_dir: &Path) -> bool {
    let has_bun = Command::new("bun")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_bun {
        return false;
    }
    if !ui_dir.join("node_modules").is_dir() {
        let installed = Command::new("bun")
            .args(["install", "--frozen-lockfile"])
            .current_dir(ui_dir)
            .status()
            .is_ok_and(|s| s.success());
        if !installed {
            return false;
        }
    }
    Command::new("bun")
        .args(["run", "build"])
        .current_dir(ui_dir)
        .status()
        .is_ok_and(|s| s.success())
}

fn main() {
    let ui_dir = Path::new("../ui");
    let dist_html = ui_dir.join("dist/index.html");

    println!("cargo:rerun-if-changed={}", dist_html.display());
    println!(
        "cargo:rerun-if-changed={}",
        ui_dir.join("package.json").display()
    );
    watch_dir(&ui_dir.join("src"));
    watch_dir(&ui_dir.join("scripts"));

    if !dist_html.is_file() && !try_build_with_bun(ui_dir) {
        panic!(
            "apps/lobby-desktop/ui/dist/index.html does not exist and could not be built automatically.\n\
             Run `cd apps/lobby-desktop/ui && bun install --frozen-lockfile && bun run build` first."
        );
    }
    assert!(
        dist_html.is_file(),
        "apps/lobby-desktop/ui/dist/index.html was not produced by `bun run build`."
    );
}
