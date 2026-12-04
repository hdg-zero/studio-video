//! New projects, copied from `templates/capsule`.

use crate::capsule::{SHORT_TIMING, VERTICAL_FORMAT, is_segment_id};
use crate::error::{Context, Error, Result};
use crate::home::{projects_root, schema_file, templates_dir};
use crate::js::{path as jspath, replace_first};
use crate::{fsx, json};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Project names follow segment ids: `^[a-z0-9][a-z0-9_-]*$`.
pub fn is_project_name(name: &str) -> bool {
    is_segment_id(name)
}

/// The error for a bad project name.
pub fn bad_name() -> Error {
    Error::msg("project names use lowercase letters, digits, - and _")
}

/// Writes `capsule.json` as the TypeScript studio does: two-space JSON and a newline.
pub fn write_capsule(file: &Path, capsule: &Value) -> Result<()> {
    std::fs::write(file, format!("{}\n", json::stringify_pretty(capsule, 2)))
        .context(|| format!("cannot write {}", jspath::text(file)))
}

/// `$schema` of a capsule in `dest`, relative to the installation's schema.
pub fn schema_ref(dest: &Path) -> String {
    jspath::relative(dest, &schema_file())
}

/// Creates `<dir>/<name>` from the template and returns its path.
pub fn create_project(name: &str, title: Option<&str>, dir: Option<&Path>, vertical: bool) -> Result<PathBuf> {
    if !is_project_name(name) {
        return Err(bad_name());
    }
    let dir = dir.map_or_else(projects_root, jspath::resolve_cwd);
    let dest = dir.join(name);
    if dest.exists() {
        return Err(Error::msg(format!("{} already exists", jspath::text(&dest))));
    }
    fsx::copy_recursive(&templates_dir().join("capsule"), &dest).context(|| "cannot copy the template".to_owned())?;
    let file = dest.join("capsule.json");
    let mut capsule = crate::project::read_json(&file)?;
    let title = title.unwrap_or(name);
    let obj = capsule.as_object_mut().ok_or_else(|| Error::msg("template capsule.json is not an object"))?;
    obj.insert("title".into(), title.into());
    if let Some(Value::String(credits)) = obj.get("credits") {
        let replaced = replace_first(credits, "Nouvelle capsule", title);
        obj.insert("credits".into(), replaced.into());
    }
    if vertical {
        let (w, h, ratio) = VERTICAL_FORMAT;
        obj.insert("format".into(), json!({ "width": w, "height": h, "pixelRatio": ratio, "fps": 30 }));
        let timing: Map<String, Value> = SHORT_TIMING.iter().map(|(k, v)| ((*k).to_owned(), json::num(*v))).collect();
        obj.insert("timing".into(), Value::Object(timing));
    }
    obj.insert("$schema".into(), schema_ref(&dest).into());
    write_capsule(&file, &capsule)?;
    Ok(dest)
}
