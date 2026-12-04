//! The projects as the front-ends see them: the detail of a project, saving its capsule,
//! importing a medium, the code of a scene (`ui/server.ts`, the project routes).

use chronophone_core::project::load_project;
use chronophone_protocol::{ApiIssue, ProjectDetail};
use std::path::Path;
use unicode_normalization::UnicodeNormalization as _;

/// Largest medium accepted.
pub const MAX_MEDIA: u64 = 512 << 20;

/// Everything a front-end shows of a project: status, capsule as written and as resolved,
/// media, timeline (estimated where a clip is missing), moods.
pub fn detail(dir: &Path) -> chronophone_core::Result<ProjectDetail> {
    let project = load_project(&chronophone_core::js::path::text(dir))?;
    let computed = chronophone_core::steps::compute_timeline(&project)?;
    let status = chronophone_core::status::project_status(&project)?;
    let capsule = chronophone_core::project::read_json(&project.paths.capsule)?;
    Ok(ProjectDetail {
        status,
        capsule,
        media: chronophone_core::media::list_media(&project.paths.media),
        resolved: project.capsule,
        timeline: computed.timeline,
        estimated: computed.estimated,
        moods: chronophone_core::capsule::MOODS.iter().map(|m| (*m).to_owned()).collect(),
    })
}

/// Why a capsule was not saved.
#[derive(Debug)]
pub enum SaveError {
    /// The capsule does not follow the schema.
    Invalid(Vec<ApiIssue>),
    /// Writing or reading back failed.
    Failed(chronophone_core::Error),
}

/// The schema's verdict on a capsule, as the API reports it.
pub fn validate(raw: &serde_json::Value) -> Result<(), Vec<ApiIssue>> {
    chronophone_core::capsule::normalize(raw).map(|_| ()).map_err(|issues| {
        issues
            .iter()
            .map(|i| ApiIssue {
                path: if i.path.is_empty() { String::new() } else { i.path_text() },
                message: i.message.clone(),
            })
            .collect()
    })
}

/// Writes `capsule.json` (validated, formatted as the TypeScript studio does, atomically) and
/// returns the project as it now is.
pub fn save_capsule(dir: &Path, raw: &serde_json::Value) -> Result<ProjectDetail, SaveError> {
    validate(raw).map_err(SaveError::Invalid)?;
    let text = format!("{}\n", chronophone_core::json::stringify_pretty(raw, 2));
    chronophone_core::util::write_file_atomic(&dir.join("capsule.json"), text)
        .map_err(|e| SaveError::Failed(chronophone_core::Error::msg(e.to_string())))?;
    detail(dir).map_err(SaveError::Failed)
}

/// Node's `path.basename` on a POSIX path.
fn basename(p: &str) -> &str {
    let p = p.trim_end_matches('/');
    p.rsplit('/').next().unwrap_or(p)
}

/// Node's `path.extname`: from the last dot of the base name, unless it starts the name.
fn extname(p: &str) -> &str {
    let base = basename(p);
    match base.rfind('.') {
        Some(i) if i > 0 => &base[i..],
        _ => "",
    }
}

/// A clean file name from a wanted one: accents dropped, lower case, `[a-z0-9_-]` and the
/// extension in lower case.
pub fn clean_name(wanted: &str) -> (String, String) {
    let ext = extname(wanted).to_lowercase();
    let base = basename(wanted);
    let stem = base.strip_suffix(extname(wanted)).filter(|s| !s.is_empty()).unwrap_or(base);
    let folded: String =
        stem.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase();
    let mut out = String::new();
    let mut dash = false;
    for c in folded.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let out = out.trim_matches('-');
    (if out.is_empty() { "media".to_owned() } else { out.to_owned() }, ext)
}

/// A clean name for `wanted` that no file of `dir` has yet (`photo.png`, `photo-2.png`…).
pub fn free_name(dir: &Path, wanted: &str) -> String {
    let (base, ext) = clean_name(wanted);
    let mut name = format!("{base}{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base}-{n}{ext}");
        n += 1;
    }
    name
}

/// Why a medium was refused, with the HTTP status the web UI answers.
#[derive(Debug, PartialEq, Eq)]
pub struct MediaError {
    /// 415 unsupported, 413 too big, 400 empty, 500 failed.
    pub status: u16,
    /// For the user.
    pub message: String,
}

impl MediaError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

/// Refuses a file whose type the studio does not take.
pub fn check_kind(wanted: &str) -> Result<(), MediaError> {
    if chronophone_core::media::media_kind(wanted).is_none() {
        let ext = extname(wanted).to_lowercase();
        let shown = if ext.is_empty() { "sans extension" } else { ext.as_str() };
        return Err(MediaError::new(415, format!("format non pris en charge ({shown})")));
    }
    Ok(())
}

/// Copies the file `src` into the project's `media/` under a clean, unused name (through a
/// `.part` file, so watchers never see half a file); returns that name.
pub fn import_media(project: &Path, src: &Path) -> Result<String, MediaError> {
    let wanted = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    check_kind(&wanted)?;
    let size = std::fs::metadata(src).map_err(|e| MediaError::new(500, e.to_string()))?.len();
    if size > MAX_MEDIA {
        return Err(MediaError::new(413, "fichier trop gros (512 Mo au plus)"));
    }
    if size == 0 {
        return Err(MediaError::new(400, "fichier vide"));
    }
    let dir = project.join("media");
    std::fs::create_dir_all(&dir).map_err(|e| MediaError::new(500, e.to_string()))?;
    let name = free_name(&dir, &wanted);
    let tmp = dir.join(format!(".{name}.part"));
    let copied = std::fs::copy(src, &tmp).and_then(|_| std::fs::rename(&tmp, dir.join(&name)));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&tmp);
        return Err(MediaError::new(500, e.to_string()));
    }
    Ok(name)
}

/// The Rust code of the scene of segment `id` (`scenes/<id>.rs`), `None` when there is none.
pub fn scene_code(dir: &Path, id: &str) -> chronophone_core::Result<Option<String>> {
    if !chronophone_core::capsule::is_segment_id(id) {
        return Err(chronophone_core::Error::msg(format!("invalid segment id \"{id}\"")));
    }
    Ok(std::fs::read_to_string(dir.join("scenes").join(format!("{id}.rs"))).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_names() {
        assert_eq!(clean_name("Été à Paris!.JPG"), ("ete-a-paris".into(), ".jpg".into()));
        assert_eq!(clean_name("dir/--.png"), ("media".into(), ".png".into()));
        assert_eq!(clean_name(".bashrc"), ("bashrc".into(), String::new()));
    }

    #[test]
    fn imports_under_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Photo d'été.PNG");
        std::fs::write(&src, b"\x89PNG").unwrap();
        let project = dir.path().join("p");
        assert_eq!(import_media(&project, &src).unwrap(), "photo-d-ete.png");
        assert_eq!(import_media(&project, &src).unwrap(), "photo-d-ete-2.png");
        let doc = dir.path().join("notes.txt");
        std::fs::write(&doc, b"x").unwrap();
        assert_eq!(import_media(&project, &doc).unwrap_err().status, 415);
        let empty = dir.path().join("vide.png");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(import_media(&project, &empty).unwrap_err().status, 400);
        assert!(!project.join("media/.photo-d-ete.png.part").exists());
    }
}
