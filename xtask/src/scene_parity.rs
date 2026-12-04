//! `cargo xtask scene-parity <project> [--all] [<scene>…]`: the pictures of a ported project,
//! rendered by the TypeScript studio (its scenes kept in `scenes-ts/`) and by the Rust studio,
//! compared image by image.
//!
//! Each scene (`scenes/<segment id>.rs`) is rendered at 10 %, 50 % and 90 % of its segment, with
//! the project's `.studio/timeline.json`, on the software adapter (`--gpu cpu`) on both sides.
//! By default only the 3-D layer is compared: the TypeScript studio renders a copy of the project
//! in which titles, subtitles and visuals are hidden. With `--all`, the whole picture (scenes,
//! ready-made shots, titles, subtitles, dips, vignette), and the segments with a ready-made shot
//! but no scene too. Scenes imported from other projects (`../../<project>/scenes/…`) are copied
//! from the oracle, and missing media are replaced by placeholders, the same on both sides.
//!
//! Output in `target/scene-parity/<project>/`: `ts/`, `rs/`, `diff/` (differences × 4) and
//! `report.md`. A scene passes when every image has a mean difference ≤ 1 and at most 1 % of
//! pixels beyond 24 (on 255).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const MEAN_MAX: f64 = 1.0;
const OVER_MAX: f64 = 1.0;

pub(crate) fn fail(msg: &str) -> bool {
    eprintln!("✗ {msg}");
    false
}

pub(crate) fn run(cmd: &mut Command) -> Result<(), String> {
    let st = cmd.status().map_err(|e| format!("{cmd:?}: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("{cmd:?}: {st}")) }
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let dest = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            std::fs::copy(&path, &dest).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// `Math.round(x * 10) / 10`, printed as JavaScript prints it.
pub(crate) fn tenth(x: f64) -> String {
    let r = (x * 10.0 + 0.5).floor() / 10.0;
    format!("{r}")
}

fn rgb(file: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let f = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(f)).read_info().map_err(|e| e.to_string())?;
    let mut data = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    data.truncate(info.buffer_size());
    let channels = info.color_type.samples();
    Ok((info.width, info.height, data.chunks(channels).flat_map(|p| [p[0], p[1], p[2]]).collect()))
}

/// Mean absolute difference and share (%) of pixels beyond 24; writes the difference × 4.
#[allow(clippy::many_single_char_names)]
pub(crate) fn compare(first: &Path, second: &Path, diff: &Path) -> Result<(f64, f64), String> {
    let (w, h, a) = rgb(first)?;
    let (bw, bh, b) = rgb(second)?;
    if (w, h) != (bw, bh) {
        return Err(format!("sizes differ: {w}×{h} and {bw}×{bh}"));
    }
    let mut sum = 0u64;
    let mut over = 0u64;
    let mut out = Vec::with_capacity(a.len() / 3);
    for (p, q) in a.chunks(3).zip(b.chunks(3)) {
        let d = [p[0].abs_diff(q[0]), p[1].abs_diff(q[1]), p[2].abs_diff(q[2])];
        sum += d.iter().map(|&x| u64::from(x)).sum::<u64>();
        let worst = d.into_iter().max().unwrap_or(0);
        over += u64::from(worst > 24);
        out.push(worst.saturating_mul(4));
    }
    let file = std::fs::File::create(diff).map_err(|e| format!("{}: {e}", diff.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Grayscale);
    enc.write_header().and_then(|mut wr| wr.write_image_data(&out)).map_err(|e| e.to_string())?;
    let pixels = u64::from(w) * u64::from(h);
    #[allow(clippy::cast_precision_loss)]
    Ok((sum as f64 / (pixels * 3) as f64, over as f64 / pixels as f64 * 100.0))
}

/// A placeholder for a missing medium: a grey image or a two-second grey video.
pub(crate) fn placeholder(file: &Path) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=640x360:d=2"]);
    if matches!(ext.as_str(), "mp4" | "webm" | "mov" | "mkv") {
        cmd.args(["-pix_fmt", "yuv420p"]);
    } else {
        cmd.args(["-frames:v", "1"]);
    }
    run(cmd.arg(file))
}

struct Job {
    project: PathBuf,
    name: String,
    oracle: PathBuf,
    work: PathBuf,
    scenes: Vec<(String, Vec<String>)>,
    /// `--layer` of the Rust studio: `3d` or `all`.
    layer: &'static str,
}

/// A copy of `project` in `dir/<name>` (capsule, timeline, media, styles) with the scenes of
/// `scenes_from`; missing media are replaced by placeholders.
pub(crate) fn prepare_copy(project: &Path, name: &str, dir: &Path, scenes_from: &Path) -> Result<PathBuf, String> {
    let root = dir.join(name);
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(root.join(".studio")).map_err(|e| e.to_string())?;
    std::fs::copy(project.join("capsule.json"), root.join("capsule.json")).map_err(|e| e.to_string())?;
    std::fs::copy(project.join(".studio/timeline.json"), root.join(".studio/timeline.json"))
        .map_err(|e| e.to_string())?;
    copy_dir(scenes_from, &root.join("scenes"))?;
    if project.join("media").is_dir() {
        copy_dir(&project.join("media"), &root.join("media"))?;
    }
    let capsule: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("capsule.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    for seg in capsule["segments"].as_array().into_iter().flatten() {
        if let Some(src) = seg["visual"]["src"].as_str() {
            let file = root.join("media").join(src);
            if !file.exists() {
                placeholder(&file)?;
            }
        }
    }
    // the project's own rules (its TypeScript scenes may inject the same ones: no harm twice)
    if project.join("styles.css").is_file() {
        std::fs::copy(project.join("styles.css"), root.join("styles.css")).map_err(|e| e.to_string())?;
    }
    Ok(root)
}

/// Copies beside `root` the scenes its TypeScript scenes import from other projects of the oracle
/// (`'../../<project>/scenes/…'`).
pub(crate) fn copy_imported(oracle: &Path, root: &Path) -> Result<(), String> {
    let mut imported = BTreeSet::new();
    for entry in std::fs::read_dir(root.join("scenes")).map_err(|e| e.to_string())? {
        let text = std::fs::read_to_string(entry.map_err(|e| e.to_string())?.path()).unwrap_or_default();
        for part in text.split("'../../").skip(1) {
            if let Some((name, _)) = part.split_once("/scenes/") {
                imported.insert(name.to_owned());
            }
        }
    }
    let dir = root.parent().unwrap_or(root);
    for name in imported {
        copy_dir(&oracle.join("projects").join(&name).join("scenes"), &dir.join(&name).join("scenes"))?;
    }
    Ok(())
}

impl Job {
    fn prepare(&self, dir: &Path, scenes_from: &Path, hide: bool) -> Result<PathBuf, String> {
        let root = prepare_copy(&self.project, &self.name, dir, scenes_from)?;
        if hide && self.layer == "3d" {
            // the 3-D layer only: titles, subtitles, fades, visuals and the vignette hidden
            std::fs::write(root.join("styles.css"), "#ui, #fade, #visual, #vig { display: none !important; }\n")
                .map_err(|e| e.to_string())?;
        }
        Ok(root)
    }

    fn times(&self) -> Vec<String> {
        self.scenes.iter().flat_map(|(_, t)| t.iter().cloned()).collect::<BTreeSet<_>>().into_iter().collect()
    }

    fn typescript(&self) -> Result<(), String> {
        let ts = self.work.join("ts");
        let root = self.prepare(&ts, &self.project.join("scenes-ts"), true)?;
        copy_imported(&self.oracle, &root)?;
        eprintln!("▸ studio TypeScript : stills {}", self.times().join(" "));
        run(Command::new("node")
            .arg(self.oracle.join("bin/studio.mjs"))
            .arg("stills")
            .arg(format!("./{}", self.name))
            .args(self.times())
            .args(["--gpu", "cpu"])
            .current_dir(&ts))
    }

    fn rust(&self) -> Result<(), String> {
        let root = self.prepare(&self.work.join("rs"), &self.project.join("scenes"), false)?;
        eprintln!("▸ studio Rust : stills {}", self.times().join(" "));
        run(Command::new(env!("CARGO"))
            .args(["run", "--quiet", "--release", "--locked", "-p", "chronophone-cli", "--", "stills"])
            .arg(&root)
            .args(self.times())
            .args(["--gpu", "cpu", "--layer", self.layer]))
    }

    fn report(&self) -> Result<bool, String> {
        let diff = self.work.join("diff");
        let _ = std::fs::remove_dir_all(&diff);
        std::fs::create_dir_all(&diff).map_err(|e| e.to_string())?;
        let still =
            |side: &str, t: &str| self.work.join(side).join(&self.name).join(format!(".studio/stills/t{t}.png"));
        let mut md = format!(
            "# Parité des scènes : {}\n\n{}, adaptateur logiciel des deux côtés. Seuils : écart moyen ≤ {MEAN_MAX}, \
             pixels au-delà de 24 ≤ {OVER_MAX} %.\n\n| Scène | t (s) | Écart moyen | > 24 | Verdict |\n|---|---|---|---|---|\n",
            self.name,
            if self.layer == "3d" { "Couche 3D" } else { "Image complète" }
        );
        let mut ok = true;
        for (scene, times) in &self.scenes {
            for t in times {
                let (mean, over) = compare(&still("ts", t), &still("rs", t), &diff.join(format!("t{t}.png")))?;
                let pass = mean <= MEAN_MAX && over <= OVER_MAX;
                ok &= pass;
                let verdict = if pass { "ok" } else { "**écart**" };
                let _ = writeln!(md, "| {scene} | {t} | {mean:.3} | {over:.3} % | {verdict} |");
            }
        }
        std::fs::write(self.work.join("report.md"), &md).map_err(|e| e.to_string())?;
        print!("{md}");
        Ok(ok)
    }
}

pub fn scene_parity(args: &[String]) -> bool {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        return fail("STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)");
    };
    let Some(project) = args.first().map(PathBuf::from) else {
        return fail("usage : cargo xtask scene-parity <projet> [--all] [<scène>…]");
    };
    let project = match project.canonicalize() {
        Ok(p) => p,
        Err(e) => return fail(&format!("{}: {e}", project.display())),
    };
    let name = project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for need in ["capsule.json", ".studio/timeline.json", "scenes", "scenes-ts"] {
        if !project.join(need).exists() {
            return fail(&format!("{}: {need} absent", project.display()));
        }
    }
    let timeline: Value =
        match std::fs::read_to_string(project.join(".studio/timeline.json")).map(|t| serde_json::from_str(&t)) {
            Ok(Ok(v)) => v,
            _ => return fail("timeline.json illisible"),
        };
    let all = args[1..].iter().any(|a| a == "--all");
    // segments with a ready-made shot (`visual` in capsule.json)
    let shots: BTreeSet<String> = std::fs::read_to_string(project.join("capsule.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|c| {
            c["segments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["visual"].is_object())
                .filter_map(|s| s["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let only: BTreeSet<&str> = args[1..].iter().map(String::as_str).filter(|a| *a != "--all").collect();
    let scenes: Vec<(String, Vec<String>)> = timeline["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = s["id"].as_str()?;
            let (t0, t1) = (s["t0"].as_f64()?, s["t1"].as_f64()?);
            let wanted = only.is_empty() || only.contains(id);
            let shown = project.join("scenes").join(format!("{id}.rs")).is_file() || (all && shots.contains(id));
            (wanted && shown)
                .then(|| (id.to_owned(), [0.1, 0.5, 0.9].iter().map(|p| tenth(t0 + p * (t1 - t0))).collect()))
        })
        .collect();
    if scenes.is_empty() {
        return fail("aucune scène à comparer");
    }
    let work = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/scene-parity")).join(&name);
    let job = Job { project, name, oracle, work, scenes, layer: if all { "all" } else { "3d" } };
    match job.typescript().and_then(|()| job.rust()).and_then(|()| job.report()) {
        Ok(ok) => {
            eprintln!("{} rapport : {}", if ok { "✓" } else { "✗" }, job.work.join("report.md").display());
            ok
        }
        Err(e) => fail(&e),
    }
}
