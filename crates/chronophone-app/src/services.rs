//! The services behind the window: the job queue, the watcher of the projects folder, and the
//! Tokio runtime the background work runs on. Their events reach the interface through a channel
//! read at each frame, and wake the window when it sleeps.

use chronophone_protocol::{JobInfo, LogLine, ServerEvent};
use chronophone_studio::jobs::{Emit, JobQueue, Resolve};
use chronophone_studio::watch::{Watch, project_of, watch_tree};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// What happened in the background.
#[derive(Debug, Clone)]
pub enum Event {
    /// A job changed.
    Job(Box<JobInfo>),
    /// A log line.
    Log(LogLine),
    /// Files of a project changed.
    Project(String),
}

/// Wakes the window from any thread, once it exists.
#[derive(Clone, Default)]
pub struct Waker(Arc<OnceLock<egui::Context>>);

impl Waker {
    /// Sets the window's context.
    pub fn set(&self, ctx: &egui::Context) {
        let _ = self.0.set(ctx.clone());
    }

    /// Asks for a new frame.
    pub fn wake(&self) {
        if let Some(ctx) = self.0.get() {
            ctx.request_repaint();
        }
    }

    /// Asks for a new frame in `delay`.
    pub fn wake_after(&self, delay: Duration) {
        if let Some(ctx) = self.0.get() {
            ctx.request_repaint_after(delay);
        }
    }
}

/// The folder of project `name` inside `root`, refusing anything that is not a plain name.
pub fn project_dir(root: &Path, name: &str) -> Result<PathBuf, String> {
    if !chronophone_core::scaffold::is_project_name(name) {
        return Err(format!("nom de projet invalide : {name}"));
    }
    let dir = root.join(name);
    if !dir.join("capsule.json").is_file() {
        return Err(format!("projet introuvable : {name}"));
    }
    Ok(dir)
}

/// The services of one window.
pub struct Services {
    /// The projects folder.
    pub root: PathBuf,
    /// Runs the steps, one at a time.
    pub jobs: JobQueue,
    /// The runtime of the background work.
    pub runtime: tokio::runtime::Handle,
    /// Wakes the window.
    pub waker: Waker,
    events: Mutex<mpsc::Receiver<Event>>,
    _watch: Option<Watch>,
}

impl Services {
    /// Starts the services on `runtime` (whose context must be entered: the job queue and the
    /// watcher spawn on it).
    pub fn start(root: PathBuf, runtime: tokio::runtime::Handle) -> Self {
        let (tx, rx) = mpsc::channel();
        let waker = Waker::default();
        let (sender, wake) = (Mutex::new(tx.clone()), waker.clone());
        let emit: Emit = Arc::new(move |e: ServerEvent| {
            let event = match e {
                ServerEvent::Job { job } => Event::Job(Box::new(job)),
                ServerEvent::Log(line) => Event::Log(line),
                ServerEvent::Project { name } => Event::Project(name),
                ServerEvent::Hello { .. } => return,
            };
            let _ = sender.lock().expect("event sender").send(event);
            wake.wake();
        });
        let resolve_root = root.clone();
        let resolve: Resolve = Arc::new(move |name: &str| project_dir(&resolve_root, name));
        let jobs = JobQueue::new(emit, resolve);
        let (sender, wake) = (Mutex::new(tx), waker.clone());
        let watch = watch_tree(&root, Duration::from_millis(400), project_of, move |name| {
            let _ = sender.lock().expect("event sender").send(Event::Project(name));
            wake.wake();
        });
        Self { root, jobs, runtime, waker, events: Mutex::new(rx), _watch: watch }
    }

    /// The events since the last call.
    pub fn drain(&self) -> Vec<Event> {
        self.events.lock().expect("events").try_iter().collect()
    }

    /// Runs `work` on a blocking thread, then hands its result to `done` on that thread and
    /// wakes the window.
    pub fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(T) + Send + 'static,
    ) {
        let waker = self.waker.clone();
        self.runtime.spawn_blocking(move || {
            done(work());
            waker.wake();
        });
    }
}

/// A value computed in the background, read by the interface.
pub struct Slot<T>(Arc<Mutex<Option<T>>>);

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(None)))
    }
}

impl<T> Slot<T> {
    /// Stores a value.
    pub fn put(&self, value: T) {
        *self.0.lock().expect("slot") = Some(value);
    }

    /// Takes the value, if one came.
    pub fn take(&self) -> Option<T> {
        self.0.lock().expect("slot").take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_names_stay_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("demo")).unwrap();
        std::fs::write(dir.path().join("demo/capsule.json"), "{}").unwrap();
        assert!(project_dir(dir.path(), "demo").is_ok());
        assert!(project_dir(dir.path(), "../demo").is_err());
        assert!(project_dir(dir.path(), ".studio").is_err());
        assert!(project_dir(dir.path(), "absent").is_err());
    }
}
