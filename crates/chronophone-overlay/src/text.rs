//! Inline layout of the overlays' texts, as Blink lays out a block of inline text: runs of styled
//! text broken into lines at spaces, `line-height` as a factor or `normal`, `text-align`.
//!
//! Only what the overlay templates use is supported: one direction (left to right), breaks at
//! spaces (a no-break space never breaks), `letter-spacing`, `word-spacing`, `text-transform:
//! uppercase`. Lengths are CSS pixels.

use std::ops::Range;

use chronophone_canvas2d::css::Rgba;
use chronophone_canvas2d::font::{self, FontSpec, Line};

/// The font and colour of a run of text.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// `font-family` (an embedded face: `Space Grotesk` or `JetBrains Mono`).
    pub family: &'static str,
    /// `font-weight`.
    pub weight: u16,
    /// `font-size` (px).
    pub size: f32,
    /// `color`.
    pub color: Rgba,
    /// `letter-spacing` (px).
    pub letter_spacing: f32,
    /// `word-spacing` (px).
    pub word_spacing: f32,
    /// `text-transform: uppercase`.
    pub uppercase: bool,
    /// `font-variant-numeric: tabular-nums`.
    pub tabular: bool,
    /// `font-style: italic`: the embedded faces are upright, so slanted as Skia fakes it.
    pub italic: bool,
}

impl TextStyle {
    fn spec(&self) -> FontSpec {
        FontSpec::parse(&format!("{} {}px \"{}\"", self.weight, self.size, self.family)).expect("a valid font")
    }

    /// The shaped `text` in this style.
    pub fn shape(&self, text: &str) -> Line {
        let text = if self.uppercase { text.to_uppercase() } else { text.to_owned() };
        self.slant(font::shape_spaced(&self.spec(), &text, self.letter_spacing, self.word_spacing))
    }

    fn slant(&self, mut line: Line) -> Line {
        line.oblique = if self.italic { 0.25 } else { 0.0 };
        line
    }

    /// The shaped `text` (already transformed) as one inline item, for [`Line::slice`].
    pub fn shape_item(&self, text: &str) -> Line {
        self.slant(font::shape_item(&self.spec(), text, self.letter_spacing, self.word_spacing, self.tabular))
    }

    /// Rounded ascent, descent and line gap of the primary font.
    pub fn metrics(&self) -> (f32, f32, f32) {
        let l = font::shape(&self.spec(), " ");
        (l.ascent, l.descent, l.line_gap)
    }
}

/// `line-height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    /// `normal`: the font's ascent + descent + line gap.
    Normal,
    /// A factor of the font size.
    Factor(f32),
}

/// `text-align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// `left` (`start`).
    Left,
    /// `center`.
    Center,
    /// `right`.
    Right,
}

/// A run of text in one style; `index` names the run (a subtitle's word, a `<small>`…).
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Text.
    pub text: String,
    /// Style.
    pub style: TextStyle,
    /// Caller's tag, carried to the fragments.
    pub index: usize,
}

/// A piece of a line in one style: a word, or the spaces after it.
#[derive(Clone)]
pub struct Fragment {
    /// Left edge, from the paragraph's left (px).
    pub x: f32,
    /// Advance width (px).
    pub width: f32,
    /// Shaped glyphs (pen at `x`, on the line's baseline).
    pub line: Line,
    /// Style.
    pub style: TextStyle,
    /// Tag of the run it comes from.
    pub index: usize,
    /// Spaces only (not painted, but part of the width when inside the line).
    pub space: bool,
}

/// A line of the paragraph.
#[derive(Clone)]
pub struct LineBox {
    /// Top of the line box, from the paragraph's top (px).
    pub top: f32,
    /// Height of the line box.
    pub height: f32,
    /// Baseline, from the paragraph's top.
    pub baseline: f32,
    /// Left of the line's content (padding included), from the paragraph's left (after alignment);
    /// fragments are placed from it.
    pub left: f32,
    /// Width without the trailing spaces, padding included.
    pub width: f32,
    /// Fragments, in order.
    pub fragments: Vec<Fragment>,
}

/// A laid-out paragraph.
#[derive(Clone)]
pub struct Paragraph {
    /// Lines, top to bottom.
    pub lines: Vec<LineBox>,
    /// Total height.
    pub height: f32,
    /// Widest line (max-content width when nothing wrapped).
    pub width: f32,
}

/// Blink's `LayoutUnit`: 1/64 px.
pub fn layout_unit(x: f32) -> f32 {
    (x * 64.0).floor() / 64.0
}

/// Ascent and descent of an inline box of `style` in a line of `line_height` (with half-leading).
pub fn box_extent(style: &TextStyle, line_height: LineHeight) -> (f32, f32) {
    let (ascent, descent, gap) = style.metrics();
    let height = match line_height {
        LineHeight::Normal => ascent + descent + gap,
        LineHeight::Factor(k) => layout_unit(k * style.size),
    };
    let leading = height - (ascent + descent);
    // Blink (CalculateLeadingSpace) gives the ascent side half the leading floored to a pixel
    let above = (layout_unit(leading) / 2.0).floor();
    (ascent + above, height - ascent - above)
}

struct Word {
    /// A forced break (`<br>`) comes before this word.
    break_before: bool,
    pieces: Vec<(Range<usize>, usize)>,
    space_after: Vec<(Range<usize>, usize)>,
}

/// Splits the runs' `texts` into words (no break inside) and the spaces after them, as byte
/// ranges of each run.
fn words(texts: &[String]) -> Vec<Word> {
    let mut out: Vec<Word> = vec![Word { break_before: false, pieces: Vec::new(), space_after: Vec::new() }];
    for (r, text) in texts.iter().enumerate() {
        if text == "\n" {
            out.push(Word { break_before: true, pieces: Vec::new(), space_after: Vec::new() });
            continue;
        }
        let mut from = 0;
        let mut in_space = false;
        let flush = |out: &mut Vec<Word>, range: Range<usize>, space: bool| {
            if range.is_empty() {
                return;
            }
            let last = out.last_mut().expect("never empty");
            if space {
                last.space_after.push((range, r));
            } else {
                if !last.space_after.is_empty() {
                    out.push(Word { break_before: false, pieces: Vec::new(), space_after: Vec::new() });
                }
                out.last_mut().expect("never empty").pieces.push((range, r));
            }
        };
        for (i, c) in text.char_indices() {
            let space = c == ' ';
            if space != in_space {
                flush(&mut out, from..i, in_space);
                from = i;
                in_space = space;
            }
        }
        flush(&mut out, from..text.len(), in_space);
    }
    out.retain(|w| w.break_before || !w.pieces.is_empty() || !w.space_after.is_empty());
    out
}

/// `LayoutUnit::FromFloatCeil`.
fn ceil_unit(x: f32) -> f32 {
    (x * 64.0).ceil() / 64.0
}

/// Places the fragments of a line as Blink places its items: each item (a run's consecutive
/// fragments) starts at a LayoutUnit and is as wide as its shaped width rounded up to one, the
/// glyphs inside keeping their exact advances. Returns the line's width without trailing spaces.
fn snap_items(fragments: &mut [Fragment]) -> f32 {
    let mut x = 0.0f32;
    let mut width = 0.0f32;
    let mut i = 0;
    while i < fragments.len() {
        let index = fragments[i].index;
        let mut j = i;
        while j < fragments.len() && fragments[j].index == index {
            j += 1;
        }
        let start = fragments[i].x;
        let mut end = 0.0f32;
        let mut solid_end = None;
        for f in &mut fragments[i..j] {
            f.x = x + (f.x - start);
            end = end.max(f.x + f.width - x);
            if !f.space {
                solid_end = Some(f.x + f.width - x);
            }
        }
        if let Some(e) = solid_end {
            width = x + ceil_unit(e);
        }
        x += ceil_unit(end);
        i = j;
    }
    width
}

/// How a paragraph is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow {
    /// `line-height`.
    pub line_height: LineHeight,
    /// Width of the content box (px).
    pub max_width: f32,
    /// `text-align`.
    pub align: Align,
    /// Horizontal padding of an inline box around the text, repeated on every line
    /// (`box-decoration-break: clone`).
    pub pad: f32,
}

/// Lays out `runs` in lines of `flow.max_width` at most; `strut` is the block's own style (its
/// line height is the minimum of every line). A run whose text is `"\n"` is a forced break.
pub fn layout(runs: &[Run], strut: &TextStyle, flow: Flow) -> Paragraph {
    let Flow { line_height, max_width, align, pad } = flow;
    // Blink's line breaker counts the inline box's end padding only with its last word: the other
    // words fit when they leave room for the start padding alone (the line may then overflow by
    // up to `pad`). A last word that overflows only because of the end padding goes to the next
    // line, and the line it leaves is aligned as if it were `pad` wider (measured).
    let room = max_width - pad;
    let last_room = max_width - 2.0 * pad;
    let mut widened: Vec<usize> = Vec::new();
    // each run is shaped whole (kerning across spaces), then cut at the breaks
    let texts: Vec<String> =
        runs.iter().map(|r| if r.style.uppercase { r.text.to_uppercase() } else { r.text.clone() }).collect();
    let items: Vec<Line> = runs.iter().zip(&texts).map(|(r, t)| r.style.shape_item(t)).collect();
    let shaped = |range: &Range<usize>, r: usize| {
        let line = items[r].slice(range.clone());
        (line.width, line)
    };
    let mut lines: Vec<Vec<Fragment>> = vec![Vec::new()];
    let mut x = 0.0f32;
    let mut pending_spaces: Vec<Fragment> = Vec::new();
    let all_words = words(&texts);
    let count = all_words.len();
    for (n, word) in all_words.into_iter().enumerate() {
        let pieces: Vec<Fragment> = word
            .pieces
            .iter()
            .map(|(t, r)| {
                let (width, line) = shaped(t, *r);
                Fragment { x: 0.0, width, line, style: runs[*r].style.clone(), index: runs[*r].index, space: false }
            })
            .collect();
        let word_width: f32 = pieces.iter().map(|p| p.width).sum();
        let spaces_width: f32 = pending_spaces.iter().map(|p| p.width).sum();
        if word.break_before {
            lines.push(Vec::new());
            x = 0.0;
            pending_spaces.clear();
        }
        let current = lines.last_mut().expect("never empty");
        let end = x + spaces_width + word_width;
        let last = n + 1 == count;
        if !current.is_empty() && end > if last { last_room } else { room } + 1.0 / 128.0 {
            if last && end <= room + 1.0 / 128.0 {
                widened.push(lines.len() - 1);
            }
            lines.push(Vec::new());
            x = 0.0;
            pending_spaces.clear();
        }
        let current = lines.last_mut().expect("never empty");
        for mut s in pending_spaces.drain(..) {
            s.x = x;
            x += s.width;
            current.push(s);
        }
        for mut p in pieces {
            p.x = x;
            x += p.width;
            current.push(p);
        }
        for (t, r) in &word.space_after {
            let (width, line) = shaped(t, *r);
            pending_spaces.push(Fragment {
                x: 0.0,
                width,
                line,
                style: runs[*r].style.clone(),
                index: runs[*r].index,
                space: true,
            });
        }
    }
    let (strut_above, strut_below) = box_extent(strut, line_height);
    let mut out = Vec::new();
    let mut top = 0.0f32;
    let mut widest = 0.0f32;
    for (i, mut fragments) in lines.into_iter().enumerate() {
        let width = snap_items(&mut fragments) + 2.0 * pad;
        let aligned = if widened.contains(&i) { width + pad } else { width };
        let mut above = strut_above;
        let mut below = strut_below;
        for f in fragments.iter().filter(|f| !f.space) {
            let (a, b) = box_extent(&f.style, line_height);
            above = above.max(a);
            below = below.max(b);
        }
        widest = widest.max(width);
        let left = match align {
            Align::Left => 0.0,
            // an overflowing line starts at the start edge
            Align::Center => layout_unit((max_width - aligned) / 2.0).max(0.0),
            Align::Right => (max_width - aligned).max(0.0),
        };
        let height = above + below;
        for f in &mut fragments {
            f.x += pad;
        }
        out.push(LineBox { top, height, baseline: top + above, left, width, fragments });
        top += height;
    }
    Paragraph { lines: out, height: top, width: widest }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(size: f32) -> TextStyle {
        TextStyle {
            family: "Space Grotesk",
            weight: 400,
            size,
            color: Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
            letter_spacing: 0.0,
            word_spacing: 0.0,
            uppercase: false,
            tabular: false,
            italic: false,
        }
    }

    fn flow(max_width: f32) -> Flow {
        Flow { line_height: LineHeight::Factor(1.5), max_width, align: Align::Left, pad: 0.0 }
    }

    #[test]
    fn wraps_at_spaces() {
        let s = style(20.0);
        let runs = [Run { text: "un deux trois quatre cinq six sept".into(), style: s.clone(), index: 0 }];
        let one = layout(&runs, &s, flow(10_000.0));
        assert_eq!(one.lines.len(), 1);
        let two = layout(&runs, &s, flow(one.width * 0.6));
        assert_eq!(two.lines.len(), 2);
        assert!((two.height - 60.0).abs() < 0.01, "{}", two.height);
        assert!(two.lines.iter().all(|l| l.width <= one.width * 0.6));
    }

    #[test]
    fn breaks_where_forced() {
        let s = style(20.0);
        let run = |t: &str| Run { text: t.into(), style: s.clone(), index: 0 };
        let p = layout(&[run("un"), run("\n"), run("deux")], &s, flow(10_000.0));
        assert_eq!(p.lines.len(), 2);
        assert!(p.lines[1].fragments.iter().any(|f| !f.space));
    }

    #[test]
    fn letter_spacing_widens_every_character() {
        let s = style(20.0);
        let spaced = TextStyle { letter_spacing: 2.0, ..s.clone() };
        assert!((spaced.shape("abc").width - s.shape("abc").width - 6.0).abs() < 0.01);
    }

    /// Measured in Chromium: a 25 px subtitle in a 980 px box, its span padded by 10 px.
    #[test]
    fn the_end_padding_counts_only_with_the_last_word() {
        let s = style(25.0);
        let flow = Flow { line_height: LineHeight::Factor(1.3), max_width: 980.0, align: Align::Center, pad: 10.0 };
        let lay = |t: &str| layout(&[Run { text: t.into(), style: s.clone(), index: 0 }], &s, flow);
        // « n'en » would fit but for the end padding: next line, and line 1 centred 10 px wider
        let p = lay("Un vaisseau spatial de cent mètres filant à quatre-vingt-dix pour cent de c n'en");
        assert_eq!(p.lines.len(), 2);
        assert!((p.lines[0].left - 23.234_375).abs() < 0.02, "{}", p.lines[0].left);
        // not the last word: it stays, the line overflows and starts at the left edge
        let p = lay("Un vaisseau spatial de cent mètres filant à quatre-vingt-dix pour cent de c n'en mesure");
        assert_eq!(p.lines.len(), 2);
        assert_eq!(p.lines[0].left, 0.0);
        assert!((p.lines[0].width - 980.11).abs() < 0.02, "{}", p.lines[0].width);
    }
}
