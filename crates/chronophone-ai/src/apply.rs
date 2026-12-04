//! Applies a validated plan to the project's files, and undoes it (`ai/apply.ts`). The plan is
//! checked again first (the capsule may have changed since the assistant answered), then every
//! file is written. What the files held before is saved in `.studio/assistant/undo/` first, so
//! the change can be undone from the same card, even after `chronophone ui` was restarted.

use crate::check::{ProposalState, verify};
use chronophone_core::log;
use chronophone_core::project::Project;
use chronophone_core::util::write_file_atomic;
use chronophone_protocol::assistant::PlanToApply;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Snapshots kept.
const KEEP: usize = 30;

/// A plan applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Key to undo this change.
    pub undo: String,
    /// Files written, relative to the project.
    pub files: Vec<String>,
}

/// Why a plan was not applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// The plan no longer passes the checks (409).
    Rejected(String),
    /// Anything else (500).
    Failed(String),
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(m) | Self::Failed(m) => f.write_str(m),
        }
    }
}

fn undo_dir(project: &Project) -> PathBuf {
    project.paths.work.join("assistant").join("undo")
}

fn undo_file(project: &Project, key: &str) -> Result<PathBuf, String> {
    if key.len() != 36 || !key.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase() || c == '-') {
        return Err("clé d’annulation invalide".to_owned());
    }
    Ok(undo_dir(project).join(format!("{key}.json")))
}

fn relative(project: &Project, file: &Path) -> String {
    file.strip_prefix(&project.paths.root).map_or_else(|_| file.display().to_string(), |r| r.display().to_string())
}

fn rejected(errors: &[String]) -> ApplyError {
    ApplyError::Rejected(format!(
        "la proposition ne passe plus les vérifications :\n{}",
        errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n")
    ))
}

/// Writes a checked plan to the project.
pub fn apply_plan(project: &Project, plan: &PlanToApply) -> Result<Applied, ApplyError> {
    let mut state = ProposalState {
        edits: plan.edits.clone(),
        pending: Vec::new(),
        scenes: plan.scenes.iter().map(|s| (s.id.clone(), s.code.clone())).collect(),
    };
    let checked = verify(project, &mut state).map_err(ApplyError::Failed)?;
    // a checked plan applies as is; anything adjusted or left out now means the project changed meanwhile
    let changed = !checked.plan.warnings.is_empty()
        || checked.plan.edits.len() != plan.edits.len()
        || checked.plan.scenes.len() != plan.scenes.len();
    if !checked.errors.is_empty() {
        return Err(rejected(&checked.errors));
    }
    if changed {
        let mut why = checked.plan.warnings.clone();
        why.push("le projet a changé depuis la proposition".to_owned());
        return Err(rejected(&why));
    }

    let failed = |e: std::io::Error, p: &Path| ApplyError::Failed(format!("{}: {e}", p.display()));
    let mut before = Map::new();
    for file in checked.writes.keys() {
        let content = match std::fs::read_to_string(file) {
            Ok(s) => Value::String(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(e) => return Err(failed(e, file)),
        };
        before.insert(relative(project, file), content);
    }
    let undo = uuid::Uuid::new_v4().to_string();
    // saved before anything is written: an interrupted application can still be undone
    let dir = undo_dir(project);
    std::fs::create_dir_all(&dir).map_err(|e| failed(e, &dir))?;
    let snapshot = undo_file(project, &undo).map_err(ApplyError::Failed)?;
    write_file_atomic(&snapshot, chronophone_core::json::stringify(&Value::Object(before)))
        .map_err(|e| failed(e, &snapshot))?;
    prune(project);
    // scenes and their registration before the capsule: a reload never sees a capsule without its scenes
    let mut ordered: Vec<(&PathBuf, &String)> = checked.writes.iter().collect();
    ordered.sort_by_key(|(f, _)| **f == project.paths.capsule);
    for (file, content) in ordered {
        write_file_atomic(file, content).map_err(|e| failed(e, file))?;
    }
    let files: Vec<String> = checked.writes.keys().map(|f| relative(project, f)).collect();
    log::ok(&format!("assistant : {} modifié{}", files.join(", "), if files.len() > 1 { "s" } else { "" }));
    Ok(Applied { undo, files })
}

/// Puts back the files as they were before [`apply_plan`] (files it created are removed).
pub fn undo_plan(project: &Project, key: &str) -> Result<Vec<String>, String> {
    let file = undo_file(project, key)?;
    let text = std::fs::read_to_string(&file).map_err(|_| "rien à annuler (déjà annulé, ou trop ancien)".to_owned())?;
    let before: Map<String, Value> = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    for (rel, content) in &before {
        let target = chronophone_core::js::path::resolve(&project.paths.root, Path::new(rel));
        if !target.starts_with(&project.paths.root) || target == project.paths.root {
            continue;
        }
        match content {
            Value::String(s) => write_file_atomic(&target, s).map_err(|e| format!("{}: {e}", target.display()))?,
            _ => match std::fs::remove_file(&target) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", target.display())),
            },
        }
    }
    let _ = std::fs::remove_file(&file);
    let files: Vec<String> = before.keys().cloned().collect();
    log::ok(&format!("assistant : modification annulée ({})", files.join(", ")));
    Ok(files)
}

/// Keeps the latest snapshots only.
fn prune(project: &Project) {
    let Ok(entries) = std::fs::read_dir(undo_dir(project)) else { return };
    let mut dated: Vec<(std::time::SystemTime, PathBuf)> =
        entries.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    dated.sort_by_key(|d| std::cmp::Reverse(d.0));
    for (_, p) in dated.into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(p);
    }
}
