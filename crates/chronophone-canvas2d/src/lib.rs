//! Host side of the scenes' 2-D canvas (`CanvasRenderingContext2D`).
//!
//! A scene library records its drawing calls ([`Command`]); the studio rasterises them here, with
//! tiny-skia (a port of Skia's CPU rasteriser, the one Chromium uses) and the embedded faces of
//! the capsules, so that every machine produces the same pixels. Semantics follow the HTML
//! specification and, where it leaves room, Blink: paths are stored in device space as they are
//! built, gradients and stroke widths live in the user space of the transform current when the
//! path is painted, `getImageData` returns unpremultiplied RGBA.

#![allow(clippy::many_single_char_names)]

pub mod css;
pub mod font;
pub mod mask;

use std::f64::consts::{FRAC_PI_2, TAU};

use chronophone_scene_abi::canvas::{Align, Baseline, Command, Composite, Paint, Request};
use chronophone_scene_abi::{Decode, Encode};
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LinearGradient, Mask, Paint as SkPaint, PathBuilder, Pixmap, Point,
    PremultipliedColorU8, RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

use crate::font::FontSpec;

/// Handles one request from a scene library: the answer's bytes, or an error message.
/// `warn` receives the library's `console.warn` messages.
pub fn handle(request: &[u8], warn: &mut dyn FnMut(&str)) -> Result<Vec<u8>, String> {
    let request = Request::from_bytes(request).map_err(|e| format!("requête de dessin illisible : {e}"))?;
    Ok(match request {
        Request::Render { width, height, commands } => render(width, height, &commands)?,
        Request::MeasureText { font, text } => measure_text(&font, &text).to_bytes(),
        Request::Warn(message) => {
            warn(&message);
            Vec::new()
        }
    })
}

/// `measureText(text).width` with the CSS font `font`.
pub fn measure_text(font: &str, text: &str) -> f64 {
    let spec = FontSpec::parse(font).unwrap_or_else(default_font);
    f64::from(font::shape(&spec, text).width)
}

fn default_font() -> FontSpec {
    FontSpec::parse("10px sans-serif").expect("a valid default font")
}

/// Rasterises `commands` on a transparent `width` × `height` canvas: RGBA8, not premultiplied.
pub fn render(width: u32, height: u32, commands: &[Command]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let pixmap = Pixmap::new(width, height).ok_or_else(|| format!("toile {width}×{height} invalide"))?;
    let mut ctx =
        Context { pixmap, state: State::default(), stack: Vec::new(), path: PathState::default(), mask: None };
    for c in commands {
        ctx.run(c);
    }
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for p in ctx.pixmap.pixels() {
        let c = p.demultiply();
        out.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(out)
}

#[derive(Clone)]
struct State {
    transform: Transform,
    fill: Paint,
    stroke: Paint,
    line_width: f32,
    alpha: f32,
    composite: Composite,
    font: FontSpec,
    baseline: Baseline,
    align: Align,
}

impl Default for State {
    fn default() -> Self {
        Self {
            transform: Transform::identity(),
            fill: Paint::Color("#000".into()),
            stroke: Paint::Color("#000".into()),
            line_width: 1.0,
            alpha: 1.0,
            composite: Composite::SourceOver,
            font: default_font(),
            baseline: Baseline::Alphabetic,
            align: Align::Start,
        }
    }
}

/// The current path, in device space.
#[derive(Default)]
struct PathState {
    builder: PathBuilder,
    /// Start of the current subpath.
    start: Option<Point>,
    /// Current point.
    current: Option<Point>,
}

struct Context {
    pixmap: Pixmap,
    state: State,
    stack: Vec<State>,
    path: PathState,
    /// Scratch mask of the canvas' size for glyph masks, blank outside a draw.
    mask: Option<Mask>,
}

/// Cubic approximation constant of a quarter circle.
const KAPPA: f64 = 0.552_284_749_830_793_4;

impl Context {
    fn device(&self, x: f64, y: f64) -> Point {
        let mut p = [Point::from_xy(x as f32, y as f32)];
        self.state.transform.map_points(&mut p);
        p[0]
    }

    fn move_to(&mut self, x: f64, y: f64) {
        let p = self.device(x, y);
        self.path.builder.move_to(p.x, p.y);
        self.path.start = Some(p);
        self.path.current = Some(p);
    }

    /// `lineTo`, or `moveTo` when there is no subpath ("ensure there is a subpath").
    fn line_to(&mut self, x: f64, y: f64) {
        if self.path.current.is_none() {
            return self.move_to(x, y);
        }
        let p = self.device(x, y);
        self.path.builder.line_to(p.x, p.y);
        self.path.current = Some(p);
    }

    fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        if self.path.current.is_none() {
            self.move_to(cx, cy);
        }
        let (c, p) = (self.device(cx, cy), self.device(x, y));
        self.path.builder.quad_to(c.x, c.y, p.x, p.y);
        self.path.current = Some(p);
    }

    fn cubic_to(&mut self, a: [f64; 6]) {
        if self.path.current.is_none() {
            self.move_to(a[0], a[1]);
        }
        let (c1, c2, p) = (self.device(a[0], a[1]), self.device(a[2], a[3]), self.device(a[4], a[5]));
        self.path.builder.cubic_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
        self.path.current = Some(p);
    }

    fn close(&mut self) {
        if self.path.current.is_some() {
            self.path.builder.close();
            self.path.current = self.path.start;
        }
    }

    fn arc(&mut self, [x, y, r, start, end]: [f64; 5], ccw: bool) {
        if r < 0.0 {
            return;
        }
        let sweep = if ccw { -arc_sweep(start - end) } else { arc_sweep(end - start) };
        self.line_to(x + r * start.cos(), y + r * start.sin());
        if sweep == 0.0 || r == 0.0 {
            return;
        }
        let n = (sweep.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
        let step = sweep / n as f64;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let mut a0 = start;
        for _ in 0..n {
            let a1 = a0 + step;
            let (c0, s0, c1, s1) = (a0.cos(), a0.sin(), a1.cos(), a1.sin());
            self.cubic_to([
                x + r * (c0 - k * s0),
                y + r * (s0 + k * c0),
                x + r * (c1 + k * s1),
                y + r * (s1 - k * c1),
                x + r * c1,
                y + r * s1,
            ]);
            a0 = a1;
        }
    }

    fn rect(&mut self, [x, y, w, h]: [f64; 4]) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close();
        self.move_to(x, y);
    }

    fn round_rect(&mut self, [x, y, w, h, r]: [f64; 5]) {
        // one radius for the four corners, reduced when the corners would overlap
        let r = r.max(0.0).min(w.abs() / 2.0).min(h.abs() / 2.0);
        let (rx, ry) = (r * w.signum(), r * h.signum());
        let k = KAPPA;
        self.move_to(x + rx, y);
        self.line_to(x + w - rx, y);
        self.cubic_to([x + w - rx + rx * k, y, x + w, y + ry - ry * k, x + w, y + ry]);
        self.line_to(x + w, y + h - ry);
        self.cubic_to([x + w, y + h - ry + ry * k, x + w - rx + rx * k, y + h, x + w - rx, y + h]);
        self.line_to(x + rx, y + h);
        self.cubic_to([x + rx - rx * k, y + h, x, y + h - ry + ry * k, x, y + h - ry]);
        self.line_to(x, y + ry);
        self.cubic_to([x, y + ry - ry * k, x + rx - rx * k, y, x + rx, y]);
        self.close();
        self.move_to(x, y);
    }

    fn paint(&self, paint: &Paint) -> Option<SkPaint<'static>> {
        let alpha = self.state.alpha;
        let shader = match paint {
            Paint::Color(c) => {
                let c = css::parse(c)?;
                Shader::SolidColor(Color::from_rgba(c.r, c.g, c.b, c.a * alpha)?)
            }
            Paint::Linear { points: [x0, y0, x1, y1], stops } => LinearGradient::new(
                Point::from_xy(*x0 as f32, *y0 as f32),
                Point::from_xy(*x1 as f32, *y1 as f32),
                gradient_stops(stops, alpha)?,
                SpreadMode::Pad,
                self.state.transform,
            )?,
            Paint::Radial { circles: [x0, y0, r0, x1, y1, r1], stops } => RadialGradient::new(
                Point::from_xy(*x0 as f32, *y0 as f32),
                *r0 as f32,
                Point::from_xy(*x1 as f32, *y1 as f32),
                *r1 as f32,
                gradient_stops(stops, alpha)?,
                SpreadMode::Pad,
                self.state.transform,
            )?,
        };
        Some(SkPaint {
            shader,
            blend_mode: match self.state.composite {
                Composite::SourceOver => BlendMode::SourceOver,
                Composite::DestinationOut => BlendMode::DestinationOut,
            },
            anti_alias: true,
            ..SkPaint::default()
        })
    }

    /// Fills a device-space path.
    fn fill_path(&mut self, path: &tiny_skia::Path, paint: &Paint) {
        if let Some(p) = self.paint(paint) {
            self.pixmap.fill_path(path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Strokes a device-space path with the line width of the current user space.
    fn stroke_path(&mut self, path: &tiny_skia::Path, paint: &Paint) {
        let t = self.state.transform;
        let (Some(p), Some(inv)) = (self.paint(paint), t.invert()) else { return };
        let Some(user) = path.clone().transform(inv) else { return };
        let stroke = Stroke { width: self.state.line_width, ..Stroke::default() };
        self.pixmap.stroke_path(&user, &p, &stroke, t, None);
    }

    fn rect_path(&self, [x, y, w, h]: [f64; 4]) -> Option<tiny_skia::Path> {
        let (x0, x1) = (x.min(x + w), x.max(x + w));
        let (y0, y1) = (y.min(y + h), y.max(y + h));
        let r = Rect::from_ltrb(x0 as f32, y0 as f32, x1 as f32, y1 as f32)?;
        PathBuilder::from_rect(r).transform(self.state.transform)
    }

    fn text(&mut self, text: &str, [x, y]: [f64; 2], stroke: bool) {
        let line = font::shape(&self.state.font, text);
        let dx = match self.state.align {
            Align::Start | Align::Left => 0.0,
            Align::Center => -line.width / 2.0,
            Align::Right | Align::End => -line.width,
        };
        let dy = match self.state.baseline {
            Baseline::Alphabetic => 0.0,
            Baseline::Top => line.em_ascent,
            Baseline::Middle => (line.em_ascent - line.em_descent) / 2.0,
            Baseline::Bottom => -line.em_descent,
            Baseline::Hanging => line.ascent * 0.8,
            Baseline::Ideographic => -line.descent,
        };
        let t = self.state.transform.pre_translate(x as f32 + dx, y as f32 + dy);
        let mut sink = Sink(PathBuilder::new());
        let device = if t.is_translate() || t.is_identity() {
            // Skia's axis-aligned subpixel positioning: glyph origins snap to a quarter of a
            // device pixel horizontally and to whole pixels vertically
            line.outline(|gx, gy| (((t.tx + gx) * 4.0).round() / 4.0, (t.ty + gy).round()), &mut sink);
            sink.0.finish()
        } else {
            line.outline(|gx, gy| (gx, gy), &mut sink);
            sink.0.finish().and_then(|p| p.transform(t))
        };
        let Some(device) = device else { return };
        let paint = if stroke { self.state.stroke.clone() } else { self.state.fill.clone() };
        // Skia draws glyphs larger than its atlas (256 px) as paths, without the mask's gamma
        if !stroke && (t.is_translate() || t.is_identity()) && self.state.font.size <= 256.0 {
            self.fill_glyphs(&device, &paint);
        } else if stroke {
            self.stroke_path(&device, &paint);
        } else {
            self.fill_path(&device, &paint);
        }
    }

    /// Fills axis-aligned text as Skia does, through a glyph mask corrected for the text's
    /// luminance ([`mask`]).
    fn fill_glyphs(&mut self, device: &tiny_skia::Path, paint: &Paint) {
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let (Some(p), Some(cov)) = (self.paint(paint), mask::coverage(device, width, height)) else { return };
        // SkPaintPriv::ComputeLuminanceColor: a gradient counts as mid grey
        let lum = match paint {
            Paint::Color(c) => css::parse(c).map_or(0, |c| {
                let v = |x: f32| (x * 255.0).round() as u8;
                mask::luminance(v(c.r), v(c.g), v(c.b))
            }),
            _ => mask::luminance(0x7f, 0x80, 0x7f),
        };
        let table = mask::preblend(lum);
        let Some(mut scratch) = self.mask.take().or_else(|| Mask::new(width, height)) else { return };
        let data = scratch.data_mut();
        let stride = width as usize;
        let at = |x: usize, y: usize| (cov.y as usize + y) * stride + cov.x as usize + x;
        for y in 0..cov.height {
            for x in 0..cov.width {
                data[at(x, y)] = table[usize::from(cov.alpha[y * cov.width + x])];
            }
        }
        if let Some(rect) = Rect::from_xywh(cov.x as f32, cov.y as f32, cov.width as f32, cov.height as f32) {
            self.pixmap.fill_rect(rect, &p, Transform::identity(), Some(&scratch));
        }
        let data = scratch.data_mut();
        for y in 0..cov.height {
            data[at(0, y)..at(0, y) + cov.width].fill(0);
        }
        self.mask = Some(scratch);
    }

    /// `putImageData`: replaces the pixels, ignoring the transform, alpha and compositing.
    fn put_image(&mut self, at: [f64; 2], width: u32, height: u32, pixels: &[u8]) {
        let (w, h) = (i64::from(self.pixmap.width()), i64::from(self.pixmap.height()));
        let (ox, oy) = (at[0].round() as i64, at[1].round() as i64);
        let data = self.pixmap.pixels_mut();
        for row in 0..i64::from(height) {
            for col in 0..i64::from(width) {
                let (px, py) = (ox + col, oy + row);
                let k = ((row * i64::from(width) + col) * 4) as usize;
                if px < 0 || py < 0 || px >= w || py >= h || k + 3 >= pixels.len() {
                    continue;
                }
                let c =
                    tiny_skia::ColorU8::from_rgba(pixels[k], pixels[k + 1], pixels[k + 2], pixels[k + 3]).premultiply();
                data[(py * w + px) as usize] =
                    PremultipliedColorU8::from_rgba(c.red(), c.green(), c.blue(), c.alpha()).expect("premultiplied");
            }
        }
    }

    fn run(&mut self, c: &Command) {
        match c {
            Command::FillStyle(p) => set_paint(&mut self.state.fill, p),
            Command::StrokeStyle(p) => set_paint(&mut self.state.stroke, p),
            Command::LineWidth(w) => {
                if w.is_finite() && *w > 0.0 {
                    self.state.line_width = *w as f32;
                }
            }
            Command::GlobalAlpha(a) => {
                if (0.0..=1.0).contains(a) {
                    self.state.alpha = *a as f32;
                }
            }
            Command::CompositeOperation(op) => self.state.composite = *op,
            Command::Font(f) => {
                if let Some(spec) = FontSpec::parse(f) {
                    self.state.font = spec;
                }
            }
            Command::TextBaseline(b) => self.state.baseline = *b,
            Command::TextAlign(a) => self.state.align = *a,
            Command::FillRect(r) | Command::StrokeRect(r) => {
                if let Some(path) = self.rect_path(*r) {
                    if matches!(c, Command::FillRect(_)) {
                        let paint = self.state.fill.clone();
                        self.fill_path(&path, &paint);
                    } else {
                        let paint = self.state.stroke.clone();
                        self.stroke_path(&path, &paint);
                    }
                }
            }
            Command::ClearRect(r) => {
                if let Some(path) = self.rect_path(*r) {
                    let p = SkPaint { blend_mode: BlendMode::Clear, anti_alias: true, ..SkPaint::default() };
                    self.pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                }
            }
            Command::BeginPath => self.path = PathState::default(),
            Command::MoveTo([x, y]) => self.move_to(*x, *y),
            Command::LineTo([x, y]) => self.line_to(*x, *y),
            Command::QuadraticCurveTo([cx, cy, x, y]) => self.quad_to(*cx, *cy, *x, *y),
            Command::BezierCurveTo(a) => self.cubic_to(*a),
            Command::Arc(a, ccw) => self.arc(*a, *ccw),
            Command::Rect(r) => self.rect(*r),
            Command::RoundRect(r) => self.round_rect(*r),
            Command::ClosePath => self.close(),
            Command::Fill | Command::Stroke => {
                if let Some(path) = self.path.builder.clone().finish() {
                    if matches!(c, Command::Fill) {
                        let paint = self.state.fill.clone();
                        self.fill_path(&path, &paint);
                    } else {
                        let paint = self.state.stroke.clone();
                        self.stroke_path(&path, &paint);
                    }
                }
            }
            Command::FillText(t, at) => self.text(t, *at, false),
            Command::StrokeText(t, at) => self.text(t, *at, true),
            Command::Save => self.stack.push(self.state.clone()),
            Command::Restore => {
                if let Some(s) = self.stack.pop() {
                    self.state = s;
                }
            }
            Command::Translate([x, y]) => {
                self.state.transform = self.state.transform.pre_translate(*x as f32, *y as f32);
            }
            Command::Rotate(a) => {
                let (s, c) = (a.sin() as f32, a.cos() as f32);
                self.state.transform = self.state.transform.pre_concat(Transform::from_row(c, s, -s, c, 0.0, 0.0));
            }
            Command::Scale([x, y]) => self.state.transform = self.state.transform.pre_scale(*x as f32, *y as f32),
            Command::PutImage { at, width, height, pixels } => self.put_image(*at, *width, *height, pixels),
        }
    }
}

/// An invalid colour leaves the style unchanged, as in a browser.
fn set_paint(slot: &mut Paint, p: &Paint) {
    if let Paint::Color(c) = p
        && css::parse(c).is_none()
    {
        return;
    }
    p.clone_into(slot);
}

/// The sweep of an arc going forward by `delta` radians: a full turn when `delta` ≥ 2π.
fn arc_sweep(delta: f64) -> f64 {
    if delta >= TAU { TAU } else { delta.rem_euclid(TAU) }
}

fn gradient_stops(stops: &[(f64, String)], alpha: f32) -> Option<Vec<GradientStop>> {
    let v: Vec<GradientStop> = stops
        .iter()
        .filter_map(|(offset, color)| {
            let c = css::parse(color)?;
            Some(GradientStop::new(*offset as f32, Color::from_rgba(c.r, c.g, c.b, c.a * alpha)?))
        })
        .collect();
    // a gradient without stops paints nothing
    (!v.is_empty()).then_some(v)
}

struct Sink(PathBuilder);

impl rustybuzz::ttf_parser::OutlineBuilder for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
