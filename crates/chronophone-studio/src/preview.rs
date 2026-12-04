//! Live preview (ADR 0020): a frame on request, drawn by the same scenes and 2-D layer as a render.
//! The scenes are rebuilt when their sources change, and the timeline and the 2-D layer when
//! `capsule.json`, `styles.css`, the voice clips or `media/` change; each reload publishes a new
//! [`Status`], after which the front-end asks again for the time it shows.
//!
//! The timeline comes from the capsule and the clips on the fly (durations estimated where a clip
//! is missing), so an edited sentence shows up without running `chronophone timeline`; a missing
//! picture leaves its shot out instead of breaking the preview (`core/preview.ts`).
//!
//! The web UI encodes the frames as JPEG over a WebSocket (`chronophone-server`); the desktop
//! application draws them as they are.

use crate::watch::{Watch, watch_tree};
use chronophone_core::log;
use chronophone_core::project::{Project, load_project};
use chronophone_gfx::Image;
use chronophone_render::stage::{self, Stage};
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

/// Quiet time before a change of the sources reloads the preview.
const DEBOUNCE: Duration = Duration::from_millis(150);

/// The adapter shared by every preview of the process.
fn shared_gpu() -> Result<Arc<chronophone_gfx::Gpu>, String> {
    static GPU: OnceLock<Result<Arc<chronophone_gfx::Gpu>, String>> = OnceLock::new();
    GPU.get_or_init(|| chronophone_gfx::Gpu::new(chronophone_gfx::GpuChoice::Auto).map_err(|e| e.to_string())).clone()
}

/// The state of a preview, published after each (re)load.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Frames can be asked for.
    Ready {
        /// Seconds.
        duration: f64,
        /// The adapter that draws them.
        gpu: String,
    },
    /// The last load failed; the last valid preview, if any, still answers.
    Error(String),
}

/// Receives one frame.
pub type Reply = Box<dyn FnOnce(Result<Image, String>) + Send>;

enum Cmd {
    Frame(f64, Reply),
    Refresh { rebuild: bool },
}

/// What draws the frames, rebuilt on every reload.
struct Live {
    stage: Stage,
    ui: chronophone_overlay::Ui,
    duration: f64,
}

/// The last status, and the front-ends that want the next ones.
#[derive(Clone)]
struct Hub {
    last: Arc<Mutex<Option<Status>>>,
    tx: broadcast::Sender<Status>,
}

impl Hub {
    fn set(&self, status: Status) {
        *self.last.lock().expect("preview status") = Some(status.clone());
        let _ = self.tx.send(status);
    }
}

/// The drawing thread of one preview: it owns the GPU objects, which stay on one thread.
struct Painter {
    name: String,
    dir: PathBuf,
    library: Option<Arc<chronophone_scenes::Library>>,
    live: Option<Live>,
    hub: Hub,
}

impl Painter {
    fn run(mut self, rx: &std_mpsc::Receiver<Cmd>) {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                Cmd::Refresh { mut rebuild } => {
                    // a burst of changes is one reload
                    let mut frames = Vec::new();
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Refresh { rebuild: r } => rebuild |= r,
                            Cmd::Frame(t, reply) => frames.push((t, reply)),
                        }
                    }
                    self.refresh(rebuild);
                    for (t, reply) in frames {
                        reply(self.frame(t));
                    }
                }
                Cmd::Frame(t, reply) => reply(self.frame(t)),
            }
        }
    }

    fn refresh(&mut self, rebuild: bool) {
        match self.load(rebuild) {
            Ok(status) => self.hub.set(status),
            Err(e) => {
                // keep showing the last valid preview; the front-end shows the error
                log::warn(&format!("aperçu {} : {e}", self.name));
                self.hub.set(Status::Error(e));
            }
        }
    }

    fn load(&mut self, rebuild: bool) -> Result<Status, String> {
        let project = load_project(&chronophone_core::js::path::text(&self.dir)).map_err(|e| e.to_string())?;
        let timeline = chronophone_core::steps::compute_timeline(&project).map_err(|e| e.to_string())?.timeline;
        let library = match &self.library {
            Some(l) if !rebuild => Arc::clone(l),
            _ => {
                let built = stage::build_scenes(&project).map_err(|e| e.to_string())?;
                let l = chronophone_scenes::Library::open(&built.library).map_err(|e| e.to_string())?;
                self.library = Some(Arc::clone(&l));
                l
            }
        };
        let gpu = shared_gpu()?;
        let (scale, ..) = chronophone_render::Quality::Draft.preset();
        let target = stage::target(&project, &gpu, scale);
        let mut stage = Stage::new(library, &stage::config(&project, &timeline), Arc::clone(&gpu), target)
            .map_err(|e| e.to_string())?;
        let name = self.name.clone();
        stage.info().warnings.iter().for_each(|w| log::warn(&format!("aperçu {name} : {w}")));
        let ui = ui_layer(&project, &timeline, stage.info().credits_scene.clone(), target.pixel_ratio)?;
        // a preview is not encoded: the frame takes the 2-D layer's size even when the format,
        // scaled to 720p, has an odd width (a render rounds it to an even size for the encoder)
        let (w, h) = ui.size();
        stage.resize(w, h);
        log::debug(&format!("aperçu {name} : rechargé"));
        let duration = timeline.duration;
        self.live = Some(Live { stage, ui, duration });
        Ok(Status::Ready { duration, gpu: gpu.describe() })
    }

    fn frame(&mut self, t: f64) -> Result<Image, String> {
        let live = self.live.as_mut().ok_or("aperçu indisponible")?;
        let t = t.clamp(0.0, live.duration);
        let mut image = live.stage.render(t).map_err(|e| e.to_string())?;
        live.ui.paint_rgba(t, &mut image.data);
        Ok(image)
    }
}

/// The 2-D layer at the preview's pixel ratio; shots whose file is missing are left out.
fn ui_layer(
    project: &Project,
    timeline: &chronophone_core::timeline::Timeline,
    credits: Option<String>,
    pixel_ratio: f32,
) -> Result<chronophone_overlay::Ui, String> {
    let paths = &project.paths;
    let resolved = chronophone_overlay::media::resolve(&project.capsule, &paths.media, &paths.frames, false)?;
    let name = &project.name;
    resolved.problems.iter().for_each(|p| log::warn(&format!("aperçu {name} : {p}")));
    let styles = stage::project_styles(project).map_err(|e| e.to_string())?;
    Ok(chronophone_overlay::Ui::with_media(
        &project.capsule,
        timeline,
        &styles,
        &resolved,
        credits,
        Some(pixel_ratio),
        &mut |w| log::warn(&format!("aperçu {name} : {w}")),
    ))
}

/// What a change of `rel` (relative to the project) asks of the preview.
fn reload_kind(rel: &str, voice_manifest: &str) -> Option<String> {
    let scenes = rel.strip_prefix("scenes/");
    if scenes.is_some_and(|s| {
        let path = Path::new(s);
        path.extension().is_some_and(|e| e == "rs") || path.file_name().is_some_and(|n| n == "Cargo.toml")
    }) {
        return Some("rebuild".into());
    }
    let media = rel.strip_prefix("media/").is_some_and(|m| !m.ends_with(".part"));
    (rel == "capsule.json" || rel == "styles.css" || rel == voice_manifest || media).then(|| "refresh".into())
}

/// One project's live preview.
pub struct Preview {
    name: String,
    title: String,
    tx: Mutex<std_mpsc::Sender<Cmd>>,
    hub: Hub,
    _watch: Option<Watch>,
}

impl Preview {
    /// Starts the preview of `project`: the scenes build in the background, and [`Status`]
    /// tells when it is done. Called within a Tokio runtime (file watching runs on it).
    pub fn open(project: &Project) -> Arc<Self> {
        let (tx, rx) = std_mpsc::channel::<Cmd>();
        let hub = Hub { last: Arc::new(Mutex::new(None)), tx: broadcast::channel(16).0 };
        let (name, dir, painter_hub) = (project.name.clone(), project.paths.root.clone(), hub.clone());
        // the GPU objects are made and stay on the drawing thread
        let spawned = std::thread::Builder::new().name(format!("preview-{}", project.name)).spawn(move || {
            Painter { name, dir, library: None, live: None, hub: painter_hub }.run(&rx);
        });
        if let Err(e) = spawned {
            hub.set(Status::Error(e.to_string()));
        }
        let _ = tx.send(Cmd::Refresh { rebuild: true });
        let manifest = project
            .paths
            .voice_manifest
            .strip_prefix(&project.paths.root)
            .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
            .unwrap_or_default();
        let sender = Mutex::new(tx.clone());
        let watch = watch_tree(
            &project.paths.root,
            DEBOUNCE,
            move |rel| reload_kind(rel, &manifest),
            move |kind| {
                let _ = sender.lock().expect("preview sender").send(Cmd::Refresh { rebuild: kind == "rebuild" });
            },
        );
        if watch.is_none() {
            log::warn(&format!("aperçu {} : surveillance des fichiers indisponible", project.name));
        }
        Arc::new(Self {
            name: project.name.clone(),
            title: project.capsule.title.clone(),
            tx: Mutex::new(tx),
            hub,
            _watch: watch,
        })
    }

    /// The project.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The capsule's title when the preview opened.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The last status, if the first load is done.
    pub fn status(&self) -> Option<Status> {
        self.hub.last.lock().expect("preview status").clone()
    }

    /// The statuses to come.
    pub fn subscribe(&self) -> broadcast::Receiver<Status> {
        self.hub.tx.subscribe()
    }

    /// Asks for the frame at `t` (clamped to the capsule); `reply` is called on the drawing
    /// thread. Requests are drawn in order: a front-end that follows a moving clock keeps one in
    /// flight and asks for the latest time when it is answered.
    pub fn request(&self, t: f64, reply: Reply) {
        if let Err(std_mpsc::SendError(Cmd::Frame(_, reply))) =
            self.tx.lock().expect("preview sender").send(Cmd::Frame(t, reply))
        {
            reply(Err("aperçu arrêté".to_owned()));
        }
    }

    /// The frame at `t`.
    pub async fn frame(&self, t: f64) -> Result<Image, String> {
        let (tx, rx) = oneshot::channel();
        self.request(
            t,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        rx.await.map_err(|_| "aperçu arrêté".to_owned())?
    }

    /// Reloads now (the watcher does it on its own; this is for a front-end that knows better).
    pub fn reload(&self, rebuild: bool) {
        let _ = self.tx.lock().expect("preview sender").send(Cmd::Refresh { rebuild });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reloads_the_preview() {
        let m = "voice/manifest.json";
        assert_eq!(reload_kind("scenes/intro.rs", m).as_deref(), Some("rebuild"));
        assert_eq!(reload_kind("scenes/Cargo.toml", m).as_deref(), Some("rebuild"));
        assert_eq!(reload_kind("capsule.json", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("voice/manifest.json", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("media/photo.png", m).as_deref(), Some("refresh"));
        assert_eq!(reload_kind("media/.photo.png.part", m), None);
        assert_eq!(reload_kind("voice/intro.pcm", m), None);
        assert_eq!(reload_kind(".studio/timeline.json", m), None);
    }
}
