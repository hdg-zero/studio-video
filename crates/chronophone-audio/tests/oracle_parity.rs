//! The audio engine against the TypeScript studio's numpy engine, on every project of the corpus.
//!
//! Needs the TypeScript studio (`STUDIO_ORACLE_HOME`, with `packages/audio/src` and `projects/`),
//! `python3` with numpy (`CHRONOPHONE_PYTHON` selects another interpreter) and ffmpeg; skipped
//! otherwise. `CHRONOPHONE_AUDIO_PROJECTS=a,b` limits the corpus. The voice clips are synthetic (no
//! paid API): harmonic tones with a syllable rhythm, one of them an octave up.
//!
//! Thresholds (plan, section 8.2): `music.wav` and `mix.wav` within 1 LSB with an SNR of at least
//! 90 dB, levels within 0.1 dB, the same lines otherwise, the same voice check verdict.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chronophone_audio::step::{MixPaths, MixSettings, run_mix};
use chronophone_audio::{SR, pitch};
use chronophone_core::log::{self, Event};
use tokio_util::sync::CancellationToken;

fn python() -> String {
    std::env::var("CHRONOPHONE_PYTHON").unwrap_or_else(|_| "python3".into())
}

/// The oracle's audio package, when everything the comparison needs is installed.
fn oracle() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("STUDIO_ORACLE_HOME")?);
    let ok = |c: &mut Command| c.output().is_ok_and(|o| o.status.success());
    if !home.join("packages/audio/src/chronophone_audio").is_dir()
        || !ok(Command::new(python()).args(["-I", "-c", "import numpy"]))
        || !ok(Command::new("ffmpeg").arg("-version"))
    {
        return None;
    }
    Some(home)
}

fn corpus(home: &Path) -> Vec<PathBuf> {
    let only: Option<Vec<String>> =
        std::env::var("CHRONOPHONE_AUDIO_PROJECTS").ok().map(|v| v.split(',').map(str::to_owned).collect());
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(home.join("projects"))
        .expect("projects/")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("capsule.json").is_file())
        .filter(|p| only.as_ref().is_none_or(|o| o.iter().any(|n| p.ends_with(n))))
        .collect();
    dirs.sort();
    dirs
}

/// A voice-like clip: harmonics of `f0` with a slight vibrato, in 4 Hz syllables, s16le.
fn synthetic_clip(seconds: f64, f0: f64) -> Vec<u8> {
    let n = (seconds * SR as f64) as usize;
    let mut out = Vec::with_capacity(n * 2);
    let mut phase = 0.0f64;
    for i in 0..n {
        let t = i as f64 / SR as f64;
        let f = f0 * (1.0 + 0.02 * (std::f64::consts::TAU * 5.0 * t).sin());
        phase += std::f64::consts::TAU * f / SR as f64;
        let syllable = (std::f64::consts::PI * 4.0 * t).sin().abs().powf(0.7);
        let s = (phase.sin() + 0.5 * (2.0 * phase).sin() + 0.25 * (3.0 * phase).sin()) * 0.35 * syllable;
        out.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
    }
    out
}

struct Case {
    timeline: PathBuf,
    voice: PathBuf,
    settings: MixSettings,
}

/// Timeline (estimated durations) and synthetic clips of a project, in `dir`. Every fourth
/// narrated segment has no clip; with `odd_voice`, the second clip is an octave up.
fn prepare(project_dir: &Path, dir: &Path, odd_voice: bool) -> Case {
    let project = chronophone_core::project::load_project(project_dir.to_str().unwrap()).expect("project");
    let computed = chronophone_core::steps::compute_timeline(&project).expect("timeline");
    let timeline = dir.join("timeline.json");
    let text = chronophone_core::json::stringify_pretty(&computed.timeline.to_value(), 1);
    std::fs::write(&timeline, format!("{text}\n")).unwrap();
    let voice = dir.join("voice");
    std::fs::create_dir_all(&voice).unwrap();
    for (k, s) in computed.timeline.segments.iter().enumerate() {
        if s.voice.is_some() && k % 4 != 3 {
            let f0 = if odd_voice && k == 1 { 240.0 } else { 118.0 + 6.0 * (k % 3) as f64 };
            std::fs::write(voice.join(format!("{}.pcm", s.spec.id)), synthetic_clip(s.dur, f0)).unwrap();
        }
    }
    let m = &project.capsule.music;
    let settings = MixSettings {
        root: m.root as i32,
        major: m.major,
        music_gain: if m.enabled { m.gain } else { 0.0 },
        duck: m.duck,
        seed: u64::try_from(m.seed).expect("non-negative seed"),
        no_voice: false,
    };
    Case { timeline, voice, settings }
}

fn run_python(home: &Path, args: &[String]) -> (Vec<String>, bool) {
    let out = Command::new(python())
        .args(["-m", "chronophone_audio"])
        .args(args)
        .env("PYTHONPATH", home.join("packages/audio/src"))
        .env("PYTHONUNBUFFERED", "1")
        .output()
        .expect("python");
    let lines =
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
    (lines, out.status.success())
}

fn python_mix(home: &Path, case: &Case, out: &Path) -> Vec<String> {
    let s = &case.settings;
    let mut args: Vec<String> = [
        "mix",
        "--timeline",
        case.timeline.to_str().unwrap(),
        "--voice-dir",
        case.voice.to_str().unwrap(),
        "--out-dir",
        out.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec();
    for (k, v) in [
        ("--root", s.root.to_string()),
        ("--music-gain", chronophone_core::json::format_number(s.music_gain)),
        ("--duck", chronophone_core::json::format_number(s.duck)),
        ("--seed", s.seed.to_string()),
    ] {
        args.push(k.into());
        args.push(v);
    }
    if s.major {
        args.push("--major".into());
    }
    let (lines, ok) = run_python(home, &args);
    assert!(ok, "python mix failed: {lines:?}");
    lines
}

fn rust_mix(case: &Case, out: &Path) -> Vec<String> {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&lines);
    let id = log::on_event(move |e| {
        if let Event::Log { msg, .. } = e {
            sink.lock().unwrap().push(msg.clone());
        }
    });
    let paths = MixPaths { timeline: case.timeline.clone(), voice_dir: case.voice.clone(), out_dir: out.to_owned() };
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(run_mix(paths, case.settings, &CancellationToken::new())).expect("rust mix");
    log::off_event(id);
    Arc::try_unwrap(lines).unwrap().into_inner().unwrap()
}

fn samples(f: &Path) -> Vec<i16> {
    hound::WavReader::open(f).unwrap().samples::<i16>().map(Result::unwrap).collect()
}

/// Largest difference in LSB and signal-to-noise ratio in dB.
fn compare(ours: &Path, theirs: &Path) -> (i32, f64) {
    let (x, y) = (samples(ours), samples(theirs));
    assert_eq!(x.len(), y.len(), "{} length", ours.display());
    let (mut max, mut sig, mut noise) = (0, 0.0f64, 0.0f64);
    for (&p, &q) in x.iter().zip(&y) {
        let d = (i32::from(p) - i32::from(q)).abs();
        max = max.max(d);
        sig += f64::from(p).powi(2);
        noise += f64::from(d).powi(2);
    }
    let snr = if noise == 0.0 { f64::INFINITY } else { 10.0 * (sig / noise).log10() };
    (max, snr)
}

fn levels(line: &str) -> Option<(String, f64, f64)> {
    let (id, rest) = line.split_once(" voix ")?;
    let (v, m) = rest.split_once(" dB | musique seule ")?;
    Some((id.trim().to_owned(), v.trim().parse().ok()?, m.trim_end_matches(" dB").trim().parse().ok()?))
}

fn same(a: f64, b: f64, tolerance: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= tolerance + 1e-9
}

#[test]
fn music_matches_numpy() {
    let Some(home) = oracle() else {
        eprintln!("audio parity skipped: set STUDIO_ORACLE_HOME (python3 with numpy and ffmpeg needed)");
        return;
    };
    let (mut t_py, mut t_rs) = (0.0, 0.0);
    for dir in corpus(&home) {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let tmp = tempfile::tempdir().unwrap();
        let case = prepare(&dir, tmp.path(), false);
        let (py, rs) = (tmp.path().join("py"), tmp.path().join("rs"));
        let started = Instant::now();
        let py_lines = python_mix(&home, &case, &py);
        let d_py = started.elapsed().as_secs_f64();
        let started = Instant::now();
        let rs_lines = rust_mix(&case, &rs);
        let d_rs = started.elapsed().as_secs_f64();
        t_py += d_py;
        t_rs += d_rs;

        let mut report = format!("{name:20} numpy {d_py:5.1} s, rust {d_rs:5.1} s");
        for f in ["music.wav", "mix.wav", "mix_norm.wav"] {
            let (max, snr) = compare(&py.join(f), &rs.join(f));
            let _ = write!(report, " | {f} {max} LSB {snr:.0} dB");
            if f != "mix_norm.wav" {
                assert!(max <= 1 && snr >= 90.0, "{name}: {f} differs by {max} LSB (SNR {snr:.1} dB)");
            }
        }
        eprintln!("{report}");

        assert_eq!(py_lines.len(), rs_lines.len(), "{name}: lines\n{py_lines:#?}\n{rs_lines:#?}");
        for (p, r) in py_lines.iter().zip(&rs_lines) {
            if let (Some(a), Some(b)) = (levels(p), levels(r)) {
                assert!(a.0 == b.0 && same(a.1, b.1, 0.1) && same(a.2, b.2, 0.1), "{name}: {p} / {r}");
            } else if p.starts_with("écrit ") {
                assert!(r.starts_with("écrit ") && r.contains("mix_norm.wav en "), "{name}: {r}");
            } else {
                assert_eq!(p, r, "{name}");
            }
        }
    }
    eprintln!("total: numpy {t_py:.1} s, rust {t_rs:.1} s");
}

#[test]
fn voicecheck_matches_numpy() {
    let Some(home) = oracle() else {
        eprintln!("voicecheck parity skipped: set STUDIO_ORACLE_HOME (python3 with numpy and ffmpeg needed)");
        return;
    };
    for dir in corpus(&home).into_iter().take(4) {
        for odd in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let case = prepare(&dir, tmp.path(), odd);
            let mut clips: Vec<PathBuf> = std::fs::read_dir(&case.voice).unwrap().map(|e| e.unwrap().path()).collect();
            clips.sort();
            let mut args = vec!["voicecheck".to_owned()];
            args.extend(clips.iter().map(|p| p.to_string_lossy().into_owned()));
            let (py_lines, py_ok) = run_python(&home, &args);
            let result = pitch::check(&clips, 0.3).unwrap();
            let rs_lines = pitch::report(&result);
            assert_eq!(py_ok, result.suspicious.is_empty(), "{}: verdict", dir.display());
            assert_eq!(py_ok, !odd || clips.len() < 2, "{}: the odd clip is found", dir.display());
            assert_eq!(py_lines.len(), rs_lines.len());
            for (p, r) in py_lines.iter().zip(&rs_lines) {
                // f0 within 0.5 Hz (plan): compare the numbers, the rest of the line exactly
                let num = |l: &str| -> Vec<f64> { l.split_whitespace().filter_map(|w| w.parse().ok()).collect() };
                let words = |l: &str| -> Vec<String> {
                    l.split_whitespace().filter(|w| w.parse::<f64>().is_err()).map(str::to_owned).collect()
                };
                assert_eq!(words(p), words(r), "{p} / {r}");
                for (a, b) in num(p).iter().zip(num(r)) {
                    assert!(same(*a, b, 0.5), "{p} / {r}");
                }
            }
        }
    }
}
