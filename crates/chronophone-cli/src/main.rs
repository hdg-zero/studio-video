//! `studio` command-line entry point: dispatches to one command per pipeline step.
//!
//! Global flags: `--verbose` (debug log), `--json` (print the command's result as JSON on
//! stdout; human messages stay on stderr). Ctrl+C cancels the running step cleanly; a second one
//! exits at once with code 130.

mod args;
mod commands;

use chronophone_core::log::{self, color};
use chronophone_core::{Error, json};
use std::io::Write as _;
use std::process::ExitCode;
use tokio_util::sync::CancellationToken;

fn help() -> String {
    let width = commands::COMMANDS.iter().map(|c| c.name.chars().count()).max().unwrap_or(0);
    let lines: Vec<String> = commands::COMMANDS
        .iter()
        .map(|c| format!("  {}  {}", chronophone_core::js::pad_end(c.name, width), c.summary))
        .collect();
    format!(
        "{} : capsules vidéo narrées (Three.js, voix off, musique, sous-titres)

Usage : chronophone <commande> [arguments] [--json] [--verbose]

{}

Chaîne habituelle : new → (capsule.json + scenes/) → tts → timeline → music → stills → render
`chronophone status <projet>` indique la prochaine étape. `chronophone ui` ouvre l'interface web.
`chronophone help <commande>` pour le détail. Documentation : docs/README.md",
        color::bold("chronophone"),
        lines.join("\n")
    )
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
}

/// Runs the command line; `Ok(None)` when nothing is to be printed as JSON.
async fn run(argv: &[String], cancel: &CancellationToken) -> Result<Option<(bool, serde_json::Value)>, Error> {
    let (name, rest) = match argv.split_first() {
        Some((n, r)) => (n.as_str(), r),
        None => ("", &[][..]),
    };
    if name == "--version" || name == "-V" {
        // addition of the Rust studio (the TypeScript one has no --version)
        print(&format!("chronophone {} ({})", env!("CARGO_PKG_VERSION"), env!("CHRONOPHONE_COMMIT")));
        return Ok(None);
    }
    if name.is_empty() || name == "help" || name == "--help" || name == "-h" {
        let target = rest.first().and_then(|t| commands::find(t));
        print(&target.map_or_else(help, |c| c.usage.to_owned()));
        return Ok(None);
    }
    let Some(command) = commands::find(name) else {
        return Err(Error::msg(format!("unknown command \"{name}\"\n\n{}", help())));
    };
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        print(command.usage);
        return Ok(None);
    }
    let mut options = command.options.to_vec();
    options.push(args::with_short(args::flag("verbose"), 'v'));
    options.push(args::flag("json"));
    let parsed = args::parse(rest, &options).map_err(Error::Msg)?;
    log::set_verbose(parsed.flag("verbose"));
    let as_json = parsed.flag("json");
    let ctx = commands::Ctx { json: as_json, cancel: cancel.clone() };
    let result = (command.run)(parsed, ctx).await?;
    Ok(Some((as_json, result)))
}

fn install_signals(cancel: CancellationToken) {
    tokio::spawn(async move {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        loop {
            let term_recv = async {
                match term.as_mut() {
                    Some(t) => {
                        t.recv().await;
                    }
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                () = term_recv => {}
            }
            if cancel.is_cancelled() {
                std::process::exit(130);
            }
            log::warn("arrêt demandé : fin propre en cours (Ctrl+C à nouveau pour forcer)");
            cancel.cancel();
        }
    });
}

#[tokio::main]
async fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let wants_json = argv.iter().any(|a| a == "--json");
    let cancel = CancellationToken::new();
    install_signals(cancel.clone());
    match run(&argv, &cancel).await {
        Ok(Some((true, result))) => {
            let value = if result.is_null() { serde_json::json!({ "ok": true }) } else { result };
            print(&json::stringify_pretty(&value, 2));
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            let message = e.to_string();
            log::error(&message);
            if wants_json {
                print(&json::stringify(&serde_json::json!({ "error": message })));
            }
            ExitCode::from(if e.is_abort() { 130 } else { 1 })
        }
    }
}
