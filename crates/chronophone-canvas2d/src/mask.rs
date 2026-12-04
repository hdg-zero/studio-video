//! Glyph masks as Chromium draws canvas text on Linux.
//!
//! Skia renders axis-aligned text through glyph masks: FreeType computes the exact area of each
//! pixel covered by the outline, and the mask then goes through Skia's "pre-blend" table, which
//! corrects coverage for the text's luminance (`SkTMaskGamma`, gamma 1.2 and contrast 0.2, the
//! values Chromium builds Skia with on Linux). Filling the outline as an ordinary path (tiny-skia's
//! supersampled anti-aliasing) gives thinner, lighter glyphs: about 15 % fewer pixels above half
//! coverage on 30 px monospace text, which changes what `samplePoints` picks on text.

use tiny_skia::{Path, PathSegment, Point};

/// `SK_GAMMA_EXPONENT` in Chromium's Linux build.
const GAMMA: f32 = 1.2;
/// `SK_GAMMA_CONTRAST` in Chromium's Linux build.
const CONTRAST: f32 = 0.2;
/// Largest distance between a curve and its flattening, in pixels.
const TOLERANCE: f32 = 0.02;

/// Exact-area coverage of a filled outline (non-zero winding).
pub struct Coverage {
    /// Left column, in device pixels.
    pub x: i32,
    /// Top row, in device pixels.
    pub y: i32,
    /// Width of [`Coverage::alpha`].
    pub width: usize,
    /// Height of [`Coverage::alpha`].
    pub height: usize,
    /// Coverage of each pixel, 0 to 255, rows from the top.
    pub alpha: Vec<u8>,
}

/// Signed-area accumulation (the algorithm of FreeType's smooth rasteriser and of font-rs).
struct Accumulator {
    width: usize,
    height: usize,
    acc: Vec<f32>,
}

impl Accumulator {
    fn line(&mut self, p0: Point, p1: Point) {
        if p0.y == p1.y {
            return;
        }
        let (dir, p0, p1) = if p0.y < p1.y { (1.0, p0, p1) } else { (-1.0, p1, p0) };
        let dxdy = (p1.x - p0.x) / (p1.y - p0.y);
        let mut x = p0.x;
        let y_start = p0.y.max(0.0);
        if p0.y < 0.0 {
            x -= p0.y * dxdy;
        }
        let row_end = (p1.y.ceil().max(0.0) as usize).min(self.height);
        let stride = self.width + 2;
        for y in (y_start as usize)..row_end {
            let row = &mut self.acc[y * stride..(y + 1) * stride];
            let yf = y as f32;
            let dy = (yf + 1.0).min(p1.y) - yf.max(p0.y);
            let x_next = x + dxdy * dy;
            let d = dy * dir;
            let (x0, x1) = if x < x_next { (x, x_next) } else { (x_next, x) };
            let (x0, x1) = (x0.max(0.0), x1.max(0.0));
            let x0_floor = x0.floor();
            let x0i = x0_floor as usize;
            let x1_ceil = x1.ceil();
            let x1i = x1_ceil as usize;
            let at = |i: usize| i.min(stride - 1);
            if x1i <= x0i + 1 {
                // in f32 as the original accumulator: `f32::midpoint` computes in f64 and can round
                // the other way, which moves a coverage value by one step
                #[allow(clippy::manual_midpoint)]
                let xmf = 0.5 * (x + x_next) - x0_floor;
                row[at(x0i)] += d - d * xmf;
                row[at(x0i + 1)] += d * xmf;
            } else {
                let s = (x1 - x0).recip();
                let x0f = x0 - x0_floor;
                let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
                let x1f = x1 - x1_ceil + 1.0;
                let am = 0.5 * s * x1f * x1f;
                row[at(x0i)] += d * a0;
                if x1i == x0i + 2 {
                    row[at(x0i + 1)] += d * (1.0 - a0 - am);
                } else {
                    let a1 = s * (1.5 - x0f);
                    row[at(x0i + 1)] += d * (a1 - a0);
                    for xi in x0i + 2..x1i - 1 {
                        row[at(xi)] += d * s;
                    }
                    let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                    row[at(x1i - 1)] += d * (1.0 - a2 - am);
                }
                row[at(x1i)] += d * am;
            }
            x = x_next;
        }
    }
}

fn pieces(deviation: f32) -> usize {
    // a parabola's distance to its chord is a quarter of its second difference
    ((deviation / (4.0 * TOLERANCE)).sqrt().ceil() as usize).clamp(1, 100)
}

fn lerp(a: Point, b: Point, t: f32) -> Point {
    Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// The coverage of `path` (device pixels), clipped to `width` × `height`; `None` when nothing
/// is covered.
pub fn coverage(path: &Path, width: u32, height: u32) -> Option<Coverage> {
    let b = path.bounds();
    let left = (b.left().floor() as i32).max(0);
    let top = (b.top().floor() as i32).max(0);
    let right = (b.right().ceil() as i32).min(width as i32);
    let bottom = (b.bottom().ceil() as i32).min(height as i32);
    if right <= left || bottom <= top {
        return None;
    }
    let (w, h) = ((right - left) as usize, (bottom - top) as usize);
    let mut acc = Accumulator { width: w, height: h, acc: vec![0.0; (w + 2) * h] };
    let origin = Point::from_xy(left as f32, top as f32);
    let local = |p: Point| Point::from_xy(p.x - origin.x, p.y - origin.y);
    let (mut start, mut last) = (Point::zero(), Point::zero());
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                acc.line(last, start);
                start = local(p);
                last = start;
            }
            PathSegment::LineTo(p) => {
                let p = local(p);
                acc.line(last, p);
                last = p;
            }
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (local(c), local(p));
                let dev = Point::from_xy(last.x - 2.0 * c.x + p.x, last.y - 2.0 * c.y + p.y).length();
                let n = pieces(dev);
                let p0 = last;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let q = lerp(lerp(p0, c, t), lerp(c, p, t), t);
                    acc.line(last, q);
                    last = q;
                }
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let (c1, c2, p) = (local(c1), local(c2), local(p));
                let d1 = Point::from_xy(last.x - 2.0 * c1.x + c2.x, last.y - 2.0 * c1.y + c2.y).length();
                let d2 = Point::from_xy(c1.x - 2.0 * c2.x + p.x, c1.y - 2.0 * c2.y + p.y).length();
                let n = pieces(1.5 * d1.max(d2));
                let p0 = last;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let (a, b, c) = (lerp(p0, c1, t), lerp(c1, c2, t), lerp(c2, p, t));
                    let q = lerp(lerp(a, b, t), lerp(b, c, t), t);
                    acc.line(last, q);
                    last = q;
                }
            }
            PathSegment::Close => {
                acc.line(last, start);
                last = start;
            }
        }
    }
    acc.line(last, start);
    let stride = w + 2;
    let mut alpha = vec![0u8; w * h];
    for y in 0..h {
        let mut sum = 0.0f32;
        for x in 0..w {
            sum += acc.acc[y * stride + x];
            alpha[y * w + x] = (sum.abs().min(1.0) * 255.0).round() as u8;
        }
    }
    Some(Coverage { x: left, y: top, width: w, height: h, alpha })
}

fn to_luma(v: f32) -> f32 {
    v.powf(GAMMA)
}

fn from_luma(v: f32) -> f32 {
    v.powf(GAMMA.recip())
}

/// Luminance of an sRGB colour in Skia's gamma space (`SkColorSpaceLuminance::computeLuminance`),
/// 0 to 255.
pub fn luminance(r: u8, g: u8, b: u8) -> u8 {
    let c = |v: u8| to_luma(f32::from(v) / 255.0);
    let luma = c(r) * 0.2126 + c(g) * 0.7152 + c(b) * 0.0722;
    (from_luma(luma) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The pre-blend table of text of luminance `lum` (`SkTMaskGamma<3, 3, 3>`: the luminance keeps
/// its 3 high bits, `SkTMaskGamma_build_correcting_lut`).
pub fn preblend(lum: u8) -> [u8; 256] {
    let bits = lum >> 5;
    // CanonicalColor: the 3 bits replicated over 8
    let canonical = (bits << 5) | (bits << 2) | (bits >> 1);
    let src = f32::from(canonical) / 255.0;
    let lin_src = to_luma(src);
    let dst = 1.0 - src;
    let lin_dst = to_luma(dst);
    let contrast = CONTRAST * lin_dst;
    let mut table = [0u8; 256];
    for (i, out) in table.iter_mut().enumerate() {
        let raw = i as f32 / 255.0;
        let srca = raw + (1.0 - raw) * contrast * raw;
        let value = if (src - dst).abs() < 1.0 / 256.0 {
            srca
        } else {
            let lin_out = lin_src * srca + (1.0 - srca) * lin_dst;
            (from_luma(lin_out) - dst) / (src - dst)
        };
        *out = (255.0 * value).round().clamp(0.0, 255.0) as u8;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::PathBuilder;

    #[test]
    fn coverage_is_the_covered_area() {
        // a square from (1.5, 1.25) to (3.5, 3.25): half columns at the sides, quarter rows
        let path = PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(1.5, 1.25, 3.5, 3.25).unwrap());
        let c = coverage(&path, 8, 8).unwrap();
        assert_eq!((c.x, c.y, c.width, c.height), (1, 1, 3, 3));
        let row = |y: usize| &c.alpha[y * 3..y * 3 + 3];
        assert_eq!(row(0), [96, 191, 96]);
        assert_eq!(row(1), [128, 255, 128]);
        assert_eq!(row(2), [32, 64, 32]);
        // curves: a disc covers its area
        let disc = coverage(&PathBuilder::from_circle(4.0, 4.0, 3.0).unwrap(), 8, 8).unwrap();
        let total: f32 = disc.alpha.iter().map(|&a| f32::from(a) / 255.0).sum();
        assert!((total - std::f32::consts::PI * 9.0).abs() < 0.15, "{total}");
        // non-zero winding: a contour drawn twice is not darker inside
        let mut b = PathBuilder::new();
        b.push_circle(4.0, 4.0, 3.0);
        b.push_circle(4.0, 4.0, 3.0);
        let twice = coverage(&b.finish().unwrap(), 8, 8).unwrap();
        assert_eq!(twice.alpha[3 * twice.width + 3], 255);
    }

    #[test]
    fn white_text_follows_the_gamma_and_dark_text_the_contrast() {
        let white = preblend(luminance(255, 255, 255));
        assert_eq!((white[0], white[255]), (0, 255));
        assert_eq!(white[128], (255.0 * (128.0f32 / 255.0).powf(1.0 / 1.2)).round() as u8);
        let black = preblend(luminance(0, 0, 0));
        assert_eq!((black[0], black[255]), (0, 255));
        // black text, on the white background Skia assumes: the contrast boost and the gamma
        // nearly cancel at half coverage (1 - (1 - 0.552)^(1/1.2))
        assert_eq!(black[128], 124);
        assert!(white.windows(2).all(|w| w[0] <= w[1]) && black.windows(2).all(|w| w[0] <= w[1]));
    }
}
