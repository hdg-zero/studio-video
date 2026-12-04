//! The commands, in the order `chronophone help` lists them, with the TypeScript studio's texts.

use crate::args::{Opt, Parsed, flag, string, with_short};
use chronophone_core::js::{math_round, pad_end, pad_start, slice_start, to_fixed, to_number};
use chronophone_core::log::{self, color};
use chronophone_core::project::load_project;
use chronophone_core::status::{Freshness, list_projects, project_status};
use chronophone_core::util::format_bytes;
use chronophone_core::{Error, Result, json as sjson, scaffold, short};
use chronophone_protocol::{ActionKind, ActionOptions};
use serde_json::{Value, json};
use std::future::Future;
use std::io::Write as _;
use std::path::Path;
use std::pin::Pin;
use tokio_util::sync::CancellationToken;

/// What a command runs with.
pub struct Ctx {
    /// `--json`: the command prints nothing on stdout; its result is printed as JSON.
    pub json: bool,
    /// Cancelled on Ctrl+C / SIGTERM.
    pub cancel: CancellationToken,
}

type Run = fn(Parsed, Ctx) -> Pin<Box<dyn Future<Output = Result<Value>> + Send>>;

/// One `studio` command.
pub struct Command {
    /// Name.
    pub name: &'static str,
    /// One line in `chronophone help`.
    pub summary: &'static str,
    /// Shown by `chronophone help <command>`.
    pub usage: &'static str,
    /// Options.
    pub options: &'static [Opt],
    /// Body; its result is printed with `--json`.
    pub run: Run,
}

macro_rules! cmd {
    ($name:literal, $summary:literal, $usage:expr, [$($opt:expr),* $(,)?], $f:path) => {
        Command {
            name: $name,
            summary: $summary,
            usage: $usage,
            options: &[$($opt),*],
            run: |a, c| Box::pin($f(a, c)),
        }
    };
}

const RENDER_OPTIONS_USAGE: &str = "chronophone render <projet> [options]
  --draft             brouillon rapide (720p, x264 veryfast)
  --only id1,id2      seulement ces segments (le son suit si la sélection est contiguë)
  -j, --workers N     workers en parallèle (défaut : moitié des threads CPU, max 8)
  --gpu MODE          auto (défaut) | gpu (exige le GPU) | cpu (rendu logiciel)
  --codec C           x264 (défaut) | vaapi (GPU Intel/AMD) | nvenc (GPU NVIDIA)
  --chunk-frames N    taille max d'un morceau en images (défaut 90) : granularité du cache
  -o, --output F      fichier de sortie (défaut : out/<Titre>.mp4)";

/// Every command, in `chronophone help` order.
pub static COMMANDS: &[Command] = &[
    cmd!(
        "new",
        "crée un projet à partir du modèle",
        "chronophone new <nom> [--title \"Titre\"] [--dir projects] [--vertical]
  --vertical   vidéo verticale courte : 1080×1920, amorce et générique courts, sous-titres mot par mot",
        [string("title"), string("dir"), flag("vertical")],
        new
    ),
    cmd!(
        "short",
        "tire une vidéo verticale courte de quelques segments d'un projet",
        "chronophone short <projet> --segments a,b,c [--name <nom>] [--title \"Titre\"] [--dir projects]
  Crée le projet <nom> (défaut : <projet>-court) en 1080×1920 avec les segments choisis, dans cet ordre.
  Scènes, médias et voix déjà générées sont copiés : pas de nouvelle voix à payer.
  Sans --segments : liste les segments du projet avec leur durée.",
        [string("segments"), string("name"), string("title"), string("dir")],
        short_cmd
    ),
    cmd!("projects", "liste les projets", "chronophone projects [--json]", [], projects),
    cmd!(
        "status",
        "état d’un projet : étapes à jour ou périmées, rendus, prochaine commande",
        "chronophone status <projet> [--json]
Avec --json : objet complet (segments, voix, timeline, musique, planche, rendus, cache, next).",
        [],
        status
    ),
    cmd!(
        "tts",
        "génère la voix off (parallèle, avec cache par texte)",
        "chronophone tts <projet> [--only id1,id2] [--force] [--check]
  --only     régénère seulement ces segments
  --force    régénère tout
  --check    vérifie ensuite que tous les clips ont la même voix (hauteur médiane)
Clé : variable d'environnement OPENROUTER_API_KEY.",
        [string("only"), flag("force"), flag("check")],
        tts
    ),
    cmd!(
        "voices",
        "cherche une voix de narrateur fixe (bibliothèque publique Fish Audio)",
        "chronophone voices [--lang fr] [--query narrat] [--n 20]
Évitez les voix qui imitent des personnes réelles ou des personnages.",
        [string("lang"), string("query"), string("n")],
        voices
    ),
    cmd!(
        "voicecheck",
        "détecte un clip prononcé par une autre voix",
        "chronophone voicecheck <projet>",
        [],
        voicecheck
    ),
    cmd!(
        "timeline",
        "calcule la timeline (la voix pilote les durées)",
        "chronophone timeline <projet> [--estimate]
  --estimate   estime les durées depuis le texte quand la voix manque (travail sans clé)",
        [flag("estimate")],
        timeline
    ),
    cmd!(
        "music",
        "synthétise la musique selon les ambiances et la mixe sous la voix",
        "chronophone music <projet> [--no-voice]
Réglages dans capsule.json → \"music\" (root, major, gain, duck, seed).",
        [flag("no-voice")],
        music
    ),
    cmd!(
        "stills",
        "rend quelques images et une planche contact pour vérifier le cadrage",
        "chronophone stills <projet> [t1 t2 …] [--gpu auto|gpu|cpu] [--layer 3d|ui|all]
Sans temps : une image au milieu de chaque segment. Affiche le chemin de la planche (PNG).
  --layer 3d    la couche 3-D seule (les scènes)
  --layer ui    plans tout faits, titres et sous-titres seuls, sur fond noir (sans GPU)
  --layer all   l'image complète, comme dans la vidéo (par défaut)",
        [string("gpu"), string("layer")],
        stills
    ),
    cmd!(
        "build",
        "compile les scènes Rust du projet (scenes/lib.rs)",
        "chronophone build <projet>
Compile scenes/ en bibliothèque chargée par stills, preview et render ; les autres commandes le font d'elles-mêmes.",
        [],
        build_cmd
    ),
    cmd!(
        "preview",
        "aperçu temps réel dans le navigateur, rechargé à chaque modification",
        "chronophone preview <projet> [--port 8124]",
        [string("port")],
        preview
    ),
    cmd!(
        "render",
        "rendu MP4 parallèle et incrémental",
        RENDER_OPTIONS_USAGE,
        [
            flag("draft"),
            string("gpu"),
            string("codec"),
            with_short(string("workers"), 'j'),
            string("chunk-frames"),
            string("only"),
            with_short(string("output"), 'o'),
        ],
        render_cmd
    ),
    cmd!(
        "make",
        "chaîne complète : voix (si clé) → timeline → musique → rendu",
        "chronophone make <projet> [options de render]
Sans OPENROUTER_API_KEY, réutilise les voix en cache ou estime les durées.",
        [
            flag("draft"),
            string("gpu"),
            string("codec"),
            with_short(string("workers"), 'j'),
            string("chunk-frames"),
            string("only"),
            with_short(string("output"), 'o'),
        ],
        make
    ),
    cmd!(
        "check",
        "extrait des images de la vidéo finale (vérifier le fichier, pas la page)",
        "chronophone check <video.mp4> <t1> <t2> …",
        [],
        check
    ),
    cmd!("clean", "supprime le cache (.studio) d’un projet", "chronophone clean <projet>", [], clean),
    cmd!(
        "doctor",
        "vérifie l’installation (ffmpeg, GPU, Rust)",
        "chronophone doctor [--refresh-gpu]
  --refresh-gpu   refait la détection du GPU (après une mise à jour de pilote)",
        [flag("refresh-gpu")],
        doctor
    ),
    cmd!(
        "schema",
        "écrit schemas/capsule.schema.json (complétion et validation de capsule.json dans l’éditeur)",
        "chronophone schema",
        [],
        schema
    ),
    cmd!(
        "app",
        "application de bureau : écrire, lancer les étapes, prévisualiser, regarder les rendus",
        "chronophone app [projet]
  Ouvre la fenêtre de Chronophone sur le dossier des projets (CHRONOPHONE_PROJECTS, sinon <installation>/projects).",
        [],
        app
    ),
    cmd!(
        "ui",
        "interface web : écrire, lancer les étapes, prévisualiser, regarder les rendus",
        "chronophone ui [--port 8123] [--host 127.0.0.1]
  --host   0.0.0.0 pour l'ouvrir depuis une autre machine du réseau (sans authentification)",
        [string("port"), string("host")],
        ui
    ),
];

/// The command with this name.
pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

fn out(line: &str) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{line}");
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("command results serialise")
}

/// `--a,b, c` → `["a", "b", "c"]`.
fn list(v: Option<&str>) -> Option<Vec<String>> {
    v.map(|s| s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect())
}

/// A positive integer option.
fn int(v: Option<&str>, name: &str) -> Result<Option<f64>> {
    let Some(v) = v else { return Ok(None) };
    let n = to_number(v);
    if !(n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0) || n <= 0.0 {
        return Err(Error::msg(format!("--{name} expects a positive integer, got \"{v}\"")));
    }
    Ok(Some(n))
}

fn require_project(a: &Parsed) -> Result<&str> {
    a.positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| Error::msg("missing <project> (a folder with capsule.json, or a name under ./projects)"))
}

fn io(e: impl std::fmt::Display) -> Error {
    Error::msg(e.to_string())
}

async fn new(a: Parsed, _c: Ctx) -> Result<Value> {
    let name = a
        .positionals
        .first()
        .ok_or_else(|| Error::msg("usage: chronophone new <nom> (minuscules, chiffres, - et _)"))?;
    let vertical = a.flag("vertical");
    let root = scaffold::create_project(name, a.str("title"), a.str("dir").map(Path::new), vertical)?;
    let root = chronophone_core::js::path::text(&root);
    log::ok(&format!("projet créé : {root}{}", if vertical { " (vertical 1080×1920)" } else { "" }));
    log::info(&format!("ensuite : écrire capsule.json et scenes/, puis `chronophone make {name} --draft`"));
    Ok(json!({ "name": name, "root": root, "vertical": vertical }))
}

async fn short_cmd(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let segments = list(a.str("segments")).unwrap_or_default();
    if segments.is_empty() {
        let manifest = short::raw_manifest(&project)?;
        let durations = short::known_durations(&project.capsule, manifest.as_ref());
        let rows: Vec<(String, Option<f64>, String)> = project
            .capsule
            .segments
            .iter()
            .map(|s| (s.id.clone(), durations.get(&s.id).copied(), s.text.clone()))
            .collect();
        if !c.json {
            for (id, dur, text) in &rows {
                let d = dur.map_or_else(|| "   ?  ".to_owned(), |d| format!("{} s", pad_start(&to_fixed(d, 1), 5)));
                out(&format!("{} {d}  {}", pad_end(id, 16), slice_start(text, 70)));
            }
            let first: Vec<&str> = rows.iter().take(3).map(|r| r.0.as_str()).collect();
            log::info(&format!("choisir avec --segments {} (l'ordre est respecté)", first.join(",")));
        }
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|(id, dur, text)| json!({ "id": id, "dur": dur.map(sjson::num), "text": text }))
            .collect();
        return Ok(json!({ "segments": rows }));
    }
    let r = short::create_short(&project, &segments, a.str("name"), a.str("title"), a.str("dir").map(Path::new))?;
    log::ok(&format!(
        "projet créé : {} · {} segment(s) · ~{} s",
        r.root,
        segments.len(),
        sjson::format_number(math_round(r.plan.duration))
    ));
    if r.plan.duration > short::SHORT_MAX_SECONDS {
        log::warn(&format!(
            "plus de {} s : certaines applications ne la traiteront pas comme une vidéo courte",
            sjson::format_number(short::SHORT_MAX_SECONDS)
        ));
    }
    let missing: Vec<&str> = segments.iter().filter(|id| !r.voices.contains(id)).map(String::as_str).collect();
    if !missing.is_empty() {
        log::warn(&format!("voix à générer pour : {} (chronophone tts {})", missing.join(", "), r.name));
    }
    log::info(&format!(
        "ensuite : `chronophone stills {0}` pour vérifier le cadrage, puis `chronophone make {0}`",
        r.name
    ));
    Ok(json!({
        "name": r.name,
        "root": r.root,
        "duration": sjson::num(r.plan.duration),
        "estimated": r.plan.estimated,
        "voices": r.voices,
    }))
}

async fn projects(_a: Parsed, c: Ctx) -> Result<Value> {
    let found = list_projects(None);
    if !c.json {
        for p in &found {
            let detail = if p.error.is_some() {
                color::red("capsule.json invalide")
            } else {
                format!("{} {}", p.title, color::dim(&format!("({} segments)", p.segments)))
            };
            out(&format!("{} {detail}", pad_end(&p.name, 20)));
        }
    }
    Ok(to_value(&found))
}

fn mark(f: Freshness) -> String {
    match f {
        Freshness::Fresh => color::green("✓"),
        Freshness::Stale => color::yellow("~"),
        Freshness::Missing => color::red("✗"),
    }
}

fn word(f: Freshness) -> &'static str {
    match f {
        Freshness::Fresh => "à jour",
        Freshness::Stale => "à refaire",
        Freshness::Missing => "absent",
    }
}

async fn status(a: Parsed, c: Ctx) -> Result<Value> {
    let s = project_status(&load_project(require_project(&a)?)?)?;
    if c.json {
        return Ok(to_value(&s));
    }
    out(&format!(
        "{} {}",
        color::bold(&s.title),
        color::dim(&format!("({}, {} s, {} segments)", s.name, to_fixed(s.duration, 1), s.segments.len()))
    ));
    for seg in &s.segments {
        out(&format!(
            "  {} {} {} {} s  {}",
            mark(seg.voice),
            pad_end(&seg.id, 16),
            pad_end(&seg.mood, 10),
            pad_start(&to_fixed(seg.dur, 1), 5),
            if seg.scene { String::new() } else { color::yellow("scène absente") }
        ));
    }
    let step = |label: &str, f: Freshness, extra: &str| {
        let extra = if extra.is_empty() { String::new() } else { color::dim(&format!("  {extra}")) };
        out(&format!("{} {} {}{extra}", mark(f), pad_end(label, 10), word(f)));
    };
    step("voix", s.voice, if s.api_key { "" } else { "pas de clé OpenRouter" });
    step("timeline", s.timeline.state, "");
    step("musique", s.music.state, if s.music.mtime.is_some() && !s.music.with_voice { "sans voix" } else { "" });
    step("planche", s.stills.state, if s.stills.mtime.is_some() { &s.stills.file } else { "" });
    for r in &s.renders {
        let m = if r.stale { mark(Freshness::Stale) } else { mark(Freshness::Fresh) };
        out(&format!("{m} {} {} {}", pad_end("rendu", 10), r.name, color::dim(&format_bytes(r.size as f64))));
    }
    out(&color::dim(&format!("  cache : {} morceaux, {}", s.cache.chunks, format_bytes(s.cache.bytes as f64))));
    out(&match &s.next {
        Some(n) => format!("ensuite : {}  {}", color::cyan(&n.command), color::dim(&n.reason)),
        None => color::green("vidéo finale à jour"),
    });
    Ok(to_value(&s))
}

async fn tts(a: Parsed, c: Ctx) -> Result<Value> {
    action(&a, &c, ActionKind::Tts, |a| {
        Ok(ActionOptions {
            only: list(a.str("only")),
            force: Some(a.flag("force")),
            check: Some(a.flag("check")),
            ..ActionOptions::default()
        })
    })
    .await
}

async fn voicecheck(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    chronophone_audio::step::check_voices(&project, &c.cancel).await?;
    Ok(json!({ "ok": true }))
}

async fn music(a: Parsed, c: Ctx) -> Result<Value> {
    action(&a, &c, ActionKind::Music, |a| {
        Ok(ActionOptions { no_voice: Some(a.flag("no-voice")), ..ActionOptions::default() })
    })
    .await
}

async fn voices(a: Parsed, c: Ctx) -> Result<Value> {
    let size = int(a.str("n"), "n")?.unwrap_or(20.0) as u64;
    let found =
        chronophone_tts::search_voices(a.str("lang").unwrap_or("fr"), a.str("query").unwrap_or(""), size).await?;
    if !c.json {
        for v in &found {
            out(&format!(
                "{} | {} | {} | {} usages | {}",
                v.id,
                slice_start(&v.title, 40),
                v.languages.join(","),
                sjson::format_number(v.uses),
                v.description
            ));
        }
    }
    Ok(to_value(&found))
}

async fn timeline(a: Parsed, c: Ctx) -> Result<Value> {
    action(&a, &c, ActionKind::Timeline, |a| {
        Ok(ActionOptions { estimate: Some(a.flag("estimate")), ..ActionOptions::default() })
    })
    .await
}

async fn stills(a: Parsed, c: Ctx) -> Result<Value> {
    let result = action(&a, &c, ActionKind::Stills, |a| {
        let times: Vec<f64> = a.positionals.get(1..).unwrap_or_default().iter().map(|t| to_number(t)).collect();
        if times.iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err(Error::msg("times are seconds, e.g. `chronophone stills demo 2 8.5 20`"));
        }
        Ok(ActionOptions {
            times: Some(times),
            gpu: a.str("gpu").map(str::to_owned),
            layer: a.str("layer").map(str::to_owned),
            ..ActionOptions::default()
        })
    })
    .await?;
    if !c.json {
        log::ok(result["file"].as_str().unwrap_or_default());
    }
    Ok(result)
}

async fn build_cmd(a: Parsed, _c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let built =
        tokio::task::spawn_blocking(move || chronophone_render::stage::build_scenes(&project)).await.map_err(io)??;
    Ok(json!({
        "library": chronophone_core::js::path::text(&built.library),
        "hash": built.hash,
        "warnings": built.warnings.len(),
    }))
}

async fn clean(a: Parsed, _c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let work = &project.paths.work;
    match std::fs::remove_dir_all(work) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(e)),
    }
    let work = chronophone_core::js::path::text(work);
    log::ok(&format!("supprimé : {work}"));
    Ok(json!({ "removed": work }))
}

async fn schema(_a: Parsed, _c: Ctx) -> Result<Value> {
    let file = chronophone_core::home::schema_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let text = format!("{}\n", sjson::stringify_pretty(&chronophone_core::capsule::json_schema(), 2));
    std::fs::write(&file, text).map_err(io)?;
    let file = chronophone_core::js::path::text(&file);
    log::ok(&file);
    Ok(json!({ "file": file }))
}

/// The options of `render` and `make`, checked before the step runs.
fn render_options(a: &Parsed) -> Result<ActionOptions> {
    let opts = ActionOptions {
        only: list(a.str("only")),
        draft: Some(a.flag("draft")),
        gpu: a.str("gpu").map(str::to_owned),
        codec: a.str("codec").map(str::to_owned),
        workers: int(a.str("workers"), "workers")?.map(|n| n.min(f64::from(u32::MAX)) as u32),
        chunk_frames: int(a.str("chunk-frames"), "chunk-frames")?.map(|n| n.min(f64::from(u32::MAX)) as u32),
        output: a.str("output").map(str::to_owned),
        ..ActionOptions::default()
    };
    chronophone_pipeline::render_options(&opts)?;
    Ok(opts)
}

/// Runs a step of the project named by the first positional argument; its result as JSON.
/// `options` are read once the project is loaded (its errors come first, as in the TypeScript studio).
async fn action(
    a: &Parsed,
    c: &Ctx,
    kind: ActionKind,
    options: impl FnOnce(&Parsed) -> Result<ActionOptions>,
) -> Result<Value> {
    let project = load_project(require_project(a)?)?;
    let opts = options(a)?;
    let result = chronophone_pipeline::run_action(project, kind, &opts, &c.cancel).await?;
    Ok(chronophone_protocol::to_value(&result))
}

async fn render_cmd(a: Parsed, c: Ctx) -> Result<Value> {
    action(&a, &c, ActionKind::Render, render_options).await
}

/// voices (with a key) → timeline → music → render.
async fn make(a: Parsed, c: Ctx) -> Result<Value> {
    action(&a, &c, ActionKind::Make, render_options).await
}

async fn check(a: Parsed, c: Ctx) -> Result<Value> {
    let (Some(video), rest) = (a.positionals.first(), a.positionals.get(1..).unwrap_or_default()) else {
        return Err(Error::msg("usage: chronophone check <video.mp4> <t1> <t2> …"));
    };
    if rest.is_empty() {
        return Err(Error::msg("usage: chronophone check <video.mp4> <t1> <t2> …"));
    }
    let video = std::path::absolute(video).map_err(io)?;
    let times: Vec<f64> = rest.iter().map(|t| to_number(t)).collect();
    let file = tokio::task::spawn_blocking(move || chronophone_render::check::check_video(&video, &times))
        .await
        .map_err(io)??;
    let file = chronophone_core::js::path::text(&file);
    if !c.json {
        log::ok(&file);
    }
    Ok(json!({ "file": file }))
}

/// `--refresh-gpu` is accepted for compatibility: adapters are enumerated afresh every time.
async fn doctor(_a: Parsed, c: Ctx) -> Result<Value> {
    let report = tokio::task::spawn_blocking(chronophone_render::doctor::diagnose).await.map_err(io)?;
    if !c.json {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{}", color::dim(&format!("  {} threads CPU", report.cpu_threads)));
        for check in &report.checks {
            let mark = if check.ok {
                color::green("✓")
            } else if check.blocking {
                color::red("✗")
            } else {
                color::yellow("!")
            };
            let detail =
                if check.detail.is_empty() { String::new() } else { color::dim(&format!("  {}", check.detail)) };
            let _ = writeln!(o, "{mark} {}{detail}", check.label);
        }
        if report.gpu.as_ref().is_some_and(|g| !g.hardware) {
            let _ = writeln!(o, "{}", color::dim(&format!("  {}", chronophone_render::doctor::GPU_HELP)));
        }
        let failures = report.checks.iter().filter(|c| !c.ok && c.blocking).count();
        if failures > 0 {
            return Err(Error::msg(format!("{failures} problème(s) bloquant(s)")));
        }
    }
    Ok(to_value(&report))
}

/// A port option (`int` of the TypeScript studio, then a TCP port).
fn port(a: &Parsed, default: u16) -> Result<u16> {
    match int(a.str("port"), "port")? {
        None => Ok(default),
        Some(n) => u16::try_from(n as u64).map_err(|_| Error::msg(format!("--port expects a TCP port, got {n}"))),
    }
}

/// Waits for Ctrl+C, then stops `server`.
async fn serve_until_cancelled(server: chronophone_server::Server, c: &Ctx) -> Value {
    c.cancel.cancelled().await;
    let url = server.url.clone();
    server.close().await;
    json!({ "url": url })
}

async fn preview(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let server = chronophone_server::serve_preview(&project, port(&a, 8124)?).await?;
    log::ok(&format!("aperçu : {}  (Ctrl+C pour arrêter)", server.url));
    Ok(serve_until_cancelled(server, &c).await)
}

async fn app(a: Parsed, c: Ctx) -> Result<Value> {
    let root = chronophone_core::home::projects_root();
    let opts = chronophone_app::Options {
        root: root.clone(),
        project: a.positionals.first().cloned(),
        stop: c.cancel.clone(),
    };
    let runtime = tokio::runtime::Handle::current();
    // the window needs this thread (the main one); the runtime's workers carry the rest
    tokio::task::block_in_place(|| chronophone_app::run(opts, runtime)).map_err(Error::Msg)?;
    Ok(json!({ "root": chronophone_core::js::path::text(&root) }))
}

async fn ui(a: Parsed, c: Ctx) -> Result<Value> {
    let host = a.str("host").unwrap_or("127.0.0.1").to_owned();
    let opts = chronophone_server::UiOptions {
        port: port(&a, 8123)?,
        host: host.clone(),
        root: chronophone_core::home::projects_root(),
        ui_dist: chronophone_server::ui_dist(),
    };
    let server = chronophone_server::start_ui(opts).await?;
    if host != "127.0.0.1" && host != "localhost" {
        log::warn(&format!("interface ouverte sur {host} : toute machine du réseau peut lancer des rendus"));
    }
    log::ok(&format!("interface : {}  (Ctrl+C pour arrêter)", server.url));
    let result = {
        c.cancel.cancelled().await;
        log::info("arrêt…");
        let url = server.url.clone();
        server.close().await;
        json!({ "url": url })
    };
    Ok(result)
}
