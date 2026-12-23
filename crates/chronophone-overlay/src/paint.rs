//! Rasterisation of the overlays with tiny-skia, as Skia paints them in Chromium: glyph outlines
//! with subpixel positioning, shadows blurred like `SkMaskBlurFilter`, layers composed with
//! their opacity. Every length here is in device pixels.

#![allow(clippy::many_single_char_names)] // geometry: x, y, w, h, r

use chronophone_canvas2d::css::Rgba;
use chronophone_canvas2d::font::Line;
use tiny_skia::{
    BlendMode, Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, PremultipliedColorU8, Rect, Shader, Transform,
};

/// Collects glyph outlines into a path, scaled by `.1`.
struct Sink<'a>(&'a mut PathBuilder, f32);

impl chronophone_canvas2d::font::OutlineSink for Sink<'_> {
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

    /// Strokes a device-space path `width` wide, with round joins and caps.
    pub fn stroke_path(&mut self, path: &tiny_skia::Path, c: Rgba, width: f32) {
        let t = self.to_local();
        let stroke = tiny_skia::Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..tiny_skia::Stroke::default()
        };
        self.pixmap.stroke_path(path, &solid(c), &stroke, t, None);
    }

    /// Fills a device-space path with a vertical linear gradient (colours interpolated
    /// premultiplied, as CSS gradients are).
    pub fn gradient_path(&mut self, path: &tiny_skia::Path, (y0, c0): (f32, Rgba), (y1, c1): (f32, Rgba)) {
        let t = self.to_local();
        let Some(shader) = tiny_skia::LinearGradient::new(
            tiny_skia::Point::from_xy(0.0, y0),
            tiny_skia::Point::from_xy(0.0, y1),
            vec![tiny_skia::GradientStop::new(0.0, color(c0)), tiny_skia::GradientStop::new(1.0, color(c1))],
            tiny_skia::SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return self.fill_path(path, c0);
        };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        self.pixmap.fill_path(path, &paint, FillRule::Winding, t, None);
    }

    /// Fills a rectangle, with rounded corners when `radius > 0`.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: Rgba) {
        if let Some(path) = rect_path(x, y, w, h, radius) {
            self.fill_path(&path, c);
        }
    }

    /// Paints `path` blurred, offset and tinted: a shadow.
    pub fn shadow(&mut self, path: &tiny_skia::Path, s: Shadow) {
        self.shadow_outside(path, s, false);
    }

    /// A blurred shadow of `path`; with `outside`, only where the path itself is not (CSS
    /// `box-shadow`, which never shows through a translucent box).
    pub fn shadow_outside(&mut self, path: &tiny_skia::Path, s: Shadow, outside: bool) {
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
        if outside {
            let mut clip = tiny_skia::Mask::new(mask.width(), mask.height()).expect("same size");
            clip.fill_path(path, FillRule::Winding, true, self.to_local());
            clip.invert();
            mask.apply_mask(&clip);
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

/// Darkens `frame` by a black veil of per-pixel coverage `alpha` (the frame's size), rounded to
/// nearest as tiny-skia's float pipeline does for a black source over an opaque picture.
pub fn darken(frame: &mut Pixmap, alpha: &[u8]) {
    for (p, &a) in frame.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
        let k = 255 - u16::from(a);
        for c in &mut p[..3] {
            let v = u16::from(*c) * k + 128;
            *c = ((v + (v >> 8)) >> 8) as u8;
        }
    }
}

/// The four source pixels around `centre` (a position in source pixels) and their weights: the
/// cubic of tiny-skia's `FilterQuality::Bicubic` (Mitchell, B = C = 1/3), clamped at the edges.
fn cubic_taps(centre: f32, len: usize) -> ([usize; 4], [f32; 4]) {
    let near = |t: f32| (((27.0 - 21.0 * t) * t + 9.0) * t + 1.0) / 18.0;
    let far = |t: f32| t * t * (7.0 * t - 6.0) / 18.0;
    let first = (centre + 0.5).floor();
    let f = centre + 0.5 - first;
    let at = |k: f32| (first + k).clamp(0.0, (len - 1) as f32) as usize;
    ([at(-2.0), at(-1.0), at(0.0), at(1.0)], [far(1.0 - f), near(1.0 - f), near(f), far(f)])
}

/// Draws `pic` over `frame` scaled by `(sx, sy)` then moved by `(tx, ty)`, with tiny-skia's bicubic
/// filter done in two passes (rows, then columns): four samples per pixel and direction instead of
/// sixteen per pixel, for the same picture within a level of rounding.
pub fn draw_bicubic(frame: &mut Pixmap, pic: &Pixmap, (sx, sy): (f32, f32), (tx, ty): (f32, f32)) {
    if sx == 1.0 && sy == 1.0 {
        // nothing to filter: tiny-skia copies the nearest pixels
        let t = Transform::from_translate(tx, ty);
        frame.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint::default(), t, None);
        return;
    }
    let (pw, ph) = (pic.width() as usize, pic.height() as usize);
    let (fw, fh) = (frame.width() as usize, frame.height() as usize);
    // destination pixels whose centre falls inside the picture
    let span = |scale: f32, offset: f32, src: usize, dst: usize| {
        let edge = |x: f32| (x - 0.5).ceil().clamp(0.0, dst as f32) as usize;
        edge(offset)..edge(src as f32 * scale + offset)
    };
    let (columns, lines) = (span(sx, tx, pw, fw), span(sy, ty, ph, fh));
    if columns.is_empty() || lines.is_empty() {
        return;
    }
    let taps: Vec<([usize; 4], [f32; 4])> =
        columns.clone().map(|x| cubic_taps((x as f32 + 0.5 - tx) / sx, pw)).collect();
    let source = pic.data().as_chunks::<4>().0;
    // the last four source rows scaled horizontally, by index modulo 4
    let mut rows: [(usize, Vec<[f32; 4]>); 4] = std::array::from_fn(|_| (usize::MAX, vec![[0.0; 4]; taps.len()]));
    let target = frame.data_mut().as_chunks_mut::<4>().0;
    for y in lines {
        let (at, weights) = cubic_taps((y as f32 + 0.5 - ty) / sy, ph);
        for r in at {
            let (index, row) = &mut rows[r % 4];
            if *index == r {
                continue;
            }
            *index = r;
            let line = &source[r * pw..(r + 1) * pw];
            for (out, (xs, ws)) in row.iter_mut().zip(&taps) {
                let (a, b, c, d) = (line[xs[0]], line[xs[1]], line[xs[2]], line[xs[3]]);
                *out = std::array::from_fn(|i| {
                    f32::from(a[i]) * ws[0]
                        + f32::from(b[i]) * ws[1]
                        + f32::from(c[i]) * ws[2]
                        + f32::from(d[i]) * ws[3]
                });
            }
        }
        let [a, b, c, d] = at.map(|r| &rows[r % 4].1);
        let out = &mut target[y * fw + columns.start..y * fw + columns.end];
        for (x, p) in out.iter_mut().enumerate() {
            let v: [f32; 4] = std::array::from_fn(|i| {
                a[x][i] * weights[0] + b[x][i] * weights[1] + c[x][i] * weights[2] + d[x][i] * weights[3]
            });
            // the filter overshoots on both sides
            let behind = 1.0 - v[3].clamp(0.0, 255.0) / 255.0;
            *p = std::array::from_fn(|i| (f32::from(p[i]) * behind + v[i].clamp(0.0, 255.0) + 0.5) as u8);
        }
    }
}

/// Composes `layer` onto `frame` with `opacity`.
pub fn compose(frame: &mut Pixmap, layer: &Layer, opacity: f32) {
    let paint = PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, ..PixmapPaint::default() };
    frame.draw_pixmap(layer.x, layer.y, layer.pixmap.as_ref(), &paint, Transform::identity(), None);
}

/// A drawing operation of a layer, in device px.
pub enum Op {
    /// A filled path.
    Fill(tiny_skia::Path, Rgba),
    /// Text: the glyphs' path, its colour and its shadows.
    Text(tiny_skia::Path, Rgba, Vec<Shadow>),
    /// A blurred shadow of a path (`drop-shadow`, text).
    Shadow(tiny_skia::Path, Shadow),
    /// A `box-shadow`: the blurred shadow of a path, outside the path only.
    BoxShadow(tiny_skia::Path, Shadow),
    /// A stroked path: width (device px), round joins and caps.
    Stroke(tiny_skia::Path, Rgba, f32),
    /// A filled path with a vertical gradient from `top` to `bottom` (device y).
    Gradient(tiny_skia::Path, (f32, Rgba), (f32, Rgba)),
}

impl Op {
    fn bounds(&self) -> (Rect, &[Shadow], f32) {
        match self {
            Op::Fill(p, _) | Op::Gradient(p, _, _) => (p.bounds(), &[], 0.0),
            Op::Text(p, _, s) => (p.bounds(), s, 0.0),
            Op::Shadow(p, s) | Op::BoxShadow(p, s) => (p.bounds(), std::slice::from_ref(s), 0.0),
            Op::Stroke(p, _, w) => (p.bounds(), &[], *w / 2.0),
        }
    }
}

/// Paints `ops` into a layer just large enough for them (shadows included); `None` when there is
/// nothing to paint.
pub fn render(ops: &[Op]) -> Option<Layer> {
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for op in ops {
        let (b, shadows, grow) = op.bounds();
        let (mut x0, mut y0, mut x1, mut y1) = (b.left() - grow, b.top() - grow, b.right() + grow, b.bottom() + grow);
        for s in shadows {
            let reach = 1.5 * s.blur + 2.0;
            x0 = x0.min(b.left() + s.dx - reach);
            y0 = y0.min(b.top() + s.dy - reach);
            x1 = x1.max(b.right() + s.dx + reach);
            y1 = y1.max(b.bottom() + s.dy + reach);
        }
        let (x0, y0, x1, y1) = (x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0);
        bounds = Some(bounds.map_or((x0, y0, x1, y1), |(a, b, c, d)| (a.min(x0), b.min(y0), c.max(x1), d.max(y1))));
    }
    let (x0, y0, x1, y1) = bounds?;
    let mut surface = Surface::new(x0, y0, x1, y1);
    for op in ops {
        match op {
            Op::Fill(p, c) => surface.fill_path(p, *c),
            Op::Text(p, c, s) => surface.text(p, *c, s),
            Op::Shadow(p, s) => surface.shadow(p, *s),
            Op::BoxShadow(p, s) => surface.shadow_outside(p, *s, true),
            Op::Stroke(p, c, w) => surface.stroke_path(p, *c, *w),
            Op::Gradient(p, a, b) => surface.gradient_path(p, *a, *b),
        }
    }
    Some(surface.into_layer())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with gradients, hard edges and transparency.
    fn picture(w: u32, h: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        for (i, px) in p.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let edge = if (x / 7 + y / 5) % 2 == 0 { 255 } else { 20 };
            let a = if x > w / 2 && y > h / 2 { (x * 3 + y) as u8 } else { 255 };
            *px = tiny_skia::ColorU8::from_rgba((x * 255 / w) as u8, edge, (y * 255 / h) as u8, a).premultiply();
        }
        p
    }

    fn background(w: u32, h: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(40, 90, 160, 255));
        p
    }

    #[test]
    fn bicubic_matches_tiny_skia() {
        let pic = picture(301, 203);
        for (scale, tx, ty) in
            [(0.61, -3.3, -7.9), (1.37, -80.25, -31.5), (0.4, 40.0, 60.7), (1.0, 0.0, 0.0), (1.0, -2.5, 3.0)]
        {
            let (mut fast, mut reference) = (background(320, 180), background(320, 180));
            draw_bicubic(&mut fast, &pic, (scale, scale), (tx, ty));
            let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..PixmapPaint::default() };
            let t = Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);
            reference.draw_pixmap(0, 0, pic.as_ref(), &paint, t, None);
            let worst = fast.data().iter().zip(reference.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 1, "scale {scale}: {worst} levels apart");
        }
    }

    #[test]
    fn darken_matches_a_black_layer() {
        // every coverage over every level
        let (mut fast, mut reference) = (Pixmap::new(256, 256).unwrap(), Pixmap::new(256, 256).unwrap());
        for p in [&mut fast, &mut reference] {
            for (i, px) in p.pixels_mut().iter_mut().enumerate() {
                let v = (i % 256) as u8;
                *px = tiny_skia::ColorU8::from_rgba(v, 255 - v, v / 2, 255).premultiply();
            }
        }
        let alpha: Vec<u8> = (0..256 * 256).map(|i| (i / 256) as u8).collect();
        let mut veil = Pixmap::new(256, 256).unwrap();
        for (px, &a) in veil.pixels_mut().iter_mut().zip(&alpha) {
            *px = tiny_skia::ColorU8::from_rgba(0, 0, 0, a).premultiply();
        }
        darken(&mut fast, &alpha);
        compose(&mut reference, &Layer { pixmap: veil, x: 0, y: 0 }, 1.0);
        let worst = fast.data().iter().zip(reference.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert_eq!(worst, 0);
    }
}
