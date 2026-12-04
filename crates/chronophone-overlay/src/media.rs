//! Pictures and clips of the ready-made shots, kept in the project's `media/` (the TypeScript
//! studio's `media.ts`).
//!
//! Images are read as they are. Clips are cut into numbered JPEG frames at the capsule's frame
//! rate by ffmpeg (a separate process), cached by content in `.studio/frames/<key>/`: a frame is
//! then exactly frame n at time n / fps, in any order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use chronophone_core::capsule::{Capsule, VisualSpec};
use chronophone_core::util::sha256;

use crate::visuals::Media;

/// Longest part of a clip that is extracted (seconds).
const MAX_CLIP: u32 = 120;

/// What resolving the shots gave.
#[derive(Debug, Default)]
pub struct Resolved {
    /// The picture or clip of each image or video shot, by segment id.
    pub media: HashMap<String, Media>,
    /// What each shot's pixels depend on (description and file contents), for render caches.
    pub fingerprints: HashMap<String, String>,
    /// Shots left out (missing file…), in words.
    pub problems: Vec<String>,
}

fn js_number(x: f64) -> String {
    ryu_js::Buffer::new().format(x).to_owned()
}

/// The file a shot names in `media_dir` (a leading `media/` tolerated); `None` outside it.
pub fn media_path(media_dir: &Path, src: &str) -> Option<PathBuf> {
    let rel = src.trim_start_matches("./").trim_start_matches("media/");
    let rel = Path::new(rel);
    if rel.is_absolute() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return None;
    }
    Some(media_dir.join(rel))
}

/// Resolves the image and video shots of `capsule`: `media_dir` holds the files, `frames_dir`
/// the extracted clip frames. With `strict`, the first problem is an error (renders); else the
/// shot is left out and the problem listed (previews).
pub fn resolve(capsule: &Capsule, media_dir: &Path, frames_dir: &Path, strict: bool) -> Result<Resolved, String> {
    let mut out = Resolved::default();
    for seg in &capsule.segments {
        let Some(v) = &seg.visual else { continue };
        let description = serde_json::to_string(v).unwrap_or_default();
        let result = match v {
            VisualSpec::Image { src, .. } => {
                file_of(media_dir, src).map(|(file, content)| (Media::Image(file), content))
            }
            VisualSpec::Video { src, start, .. } => file_of(media_dir, src).and_then(|(file, content)| {
                let fps = f64::from(capsule.format.fps);
                let (dir, count) = extract_frames(&file, &content, *start, fps, capsule.format.width, frames_dir)?;
                Ok((Media::Frames { dir, count, fps }, format!("{content}:{}", js_number(*start))))
            }),
            _ => {
                out.fingerprints.insert(seg.id.clone(), sha256([description.as_str(), ""]));
                continue;
            }
        };
        match result {
            Ok((media, content)) => {
                out.fingerprints.insert(seg.id.clone(), sha256([description.as_str(), content.as_str()]));
                out.media.insert(seg.id.clone(), media);
            }
            Err(e) => {
                let message = format!("segment « {} » : {e}", seg.id);
                if strict {
                    return Err(message);
                }
                out.problems.push(message);
            }
        }
    }
    Ok(out)
}

fn file_of(media_dir: &Path, src: &str) -> Result<(PathBuf, String), String> {
    let file =
        media_path(media_dir, src).filter(|f| f.is_file()).ok_or_else(|| format!("fichier media/{src} introuvable"))?;
    let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((file, sha256([bytes])))
}

/// Cuts a clip into `frames_dir/<key>/000001.jpg…` once; later calls reuse the frames.
pub fn extract_frames(
    file: &Path,
    content: &str,
    start: f64,
    fps: f64,
    width: u64,
    frames_dir: &Path,
) -> Result<(PathBuf, usize), String> {
    let key = sha256([content, &js_number(start), &js_number(fps), &width.to_string()])[..24].to_owned();
    let dir = frames_dir.join(&key);
    let done = dir.join("frames.json");
    if let Ok(text) = std::fs::read_to_string(&done)
        && let Some(count) = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["count"].as_u64())
    {
        return Ok((dir, count as usize));
    }
    let tmp = frames_dir.join(format!("{key}.part"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-ss", &js_number(start), "-i"])
        .arg(file)
        .args([
            "-t",
            &MAX_CLIP.to_string(),
            "-an",
            "-vf",
            &format!("fps={},scale='min({width},iw)':-2", js_number(fps)),
        ])
        .args(["-q:v", "3"])
        .arg(tmp.join("%06d.jpg"))
        .output();
    let fail = |message: String| {
        let _ = std::fs::remove_dir_all(&tmp);
        Err(message)
    };
    match output {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            return fail(format!("clip {name} illisible par ffmpeg : {}", String::from_utf8_lossy(&o.stderr).trim()));
        }
        Err(e) => return fail(format!("clip {name} : ffmpeg introuvable ({e})")),
    }
    let count = std::fs::read_dir(&tmp)
        .map_or(0, |d| d.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "jpg")).count());
    if count == 0 {
        return fail(format!("clip {name} : aucune image après {} s", js_number(start)));
    }
    std::fs::write(tmp.join("frames.json"), format!("{{\"count\":{count}}}")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok((dir, count))
}
