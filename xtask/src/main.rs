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
//! - `schema`: regenerates `schemas/capsule.schema.json`.

mod overlay_parity;
mod render_parity;
mod scene_parity;

use std::process::{Command, ExitCode};

fn cargo(args: &[&str]) -> bool {
    eprintln!("▸ cargo {}", args.join(" "));
    Command::new(env!("CARGO")).args(args).status().is_ok_and(|s| s.success())
}

fn check() -> bool {
    let mut ok = cargo(&["fmt", "--all", "--check"])
        && cargo(&["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"])
        && cargo(&["test", "--workspace", "--locked"]);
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

fn parity() -> bool {
    if std::env::var_os("STUDIO_ORACLE_HOME").is_none() {
        eprintln!("✗ STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
        return false;
    }
    cargo(&["test", "--locked", "-p", "studio-core", "--test", "differential", "--", "--nocapture"])
        && cargo(&["test", "--locked", "-p", "studio-cli", "--test", "parity", "--", "--nocapture"])
        && cargo(&["test", "--locked", "-p", "studio-cli", "--test", "api_parity", "--", "--nocapture"])
        // the audio engine on the whole corpus: optimised build, one project at a time
        && cargo(&[
            "test", "--release", "--locked", "-p", "studio-audio", "--test", "oracle_parity", "--", "--nocapture",
            "--test-threads", "1",
        ])
}

fn schema() -> bool {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    eprintln!("▸ studio-rs schema");
    Command::new(env!("CARGO"))
        .args(["run", "--quiet", "--locked", "-p", "studio-cli", "--", "schema"])
        .env("STUDIO_HOME", root)
        .status()
        .is_ok_and(|s| s.success())
}

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let ok = match task.as_str() {
        "check" => check(),
        "parity" => parity(),
        "schema" => schema(),
        "scene-parity" => scene_parity::scene_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        "overlay-parity" => overlay_parity::overlay_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        "render-parity" => render_parity::render_parity(&std::env::args().skip(2).collect::<Vec<_>>()),
        _ => {
            eprintln!("usage : cargo xtask <check|parity|scene-parity|overlay-parity|render-parity|schema>");
            false
        }
    };
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
