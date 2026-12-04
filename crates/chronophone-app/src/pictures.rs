//! Pictures from the project's files (media thumbnails, contact sheet, render posters): decoded
//! on a background thread, shrunk to the size they are shown at, kept as textures until their
//! file changes.

use crate::services::{Services, Slot};
use eframe::egui::{self, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Longest side a picture is kept at.
const MAX_SIDE: u32 = 1920;

enum Entry {
    Loading(Slot<Result<egui::ColorImage, String>>),
    Ready(TextureHandle),
    Failed(String),
}

/// The pictures of a window.
#[derive(Default)]
pub struct Pictures(HashMap<(PathBuf, Option<SystemTime>), Entry>);

/// Reads and shrinks a picture.
pub fn decode(path: &Path, max_side: u32) -> Result<egui::ColorImage, String> {
    let img = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let img = if img.width().max(img.height()) > max_side { img.thumbnail(max_side, max_side) } else { img };
    let rgba = img.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl Pictures {
    /// The picture at `path`, once decoded (`Err` when it cannot be).
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        services: &Services,
        path: &Path,
    ) -> Option<Result<TextureHandle, String>> {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let key = (path.to_owned(), mtime);
        let entry = self.0.entry(key.clone()).or_insert_with(|| {
            let slot = Slot::default();
            let (out, file) = (slot.clone(), path.to_owned());
            services.blocking(move || decode(&file, MAX_SIDE), move |r| out.put(r));
            Entry::Loading(slot)
        });
        if let Entry::Loading(slot) = entry
            && let Some(r) = slot.take()
        {
            *entry = match r {
                Ok(image) => Entry::Ready(ctx.load_texture(path.display().to_string(), image, TextureOptions::LINEAR)),
                Err(e) => Entry::Failed(e),
            };
            // older versions of the file go
            self.0.retain(|(p, m), _| p != path || *m == mtime);
        }
        match self.0.get(&key)? {
            Entry::Loading(_) => None,
            Entry::Ready(t) => Some(Ok(t.clone())),
            Entry::Failed(e) => Some(Err(e.clone())),
        }
    }
}
