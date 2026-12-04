//! The audio steps of the pipeline: `music` (synthesis, mix, normalisation, `mix.json`) and the
//! voice check, on a studio project. Port of `audio.ts` and of `cli.py` together: the
//! TypeScript studio ran the Python package as a child process and logged its lines; here the
//! same lines go straight to the log.

use std::path::{Path, PathBuf};
use std::time::Instant;

use chronophone_core::project::Project;
use chronophone_core::{Error, Result, js::path as jspath, log, status::mix_inputs, util};
use tokio_util::sync::CancellationToken;

use crate::mix::{self, RATE, Stereo};
use crate::np::{abs_max, fixed, left};
use crate::pitch;
use crate::synth::Synth;
use crate::timeline::{Timeline, load_timeline};

/// Settings of one mix (`python -m chronophone_audio mix …`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixSettings {
    /// MIDI root of the key.
    pub root: i32,
    /// Major mode.
    pub major: bool,
    /// Music level under the voice (0 mutes it).
    pub music_gain: f64,
    /// Depth of the dip under the voice (0-1).
    pub duck: f64,
    /// Seed of the random generator.
    pub seed: u64,
    /// Mix without the voice.
    pub no_voice: bool,
}

/// Paths of one mix.
#[derive(Debug, Clone)]
pub struct MixPaths {
    /// `timeline.json`.
    pub timeline: PathBuf,
    /// Directory of the voice clips (`<id>.pcm`).
    pub voice_dir: PathBuf,
    /// Output directory: `music.wav`, `mix.wav`, `mix_norm.wav`.
    pub out_dir: PathBuf,
}

/// Synthesises the soundtrack and mixes it under the voice: writes `music.wav` and `mix.wav`.
/// Reports its lines through `line`; `cancelled` is polled between the long stages.
/// Returns the timeline, for the level report.
pub fn synthesise(
    paths: &MixPaths,
    s: &MixSettings,
    cancelled: &dyn Fn() -> bool,
    line: &dyn Fn(&str),
) -> Result<Timeline> {
    let check = || if cancelled() { Err(Error::Aborted) } else { Ok(()) };
    let timeline = load_timeline(&paths.timeline)?;
    let mut clock = Instant::now();
    let mut lap = |what: &str| {
        log::debug(&format!("audio : {what} {} s", fixed(clock.elapsed().as_secs_f64(), 0, 2)));
        clock = Instant::now();
    };
    let mut synth = Synth::new(timeline.duration, s.root, s.major, s.seed);
    let report = crate::moods::compose(&mut synth, &timeline.segments, cancelled).ok_or(Error::Aborted)?;
    for l in report {
        line(&l);
    }
    check()?;
    let n = synth.n;
    let (buffer, mut rng) = synth.finish();
    lap("synthèse");
    let music = mix::reverb(&buffer, &mut rng, 2.8, 0.9);
    drop(buffer);
    lap("réverbération");
    check()?;

    let n_out = mix::output_len(timeline.duration).min(n);
    let mut out: Stereo = [music[0][..n_out].to_vec(), music[1][..n_out].to_vec()];
    for c in &mut out {
        mix::fade_out(c, 2.5);
        for v in c.iter_mut() {
            *v *= 0.9;
        }
    }
    mix::write_wav(&paths.out_dir.join("music.wav"), &out, RATE)?;
    drop(out);

    let voice = if s.no_voice { vec![0.0; n] } else { mix::voice_track(&timeline, &paths.voice_dir, n)? };
    let gain = mix::duck_gain(&voice, s.duck);
    let mut mixed: Stereo =
        std::array::from_fn(|c| (0..n_out).map(|j| voice[j] * 0.9 + music[c][j] * s.music_gain * gain[j]).collect());
    for c in &mut mixed {
        mix::fade_out(c, 2.5);
    }
    let scale = abs_max(&mixed[0]).max(abs_max(&mixed[1])) / 0.95 + 1e-12;
    for c in &mut mixed {
        for v in c.iter_mut() {
            *v /= scale;
        }
    }
    mix::write_wav(&paths.out_dir.join("mix.wav"), &mixed, RATE)?;
    lap("mixage");
    Ok(timeline)
}

/// EBU R128 normalisation to -16 LUFS / -1.5 dBTP at 48 kHz (ffmpeg); ffmpeg's messages go to
/// the log.
pub async fn loudnorm(src: &Path, dst: &Path, cancel: &CancellationToken) -> Result<()> {
    let child = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(src)
        .args(["-af", "loudnorm=I=-16:TP=-1.5:LRA=11", "-ar", "48000"])
        .arg(dst)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::msg(format!("ffmpeg: {e}")))?;
    let out = tokio::select! {
        out = child.wait_with_output() => out.map_err(|e| Error::msg(format!("ffmpeg: {e}")))?,
        () = cancel.cancelled() => return Err(Error::Aborted),
    };
    for stream in [&out.stdout, &out.stderr] {
        for l in String::from_utf8_lossy(stream).lines().filter(|l| !l.trim().is_empty()) {
            log::info(l);
        }
    }
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::msg(format!("ffmpeg exited with code {}", out.status.code().unwrap_or(-1))))
    }
}

/// The whole `mix` of the Python package: synthesis and mix, normalisation, level report.
pub async fn run_mix(paths: MixPaths, settings: MixSettings, cancel: &CancellationToken) -> Result<()> {
    let started = Instant::now();
    let token = cancel.clone();
    let job = paths.clone();
    let timeline =
        tokio::task::spawn_blocking(move || synthesise(&job, &settings, &|| token.is_cancelled(), &|l| log::info(l)))
            .await
            .map_err(|e| Error::msg(format!("audio engine: {e}")))??;
    let norm = paths.out_dir.join("mix_norm.wav");
    let clock = Instant::now();
    loudnorm(&paths.out_dir.join("mix.wav"), &norm, cancel).await?;
    log::debug(&format!("audio : loudnorm {} s", fixed(clock.elapsed().as_secs_f64(), 0, 2)));
    if !settings.no_voice {
        let (final_mix, rate) = mix::read_wav(&norm)?;
        for lv in mix::levels(&final_mix, rate, &timeline) {
            log::info(&format!(
                "{} voix {} dB | musique seule {} dB",
                left(&lv.segment, 16),
                fixed(lv.voice_db, 6, 1),
                fixed(lv.music_db, 6, 1)
            ));
        }
        log::info("cible : musique seule entre -25 et -35 dB quand la voix est vers -19 dB (régler music.gain)");
    }
    log::info(&format!("écrit {} en {} s", jspath::text(&norm), fixed(started.elapsed().as_secs_f64(), 0, 1)));
    Ok(())
}

/// `chronophone music`: the soundtrack of a project, mixed under its voice, then `mix.json`.
/// Returns the path of the normalised mix.
pub async fn mix_soundtrack(project: &Project, no_voice: bool, cancel: &CancellationToken) -> Result<String> {
    let m = &project.capsule.music;
    let seed = u64::try_from(m.seed)
        .map_err(|_| Error::msg(format!("music.seed must be a non-negative integer (numpy), got {}", m.seed)))?;
    if !project.paths.timeline.exists() {
        return Err(Error::msg(format!(
            "no timeline: run `chronophone timeline {}` first ({} is missing)",
            project.name,
            jspath::text(&project.paths.timeline)
        )));
    }
    let settings = MixSettings {
        root: m.root as i32,
        major: m.major,
        music_gain: if m.enabled { m.gain } else { 0.0 },
        duck: m.duck,
        seed,
        no_voice,
    };
    let paths = MixPaths {
        timeline: project.paths.timeline.clone(),
        voice_dir: project.paths.voice.clone(),
        out_dir: project.paths.audio.clone(),
    };
    run_mix(paths, settings, cancel).await?;
    let info = serde_json::json!({ "inputs": mix_inputs(project), "noVoice": no_voice });
    util::write_file_atomic(&project.paths.mix_info, format!("{}\n", chronophone_core::json::stringify(&info)))
        .map_err(|e| Error::msg(format!("{}: {e}", jspath::text(&project.paths.mix_info))))?;
    Ok(jspath::text(&project.paths.mix))
}

/// The voice clips of the project that exist, in segment order.
pub fn clip_files(project: &Project) -> Vec<PathBuf> {
    project
        .capsule
        .segments
        .iter()
        .map(|s| chronophone_core::voice::clip_path(project, &s.id))
        .filter(|f| f.exists())
        .collect()
}

/// `chronophone voicecheck` and `chronophone tts --check`: logs one line per clip and the verdict; fails
/// when a clip is suspicious.
pub async fn check_voices(project: &Project, cancel: &CancellationToken) -> Result<()> {
    let files = clip_files(project);
    if files.is_empty() {
        return Err(Error::msg(format!("no voice clip to check: run `chronophone tts {}` first", project.name)));
    }
    let result = tokio::select! {
        r = tokio::task::spawn_blocking(move || pitch::check(&files, 0.3)) => {
            r.map_err(|e| Error::msg(format!("voice check: {e}")))??
        }
        () = cancel.cancelled() => return Err(Error::Aborted),
    };
    for l in pitch::report(&result) {
        log::info(&l);
    }
    if result.suspicious.is_empty() {
        Ok(())
    } else {
        Err(Error::msg(format!("voice check failed: {} suspicious clip(s)", result.suspicious.len())))
    }
}
