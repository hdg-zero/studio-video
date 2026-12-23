//! `chronophone render`: the parallel, incremental renderer (the TypeScript studio's `render.ts` and
//! `render-workers.ts`).
//!
//! ```text
//! build ─▶ plan chunks (per segment) ─▶ cache lookup ─▶ workers (scenes + GPU, 2-D layer + ffmpeg)
//!       ─▶ concat (-c copy) + audio mux ─▶ out/<Title>.mp4
//! ```
//!
//! Workers pull chunks from a shared queue (longest first), so heavy and light scenes balance
//! out. Each worker is two threads: one draws the scenes on the GPU and reads the pixels back, the
//! other paints the 2-D layer over them and feeds the chunk's ffmpeg, so drawing frame n + 1
//! overlaps encoding frame n. Finished chunks are stored under a content key: a later render
//! reuses every chunk whose scene sources, timing and settings are unchanged, and a cancelled
//! render resumes from the chunks it finished.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chronophone_core::capsule::{CREDITS_ID, Clock};
use chronophone_core::log::{self, Progress, color};
use chronophone_core::project::{Project, load_timeline, output_name};
use chronophone_core::timeline::Timeline;
use chronophone_core::util::{format_bytes, format_duration, sha256};
use chronophone_core::{Error, Result};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::encoder::{self, AudioSlice, Codec, EncodeSettings, FrameEncoder};
use crate::fingerprint;
use crate::plan::{self, Chunk, KeyInputs};
use crate::stage::{self, Stage, js_number};
pub use chronophone_protocol::RenderSummary;

/// Fingerprint of the studio's drawing code (`build.rs`).
const PIPELINE_HASH: &str = env!("CHRONOPHONE_PIPELINE_HASH");
/// A worker that finishes no frame for this long has a scene stuck in a loop.
const WATCHDOG: Duration = Duration::from_secs(120);

/// `--draft` or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// Full size, x264 `medium` CRF 16.
    Final,
    /// Two thirds of the size, x264 `veryfast` CRF 23.
    Draft,
}

impl Quality {
    fn name(self) -> &'static str {
        match self {
            Self::Final => "final",
            Self::Draft => "draft",
        }
    }

    /// Scale of the pixel ratio, quality, x264 preset.
    pub fn preset(self) -> (f64, u32, &'static str) {
        match self {
            Self::Final => (1.0, 16, "medium"),
            Self::Draft => (2.0 / 3.0, 23, "veryfast"),
        }
    }
}

/// What `chronophone render` was asked.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Final or draft.
    pub quality: Quality,
    /// Adapter.
    pub gpu: chronophone_gfx::GpuChoice,
    /// Encoder.
    pub codec: Codec,
    /// Parallel workers; default: half the CPU threads, at most 8.
    pub workers: Option<usize>,
    /// Maximum frames per chunk (cache granularity).
    pub chunk_frames: usize,
    /// Only these segments (a contiguous selection keeps its audio).
    pub only: Vec<String>,
    /// Output file (default: `out/<Title>[_brouillon][_ids].mp4`).
    pub output: Option<PathBuf>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            quality: Quality::Final,
            gpu: chronophone_gfx::GpuChoice::Auto,
            codec: Codec::X264,
            workers: None,
            chunk_frames: 90,
            only: Vec::new(),
            output: None,
        }
    }
}

/// A chunk to render and its cache file.
#[derive(Debug, Clone)]
struct Planned {
    chunk: Chunk,
    file: PathBuf,
}

impl AsRef<Chunk> for Planned {
    fn as_ref(&self) -> &Chunk {
        &self.chunk
    }
}

/// Everything in the pixels besides the timeline and the sources (the TypeScript studio's
/// `settings`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings<'a> {
    width: u32,
    height: u32,
    pixel_ratio: f64,
    encode: &'a EncodeSettings,
    meta: [&'a str; 5],
    look: serde_json::Value,
    subtitles: String,
    /// `timing.dips`.
    dips: bool,
}

/// Renders `project`; finished chunks stay cached when `cancel` stops it.
pub fn render(project: &Project, opts: &RenderOptions, cancel: &CancellationToken) -> Result<RenderSummary> {
    let started = Instant::now();
    let capsule = &project.capsule;
    let timeline = load_timeline(project)?;
    let (scale, quality, preset) = opts.quality.preset();
    let fps = capsule.format.fps;

    let built = stage::build_scenes(project)?;
    let library = chronophone_scenes::Library::open(&built.library).map_err(|e| Error::msg(e.to_string()))?;
    let config = stage::config(project, &timeline);
    // the library's report (scenes, credits); its instance is not kept, each worker builds its own
    let info = stage::instance(Arc::clone(&library), &config)?.info.clone();
    info.warnings.iter().for_each(|w| log::warn(w));
    let gpu = chronophone_gfx::Gpu::new(opts.gpu).map_err(|e| Error::msg(e.to_string()))?;
    let renderer = gpu.describe();
    let target = stage::target(project, &gpu, scale);

    let resolved = chronophone_overlay::media::resolve(capsule, &project.paths.media, &project.paths.frames, true)
        .map_err(Error::msg)?;
    let styles = stage::project_styles(project)?;
    let sources = fingerprint::scene_sources(&project.paths.scenes).map_err(Error::msg)?;
    let global_hash = sha256([PIPELINE_HASH, sources.global.as_str(), styles.as_str()]);
    // under a shot that covers the frame, the 3-D picture is neither drawn nor part of the key
    let covered = Arc::new(chronophone_overlay::covered_segments(capsule, &timeline, info.credits_scene.clone()));
    let covered_hash = sha256([PIPELINE_HASH, "", styles.as_str()]);

    let encode = EncodeSettings { codec: opts.codec, fps, quality, preset, width: target.width, height: target.height };
    let mut look = serde_json::to_value(&capsule.look).map_err(|e| Error::msg(e.to_string()))?;
    look["msaa"] = target.msaa.into();
    let settings = Settings {
        width: target.width,
        height: target.height,
        pixel_ratio: f64::from(target.pixel_ratio),
        encode: &encode,
        meta: [&capsule.title, &capsule.kicker, &capsule.credits, &capsule.closing_line, &capsule.language],
        look,
        // drawn or not changes the pixels; a file or a track beside them does not
        subtitles: if capsule.subtitles.burn { format!("{:?}", capsule.subtitle_style()) } else { "None".to_owned() },
        dips: capsule.timing.dips,
    };
    let credits_scene = info
        .credits_scene
        .clone()
        .or_else(|| timeline.segments.iter().rev().find(|s| s.spec.id != CREDITS_ID).map(|s| s.spec.id.clone()));
    let chunk_dir = project.paths.chunks.join(opts.quality.name());
    std::fs::create_dir_all(&chunk_dir).map_err(|e| Error::msg(format!("{}: {e}", chunk_dir.display())))?;

    let selected = plan::select_segments(&timeline, &opts.only).map_err(Error::msg)?;
    let planned: Vec<Planned> = plan::plan_chunks(&timeline, fps, opts.chunk_frames)
        .into_iter()
        .filter(|c| selected.contains(&c.segment))
        .map(|chunk| {
            let scene_id = if chunk.segment == CREDITS_ID {
                credits_scene.clone().unwrap_or_else(|| chunk.segment.clone())
            } else {
                chunk.segment.clone()
            };
            let shot = resolved.fingerprints.get(&scene_id);
            let hidden = covered.contains(&chunk.segment);
            // a segment no scene draws shows the library's default (any module), unless a shot covers it
            let code = sources
                .scenes
                .get(&scene_id)
                .filter(|_| info.scenes.contains(&scene_id) && !hidden)
                .map_or_else(|| if shot.is_some() { "" } else { sources.fallback.as_str() }, String::as_str);
            let scene_hash = format!("{code}{}", shot.map_or("", String::as_str));
            let inputs = KeyInputs {
                global_hash: if hidden { &covered_hash } else { &global_hash },
                scene_hash: &scene_hash,
                settings: &settings,
                video_clock: !hidden && capsule.timing.clock == Clock::Video,
                whole_timeline: !hidden && sources.reads_timeline,
            };
            let key = plan::chunk_key(&timeline, &chunk, fps, credits_scene.as_deref(), &inputs);
            Planned { file: chunk_dir.join(format!("{key}.mp4")), chunk }
        })
        .collect();
    let missing: Vec<Planned> = planned.iter().filter(|p| !p.file.exists()).cloned().collect();
    let total_frames: usize = planned.iter().map(|p| p.chunk.len()).sum();
    let missing_frames: usize = missing.iter().map(|p| p.chunk.len()).sum();
    log::info(&format!(
        "{total_frames} images ({}×{}, {fps} i/s) · {}/{} morceaux en cache · {missing_frames} images à rendre",
        target.width,
        target.height,
        planned.len() - missing.len(),
        planned.len()
    ));

    if !missing.is_empty() {
        let job = Job {
            library,
            config,
            gpu,
            target,
            encode,
            capsule: capsule.clone(),
            timeline: timeline.clone(),
            styles,
            resolved,
            credits_source: info.credits_scene.clone(),
            covered,
        };
        render_chunks(&Arc::new(job), &missing, opts.workers, &renderer, cancel)?;
    }
    if cancel.is_cancelled() {
        return Err(Error::Aborted);
    }

    // concat + mux
    let list_file = project.paths.work.join(format!("concat-{}.txt", opts.quality.name()));
    let list: Vec<String> =
        planned.iter().map(|p| format!("file '{}'", p.file.to_string_lossy().replace('\'', "'\\''"))).collect();
    std::fs::write(&list_file, list.join("\n")).map_err(|e| Error::msg(format!("{}: {e}", list_file.display())))?;
    let chunks: Vec<Chunk> = planned.iter().map(|p| p.chunk.clone()).collect();
    let span = if project.paths.mix.is_file() { plan::audio_span(&timeline, &chunks, fps) } else { None };
    let audio = span.map(|s| AudioSlice { file: &project.paths.mix, offset: s.offset, duration: s.duration });
    let suffix = format!(
        "{}{}",
        if opts.quality == Quality::Draft { "_brouillon" } else { "" },
        if opts.only.is_empty() { String::new() } else { format!("_{}", opts.only.join("-")) }
    );
    let output = opts.output.clone().unwrap_or_else(|| {
        let ext = capsule.format.container.extension();
        project.paths.out.join(format!("{}{suffix}.{ext}", output_name(&capsule.title)))
    });
    if let Some(dir) = output.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| Error::msg(format!("{}: {e}", dir.display())))?;
    }
    // the subtitles of the part rendered, as a file beside the video and/or a track inside it
    let srt_file = output.with_extension("srt");
    let track_file = project.paths.work.join(format!("subtitles-{}.srt", opts.quality.name()));
    // a selection with holes has no single clock to time them on (nor sound)
    let contiguous = chunks.windows(2).all(|w| w[1].start == w[0].end);
    let subtitles = (capsule.subtitles.srt || capsule.subtitles.track) && contiguous;
    if (capsule.subtitles.srt || capsule.subtitles.track) && !contiguous {
        log::warn("sélection discontinue : pas de fichier ni de piste de sous-titres");
    }
    if subtitles {
        let fps = f64::from(fps);
        let from = chunks.first().map_or(0.0, |c| c.start as f64 / fps);
        let to = chunks.last().map_or(timeline.duration, |c| c.end as f64 / fps);
        let text = chronophone_overlay::subtitles::srt(&timeline, from, to);
        let file = if capsule.subtitles.srt { &srt_file } else { &track_file };
        std::fs::write(file, text).map_err(|e| Error::msg(format!("{}: {e}", file.display())))?;
    }
    let track = (subtitles && capsule.subtitles.track).then(|| encoder::SubtitleTrack {
        file: if capsule.subtitles.srt { &srt_file } else { &track_file },
        language: encoder::iso639_2(&capsule.language),
    });
    log::step(if track.is_some() { "assemblage, mixage audio et sous-titres" } else { "assemblage et mixage audio" });
    encoder::concat_and_mux(&list_file, audio.as_ref(), track.as_ref(), &output).map_err(Error::msg)?;
    if subtitles && capsule.subtitles.srt {
        log::info(&format!("sous-titres : {}", chronophone_core::js::path::text(&srt_file)));
    }
    if opts.only.is_empty() {
        prune_chunks(&chunk_dir, &planned.iter().map(|p| p.file.clone()).collect());
    }

    let probe = encoder::probe(&output).map_err(Error::msg)?;
    let seconds = started.elapsed().as_secs_f64();
    let output_text = chronophone_core::js::path::text(&output);
    log::ok(&format!(
        "{output_text}\n  {}×{} · {:.2} s (attendu {:.2} s) · {} · audio {} · {}",
        probe.width,
        probe.height,
        probe.duration,
        total_frames as f64 / f64::from(fps),
        format_bytes(probe.size as f64),
        if probe.has_audio { "oui".to_owned() } else { color::yellow("non") },
        format_duration(seconds)
    ));
    if audio.is_none() {
        log::warn("pas de mixage audio : lancez `chronophone music` pour ajouter voix et musique");
    }
    Ok(RenderSummary { output: output_text, frames: total_frames, rendered_frames: missing_frames, seconds, renderer })
}

/// Keeps the cache bounded: only the chunks of the latest full render are kept.
fn prune_chunks(dir: &Path, keep: &HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if !keep.contains(&e.path()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// What every worker needs, shared.
struct Job {
    library: Arc<chronophone_scenes::Library>,
    config: chronophone_scene_abi::Config,
    gpu: Arc<chronophone_gfx::Gpu>,
    target: chronophone_gfx::Target,
    encode: EncodeSettings,
    capsule: chronophone_core::capsule::Capsule,
    timeline: Timeline,
    styles: String,
    resolved: chronophone_overlay::media::Resolved,
    credits_source: Option<String>,
    /// Segments whose shot hides the 3-D picture.
    covered: Arc<HashSet<String>>,
}

/// State shared by the workers and the supervisor.
struct Shared {
    queue: Mutex<VecDeque<Planned>>,
    /// Frames encoded.
    done: AtomicU64,
    /// Stops every worker: Ctrl+C, or the first failure.
    stop: CancellationToken,
    failure: Mutex<Option<Error>>,
    /// Last progress of each worker (ms since the start), for the watchdog; what it was drawing.
    beats: Mutex<Vec<(u64, String)>>,
    t0: Instant,
}

impl Shared {
    fn fail(&self, e: Error) {
        let mut f = self.failure.lock().expect("failure lock");
        if f.is_none() {
            *f = Some(e);
        }
        self.stop.cancel();
    }

    fn beat(&self, worker: usize, what: String) {
        let ms = self.t0.elapsed().as_millis() as u64;
        self.beats.lock().expect("beats lock")[worker] = (ms, what);
    }
}

/// A message from a worker's drawing thread to its encoding thread.
enum Msg {
    Begin(Planned),
    Frame(usize, chronophone_gfx::Image),
    End,
}

/// Renders `chunks` into their cache files; the first failure (or a cancellation) stops every
/// worker.
fn render_chunks(
    job: &Arc<Job>,
    chunks: &[Planned],
    workers: Option<usize>,
    renderer: &str,
    cancel: &CancellationToken,
) -> Result<()> {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let workers = workers.unwrap_or_else(|| 8.min(cpus / 2)).clamp(1, chunks.len().max(1));
    let threads = (cpus / workers).max(1);
    let software = job.gpu.is_software();
    log::step(&format!(
        "rendu : {workers} worker(s) · {}",
        if software { color::yellow(&format!("{renderer} (CPU)")) } else { color::green(renderer) }
    ));
    if software {
        log::warn("rendu logiciel : lent. `chronophone doctor` explique comment activer le GPU.");
    }
    let total: u64 = chunks.iter().map(|c| c.chunk.len() as u64).sum();
    let shared = Arc::new(Shared {
        queue: Mutex::new(plan::schedule_order(chunks).into()),
        done: AtomicU64::new(0),
        stop: cancel.child_token(),
        failure: Mutex::new(None),
        beats: Mutex::new(vec![(0, String::new()); workers]),
        t0: Instant::now(),
    });
    let (finished_tx, finished_rx) = mpsc::channel::<()>();
    for w in 0..workers {
        let (job, shared, finished) = (Arc::clone(job), Arc::clone(&shared), finished_tx.clone());
        std::thread::Builder::new()
            .name(format!("render-{w}"))
            .spawn(move || {
                if let Err(e) = worker(w, &job, &shared, threads) {
                    shared.fail(e);
                }
                let _ = finished.send(());
            })
            .map_err(|e| Error::msg(format!("worker : {e}")))?;
    }
    drop(finished_tx);
    let progress = |done: u64, rate: Option<f64>| {
        let eta = rate.map(|r| (total - done) as f64 / r);
        log::progress(Progress { task: "render".into(), done, total, rate, eta, unit: Some("images".into()) });
    };
    let mut running = workers;
    while running > 0 {
        match finished_rx.recv_timeout(Duration::from_secs(1)) {
            Ok(()) => running -= 1,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let done = shared.done.load(Ordering::Relaxed);
                let elapsed = shared.t0.elapsed().as_secs_f64();
                // no rate before the first frame (building the scenes takes a moment)
                progress(done, (done > 0).then(|| done as f64 / elapsed.max(1e-3)));
                let now = shared.t0.elapsed().as_millis() as u64;
                let stuck = shared
                    .beats
                    .lock()
                    .expect("beats lock")
                    .iter()
                    .find(|(ms, what)| !what.is_empty() && now.saturating_sub(*ms) > WATCHDOG.as_millis() as u64)
                    .map(|(_, what)| what.clone());
                if let Some(what) = stuck {
                    // a scene in an endless loop cannot be interrupted: the process ends with the
                    // error, its finished chunks stay cached
                    shared.fail(Error::msg(format!(
                        "aucune image depuis {} s ({what}) : une scène boucle-t-elle ?",
                        WATCHDOG.as_secs()
                    )));
                    break;
                }
            }
        }
    }
    let failure = shared.failure.lock().expect("failure lock").take();
    if cancel.is_cancelled() {
        return Err(Error::Aborted);
    }
    if let Some(e) = failure {
        return Err(e);
    }
    let elapsed = shared.t0.elapsed().as_secs_f64();
    progress(total, Some(total as f64 / elapsed.max(1e-3)));
    log::ok(&format!(
        "{total} images rendues en {} ({:.1} i/s)",
        format_duration(elapsed),
        total as f64 / elapsed.max(1e-3)
    ));
    Ok(())
}

/// What a shot that covers the frame is painted over.
fn black(target: &chronophone_gfx::Target) -> chronophone_gfx::Image {
    let (width, height) = (target.width, target.height);
    let data = [0, 0, 0, 255].repeat(width as usize * height as usize);
    chronophone_gfx::Image { width, height, data }
}

/// One worker: a drawing thread (this one) and an encoding thread.
fn worker(index: usize, job: &Arc<Job>, shared: &Arc<Shared>, threads: usize) -> Result<()> {
    // the scenes, built when a chunk first needs them (none when shots cover the whole selection)
    let mut stage: Option<Stage> = None;
    let (tx, rx) = mpsc::sync_channel::<Msg>(2);
    let encoding = {
        let (job, shared) = (Arc::clone(job), Arc::clone(shared));
        std::thread::Builder::new()
            .name(format!("encode-{index}"))
            .spawn(move || encode(&job, &shared, threads, &rx, index == 0))
            .map_err(|e| Error::msg(format!("worker : {e}")))?
    };
    let fps = f64::from(job.encode.fps);
    let drawn = (|| -> Result<()> {
        loop {
            if shared.stop.is_cancelled() {
                return Ok(());
            }
            let next = shared.queue.lock().expect("queue lock").pop_front();
            let Some(p) = next else { return Ok(()) };
            let (segment, range) = (p.chunk.segment.clone(), p.chunk.start..p.chunk.end);
            let covered = job.covered.contains(&segment);
            if stage.is_none() && !covered {
                shared.beat(index, "construction des scènes".into());
                stage = Some(Stage::new(Arc::clone(&job.library), &job.config, Arc::clone(&job.gpu), job.target)?);
            }
            if tx.send(Msg::Begin(p)).is_err() {
                return Ok(());
            }
            for i in range {
                if shared.stop.is_cancelled() {
                    return Ok(());
                }
                let t = i as f64 / fps;
                shared.beat(index, format!("segment « {segment} », t={}", js_number(t)));
                let image = match &mut stage {
                    Some(stage) if !covered => stage.render(t).map_err(|e| Error::msg(format!("[{segment}] {e}")))?,
                    _ => black(&job.target),
                };
                if tx.send(Msg::Frame(i, image)).is_err() {
                    return Ok(());
                }
            }
            if tx.send(Msg::End).is_err() {
                return Ok(());
            }
        }
    })();
    drop(tx);
    shared.beat(index, String::new());
    let encoded = encoding.join().map_err(|_| Error::msg("l'encodage a paniqué"))?;
    drawn.and(encoded)
}

/// The encoding thread: paints the 2-D layer over each frame and feeds the chunk's ffmpeg; a chunk
/// becomes its cache file only once complete.
fn encode(job: &Job, shared: &Shared, threads: usize, rx: &mpsc::Receiver<Msg>, warn: bool) -> Result<()> {
    let mut ui = chronophone_overlay::Ui::with_media(
        &job.capsule,
        &job.timeline,
        &job.styles,
        &job.resolved,
        job.credits_source.clone(),
        Some(job.target.pixel_ratio),
        // the first worker speaks for all (unsupported rules of styles.css…)
        &mut |w| {
            if warn {
                log::warn(w);
            }
        },
    );
    if ui.size() != (job.target.width, job.target.height) {
        let (w, h) = ui.size();
        return Err(Error::msg(format!(
            "image 3-D de {}×{}, calque 2-D de {w}×{h}",
            job.target.width, job.target.height
        )));
    }
    let fps = f64::from(job.encode.fps);
    let vaapi = chronophone_core::env::var("VAAPI_DEVICE").unwrap_or_else(|| "/dev/dri/renderD128".into());
    let mut current: Option<(Planned, PathBuf, FrameEncoder)> = None;
    let abandon = |current: &mut Option<(Planned, PathBuf, FrameEncoder)>| {
        if let Some((_, tmp, enc)) = current.take() {
            enc.abort();
            let _ = std::fs::remove_file(tmp);
        }
    };
    for msg in rx {
        // a complete chunk is still finished when the others stop
        if shared.stop.is_cancelled() && !matches!(msg, Msg::End) {
            break;
        }
        let step = (|| -> Result<()> {
            match msg {
                Msg::Begin(p) => {
                    let tmp = PathBuf::from(format!("{}.part.mp4", p.file.to_string_lossy()));
                    let enc = FrameEncoder::spawn(&encoder::encoder_args(&job.encode, threads, &vaapi, &tmp))
                        .map_err(Error::msg)?;
                    current = Some((p, tmp, enc));
                }
                Msg::Frame(i, mut image) => {
                    let Some((_, _, enc)) = current.as_mut() else { return Ok(()) };
                    ui.paint_rgba(i as f64 / fps, &mut image.data);
                    enc.write(&image.data).map_err(Error::msg)?;
                    shared.done.fetch_add(1, Ordering::Relaxed);
                }
                Msg::End => {
                    let Some((p, tmp, enc)) = current.take() else { return Ok(()) };
                    enc.finish().map_err(Error::msg)?;
                    std::fs::rename(&tmp, &p.file).map_err(|e| Error::msg(format!("{}: {e}", p.file.display())))?;
                }
            }
            Ok(())
        })();
        if let Err(e) = step {
            abandon(&mut current);
            return Err(e);
        }
    }
    // stopped (Ctrl+C, another worker's failure): the unfinished chunk is not kept
    abandon(&mut current);
    Ok(())
}
