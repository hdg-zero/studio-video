//! The runtime's three.js building blocks (port of `helpers.ts`): point clouds, text sprites,
//! progressive lines, starfields. All deterministic: randomness comes from an explicit [`Rng`].

use crate::canvas::{Baseline, Canvas};
use crate::geometry::{Attribute, BufferGeometry};
use crate::js::{PI, acos, ceil, cos, floor, sin};
use crate::math::{Rng, clamp01};
use crate::math3d::Color;
use crate::world::{Blending, Material, Obj, Tex, Texture, World};

/// Soft round sprite: makes points render as glowing discs instead of squares (one per world).
pub fn dot_texture(w: &mut World) -> Tex {
    if let Some(t) = w.dot_texture {
        return t;
    }
    let mut ctx = Canvas::new(64, 64);
    let mut g = ctx.create_radial_gradient(32.0, 32.0, 0.0, 32.0, 32.0, 32.0);
    g.add_color_stop(0.0, "rgba(255,255,255,1)");
    g.add_color_stop(0.3, "rgba(255,255,255,.7)");
    g.add_color_stop(1.0, "rgba(255,255,255,0)");
    ctx.fill_style(g);
    ctx.fill_rect(0.0, 0.0, 64.0, 64.0);
    let t = w.texture(Texture::canvas(ctx.image()));
    w.dot_texture = Some(t);
    t
}

/// Additive point material using [`dot_texture`].
pub fn points_material(w: &mut World, color: impl Into<Color>, size: f64, opacity: f64) -> Material {
    let map = dot_texture(w);
    Material {
        color: color.into(),
        size,
        map: Some(map),
        transparent: true,
        opacity,
        depth_write: false,
        blending: Blending::Additive,
        ..Material::points()
    }
}

/// Point cloud from a flat `[x, y, z, …]` array (`makePoints`); not attached.
pub fn make_points(w: &mut World, positions: Vec<f32>, color: impl Into<Color>, size: f64, opacity: f64) -> Obj {
    let geometry = BufferGeometry { position: Attribute::new(positions, 3), ..BufferGeometry::default() };
    let material = points_material(w, color, size, opacity);
    w.points(geometry, material)
}

/// Options of [`text_sprite`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpriteOptions {
    /// CSS colour.
    pub color: String,
    /// CSS font shorthand; the face must be one of the capsule's fonts.
    pub font: String,
    /// World height of the sprite.
    pub scale: f64,
}

impl Default for TextSpriteOptions {
    fn default() -> Self {
        Self { color: "#e8f1ff".to_owned(), font: "600 64px \"Space Grotesk\"".to_owned(), scale: 1.0 }
    }
}

/// A text label living in 3D space (`textSprite`); not attached.
pub fn text_sprite(w: &mut World, text: &str, opts: &TextSpriteOptions) -> Obj {
    let h = 90.0;
    let mut ctx = Canvas::new(300, 150);
    ctx.font(&opts.font);
    let width = ceil(ctx.measure_text(text).width) + 20.0;
    ctx.set_size(width as u32, h as u32);
    ctx.font(&opts.font);
    ctx.fill_style(opts.color.as_str());
    ctx.text_baseline(Baseline::Middle);
    ctx.fill_text(text, 10.0, h / 2.0);
    let map = w.texture(Texture::canvas(ctx.image()));
    let sprite = w.sprite(Material { map: Some(map), transparent: true, depth_write: false, ..Material::sprite() });
    w[sprite].scale.set(width / h * opts.scale, opts.scale, 1.0);
    sprite
}

/// Options of [`sample_points`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleOptions {
    /// Canvas width.
    pub width: u32,
    /// Canvas height.
    pub height: u32,
    /// World width of the sampled area.
    pub size_x: f64,
    /// World height of the sampled area.
    pub size_y: f64,
    /// Depth jitter.
    pub depth: f64,
}

impl Default for SampleOptions {
    fn default() -> Self {
        Self { width: 256, height: 256, size_x: 4.0, size_y: 4.0, depth: 0.15 }
    }
}

/// Point cloud of anything drawn on a 2D canvas (`samplePoints`): `count` points where the
/// drawing is opaque; morph between two clouds by lerping their arrays.
pub fn sample_points(
    draw: impl FnOnce(&mut Canvas, f64, f64),
    count: usize,
    rng: &mut Rng,
    opts: &SampleOptions,
) -> Vec<f32> {
    let (width, height) = (opts.width, opts.height);
    let mut ctx = Canvas::new(width, height);
    ctx.fill_style("#fff");
    draw(&mut ctx, f64::from(width), f64::from(height));
    let data = ctx.image().data;
    let mut out = vec![0.0f32; count * 3];
    let mut n = 0;
    let (wf, hf) = (f64::from(width), f64::from(height));
    let mut i = 0;
    while i < count * 30 && n < count {
        let px = floor(rng.next() * wf);
        let py = floor(rng.next() * hf);
        let k = ((py * wf + px) as usize) * 4 + 3;
        if data.get(k).copied().unwrap_or(0) > 128 {
            out[n * 3] = ((px / wf - 0.5) * opts.size_x) as f32;
            out[n * 3 + 1] = (-(py / hf - 0.5) * opts.size_y) as f32;
            out[n * 3 + 2] = ((rng.next() - 0.5) * opts.depth) as f32;
            n += 1;
        }
        i += 1;
    }
    out
}

/// Line segments drawn progressively ([`draw_lines`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawLines {
    /// The `LineSegments`.
    pub lines: Obj,
    vertices: usize,
}

impl DrawLines {
    /// Reveals the fraction `k ∈ [0, 1]` of the segments.
    pub fn reveal(&self, w: &mut World, k: f64) -> Obj {
        let n = floor(self.vertices as f64 * clamp01(k) / 2.0) * 2.0;
        w.geo(self.lines).set_draw_range(0, n as usize);
        self.lines
    }
}

/// Line segments attached to `parent`, to reveal progressively (`drawLines`).
pub fn draw_lines(w: &mut World, parent: Obj, segments: &[f64], color: impl Into<Color>, opacity: f64) -> DrawLines {
    let geometry = BufferGeometry { position: Attribute::from_f64(segments, 3), ..BufferGeometry::default() };
    let lines = w.line_segments(
        geometry,
        Material { color: color.into(), transparent: true, opacity, ..Material::line_basic() },
    );
    w.add(parent, lines);
    DrawLines { lines, vertices: segments.len() / 3 }
}

/// Appends a horizontal circle (as line segments) of radius `r` at height `y` (`circleSegments`).
pub fn circle_segments(out: &mut Vec<f64>, r: f64, y: f64, n: usize, cx: f64, cz: f64) {
    for i in 0..n {
        let a = i as f64 / n as f64 * PI * 2.0;
        let b = (i + 1) as f64 / n as f64 * PI * 2.0;
        out.extend([cx + cos(a) * r, y, cz + sin(a) * r, cx + cos(b) * r, y, cz + sin(b) * r]);
    }
}

/// Random points on a spherical shell, e.g. a background starfield (`starfield`).
pub fn starfield(count: usize, rng: &mut Rng, min_radius: f64, max_radius: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; count * 3];
    for i in 0..count {
        let r = min_radius + rng.next() * (max_radius - min_radius);
        let a = rng.next() * PI * 2.0;
        let b = acos(2.0 * rng.next() - 1.0);
        out[i * 3] = (r * sin(b) * cos(a)) as f32;
        out[i * 3 + 1] = (r * cos(b)) as f32;
        out[i * 3 + 2] = (r * sin(b) * sin(a)) as f32;
    }
    out
}
