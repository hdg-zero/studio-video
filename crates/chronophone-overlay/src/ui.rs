//! The whole 2-D layer of a video: the ready-made shots, then the overlays (vignette, texts,
//! dip), painted over a picture as the runtime's page stacks `#visual`, `#ui` and `#fade` over
//! the WebGL canvas.

use std::collections::HashSet;
use std::path::Path;

use chronophone_core::capsule::{CREDITS_ID, Capsule};
use chronophone_core::timeline::Timeline;
use tiny_skia::{IntSize, Pixmap};

use crate::styles::Styles;
use crate::visuals::{covers, own_headline};
use crate::{OverlaySpec, Overlays, Visuals, frame_at, media};

/// The segment replayed under the credits: `asked` (the scene library's choice), else the last
/// spoken one.
fn credits_source_of(timeline: &Timeline, asked: Option<String>) -> Option<String> {
    asked.or_else(|| timeline.segments.iter().rev().find(|s| s.spec.id != CREDITS_ID).map(|s| s.spec.id.clone()))
}

/// The segments whose shot hides the 3-D picture from start to end (see [`covers`]), the credits
/// included when they go on with such a shot; a vertical layout fades it out under them. Every
/// picture and clip must resolve ([`media::resolve`] with `strict`).
pub fn covered_segments(capsule: &Capsule, timeline: &Timeline, credits_source: Option<String>) -> HashSet<String> {
    let mut covered: HashSet<String> = timeline
        .segments
        .iter()
        .filter(|s| s.spec.visual.as_ref().is_some_and(covers))
        .map(|s| s.spec.id.clone())
        .collect();
    let portrait = OverlaySpec::from_capsule(capsule, HashSet::new()).portrait();
    if !portrait && credits_source_of(timeline, credits_source).is_some_and(|id| covered.contains(&id)) {
        covered.insert(CREDITS_ID.to_owned());
    }
    covered
}

/// The 2-D layer of a capsule, ready to paint any frame.
pub struct Ui {
    timeline: Timeline,
    overlays: Overlays,
    visuals: Visuals,
    credits_source: Option<String>,
}

impl Ui {
    /// The layer of `capsule` over `timeline`, with `styles_css` (the project's `styles.css`, or
    /// empty) after the runtime's rules. Pictures are read from `media_dir`, clips cut into
    /// `frames_dir`. `credits_source` is the segment replayed under the credits, as the scene
    /// library decided (`None`: the last spoken segment when it has a shot). With `strict`, a
    /// missing picture is an error (renders); else the shot is left out with a warning.
    ///
    /// # Errors
    /// A picture or clip that cannot be read, with `strict`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        capsule: &Capsule,
        timeline: &Timeline,
        styles_css: &str,
        media_dir: &Path,
        frames_dir: &Path,
        credits_source: Option<String>,
        strict: bool,
        warn: &mut dyn FnMut(&str),
    ) -> Result<Self, String> {
        let resolved = media::resolve(capsule, media_dir, frames_dir, strict)?;
        resolved.problems.iter().for_each(|p| warn(p));
        Ok(Self::with_media(capsule, timeline, styles_css, &resolved, credits_source, None, warn))
    }

    /// The layer with shots already resolved (by [`media::resolve`], once for several layers), at
    /// `pixel_ratio` device pixels per CSS pixel (`None`: the capsule's).
    pub fn with_media(
        capsule: &Capsule,
        timeline: &Timeline,
        styles_css: &str,
        resolved: &media::Resolved,
        credits_source: Option<String>,
        pixel_ratio: Option<f32>,
        warn: &mut dyn FnMut(&str),
    ) -> Self {
        let own: HashSet<String> = capsule
            .segments
            .iter()
            .filter(|s| s.visual.as_ref().is_some_and(own_headline))
            .map(|s| s.id.clone())
            .collect();
        let mut spec = OverlaySpec::from_capsule(capsule, own);
        if let Some(dpr) = pixel_ratio {
            spec.dpr = dpr;
        }
        spec.styles = Styles::new(styles_css, warn);
        let overlays = Overlays::new(&spec, timeline, warn);
        let visuals = Visuals::new(&spec, &capsule.language, timeline, &resolved.media, warn);
        let credits_source = credits_source_of(timeline, credits_source);
        Self { timeline: timeline.clone(), overlays, visuals, credits_source }
    }

    /// Frame size (device px).
    pub fn size(&self) -> (u32, u32) {
        self.overlays.size()
    }

    /// Paints the layer at `t` over `frame`.
    pub fn paint(&mut self, t: f64, frame: &mut Pixmap) {
        let source = self.credits_source.as_deref().filter(|id| self.visuals.has(id));
        if let Some((id, info, credits)) = frame_at(&self.timeline, t, source) {
            self.visuals.paint(&id, &info, credits, frame);
        }
        self.overlays.paint(t, frame);
    }

    /// Paints the layer at `t` over `rgba`, an opaque picture of [`Ui::size`] (8 bits per channel,
    /// alpha 255); a picture of another size is left as it is and `false` returned.
    pub fn paint_rgba(&mut self, t: f64, rgba: &mut Vec<u8>) -> bool {
        let (w, h) = self.size();
        let Some(size) = IntSize::from_wh(w, h) else { return false };
        if rgba.len() != w as usize * h as usize * 4 {
            return false;
        }
        // opaque pixels are their own premultiplied form
        let Some(mut frame) = Pixmap::from_vec(std::mem::take(rgba), size) else { return false };
        self.paint(t, &mut frame);
        *rgba = frame.take();
        true
    }

    /// A black picture of [`Ui::size`] with the layer at `t` over it (RGBA, 8 bits per channel).
    pub fn paint_black(&mut self, t: f64) -> Vec<u8> {
        let (w, h) = self.size();
        let mut rgba: Vec<u8> = [0, 0, 0, 255].repeat(w as usize * h as usize);
        self.paint_rgba(t, &mut rgba);
        rgba
    }
}
