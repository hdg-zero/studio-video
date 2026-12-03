//! Files the servers send and receive: any file with byte ranges (video seeking), the project
//! files the UI may read, imported media, voice clips with a WAV header (`core/server.ts`,
//! `ui/files.ts`, `listMedia` of `core/media.ts`).

use crate::http::{HttpError, HttpResult, empty};
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use futures_util::StreamExt as _;
use std::path::{Path, PathBuf};
use studio_core::voice::PCM_RATE;
use studio_protocol::MediaFile;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};
use unicode_normalization::UnicodeNormalization as _;

const IMAGE_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".svg"];
const VIDEO_EXT: &[&str] = &[".mp4", ".mov", ".webm", ".mkv", ".m4v", ".avi"];

/// Largest imported picture or clip.
const MAX_MEDIA: u64 = 512 << 20;

/// Project files the UI may read (deliverables and previews, never the sources).
pub fn readable(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let file = |name: &str| !name.is_empty();
    match parts.as_slice() {
        ["media", name] => file(name),
        ["out", name] => name.len() > 4 && (name.ends_with(".mp4") || name.ends_with(".png")),
        [".studio", "stills", name] => name.len() > 4 && name.ends_with(".png"),
        [".studio", "contact_sheet.png"] | [".studio", "audio", "mix_norm.wav"] => true,
        _ => false,
    }
}

/// `voice/<id>.wav` → `<id>` (`/^voice\/([a-z0-9][a-z0-9_-]*)\.wav$/`).
pub fn voice_clip(rel: &str) -> Option<&str> {
    let id = rel.strip_prefix("voice/")?.strip_suffix(".wav")?;
    studio_core::capsule::is_segment_id(id).then_some(id)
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
    names.sort_by(|a, b| studio_core::js::cmp_utf16(a, b));
    names
        .into_iter()
        .filter_map(|name| {
            let kind = media_kind(&name)?;
            let meta = std::fs::metadata(dir.join(&name)).ok().filter(std::fs::Metadata::is_file)?;
            Some(MediaFile { name, kind: kind.to_owned(), size: meta.len() })
        })
        .collect()
}

/// A clean file name from an uploaded one: accents dropped, lower case, `[a-z0-9_-]` and the
/// extension in lower case.
fn clean_name(wanted: &str) -> (String, String) {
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

/// Stores an uploaded file in `dir` under a clean, unused name; returns that name.
pub async fn save_media(dir: &Path, wanted: &str, body: Body) -> HttpResult<String> {
    let (base, ext) = clean_name(wanted);
    if media_kind(wanted).is_none() {
        let shown = if ext.is_empty() { "sans extension" } else { ext.as_str() };
        return Err(HttpError::new(415, format!("format non pris en charge ({shown})")));
    }
    tokio::fs::create_dir_all(dir).await.map_err(|e| HttpError::new(500, e.to_string()))?;
    let mut name = format!("{base}{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base}-{n}{ext}");
        n += 1;
    }
    let tmp = dir.join(format!(".{name}.part"));
    let written = async {
        let mut file = tokio::fs::File::create(&tmp).await.map_err(|e| HttpError::new(500, e.to_string()))?;
        let mut size = 0u64;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| HttpError::new(500, e.to_string()))?;
            size += chunk.len() as u64;
            if size > MAX_MEDIA {
                return Err(HttpError::new(413, "fichier trop gros (512 Mo au plus)"));
            }
            file.write_all(&chunk).await.map_err(|e| HttpError::new(500, e.to_string()))?;
        }
        file.flush().await.map_err(|e| HttpError::new(500, e.to_string()))?;
        if size == 0 {
            return Err(HttpError::new(400, "fichier vide"));
        }
        tokio::fs::rename(&tmp, dir.join(&name)).await.map_err(|e| HttpError::new(500, e.to_string()))
    }
    .await;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(name)
}

/// A raw PCM clip with a WAV header, so the browser can play it.
pub async fn send_clip(file: &Path) -> HttpResult {
    let pcm = tokio::fs::read(file).await.map_err(|_| HttpError::new(404, "no voice clip"))?;
    let len = u32::try_from(pcm.len()).map_err(|_| HttpError::new(500, "clip too long"))?;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&PCM_RATE.to_le_bytes());
    out.extend_from_slice(&(PCM_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&pcm);
    let mut res = Response::new(Body::from(out));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}

/// Content type by extension.
fn mime(file: &Path) -> &'static str {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// Resolves a URL path inside `root` (`path.resolve(root, '.' + posix.normalize('/' + p))`):
/// `..` cannot climb above it.
pub fn resolve_inside(root: &Path, url_path: &str) -> PathBuf {
    let mut parts: Vec<&str> = Vec::new();
    for seg in url_path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.iter().fold(root.to_path_buf(), |p, s| p.join(s))
}

/// `bytes=a-b` of a `Range` header: the first and last byte, `Err` when unsatisfiable, `None`
/// for the whole file.
fn byte_range(range: Option<&str>, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = range?.strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if !digits(a) || !digits(b) || (a.is_empty() && b.is_empty()) {
        return None;
    }
    let n = |s: &str| s.parse::<u64>().unwrap_or(u64::MAX);
    let start = if a.is_empty() { size.saturating_sub(n(b)) } else { n(a) };
    let end = if !a.is_empty() && !b.is_empty() { n(b).min(size.saturating_sub(1)) } else { size.saturating_sub(1) };
    Some(if start > end || start >= size { Err(()) } else { Ok((start, end)) })
}

/// Sends a file, honouring `Range`; 404 when it is not a file.
pub async fn send_file(method: &Method, headers: &HeaderMap, file: &Path, cache_control: &str) -> Response {
    let meta = match tokio::fs::metadata(file).await {
        Ok(m) if m.is_file() => m,
        _ => return empty(404),
    };
    let size = meta.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (status, start, len) = match byte_range(range, size) {
        Some(Err(())) => {
            let mut res = empty(416);
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{size}")) {
                res.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return res;
        }
        Some(Ok((start, end))) => (StatusCode::PARTIAL_CONTENT, start, end - start + 1),
        None => (StatusCode::OK, 0, size),
    };
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        match tokio::fs::File::open(file).await {
            Ok(mut f) => {
                if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                    return empty(500);
                }
                Body::from_stream(tokio_util::io::ReaderStream::new(f.take(len)))
            }
            Err(_) => return empty(404),
        }
    };
    let mut res = Response::new(body);
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(file)));
    if let Ok(v) = HeaderValue::from_str(cache_control) {
        h.insert(header::CACHE_CONTROL, v);
    }
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if status == StatusCode::PARTIAL_CONTENT
        && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{}/{size}", start + len - 1))
    {
        h.insert(header::CONTENT_RANGE, v);
    }
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_files() {
        for ok in ["media/a.png", "out/Titre.mp4", "out/x.png", ".studio/stills/t1.png", ".studio/contact_sheet.png"] {
            assert!(readable(ok), "{ok}");
        }
        for no in ["capsule.json", "scenes/a.rs", "out/a.mov", "media/a/b.png", ".studio/audio/mix.wav", "out/.mp4"] {
            assert!(!readable(no), "{no}");
        }
        assert_eq!(voice_clip("voice/intro-2.wav"), Some("intro-2"));
        assert_eq!(voice_clip("voice/../x.wav"), None);
    }

    #[test]
    fn upload_names() {
        assert_eq!(clean_name("Été à Paris!.JPG"), ("ete-a-paris".into(), ".jpg".into()));
        assert_eq!(clean_name("dir/--.png"), ("media".into(), ".png".into()));
        assert_eq!(clean_name(".bashrc"), ("bashrc".into(), String::new()));
        assert_eq!(media_kind("clip.MOV"), Some("video"));
        assert_eq!(media_kind("notes.txt"), None);
    }

    #[test]
    fn ranges_like_the_typescript_server() {
        assert_eq!(byte_range(Some("bytes=0-9"), 100), Some(Ok((0, 9))));
        assert_eq!(byte_range(Some("bytes=90-"), 100), Some(Ok((90, 99))));
        assert_eq!(byte_range(Some("bytes=-10"), 100), Some(Ok((90, 99))));
        assert_eq!(byte_range(Some("bytes=50-500"), 100), Some(Ok((50, 99))));
        assert_eq!(byte_range(Some("bytes=100-"), 100), Some(Err(())));
        assert_eq!(byte_range(Some("bytes=-"), 100), None);
        assert_eq!(byte_range(Some("bytes=1-2,4-5"), 100), None);
        assert_eq!(byte_range(None, 100), None);
    }

    #[test]
    fn paths_stay_inside() {
        let root = Path::new("/srv/ui");
        assert_eq!(resolve_inside(root, "/../../etc/passwd"), Path::new("/srv/ui/etc/passwd"));
        assert_eq!(resolve_inside(root, "/a/./b/../c.js"), Path::new("/srv/ui/a/c.js"));
        assert_eq!(resolve_inside(root, "/"), root);
    }
}
