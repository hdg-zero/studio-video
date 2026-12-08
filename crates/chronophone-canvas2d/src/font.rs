//! Fonts: the CSS `font` shorthand, face matching (weight, `unicode-range`) and shaping.
//!
//! The faces are the capsules' `@font-face` rules (`@fontsource`, one file per subset), embedded in
//! declaration order. Like a browser, each character goes to the face declared last whose
//! `unicode-range` covers it and that has a glyph for it; the text is then cut into runs of one
//! face and word, each shaped with HarfBuzz (harfrust). Character map, metrics and outlines
//! come from skrifa (fontations, like harfrust).

use std::sync::OnceLock;

use harfrust::{Buffer, Feature, ShapeOptions, ShaperFont, Tag};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider as _;
use skrifa::{FontRef, GlyphId, MetadataProvider as _};

/// What receives glyph outlines ([`Line::outline`]), in the font's units, y up.
pub trait OutlineSink {
    /// Starts a contour.
    fn move_to(&mut self, x: f32, y: f32);
    /// A straight segment.
    fn line_to(&mut self, x: f32, y: f32);
    /// A quadratic curve.
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32);
    /// A cubic curve.
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32);
    /// Closes the contour.
    fn close(&mut self);
}

/// The vertical metrics a face declares, in font units, as browsers read them: OS/2 typographic
/// values when `USE_TYPO_METRICS` is set, else `hhea`, else OS/2 (ttf-parser's rules).
#[derive(Debug, Clone, Copy)]
struct Metrics {
    units_per_em: u16,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    typo_ascender: Option<i16>,
    typo_descender: Option<i16>,
}

impl Metrics {
    fn read(font: &FontRef<'_>) -> Option<Self> {
        let units_per_em = font.head().ok()?.units_per_em();
        let hhea = font.hhea().ok()?;
        let os2 = font.os2().ok();
        let (h_asc, h_desc, h_gap) = (hhea.ascender().to_i16(), hhea.descender().to_i16(), hhea.line_gap().to_i16());
        let typo = os2.as_ref().map(|o| (o.s_typo_ascender(), o.s_typo_descender(), o.s_typo_line_gap()));
        let win = os2.as_ref().map(|o| (o.us_win_ascent() as i16, -(o.us_win_descent() as i16)));
        // fsSelection bit 7
        let use_typo = os2.as_ref().is_some_and(|o| o.fs_selection().bits() & (1 << 7) != 0);
        let (ascender, descender, line_gap) = match typo {
            Some(t) if use_typo => t,
            _ => {
                let pick = |h: i16, t: Option<i16>, w: Option<i16>| match (h, t, w) {
                    (0, Some(0), Some(w)) => w,
                    (0, Some(t), _) => t,
                    (h, ..) => h,
                };
                let gap = match typo {
                    Some((ta, td, tg)) if h_asc == 0 || h_desc == 0 => {
                        if ta != 0 || td != 0 {
                            tg
                        } else {
                            0
                        }
                    }
                    _ => h_gap,
                };
                (
                    pick(h_asc, typo.map(|t| t.0), win.map(|w| w.0)),
                    pick(h_desc, typo.map(|t| t.1), win.map(|w| w.1)),
                    gap,
                )
            }
        };
        Some(Self {
            units_per_em,
            ascender,
            descender,
            line_gap,
            typo_ascender: typo.map(|t| t.0),
            typo_descender: typo.map(|t| t.1),
        })
    }
}

pub(crate) struct EmbeddedFace {
    family: &'static str,
    weight: u16,
    unicode_range: &'static str,
    data: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/faces.rs"));

/// A parsed `@font-face` rule.
pub struct FontFace {
    /// `font-family`.
    pub family: &'static str,
    /// `font-weight`.
    pub weight: u16,
    ranges: Vec<(u32, u32)>,
    face: FontRef<'static>,
    metrics: Metrics,
    shaper: harfrust::Font,
}

impl FontFace {
    fn covers(&self, c: char) -> bool {
        let c = u32::from(c);
        self.ranges.iter().any(|&(a, b)| (a..=b).contains(&c))
            && self.face.charmap().map(c).is_some_and(|g| g != GlyphId::NOTDEF)
    }
}

fn parse_ranges(s: &str) -> Vec<(u32, u32)> {
    s.split(',')
        .filter_map(|r| {
            let r = r.trim().strip_prefix("U+")?;
            let (a, b) = r.split_once('-').unwrap_or((r, r));
            Some((u32::from_str_radix(a, 16).ok()?, u32::from_str_radix(b, 16).ok()?))
        })
        .collect()
}

/// The embedded faces, in declaration order.
pub fn faces() -> &'static [FontFace] {
    static CELL: OnceLock<Vec<FontFace>> = OnceLock::new();
    CELL.get_or_init(|| {
        FACES
            .iter()
            .map(|f| {
                let face = FontRef::new(f.data).expect("une police embarquée valide");
                FontFace {
                    family: f.family,
                    weight: f.weight,
                    ranges: parse_ranges(f.unicode_range),
                    metrics: Metrics::read(&face).expect("une police embarquée avec head et hhea"),
                    face,
                    shaper: harfrust::Font::new(f.data, 0).expect("une police embarquée valide"),
                }
            })
            .collect()
    })
}

/// The family used when none of the requested families is embedded (`sans-serif`, `monospace`…).
const FALLBACK_FAMILY: &str = "Space Grotesk";

/// A parsed CSS `font` shorthand.
#[derive(Debug, Clone, PartialEq)]
pub struct FontSpec {
    /// `font-weight` (100–900).
    pub weight: u16,
    /// `font-size` in CSS pixels.
    pub size: f32,
    /// `font-family` list, unquoted.
    pub families: Vec<String>,
}

impl FontSpec {
    /// Parses `[style] [variant] [weight] size[/line-height] family[, family…]`; `None` when
    /// invalid (the canvas then keeps its previous font).
    pub fn parse(css: &str) -> Option<Self> {
        let css = css.trim();
        let mut weight = 400;
        let mut rest = css;
        loop {
            let (token, tail) = rest.split_once(char::is_whitespace)?;
            if let Some(size) = parse_size(token) {
                let families = tail
                    .split(',')
                    .map(|f| f.trim().trim_matches(|c| c == '"' || c == '\'').to_owned())
                    .filter(|f| !f.is_empty())
                    .collect::<Vec<_>>();
                return (!families.is_empty()).then_some(Self { weight, size, families });
            }
            match token.to_ascii_lowercase().as_str() {
                "normal" | "italic" | "oblique" | "small-caps" => {}
                "bold" | "bolder" => weight = 700,
                "lighter" => weight = 300,
                t => weight = t.parse::<u16>().ok().filter(|w| (1..=1000).contains(w))?,
            }
            rest = tail.trim_start();
        }
    }
}

fn parse_size(token: &str) -> Option<f32> {
    let size = token.split('/').next()?;
    let (n, unit) = size.find(|c: char| c.is_ascii_alphabetic()).map(|i| size.split_at(i))?;
    let v = n.parse::<f32>().ok()?;
    match unit {
        "px" => Some(v),
        "pt" => Some(v * 4.0 / 3.0),
        _ => None,
    }
}

/// The family that draws what the requested one has no glyph for (Greek, Cyrillic, arrows,
/// mathematical signs…), as a browser falls back on a system font: embedded, so the pictures do
/// not depend on the fonts of the machine.
const SYMBOL_FAMILY: &str = "Inter";

/// The weight of `family` CSS Fonts 4 matching picks for `w`.
fn match_weight(all: &[FontFace], family: &str, w: u16) -> Option<u16> {
    let mut weights: Vec<u16> =
        all.iter().filter(|f| f.family.eq_ignore_ascii_case(family)).map(|f| f.weight).collect();
    weights.sort_unstable();
    weights.dedup();
    let heavier = |from: u16| weights.iter().copied().find(|&x| x >= from);
    let lighter = |from: u16| weights.iter().rev().copied().find(|&x| x <= from);
    if (400..=500).contains(&w) {
        weights.iter().copied().find(|&x| x >= w && x <= 500).or_else(|| lighter(w)).or_else(|| heavier(w))
    } else if w < 400 {
        lighter(w).or_else(|| heavier(w))
    } else {
        heavier(w).or_else(|| lighter(w))
    }
}

/// The faces of one family and weight (CSS Fonts 4 weight matching), in declaration order,
/// after those of the symbol family (consulted only for characters the family lacks).
pub fn select(spec: &FontSpec) -> Vec<&'static FontFace> {
    let all = faces();
    let family = spec
        .families
        .iter()
        .find(|f| all.iter().any(|face| face.family.eq_ignore_ascii_case(f) && face.family != SYMBOL_FAMILY))
        .map_or(FALLBACK_FAMILY, String::as_str);
    let mut out = Vec::new();
    for name in [SYMBOL_FAMILY, family] {
        let chosen = match_weight(all, name, spec.weight);
        out.extend(all.iter().filter(|f| f.family.eq_ignore_ascii_case(name) && Some(f.weight) == chosen));
    }
    out
}

/// A glyph placed on the line, in CSS pixels from the pen's start (y down).
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub(crate) face: usize,
    pub(crate) id: GlyphId,
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// Pen position before the glyph.
    pen: f32,
    /// Advance, spacing included.
    advance: f32,
    /// Byte offset in the text of the cluster the glyph belongs to.
    cluster: usize,
}

/// A shaped line of text.
#[derive(Clone)]
pub struct Line {
    /// Placed glyphs.
    pub glyphs: Vec<Glyph>,
    /// Advance width (`measureText().width`).
    pub width: f32,
    /// Em-box ascent and descent normalised to the font size (`top`, `middle`, `bottom`).
    pub em_ascent: f32,
    /// See `em_ascent`.
    pub em_descent: f32,
    /// Font ascent and descent (`hanging`, `ideographic`).
    pub ascent: f32,
    /// See `ascent`.
    pub descent: f32,
    /// Font line gap (hhea), rounded like Blink: `line-height: normal` is ascent + descent + gap.
    pub line_gap: f32,
    /// Synthetic oblique: horizontal shift per unit of height above the baseline (Skia's fake
    /// italic is 1/4, for `font-style: italic` without an italic face); 0 for upright.
    pub oblique: f32,
    size: f32,
    faces: Vec<&'static FontFace>,
}

/// Shapes `text` with the font `spec`.
pub fn shape(spec: &FontSpec, text: &str) -> Line {
    shape_spaced(spec, text, 0.0, 0.0)
}

/// [`shape`] with CSS `letter-spacing` (added after every character, the last one included;
/// optional ligatures off, as in Blink) and `word-spacing` (added to every space), in pixels.
pub fn shape_spaced(spec: &FontSpec, text: &str, letter_spacing: f32, word_spacing: f32) -> Line {
    shape_with(spec, text, letter_spacing, word_spacing, true, false)
}

/// [`shape_spaced`] of a whole text item, as Blink's inline layout shapes it (kerning across
/// spaces), instead of word by word as the canvas does; [`Line::slice`] cuts it into lines.
/// `tabular` turns on tabular figures (`font-variant-numeric: tabular-nums`).
pub fn shape_item(spec: &FontSpec, text: &str, letter_spacing: f32, word_spacing: f32, tabular: bool) -> Line {
    shape_with(spec, text, letter_spacing, word_spacing, false, tabular)
}

fn shape_with(
    spec: &FontSpec,
    text: &str,
    letter_spacing: f32,
    word_spacing: f32,
    by_word: bool,
    tabular: bool,
) -> Line {
    let faces = select(spec);
    let pick = |c: char| faces.iter().rposition(|f| f.covers(c)).unwrap_or(faces.len() - 1);
    // the primary font (the metrics): the face that renders a space
    let primary = &faces[pick(' ')].metrics;
    let size = spec.size;
    let upem = f32::from(primary.units_per_em);
    let (asc, desc) = (f32::from(primary.ascender), -f32::from(primary.descender));
    let (typo_asc, typo_desc) = match (primary.typo_ascender, primary.typo_descender) {
        (Some(a), Some(d)) => (f32::from(a), -f32::from(d)),
        _ => (asc, desc),
    };
    // Blink: NormalizedTypoAscentAndDescent, in LayoutUnits (1/64 px)
    let em_ascent = (size * typo_asc / (typo_asc + typo_desc) * 64.0).round() / 64.0;
    let em_descent = size - em_ascent;
    // Blink rounds the ascent and descent of a SimpleFontData on Linux
    let ascent = (asc * size / upem).round();
    let descent = (desc * size / upem).round();
    let line_gap = (f32::from(primary.line_gap) * size / upem).round();

    let mut glyphs = Vec::new();
    let mut pen = 0.0f32;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let face = pick(chars[i].1);
        let mut j = i + 1;
        // Blink shapes word by word (CachingWordShaper), a space being a word of its own: no
        // kerning across spaces. Combining marks follow their base's face when it has them.
        if !by_word || chars[i].1 != ' ' {
            while j < chars.len()
                && (!by_word || chars[j].1 != ' ')
                && (pick(chars[j].1) == face || (is_mark(chars[j].1) && faces[face].covers(chars[j].1)))
            {
                j += 1;
            }
        }
        let start = chars[i].0;
        let end = chars.get(j).map_or(text.len(), |c| c.0);
        let mut buffer = Buffer::new();
        buffer.push_str(&text[start..end]);
        buffer.guess_segment_properties();
        let scale = size / f32::from(faces[face].metrics.units_per_em);
        let mut features = if letter_spacing == 0.0 { Vec::new() } else { no_ligatures() };
        if tabular {
            features.push(Feature::new(Tag::new(b"tnum"), 1, ..));
        }
        // shaped in font units (no scale set), as rustybuzz did
        let shaper = ShaperFont::new(&faces[face].shaper);
        harfrust::shape(&shaper, &mut buffer, ShapeOptions::new().features(&features))
            .expect("un texte segmenté (direction devinée) se met en forme");
        let out = buffer;
        let infos = out.glyph_infos();
        for (k, (info, pos)) in infos.iter().zip(out.glyph_positions()).enumerate() {
            let before = pen;
            let mut id = info.glyph_id as u16;
            let mut advance = pos.x_advance as f32 * scale;
            // a narrow space none of the faces has (U+202F, the French thousands separator):
            // Chromium takes it from a system font; drawn as nothing, as wide as there
            if id == 0 && text[start + info.cluster as usize..].starts_with(NARROW_SPACES) {
                id = NO_GLYPH;
                advance = NARROW_SPACE_EM * size;
            }
            pen += advance;
            // spacing after the last glyph of each cluster (one per character without ligatures)
            if infos.get(k + 1).is_none_or(|n| n.cluster != info.cluster) {
                let next = infos.get(k + 1).map_or(end - start, |n| n.cluster as usize);
                let cluster =
                    text[start..end].get(info.cluster as usize..next.max(info.cluster as usize)).unwrap_or(" ");
                pen += letter_spacing * cluster.chars().count().max(1) as f32;
                if cluster.starts_with(' ') {
                    pen += word_spacing;
                }
            }
            glyphs.push(Glyph {
                face,
                id: GlyphId::new(u32::from(id)),
                x: before + pos.x_offset as f32 * scale,
                y: -(pos.y_offset as f32) * scale,
                pen: before,
                advance: pen - before,
                cluster: start + info.cluster as usize,
            });
        }
        i = j;
    }
    Line { glyphs, width: pen, em_ascent, em_descent, ascent, descent, line_gap, oblique: 0.0, size, faces }
}

/// Narrow spaces missing from the embedded faces.
const NARROW_SPACES: [char; 3] = ['\u{202f}', '\u{2009}', '\u{200a}'];
/// Their width, in em: what Chromium gave U+202F with the system fallback of the reference
/// renders (19.0625 px at 150 px).
const NARROW_SPACE_EM: f32 = 19.0625 / 150.0;
/// A glyph id no face has: drawn as nothing.
const NO_GLYPH: u16 = u16::MAX;

fn no_ligatures() -> Vec<Feature> {
    [b"liga", b"clig", b"dlig", b"hlig", b"calt"].iter().map(|t| Feature::new(Tag::new(t), 0, ..)).collect()
}

fn is_mark(c: char) -> bool {
    matches!(u32::from(c), 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

impl Line {
    /// The glyphs of the characters in `range` (byte offsets of the shaped text), the pen
    /// starting at the first of them.
    #[must_use]
    pub fn slice(&self, range: std::ops::Range<usize>) -> Line {
        let glyphs: Vec<Glyph> = self.glyphs.iter().filter(|g| range.contains(&g.cluster)).copied().collect();
        let origin = glyphs.iter().map(|g| g.pen).fold(f32::INFINITY, f32::min);
        let origin = if origin.is_finite() { origin } else { 0.0 };
        let width = glyphs.iter().map(|g| g.advance).sum();
        let glyphs = glyphs.into_iter().map(|g| Glyph { x: g.x - origin, pen: g.pen - origin, ..g }).collect();
        Line { glyphs, width, faces: self.faces.clone(), ..*self }
    }

    /// Calls `sink` with each glyph's outline in CSS pixels (y down); `origin` maps a glyph's
    /// position relative to the pen's start on the baseline to where its origin goes.
    pub fn outline(&self, origin: impl Fn(f32, f32) -> (f32, f32), sink: &mut impl OutlineSink) {
        let settings = || DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        for g in &self.glyphs {
            let face = &self.faces[g.face];
            let scale = self.size / f32::from(face.metrics.units_per_em);
            let (dx, dy) = origin(g.x, g.y);
            let mut t = Transformed { inner: sink, scale, dx, dy, oblique: self.oblique };
            // a glyph without outline (space, missing glyph) draws nothing
            if let Some(outline) = face.face.outline_glyphs().get(g.id) {
                let _ = outline.draw(settings(), &mut t);
            }
        }
    }
}

struct Transformed<'a, S> {
    inner: &'a mut S,
    scale: f32,
    dx: f32,
    dy: f32,
    oblique: f32,
}

impl<S: OutlineSink> Transformed<'_, S> {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.dx + (x + self.oblique * y) * self.scale, self.dy - y * self.scale)
    }
}

impl<S: OutlineSink> OutlinePen for Transformed<'_, S> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.inner.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.inner.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.p(x1, y1);
        let (x, y) = self.p(x, y);
        self.inner.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.p(x1, y1);
        let (x2, y2) = self.p(x2, y2);
        let (x, y) = self.p(x, y);
        self.inner.curve_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_font_shorthands() {
        let f = FontSpec::parse("600 64px \"Space Grotesk\"").unwrap();
        assert_eq!((f.weight, f.size, f.families[0].as_str()), (600, 64.0, "Space Grotesk"));
        let f = FontSpec::parse("bold 12pt 'JetBrains Mono', monospace").unwrap();
        assert_eq!((f.weight, f.size, f.families.len()), (700, 16.0, 2));
        assert_eq!(FontSpec::parse("10px sans-serif").unwrap().weight, 400);
        assert_eq!(FontSpec::parse("64px"), None);
    }

    #[test]
    fn matches_weights_like_css() {
        let w = |css: &str| select(&FontSpec::parse(css).unwrap()).last().unwrap().weight;
        assert_eq!(w("200 10px \"Space Grotesk\""), 300);
        assert_eq!(w("450 10px \"Space Grotesk\""), 500);
        assert_eq!(w("900 10px \"Space Grotesk\""), 700);
        assert_eq!(w("700 10px \"JetBrains Mono\""), 600);
        assert_eq!(w("300 10px \"JetBrains Mono\""), 400);
        assert_eq!(select(&FontSpec::parse("10px sans-serif").unwrap()).last().unwrap().family, "Space Grotesk");
    }

    #[test]
    fn falls_back_on_the_symbol_family() {
        let faces = select(&FontSpec::parse("700 20px \"Space Grotesk\"").unwrap());
        let face = |c: char| faces.iter().rposition(|f| f.covers(c)).map(|i| (faces[i].family, faces[i].weight));
        assert_eq!(face('γ'), Some(("Inter", 700)));
        assert_eq!(face('→'), Some(("Inter", 700)));
        assert_eq!(face('a'), Some(("Space Grotesk", 700)));
        assert_eq!(face('\u{202f}'), None, "narrow spaces keep Chromium's measured width");
    }

    #[test]
    fn picks_the_last_declared_face_per_character() {
        let spec = FontSpec::parse("400 20px \"Space Grotesk\"").unwrap();
        let faces = select(&spec);
        let latin = faces.iter().rposition(|f| f.covers('e')).unwrap();
        assert_eq!(faces.iter().rposition(|f| f.covers('é')).unwrap(), latin, "é is in the latin subset");
        let ext = faces.iter().rposition(|f| f.covers('ő')).unwrap();
        assert_ne!(ext, latin, "ő comes from latin-ext");
        let line = shape(&spec, "Vidéo ő");
        assert!(line.width > 50.0 && line.width < 90.0, "{}", line.width);
        assert_eq!(line.glyphs.len(), 7);
    }
}
