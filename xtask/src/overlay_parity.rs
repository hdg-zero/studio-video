//! `cargo xtask overlay-parity [<project>…]`: the 2-D layer (ready-made shots, titles,
//! subtitles, dips, vignette) of the projects of the TypeScript studio's corpus, rendered by both
//! studios over black and compared image by image.
//!
//! For each project of `$STUDIO_ORACLE_HOME/projects` (or those named), every segment is rendered
//! at 10 %, 50 % and 90 % of its length: by the TypeScript studio without scenes and with its
//! canvas hidden, and by the Rust studio with `stills --layer ui`. Without scenes, both studios
//! replay under the credits the last spoken segment when it has a ready-made shot (a scene
//! library's `creditsScene` is not consulted). The timeline is the project's, else the one
//! `studio timeline --estimate` computes; missing media are replaced by the same placeholders on
//! both sides (a missing SVG by a PNG). A project ported to this repository
//! (`projects/<name>/styles.css`) brings its own rules to both, which its TypeScript version
//! injected from its scenes.
//!
//! Output in `target/overlay-parity/<project>/`: `ts/`, `rs/`, `diff/` (differences × 4) and
//! `report.md`, and `target/overlay-parity/report.md` for the whole corpus. Thresholds: a mean
//! difference ≤ 1 and at most 1 % of pixels beyond 24 (on 255).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::scene_parity::{compare, copy_dir, fail, placeholder, run, tenth};

const MEAN_MAX: f64 = 1.0;
const OVER_MAX: f64 = 1.0;
/// The canvas hidden: the oracle shows the 2-D layer over black.
const HIDE_CANVAS: &str = "canvas { visibility: hidden !important; }\n";

fn read_json(file: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

struct Project {
    name: String,
    oracle: PathBuf,
    work: PathBuf,
}

/// One compared image.
struct Row {
    segment: String,
    t: String,
    mean: f64,
    over: f64,
}

impl Project {
    fn ts_root(&self) -> PathBuf {
        self.work.join("ts").join(&self.name)
    }

    fn rs_root(&self) -> PathBuf {
        self.work.join("rs").join(&self.name)
    }

    /// The TypeScript copy (with the scenes of the projects it imports), its timeline and media.
    fn prepare(&self) -> Result<(), String> {
        let source = self.oracle.join("projects").join(&self.name);
        let _ = std::fs::remove_dir_all(&self.work);
        let ts = self.ts_root();
        for part in ["capsule.json", "media", "styles.css", ".studio/timeline.json"] {
            let from = source.join(part);
            let to = ts.join(part);
            if from.is_dir() {
                copy_dir(&from, &to)?;
            } else if from.is_file() {
                std::fs::create_dir_all(to.parent().unwrap_or(&ts)).map_err(|e| e.to_string())?;
                std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
            }
        }
        // no scene: the canvas is hidden anyway, and a scene's own assets may be missing
        let _ = std::fs::remove_dir_all(ts.join("scenes"));
        std::fs::create_dir_all(ts.join("scenes")).map_err(|e| e.to_string())?;
        std::fs::write(ts.join("scenes/index.ts"), "export default { scenes: [] };\n").map_err(|e| e.to_string())?;
        let mut capsule = read_json(&ts.join("capsule.json"))?;
        let mut renamed = false;
        for seg in capsule["segments"].as_array_mut().into_iter().flatten() {
            let Some(src) = seg["visual"]["src"].as_str().map(str::to_owned) else { continue };
            // the Rust studio reads no SVG (parity register): a missing one becomes a PNG
            let src = if src.to_ascii_lowercase().ends_with(".svg") && !ts.join("media").join(&src).exists() {
                renamed = true;
                seg["visual"]["src"] = Value::from(format!("{src}.png"));
                format!("{src}.png")
            } else {
                src
            };
            let file = ts.join("media").join(src.trim_start_matches("./").trim_start_matches("media/"));
            if !file.exists() {
                placeholder(&file)?;
            }
        }
        if renamed {
            let text = serde_json::to_string_pretty(&capsule).map_err(|e| e.to_string())?;
            std::fs::write(ts.join("capsule.json"), text).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(ts.join(".studio/timeline.json"));
        }
        if !ts.join(".studio/timeline.json").is_file() {
            run(Command::new("node")
                .arg(self.oracle.join("bin/studio.mjs"))
                .args(["timeline", &format!("./{}", self.name), "--estimate"])
                .current_dir(self.work.join("ts"))
                .stdout(std::process::Stdio::null()))?;
        }
        // the Rust copy: same capsule, timeline and media; the ported styles when there are some
        let rs = self.rs_root();
        std::fs::create_dir_all(rs.join(".studio")).map_err(|e| e.to_string())?;
        std::fs::copy(ts.join("capsule.json"), rs.join("capsule.json")).map_err(|e| e.to_string())?;
        std::fs::copy(ts.join(".studio/timeline.json"), rs.join(".studio/timeline.json")).map_err(|e| e.to_string())?;
        if ts.join("media").is_dir() {
            copy_dir(&ts.join("media"), &rs.join("media"))?;
        }
        let ported = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects").join(&self.name).join("styles.css");
        let styles = [ported, ts.join("styles.css")].into_iter().find(|f| f.is_file());
        if let Some(styles) = &styles {
            std::fs::copy(styles, rs.join("styles.css")).map_err(|e| e.to_string())?;
        }
        let own = styles.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        std::fs::write(ts.join("styles.css"), format!("{own}{HIDE_CANVAS}")).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Each segment at 10 %, 50 % and 90 % of its length.
    fn times(&self) -> Result<Vec<(String, String)>, String> {
        let timeline = read_json(&self.ts_root().join(".studio/timeline.json"))?;
        let mut out: Vec<(String, String)> = Vec::new();
        for s in timeline["segments"].as_array().into_iter().flatten() {
            let (Some(id), Some(t0), Some(t1)) = (s["id"].as_str(), s["t0"].as_f64(), s["t1"].as_f64()) else {
                continue;
            };
            for p in [0.1, 0.5, 0.9] {
                let t = tenth(t0 + p * (t1 - t0));
                if !out.iter().any(|(_, x)| *x == t) {
                    out.push((id.to_owned(), t));
                }
            }
        }
        Ok(out)
    }

    fn render(&self, times: &[String]) -> Result<(), String> {
        eprintln!("▸ {} : studio TypeScript, {} images", self.name, times.len());
        run(Command::new("node")
            .arg(self.oracle.join("bin/studio.mjs"))
            .arg("stills")
            .arg(format!("./{}", self.name))
            .args(times)
            .args(["--gpu", "cpu"])
            .current_dir(self.work.join("ts"))
            .stdout(std::process::Stdio::null()))?;
        eprintln!("▸ {} : studio Rust, {} images", self.name, times.len());
        run(Command::new(env!("CARGO"))
            .args(["run", "--quiet", "--release", "--locked", "-p", "chronophone-cli", "--", "stills"])
            .arg(self.rs_root())
            .args(times)
            .args(["--layer", "ui"])
            .stdout(std::process::Stdio::null()))
    }

    fn compare(&self, times: &[(String, String)]) -> Result<Vec<Row>, String> {
        let diff = self.work.join("diff");
        std::fs::create_dir_all(&diff).map_err(|e| e.to_string())?;
        let still = |root: PathBuf, t: &str| root.join(format!(".studio/stills/t{t}.png"));
        times
            .iter()
            .map(|(segment, t)| {
                let (mean, over) =
                    compare(&still(self.ts_root(), t), &still(self.rs_root(), t), &diff.join(format!("t{t}.png")))?;
                Ok(Row { segment: segment.clone(), t: t.clone(), mean, over })
            })
            .collect()
    }
}

fn pass(r: &Row) -> bool {
    r.mean <= MEAN_MAX && r.over <= OVER_MAX
}

pub fn overlay_parity(args: &[String]) -> bool {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        return fail("STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
    };
    let mut names: Vec<String> = if args.is_empty() {
        match std::fs::read_dir(oracle.join("projects")) {
            Ok(dir) => dir
                .filter_map(Result::ok)
                .filter(|e| e.path().join("capsule.json").is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect(),
            Err(e) => return fail(&format!("{}: {e}", oracle.join("projects").display())),
        }
    } else {
        args.to_vec()
    };
    names.sort();
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/overlay-parity"));
    let mut summary = format!(
        "# Parité des incrustations et plans sans code\n\nCouche 2D sur fond noir, chaque segment à 10, 50 et 90 %. \
         Seuils : écart moyen ≤ {MEAN_MAX}, pixels au-delà de 24 ≤ {OVER_MAX} %.\n\n\
         | Projet | Images | Sous les seuils | Écart moyen max | > 24 max |\n|---|---|---|---|---|\n"
    );
    let mut ok = true;
    for name in names {
        let project = Project { name: name.clone(), oracle: oracle.clone(), work: root.join(&name) };
        let result = project.prepare().and_then(|()| {
            let times = project.times()?;
            project.render(&times.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>())?;
            project.compare(&times)
        });
        let rows = match result {
            Ok(rows) => rows,
            Err(e) => {
                ok = false;
                eprintln!("✗ {name} : {e}");
                let _ = writeln!(summary, "| {name} | — | erreur : {} | — | — |", e.replace('|', "/"));
                continue;
            }
        };
        let mut md = format!("# {name}\n\n| Segment | t (s) | Écart moyen | > 24 | Verdict |\n|---|---|---|---|---|\n");
        for r in &rows {
            let verdict = if pass(r) { "ok" } else { "**écart**" };
            let _ = writeln!(md, "| {} | {} | {:.3} | {:.3} % | {verdict} |", r.segment, r.t, r.mean, r.over);
        }
        let _ = std::fs::write(project.work.join("report.md"), &md);
        let good = rows.iter().filter(|r| pass(r)).count();
        ok &= good == rows.len();
        let worst_mean = rows.iter().map(|r| r.mean).fold(0.0, f64::max);
        let worst_over = rows.iter().map(|r| r.over).fold(0.0, f64::max);
        let _ = writeln!(summary, "| {name} | {} | {good} | {worst_mean:.3} | {worst_over:.3} % |", rows.len());
        eprintln!("{} {name} : {good}/{} sous les seuils", if good == rows.len() { "✓" } else { "✗" }, rows.len());
    }
    let _ = std::fs::create_dir_all(&root);
    let _ = std::fs::write(root.join("report.md"), &summary);
    print!("{summary}");
    ok
}
