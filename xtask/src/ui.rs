//! `cargo xtask ui [--dev]`: builds the web UI (`crates/chronophone-ui`) into `ui/dist`, the folder
//! `studio ui` serves: `index.html`, `app.js` and `app_bg.wasm` (wasm-bindgen), `app.css`
//! (the stylesheets in cascade order, fonts first) and the fonts in `assets/`.
//!
//! Needs the `wasm32-unknown-unknown` target and the wasm-bindgen CLI of the exact version the
//! lock file holds; `wasm-opt` (binaryen) shrinks the module further when it is installed.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The stylesheets, in the order of the TypeScript UI's `styles.css`.
const STYLES: [&str; 12] = [
    "fonts",
    "base",
    "shell",
    "controls",
    "home",
    "project",
    "steps",
    "assistant",
    "views",
    "jobs",
    "toasts",
    "shot-editor",
];

fn root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::canonicalize(&root).unwrap_or(root)
}

/// The version of `wasm-bindgen` in Cargo.lock.
fn locked_bindgen(root: &Path) -> Option<String> {
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).ok()?;
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line == "name = \"wasm-bindgen\"" {
            return lines.next()?.strip_prefix("version = \"")?.strip_suffix('"').map(str::to_owned);
        }
    }
    None
}

fn run(cmd: &mut Command) -> bool {
    eprintln!("▸ {}", format!("{cmd:?}").replace('"', ""));
    cmd.status().is_ok_and(|s| s.success())
}

fn copy_dir(from: &Path, to: &Path, ext: &str) -> std::io::Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == ext) {
            std::fs::copy(&p, to.join(p.file_name().unwrap_or_default()))?;
            n += 1;
        }
    }
    Ok(n)
}

fn size(p: &Path) -> String {
    std::fs::metadata(p).map_or_else(|_| "?".to_owned(), |m| format!("{} Ko", m.len().div_ceil(1024)))
}

/// Builds the UI; false on failure, with the reason printed.
pub fn ui(args: &[String]) -> bool {
    let root = root();
    let release = !args.iter().any(|a| a == "--dev");
    let Some(version) = locked_bindgen(&root) else {
        eprintln!("✗ wasm-bindgen absent de Cargo.lock");
        return false;
    };
    let cli = Command::new("wasm-bindgen").arg("--version").output();
    let found = cli.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    if found.as_deref() != Some(&format!("wasm-bindgen {version}")) {
        eprintln!(
            "✗ wasm-bindgen {version} requis (trouvé : {}) : cargo install wasm-bindgen-cli --version {version} --locked",
            found.as_deref().unwrap_or("rien")
        );
        return false;
    }
    let mut build = Command::new(env!("CARGO"));
    build.args(["build", "--locked", "-p", "chronophone-ui", "--target", "wasm32-unknown-unknown"]);
    if release {
        build.arg("--release");
    }
    if !run(&mut build) {
        eprintln!("  (cible absente ? rustup target add wasm32-unknown-unknown)");
        return false;
    }
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let wasm = target
        .join("wasm32-unknown-unknown")
        .join(if release { "release" } else { "debug" })
        .join("chronophone-ui.wasm");
    let out = root.join("ui").join("dist");
    // the folder is the build's own: start clean so no stale file is served
    if out.exists() && std::fs::remove_dir_all(&out).is_err() {
        eprintln!("✗ impossible de vider {}", out.display());
        return false;
    }
    let bindgen = run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--remove-name-section", "--remove-producers-section"])
        .args(["--out-name", "app", "--out-dir"])
        .arg(&out)
        .arg(&wasm));
    if !bindgen {
        return false;
    }
    let module = out.join("app_bg.wasm");
    if release && Command::new("wasm-opt").arg("--version").output().is_ok_and(|o| o.status.success()) {
        run(Command::new("wasm-opt")
            .args(["-Os", "--enable-bulk-memory", "--enable-nontrapping-float-to-int", "-o"])
            .arg(&module)
            .arg(&module));
    }
    let ui = root.join("crates").join("chronophone-ui");
    let mut css =
        String::from("/* Chronophone : feuilles de crates/chronophone-ui/style, dans l'ordre de la cascade. */\n");
    for name in STYLES {
        match std::fs::read_to_string(ui.join("style").join(format!("{name}.css"))) {
            Ok(text) => css.push_str(&text),
            Err(e) => {
                eprintln!("✗ style/{name}.css : {e}");
                return false;
            }
        }
    }
    let written = std::fs::write(out.join("app.css"), css)
        .and_then(|()| std::fs::copy(ui.join("index.html"), out.join("index.html")).map(|_| ()))
        .and_then(|()| copy_dir(&ui.join("assets").join("fonts"), &out.join("assets"), "woff2"));
    match written {
        Ok(fonts) => {
            eprintln!(
                "✓ {} : app_bg.wasm {}, app.js {}, app.css {}, {fonts} polices",
                out.display(),
                size(&module),
                size(&out.join("app.js")),
                size(&out.join("app.css"))
            );
            true
        }
        Err(e) => {
            eprintln!("✗ {}: {e}", out.display());
            false
        }
    }
}

/// `cargo xtask ui-parity`: builds the CLI and the UI (release), then drives both web UIs through
/// the same scenarios (`crates/chronophone-ui/e2e/parity.mjs`). Needs `STUDIO_ORACLE_HOME` (the
/// TypeScript studio, built, with its `node_modules` and Playwright's Chromium) and node.
pub fn ui_parity(args: &[String]) -> bool {
    if std::env::var_os("STUDIO_ORACLE_HOME").is_none() {
        eprintln!("✗ STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
        return false;
    }
    let root = root();
    run(Command::new(env!("CARGO")).current_dir(&root).args([
        "build",
        "--release",
        "--locked",
        "-p",
        "chronophone-cli",
    ])) && ui(&[])
        && run(Command::new("node").current_dir(&root).arg("crates/chronophone-ui/e2e/parity.mjs").args(args))
}
