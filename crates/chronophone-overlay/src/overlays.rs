//! The texts over the picture (the runtime's `overlays.ts` with the rules of `styles.css`): title
//! card, chapter labels, headlines, subtitles, closing line, credits, the black dip between
//! segments and the vignette.
//!
//! As Chromium does, the layout is computed in CSS pixels (font metrics rounded at the CSS font
//! size), then painted at the device pixel ratio: glyph origins snapped in device space, boxes
//! snapped to whole CSS pixels, shadows blurred in device pixels.
//! Each element is painted once into its own layer when it shows up, then composed every frame
//! with its opacity.

use std::collections::HashSet;

use chronophone_canvas2d::css::{self, Rgba};
use chronophone_core::capsule::{CREDITS_ID, Capsule, SubtitleStyle};
use chronophone_core::timeline::Timeline;
use tiny_skia::{Pixmap, Transform};

use crate::html::{self, Piece};
use crate::paint::{self, Layer, Op, Shadow};
use crate::styles::{Node, Styles};
use crate::subtitles::{split_subtitles, split_word_cues};
use crate::text::{self, Align, Flow, LineHeight, Paragraph, Run, TextStyle, layout_unit};

/// The text face.
pub const SANS: &str = "Space Grotesk";
/// The monospaced face.
pub const MONO: &str = "JetBrains Mono";

/// Texts of the capsule shown by the overlays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Meta {
    /// Title of the title card.
    pub title: String,
    /// Line above the title.
    pub kicker: String,
    /// Credits (HTML: `<b>`, `<small>`, `<br>`).
    pub credits: String,
    /// Closing line after the last voice (empty: none).
    pub closing_line: String,
}

/// What the overlays need besides the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlaySpec {
    /// Layout width (CSS px).
    pub width: f32,
    /// Layout height (CSS px).
    pub height: f32,
    /// Device pixel ratio.
    pub dpr: f32,
    /// `look.accent`.
    pub accent: Rgba,
    /// `look.background`.
    pub background: Rgba,
    /// Texts.
    pub meta: Meta,
    /// Subtitles drawn into the picture.
    pub subtitles: bool,
    /// Word-by-word subtitles (else one line at a time).
    pub words: bool,
    /// Segments whose ready-made shot shows the headline itself.
    pub own_headline: HashSet<String>,
    /// The rules of the headlines and subtitles (the runtime's, then the project's).
    pub styles: Styles,
    /// Opening fade-in and black dip between segments (`timing.dips`).
    pub dips: bool,
}

impl OverlaySpec {
    /// The spec of `capsule` (its ready-made shots showing their own headline in `own_headline`).
    pub fn from_capsule(capsule: &Capsule, own_headline: HashSet<String>) -> Self {
        let (width, height) = capsule.format.layout();
        Self {
            width: width as f32,
            height: height as f32,
            dpr: capsule.format.pixel_ratio as f32,
            accent: css::parse(&capsule.look.accent).unwrap_or(ACCENT),
            background: css::parse(&capsule.look.background).unwrap_or(rgb(0x01, 0x03, 0x0a)),
            meta: Meta {
                title: capsule.title.clone(),
                kicker: capsule.kicker.clone(),
                credits: capsule.credits.clone(),
                closing_line: capsule.closing_line.clone(),
            },
            subtitles: capsule.subtitles.burn,
            words: capsule.subtitle_style() == SubtitleStyle::Words,
            own_headline,
            styles: Styles::default(),
            dips: capsule.timing.dips,
        }
    }

    /// Taller than wide: the vertical layout.
    pub fn portrait(&self) -> bool {
        self.height > self.width
    }
}

const ACCENT: Rgba = rgb(0xff, 0xb3, 0x5c);
pub(crate) const FG: Rgba = rgb(0xf2, 0xf0, 0xea);
pub(crate) const MUTED: Rgba = rgb(0xc3, 0xc9, 0xd4);

pub(crate) const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

pub(crate) const fn black(a: f32) -> Rgba {
    Rgba { r: 0.0, g: 0.0, b: 0.0, a }
}

/// Hermite smoothstep: 0 before `a`, 1 after `b`.
pub(crate) fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The runtime's `Fader`: opacity rounded to three decimals.
pub(crate) fn rounded(opacity: f64) -> f32 {
    ((opacity * 1000.0 + 0.5).floor() / 1000.0) as f32
}

/// `Fader.window`: fades in over `[a, a + f]` and out over `[b - f, b]`.
fn window(t: f64, a: f64, b: f64, f: f64) -> f64 {
    smooth(a, a + f, t).min(1.0 - smooth(b - f, b, t))
}

/// CSS `font-weight: bolder`.
fn bolder(w: u16) -> u16 {
    match w {
        0..350 => 400,
        350..550 => 700,
        550..900 => 900,
        _ => w,
    }
}

/// A block of text inside an overlay (a `<div>`, a block `<small>` or `<b>`, an anonymous block).
struct Block {
    runs: Vec<Run>,
    strut: TextStyle,
    line_height: LineHeight,
    margin_top: f32,
    margin_bottom: f32,
}

impl Block {
    /// A block of plain text (white space collapsed).
    fn plain(text: &str, style: TextStyle, line_height: LineHeight) -> Self {
        let text: String = html::collapse(&[Piece { text: text.to_owned(), ..Piece::default() }])
            .into_iter()
            .map(|p| p.text)
            .collect();
        let runs = vec![Run { text, style: style.clone(), index: 0 }];
        Self { runs, strut: style, line_height, margin_top: 0.0, margin_bottom: 0.0 }
    }
}

/// Horizontal placement of an overlay box.
enum Horizontal {
    /// `left` and `right` set (device px), with the box's own padding.
    Fill { left: f32, right: f32, pad_left: f32, pad_right: f32 },
    /// Only `left` set: as wide as its content, at most `max` (device px).
    Shrink { left: f32, max: f32 },
}

/// Vertical placement.
#[derive(Clone, Copy)]
enum Vertical {
    Top(f32),
    Bottom(f32),
}

/// The background of an inline `<span>` around the text (the line subtitles).
#[derive(Clone, Copy)]
struct SpanBox {
    color: Rgba,
    pad_x: f32,
    pad_y: f32,
    radius: f32,
}

/// The `::before` square of a chapter label.
#[derive(Clone, Copy)]
struct Marker {
    size: f32,
    gap: f32,
    raise: f32,
    glow: f32,
    color: Rgba,
}

/// A highlighted word: its run index, colour and scale.
#[derive(Clone, Copy)]
pub(crate) struct Highlight {
    index: usize,
    color: Rgba,
    scale: f32,
}

/// An overlay laid out: paragraphs with their device origins.
pub(crate) struct Laid {
    paragraphs: Vec<(Paragraph, f32, f32)>,
    shadows: Vec<Shadow>,
    span: Option<SpanBox>,
    marker: Option<(Marker, f32, f32)>,
    /// Line height of the word-by-word cues (for the centre of a scaled word).
    word_box: Option<LineHeight>,
    /// Device pixel ratio: the layout is in CSS px, the painting in device px.
    dpr: f32,
    /// Paint only the runs with this index (one word of a text revealed word by word).
    pub(crate) only: Option<usize>,
}

struct BoxSpec {
    horizontal: Horizontal,
    vertical: Vertical,
    align: Align,
    blocks: Vec<Block>,
    shadows: Vec<Shadow>,
    span: Option<SpanBox>,
    marker: Option<Marker>,
    word_box: bool,
}

impl BoxSpec {
    fn lay_out(self, frame_w: f32, frame_h: f32, dpr: f32) -> Laid {
        let pad = self.span.map_or(0.0, |s| s.pad_x);
        let marker_w = self.marker.map_or(0.0, |m| m.size + m.gap);
        let flow = |b: &Block, max_width: f32| Flow { line_height: b.line_height, max_width, align: self.align, pad };
        let (x, width) = match self.horizontal {
            Horizontal::Fill { left, right, pad_left, pad_right } => {
                (left + pad_left, frame_w - left - right - pad_left - pad_right)
            }
            Horizontal::Shrink { left, max } => {
                let max_content = self
                    .blocks
                    .iter()
                    .map(|b| text::layout(&b.runs, &b.strut, flow(b, f32::INFINITY)).width)
                    .fold(0.0, f32::max)
                    + marker_w;
                (left, max_content.min(max).min(frame_w - left))
            }
        };
        let mut paragraphs = Vec::new();
        let mut y = 0.0;
        for b in &self.blocks {
            y += b.margin_top;
            let p = text::layout(&b.runs, &b.strut, flow(b, width - marker_w));
            let h = p.height;
            paragraphs.push((p, x + marker_w, y));
            y += h + b.margin_bottom;
        }
        let top = match self.vertical {
            Vertical::Top(v) => layout_unit(v),
            Vertical::Bottom(v) => frame_h - layout_unit(v) - y,
        };
        for p in &mut paragraphs {
            p.2 += top;
        }
        let marker = self.marker.and_then(|m| {
            let (p, _, py) = paragraphs.first()?;
            Some((m, x, py + p.lines.first()?.baseline))
        });
        let word_box = if self.word_box { self.blocks.first().map(|b| b.line_height) } else { None };
        Laid { paragraphs, shadows: self.shadows, span: self.span, marker, word_box, dpr, only: None }
    }
}

impl Laid {
    /// Plain paragraphs (at their CSS origins) with text shadows.
    pub(crate) fn text(paragraphs: Vec<(Paragraph, f32, f32)>, shadows: Vec<Shadow>, dpr: f32) -> Self {
        Self { paragraphs, shadows, span: None, marker: None, word_box: None, dpr, only: None }
    }

    /// The drawing operations, in paint order.
    pub(crate) fn ops(&self, highlight: Option<Highlight>) -> Vec<Op> {
        let mut ops = Vec::new();
        let d = self.dpr;
        let rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            // box backgrounds are snapped to whole CSS pixels, then scaled
            let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
            paint::rect_path(x0 * d, y0 * d, (x1 - x0) * d, (y1 - y0) * d, r * d)
        };
        if let Some((m, x, baseline)) = self.marker {
            let bottom = baseline - m.raise;
            if let Some(path) = rect(x, bottom - m.size, m.size, m.size, 0.0) {
                ops.push(Op::BoxShadow(path.clone(), Shadow { dx: 0.0, dy: 0.0, blur: m.glow, color: m.color }));
                ops.push(Op::Fill(path, m.color));
            }
        }
        for (p, ox, oy) in &self.paragraphs {
            for line in &p.lines {
                let left = ox + line.left;
                let baseline = oy + line.baseline;
                if let Some(s) = self.span
                    && let Some(f) = line.fragments.first()
                {
                    let (ascent, descent, _) = f.style.metrics();
                    let top = baseline - ascent - s.pad_y;
                    let h = ascent + descent + 2.0 * s.pad_y;
                    if let Some(path) = rect(left, top, line.width, h, s.radius) {
                        ops.push(Op::Fill(path, s.color));
                    }
                }
                // one paint per text fragment: a run's consecutive pieces on the line
                let mut i = 0;
                while i < line.fragments.len() {
                    let index = line.fragments[i].index;
                    let mut j = i;
                    while j < line.fragments.len() && line.fragments[j].index == index {
                        j += 1;
                    }
                    let group = &line.fragments[i..j];
                    i = j;
                    if self.only.is_some_and(|o| o != index) {
                        continue;
                    }
                    let Some(first) = group.iter().find(|f| !f.space) else { continue };
                    // Blink rounds the top of a text fragment to a whole CSS pixel ("consistent
                    // line heights"), the baseline following it
                    let ascent = first.line.ascent;
                    let text_baseline = (baseline - ascent).round() + ascent;
                    let parts = group.iter().filter(|f| !f.space).map(|f| (&f.line, left + f.x, text_baseline));
                    let highlighted = highlight.filter(|h| h.index == index);
                    let (path, color, shadows) = if let Some(h) = highlighted {
                        // transform: scale(…) about the centre of the inline-block
                        let solid = || group.iter().filter(|f| !f.space);
                        let x0 = left + solid().map(|f| f.x).fold(f32::INFINITY, f32::min);
                        let x1 = left + solid().map(|f| f.x + f.width).fold(f32::NEG_INFINITY, f32::max);
                        let (above, below) = self.word_box.map_or((0.0, 0.0), |lh| text::box_extent(&first.style, lh));
                        // a layer transformed by more than a translation is placed at a whole
                        // pixel (no subpixel accumulation)
                        let top = baseline - above;
                        let (sx, sy) = (x0.round() - x0, top.round() - top);
                        let center = ((f32::midpoint(x0, x1) + sx) * d, (top + sy + f32::midpoint(above, below)) * d);
                        let parts: Vec<_> = parts.map(|(l, x, y)| (l, x + sx, y + sy)).collect();
                        let shadows = self
                            .shadows
                            .iter()
                            .map(|s| Shadow { dx: s.dx * h.scale, dy: s.dy * h.scale, blur: s.blur * h.scale, ..*s })
                            .collect();
                        (paint::glyph_path_scaled(parts, d, h.scale, center), h.color, shadows)
                    } else {
                        (paint::glyph_path(parts, d), first.style.color, self.shadows.clone())
                    };
                    let Some(path) = path else { continue };
                    ops.push(Op::Text(path, color, shadows));
                }
            }
        }
        ops
    }

    /// The layer of this overlay, `None` when it paints nothing.
    pub(crate) fn paint(&self, highlight: Option<Highlight>) -> Option<Layer> {
        paint::render(&self.ops(highlight))
    }
}

enum Content {
    Box(Laid),
    /// A word-by-word cue: the run index of each word and when it is highlighted.
    Words {
        laid: Laid,
        words: Vec<(f64, f64)>,
        accent: Rgba,
    },
}

struct Timed {
    start: f64,
    end: f64,
    fade: f64,
    content: Content,
    /// The layer painted for a highlight state (`usize::MAX`: none), while shown.
    cache: Option<(usize, Option<Layer>)>,
}

/// The overlays of a video.
pub struct Overlays {
    timed: Vec<Timed>,
    segments: Vec<(f64, f64)>,
    credits: Option<usize>,
    dips: bool,
    vignette: Layer,
    width: u32,
    height: u32,
}

impl Overlays {
    /// The overlays of `timeline`; `warn` hears about HTML the templates cannot show.
    pub fn new(spec: &OverlaySpec, timeline: &Timeline, warn: &mut dyn FnMut(&str)) -> Self {
        let d = spec.dpr;
        let (fw, fh) = (spec.width, spec.height);
        let portrait = spec.portrait();
        let segments = &timeline.segments;
        let mut timed = Vec::new();
        let mut add = |content: Content, start: f64, end: f64, fade: f64| {
            timed.push(Timed { start, end, fade, content, cache: None });
        };
        let style = |family: &'static str, weight: u16, size: f32, color: Rgba| TextStyle {
            family,
            weight,
            size,
            color,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            uppercase: false,
            tabular: false,
            italic: false,
        };
        let shadows = vec![
            Shadow { dx: 0.0, dy: 2.0 * d, blur: 16.0 * d, color: black(0.95) },
            Shadow { dx: 0.0, dy: 0.0, blur: 3.0 * d, color: black(0.9) },
        ];
        // the cascade of the headline and subtitle rules (`.portrait` on the stage when vertical)
        let st = &spec.styles;
        let stage = Node { tag: "div", classes: if portrait { &["portrait"] } else { &[] } };
        let key_path = [stage, Node { tag: "div", classes: &["o", "key"] }];
        let small_path = [stage, key_path[1], Node { tag: "small", classes: &[] }];
        let sub_path = [stage, Node { tag: "div", classes: &["o", "sub"] }];
        let span_path = [stage, sub_path[1], Node { tag: "span", classes: &[] }];
        let words_path = [stage, Node { tag: "div", classes: &["o", "sub", "words"] }];
        let text_style = |path: &[Node<'_>], family: &'static str, weight: u16, color: Rgba| {
            let size = st.px_or(path, "font-size", fh, 16.0);
            let mut t = style(family, st.number(path, "font-weight").map_or(weight, |w| w as u16), size, color);
            t.color = st.color(path, "color").unwrap_or(color);
            t.letter_spacing = st.px_or(path, "letter-spacing", fh, 0.0);
            t.word_spacing = st.px_or(path, "word-spacing", fh, 0.0);
            t
        };
        let line_height =
            |path: &[Node<'_>]| st.number(path, "line-height").map_or(LineHeight::Normal, LineHeight::Factor);
        let full = |pad_left: f32, pad_right: f32| Horizontal::Fill { left: 0.0, right: 0.0, pad_left, pad_right };
        let simple = |horizontal, vertical, align, blocks| BoxSpec {
            horizontal,
            vertical,
            align,
            blocks,
            shadows: shadows.clone(),
            span: None,
            marker: None,
            word_box: false,
        };

        if let Some(first) = segments.first() {
            // title card
            let mut k = style(MONO, 400, 16.0, spec.accent);
            k.letter_spacing = 0.5 * k.size;
            k.uppercase = true;
            let mut t = style(SANS, 700, if portrait { 58.0 } else { 76.0 }, FG);
            t.letter_spacing = -0.02 * t.size;
            let mut tb =
                Block::plain(&spec.meta.title, t, if portrait { LineHeight::Factor(1.05) } else { LineHeight::Normal });
            tb.margin_top = 14.0;
            let blocks = vec![Block::plain(&spec.meta.kicker, k, LineHeight::Normal), tb];
            let (top, pad) = if portrait { (0.25, 48.0) } else { (0.372, 0.0) };
            let b = simple(full(pad, pad), Vertical::Top(spec.height * top), Align::Center, blocks);
            add(Content::Box(b.lay_out(fw, fh, d)), 0.8, first.t1 - 0.4, 0.7);
        }

        for s in segments {
            let spec_s = &s.spec;
            if !spec_s.label.is_empty() {
                let mut l = style(MONO, 400, if portrait { 14.0 } else { 15.0 }, spec.accent);
                l.letter_spacing = 0.28 * l.size;
                l.uppercase = true;
                let blocks = html_blocks(&spec_s.label, &l, LineHeight::Normal, false, |_| None, warn);
                let (left, top) = if portrait { (48.0, 116.0) } else { (56.0, 46.0) };
                let mut b =
                    simple(Horizontal::Shrink { left, max: f32::INFINITY }, Vertical::Top(top), Align::Left, blocks);
                b.marker = Some(Marker { size: 8.0, gap: 14.0, raise: 1.0, glow: 10.0 * d, color: spec.accent });
                add(Content::Box(b.lay_out(fw, fh, d)), s.t0 + 0.5, s.t1 - 0.2, 0.4);
            }
            if !spec_s.key.is_empty() && !spec.own_headline.contains(&spec_s.id) {
                let k = text_style(&key_path, SANS, 400, FG);
                let small = text_style(&small_path, SANS, 400, FG);
                let small_top = st.px_or(&small_path, "margin-top", fh, 0.0);
                let blocks = html_blocks(
                    &spec_s.key,
                    &k,
                    line_height(&key_path),
                    false,
                    |p| p.small.then(|| (small.clone(), small_top, 0.0)),
                    warn,
                );
                let left = st.px_or(&key_path, "left", fh, 0.0);
                let horizontal = match (st.px(&key_path, "max-width", fh), st.px(&key_path, "right", fh)) {
                    (None, Some(right)) => Horizontal::Fill { left, right, pad_left: 0.0, pad_right: 0.0 },
                    (max, _) => Horizontal::Shrink { left, max: max.unwrap_or(f32::INFINITY) },
                };
                let top = st.px_or(&key_path, "top", fh, 0.0);
                let b = simple(horizontal, Vertical::Top(top), Align::Left, blocks);
                add(Content::Box(b.lay_out(fw, fh, d)), s.t0 + 0.7, s.t1 - 0.2, 0.5);
            }
            let Some(voice) = s.voice.filter(|_| spec.subtitles) else { continue };
            if spec_s.text.is_empty() {
                continue;
            }
            if spec.words {
                let mut w = text_style(&words_path, SANS, 400, FG);
                let space = w.clone();
                w.word_spacing = 0.0;
                let words_line_height = line_height(&words_path);
                let words_pad =
                    (st.px_or(&words_path, "padding-left", fh, 0.0), st.px_or(&words_path, "padding-right", fh, 0.0));
                let words_vertical = st
                    .px(&words_path, "top", fh)
                    .map_or_else(|| Vertical::Bottom(st.px_or(&words_path, "bottom", fh, 0.0)), Vertical::Top);
                let word_shadows = vec![
                    Shadow { dx: 0.0, dy: 2.0 * d, blur: 18.0 * d, color: black(0.95) },
                    Shadow { dx: 0.0, dy: 0.0, blur: 4.0 * d, color: black(0.95) },
                ];
                for cue in split_word_cues(&spec_s.text, voice, s.dur) {
                    let mut runs = Vec::new();
                    for (i, word) in cue.words.iter().enumerate() {
                        if i > 0 {
                            runs.push(Run { text: " ".into(), style: space.clone(), index: usize::MAX });
                        }
                        runs.push(Run { text: word.text.clone(), style: w.clone(), index: i });
                    }
                    let block = Block {
                        runs,
                        strut: space.clone(),
                        line_height: words_line_height,
                        margin_top: 0.0,
                        margin_bottom: 0.0,
                    };
                    let b = BoxSpec {
                        horizontal: full(words_pad.0, words_pad.1),
                        vertical: words_vertical,
                        align: Align::Center,
                        blocks: vec![block],
                        shadows: word_shadows.clone(),
                        span: None,
                        marker: None,
                        word_box: true,
                    };
                    let words = cue
                        .words
                        .iter()
                        .enumerate()
                        .map(|(i, w)| (w.start, cue.words.get(i + 1).map_or(cue.end, |n| n.start)))
                        .collect();
                    // back to back without overlap: two big cues must never show at once
                    add(
                        Content::Words { laid: b.lay_out(fw, fh, d), words, accent: spec.accent },
                        cue.start,
                        cue.end,
                        0.04,
                    );
                }
            } else {
                let sub_style = text_style(&sub_path, SANS, 400, FG);
                let horizontal = || {
                    full(st.px_or(&sub_path, "padding-left", fh, 0.0), st.px_or(&sub_path, "padding-right", fh, 0.0))
                };
                let bottom = st.px_or(&sub_path, "bottom", fh, 0.0);
                // a span without background keeps its padding: it still takes room in the line
                let span = SpanBox {
                    color: st.color(&span_path, "background-color").unwrap_or(black(0.0)),
                    pad_x: st.px_or(&span_path, "padding-left", fh, 0.0),
                    pad_y: st.px_or(&span_path, "padding-top", fh, 0.0),
                    radius: st.px_or(&span_path, "border-radius", fh, 0.0),
                };
                for cue in split_subtitles(&spec_s.text, voice, s.dur) {
                    let mut b = simple(
                        horizontal(),
                        Vertical::Bottom(bottom),
                        Align::Center,
                        vec![Block::plain(&cue.text, sub_style.clone(), line_height(&sub_path))],
                    );
                    b.span = Some(span);
                    add(Content::Box(b.lay_out(fw, fh, d)), cue.start - 0.12, cue.end + 0.05, 0.12);
                }
            }
        }

        let credits = segments.iter().position(|s| s.spec.id == CREDITS_ID);
        let last_spoken = segments.iter().rev().find_map(|s| s.voice.map(|v| (v, s.dur)));
        if !spec.meta.closing_line.is_empty()
            && let Some((voice, dur)) = last_spoken
        {
            let end = credits.map_or(timeline.duration, |i| segments[i].t0) + 0.4;
            let big = style(SANS, 600, if portrait { 42.0 } else { 52.0 }, FG);
            let (top, pad) = if portrait { (0.33, 56.0) } else { (0.347, 140.0) };
            let b = simple(
                full(pad, pad),
                Vertical::Top(spec.height * top),
                Align::Center,
                vec![Block::plain(&spec.meta.closing_line, big, LineHeight::Factor(1.15))],
            );
            add(Content::Box(b.lay_out(fw, fh, d)), voice + dur - 0.2, end, 0.7);
        }
        if let Some(i) = credits {
            let c = &segments[i];
            let base = style(SANS, 400, if portrait { 19.0 } else { 22.0 }, MUTED);
            let bold = style(SANS, 600, if portrait { 28.0 } else { 30.0 }, FG);
            let blocks = html_blocks(
                &spec.meta.credits,
                &base,
                LineHeight::Factor(1.7),
                true,
                |p| p.bold.then(|| (bold.clone(), 0.0, 18.0)),
                warn,
            );
            let (top, pad) = if portrait { (0.3, 56.0) } else { (0.347, 80.0) };
            let b = simple(full(pad, pad), Vertical::Top(spec.height * top), Align::Center, blocks);
            add(Content::Box(b.lay_out(fw, fh, d)), c.t0 + 0.6, c.t1 - 0.3, 0.6);
        }

        let (width, height) = ((fw * d).round() as u32, (fh * d).round() as u32);
        Self {
            timed,
            segments: segments.iter().map(|s| (s.t0, s.t1)).collect(),
            credits,
            dips: spec.dips,
            vignette: vignette(width, height),
            width,
            height,
        }
    }

    /// Frame size (device px).
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The segment shown at `t` (the last one past the end).
    fn segment_at(&self, t: f64) -> usize {
        self.segments.iter().position(|&(t0, t1)| t >= t0 && t < t1).unwrap_or(self.segments.len().saturating_sub(1))
    }

    /// Opacity of the black dip at `t`.
    pub fn dip(&self, t: f64) -> f32 {
        let i = self.segment_at(t);
        let Some(&(t0, t1)) = self.segments.get(i) else { return 0.0 };
        let (u, len) = (t - t0, t1 - t0);
        let dip = if Some(i) == self.credits {
            (0.65 * smooth(0.0, 0.8, u)).max(smooth(len - 1.5, len - 0.1, u))
        } else if !self.dips {
            // no dip at all: the video opens on its first picture (only the credits fade)
            0.0
        } else if i == 0 {
            (1.0 - smooth(0.0, 1.6, u)).max(smooth(len - 0.35, len, u))
        } else {
            (1.0 - smooth(0.0, 0.45, u)).max(smooth(len - 0.35, len, u))
        };
        rounded(dip)
    }

    /// Paints the vignette, the texts and the dip at `t` over `frame` (the 3-D picture and the
    /// ready-made shots).
    pub fn paint(&mut self, t: f64, frame: &mut Pixmap) {
        paint::compose(frame, &self.vignette, 1.0);
        for o in &mut self.timed {
            let opacity = rounded(window(t, o.start, o.end, o.fade));
            if opacity <= 0.0 {
                o.cache = None;
                continue;
            }
            let state = match &o.content {
                Content::Box(_) => usize::MAX,
                Content::Words { words, .. } => words.iter().position(|&(a, b)| t >= a && t < b).unwrap_or(usize::MAX),
            };
            if o.cache.as_ref().is_none_or(|(s, _)| *s != state) {
                let layer = match &o.content {
                    Content::Box(laid) => laid.paint(None),
                    Content::Words { laid, accent, .. } => laid.paint((state != usize::MAX).then_some(Highlight {
                        index: state,
                        color: *accent,
                        scale: 1.05,
                    })),
                };
                o.cache = Some((state, layer));
            }
            if let Some((_, Some(layer))) = &o.cache {
                paint::compose(frame, layer, opacity);
            }
        }
        let dip = self.dip(t);
        if dip > 0.0 {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, dip).unwrap_or(tiny_skia::Color::BLACK));
            if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, frame.width() as f32, frame.height() as f32) {
                frame.fill_rect(r, &paint, Transform::identity(), None);
            }
        }
    }
}

/// The style, top and bottom margins of a block element inside an overlay.
type BlockStyle = (TextStyle, f32, f32);

/// Splits `html` into blocks: consecutive pieces for which `block_of` gives the same answer make
/// one block, styled by `base` (`None`) or by the given style, top and bottom margins. `<b>`
/// makes the text bolder unless `bold_is_block` (the credits, where it is a block of its own).
fn html_blocks(
    html: &str,
    base: &TextStyle,
    line_height: LineHeight,
    bold_is_block: bool,
    block_of: impl Fn(&Piece) -> Option<BlockStyle>,
    warn: &mut dyn FnMut(&str),
) -> Vec<Block> {
    let pieces = html::parse(html, warn);
    let mut blocks: Vec<(Option<BlockStyle>, Vec<Piece>)> = Vec::new();
    for p in pieces {
        let kind = block_of(&p);
        let kind_key = kind.as_ref().map(|k| k.0.clone());
        match blocks.last_mut() {
            Some((k, v)) if k.as_ref().map(|k| &k.0) == kind_key.as_ref() => v.push(p),
            _ => blocks.push((kind, vec![p])),
        }
    }
    blocks
        .into_iter()
        .filter_map(|(kind, pieces)| {
            let (strut, margin_top, margin_bottom) = kind.unwrap_or_else(|| (base.clone(), 0.0, 0.0));
            let pieces = html::collapse(&pieces);
            if pieces.is_empty() {
                return None;
            }
            let runs = pieces
                .into_iter()
                .enumerate()
                .map(|(index, p)| {
                    let mut style = strut.clone();
                    style.italic |= p.italic;
                    if p.bold && !bold_is_block {
                        style.weight = bolder(style.weight);
                    }
                    Run { text: p.text, style, index }
                })
                .collect();
            Some(Block { runs, strut, line_height, margin_top, margin_bottom })
        })
        .collect()
}

/// `radial-gradient(ellipse at center, transparent 55%, rgba(0, 0, 0, .7) 100%)` over the frame
/// (`farthest-corner`: the ellipse of the frame's proportions through its corners).
#[allow(clippy::many_single_char_names)]
fn vignette(width: u32, height: u32) -> Layer {
    let mut pixmap = Pixmap::new(width.max(1), height.max(1)).expect("a non-empty frame");
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let (rx, ry) = (cx * std::f32::consts::SQRT_2, cy * std::f32::consts::SQRT_2);
    let w = pixmap.width() as usize;
    for (i, p) in pixmap.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let r = (((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2)).sqrt();
        let a = 0.7 * ((r - 0.55) / 0.45).clamp(0.0, 1.0);
        let a = (a * 255.0 + 0.5) as u8;
        *p = tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 0, a)
            .unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
    }
    Layer { pixmap, x: 0, y: 0 }
}
