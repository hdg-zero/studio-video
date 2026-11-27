//! Rasterisation of the overlays with tiny-skia, as Skia paints them in Chromium: glyph outlines
//! with subpixel positioning, shadows blurred like `SkMaskBlurFilter`, layers composed with
//! their opacity. Every length here is in device pixels.

#![allow(clippy::many_single_char_names)] // geometry: x, y, w, h, r

use studio_canvas2d::css::Rgba;
use studio_canvas2d::font::Line;
use tiny_skia::{
    BlendMode, Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, PremultipliedColorU8, Rect, Shader, Transform,
};

/// Collects glyph outlines into a path, scaled by `.1`.
struct Sink<'a>(&'a mut PathBuilder, f32);

impl studio_canvas2d::font::OutlineSink for Sink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x * self.1, y * self.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x * self.1, y * self.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let k = self.1;
        self.0.quad_to(x1 * k, y1 * k, x * k, y * k);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let k = self.1;
        self.0.cubic_to(x1 * k, y1 * k, x2 * k, y2 * k, x * k, y * k);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// A premultiplied picture placed at a device position (`x`, `y` of its top-left pixel).
pub struct Layer {
    /// Pixels.
    pub pixmap: Pixmap,
    /// Device x of the left column.
    pub x: i32,
    /// Device y of the top row.
    pub y: i32,
}

/// `text-shadow` / `box-shadow`: offset, blur radius (device px) and colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Horizontal offset.
    pub dx: f32,
    /// Vertical offset.
    pub dy: f32,
    /// Blur radius (the standard deviation is half of it).
    pub blur: f32,
    /// Colour.
    pub color: Rgba,
}

/// The colour as a tiny-skia colour.
pub fn color(c: Rgba) -> Color {
    Color::from_rgba(c.r, c.g, c.b, c.a.clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
}

fn solid(c: Rgba) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(color(c)), anti_alias: true, ..Paint::default() }
}

/// The outlines of shaped lines (CSS px), each with its pen at (`x`, `baseline`), painted at
/// device pixel ratio `dpr`: glyph origins snapped in device space like Skia's axis-aligned
/// subpixel positioning (a quarter of a pixel across, a whole pixel down). `None` when there is
/// nothing to fill (spaces only).
pub fn glyph_path<'a>(lines: impl IntoIterator<Item = (&'a Line, f32, f32)>, dpr: f32) -> Option<tiny_skia::Path> {
    glyph_path_scaled(lines, dpr, 1.0, (0.0, 0.0))
}

/// [`glyph_path`] under `transform: scale(scale)` about `center` (device px): the glyph
/// origins are snapped after the transform, as Skia positions glyphs in device space.
pub fn glyph_path_scaled<'a>(
    lines: impl IntoIterator<Item = (&'a Line, f32, f32)>,
    dpr: f32,
    scale: f32,
    center: (f32, f32),
) -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    let k = dpr * scale;
    let (cx, cy) = center;
    for (line, x, baseline) in lines {
        let origin = |gx: f32, gy: f32| {
            let dx = cx + ((x + gx) * dpr - cx) * scale;
            let dy = cy + ((baseline + gy) * dpr - cy) * scale;
            ((dx * 4.0).round() / 4.0 / k, dy.round() / k)
        };
        line.outline(origin, &mut Sink(&mut builder, k));
    }
    builder.finish()
}

/// A drawing surface over a device rectangle.
pub struct Surface {
    /// Pixels.
    pub pixmap: Pixmap,
    /// Device position of the top-left pixel.
    pub x: i32,
    /// See `x`.
    pub y: i32,
}

impl Surface {
    /// A transparent surface covering `[x0, x1) × [y0, y1)` (device px, rounded outwards).
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let (x, y) = (x0.floor() as i32, y0.floor() as i32);
        let w = ((x1.ceil() as i32) - x).max(1) as u32;
        let h = ((y1.ceil() as i32) - y).max(1) as u32;
        Self { pixmap: Pixmap::new(w, h).expect("a non-empty surface"), x, y }
    }

    fn to_local(&self) -> Transform {
        Transform::from_translate(-self.x as f32, -self.y as f32)
    }

    /// Fills a device-space path.
    pub fn fill_path(&mut self, path: &tiny_skia::Path, c: Rgba) {
        let t = self.to_local();
        self.pixmap.fill_path(path, &solid(c), FillRule::Winding, t, None);
    }

    /// Fills a rectangle, with rounded corners when `radius > 0`.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: Rgba) {
        if let Some(path) = rect_path(x, y, w, h, radius) {
            self.fill_path(&path, c);
        }
    }

    /// Paints `path` blurred, offset and tinted: a shadow.
    pub fn shadow(&mut self, path: &tiny_skia::Path, s: Shadow) {
        let mut mask = Pixmap::new(self.pixmap.width(), self.pixmap.height()).expect("same size");
        let t = self.to_local().pre_translate(s.dx, s.dy);
        mask.fill_path(path, &solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }), FillRule::Winding, t, None);
        let (w, h) = (mask.width() as usize, mask.height() as usize);
        let mut alpha: Vec<f32> = mask.pixels().iter().map(|p| f32::from(p.alpha()) / 255.0).collect();
        blur(&mut alpha, w, h, s.blur / 2.0);
        let c = s.color;
        for (p, a) in mask.pixels_mut().iter_mut().zip(alpha) {
            let a = (a * c.a).clamp(0.0, 1.0);
            let q = |v: f32| (v * a * 255.0 + 0.5) as u8;
            *p = PremultipliedColorU8::from_rgba(q(c.r), q(c.g), q(c.b), (a * 255.0 + 0.5) as u8)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
        self.pixmap.draw_pixmap(0, 0, mask.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    /// Paints `text` with its shadows (the last one first, as CSS stacks them).
    pub fn text(&mut self, path: &tiny_skia::Path, fill: Rgba, shadows: &[Shadow]) {
        for s in shadows.iter().rev() {
            self.shadow(path, *s);
        }
        self.fill_path(path, fill);
    }

    /// The finished layer.
    pub fn into_layer(self) -> Layer {
        Layer { pixmap: self.pixmap, x: self.x, y: self.y }
    }
}

/// A rectangle path, rounded when `radius > 0`.
pub fn rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if radius <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    // a circular arc as a cubic (Skia's conic weights give the same shape within a hair)
    let k = 0.552_284_8 * r;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

/// Blurs an alpha plane in place with standard deviation `sigma`: an exact Gaussian below 2,
/// three box passes above (the approximation of `SkMaskBlurFilter` and of SVG's feGaussianBlur).
pub fn blur(alpha: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.0 {
        return;
    }
    let mut tmp = vec![0.0f32; alpha.len()];
    if sigma < 2.0 {
        let r = (sigma * 3.0).ceil() as isize;
        let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = kernel.iter().sum();
        let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
        convolve(alpha, &mut tmp, w, h, &kernel, r, true);
        convolve(&tmp, alpha, w, h, &kernel, r, false);
        return;
    }
    let d = (sigma * 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0 + 0.5).floor() as usize;
    for horizontal in [true, false] {
        let (a, b) = if d % 2 == 1 { (d / 2, d / 2) } else { (d / 2, d / 2 - 1) };
        let passes: [(usize, usize); 3] =
            if d % 2 == 1 { [(a, b), (a, b), (a, b)] } else { [(a, b), (b, a), (d / 2, d / 2)] };
        for (left, right) in passes {
            box_pass(alpha, &mut tmp, w, h, left, right, horizontal);
            alpha.copy_from_slice(&tmp);
        }
    }
}

fn convolve(src: &[f32], dst: &mut [f32], w: usize, h: usize, kernel: &[f32], r: isize, horizontal: bool) {
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let o = k as isize - r;
                let (sx, sy) = if horizontal { (x as isize + o, y as isize) } else { (x as isize, y as isize + o) };
                if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                    acc += src[sy as usize * w + sx as usize] * weight;
                }
            }
            dst[y * w + x] = acc;
        }
    }
}

/// A box filter covering `left` pixels before and `right` after each pixel (zero outside).
fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, left: usize, right: usize, horizontal: bool) {
    let size = (left + right + 1) as f32;
    let (n, lines) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    for line in 0..lines {
        let mut acc = 0.0f32;
        for i in 0..right.min(n) {
            acc += src[at(line, i)];
        }
        for i in 0..n {
            if i + right < n {
                acc += src[at(line, i + right)];
            }
            dst[at(line, i)] = acc / size;
            if i >= left {
                acc -= src[at(line, i - left)];
            }
        }
    }
}

/// Composes `layer` onto `frame` with `opacity`.
pub fn compose(frame: &mut Pixmap, layer: &Layer, opacity: f32) {
    let paint = PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, ..PixmapPaint::default() };
    frame.draw_pixmap(layer.x, layer.y, layer.pixmap.as_ref(), &paint, Transform::identity(), None);
}
