//! File watching with a debounce: the UI learns when a project's files change, including changes
//! made outside it (an editor, the CLI, an agent), and a preview when its sources change
//! (`ui/watch.ts`, the watchers of `core/preview.ts`).

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// A running watcher; dropping it stops it.
pub struct Watch {
    _watcher: RecommendedWatcher,
    task: tokio::task::AbortHandle,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Watches `root` recursively. Each changed path, relative to `root` with `/` separators, is
/// mapped by `key` to a key (or ignored when `None`); `fire` is called with a key once no change
/// of that key came for `delay`. `None` when the system cannot watch `root`.
pub fn watch_tree(
    root: &Path,
    delay: Duration,
    key: impl Fn(&str) -> Option<String> + Send + 'static,
    fire: impl Fn(String) + Send + 'static,
) -> Option<Watch> {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let base: PathBuf = root.to_path_buf();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        for p in &event.paths {
            let Ok(rel) = p.strip_prefix(&base) else { continue };
            let rel = rel.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
            if let Some(k) = key(&rel) {
                let _ = tx.send(k);
            }
        }
    })
    .ok()?;
    watcher.watch(root, RecursiveMode::Recursive).ok()?;
    let task = tokio::spawn(async move {
        let mut due: HashMap<String, Instant> = HashMap::new();
        loop {
            let next = due.values().min().copied();
            tokio::select! {
                k = rx.recv() => match k {
                    Some(k) => { due.insert(k, Instant::now() + delay); }
                    None => return,
                },
                () = async { tokio::time::sleep_until(next.unwrap_or_else(Instant::now)).await }, if next.is_some() => {
                    let now = Instant::now();
                    let ready: Vec<String> = due.iter().filter(|(_, t)| **t <= now).map(|(k, _)| k.clone()).collect();
                    for k in ready {
                        due.remove(&k);
                        fire(k);
                    }
                }
            }
        }
    });
    Some(Watch { _watcher: watcher, task: task.abort_handle() })
}

/// Files of a projects folder that change constantly or are not the project's: render chunks,
/// preview bundles, built scene libraries, partial files.
pub fn ignored(rel: &str) -> bool {
    let dirs = rel.split('/').collect::<Vec<_>>();
    let work = dirs.windows(2).any(|w| w[0] == ".studio" && matches!(w[1], "chunks" | "bundle" | "preview" | "scenes"));
    work || dirs.contains(&"node_modules")
        || rel.ends_with(".tmp")
        || rel.ends_with(".part.mp4")
        || rel.ends_with(".part")
}

/// The project a changed path of the projects folder belongs to.
pub fn project_of(rel: &str) -> Option<String> {
    if ignored(rel) {
        return None;
    }
    rel.split('/').next().filter(|n| !n.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_name_their_project() {
        assert_eq!(project_of("demo/capsule.json").as_deref(), Some("demo"));
        assert_eq!(project_of("demo/.studio/chunks/final/a.mp4"), None);
        assert_eq!(project_of("demo/.studio/scenes/1234.so"), None);
        assert_eq!(project_of("demo/out/Titre.part.mp4"), None);
        assert_eq!(project_of("demo/media/.photo.png.part"), None);
        assert_eq!(project_of("demo/.studio/timeline.json").as_deref(), Some("demo"));
    }

    #[tokio::test]
    async fn bursts_fire_once() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _w = watch_tree(dir.path(), Duration::from_millis(100), project_of, move |k| {
            let _ = tx.send(k);
        })
        .expect("watching works here");
        std::fs::create_dir(dir.path().join("p")).unwrap();
        for i in 0..5 {
            std::fs::write(dir.path().join("p").join(format!("f{i}")), "x").unwrap();
        }
        let first = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap();
        assert_eq!(first.as_deref(), Some("p"));
        assert!(tokio::time::timeout(Duration::from_millis(400), rx.recv()).await.is_err(), "one event");
    }
}
