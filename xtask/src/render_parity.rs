//! `cargo xtask render-parity <project|template> [--draft] [--cache] [--resume]`: the videos of a
//! ported project (or of the template), rendered by the TypeScript studio and by the Rust studio
//! on the software adapter, compared.
//!
//! - **Video**: the same ffprobe metadata (codec, profile, size, pixel format, colour tags, frame
//!   rate, frame count, duration, audio) and frames sampled at 10, 50 and 90 % of each segment
//!   under the thresholds of the stills (mean difference ≤ 1, at most 1 % of pixels beyond 24).
//! - **`--cache`**: five edits made to both copies, each followed by a draft render that reports
//!   how many frames it rendered: a scene's code, a module the scenes share, the title, a picture
//!   of `media/`, a reformatted scene. The Rust studio must re-render what the TypeScript studio
//!   re-renders, except after the reformatting, where it re-renders nothing (it compares token
//!   streams, the TypeScript studio compared bytes).
//! - **`--resume`**: a Rust render interrupted by SIGINT exits with 130 and leaves no partial
//!   chunk; the next render only renders what was missing.
//!
//! Output in `target/render-parity/<project>/` (`ts/`, `rs/`, `frames/`, `report.md`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::scene_parity::{compare, copy_imported, fail, prepare_copy, run, tenth};

const MEAN_MAX: f64 = 1.0;
const OVER_MAX: f64 = 1.0;

fn rust_binary() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/release/chronophone"))
}

fn read_json(file: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

struct Sides {
    oracle: PathBuf,
    name: String,
    ts: PathBuf,
    rs: PathBuf,
}

impl Sides {
    /// `studio render` on one side; returns its JSON summary.
    fn render(&self, rust: bool, draft: bool) -> Result<Value, String> {
        let mut cmd = if rust {
            let mut c = Command::new(rust_binary());
            c.arg("render").arg(&self.rs);
            c
        } else {
            let mut c = Command::new("node");
            c.arg(self.oracle.join("bin/studio.mjs")).arg("render").arg(format!("./{}", self.name));
            c.current_dir(self.ts.parent().unwrap_or(&self.ts));
            c
        };
        cmd.args(["--gpu", "cpu", "--json"]).env_remove("OPENROUTER_API_KEY").env_remove("OR_KEY").env_remove("key_or");
        if draft {
            cmd.arg("--draft");
        }
        let started = Instant::now();
        let out = cmd.stderr(Stdio::inherit()).output().map_err(|e| format!("{cmd:?}: {e}"))?;
        if !out.status.success() {
            return Err(format!("{cmd:?}: {}", out.status));
        }
        let mut v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("{cmd:?}: {e}"))?;
        v["wall"] = started.elapsed().as_secs_f64().into();
        Ok(v)
    }

    fn both(&self, draft: bool) -> Result<(Value, Value), String> {
        eprintln!("▸ {} : studio TypeScript", self.name);
        let ts = self.render(false, draft)?;
        eprintln!("▸ {} : studio Rust", self.name);
        let rs = self.render(true, draft)?;
        Ok((ts, rs))
    }
}

/// The ffprobe fields compared, as `key=value` lines.
fn probe(video: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries"])
        .arg(
            "stream=codec_type,codec_name,profile,width,height,pix_fmt,color_range,color_space,color_transfer,\
             color_primaries,r_frame_rate,nb_read_frames,sample_rate,channels:format=duration,format_name",
        )
        .args(["-of", "default=noprint_wrappers=0"])
        .arg(video)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    if !out.status.success() {
        return Err(format!("ffprobe {}: {}", video.display(), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect())
}

fn frame(video: &Path, t: &str, out: &Path) -> Result<(), String> {
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss", t, "-i"])
        .arg(video)
        .args(["-frames:v", "1"])
        .arg(out))
}

/// The two copies: a ported project (its `scenes-ts/` for the TypeScript studio), or the template
/// made by each studio's `studio new`.
fn prepare(oracle: &Path, project: &str, work: &Path) -> Result<Sides, String> {
    let _ = std::fs::remove_dir_all(work);
    if project == "template" {
        let name = "demo".to_owned();
        let (ts_dir, rs_dir) = (work.join("ts"), work.join("rs"));
        for d in [&ts_dir, &rs_dir] {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let node = |args: &[&str]| {
            run(Command::new("node")
                .arg(oracle.join("bin/studio.mjs"))
                .args(args)
                .current_dir(&ts_dir)
                .stdout(Stdio::null()))
        };
        node(&["new", "demo", "--dir", "."])?;
        node(&["timeline", "./demo", "--estimate"])?;
        run(Command::new(rust_binary())
            .args(["new", "demo", "--dir", "."])
            .current_dir(&rs_dir)
            .stdout(Stdio::null()))?;
        let (ts, rs) = (ts_dir.join(&name), rs_dir.join(&name));
        std::fs::create_dir_all(rs.join(".studio")).map_err(|e| e.to_string())?;
        std::fs::copy(ts.join(".studio/timeline.json"), rs.join(".studio/timeline.json")).map_err(|e| e.to_string())?;
        return Ok(Sides { oracle: oracle.to_path_buf(), name, ts, rs });
    }
    let project = PathBuf::from(project).canonicalize().map_err(|e| format!("{project}: {e}"))?;
    let name = project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for need in ["capsule.json", ".studio/timeline.json", "scenes", "scenes-ts"] {
        if !project.join(need).exists() {
            return Err(format!("{}: {need} absent", project.display()));
        }
    }
    let ts = prepare_copy(&project, &name, &work.join("ts"), &project.join("scenes-ts"))?;
    copy_imported(oracle, &ts)?;
    let rs = prepare_copy(&project, &name, &work.join("rs"), &project.join("scenes"))?;
    Ok(Sides { oracle: oracle.to_path_buf(), name, ts, rs })
}

fn compare_videos(sides: &Sides, ts: &Value, rs: &Value, work: &Path, md: &mut String) -> Result<bool, String> {
    let video = |v: &Value| PathBuf::from(v["output"].as_str().unwrap_or_default());
    let (tv, rv) = (video(ts), video(rs));
    let (tp, rp) = (probe(&tv)?, probe(&rv)?);
    let mut ok = tp == rp;
    let _ = writeln!(md, "## Métadonnées ffprobe\n\n| Champ | TypeScript | Rust |\n|---|---|---|");
    for (a, b) in tp.iter().zip(&rp) {
        if a.starts_with('[') {
            continue;
        }
        let (key, va) = a.split_once('=').unwrap_or((a, ""));
        let vb = b.split_once('=').map_or(b.as_str(), |(_, v)| v);
        let mark = if va == vb { "" } else { " **≠**" };
        let _ = writeln!(md, "| {key} | {va} | {vb}{mark} |");
    }
    if tp.len() != rp.len() {
        let _ = writeln!(md, "\n**Nombre de champs différent** ({} et {}).", tp.len(), rp.len());
    }
    let _ = writeln!(
        md,
        "\nDurée de rendu : TypeScript {:.1} s, Rust {:.1} s.\n\n## Images échantillonnées\n\n\
         Référence : l'image du studio TypeScript avant encodage (`stills`, PNG), à la taille de la vidéo. \
         Écart moyen / pixels au-delà de 24 de chaque vidéo à la référence, puis entre les deux vidéos. \
         Une image passe si la vidéo Rust est sous les seuils (écart moyen ≤ {MEAN_MAX}, pixels au-delà de 24 ≤ {OVER_MAX} %) \
         ou au moins aussi fidèle à la référence que la vidéo TypeScript.\n\n\
         | Segment | t (s) | TS → réf. | Rust → réf. | TS ↔ Rust | Verdict |\n|---|---|---|---|---|---|",
        ts["wall"].as_f64().unwrap_or(0.0),
        rs["wall"].as_f64().unwrap_or(0.0)
    );
    let frames = work.join("frames");
    std::fs::create_dir_all(&frames).map_err(|e| e.to_string())?;
    let timeline = read_json(&sides.rs.join(".studio/timeline.json"))?;
    let mut times: Vec<(String, String)> = Vec::new();
    for s in timeline["segments"].as_array().into_iter().flatten() {
        let (Some(id), Some(t0), Some(t1)) = (s["id"].as_str(), s["t0"].as_f64(), s["t1"].as_f64()) else { continue };
        for p in [0.1, 0.5, 0.9] {
            times.push((id.to_owned(), tenth(t0 + p * (t1 - t0))));
        }
    }
    // the oracle's pixels before any encoding: its stills (PNG screenshots)
    eprintln!("▸ {} : images de référence (stills du studio TypeScript)", sides.name);
    run(Command::new("node")
        .arg(sides.oracle.join("bin/studio.mjs"))
        .arg("stills")
        .arg(format!("./{}", sides.name))
        .args(times.iter().map(|(_, t)| t.as_str()))
        .args(["--gpu", "cpu"])
        .current_dir(sides.ts.parent().unwrap_or(&sides.ts))
        .stdout(Stdio::null()))?;
    let size = tp
        .iter()
        .filter_map(|l| l.strip_prefix("width=").or_else(|| l.strip_prefix("height=")))
        .take(2)
        .collect::<Vec<_>>()
        .join(":");
    for (id, t) in &times {
        let (a, b, r) = (
            frames.join(format!("ts_{t}.png")),
            frames.join(format!("rs_{t}.png")),
            frames.join(format!("ref_{t}.png")),
        );
        frame(&tv, t, &a)?;
        frame(&rv, t, &b)?;
        run(Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(sides.ts.join(format!(".studio/stills/t{t}.png")))
            .args(["-vf", &format!("scale={size}:flags=area")])
            .arg(&r))?;
        let (tm, to) = compare(&a, &r, &frames.join(format!("diff_ts_{t}.png")))?;
        let (rm, ro) = compare(&b, &r, &frames.join(format!("diff_rs_{t}.png")))?;
        let (xm, xo) = compare(&a, &b, &frames.join(format!("diff_{t}.png")))?;
        // as faithful to the oracle's pixels as the oracle's own video, or under the thresholds
        let pass = rm <= MEAN_MAX.max(tm) && ro <= OVER_MAX.max(to);
        ok &= pass;
        let _ = writeln!(
            md,
            "| {id} | {t} | {tm:.3} / {to:.3} % | {rm:.3} / {ro:.3} % | {xm:.3} / {xo:.3} % | {} |",
            if pass { "ok" } else { "**écart**" }
        );
    }
    Ok(ok)
}

/// Appends `code` to a file.
fn append(file: &Path, code: &str) -> Result<(), String> {
    let mut text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    text.push_str(code);
    std::fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
}

fn set_title(root: &Path) -> Result<(), String> {
    let file = root.join("capsule.json");
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let title = format!("{} (bis)", v["title"].as_str().unwrap_or_default());
    v["title"] = title.into();
    std::fs::write(&file, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())? + "\n")
        .map_err(|e| e.to_string())
}

/// The id of the first segment drawn by a scene file of its own, the first picture of `media/`.
fn subjects(root: &Path) -> Result<(String, Option<String>), String> {
    let capsule = read_json(&root.join("capsule.json"))?;
    let segments = capsule["segments"].as_array().cloned().unwrap_or_default();
    let scene = segments
        .iter()
        .filter_map(|s| s["id"].as_str())
        .find(|id| root.join("scenes").join(format!("{id}.rs")).is_file())
        .ok_or("aucune scène dans un fichier à son nom")?
        .to_owned();
    let picture = segments
        .iter()
        .filter(|s| s["visual"]["type"] == "image")
        .find_map(|s| s["visual"]["src"].as_str().map(str::to_owned));
    Ok((scene, picture))
}

fn cache_scenarios(sides: &Sides, md: &mut String) -> Result<bool, String> {
    let (scene, picture) = subjects(&sides.rs)?;
    let shared = ["shared"].into_iter().find(|m| sides.rs.join(format!("scenes/{m}.rs")).is_file());
    eprintln!("▸ cache : rendu de référence (brouillon)");
    sides.both(true)?;
    let _ = writeln!(
        md,
        "\n## Scénarios de cache\n\nRendus brouillon ; images re-rendues après chaque modification, faite des deux côtés.\n\n\
         | Modification | TypeScript | Rust | Attendu | Verdict |\n|---|---|---|---|---|"
    );
    let mut ok = true;
    let mut scenario = |label: &str, edit: &dyn Fn() -> Result<(), String>, reformat: bool| -> Result<(), String> {
        eprintln!("▸ cache : {label}");
        edit()?;
        let (ts, rs) = sides.both(true)?;
        let (t, r) = (ts["renderedFrames"].as_u64().unwrap_or(0), rs["renderedFrames"].as_u64().unwrap_or(0));
        let expected = if reformat { 0 } else { t };
        let pass = r == expected && (reformat || t > 0);
        ok &= pass;
        let _ = writeln!(md, "| {label} | {t} | {r} | {expected} | {} |", if pass { "ok" } else { "**écart**" });
        Ok(())
    };
    scenario(
        &format!("code de la scène « {scene} »"),
        &|| {
            append(&sides.ts.join(format!("scenes/{scene}.ts")), "\nexport const __edit = 1;\n")?;
            append(&sides.rs.join(format!("scenes/{scene}.rs")), "\n#[allow(dead_code)]\npub const EDIT: u8 = 1;\n")
        },
        false,
    )?;
    if let Some(m) = shared {
        scenario(
            &format!("module partagé `{m}`"),
            &|| {
                append(&sides.ts.join(format!("scenes/{m}.ts")), "\nexport const __edit = 1;\n")?;
                append(&sides.rs.join(format!("scenes/{m}.rs")), "\n#[allow(dead_code)]\npub const EDIT: u8 = 1;\n")
            },
            false,
        )?;
    }
    scenario("titre", &|| set_title(&sides.ts).and_then(|()| set_title(&sides.rs)), false)?;
    if let Some(src) = &picture {
        scenario(
            &format!("image media/{src}"),
            &|| {
                for root in [&sides.ts, &sides.rs] {
                    let file = root.join("media").join(src);
                    let _ = std::fs::remove_file(&file);
                    run(Command::new("ffmpeg")
                        .args([
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-y",
                            "-f",
                            "lavfi",
                            "-i",
                            "color=c=teal:s=640x360",
                        ])
                        .args(["-frames:v", "1"])
                        .arg(&file))?;
                }
                Ok(())
            },
            false,
        )?;
    }
    scenario(
        &format!("scène « {scene} » reformatée"),
        &|| {
            let file = sides.ts.join(format!("scenes/{scene}.ts"));
            let before = std::fs::read(&file).map_err(|e| e.to_string())?;
            // no ignore file: the repository's own excludes `target/`
            run(Command::new(sides.oracle.join("node_modules/.bin/prettier"))
                .args(["--write", "--print-width", "60", "--use-tabs", "--ignore-path", "/nonexistent"])
                .arg(&file)
                .stdout(Stdio::null()))?;
            if std::fs::read(&file).map_err(|e| e.to_string())? == before {
                return Err(format!("prettier n'a pas reformaté {}", file.display()));
            }
            let config = sides.rs.parent().unwrap_or(&sides.rs).join("rustfmt.toml");
            std::fs::write(&config, "max_width = 60\nhard_tabs = true\n").map_err(|e| e.to_string())?;
            let file = sides.rs.join(format!("scenes/{scene}.rs"));
            let before = std::fs::read(&file).map_err(|e| e.to_string())?;
            run(Command::new("rustfmt").args(["--edition", "2024", "--config-path"]).arg(&config).arg(&file))?;
            if std::fs::read(&file).map_err(|e| e.to_string())? == before {
                return Err(format!("rustfmt n'a pas reformaté {}", file.display()));
            }
            Ok(())
        },
        true,
    )?;
    Ok(ok)
}

fn resume(sides: &Sides, md: &mut String) -> Result<bool, String> {
    let chunks = sides.rs.join(".studio/chunks");
    let _ = std::fs::remove_dir_all(&chunks);
    eprintln!("▸ reprise : rendu interrompu par SIGINT");
    let mut child = Command::new(rust_binary())
        .arg("render")
        .arg(&sides.rs)
        .args(["--gpu", "cpu", "--draft", "--chunk-frames", "30"])
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // wait for a few chunks, then Ctrl+C
    let dir = chunks.join("draft");
    let started = Instant::now();
    let finished = |d: &Path| {
        std::fs::read_dir(d).map_or(0, |e| {
            e.flatten()
                .filter(|f| {
                    f.path().extension().is_some_and(|x| x == "mp4") && !f.path().to_string_lossy().contains(".part")
                })
                .count()
        })
    };
    while finished(&dir) < 4 && started.elapsed() < Duration::from_secs(600) {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Err("le rendu s'est terminé avant l'interruption".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    run(Command::new("kill").args(["-INT", &child.id().to_string()]))?;
    let stopped = Instant::now();
    let status = child.wait().map_err(|e| e.to_string())?;
    let latency = stopped.elapsed().as_secs_f64();
    let parts = std::fs::read_dir(&dir)
        .map_or(0, |e| e.flatten().filter(|f| f.path().to_string_lossy().contains(".part")).count());
    let kept = finished(&dir);
    eprintln!("▸ reprise : relance");
    let out = Command::new(rust_binary())
        .arg("render")
        .arg(&sides.rs)
        .args(["--gpu", "cpu", "--draft", "--chunk-frames", "30", "--json"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| e.to_string())?;
    let summary: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let (frames, rendered) = (summary["frames"].as_u64().unwrap_or(0), summary["renderedFrames"].as_u64().unwrap_or(0));
    let count = probe(&PathBuf::from(summary["output"].as_str().unwrap_or_default()))?
        .iter()
        .find_map(|l| l.strip_prefix("nb_read_frames=").and_then(|n| n.parse::<u64>().ok()))
        .unwrap_or(0);
    let ok = status.code() == Some(130) && parts == 0 && kept >= 4 && rendered < frames && count == frames;
    let _ = writeln!(
        md,
        "\n## Reprise après Ctrl+C\n\nRendu brouillon en morceaux de 30 images, SIGINT après {kept} morceaux finis.\n\n\
         | Mesure | Valeur |\n|---|---|\n| code de sortie | {} |\n| arrêt après le signal | {latency:.1} s |\n\
         | morceaux partiels restés | {parts} |\n| morceaux gardés | {kept} |\n| images re-rendues à la relance | {rendered} sur {frames} |\n\
         | images de la vidéo | {count} |\n| verdict | {} |",
        status.code().map_or("signal".into(), |c| c.to_string()),
        if ok { "ok" } else { "**écart**" }
    );
    Ok(ok)
}

pub fn render_parity(args: &[String]) -> bool {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        return fail("STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
    };
    let Some(project) = args.first() else {
        return fail("usage : cargo xtask render-parity <projet|template> [--draft] [--cache] [--resume]");
    };
    let flag = |f: &str| args[1..].iter().any(|a| a == f);
    let name = if project == "template" {
        "template".to_owned()
    } else {
        Path::new(project).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let work = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/render-parity")).join(&name);
    if !Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--release", "--locked", "-p", "chronophone-cli"])
        .status()
        .is_ok_and(|s| s.success())
    {
        return fail("compilation du studio Rust");
    }
    let result = (|| -> Result<(bool, String), String> {
        let sides = prepare(&oracle, project, &work)?;
        let draft = flag("--draft");
        let mut md = format!(
            "# Parité du rendu vidéo : {name}\n\nRendu {}, adaptateur logiciel des deux côtés (SwiftShader, lavapipe).\n\n",
            if draft { "brouillon" } else { "final" }
        );
        let (ts, rs) = sides.both(draft)?;
        let mut ok = compare_videos(&sides, &ts, &rs, &work, &mut md)?;
        if flag("--cache") {
            ok &= cache_scenarios(&sides, &mut md)?;
        }
        if flag("--resume") {
            ok &= resume(&sides, &mut md)?;
        }
        Ok((ok, md))
    })();
    match result {
        Ok((ok, md)) => {
            let _ = std::fs::write(work.join("report.md"), &md);
            print!("{md}");
            eprintln!("{} rapport : {}", if ok { "✓" } else { "✗" }, work.join("report.md").display());
            ok
        }
        Err(e) => fail(&e),
    }
}
