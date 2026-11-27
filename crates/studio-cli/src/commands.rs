//! The commands, in the order `studio help` lists them, with the TypeScript studio's texts.

use crate::args::{Opt, Parsed, flag, string, with_short};
use serde_json::{Value, json};
use std::future::Future;
use std::io::Write as _;
use std::path::Path;
use std::pin::Pin;
use studio_core::js::{math_round, pad_end, pad_start, slice_start, to_fixed, to_number};
use studio_core::log::{self, color};
use studio_core::project::load_project;
use studio_core::status::{Freshness, list_projects, project_status};
use studio_core::util::format_bytes;
use studio_core::{Error, Result, json as sjson, scaffold, short, steps};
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
    /// One line in `studio help`.
    pub summary: &'static str,
    /// Shown by `studio help <command>`.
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

const RENDER_OPTIONS_USAGE: &str = "studio render <projet> [options]
  --draft             brouillon rapide (720p, x264 veryfast)
  --only id1,id2      seulement ces segments (le son suit si la sélection est contiguë)
  -j, --workers N     navigateurs en parallèle (défaut : moitié des threads CPU, max 8)
  --gpu MODE          auto (défaut) | gpu (exige le GPU) | cpu (SwiftShader)
  --codec C           x264 (défaut) | vaapi (GPU Intel/AMD) | nvenc (GPU NVIDIA)
  --chunk-frames N    taille max d'un morceau en images (défaut 90) : granularité du cache
  -o, --output F      fichier de sortie (défaut : out/<Titre>.mp4)";

/// Every command, in `studio help` order.
pub static COMMANDS: &[Command] = &[
    cmd!(
        "new",
        "crée un projet à partir du modèle",
        "studio new <nom> [--title \"Titre\"] [--dir projects] [--vertical]
  --vertical   vidéo verticale courte : 1080×1920, amorce et générique courts, sous-titres mot par mot",
        [string("title"), string("dir"), flag("vertical")],
        new
    ),
    cmd!(
        "short",
        "tire une vidéo verticale courte de quelques segments d'un projet",
        "studio short <projet> --segments a,b,c [--name <nom>] [--title \"Titre\"] [--dir projects]
  Crée le projet <nom> (défaut : <projet>-court) en 1080×1920 avec les segments choisis, dans cet ordre.
  Scènes, médias et voix déjà générées sont copiés : pas de nouvelle voix à payer.
  Sans --segments : liste les segments du projet avec leur durée.",
        [string("segments"), string("name"), string("title"), string("dir")],
        short_cmd
    ),
    cmd!("projects", "liste les projets", "studio projects [--json]", [], projects),
    cmd!(
        "status",
        "état d’un projet : étapes à jour ou périmées, rendus, prochaine commande",
        "studio status <projet> [--json]
Avec --json : objet complet (segments, voix, timeline, musique, planche, rendus, cache, next).",
        [],
        status
    ),
    cmd!(
        "tts",
        "génère la voix off (parallèle, avec cache par texte)",
        "studio tts <projet> [--only id1,id2] [--force] [--check]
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
        "studio voices [--lang fr] [--query narrat] [--n 20]
Évitez les voix qui imitent des personnes réelles ou des personnages.",
        [string("lang"), string("query"), string("n")],
        voices
    ),
    cmd!("voicecheck", "détecte un clip prononcé par une autre voix", "studio voicecheck <projet>", [], voicecheck),
    cmd!(
        "timeline",
        "calcule la timeline (la voix pilote les durées)",
        "studio timeline <projet> [--estimate]
  --estimate   estime les durées depuis le texte quand la voix manque (travail sans clé)",
        [flag("estimate")],
        timeline
    ),
    cmd!(
        "music",
        "synthétise la musique selon les ambiances et la mixe sous la voix",
        "studio music <projet> [--no-voice]
Réglages dans capsule.json → \"music\" (root, major, gain, duck, seed).",
        [flag("no-voice")],
        music
    ),
    cmd!(
        "stills",
        "rend quelques images et une planche contact pour vérifier le cadrage",
        "studio stills <projet> [t1 t2 …] [--gpu auto|gpu|cpu] [--layer 3d]
Sans temps : une image au milieu de chaque segment. Affiche le chemin de la planche (PNG).
  --layer 3d   la couche 3-D seule (les titres et sous-titres arrivent avec la phase P4)",
        [string("gpu"), string("layer")],
        stills
    ),
    cmd!(
        "build",
        "compile les scènes Rust du projet (scenes/lib.rs)",
        "studio build <projet>
Compile scenes/ en bibliothèque chargée par stills, preview et render ; les autres commandes le font d'elles-mêmes.",
        [],
        build_cmd
    ),
    cmd!(
        "preview",
        "aperçu temps réel dans le navigateur, rechargé à chaque modification",
        "studio preview <projet> [--port 8124]",
        [string("port")],
        not_yet_p7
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
        not_yet_p5
    ),
    cmd!(
        "make",
        "chaîne complète : voix (si clé) → timeline → musique → rendu",
        "studio make <projet> [options de render]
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
        not_yet_p5
    ),
    cmd!(
        "check",
        "extrait des images de la vidéo finale (vérifier le fichier, pas la page)",
        "studio check <video.mp4> <t1> <t2> …",
        [],
        not_yet_p5
    ),
    cmd!("clean", "supprime le cache (.studio) d’un projet", "studio clean <projet>", [], clean),
    cmd!(
        "doctor",
        "vérifie l’installation (ffmpeg, Chromium, GPU, Python)",
        "studio doctor [--refresh-gpu]
  --refresh-gpu   refait la détection du GPU (après une mise à jour de pilote)",
        [flag("refresh-gpu")],
        not_yet_p3
    ),
    cmd!(
        "schema",
        "écrit schemas/capsule.schema.json (complétion et validation de capsule.json dans l’éditeur)",
        "studio schema",
        [],
        schema
    ),
    cmd!(
        "ui",
        "interface web : écrire, lancer les étapes, prévisualiser, regarder les rendus",
        "studio ui [--port 8123] [--host 127.0.0.1]
  --host   0.0.0.0 pour l'ouvrir depuis une autre machine du réseau (sans authentification)",
        [string("port"), string("host")],
        not_yet_p7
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
    let name =
        a.positionals.first().ok_or_else(|| Error::msg("usage: studio new <nom> (minuscules, chiffres, - et _)"))?;
    let vertical = a.flag("vertical");
    let root = scaffold::create_project(name, a.str("title"), a.str("dir").map(Path::new), vertical)?;
    let root = studio_core::js::path::text(&root);
    log::ok(&format!("projet créé : {root}{}", if vertical { " (vertical 1080×1920)" } else { "" }));
    log::info(&format!("ensuite : écrire capsule.json et scenes/, puis `studio make {name} --draft`"));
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
        log::warn(&format!("voix à générer pour : {} (studio tts {})", missing.join(", "), r.name));
    }
    log::info(&format!("ensuite : `studio stills {0}` pour vérifier le cadrage, puis `studio make {0}`", r.name));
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
    let project = load_project(require_project(&a)?)?;
    let opts = studio_tts::TtsOptions { only: list(a.str("only")), force: a.flag("force") };
    let manifest = studio_tts::generate_voices(&project, &opts, &c.cancel).await?;
    if a.flag("check") {
        studio_audio::step::check_voices(&project, &c.cancel).await?;
    }
    Ok(json!({ "kind": "tts", "clips": manifest.clips.len() }))
}

async fn voicecheck(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    studio_audio::step::check_voices(&project, &c.cancel).await?;
    Ok(json!({ "ok": true }))
}

async fn music(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let file = studio_audio::step::mix_soundtrack(&project, a.flag("no-voice"), &c.cancel).await?;
    Ok(json!({ "kind": "music", "file": file }))
}

async fn voices(a: Parsed, c: Ctx) -> Result<Value> {
    let size = int(a.str("n"), "n")?.unwrap_or(20.0) as u64;
    let found = studio_tts::search_voices(a.str("lang").unwrap_or("fr"), a.str("query").unwrap_or(""), size).await?;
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

async fn timeline(a: Parsed, _c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let tl = steps::write_timeline(&project, a.flag("estimate"))?;
    Ok(json!({ "kind": "timeline", "duration": sjson::num(tl.duration), "segments": tl.segments.len() }))
}

async fn stills(a: Parsed, c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let times: Vec<f64> = a.positionals[1..].iter().map(|t| to_number(t)).collect();
    if times.iter().any(|t| !t.is_finite() || *t < 0.0) {
        return Err(Error::msg("times are seconds, e.g. `studio stills demo 2 8.5 20`"));
    }
    match a.str("layer") {
        Some("3d") => {}
        None => log::warn("titres et sous-titres pas encore portés (phase P4) : couche 3-D seule"),
        Some(other) => return Err(Error::msg(format!("--layer must be 3d until phase P4 (got \"{other}\")"))),
    }
    let gpu = crate::render3d::gpu_choice(a.str("gpu"))?;
    let cancel = c.cancel.clone();
    let (_files, sheet) =
        tokio::task::spawn_blocking(move || crate::render3d::render_stills(&project, &times, gpu, &cancel))
            .await
            .map_err(io)??;
    let file = studio_core::js::path::text(&sheet);
    if !c.json {
        log::ok(&file);
    }
    Ok(json!({ "kind": "stills", "file": file }))
}

async fn build_cmd(a: Parsed, _c: Ctx) -> Result<Value> {
    let project = load_project(require_project(&a)?)?;
    let built = tokio::task::spawn_blocking(move || crate::render3d::build_scenes(&project)).await.map_err(io)??;
    Ok(json!({
        "library": studio_core::js::path::text(&built.library),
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
    let work = studio_core::js::path::text(work);
    log::ok(&format!("supprimé : {work}"));
    Ok(json!({ "removed": work }))
}

async fn schema(_a: Parsed, _c: Ctx) -> Result<Value> {
    let file = studio_core::home::schema_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let text = format!("{}\n", sjson::stringify_pretty(&studio_core::capsule::json_schema(), 2));
    std::fs::write(&file, text).map_err(io)?;
    let file = studio_core::js::path::text(&file);
    log::ok(&file);
    Ok(json!({ "file": file }))
}

fn not_yet(phase: &str, what: &str) -> Result<Value> {
    Err(Error::msg(format!("pas encore porté en Rust (phase {phase} : {what}) ; utiliser le studio TypeScript")))
}

async fn not_yet_p3(_a: Parsed, _c: Ctx) -> Result<Value> {
    not_yet("P3", "rendu GPU")
}
async fn not_yet_p5(_a: Parsed, _c: Ctx) -> Result<Value> {
    not_yet("P5", "rendu vidéo")
}
async fn not_yet_p7(_a: Parsed, _c: Ctx) -> Result<Value> {
    not_yet("P7", "serveur web")
}
