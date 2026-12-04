//! Pictures and clips of a project's `media/` folder (`listMedia` of `core/media.ts`).

use serde::{Deserialize, Serialize};
use std::path::Path;

const IMAGE_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".svg"];
const VIDEO_EXT: &[&str] = &[".mp4", ".mov", ".webm", ".mkv", ".m4v", ".avi"];

/// A picture or clip of `media/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFile {
    /// File name.
    pub name: String,
    /// `image` or `video`.
    pub kind: String,
    /// Bytes.
    pub size: u64,
}

/// Node's `path.extname` of a file name: from its last dot, unless the dot starts the name.
fn extname(name: &str) -> &str {
    let base = name.trim_end_matches('/').rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => &base[i..],
        _ => "",
    }
}

/// `image`, `video`, or `None` for another file.
pub fn media_kind(name: &str) -> Option<&'static str> {
    let ext = extname(name).to_lowercase();
    if IMAGE_EXT.contains(&ext.as_str()) {
        Some("image")
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some("video")
    } else {
        None
    }
}

/// Files of `media/` usable in a shot, by name (JavaScript's sort order).
pub fn list_media(dir: &Path) -> Vec<MediaFile> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    names.sort_by(|a, b| crate::js::cmp_utf16(a, b));
    names
        .into_iter()
        .filter_map(|name| {
            let kind = media_kind(&name)?;
            let meta = std::fs::metadata(dir.join(&name)).ok().filter(std::fs::Metadata::is_file)?;
            Some(MediaFile { name, kind: kind.to_owned(), size: meta.len() })
        })
        .collect()
}
