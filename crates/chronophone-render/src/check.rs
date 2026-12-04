//! `chronophone check <video> t…`: frames of a finished video in a contact sheet, to check the file
//! itself rather than the page (the TypeScript studio's `checkVideo`).

use std::path::{Path, PathBuf};

use chronophone_core::{Error, Result};

use crate::encoder;
use crate::stills::contact_sheet;

/// Extracts the frames at `times` from `video` into `<video>_check.png`; returns that file.
pub fn check_video(video: &Path, times: &[f64]) -> Result<PathBuf> {
    if times.is_empty() {
        return Err(Error::msg("usage: chronophone check <video.mp4> <t1> <t2> …"));
    }
    if times.iter().any(|t| !t.is_finite() || *t < 0.0) {
        return Err(Error::msg("times are seconds, e.g. `chronophone check out/video.mp4 2 8.5 20`"));
    }
    let info = encoder::probe(video).map_err(Error::msg)?;
    let dir = tempdir()?;
    let result = (|| {
        let mut files = Vec::new();
        for (i, t) in times.iter().enumerate() {
            let f = dir.join(format!("{i}.png"));
            let args: Vec<String> = vec![
                "-hide_banner".into(),
                "-loglevel".into(),
                "error".into(),
                "-y".into(),
                "-ss".into(),
                crate::stage::js_number(*t),
                "-i".into(),
                video.to_string_lossy().into_owned(),
                "-frames:v".into(),
                "1".into(),
                f.to_string_lossy().into_owned(),
            ];
            encoder::run("ffmpeg", &args).map_err(Error::msg)?;
            if !f.is_file() {
                return Err(Error::msg(format!(
                    "aucune image à t={} (vidéo de {:.2} s)",
                    crate::stage::js_number(*t),
                    info.duration
                )));
            }
            files.push(f);
        }
        let stem = video.with_extension("");
        let out = PathBuf::from(format!("{}_check.png", stem.to_string_lossy()));
        contact_sheet(&files, &out, u64::from(info.width), u64::from(info.height))?;
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn tempdir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("chronophone-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| Error::msg(format!("{}: {e}", dir.display())))?;
    Ok(dir)
}
