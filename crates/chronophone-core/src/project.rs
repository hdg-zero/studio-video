//! A project is a folder holding `capsule.json` and `scenes/`.
//!
//! Generated files live in `.studio/` (disposable cache) and `out/` (deliverables); generated
//! voice clips live in `voice/` because they cost API calls to recreate.

use crate::capsule::{Capsule, parse_capsule};
use crate::error::{Error, Result};
use crate::js::path as jspath;
use crate::timeline::Timeline;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Every path of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPaths {
    /// Project folder.
    pub root: PathBuf,
    /// `capsule.json`.
    pub capsule: PathBuf,
    /// `scenes/`.
    pub scenes: PathBuf,
    /// `scenes/index.ts` of TypeScript projects (`scenes/lib.rs` for Rust ones).
    pub scene_entry: PathBuf,
    /// Pictures and clips used by ready-made shots.
    pub media: PathBuf,
    /// Frames extracted from the clips (cache).
    pub frames: PathBuf,
    /// Optional theme overrides.
    pub styles: PathBuf,
    /// `voice/`.
    pub voice: PathBuf,
    /// `voice/manifest.json`.
    pub voice_manifest: PathBuf,
    /// `.studio/`.
    pub work: PathBuf,
    /// `.studio/timeline.json`.
    pub timeline: PathBuf,
    /// `.studio/audio/`.
    pub audio: PathBuf,
    /// `.studio/audio/mix_norm.wav`.
    pub mix: PathBuf,
    /// What the mix was made from.
    pub mix_info: PathBuf,
    /// `.studio/bundle/`.
    pub bundle: PathBuf,
    /// `.studio/chunks/`.
    pub chunks: PathBuf,
    /// `.studio/stills/`.
    pub stills: PathBuf,
    /// `out/`.
    pub out: PathBuf,
}

impl ProjectPaths {
    /// The layout of the project in `root`.
    pub fn new(root: &Path) -> Self {
        let work = root.join(".studio");
        let audio = work.join("audio");
        Self {
            root: root.to_path_buf(),
            capsule: root.join("capsule.json"),
            scenes: root.join("scenes"),
            scene_entry: if root.join("scenes").join("lib.rs").is_file() {
                root.join("scenes").join("lib.rs")
            } else {
                root.join("scenes").join("index.ts")
            },
            media: root.join("media"),
            frames: work.join("frames"),
            styles: root.join("styles.css"),
            voice: root.join("voice"),
            voice_manifest: root.join("voice").join("manifest.json"),
            timeline: work.join("timeline.json"),
            mix: audio.join("mix_norm.wav"),
            mix_info: audio.join("mix.json"),
            bundle: work.join("bundle"),
            chunks: work.join("chunks"),
            stills: work.join("stills"),
            out: root.join("out"),
            audio,
            work,
        }
    }
}

/// A loaded project.
#[derive(Debug, Clone)]
pub struct Project {
    /// Folder name.
    pub name: String,
    /// Paths.
    pub paths: ProjectPaths,
    /// Validated capsule.
    pub capsule: Capsule,
}

/// Resolves a project from a path or a bare name: a bare name is looked up in
/// `$CHRONOPHONE_PROJECTS`, then `./projects/`.
pub fn resolve_project_dir(reference: &str) -> Result<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let mut candidates = vec![jspath::resolve(&cwd, Path::new(reference))];
    if !reference.contains('/') {
        if let Some(p) = crate::env::var_os("PROJECTS") {
            candidates.push(jspath::resolve(&jspath::resolve(&cwd, Path::new(&p)), Path::new(reference)));
        }
        candidates.push(jspath::resolve(&cwd, &Path::new("projects").join(reference)));
    }
    candidates.iter().find(|c| c.join("capsule.json").exists()).cloned().ok_or_else(|| {
        let looked = candidates.iter().map(|c| jspath::text(c)).collect::<Vec<_>>().join(", ");
        Error::msg(format!("no capsule.json found for \"{reference}\" (looked in {looked})"))
    })
}

/// Loads and validates a project.
pub fn load_project(reference: &str) -> Result<Project> {
    let root = resolve_project_dir(reference)?;
    let paths = ProjectPaths::new(&root);
    let raw = read_json(&paths.capsule)?;
    let capsule = parse_capsule(&raw, &jspath::text(&paths.capsule))?;
    Ok(Project { name: jspath::basename(&root), paths, capsule })
}

/// Reads a JSON file: `cannot read <file>: <cause>` on failure.
pub fn read_json(file: &Path) -> Result<serde_json::Value> {
    let text =
        std::fs::read_to_string(file).map_err(|e| Error::msg(format!("cannot read {}: {e}", jspath::text(file))))?;
    serde_json::from_str(&text).map_err(|e| Error::msg(format!("cannot read {}: {e}", jspath::text(file))))
}

/// Loads the timeline written by `chronophone timeline`.
pub fn load_timeline(project: &Project) -> Result<Timeline> {
    if !project.paths.timeline.exists() {
        return Err(Error::msg(format!("no timeline yet for {0}: run `chronophone timeline {0}` first", project.name)));
    }
    let v = read_json(&project.paths.timeline)?;
    serde_json::from_value(v).map_err(|e| Error::msg(format!("{}: {e}", jspath::text(&project.paths.timeline))))
}

/// File-name friendly version of the title, e.g. "Le panoptique" → "Le_panoptique".
///
/// NFKD, combining marks U+0300–U+036F dropped, runs of characters outside `[A-Za-z0-9_-]`
/// replaced by `_`, leading and trailing `_` trimmed; `capsule` when nothing is left.
pub fn output_name(title: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    for c in title.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('_');
            in_run = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() { "capsule".to_owned() } else { trimmed.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::output_name;

    #[test]
    fn output_names_like_the_typescript_studio() {
        assert_eq!(output_name("Le panoptique"), "Le_panoptique");
        assert_eq!(output_name("Été : l'œuvre — n°2 ?"), "Ete_l_uvre_n_2");
        assert_eq!(output_name("¿¡!"), "capsule");
        assert_eq!(output_name("Tout est code"), "Tout_est_code");
        assert_eq!(output_name("a__b"), "a__b");
        assert_eq!(output_name("x_ y"), "x__y");
    }
}
