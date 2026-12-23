//! The overlays of a capsule, painted natively as Chromium paints the runtime's HTML overlays:
//! title card, chapter labels, headlines, subtitles, closing line, credits, the black dip between
//! segments and the vignette.
//!
//! There is no CSS engine: the runtime's fixed set of templates (`styles.css`) is laid out here
//! with Blink's rules for what those templates use (inline text broken at spaces, line heights,
//! alignment, padding, letter and word spacing), and rasterised as Skia does (subpixel glyph
//! positions, blurred shadows, layers composed with their opacity).

pub mod html;
pub mod media;
pub mod overlays;
pub mod paint;
pub mod styles;
pub mod subtitles;
pub mod text;
pub mod ui;
pub mod visuals;

pub use overlays::{Meta, OverlaySpec, Overlays};
pub use ui::{Ui, covered_segments};
pub use visuals::{FrameInfo, Media, Visuals, covers, frame_at};
