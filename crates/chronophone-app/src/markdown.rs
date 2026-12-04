//! Minimal Markdown for the assistant's answers (`markdown.rs` of the web UI): paragraphs,
//! lists, headings, bold, italic, inline code, drawn as egui text.

use crate::theme;
use eframe::egui;

/// An inline piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Plain text.
    Text(String),
    /// `**bold**`.
    Strong(String),
    /// `` `code` ``.
    Code(String),
    /// `*italic*`.
    Em(String),
}

/// A block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Lines of a paragraph.
    Paragraph(Vec<Vec<Inline>>),
    /// List items.
    List {
        /// Numbered.
        ordered: bool,
        /// Items.
        items: Vec<Vec<Inline>>,
    },
    /// `# …` alone.
    Heading(Vec<Inline>),
}

/// Text up to (not including) the first `stop` after `from`, non-empty and free of `stop`.
fn until(s: &str, from: usize, stop: char) -> Option<&str> {
    let end = s[from..].find(stop)?;
    (end > 0).then(|| &s[from..from + end])
}

/// The match starting at `i`: `(piece, length)`, alternatives in the TypeScript regex's order.
fn match_at(s: &str, i: usize) -> Option<(Inline, usize)> {
    let rest = &s[i..];
    if rest.starts_with("**")
        && let Some(inner) = until(s, i + 2, '*')
        && s[i + 2 + inner.len()..].starts_with("**")
    {
        return Some((Inline::Strong(inner.to_owned()), inner.len() + 4));
    }
    if rest.starts_with('`')
        && let Some(inner) = until(s, i + 1, '`')
    {
        return Some((Inline::Code(inner.to_owned()), inner.len() + 2));
    }
    if rest.starts_with('*')
        && let Some(first) = rest[1..].chars().next()
        && first != '*'
        && !first.is_whitespace()
        && let Some(inner) = until(s, i + 1, '*')
    {
        return Some((Inline::Em(inner.to_owned()), inner.len() + 2));
    }
    None
}

/// Bold, inline code and italic of one line.
pub fn inline(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let (mut last, mut i) = (0, 0);
    while i < text.len() {
        if let Some((piece, len)) = match_at(text, i) {
            if i > last {
                out.push(Inline::Text(text[last..i].to_owned()));
            }
            out.push(piece);
            i += len;
            last = i;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if last < text.len() {
        out.push(Inline::Text(text[last..].to_owned()));
    }
    out
}

/// `- `, `* ` or `1. ` at the start of a line: the rest of the line.
fn list_item(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start();
    let (ordered, rest) = if let Some(r) = t.strip_prefix(['-', '*']) {
        (false, r)
    } else {
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        (true, t[digits..].strip_prefix('.').filter(|_| digits > 0)?)
    };
    let body = rest.trim_start();
    (body.len() < rest.len()).then_some((ordered, body))
}

/// Splits on blank lines (`\n{2,}`).
fn blocks_of(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' && bytes.get(i + 1) == Some(&b'\n') {
            out.push(&text[start..i]);
            while i < bytes.len() && bytes[i] == b'\n' {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&text[start..]);
    out
}

/// The blocks of `text`.
pub fn parse(text: &str) -> Vec<Block> {
    blocks_of(text.trim())
        .into_iter()
        .map(|block| {
            let lines: Vec<&str> = block.split('\n').collect();
            let items: Vec<(bool, &str)> = lines.iter().filter_map(|l| list_item(l)).collect();
            if items.len() == lines.len() {
                return Block::List { ordered: items[0].0, items: items.iter().map(|(_, l)| inline(l)).collect() };
            }
            if lines.len() == 1 {
                let hashes = block.chars().take_while(|c| *c == '#').count();
                let rest = &block[hashes..];
                if (1..=4).contains(&hashes) && rest.starts_with(char::is_whitespace) {
                    return Block::Heading(inline(rest.trim_start()));
                }
            }
            Block::Paragraph(lines.iter().map(|l| inline(l)).collect())
        })
        .collect()
}

fn job(pieces: &[Inline], size: f32, strong_all: bool, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for p in pieces {
        let (text, font, colour, italics, background) = match p {
            Inline::Text(t) => (
                t,
                if strong_all { egui::FontId::new(size, theme::strong()) } else { egui::FontId::proportional(size) },
                theme::TEXT,
                false,
                egui::Color32::TRANSPARENT,
            ),
            Inline::Strong(t) => {
                (t, egui::FontId::new(size, theme::strong()), theme::TEXT, false, egui::Color32::TRANSPARENT)
            }
            Inline::Code(t) => (t, egui::FontId::monospace(size - 1.0), theme::ACCENT, false, theme::PANEL_3),
            Inline::Em(t) => (t, egui::FontId::proportional(size), theme::TEXT, true, egui::Color32::TRANSPARENT),
        };
        job.append(
            text,
            0.0,
            egui::TextFormat { font_id: font, color: colour, italics, background, ..Default::default() },
        );
    }
    job.wrap.max_width = width;
    job
}

/// The answer's text, rendered.
pub fn show(ui: &mut egui::Ui, text: &str) {
    let width = ui.available_width();
    for b in parse(text) {
        match b {
            Block::List { ordered, items } => {
                for (i, item) in items.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mark = if ordered { format!("{}.", i + 1) } else { "•".to_owned() };
                        ui.label(theme::muted(mark));
                        let w = ui.available_width();
                        ui.add(egui::Label::new(job(item, 14.0, false, w)).wrap());
                    });
                }
            }
            Block::Heading(h) => {
                ui.add(egui::Label::new(job(&h, 15.0, true, width)).wrap());
            }
            Block::Paragraph(lines) => {
                let mut all = Vec::new();
                for (j, l) in lines.into_iter().enumerate() {
                    if j > 0 {
                        all.push(Inline::Text("\n".to_owned()));
                    }
                    all.extend(l);
                }
                ui.add(egui::Label::new(job(&all, 14.0, false, width)).wrap());
            }
        }
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Inline {
        Inline::Text(s.into())
    }

    #[test]
    fn inline_marks() {
        assert_eq!(
            inline("a **b** `c` *d* e"),
            [
                t("a "),
                Inline::Strong("b".into()),
                t(" "),
                Inline::Code("c".into()),
                t(" "),
                Inline::Em("d".into()),
                t(" e")
            ]
        );
        assert_eq!(inline("2 * 3 * 4"), [t("2 * 3 * 4")]);
        // as the regex: no bold, then an italic from the second star
        assert_eq!(inline("**a*"), [t("*"), Inline::Em("a".into())]);
        assert_eq!(inline("é*è*"), [t("é"), Inline::Em("è".into())]);
    }

    #[test]
    fn blocks() {
        let b = parse("# Titre\n\n- a\n- **b**\n\n\n1. un\n2. deux\n\nligne\nsuite");
        assert_eq!(b[0], Block::Heading(vec![t("Titre")]));
        assert_eq!(b[1], Block::List { ordered: false, items: vec![vec![t("a")], vec![Inline::Strong("b".into())]] });
        assert!(matches!(&b[2], Block::List { ordered: true, items } if items.len() == 2));
        assert_eq!(b[3], Block::Paragraph(vec![vec![t("ligne")], vec![t("suite")]]));
        assert_eq!(parse("#pas un titre"), [Block::Paragraph(vec![vec![t("#pas un titre")]])]);
        assert_eq!(parse("-pas une liste"), [Block::Paragraph(vec![vec![t("-pas une liste")]])]);
    }
}
