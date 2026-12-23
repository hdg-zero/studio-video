//! Ready-made shots (the runtime's `visuals.ts` with the rules of `styles.css`): images that
//! move, video clips, titles, quotes, key figures, lists, charts and dates, painted between the
//! 3-D picture and the texts.
//!
//! As in the runtime they are pure functions of the segment's local time. Each element that
//! fades in (a word, an item, a caption…) is painted once into a layer and composed every frame
//! with its opacity and its rise; what changes shape (a growing bar, a line being drawn, a
//! counting figure) is painted for the frame.

// geometry reads best as x, y, w, h, d (device scale), c (context), f (frame)
#![allow(clippy::many_single_char_names)]

use std::collections::HashMap;
use std::path::PathBuf;

use chronophone_canvas2d::css::Rgba;
use chronophone_core::capsule::{ChartPoint, DateEvent, VisualSpec};
use chronophone_core::js::{str_len, to_fixed};
use chronophone_core::timeline::Timeline;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

use crate::overlays::{FG, Laid, MONO, MUTED, OverlaySpec, SANS, black, smooth};
use crate::paint::{self, Layer, Op, Shadow};
use crate::text::{self, Align, Flow, LineHeight, Paragraph, Run, TextStyle, layout_unit};

/// A picture or clip of a shot, resolved by the caller.
#[derive(Debug, Clone, PartialEq)]
pub enum Media {
    /// An image file.
    Image(PathBuf),
    /// Numbered frames `000001.jpg`… extracted at `fps` (`count` of them).
    Frames {
        /// Folder of the frames.
        dir: PathBuf,
        /// Number of frames.
        count: usize,
        /// Frames per second.
        fps: f64,
    },
}

/// What a shot needs at a frame (the runtime's `FrameInfo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInfo {
    /// Local time in the segment (s); under the credits, the source segment's, continued.
    pub u: f64,
    /// Segment length (s).
    pub len: f64,
    /// Voice start relative to the segment (s), 0 when silent.
    pub voice_at: f64,
    /// The segment has a voice.
    pub spoken: bool,
    /// Voice duration (s).
    pub dur: f64,
}

impl FrameInfo {
    /// Start of the voice and how long it speaks (the whole segment when silent).
    fn speech(&self) -> (f64, f64) {
        if !self.spoken || self.dur <= 0.0 { (0.4, (self.len - 1.2).max(0.5)) } else { (self.voice_at, self.dur) }
    }
}

/// `smooth(at, at + dur, u)` as the runtime writes it: opacity to 3 decimals, rise to 0.1 px.
fn reveal(u: f64, at: f64, dur: f64) -> (f32, f32) {
    let k = smooth(at, at + dur, u);
    let opacity: f32 = to_fixed(k, 3).parse().unwrap_or(0.0);
    let rise: f32 = to_fixed((1.0 - k) * 14.0, 1).parse().unwrap_or(0.0);
    (opacity, rise)
}

/// Composes `layer` raised by `rise` CSS px (the glyphs move by whole device pixels).
fn compose_risen(frame: &mut Pixmap, layer: Option<&Layer>, opacity: f32, rise: f32, dpr: f32) {
    let Some(layer) = layer else { return };
    if opacity <= 0.0 {
        return;
    }
    let dy = (rise * dpr).round() as i32;
    let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
    frame.draw_pixmap(layer.x, layer.y + dy, layer.pixmap.as_ref(), &paint, Transform::identity(), None);
}

fn shadow(dy: f32, blur: f32, alpha: f32, d: f32) -> Vec<Shadow> {
    vec![Shadow { dx: 0.0, dy: dy * d, blur: blur * d, color: black(alpha) }]
}

fn style(family: &'static str, weight: u16, size: f32, color: Rgba) -> TextStyle {
    TextStyle {
        family,
        weight,
        size,
        color,
        letter_spacing: 0.0,
        word_spacing: 0.0,
        uppercase: false,
        tabular: false,
        italic: false,
    }
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a: c.a * a, ..c }
}

/// White space collapsed as one block.
fn collapsed(text: &str) -> String {
    crate::html::collapse(&[crate::html::Piece { text: text.to_owned(), ..Default::default() }])
        .into_iter()
        .map(|p| p.text)
        .collect()
}

fn plain(text: &str, style: &TextStyle) -> Vec<Run> {
    vec![Run { text: collapsed(text), style: style.clone(), index: 0 }]
}

fn flow(line_height: LineHeight, max_width: f32, align: Align) -> Flow {
    Flow { line_height, max_width, align, pad: 0.0 }
}

/// Width of the text on one line (`max-content`).
fn max_content(runs: &[Run], strut: &TextStyle, line_height: LineHeight) -> f32 {
    text::layout(runs, strut, flow(line_height, f32::INFINITY, Align::Left)).width
}

/// A paragraph `fit-content` wide (at most `max`), laid out at that width.
fn fit(runs: &[Run], strut: &TextStyle, line_height: LineHeight, max: f32, align: Align) -> Paragraph {
    // a shrink-to-fit box: as wide as its content, at most `max`, whatever its lines
    let width = max_content(runs, strut, line_height).min(max);
    let mut p = text::layout(runs, strut, flow(line_height, width, align));
    p.width = width;
    p
}

/// The words of `text` (split at white space) as runs: word `i` has index `i`, the spaces
/// between them `usize::MAX`.
fn word_runs(text: &str, style: &TextStyle) -> (Vec<Run>, usize) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut runs = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            runs.push(Run { text: " ".into(), style: style.clone(), index: usize::MAX });
        }
        runs.push(Run { text: (*w).to_owned(), style: style.clone(), index: i });
    }
    (runs, words.len())
}

/// One layer per word of a paragraph revealed word by word.
fn word_layers(p: &Paragraph, x: f32, y: f32, n: usize, shadows: &[Shadow], d: f32) -> Vec<Option<Layer>> {
    let mut laid = Laid::text(vec![(p.clone(), x, y)], shadows.to_vec(), d);
    (0..n)
        .map(|i| {
            laid.only = Some(i);
            laid.paint(None)
        })
        .collect()
}

fn text_layer(p: Paragraph, x: f32, y: f32, shadows: &[Shadow], d: f32) -> Option<Layer> {
    Laid::text(vec![(p, x, y)], shadows.to_vec(), d).paint(None)
}

fn text_ops(p: Paragraph, x: f32, y: f32, shadows: &[Shadow], d: f32) -> Vec<Op> {
    Laid::text(vec![(p, x, y)], shadows.to_vec(), d).ops(None)
}

/// A rectangle snapped to whole CSS pixels, in device px.
fn rect(x: f32, y: f32, w: f32, h: f32, radius: f32, d: f32) -> Option<tiny_skia::Path> {
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    paint::rect_path(x0 * d, y0 * d, (x1 - x0) * d, (y1 - y0) * d, radius * d)
}

/// A circle (`border-radius: 50%` box) in device px.
fn circle(cx: f32, cy: f32, r: f32, d: f32) -> Option<tiny_skia::Path> {
    tiny_skia::PathBuilder::from_circle(cx * d, cy * d, r * d)
}

/// Intl.NumberFormat of `lang` with exactly `decimals` fraction digits (`fixed`) or at most
/// `decimals` (trailing zeros dropped).
pub fn format_number(lang: &str, value: f64, decimals: usize, fixed: bool) -> String {
    let base = lang.split(['-', '_']).next().unwrap_or("fr").to_ascii_lowercase();
    // (group separator, decimal separator, minimum digits before grouping applies)
    let (group, point, min_group) = match base.as_str() {
        "fr" => ("\u{202f}", ",", 4),
        "de" | "it" | "nl" | "pt" | "id" | "tr" | "da" => (".", ",", 4),
        "es" | "pl" => (if base == "pl" { "\u{a0}" } else { "." }, ",", 5),
        "ru" | "uk" | "cs" | "sk" | "fi" | "sv" | "nb" | "no" => ("\u{a0}", ",", if base == "ru" { 5 } else { 4 }),
        _ => (",", ".", 4),
    };
    let s = to_fixed(value.abs(), decimals);
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let frac = if fixed { frac } else { frac.trim_end_matches('0') };
    let mut grouped = String::new();
    if int.len() >= min_group {
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                grouped.push_str(group);
            }
            grouped.push(c);
        }
    } else {
        grouped.push_str(int);
    }
    let negative = value < 0.0 && (int.bytes().any(|b| b != b'0') || frac.bytes().any(|b| b != b'0'));
    let sign = if negative { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}{point}{frac}") }
}

/// The page's layout facts.
#[derive(Clone)]
struct Ctx {
    w: f32,
    h: f32,
    d: f32,
    portrait: bool,
    accent: Rgba,
    background: Rgba,
    lang: String,
}

trait Shot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap);
}

// ── title ──

struct TitleShot {
    words: Vec<Option<Layer>>,
    sub: Option<Layer>,
    rule: (f32, f32),
    accent: Rgba,
    d: f32,
}

impl TitleShot {
    fn new(text: &str, sub: &str, c: &Ctx) -> Self {
        let d = c.d;
        let (pl, pr, pb) = if c.portrait { (52.0, 52.0, 120.0) } else { (120.0, 120.0, 40.0) };
        let cw = c.w - pl - pr;
        let mut st = style(SANS, 700, if c.portrait { 56.0 } else { 72.0 }, FG);
        st.letter_spacing = -0.02 * st.size;
        let (runs, n) = word_runs(text, &st);
        let lh = LineHeight::Factor(1.05);
        let p = fit(&runs, &st, lh, cw, Align::Center);
        let sub_p = (!sub.is_empty()).then(|| {
            let s = style(SANS, 300, 24.0, MUTED);
            fit(&plain(sub, &s), &s, LineHeight::Normal, cw, Align::Center)
        });
        let total = p.height + sub_p.as_ref().map_or(0.0, |s| 20.0 + s.height) + 26.0 + 3.0;
        let mut y = layout_unit((c.h - pb - total) / 2.0);
        let center = |w: f32| pl + layout_unit((cw - w) / 2.0);
        let shadows = shadow(2.0, 24.0, 0.9, d);
        let words = word_layers(&p, center(p.width), y, n, &shadows, d);
        y += p.height;
        let sub = sub_p.map(|s| {
            y += 20.0;
            let (x, top) = (center(s.width), y);
            y += s.height;
            text_layer(s, x, top, &shadows, d)
        });
        y += 26.0;
        Self { words, sub: sub.flatten(), rule: (pl + cw / 2.0, y), accent: c.accent, d }
    }
}

impl Shot for TitleShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let n = self.words.len();
        for (i, w) in self.words.iter().enumerate() {
            let (o, r) = reveal(f.u, 0.35 + 0.8 * i as f64 / n.max(1) as f64, 0.45);
            compose_risen(frame, w.as_ref(), o, r, self.d);
        }
        let k: f32 = to_fixed(smooth(0.6, 1.6, f.u), 3).parse().unwrap_or(0.0);
        if k > 0.0 {
            let (cx, y) = self.rule;
            let d = self.d;
            // scaleX about the centre: the box and its glow shrink horizontally
            let w = 120.0 * k;
            let path = paint::rect_path((cx - w / 2.0) * d, y * d, w * d, 3.0 * d, 0.0);
            if let Some(path) = path {
                let ops = [
                    Op::BoxShadow(path.clone(), Shadow { dx: 0.0, dy: 0.0, blur: 14.0 * d, color: self.accent }),
                    Op::Fill(path, self.accent),
                ];
                if let Some(layer) = paint::render(&ops) {
                    paint::compose(frame, &layer, 1.0);
                }
            }
        }
        let (o, r) = reveal(f.u, 1.3, 0.6);
        compose_risen(frame, self.sub.as_ref(), o, r, self.d);
    }
}

// ── quote ──

struct QuoteShot {
    mark: Option<Layer>,
    words: Vec<Option<Layer>>,
    author: Option<Layer>,
    length: usize,
    d: f32,
}

impl QuoteShot {
    fn new(text: &str, author: &str, c: &Ctx) -> Self {
        let d = c.d;
        let (pl, pr, pb) = if c.portrait { (52.0, 64.0, 160.0) } else { (170.0, 170.0, 60.0) };
        let cw = c.w - pl - pr;
        let shadows = shadow(2.0, 20.0, 0.9, d);
        let mark_style = style(SANS, 300, 110.0, c.accent);
        let mark = text::layout(&plain("«", &mark_style), &mark_style, flow(LineHeight::Factor(1.0), cw, Align::Left));
        let mut st = style(SANS, 400, if c.portrait { 36.0 } else { 42.0 }, FG);
        st.word_spacing = 0.0;
        let (runs, n) = word_runs(text, &st);
        let width = if c.portrait { cw } else { cw.min(940.0) };
        let p = text::layout(&runs, &st, flow(LineHeight::Factor(1.3), width, Align::Left));
        let author_p = (!author.is_empty()).then(|| {
            let mut s = style(MONO, 400, 16.0, c.accent);
            s.letter_spacing = 0.2 * 16.0;
            s.uppercase = true;
            text::layout(&plain(&format!("— {author}"), &s), &s, flow(LineHeight::Normal, cw, Align::Left))
        });
        let total = 70.0 + p.height + author_p.as_ref().map_or(0.0, |a| 26.0 + a.height);
        let mut y = layout_unit((c.h - pb - total) / 2.0);
        let mark = text_layer(mark, pl - 6.0, y, &shadows, d);
        y += 70.0;
        let words = word_layers(&p, pl, y, n, &shadows, d);
        y += p.height;
        let author = author_p.map(|a| text_layer(a, pl, y + 26.0, &shadows, d));
        Self { mark, words, author: author.flatten(), length: str_len(text), d }
    }
}

impl Shot for QuoteShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let (from, span) = f.speech();
        if let Some(m) = &self.mark {
            paint::compose(frame, m, 1.0);
        }
        // the words follow the voice when it reads the quote, else appear within two seconds
        let over = (span * 0.8).min((self.length as f64 / 18.0).max(1.6));
        let at = from.min(0.6);
        let n = self.words.len();
        for (i, w) in self.words.iter().enumerate() {
            let (o, r) = reveal(f.u, at + over * i as f64 / n.max(1) as f64, 0.45);
            compose_risen(frame, w.as_ref(), o, r, self.d);
        }
        let (o, r) = reveal(f.u, at + over + 0.2, 0.6);
        compose_risen(frame, self.author.as_ref(), o, r, self.d);
    }
}

// ── key figure ──

struct StatShot {
    value: f64,
    decimals: usize,
    prefix: String,
    suffix: String,
    size: f32,
    label: Option<Layer>,
    /// The figure's top and the content's horizontal centre.
    top: f32,
    center: f32,
    ctx: Ctx,
    last: Option<(String, Option<Layer>)>,
}

impl StatShot {
    fn new(value: f64, decimals: u32, prefix: &str, suffix: &str, label: &str, c: &Ctx) -> Self {
        let decimals = decimals as usize;
        let (pl, pr, pb) = if c.portrait { (52.0, 52.0, 140.0) } else { (0.0, 0.0, 30.0) };
        let cw = c.w - pl - pr;
        // long figures get a smaller size so they always fit the width
        let digits = str_len(&format!("{prefix}{}", format_number(&c.lang, value, decimals, true))) as f64
            + str_len(suffix) as f64 * 0.55;
        let size = (1700.0 / digits.max(1.0)).round().min(150.0) as f32;
        let label_p = (!label.is_empty()).then(|| {
            let s = style(SANS, 300, if c.portrait { 25.0 } else { 26.0 }, MUTED);
            fit(
                &plain(label, &s),
                &s,
                LineHeight::Normal,
                cw.min(if c.portrait { 560.0 } else { 760.0 }),
                Align::Center,
            )
        });
        let total = size + label_p.as_ref().map_or(0.0, |l| 18.0 + l.height);
        let top = layout_unit((c.h - pb - total) / 2.0);
        let center = pl + cw / 2.0;
        let shadows = shadow(2.0, 24.0, 0.9, c.d);
        let label = label_p.map(|l| {
            let x = pl + layout_unit((cw - l.width) / 2.0);
            text_layer(l, x, top + size + 18.0, &shadows, c.d)
        });
        Self {
            value,
            decimals,
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
            size,
            label: label.flatten(),
            top,
            center,
            ctx: c.clone(),
            last: None,
        }
    }

    fn figure(&self, text: &str) -> Option<Layer> {
        let c = &self.ctx;
        let mut num = style(SANS, 700, self.size, FG);
        num.letter_spacing = -0.03 * self.size;
        num.tabular = true;
        let mut suf = TextStyle { color: c.accent, size: 0.55 * self.size, ..num.clone() };
        suf.letter_spacing = num.letter_spacing;
        // white space collapsed across the figure and its suffix, as one block
        let pieces = crate::html::collapse(&[
            crate::html::Piece { text: text.to_owned(), ..Default::default() },
            crate::html::Piece { text: self.suffix.clone(), small: true, ..Default::default() },
        ]);
        let runs: Vec<Run> = pieces
            .into_iter()
            .map(|p| {
                let (style, index) = if p.small { (suf.clone(), 1) } else { (num.clone(), 0) };
                Run { text: p.text, style, index }
            })
            .collect();
        // Chromium quirk (measured): when the figure holds a narrow no-break space (the French
        // thousands separator, from a fallback font) and the line has no letter (a suffix such as
        // « € » or « % », not « m/s »: no script but Common), the tabular digits get no
        // letter-spacing, nor does the last character of the line
        let quirk =
            text.contains('\u{202f}') && !format!("{}{}", self.prefix, self.suffix).chars().any(char::is_alphabetic);
        let runs: Vec<Run> = runs
            .into_iter()
            .map(|mut r| {
                if quirk && r.index == 0 {
                    r.style.letter_spacing = 0.0;
                }
                r
            })
            .collect();
        let lh = LineHeight::Factor(1.0);
        let mut p = text::layout(&runs, &num, flow(lh, f32::INFINITY, Align::Left));
        if quirk
            && let Some(line) = p.lines.last_mut()
            && let Some(last) = line.fragments.iter_mut().rev().find(|f| !f.space)
            && last.index == 1
        {
            last.width -= suf.letter_spacing;
            line.width -= suf.letter_spacing;
        }
        // margin-left: 0.1em on the suffix
        let margin = 0.1 * suf.size;
        for line in &mut p.lines {
            let mut seen = false;
            for f in &mut line.fragments {
                if f.index == 1 {
                    seen = true;
                }
                if seen {
                    f.x += margin;
                }
            }
            if seen {
                line.width += margin;
            }
        }
        p.width = p.lines.iter().map(|l| l.width).fold(0.0, f32::max);
        let x = layout_unit(self.center - p.width / 2.0);
        text_layer(p, x, self.top, &shadow(2.0, 24.0, 0.9, c.d), c.d)
    }
}

impl Shot for StatShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let (from, _) = f.speech();
        let k = smooth(from, from + 2.2, f.u);
        // ease out: fast at first, settles on the exact value
        let value = self.value * (1.0 - (1.0 - k).powi(3));
        let text = format!("{}{}", self.prefix, format_number(&self.ctx.lang, value, self.decimals, true));
        if self.last.as_ref().is_none_or(|(t, _)| *t != text) {
            let layer = self.figure(&text);
            self.last = Some((text, layer));
        }
        let d = self.ctx.d;
        let (o, r) = reveal(f.u, from - 0.3, 0.4);
        compose_risen(frame, self.last.as_ref().and_then(|(_, l)| l.as_ref()), o, r, d);
        let (o, r) = reveal(f.u, from + 0.6, 0.6);
        compose_risen(frame, self.label.as_ref(), o, r, d);
    }
}

// ── list ──

struct ListShot {
    items: Vec<Option<Layer>>,
    d: f32,
}

impl ListShot {
    fn new(items: &[String], numbered: bool, c: &Ctx) -> Self {
        let d = c.d;
        let (pt, pr, pb, pl) = if c.portrait { (260.0, 96.0, 330.0, 52.0) } else { (120.0, 140.0, 110.0, 96.0) };
        let cw = c.w - pl - pr;
        let item_w = if c.portrait { cw } else { cw.min(900.0) };
        let st = style(SANS, 500, if c.portrait { 29.0 } else { 30.0 }, FG);
        let lh = LineHeight::Factor(1.25);
        let shadows = shadow(2.0, 16.0, 0.95, d);
        let mut mark_style = style(MONO, 400, 22.0, c.accent);
        mark_style.size = 22.0;
        // each item: its marker, its text, the baseline from its top, its height
        let laid: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mark = numbered.then(|| {
                    let runs = plain(&(i + 1).to_string(), &mark_style);
                    text::layout(&runs, &mark_style, flow(lh, f32::INFINITY, Align::Left))
                });
                let mark_w = mark.as_ref().map_or(12.0, |m| m.width.max(34.0));
                let runs = plain(t, &st);
                let avail = item_w - mark_w - 18.0;
                let p = fit(&runs, &st, lh, avail, Align::Left);
                let text_above = p.lines.first().map_or(0.0, |l| l.baseline);
                let mark_above = mark.as_ref().map_or(12.0, |m| m.lines.first().map_or(0.0, |l| l.baseline));
                let mark_below = mark.as_ref().map_or(0.0, |m| m.height - m.lines.first().map_or(0.0, |l| l.baseline));
                let above = text_above.max(mark_above);
                let height = above + (p.height - text_above).max(mark_below);
                (mark, mark_w, p, above, height)
            })
            .collect();
        let total: f32 = laid.iter().map(|l| l.4).sum::<f32>() + 18.0 * laid.len().saturating_sub(1) as f32;
        let mut y = pt + layout_unit((c.h - pt - pb - total) / 2.0);
        let items = laid
            .into_iter()
            .map(|(mark, mark_w, p, above, height)| {
                let baseline = y + above;
                let mut ops = Vec::new();
                match mark {
                    None => {
                        // an empty box sits on the baseline, then translateY(-4px)
                        if let Some(path) = rect(pl, baseline - 12.0 - 4.0, 12.0, 12.0, 0.0, d) {
                            ops.push(Op::BoxShadow(
                                path.clone(),
                                Shadow { dx: 0.0, dy: 0.0, blur: 10.0 * d, color: c.accent },
                            ));
                            ops.push(Op::Fill(path, c.accent));
                        }
                    }
                    Some(m) => {
                        let top = baseline - m.lines.first().map_or(0.0, |l| l.baseline);
                        ops.extend(text_ops(m, pl, top, &shadows, d));
                    }
                }
                let top = baseline - p.lines.first().map_or(0.0, |l| l.baseline);
                ops.extend(text_ops(p, pl + mark_w + 18.0, top, &shadows, d));
                y += height + 18.0;
                paint::render(&ops)
            })
            .collect();
        Self { items, d }
    }
}

impl Shot for ListShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let (from, span) = f.speech();
        let n = self.items.len();
        for (i, item) in self.items.iter().enumerate() {
            let (o, r) = reveal(f.u, from + span * 0.85 * i as f64 / n.max(1) as f64, 0.5);
            compose_risen(frame, item.as_ref(), o, r, self.d);
        }
    }
}

// ── charts ──

/// `Intl.NumberFormat(lang, { maximumFractionDigits: 2 })` followed by the unit.
fn chart_value(lang: &str, v: f64, unit: &str) -> String {
    let n = format_number(lang, v, 2, false);
    if unit.is_empty() { n } else { format!("{n} {unit}") }
}

struct Plot {
    x: f32,
    y: f32,
    w: f32,
    /// Content height (the bottom border excluded).
    h: f32,
}

/// The chart frame: the title, the plot box and its bottom border (always shown).
fn chart_frame(title: &str, c: &Ctx) -> (Plot, Option<Layer>) {
    let d = c.d;
    let (pt, pr, pb, pl) = if c.portrait { (270.0, 72.0, 360.0, 52.0) } else { (150.0, 120.0, 120.0, 120.0) };
    let cw = c.w - pl - pr;
    let shadows = shadow(1.0, 10.0, 0.9, d);
    let mut ops = Vec::new();
    let mut y = pt;
    if !title.is_empty() {
        let mut s = style(MONO, 400, 15.0, MUTED);
        s.letter_spacing = 0.2 * 15.0;
        s.uppercase = true;
        let p = text::layout(&plain(title, &s), &s, flow(LineHeight::Normal, cw, Align::Left));
        let h = p.height;
        ops.extend(text_ops(p, pl, y, &shadows, d));
        y += h + 14.0;
    }
    let h = c.h - pb - y;
    if let Some(path) = rect(pl, y + h - 1.0, cw, 1.0, 0.0, d) {
        ops.push(Op::Fill(path, Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.35 }));
    }
    (Plot { x: pl, y, w: cw, h: h - 1.0 }, paint::render(&ops))
}

struct BarShot {
    frame_layer: Option<Layer>,
    plot: Plot,
    /// Per bar: x, column width, value layer, share of the plot height, and the most the bar
    /// can grow (the column less its value: CSS flex shrinks the bar).
    bars: Vec<(f32, f32, Option<Layer>, f32, f32)>,
    labels: Option<Layer>,
    accent: Rgba,
    d: f32,
}

impl BarShot {
    fn new(data: &[ChartPoint], unit: &str, title: &str, c: &Ctx) -> Self {
        let d = c.d;
        let (plot, frame_layer) = chart_frame(title, c);
        let max = data.iter().map(|p| p.value).fold(0.0, f64::max);
        let max = if max == 0.0 { 1.0 } else { max };
        let min = data.iter().map(|p| p.value).fold(0.0, f64::min);
        let gap = if c.portrait { 10.0 } else { 22.0 };
        let n = data.len().max(1) as f32;
        let col_w = (plot.w - gap * (n - 1.0)) / n;
        let shadows = shadow(1.0, 10.0, 0.9, d);
        let value_style = style(SANS, 600, if c.portrait { 16.0 } else { 20.0 }, FG);
        let label_style = style(SANS, 400, if c.portrait { 13.0 } else { 16.0 }, MUTED);
        let mut label_ops = Vec::new();
        let bottom = plot.y + plot.h;
        let bars = data
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let x = plot.x + layout_unit(i as f32 * (col_w + gap));
                let text = chart_value(&c.lang, p.value, unit);
                let v =
                    fit(&plain(&text, &value_style), &value_style, LineHeight::Normal, f32::INFINITY, Align::Center);
                let vh = v.height;
                let vx = x + layout_unit((col_w - v.width) / 2.0);
                // painted with its bottom on the column's bottom; raised with the bar
                let value = text_layer(v, vx, bottom - 8.0 - vh, &shadows, d);
                let label = if c.portrait {
                    text::layout(
                        &plain(&p.label, &label_style),
                        &label_style,
                        flow(LineHeight::Factor(1.15), col_w, Align::Center),
                    )
                } else {
                    fit(&plain(&p.label, &label_style), &label_style, LineHeight::Normal, f32::INFINITY, Align::Left)
                };
                let lx = if c.portrait { x } else { x + layout_unit((col_w - label.width) / 2.0) };
                label_ops.extend(text_ops(label, lx, bottom + 1.0 + 10.0, &shadows, d));
                let h = ((p.value - min).max(0.0) / if max - min == 0.0 { 1.0 } else { max - min }) as f32;
                (x, col_w, value, h, plot.h - 8.0 - vh)
            })
            .collect();
        Self { frame_layer, plot, bars, labels: paint::render(&label_ops), accent: c.accent, d }
    }
}

impl Shot for BarShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let d = self.d;
        if let Some(l) = &self.frame_layer {
            paint::compose(frame, l, 1.0);
        }
        if let Some(l) = &self.labels {
            paint::compose(frame, l, 1.0);
        }
        let (from, span) = f.speech();
        let n = self.bars.len();
        let bottom = self.plot.y + self.plot.h;
        for (i, (x, w, value, h, room)) in self.bars.iter().enumerate() {
            let at = from + span.min(4.0) * 0.7 * i as f64 / n.max(1) as f64;
            let pct: f32 = to_fixed(f64::from(*h) * 100.0 * smooth(at, at + 0.9, f.u), 2).parse().unwrap_or(0.0);
            let bar_h = layout_unit(pct / 100.0 * self.plot.h).min(*room);
            if bar_h > 0.0 {
                let bw = layout_unit(w * 0.7);
                let bx = x + layout_unit((w - bw) / 2.0);
                let top = bottom - bar_h;
                if let Some(path) = top_rounded(bx, top, bw, bar_h, 3.0, d) {
                    let ops = [
                        Op::BoxShadow(
                            path.clone(),
                            Shadow { dx: 0.0, dy: 0.0, blur: 18.0 * d, color: with_alpha(self.accent, 0.5) },
                        ),
                        Op::Gradient(
                            path,
                            (top.round() * d, self.accent),
                            (bottom.round() * d, with_alpha(self.accent, 0.45)),
                        ),
                    ];
                    if let Some(layer) = paint::render(&ops) {
                        paint::compose(frame, &layer, 1.0);
                    }
                }
            }
            let (o, r) = reveal(f.u, at + 0.6, 0.4);
            // the value sits on the bar: moved up by its height (whole device pixels)
            let lift = -(bar_h * d).round() / d;
            compose_risen(frame, value.as_ref(), o, r + lift, d);
        }
    }
}

/// A rectangle with its two top corners rounded (`border-radius: r r 0 0`), snapped.
fn top_rounded(x: f32, y: f32, w: f32, h: f32, r: f32, d: f32) -> Option<tiny_skia::Path> {
    let (x0, y0, x1, y1) = (x.round() * d, y.round() * d, (x + w).round() * d, (y + h).round() * d);
    let r = (r * d).min((x1 - x0) / 2.0).min(y1 - y0);
    let k = 0.552_284_8 * r;
    let mut p = tiny_skia::PathBuilder::new();
    p.move_to(x0, y1);
    p.line_to(x0, y0 + r);
    p.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    p.line_to(x1 - r, y0);
    p.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    p.line_to(x1, y1);
    p.close();
    p.finish()
}

struct LineShot {
    frame_layer: Option<Layer>,
    /// Points in device px.
    points: Vec<(f32, f32)>,
    marks: Vec<(Option<Layer>, f64)>,
    accent: Rgba,
    d: f32,
}

impl LineShot {
    fn new(data: &[ChartPoint], unit: &str, title: &str, c: &Ctx) -> Self {
        let d = c.d;
        let (plot, frame_layer) = chart_frame(title, c);
        let max = data.iter().map(|p| p.value).fold(0.0, f64::max);
        let max = if max == 0.0 { 1.0 } else { max };
        let min = data.iter().map(|p| p.value).fold(0.0, f64::min);
        let range = if max - min == 0.0 { 1.0 } else { max - min };
        let (vw, vh) = (1000.0f64, 400.0f64);
        let n = data.len();
        let pts: Vec<(f64, f64)> = data
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let x = if n == 1 { vw / 2.0 } else { vw * i as f64 / (n - 1) as f64 };
                (x, vh - (p.value - min) / range * vh * 0.9 - vh * 0.05)
            })
            .collect();
        // the path is written with one decimal; the viewBox (-20 -20 1040 440) is stretched
        let to_plot = |x: f64, y: f64| {
            (plot.x + ((x + 20.0) / 1040.0) as f32 * plot.w, plot.y + ((y + 20.0) / 440.0) as f32 * plot.h)
        };
        let points = pts
            .iter()
            .map(|&(x, y)| {
                let x: f64 = to_fixed(x, 1).parse().unwrap_or(x);
                let y: f64 = to_fixed(y, 1).parse().unwrap_or(y);
                let (px, py) = to_plot(x, y);
                (px * d, py * d)
            })
            .collect();
        let shadows = shadow(1.0, 10.0, 0.9, d);
        let value_style = style(SANS, 600, if c.portrait { 15.0 } else { 18.0 }, FG);
        let label_style = style(SANS, 400, if c.portrait { 12.0 } else { 15.0 }, MUTED);
        let marks = data
            .iter()
            .zip(&pts)
            .enumerate()
            .map(|(i, (p, &(x, y)))| {
                // left/top in % of the plot, as the runtime writes them
                let left = plot.x + layout_unit((((x + 20.0) / 1040.0) * f64::from(plot.w)) as f32);
                let top = plot.y + layout_unit((((y + 20.0) / 440.0) * f64::from(plot.h)) as f32);
                let mut ops = Vec::new();
                if let Some(dot) = circle(left, top, 6.0, d) {
                    ops.push(Op::BoxShadow(dot.clone(), Shadow { dx: 0.0, dy: 0.0, blur: 10.0 * d, color: c.accent }));
                    ops.push(Op::Fill(dot, FG));
                }
                let v = fit(
                    &plain(&chart_value(&c.lang, p.value, unit), &value_style),
                    &value_style,
                    LineHeight::Normal,
                    f32::INFINITY,
                    Align::Left,
                );
                let (vw, vh) = (v.width, v.height);
                ops.extend(text_ops(v, left - vw / 2.0, top - 14.0 - vh, &shadows, d));
                let l =
                    fit(&plain(&p.label, &label_style), &label_style, LineHeight::Normal, f32::INFINITY, Align::Left);
                let lw = l.width;
                ops.extend(text_ops(l, left - lw / 2.0, top + 14.0, &shadows, d));
                let at = if n == 1 { 0.0 } else { i as f64 / (n - 1) as f64 };
                (paint::render(&ops), at)
            })
            .collect();
        Self { frame_layer, points, marks, accent: c.accent, d }
    }

    /// The polyline cut at `fraction` of its length.
    fn partial(&self, fraction: f32) -> Option<tiny_skia::Path> {
        let lengths: Vec<f32> =
            self.points.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).collect();
        let total: f32 = lengths.iter().sum();
        let mut left = total * fraction;
        let mut pb = tiny_skia::PathBuilder::new();
        let first = *self.points.first()?;
        pb.move_to(first.0, first.1);
        for (w, len) in self.points.windows(2).zip(&lengths) {
            if left >= *len {
                pb.line_to(w[1].0, w[1].1);
                left -= len;
            } else {
                let k = if *len > 0.0 { left / len } else { 0.0 };
                pb.line_to(w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k);
                break;
            }
        }
        pb.finish()
    }
}

impl Shot for LineShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let d = self.d;
        if let Some(l) = &self.frame_layer {
            paint::compose(frame, l, 1.0);
        }
        let (from, span) = f.speech();
        let draw = (span * 0.8).min(5.0);
        let offset: f32 = to_fixed(1.0 - ((f.u - from) / draw).clamp(0.0, 1.0), 4).parse().unwrap_or(1.0);
        if offset < 1.0
            && let Some(path) = self.partial(1.0 - offset)
        {
            // filter: drop-shadow(0 0 6px accent) under the stroke
            let width = 4.0 * d;
            let stroke = tiny_skia::Stroke {
                width,
                line_cap: tiny_skia::LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..tiny_skia::Stroke::default()
            };
            if let Some(outline) = path.stroke(&stroke, 1.0) {
                let ops = [
                    Op::Shadow(outline.clone(), Shadow { dx: 0.0, dy: 0.0, blur: 6.0 * d, color: self.accent }),
                    Op::Fill(outline, self.accent),
                ];
                if let Some(layer) = paint::render(&ops) {
                    paint::compose(frame, &layer, 1.0);
                }
            }
        }
        for (layer, at) in &self.marks {
            let (o, r) = reveal(f.u, from + at * draw - 0.1, 0.4);
            compose_risen(frame, layer.as_ref(), o, r, d);
        }
    }
}

// ── dates ──

struct DatesShot {
    events: Vec<Option<Layer>>,
    axis: (f32, f32, f32, f32),
    portrait: bool,
    accent: Rgba,
    d: f32,
}

impl DatesShot {
    fn new(events: &[DateEvent], c: &Ctx) -> Self {
        let d = c.d;
        let n = events.len();
        let shadows = shadow(1.0, 10.0, 0.95, d);
        let date_style = style(SANS, 700, 30.0, FG);
        let text_style = style(SANS, 400, 17.0, MUTED);
        let axis =
            if c.portrait { (92.0, 210.0, 2.0, c.h - 330.0 - 210.0) } else { (56.0, c.h / 2.0, c.w - 112.0, 2.0) };
        let events = events
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pos = if n == 1 { 50.0 } else { i as f32 / (n - 1) as f32 };
                let (ex, ey) = if c.portrait {
                    (93.0, layout_unit(c.h * if n == 1 { 0.5 } else { (22.0 + 52.0 * pos) / 100.0 }))
                } else {
                    (layout_unit(c.w * if n == 1 { 0.5 } else { (14.0 + 72.0 * pos) / 100.0 }), layout_unit(c.h / 2.0))
                };
                let mut ops = Vec::new();
                if let Some(dot) = circle(ex, ey + 1.0, 7.0, d) {
                    ops.push(Op::BoxShadow(dot.clone(), Shadow { dx: 0.0, dy: 0.0, blur: 12.0 * d, color: c.accent }));
                    ops.push(Op::Fill(dot, c.accent));
                }
                let (width, align) = if c.portrait { (480.0, Align::Left) } else { (220.0, Align::Center) };
                let date =
                    text::layout(&plain(&e.date, &date_style), &date_style, flow(LineHeight::Normal, width, align));
                let txt = text::layout(
                    &plain(&e.text, &text_style),
                    &text_style,
                    flow(LineHeight::Factor(1.3), width, align),
                );
                let x = if c.portrait { ex + 30.0 } else { ex - width / 2.0 };
                let above = i % 2 == 0;
                let (date_top, text_top) = if c.portrait {
                    (ey - 2.0 - date.height, ey + 6.0)
                } else if above {
                    (ey - 70.0 - date.height, ey - 22.0 - txt.height)
                } else {
                    (ey + 22.0, ey + 62.0)
                };
                ops.extend(text_ops(date, x, date_top, &shadows, d));
                ops.extend(text_ops(txt, x, text_top, &shadows, d));
                paint::render(&ops)
            })
            .collect();
        Self { events, axis, portrait: c.portrait, accent: c.accent, d }
    }
}

impl Shot for DatesShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let d = self.d;
        let k: f32 = to_fixed(smooth(0.2, 1.4, f.u), 3).parse().unwrap_or(0.0);
        if k > 0.0 {
            let (x, y, w, h) = self.axis;
            let (w2, h2) = if self.portrait { (w, h * k) } else { (w * k, h) };
            let path = paint::rect_path(x * d, y * d, w2 * d, h2 * d, 0.0);
            if let Some(path) = path {
                // transparent → accent 6 % → accent 94 % → transparent along the (scaled) axis
                let (len, start) = if self.portrait { (h2 * d, y * d) } else { (w2 * d, x * d) };
                let stops = vec![
                    tiny_skia::GradientStop::new(0.0, paint::color(with_alpha(self.accent, 0.0))),
                    tiny_skia::GradientStop::new(0.06, paint::color(self.accent)),
                    tiny_skia::GradientStop::new(0.94, paint::color(self.accent)),
                    tiny_skia::GradientStop::new(1.0, paint::color(with_alpha(self.accent, 0.0))),
                ];
                let (p0, p1) = if self.portrait {
                    (tiny_skia::Point::from_xy(0.0, start), tiny_skia::Point::from_xy(0.0, start + len))
                } else {
                    (tiny_skia::Point::from_xy(start, 0.0), tiny_skia::Point::from_xy(start + len, 0.0))
                };
                if let Some(shader) =
                    tiny_skia::LinearGradient::new(p0, p1, stops, tiny_skia::SpreadMode::Pad, Transform::identity())
                {
                    let paint = tiny_skia::Paint { shader, anti_alias: true, ..tiny_skia::Paint::default() };
                    frame.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        let (from, span) = f.speech();
        let n = self.events.len();
        for (i, e) in self.events.iter().enumerate() {
            let (o, r) = reveal(f.u, from + span * 0.85 * i as f64 / n.max(1) as f64, 0.5);
            compose_risen(frame, e.as_ref(), o, r, d);
        }
    }
}

// ── image and video ──

/// Decodes an image file as premultiplied pixels.
pub fn load_picture(file: &std::path::Path) -> Result<Pixmap, String> {
    let img = image::ImageReader::open(file)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| format!("{}: {e}", file.display()))?
        .decode()
        .map_err(|e| format!("{}: {e}", file.display()))?
        .into_rgba8();
    let (w, h) = img.dimensions();
    let mut pixmap = Pixmap::new(w, h).ok_or_else(|| format!("{}: image vide", file.display()))?;
    for (p, px) in pixmap.pixels_mut().iter_mut().zip(img.pixels()) {
        let [r, g, b, a] = px.0;
        *p = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Ok(pixmap)
}

/// Camera motions of an image shot: scale and translation (% of the frame) at progress `p`.
fn motion(name: &str, p: f64) -> (f64, f64, f64) {
    let lerp = |a: f64, b: f64| a + (b - a) * p;
    match name {
        "zoom-in" => (lerp(1.02, 1.16), 0.0, 0.0),
        "zoom-out" => (lerp(1.16, 1.02), 0.0, 0.0),
        "pan-left" => (1.14, lerp(4.0, -4.0), 0.0),
        "pan-right" => (1.14, lerp(-4.0, 4.0), 0.0),
        "pan-up" => (1.14, 0.0, lerp(4.0, -4.0)),
        "pan-down" => (1.14, 0.0, lerp(-4.0, 4.0)),
        _ => (1.0, 0.0, 0.0),
    }
}

/// How the picture of a media shot moves: an image's camera motion, a clip's playback.
enum Play {
    /// Camera motion and the focus point kept in view.
    Motion(String, [f64; 2]),
    /// Clip frames, looped or held on the last one.
    Clip { looped: bool },
}

struct MediaShot {
    media: Media,
    play: Play,
    contain: bool,
    dim: f32,
    caption: Option<Layer>,
    credit: Option<Layer>,
    ctx: Ctx,
    /// Decoded pictures by frame index (a few kept: previews seek back and forth).
    pictures: HashMap<usize, Pixmap>,
    /// The blurred backdrop of `contain`, for the frame index it was made from.
    blurred: Option<(usize, Pixmap)>,
    dim_layer: Option<Layer>,
    warnings: Vec<String>,
}

impl MediaShot {
    #[allow(clippy::too_many_arguments)]
    fn new(media: Media, play: Play, fit_name: &str, dim: f64, caption: &str, credit: &str, c: &Ctx) -> Self {
        let d = c.d;
        let caption = (!caption.is_empty()).then(|| {
            let s = style(SANS, 400, 17.0, MUTED);
            let (right, bottom, max) = if c.portrait { (96.0, 300.0, 440.0) } else { (56.0, 118.0, 420.0) };
            let p = fit(&plain(caption, &s), &s, LineHeight::Normal, max, Align::Right);
            let (w, h) = (p.width, p.height);
            // content, 12 px of padding, a 2 px accent border on the right
            let x = c.w - right - 2.0 - 12.0 - w;
            let y = c.h - bottom - h;
            let mut ops = text_ops(p, x, y, &shadow(1.0, 8.0, 0.9, d), d);
            if let Some(border) = rect(c.w - right - 2.0, y, 2.0, h, 0.0, d) {
                ops.push(Op::Fill(border, c.accent));
            }
            paint::render(&ops)
        });
        let credit = (!credit.is_empty()).then(|| {
            let s = style(MONO, 400, 10.0, Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.55 });
            let p = fit(&plain(credit, &s), &s, LineHeight::Normal, f32::INFINITY, Align::Left);
            let x = c.w - 14.0 - p.width;
            let y = if c.portrait { 100.0 } else { c.h - 10.0 - p.height };
            text_layer(p, x, y, &shadow(1.0, 4.0, 0.9, d), d)
        });
        let dim = dim as f32;
        Self {
            media,
            play,
            contain: fit_name == "contain",
            dim,
            caption: caption.flatten(),
            credit: credit.flatten(),
            dim_layer: dim_gradient(c),
            ctx: c.clone(),
            pictures: HashMap::new(),
            blurred: None,
            warnings: Vec::new(),
        }
    }

    fn picture(&mut self, index: usize) -> Option<&Pixmap> {
        if !self.pictures.contains_key(&index) {
            let file = match &self.media {
                Media::Image(f) => f.clone(),
                Media::Frames { dir, .. } => dir.join(format!("{:06}.jpg", index + 1)),
            };
            match load_picture(&file) {
                Ok(p) => {
                    if self.pictures.len() >= 24 {
                        self.pictures.clear();
                    }
                    self.pictures.insert(index, p);
                }
                Err(e) => {
                    self.warnings.push(e);
                    return None;
                }
            }
        }
        self.pictures.get(&index)
    }
}

/// `object-fit` of a `iw × ih` picture in the frame: scale and offset (CSS px).
fn object_fit(iw: f32, ih: f32, w: f32, h: f32, contain: bool) -> (f32, f32, f32) {
    let s = if contain { (w / iw).min(h / ih) } else { (w / iw).max(h / ih) };
    (s, (w - iw * s) / 2.0, (h - ih * s) / 2.0)
}

/// `linear-gradient(180deg, rgba(0,0,0,.75), rgba(0,0,0,.35) 40%, rgba(0,0,0,.8))` over the frame.
fn dim_gradient(c: &Ctx) -> Option<Layer> {
    let (w, h) = ((c.w * c.d).round() as u32, (c.h * c.d).round() as u32);
    let mut pixmap = Pixmap::new(w, h)?;
    let width = w as usize;
    let rows: Vec<u8> = (0..h)
        .map(|y| {
            let t = (y as f32 + 0.5) / h as f32;
            let a = if t < 0.4 { 0.75 + (0.35 - 0.75) * t / 0.4 } else { 0.35 + (0.8 - 0.35) * (t - 0.4) / 0.6 };
            (a * 255.0 + 0.5) as u8
        })
        .collect();
    for (i, p) in pixmap.pixels_mut().iter_mut().enumerate() {
        *p = tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 0, rows[i / width])
            .unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
    }
    Some(Layer { pixmap, x: 0, y: 0 })
}

/// Blurs premultiplied pixels in place (each channel), `sigma` in pixels.
fn blur_rgba(pixmap: &mut Pixmap, sigma: f32) {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let mut planes: Vec<Vec<f32>> = (0..4).map(|_| Vec::with_capacity(w * h)).collect();
    for p in pixmap.pixels() {
        planes[0].push(f32::from(p.red()));
        planes[1].push(f32::from(p.green()));
        planes[2].push(f32::from(p.blue()));
        planes[3].push(f32::from(p.alpha()));
    }
    for plane in &mut planes {
        paint::blur(plane, w, h, sigma);
    }
    for (i, p) in pixmap.pixels_mut().iter_mut().enumerate() {
        let a = planes[3][i].round().clamp(0.0, 255.0) as u8;
        let c = |v: f32| (v.round().clamp(0.0, 255.0) as u8).min(a);
        *p = tiny_skia::PremultipliedColorU8::from_rgba(c(planes[0][i]), c(planes[1][i]), c(planes[2][i]), a)
            .unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
    }
}

impl Shot for MediaShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let c = self.ctx.clone();
        let d = c.d;
        frame.fill(tiny_skia::Color::BLACK);
        let index = match (&self.media, &self.play) {
            (Media::Frames { count, fps, .. }, Play::Clip { looped }) => {
                let raw = (f.u.max(0.0) * fps + 1e-6).floor() as usize;
                if *looped { raw % (*count).max(1) } else { raw.min(count.saturating_sub(1)) }
            }
            _ => 0,
        };
        let contain = self.contain;
        let image_motion = match &self.play {
            Play::Motion(m, focus) => Some((m.clone(), *focus)),
            Play::Clip { .. } => None,
        };
        if contain
            && self.blurred.as_ref().is_none_or(|(i, _)| *i != index)
            && let Some(b) = self.picture(index).map(|pic| backdrop(pic, &c))
        {
            self.blurred = b.map(|b| (index, b));
        }
        if contain && let Some((_, b)) = &self.blurred {
            frame.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        let Some(pic) = self.picture(index) else { return };
        let (iw, ih) = (pic.width() as f32, pic.height() as f32);
        let (s, ox, oy) = object_fit(iw, ih, c.w, c.h, contain);
        let mut t = Transform::from_row(s, 0.0, 0.0, s, ox, oy);
        if let Some((name, focus)) = image_motion {
            // the movement spans the segment, and continues under the credits
            let p = (f.u / (f.len + 6.0).max(1.0)).clamp(0.0, 1.0);
            let (ms, mx, my) = motion(&name, smooth(0.0, 1.0, p) * 0.35 + p * 0.65);
            let ms: f32 = to_fixed(ms, 4).parse().unwrap_or(1.0);
            let mx: f32 = to_fixed(mx, 2).parse().unwrap_or(0.0);
            let my: f32 = to_fixed(my, 2).parse().unwrap_or(0.0);
            let fx: f32 = to_fixed(focus[0] * 100.0, 1).parse().unwrap_or(50.0);
            let fy: f32 = to_fixed(focus[1] * 100.0, 1).parse().unwrap_or(50.0);
            let (gx, gy) = (fx / 100.0 * c.w, fy / 100.0 * c.h);
            let m = Transform::from_translate(gx, gy)
                .pre_translate(mx / 100.0 * c.w, my / 100.0 * c.h)
                .pre_scale(ms, ms)
                .pre_translate(-gx, -gy);
            t = t.post_concat(m);
        }
        let t = t.post_scale(d, d);
        paint::draw_bicubic(frame, pic, (t.sx, t.sy), (t.tx, t.ty));
        if self.dim > 0.0
            && let Some(l) = &self.dim_layer
        {
            paint::compose(frame, l, self.dim);
        }
        let (o, r) = reveal(f.u, 1.2, 0.8);
        compose_risen(frame, self.caption.as_ref(), o, r, d);
        if let Some(l) = &self.credit {
            paint::compose(frame, l, 1.0);
        }
    }
}

/// The blurred copy of a `contain` picture: cover, `blur(28px) brightness(.5)`, `scale(1.15)`.
fn backdrop(pic: &Pixmap, c: &Ctx) -> Option<Pixmap> {
    let d = c.d;
    let (fw, fh) = ((c.w * d).round() as u32, (c.h * d).round() as u32);
    // `blur(28px)` is a standard deviation, taken in the element's space before its scale(1.15)
    let sigma = 28.0 * 1.15 * d;
    let margin = (3.0 * sigma).ceil() as u32;
    let mut big = Pixmap::new(fw + 2 * margin, fh + 2 * margin)?;
    let (iw, ih) = (pic.width() as f32, pic.height() as f32);
    let (s, ox, oy) = object_fit(iw, ih, c.w, c.h, false);
    let t = Transform::from_row(s, 0.0, 0.0, s, ox, oy)
        .post_concat(
            Transform::from_translate(c.w / 2.0, c.h / 2.0).pre_scale(1.15, 1.15).pre_translate(-c.w / 2.0, -c.h / 2.0),
        )
        .post_scale(d, d)
        .post_translate(margin as f32, margin as f32);
    // the element's box is the frame: the picture is clipped to it before the filter
    let clip = {
        let mut mask = tiny_skia::Mask::new(big.width(), big.height())?;
        let r = tiny_skia::Rect::from_xywh(0.0, 0.0, c.w, c.h)?;
        let path = tiny_skia::PathBuilder::from_rect(r);
        let ct = Transform::from_translate(c.w / 2.0, c.h / 2.0)
            .pre_scale(1.15, 1.15)
            .pre_translate(-c.w / 2.0, -c.h / 2.0)
            .post_scale(d, d)
            .post_translate(margin as f32, margin as f32);
        mask.fill_path(&path, tiny_skia::FillRule::Winding, true, ct);
        mask
    };
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    big.draw_pixmap(0, 0, pic.as_ref(), &paint, t, Some(&clip));
    blur_rgba(&mut big, sigma);
    for p in big.pixels_mut() {
        let half = |v: u8| u16::from(v).div_ceil(2) as u8;
        *p = tiny_skia::PremultipliedColorU8::from_rgba(half(p.red()), half(p.green()), half(p.blue()), p.alpha())
            .unwrap_or(*p);
    }
    let mut out = Pixmap::new(fw, fh)?;
    out.draw_pixmap(
        -(margin as i32),
        -(margin as i32),
        big.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Some(out)
}

// ── colours and motifs (no text) ──

fn skia(c: Rgba) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(c.r, c.g, c.b, c.a).unwrap_or(tiny_skia::Color::BLACK)
}

fn colour_or(css: Option<&str>, fallback: Rgba) -> Rgba {
    css.and_then(chronophone_canvas2d::css::parse).unwrap_or(fallback)
}

/// Darkens the edges, as a lens would: the frame reads as a picture, not a flat fill.
fn vignette(frame: &mut Pixmap, strength: f32) {
    let (w, h) = (frame.width() as f32, frame.height() as f32);
    let centre = tiny_skia::Point::from_xy(w / 2.0, h / 2.0);
    let stops = vec![
        tiny_skia::GradientStop::new(0.55, tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, 0.0).expect("valid")),
        tiny_skia::GradientStop::new(1.0, tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, strength).expect("valid")),
    ];
    let shader = tiny_skia::RadialGradient::new(
        centre,
        0.0,
        centre,
        w.hypot(h) / 2.0,
        stops,
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    );
    if let (Some(shader), Some(rect)) = (shader, tiny_skia::Rect::from_xywh(0.0, 0.0, w, h)) {
        let paint = tiny_skia::Paint { shader, anti_alias: false, ..tiny_skia::Paint::default() };
        frame.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn fill_all(frame: &mut Pixmap, colour: Rgba) {
    frame.fill(skia(Rgba { a: 1.0, ..colour }));
}

/// A gradient over the whole frame that drifts (its direction and stops sway slowly), breathes
/// (its stops open and close), or stays still.
struct GradientShot {
    colours: Vec<Rgba>,
    angle: f32,
    motion: String,
}

impl GradientShot {
    fn new(colours: Option<&[String]>, angle: f64, motion: &str, c: &Ctx) -> Self {
        let parsed: Vec<Rgba> =
            colours.unwrap_or_default().iter().filter_map(|s| chronophone_canvas2d::css::parse(s)).collect();
        let colours = if parsed.len() >= 2 { parsed } else { vec![c.background, c.accent] };
        Self { colours, angle: angle as f32, motion: motion.to_owned() }
    }

    /// Direction (degrees) and the spread of the stops around the middle, at `u`.
    fn at(&self, u: f64) -> (f32, f32) {
        let tau = std::f64::consts::TAU;
        match self.motion.as_str() {
            "drift" => (self.angle + 14.0 * (tau * u / 16.0).sin() as f32, 1.0 + 0.12 * (tau * u / 11.0).sin() as f32),
            "pulse" => (self.angle, 1.0 + 0.25 * (tau * u / 5.0).sin() as f32),
            _ => (self.angle, 1.0),
        }
    }
}

impl Shot for GradientShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        let (w, h) = (frame.width() as f32, frame.height() as f32);
        let (angle, spread) = self.at(f.u);
        // CSS angles: 0deg points up, 90deg to the right; the line spans the frame's projection
        let (sin, cos) = angle.to_radians().sin_cos();
        let (dx, dy) = (sin, -cos);
        let half = f32::midpoint(w * dx.abs(), h * dy.abs()) * spread;
        let (cx, cy) = (w / 2.0, h / 2.0);
        let n = self.colours.len() - 1;
        let stops = self
            .colours
            .iter()
            .enumerate()
            .map(|(i, c)| tiny_skia::GradientStop::new(i as f32 / n as f32, skia(Rgba { a: 1.0, ..*c })))
            .collect();
        let shader = tiny_skia::LinearGradient::new(
            tiny_skia::Point::from_xy(cx - dx * half, cy - dy * half),
            tiny_skia::Point::from_xy(cx + dx * half, cy + dy * half),
            stops,
            tiny_skia::SpreadMode::Pad,
            Transform::identity(),
        );
        match (shader, tiny_skia::Rect::from_xywh(0.0, 0.0, w, h)) {
            (Some(shader), Some(rect)) => {
                let paint = tiny_skia::Paint { shader, anti_alias: false, ..tiny_skia::Paint::default() };
                frame.fill_rect(rect, &paint, Transform::identity(), None);
            }
            _ => fill_all(frame, self.colours[0]),
        }
        vignette(frame, 0.35);
    }
}

/// A motif in one colour over a plain background, moving at `speed`.
struct PatternShot {
    pattern: String,
    colour: Rgba,
    background: Rgba,
    speed: f32,
    /// CSS px to device px.
    d: f32,
}

impl PatternShot {
    fn new(pattern: &str, colour: Option<&str>, background: Option<&str>, speed: f64, c: &Ctx) -> Self {
        Self {
            pattern: pattern.to_owned(),
            colour: colour_or(colour, c.accent),
            background: colour_or(background, c.background),
            speed: speed as f32,
            d: c.d,
        }
    }

    fn paint_of(&self, alpha: f32) -> tiny_skia::Paint<'static> {
        let mut p = tiny_skia::Paint::default();
        p.set_color(skia(Rgba { a: alpha, ..self.colour }));
        p.anti_alias = true;
        p
    }
}

impl Shot for PatternShot {
    fn paint(&mut self, f: &FrameInfo, frame: &mut Pixmap) {
        fill_all(frame, self.background);
        let (w, h, d) = (frame.width() as f32, frame.height() as f32, self.d);
        let t = f.u as f32 * self.speed;
        let id = Transform::identity();
        let line = |width: f32| tiny_skia::Stroke { width: width * d, ..tiny_skia::Stroke::default() };
        match self.pattern.as_str() {
            "dots" => {
                // a lattice whose dots swell in a wave crossing the frame
                let step = 44.0 * d;
                let paint = self.paint_of(0.7);
                let (cols, rows) = ((w / step) as i32 + 2, (h / step) as i32 + 2);
                for j in 0..rows {
                    for i in 0..cols {
                        let (x, y) = (i as f32 * step + (j % 2) as f32 * step / 2.0, j as f32 * step);
                        let phase = (x + y) / (w + h) * std::f32::consts::TAU * 2.0 - t * 1.6;
                        let r = (2.0 + 2.2 * (0.5 + 0.5 * phase.sin())) * d;
                        if let Some(c) = tiny_skia::PathBuilder::from_circle(x, y, r) {
                            frame.fill_path(&c, &paint, tiny_skia::FillRule::Winding, id, None);
                        }
                    }
                }
            }
            "lines" => {
                // diagonal stripes sliding sideways
                let step = 46.0 * d;
                let shift = (t * 18.0 * d).rem_euclid(step);
                let mut pb = tiny_skia::PathBuilder::new();
                let mut x = -h - step + shift;
                while x < w + step {
                    pb.move_to(x, h);
                    pb.line_to(x + h, 0.0);
                    x += step;
                }
                if let Some(path) = pb.finish() {
                    frame.stroke_path(&path, &self.paint_of(0.32), &line(9.0), id, None);
                }
            }
            "waves" => {
                // horizontal swells, each a little behind the one above
                let rows = 9;
                let mut pb = tiny_skia::PathBuilder::new();
                for k in 0..rows {
                    let base = h * (k as f32 + 1.0) / (rows as f32 + 1.0);
                    let amp = 18.0 * d;
                    let mut x = 0.0;
                    pb.move_to(0.0, base + amp * (t * 1.2 + k as f32 * 0.6).sin());
                    while x <= w {
                        x += 8.0 * d;
                        let y = base + amp * (x / (180.0 * d) + t * 1.2 + k as f32 * 0.6).sin();
                        pb.line_to(x, y);
                    }
                }
                if let Some(path) = pb.finish() {
                    frame.stroke_path(&path, &self.paint_of(0.55), &line(2.0), id, None);
                }
            }
            "rings" => {
                // circles opening from the centre and fading at the edges
                let step = 64.0 * d;
                let grow = (t * 22.0 * d).rem_euclid(step);
                let (cx, cy) = (w / 2.0, h / 2.0);
                let far = cx.hypot(cy);
                let mut r = grow;
                while r < far {
                    if let Some(c) = tiny_skia::PathBuilder::from_circle(cx, cy, r.max(0.5)) {
                        let fade = 0.65 * (1.0 - r / far);
                        frame.stroke_path(&c, &self.paint_of(fade), &line(2.0), id, None);
                    }
                    r += step;
                }
            }
            _ => {
                // grid: a square lattice drifting diagonally
                let step = 64.0 * d;
                let shift = (t * 12.0 * d).rem_euclid(step);
                let mut pb = tiny_skia::PathBuilder::new();
                let mut x = shift - step;
                while x < w + step {
                    pb.move_to(x, 0.0);
                    pb.line_to(x, h);
                    x += step;
                }
                let mut y = shift - step;
                while y < h + step {
                    pb.move_to(0.0, y);
                    pb.line_to(w, y);
                    y += step;
                }
                if let Some(path) = pb.finish() {
                    frame.stroke_path(&path, &self.paint_of(0.35), &line(1.5), id, None);
                }
            }
        }
        vignette(frame, 0.45);
    }
}

// ── the layer ──

/// The ready-made shots of a video.
pub struct Visuals {
    shots: HashMap<String, Box<dyn Shot>>,
    portrait: bool,
}

/// Shots that carry the segment's headline themselves: the overlays leave it out.
pub fn own_headline(spec: &VisualSpec) -> bool {
    matches!(spec, VisualSpec::Title { .. } | VisualSpec::Quote { .. })
}

/// Whether the shot paints every pixel of the frame, whatever is behind it: no 3-D picture is
/// needed under it.
pub fn covers(spec: &VisualSpec) -> bool {
    matches!(
        spec,
        VisualSpec::Image { .. } | VisualSpec::Video { .. } | VisualSpec::Gradient { .. } | VisualSpec::Pattern { .. }
    )
}

impl Visuals {
    /// The shots of `timeline`'s segments; `media` gives the picture or clip of each image or
    /// video shot by segment id (a shot without one is left out, with a warning).
    pub fn new(
        spec: &OverlaySpec,
        lang: &str,
        timeline: &Timeline,
        media: &HashMap<String, Media>,
        warn: &mut dyn FnMut(&str),
    ) -> Self {
        let c = Ctx {
            w: spec.width,
            h: spec.height,
            d: spec.dpr,
            portrait: spec.portrait(),
            accent: spec.accent,
            background: spec.background,
            lang: lang.to_owned(),
        };
        let mut shots: HashMap<String, Box<dyn Shot>> = HashMap::new();
        for s in &timeline.segments {
            let Some(v) = &s.spec.visual else { continue };
            let shot: Box<dyn Shot> = match v {
                VisualSpec::Image { motion, focus, fit, dim, caption, credit, .. } => {
                    let Some(m) = media.get(&s.spec.id) else {
                        warn(&format!("segment « {} » : image non résolue, plan ignoré", s.spec.id));
                        continue;
                    };
                    Box::new(MediaShot::new(
                        m.clone(),
                        Play::Motion(motion.clone(), *focus),
                        fit,
                        *dim,
                        caption,
                        credit,
                        &c,
                    ))
                }
                VisualSpec::Video { looped, fit, dim, caption, credit, .. } => {
                    let Some(m) = media.get(&s.spec.id) else {
                        warn(&format!("segment « {} » : clip non résolu, plan ignoré", s.spec.id));
                        continue;
                    };
                    Box::new(MediaShot::new(m.clone(), Play::Clip { looped: *looped }, fit, *dim, caption, credit, &c))
                }
                VisualSpec::Title { text, sub } => Box::new(TitleShot::new(text, sub, &c)),
                VisualSpec::Quote { text, author } => Box::new(QuoteShot::new(text, author, &c)),
                VisualSpec::Stat { value, decimals, prefix, suffix, label } => {
                    Box::new(StatShot::new(*value, *decimals, prefix, suffix, label, &c))
                }
                VisualSpec::List { items, numbered } => Box::new(ListShot::new(items, *numbered, &c)),
                VisualSpec::Chart { kind, data, unit, title } if kind == "line" => {
                    Box::new(LineShot::new(data, unit, title, &c))
                }
                VisualSpec::Chart { data, unit, title, .. } => Box::new(BarShot::new(data, unit, title, &c)),
                VisualSpec::Dates { events } => Box::new(DatesShot::new(events, &c)),
                VisualSpec::Gradient { colors, angle, motion } => {
                    Box::new(GradientShot::new(colors.as_deref(), *angle, motion, &c))
                }
                VisualSpec::Pattern { pattern, color, background, speed } => {
                    Box::new(PatternShot::new(pattern, color.as_deref(), background.as_deref(), *speed, &c))
                }
            };
            shots.insert(s.spec.id.clone(), shot);
        }
        Self { shots, portrait: c.portrait }
    }

    /// Whether segment `id` has a shot.
    pub fn has(&self, id: &str) -> bool {
        self.shots.contains_key(id)
    }

    /// Paints the shot of segment `id` (if any) for `f` over `frame`; `credits_u` is the time
    /// since the credits started when they are showing (the vertical layout fades the shot out
    /// under them).
    pub fn paint(&mut self, id: &str, f: &FrameInfo, credits_u: Option<f64>, frame: &mut Pixmap) {
        let Some(shot) = self.shots.get_mut(id) else { return };
        let opacity: f32 = match credits_u {
            Some(u) if self.portrait => to_fixed(1.0 - smooth(0.0, 0.6, u), 3).parse().unwrap_or(0.0),
            _ => 1.0,
        };
        if opacity <= 0.0 {
            return;
        }
        if opacity >= 1.0 {
            shot.paint(f, frame);
            return;
        }
        let Some(mut layer) = Pixmap::new(frame.width(), frame.height()) else { return };
        shot.paint(f, &mut layer);
        let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
        frame.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
    }
}

/// What a frame at `t` shows: the segment whose shot is painted, its [`FrameInfo`], and the time
/// since the credits started while they show. Under the credits, the `credits_source` segment
/// goes on as if it lasted longer (the runtime's engine).
pub fn frame_at(timeline: &Timeline, t: f64, credits_source: Option<&str>) -> Option<(String, FrameInfo, Option<f64>)> {
    let segs = &timeline.segments;
    let seg = segs.iter().find(|s| t >= s.t0 && t < s.t1).or_else(|| segs.last())?;
    let credits = seg.spec.id == chronophone_core::capsule::CREDITS_ID;
    let source = if credits { credits_source.and_then(|id| segs.iter().find(|s| s.spec.id == id)) } else { None };
    // to the nanosecond: the same local time wherever the segment starts, without the last bits a
    // subtraction leaves
    let local = |x: f64| (x * 1e9).round() / 1e9;
    let mut u = local(t - seg.t0);
    let mut len = local(seg.t1 - seg.t0);
    let mut shown = seg;
    if let Some(src) = source {
        len = local(src.t1 - src.t0);
        u += len;
        shown = src;
    }
    let info = FrameInfo {
        u,
        len,
        voice_at: shown.voice.map_or(0.0, |v| local(v - shown.t0)),
        spoken: shown.voice.is_some(),
        dur: shown.dur,
    };
    Some((shown.spec.id.clone(), info, credits.then_some(t - seg.t0)))
}
