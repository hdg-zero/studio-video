//! 2-D drawing requests from a scene library to the host (`CanvasRenderingContext2D`).
//!
//! The library records the drawing calls of a canvas; the host rasterises them (the same
//! rasteriser and fonts on every machine) when the scene reads the pixels or makes a texture.

use crate::codec::{self, Decode, Encode, Reader};

/// A paint: a CSS colour or a gradient.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    /// A CSS colour string (`#fff`, `rgba(…)`, a name).
    Color(String),
    /// `createLinearGradient(x0, y0, x1, y1)` and its stops.
    Linear {
        /// Start and end points.
        points: [f64; 4],
        /// `(offset, CSS colour)`.
        stops: Vec<(f64, String)>,
    },
    /// `createRadialGradient(x0, y0, r0, x1, y1, r1)` and its stops.
    Radial {
        /// Start circle then end circle.
        circles: [f64; 6],
        /// `(offset, CSS colour)`.
        stops: Vec<(f64, String)>,
    },
}

/// `textBaseline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Baseline {
    /// `alphabetic` (default).
    #[default]
    Alphabetic,
    /// `top`.
    Top,
    /// `middle`.
    Middle,
    /// `bottom`.
    Bottom,
    /// `hanging`.
    Hanging,
    /// `ideographic`.
    Ideographic,
}

/// `textAlign`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// `start` (default; left in a left-to-right canvas).
    #[default]
    Start,
    /// `left`.
    Left,
    /// `center`.
    Center,
    /// `right`.
    Right,
    /// `end`.
    End,
}

/// `globalCompositeOperation` (the values the scenes use).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Composite {
    /// `source-over` (default).
    #[default]
    SourceOver,
    /// `destination-out`: erases where drawn.
    DestinationOut,
}

/// One call on the context.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `fillStyle = …`.
    FillStyle(Paint),
    /// `strokeStyle = …`.
    StrokeStyle(Paint),
    /// `lineWidth = …`.
    LineWidth(f64),
    /// `globalAlpha = …`.
    GlobalAlpha(f64),
    /// `font = …` (CSS shorthand).
    Font(String),
    /// `textBaseline = …`.
    TextBaseline(Baseline),
    /// `textAlign = …`.
    TextAlign(Align),
    /// `fillRect(x, y, w, h)`.
    FillRect([f64; 4]),
    /// `strokeRect(x, y, w, h)`.
    StrokeRect([f64; 4]),
    /// `clearRect(x, y, w, h)`.
    ClearRect([f64; 4]),
    /// `beginPath()`.
    BeginPath,
    /// `moveTo(x, y)`.
    MoveTo([f64; 2]),
    /// `lineTo(x, y)`.
    LineTo([f64; 2]),
    /// `quadraticCurveTo(cpx, cpy, x, y)`.
    QuadraticCurveTo([f64; 4]),
    /// `bezierCurveTo(…)`.
    BezierCurveTo([f64; 6]),
    /// `arc(x, y, r, start, end, counterclockwise)`.
    Arc([f64; 5], bool),
    /// `rect(x, y, w, h)`.
    Rect([f64; 4]),
    /// `roundRect(x, y, w, h, radius)`.
    RoundRect([f64; 5]),
    /// `closePath()`.
    ClosePath,
    /// `fill()` (non-zero rule).
    Fill,
    /// `stroke()`.
    Stroke,
    /// `fillText(text, x, y)`.
    FillText(String, [f64; 2]),
    /// `strokeText(text, x, y)`.
    StrokeText(String, [f64; 2]),
    /// `save()`.
    Save,
    /// `restore()`.
    Restore,
    /// `translate(x, y)`.
    Translate([f64; 2]),
    /// `rotate(angle)`.
    Rotate(f64),
    /// `scale(x, y)`.
    Scale([f64; 2]),
    /// `globalCompositeOperation = …`.
    CompositeOperation(Composite),
    /// `putImageData`-like: RGBA pixels drawn at (x, y).
    PutImage {
        /// Destination.
        at: [f64; 2],
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// RGBA8.
        pixels: Vec<u8>,
    },
}

/// A request from a library to the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Rasterises a canvas: the answer is `width * height * 4` RGBA bytes, not premultiplied.
    Render {
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// The calls, in order.
        commands: Vec<Command>,
    },
    /// `measureText(text).width` with a CSS font: the answer is an `f64`.
    MeasureText {
        /// CSS font shorthand.
        font: String,
        /// Text.
        text: String,
    },
    /// A message for the log (`console.warn`).
    Warn(String),
}

impl Encode for Paint {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Color(c) => {
                0u8.encode(out);
                c.encode(out);
            }
            Self::Linear { points, stops } => {
                1u8.encode(out);
                points.encode(out);
                stops.encode(out);
            }
            Self::Radial { circles, stops } => {
                2u8.encode(out);
                circles.encode(out);
                stops.encode(out);
            }
        }
    }
}
impl Decode for Paint {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => Self::Color(Decode::decode(r)?),
            1 => Self::Linear { points: Decode::decode(r)?, stops: Decode::decode(r)? },
            2 => Self::Radial { circles: Decode::decode(r)?, stops: Decode::decode(r)? },
            n => return Err(codec::Error::BadTag("Paint", n)),
        })
    }
}

macro_rules! unit_enum {
    ($t:ident { $($v:ident = $n:literal),* }) => {
        impl Encode for $t {
            fn encode(&self, out: &mut Vec<u8>) {
                let n: u8 = match self { $(Self::$v => $n),* };
                n.encode(out);
            }
        }
        impl Decode for $t {
            fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
                match u8::decode(r)? {
                    $($n => Ok(Self::$v),)*
                    n => Err(codec::Error::BadTag(stringify!($t), n)),
                }
            }
        }
    };
}

unit_enum!(Baseline { Alphabetic = 0, Top = 1, Middle = 2, Bottom = 3, Hanging = 4, Ideographic = 5 });
unit_enum!(Composite { SourceOver = 0, DestinationOut = 1 });
unit_enum!(Align { Start = 0, Left = 1, Center = 2, Right = 3, End = 4 });

impl Encode for Command {
    fn encode(&self, out: &mut Vec<u8>) {
        let tag = |n: u8, out: &mut Vec<u8>| n.encode(out);
        match self {
            Self::FillStyle(p) => {
                tag(0, out);
                p.encode(out);
            }
            Self::StrokeStyle(p) => {
                tag(1, out);
                p.encode(out);
            }
            Self::LineWidth(v) => {
                tag(2, out);
                v.encode(out);
            }
            Self::GlobalAlpha(v) => {
                tag(3, out);
                v.encode(out);
            }
            Self::Font(f) => {
                tag(4, out);
                f.encode(out);
            }
            Self::TextBaseline(b) => {
                tag(5, out);
                b.encode(out);
            }
            Self::TextAlign(a) => {
                tag(6, out);
                a.encode(out);
            }
            Self::FillRect(r) => {
                tag(7, out);
                r.encode(out);
            }
            Self::StrokeRect(r) => {
                tag(8, out);
                r.encode(out);
            }
            Self::ClearRect(r) => {
                tag(9, out);
                r.encode(out);
            }
            Self::BeginPath => tag(10, out),
            Self::MoveTo(p) => {
                tag(11, out);
                p.encode(out);
            }
            Self::LineTo(p) => {
                tag(12, out);
                p.encode(out);
            }
            Self::QuadraticCurveTo(p) => {
                tag(13, out);
                p.encode(out);
            }
            Self::BezierCurveTo(p) => {
                tag(14, out);
                p.encode(out);
            }
            Self::Arc(a, ccw) => {
                tag(15, out);
                a.encode(out);
                ccw.encode(out);
            }
            Self::Rect(r) => {
                tag(16, out);
                r.encode(out);
            }
            Self::RoundRect(r) => {
                tag(17, out);
                r.encode(out);
            }
            Self::ClosePath => tag(18, out),
            Self::Fill => tag(19, out),
            Self::Stroke => tag(20, out),
            Self::FillText(t, p) => {
                tag(21, out);
                t.encode(out);
                p.encode(out);
            }
            Self::StrokeText(t, p) => {
                tag(22, out);
                t.encode(out);
                p.encode(out);
            }
            Self::Save => tag(23, out),
            Self::Restore => tag(24, out),
            Self::Translate(p) => {
                tag(25, out);
                p.encode(out);
            }
            Self::Rotate(a) => {
                tag(26, out);
                a.encode(out);
            }
            Self::Scale(p) => {
                tag(27, out);
                p.encode(out);
            }
            Self::CompositeOperation(c) => {
                tag(29, out);
                c.encode(out);
            }
            Self::PutImage { at, width, height, pixels } => {
                tag(28, out);
                at.encode(out);
                width.encode(out);
                height.encode(out);
                pixels.encode(out);
            }
        }
    }
}

impl Decode for Command {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => Self::FillStyle(Decode::decode(r)?),
            1 => Self::StrokeStyle(Decode::decode(r)?),
            2 => Self::LineWidth(Decode::decode(r)?),
            3 => Self::GlobalAlpha(Decode::decode(r)?),
            4 => Self::Font(Decode::decode(r)?),
            5 => Self::TextBaseline(Decode::decode(r)?),
            6 => Self::TextAlign(Decode::decode(r)?),
            7 => Self::FillRect(Decode::decode(r)?),
            8 => Self::StrokeRect(Decode::decode(r)?),
            9 => Self::ClearRect(Decode::decode(r)?),
            10 => Self::BeginPath,
            11 => Self::MoveTo(Decode::decode(r)?),
            12 => Self::LineTo(Decode::decode(r)?),
            13 => Self::QuadraticCurveTo(Decode::decode(r)?),
            14 => Self::BezierCurveTo(Decode::decode(r)?),
            15 => Self::Arc(Decode::decode(r)?, Decode::decode(r)?),
            16 => Self::Rect(Decode::decode(r)?),
            17 => Self::RoundRect(Decode::decode(r)?),
            18 => Self::ClosePath,
            19 => Self::Fill,
            20 => Self::Stroke,
            21 => Self::FillText(Decode::decode(r)?, Decode::decode(r)?),
            22 => Self::StrokeText(Decode::decode(r)?, Decode::decode(r)?),
            23 => Self::Save,
            24 => Self::Restore,
            25 => Self::Translate(Decode::decode(r)?),
            26 => Self::Rotate(Decode::decode(r)?),
            27 => Self::Scale(Decode::decode(r)?),
            28 => Self::PutImage {
                at: Decode::decode(r)?,
                width: Decode::decode(r)?,
                height: Decode::decode(r)?,
                pixels: Decode::decode(r)?,
            },
            29 => Self::CompositeOperation(Decode::decode(r)?),
            n => return Err(codec::Error::BadTag("Command", n)),
        })
    }
}

impl Encode for Request {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Render { width, height, commands } => {
                0u8.encode(out);
                width.encode(out);
                height.encode(out);
                commands.encode(out);
            }
            Self::MeasureText { font, text } => {
                1u8.encode(out);
                font.encode(out);
                text.encode(out);
            }
            Self::Warn(m) => {
                2u8.encode(out);
                m.encode(out);
            }
        }
    }
}

impl Decode for Request {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => Self::Render { width: Decode::decode(r)?, height: Decode::decode(r)?, commands: Decode::decode(r)? },
            1 => Self::MeasureText { font: Decode::decode(r)?, text: Decode::decode(r)? },
            2 => Self::Warn(Decode::decode(r)?),
            n => return Err(codec::Error::BadTag("Request", n)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        let r = Request::Render {
            width: 64,
            height: 64,
            commands: vec![
                Command::FillStyle(Paint::Radial {
                    circles: [32.0, 32.0, 0.0, 32.0, 32.0, 32.0],
                    stops: vec![(0.0, "#fff".into())],
                }),
                Command::FillRect([0.0, 0.0, 64.0, 64.0]),
                Command::Arc([1.0, 2.0, 3.0, 0.0, 6.0], true),
                Command::FillText("Vidéo".into(), [10.0, 45.0]),
            ],
        };
        assert_eq!(Request::from_bytes(&r.to_bytes()).unwrap(), r);
    }
}
