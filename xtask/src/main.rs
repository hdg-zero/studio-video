//! Repository tasks, run with `cargo xtask <task>`:
//!
//! - `check`: format, clippy (warnings are errors), tests, and `cargo deny` when installed;
//! - `parity`: the parity and differential suites against the TypeScript studio
//!   (`STUDIO_ORACLE_HOME` must point to it, built, with its `node_modules`; python3 with numpy
//!   and ffmpeg for the audio suites);
//! - `scene-parity <project> [--all] [<scene>…]`: the pictures of a ported project against its
//!   TypeScript scenes (`scenes-ts/`), image by image (see [`scene_parity`]);
//! - `overlay-parity [<project>…]`: the 2-D layer of the TypeScript studio's corpus, image by
//!   image (see [`overlay_parity`]);
//! - `render-parity <project|template> [--draft] [--cache] [--resume]`: the videos of both studios,
//!   their metadata and sampled frames, the cache scenarios and the resumption after Ctrl+C (see
//!   [`render_parity`]);
//! - `bench <project> [--gpu auto|gpu|cpu] [--json]`: what a frame costs, stage by stage (see
//!   `docs/performance.md`);
//! - `schema`: regenerates `schemas/capsule.schema.json`;
//! - `ui [--dev]`: builds the web UI into `ui/dist` (see [`ui`]);
//! - `ui-parity`: both web UIs through the same scenarios, compared request by request, text by
//!   text and screenshot by screenshot (see [`ui::ui_parity`]).

mod overlay_parity;
mod render_parity;
mod scene_parity;
mod ui;

use std::process::{Command, ExitCode};

fn cargo(args: &[&str]) -> bool {
    eprintln!("▸ cargo {}", args.join(" "));
    Command::new(env!("CARGO")).args(args).status().is_ok_and(|s| s.success())
}

fn check() -> bool {
    let mut ok = no_ignored_sources()
        && cargo(&["fmt", "--all", "--check"])
        && cargo(&["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"])
        && wasm_clippy()
        && cargo(&["test", "--workspace", "--locked"]);
    if ok && !software_adapter() {
        eprintln!(
            "! aucun adaptateur logiciel (lavapipe) : comparaison des images du modèle sautée (Arch : sudo pacman -S vulkan-swrast)"
        );
    }
    if ok {
        if Command::new(env!("CARGO")).args(["deny", "--version"]).output().is_ok_and(|o| o.status.success()) {
            ok = cargo(&["deny", "check"]);
        } else {
            eprintln!(
                "! cargo deny absent : vérification des licences et avis de sécurité sautée (cargo install cargo-deny)"
            );
        }
    }
    ok
}

/// The sources and test data are all versioned: a file that `.gitignore` hides under `crates/`,
/// `xtask/` or `templates/` passes here and fails on a fresh clone (a test video once did).
fn no_ignored_sources() -> bool {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let Ok(out) = Command::new("git")
        .args(["ls-files", "--others", "--ignored", "--exclude-standard", "--", "crates", "xtask", "templates"])
        .current_dir(root)
        .output()
    else {
        return true;
    };
    let hidden: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect();
    if hidden.is_empty() {
        return true;
    }
    eprintln!("✗ fichiers ignorés par git sous les sources (absents d'un clone) :");
    for f in &hidden {
        eprintln!("    {f}");
    }
    false
}

/// Whether the binary the tests built finds a software rasteriser (`doctor --json`); the tests
/// that compare images with the oracle's need one and are skipped otherwise.
fn software_adapter() -> bool {
    let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/chronophone");
    let Ok(out) = Command::new(bin).args(["doctor", "--json"]).output() else {
        return true;
    };
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    report["checks"]
        .as_array()
        .is_some_and(|c| c.iter().any(|c| c["label"] == "adaptateur logiciel" && c["ok"] == true))
}

/// Clippy on the web UI as the browser runs it (its `wasm32` code paths), when the target is
/// installed.
fn wasm_clippy() -> bool {
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l == "wasm32-unknown-unknown"));
    if !installed {
        eprintln!(
            "! cible wasm32-unknown-unknown absente : clippy de l'interface web sauté (rustup target add wasm32-unknown-unknown)"
        );
        return true;
    }
    cargo(&["clippy", "--locked", "-p", "chronophone-ui", "--target", "wasm32-unknown-unknown", "--", "-D", "warnings"])
}

fn parity() -> bool {
    if std::env::var_os("STUDIO_ORACLE_HOME").is_none() {
        eprintln!("✗ STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
        return false;
    }
    cargo(&["test", "--locked", "-p", "chronophone-core", "--test", "differential", "--", "--nocapture"])
        && cargo(&["test", "--locked", "-p", "chronophone-cli", "--test", "parity", "--", "--nocapture"])
        && cargo(&["test", "--locked", "-p", "chronophone-cli", "--test", "api_parity", "--", "--nocapture"])
        // the audio engine on the whole corpus: optimised build, one project at a time
        && cargo(&[
            "test", "--release", "--locked", "-p", "chronophone-audio", "--test", "oracle_parity", "--", "--nocapture",
            "--test-threads", "1",
        ])
}

fn bench(args: &[String]) -> bool {
    let mut all = vec!["run", "--release", "--locked", "-p", "chronophone-render", "--example", "bench", "--"];
    all.extend(args.iter().map(String::as_str));
    cargo(&all)
}

fn schema() -> bool {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    eprintln!("▸ chronophone schema");
    Command::new(env!("CARGO"))
        .args(["run", "--quiet", "--locked", "-p", "chronophone-cli", "--", "schema"])
        .env("CHRONOPHONE_HOME", root)
        .status()
        .is_ok_and(|s| s.success())
}

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let ok = match task.as_str() {
        "check" => check(),
        "parity" => parity(),
        "bench" => bench(&std::env::args().skip(2).collect::<Vec<_>>()),
        "schema" => schema(),
        "scene-parity" => scene_parity::scene_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        "overlay-parity" => overlay_parity::overlay_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        "render-parity" => render_parity::render_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        "ui" => ui::ui(&std::env::args().skip(2).collect::<Vec<_>>()),
        "ui-parity" => ui::ui_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        _ => {
            eprintln!(
                "usage : cargo xtask <check|parity|scene-parity|overlay-parity|render-parity|bench|schema|ui|ui-parity>"
            );
            false
        }
    };
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
