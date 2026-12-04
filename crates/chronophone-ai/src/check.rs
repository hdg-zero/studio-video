//! Checks the assistant's proposals before the user is asked to validate them, so that what the
//! validation button applies is known to work (`ai/check.ts`):
//!
//! - capsule edits: applied to capsule.json in memory, then validated by the capsule schema;
//! - scene files: the right `define_scene("<id>", …)`, then `cargo check` of the project's scenes
//!   with the proposed files in place (syntax, types, wrong use of the SDK).
//!
//! Errors are phrased for the model, which gets them back to correct its answer.

use crate::normalize::resolve_edits;
use crate::patch::apply_patch;
use crate::scenes::{read_scene, scene_writes};
use chronophone_core::media::list_media;
use chronophone_core::project::Project;
use chronophone_core::schema::PathSeg;
use chronophone_protocol::assistant::{Part, Plan, PlannedScene, StudioEdit, apply_edits, declared_scene, read_edits};
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Errors reported per scene.
pub const MAX_REPORT: usize = 6;

type Obj = Map<String, Value>;

/// What the assistant proposes so far. Edits that passed the checks are kept, the ones of a
/// correction are added to them; scene files of a correction replace the earlier ones.
#[derive(Debug, Clone, Default)]
pub struct ProposalState {
    /// Edits already checked (strict form).
    pub edits: Vec<StudioEdit>,
    /// Edits of the latest answer, as the model wrote them.
    pub pending: Vec<Value>,
    /// Scene files by id.
    pub scenes: IndexMap<String, String>,
}

impl ProposalState {
    /// Anything proposed.
    pub fn has_proposal(&self) -> bool {
        !self.edits.is_empty() || !self.pending.is_empty() || !self.scenes.is_empty()
    }
}

/// Adds an answer's blocks to the proposal; returns the problems found in the blocks themselves.
pub fn absorb(project: &Project, state: &mut ProposalState, blocks: &[Part]) -> Vec<String> {
    let mut errors = Vec::new();
    for b in blocks {
        let name = match b {
            Part::Edits { .. } => "studio-edits".to_owned(),
            Part::Scene { id, .. } => format!("scene:{id}"),
            Part::Patch { id, .. } => format!("scene-patch:{id}"),
            _ => continue,
        };
        let r: Result<(), String> = (|| {
            match b {
                Part::Edits { body, complete } => {
                    // a cut block still yields its complete edits (the JSON repair closes the brackets)
                    state.pending.extend(read_edits(body)?);
                    if !complete {
                        errors.push(format!(
                            "bloc {name} coupé : renvoyer les opérations qui manquent après la dernière reçue"
                        ));
                    }
                    Ok(())
                }
                _ if !b.complete() => {
                    errors.push(format!("bloc {name} incomplet (réponse coupée) : le renvoyer en entier"));
                    Ok(())
                }
                Part::Scene { id, code, .. } => {
                    check_id(id)?;
                    state.scenes.insert(id.clone(), code.clone());
                    Ok(())
                }
                Part::Patch { id, body, .. } => {
                    check_id(id)?;
                    let base = match state.scenes.get(id) {
                        Some(code) => Some(code.clone()),
                        None => read_scene(project, id)?,
                    };
                    let Some(base) = base else {
                        return Err(format!(
                            "scenes/{id}.rs n'existe pas : envoyer le fichier complet (bloc scene:{id})"
                        ));
                    };
                    let patched = apply_patch(&base, body)?;
                    state.scenes.insert(id.clone(), patched);
                    Ok(())
                }
                _ => Ok(()),
            }
        })();
        if let Err(e) = r {
            errors.push(format!("bloc {name} : {e}"));
        }
    }
    errors
}

fn check_id(id: &str) -> Result<(), String> {
    if chronophone_core::capsule::is_segment_id(id) {
        Ok(())
    } else {
        Err("identifiant : minuscules, chiffres, - et _".to_owned())
    }
}

/// A checked proposal.
#[derive(Debug, Clone)]
pub struct Verified {
    /// The parts that pass (possibly all of them).
    pub plan: Plan,
    /// Why the other parts fail, phrased for the model.
    pub errors: Vec<String>,
    /// Absolute path → new content, for every file the plan changes.
    pub writes: IndexMap<PathBuf, String>,
}

fn read_capsule(project: &Project) -> Result<Obj, String> {
    let text = std::fs::read_to_string(&project.paths.capsule).map_err(|e| format!("capsule.json : {e}"))?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err("capsule.json : un objet JSON est attendu".to_owned()),
        Err(e) => Err(format!("capsule.json : {e}")),
    }
}

fn segments(capsule: &Obj) -> Vec<&Obj> {
    capsule
        .get("segments")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |l| l.iter().filter_map(Value::as_object).collect())
}

fn segment_id_at(capsule: &Obj, index: usize) -> Option<String> {
    segments(capsule).get(index).and_then(|s| s.get("id")).and_then(Value::as_str).map(str::to_owned)
}

fn dotted(path: &[PathSeg]) -> String {
    path.iter()
        .map(|s| match s {
            PathSeg::Key(k) => (*k).to_owned(),
            PathSeg::Index(i) => i.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Index of the edit responsible for a schema issue (`None`: none found, drop them all).
fn culprit_of(edits: &[StudioEdit], capsule: &Obj, at: &[PathSeg]) -> Option<usize> {
    let target = match at {
        [PathSeg::Key("segments"), PathSeg::Index(i), ..] => segment_id_at(capsule, *i),
        _ => None,
    };
    let path = dotted(at);
    edits.iter().enumerate().rev().find_map(|(i, e)| {
        let hit = match e {
            StudioEdit::Set { path: p, .. } => path.starts_with(p.as_str()),
            _ if target.is_none() => false,
            StudioEdit::Update { id, fields } => {
                Some(id.as_str()) == target.as_deref() || fields.get("id").and_then(Value::as_str) == target.as_deref()
            }
            StudioEdit::Insert { segment, .. } => segment.get("id").and_then(Value::as_str) == target.as_deref(),
            StudioEdit::Replace { segments } => {
                segments.iter().any(|s| s.get("id").and_then(Value::as_str) == target.as_deref())
            }
            _ => false,
        };
        hit.then_some(i)
    })
}

/// `segments.3.text` → `segment « idee » (n° 4), text : …`
fn describe_issue(capsule: &Obj, at: &[PathSeg], message: &str) -> String {
    if let [PathSeg::Key("segments"), PathSeg::Index(i), rest @ ..] = at {
        let id = segment_id_at(capsule, *i).unwrap_or_else(|| "?".to_owned());
        let field = dotted(rest);
        return format!(
            "segment « {id} » (n° {}){} : {message}",
            i + 1,
            if field.is_empty() { String::new() } else { format!(", {field}") }
        );
    }
    let path = dotted(at);
    format!("{} : {message}", if path.is_empty() { "capsule" } else { &path })
}

/// The edits with the shot of segment `id` taken out of edit `n` (dropped if nothing else remains).
fn without_shot(edits: &[StudioEdit], n: usize, id: &str) -> Vec<StudioEdit> {
    let strip = |seg: &Obj| {
        let mut copy = seg.clone();
        if copy.get("id").and_then(Value::as_str) == Some(id) {
            copy.shift_remove("visual");
        }
        copy
    };
    edits
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            if i != n {
                return Some(e.clone());
            }
            match e {
                StudioEdit::Update { id, fields } => {
                    let mut fields = fields.clone();
                    fields.shift_remove("visual");
                    (!fields.is_empty()).then(|| StudioEdit::Update { id: id.clone(), fields })
                }
                StudioEdit::Insert { after, segment } => {
                    Some(StudioEdit::Insert { after: after.clone(), segment: strip(segment) })
                }
                StudioEdit::Replace { segments } => {
                    Some(StudioEdit::Replace { segments: segments.iter().map(strip).collect() })
                }
                _ => None,
            }
        })
        .collect()
}

/// The scene ids an error in `file` concerns (a shared file or none: all of them).
fn blame(file: Option<&str>, scenes: &IndexMap<String, String>) -> Vec<String> {
    let id =
        file.and_then(|f| f.strip_prefix("scenes/")).and_then(|f| f.strip_suffix(".rs")).filter(|id| !id.contains('/'));
    match id {
        Some(id) if scenes.contains_key(id) => vec![id.to_owned()],
        _ => scenes.keys().cloned().collect(),
    }
}

fn line_diff(before: &str, after: &str) -> (usize, usize) {
    let count = |s: &str| {
        let mut m: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for l in s.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
            *m.entry(l.to_owned()).or_default() += 1;
        }
        m
    };
    let (a, b) = (count(before), count(after));
    let added = b.iter().map(|(l, n)| n.saturating_sub(a.get(l).copied().unwrap_or(0))).sum();
    let removed = a.iter().map(|(l, n)| n.saturating_sub(b.get(l).copied().unwrap_or(0))).sum();
    (added, removed)
}

/// A compiler error as the model reads it: `compilation : scenes/idee.rs:12:5 message`, the line,
/// and the compiler's help.
fn describe_compile(e: &chronophone_scenes::CheckError) -> String {
    let loc = match (&e.file, e.line, e.column) {
        (Some(f), Some(l), Some(c)) => format!("{f}:{l}:{c} "),
        (Some(f), _, _) => format!("{f} "),
        _ => String::new(),
    };
    let excerpt = e.excerpt.as_ref().map(|x| format!("\n    {x}")).unwrap_or_default();
    let help = e.help.as_ref().map(|h| format!("\n    aide : {h}")).unwrap_or_default();
    format!("compilation : {loc}{}{excerpt}{help}", e.message)
}

/// Checks a proposal against the project as it is on disk now. Each edit and each scene is judged
/// on its own: the plan holds the ones that pass, `errors` says why the others do not.
/// `state.edits` becomes the edits that pass, so a correction only has to add the missing ones.
pub fn verify(project: &Project, state: &mut ProposalState) -> Result<Verified, String> {
    let raw = read_capsule(project)?;
    let mut pending_all: Vec<Value> = state.edits.iter().map(|e| serde_json::to_value(e).unwrap_or_default()).collect();
    pending_all.append(&mut state.pending.clone());
    let resolved = resolve_edits(&raw, &pending_all);
    let mut errors = resolved.errors.clone();
    let mut edits = resolved.edits.clone();
    let mut capsule = resolved.capsule.clone();
    // an edit that makes the capsule invalid (a colour, an empty title) is left out with its reason
    let mut tries = 0;
    while !edits.is_empty() && tries < 5 {
        tries += 1;
        let Err(issues) = chronophone_core::capsule::normalize(&Value::Object(capsule.clone())) else { break };
        let Some(issue) = issues.first() else { break };
        let culprit = culprit_of(&edits, &capsule, &issue.path);
        errors.push(describe_issue(&capsule, &issue.path, &issue.message));
        // a bad shot only costs the shot: the segment's text is kept
        let shot_of = match issue.path.as_slice() {
            [PathSeg::Key("segments"), PathSeg::Index(i), PathSeg::Key("visual"), ..] => segment_id_at(&capsule, *i),
            _ => None,
        };
        edits = match (culprit, shot_of) {
            (None, _) => Vec::new(),
            (Some(c), Some(id)) => without_shot(&edits, c, &id),
            (Some(c), None) => edits.iter().enumerate().filter(|(i, _)| *i != c).map(|(_, e)| e.clone()).collect(),
        };
        capsule = apply_edits(&raw, &edits)?;
    }
    // pictures and clips must exist in media/ (the model only sees their names)
    let media = list_media(&project.paths.media);
    let before_segments = segments(&raw).into_iter().cloned().collect::<Vec<_>>();
    let mut n = 0;
    while n < segments(&capsule).len() {
        let seg = segments(&capsule)[n].clone();
        n += 1;
        let Some(Value::Object(v)) = seg.get("visual") else { continue };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let Some(src) = v.get("src").and_then(Value::as_str) else { continue };
        if kind != "image" && kind != "video" {
            continue;
        }
        if media.iter().any(|m| m.name == src && m.kind == kind) {
            continue;
        }
        let id = seg
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => chronophone_core::json::stringify(other),
            })
            .unwrap_or_default();
        let before = before_segments
            .iter()
            .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .and_then(|s| s.get("visual"));
        if before == seg.get("visual") {
            continue; // already there: not this proposal's doing
        }
        let Some(culprit) =
            culprit_of(&edits, &capsule, &[PathSeg::Key("segments"), PathSeg::Index(n - 1), PathSeg::Key("visual")])
        else {
            continue;
        };
        let kind_name = if kind == "image" { "image" } else { "vidéo" };
        let offer: Vec<&str> = media.iter().filter(|m| m.kind == kind).map(|m| m.name.as_str()).collect();
        errors.push(format!(
            "segment « {id} », visual.src : media/{src} n'existe pas ({})",
            if offer.is_empty() {
                format!("aucun fichier {kind_name} : choisir un autre type de plan")
            } else {
                format!("fichiers {kind_name} : {}", offer.join(", "))
            }
        ));
        edits = without_shot(&edits, culprit, &id);
        capsule = apply_edits(&raw, &edits)?;
    }
    state.edits.clone_from(&edits);
    state.pending.clear();

    let order: Vec<String> = segments(&capsule)
        .iter()
        .map(|s| match s.get("id") {
            Some(Value::String(x)) => x.clone(),
            other => other.map(chronophone_core::json::stringify).unwrap_or_default(),
        })
        .collect();
    let mut scene_errors: IndexMap<String, Vec<String>> = IndexMap::new();
    let mut fail = |id: &str, message: String| scene_errors.entry(id.to_owned()).or_default().push(message);
    for (id, code) in &state.scenes {
        if id == "lib" {
            fail(
                id,
                "scenes/lib.rs : « lib » ne peut pas nommer une scène (choisir un autre identifiant de segment)"
                    .to_owned(),
            );
            continue;
        }
        if !order.contains(id) {
            fail(id, format!("scenes/{id}.rs : aucun segment « {id} » dans la capsule"));
        }
        match declared_scene(code) {
            None => fail(
                id,
                format!("scenes/{id}.rs : doit définir « pub fn scene() -> SceneDef {{ define_scene(\"{id}\", …) }} »"),
            ),
            Some(d) if d != id => {
                fail(id, format!("scenes/{id}.rs : define_scene(\"{d}\") au lieu de define_scene(\"{id}\")"));
            }
            Some(_) => {}
        }
    }
    let passing = |errs: &IndexMap<String, Vec<String>>| -> IndexMap<String, String> {
        state.scenes.iter().filter(|(id, _)| !errs.contains_key(*id)).map(|(k, v)| (k.clone(), v.clone())).collect()
    };

    // compile until what remains compiles: an error in one file must not condemn the others
    for _ in 0..3 {
        let ok = passing(&scene_errors);
        if ok.is_empty() {
            break;
        }
        let writes = scene_writes(project, &ok, &order)?;
        let files: BTreeMap<String, String> = writes
            .iter()
            .filter_map(|(p, c)| {
                Some((p.strip_prefix(&project.paths.scenes).ok()?.to_string_lossy().into_owned(), c.clone()))
            })
            .collect();
        let failures = match chronophone_scenes::check(&project.paths.root, &files) {
            Ok(f) => f,
            Err(chronophone_scenes::Error::Rules(m)) => {
                for id in ok.keys() {
                    scene_errors.entry(id.clone()).or_default().push(m.clone());
                }
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        if failures.is_empty() {
            break;
        }
        for f in &failures {
            for id in blame(f.file.as_deref(), &ok) {
                scene_errors.entry(id).or_default().push(describe_compile(f));
            }
        }
    }
    for list in scene_errors.values() {
        errors.extend(list.iter().take(MAX_REPORT).cloned());
    }

    let valid = passing(&scene_errors);
    let mut writes = scene_writes(project, &valid, &order)?;
    if !edits.is_empty() {
        writes.insert(
            project.paths.capsule.clone(),
            format!("{}\n", chronophone_core::json::stringify_pretty(&Value::Object(capsule), 2)),
        );
    }
    let mut scenes = Vec::new();
    for (id, code) in &valid {
        let before = read_scene(project, id).ok().flatten();
        let (added, removed) = line_diff(before.as_deref().unwrap_or_default(), code);
        scenes.push(PlannedScene { id: id.clone(), code: code.clone(), created: before.is_none(), added, removed });
    }
    let dropped = scene_errors.keys().map(|id| format!("scène « {id} »")).collect();
    Ok(Verified { plan: Plan { edits, scenes, warnings: resolved.warnings, dropped }, errors, writes })
}
