//! `CanvasRenderingContext2D`, the subset the scenes use: the calls are recorded and the host
//! rasterises them (same rasteriser and fonts everywhere) when the pixels are needed.

use std::cell::RefCell;

pub use chronophone_scene_abi::canvas::{Align, Baseline, Composite};
use chronophone_scene_abi::canvas::{Command, Paint, Request};
use chronophone_scene_abi::{Decode, Encode};

use crate::world::Image;

type HostFn = Box<dyn Fn(&[u8]) -> Result<Vec<u8>, String>>;

thread_local! {
    static HOST: RefCell<Option<HostFn>> = const { RefCell::new(None) };
}

/// Installs the host's callback for this thread (done by the studio before building a capsule).
pub fn set_host(f: impl Fn(&[u8]) -> Result<Vec<u8>, String> + 'static) {
    HOST.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

fn call(request: &Request) -> Vec<u8> {
    HOST.with(|h| {
        let h = h.borrow();
        let f = h.as_ref().expect("dessin 2D indisponible : aucun hôte n'est installé (set_host)");
        f(&request.to_bytes()).unwrap_or_else(|e| panic!("dessin 2D : {e}"))
    })
}

/// `console.warn(message)`: goes to the studio's log.
pub fn warn(message: &str) {
    let has_host = HOST.with(|h| h.borrow().is_some());
    if has_host {
        call(&Request::Warn(message.to_owned()));
    } else {
        eprintln!("{message}");
    }
}

/// A gradient being built (`createLinearGradient`, `createRadialGradient`).
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient(Paint);

impl Gradient {
    /// `addColorStop(offset, color)`.
    pub fn add_color_stop(&mut self, offset: f64, color: &str) {
        match &mut self.0 {
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => stops.push((offset, color.to_owned())),
            Paint::Color(_) => unreachable!("a gradient"),
        }
    }
}

/// What `fillStyle` and `strokeStyle` accept.
pub trait IntoPaint {
    /// The paint.
    fn into_paint(self) -> Paint;
}
impl IntoPaint for &str {
    fn into_paint(self) -> Paint {
        Paint::Color(self.to_owned())
    }
}
impl IntoPaint for String {
    fn into_paint(self) -> Paint {
        Paint::Color(self)
    }
}
impl IntoPaint for &Gradient {
    fn into_paint(self) -> Paint {
        self.0.clone()
    }
}
impl IntoPaint for Gradient {
    fn into_paint(self) -> Paint {
        self.0
    }
}

/// `document.createElement('canvas').getContext('2d')`.
#[derive(Debug, Clone, PartialEq)]
pub struct Canvas {
    /// `canvas.width`.
    pub width: u32,
    /// `canvas.height`.
    pub height: u32,
    commands: Vec<Command>,
    font: String,
}

/// `TextMetrics`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    /// `width`.
    pub width: f64,
}

impl Canvas {
    /// A transparent canvas of `width` × `height` pixels (300 × 150 is the browser's default).
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, commands: Vec::new(), font: "10px sans-serif".to_owned() }
    }

    /// `canvas.width = w; canvas.height = h`: resizing clears the canvas and resets the state.
    pub fn set_size(&mut self, width: u32, height: u32) {
        *self = Self::new(width, height);
    }

    fn push(&mut self, c: Command) -> &mut Self {
        self.commands.push(c);
        self
    }

    /// `fillStyle = …`.
    pub fn fill_style(&mut self, p: impl IntoPaint) -> &mut Self {
        self.push(Command::FillStyle(p.into_paint()))
    }
    /// `strokeStyle = …`.
    pub fn stroke_style(&mut self, p: impl IntoPaint) -> &mut Self {
        self.push(Command::StrokeStyle(p.into_paint()))
    }
    /// `lineWidth = …`.
    pub fn line_width(&mut self, w: f64) -> &mut Self {
        self.push(Command::LineWidth(w))
    }
    /// `globalAlpha = …`.
    pub fn global_alpha(&mut self, a: f64) -> &mut Self {
        self.push(Command::GlobalAlpha(a))
    }
    /// `globalCompositeOperation = …`.
    pub fn global_composite_operation(&mut self, c: Composite) -> &mut Self {
        self.push(Command::CompositeOperation(c))
    }
    /// `font = …`.
    pub fn font(&mut self, f: &str) -> &mut Self {
        f.clone_into(&mut self.font);
        self.push(Command::Font(f.to_owned()))
    }
    /// `textBaseline = …`.
    pub fn text_baseline(&mut self, b: Baseline) -> &mut Self {
        self.push(Command::TextBaseline(b))
    }
    /// `textAlign = …`.
    pub fn text_align(&mut self, a: Align) -> &mut Self {
        self.push(Command::TextAlign(a))
    }
    /// `fillRect(x, y, w, h)`.
    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> &mut Self {
        self.push(Command::FillRect([x, y, w, h]))
    }
    /// `strokeRect(x, y, w, h)`.
    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> &mut Self {
        self.push(Command::StrokeRect([x, y, w, h]))
    }
    /// `clearRect(x, y, w, h)`.
    pub fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> &mut Self {
        self.push(Command::ClearRect([x, y, w, h]))
    }
    /// `beginPath()`.
    pub fn begin_path(&mut self) -> &mut Self {
        self.push(Command::BeginPath)
    }
    /// `moveTo(x, y)`.
    pub fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.push(Command::MoveTo([x, y]))
    }
    /// `lineTo(x, y)`.
    pub fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.push(Command::LineTo([x, y]))
    }
    /// `quadraticCurveTo(cpx, cpy, x, y)`.
    pub fn quadratic_curve_to(&mut self, cpx: f64, cpy: f64, x: f64, y: f64) -> &mut Self {
        self.push(Command::QuadraticCurveTo([cpx, cpy, x, y]))
    }
    /// `bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y)`.
    pub fn bezier_curve_to(&mut self, a: f64, b: f64, c: f64, d: f64, x: f64, y: f64) -> &mut Self {
        self.push(Command::BezierCurveTo([a, b, c, d, x, y]))
    }
    /// `arc(x, y, r, start, end, counterclockwise)`.
    pub fn arc(&mut self, x: f64, y: f64, r: f64, start: f64, end: f64, ccw: bool) -> &mut Self {
        self.push(Command::Arc([x, y, r, start, end], ccw))
    }
    /// `rect(x, y, w, h)`.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> &mut Self {
        self.push(Command::Rect([x, y, w, h]))
    }
    /// `roundRect(x, y, w, h, radius)`.
    pub fn round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) -> &mut Self {
        self.push(Command::RoundRect([x, y, w, h, r]))
    }
    /// `closePath()`.
    pub fn close_path(&mut self) -> &mut Self {
        self.push(Command::ClosePath)
    }
    /// `fill()`.
    pub fn fill(&mut self) -> &mut Self {
        self.push(Command::Fill)
    }
    /// `stroke()`.
    pub fn stroke(&mut self) -> &mut Self {
        self.push(Command::Stroke)
    }
    /// `fillText(text, x, y)`.
    pub fn fill_text(&mut self, text: &str, x: f64, y: f64) -> &mut Self {
        self.push(Command::FillText(text.to_owned(), [x, y]))
    }
    /// `strokeText(text, x, y)`.
    pub fn stroke_text(&mut self, text: &str, x: f64, y: f64) -> &mut Self {
        self.push(Command::StrokeText(text.to_owned(), [x, y]))
    }
    /// `save()`.
    pub fn save(&mut self) -> &mut Self {
        self.push(Command::Save)
    }
    /// `restore()`.
    pub fn restore(&mut self) -> &mut Self {
        self.push(Command::Restore)
    }
    /// `translate(x, y)`.
    pub fn translate(&mut self, x: f64, y: f64) -> &mut Self {
        self.push(Command::Translate([x, y]))
    }
    /// `rotate(angle)`.
    pub fn rotate(&mut self, a: f64) -> &mut Self {
        self.push(Command::Rotate(a))
    }
    /// `scale(x, y)`.
    pub fn scale(&mut self, x: f64, y: f64) -> &mut Self {
        self.push(Command::Scale([x, y]))
    }

    /// `createLinearGradient(x0, y0, x1, y1)`.
    pub fn create_linear_gradient(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Gradient {
        Gradient(Paint::Linear { points: [x0, y0, x1, y1], stops: Vec::new() })
    }

    /// `createRadialGradient(x0, y0, r0, x1, y1, r1)`.
    pub fn create_radial_gradient(&self, x0: f64, y0: f64, r0: f64, x1: f64, y1: f64, r1: f64) -> Gradient {
        Gradient(Paint::Radial { circles: [x0, y0, r0, x1, y1, r1], stops: Vec::new() })
    }

    /// `measureText(text)` with the current font.
    pub fn measure_text(&self, text: &str) -> TextMetrics {
        let bytes = call(&Request::MeasureText { font: self.font.clone(), text: text.to_owned() });
        TextMetrics { width: f64::from_bytes(&bytes).expect("une largeur") }
    }

    /// The pixels drawn so far (`getImageData(0, 0, width, height)`), RGBA, not premultiplied.
    pub fn image(&self) -> Image {
        let data = call(&Request::Render { width: self.width, height: self.height, commands: self.commands.clone() });
        assert_eq!(data.len(), (self.width * self.height * 4) as usize, "dessin 2D : taille de l'image");
        Image { width: self.width, height: self.height, data }
    }
}
