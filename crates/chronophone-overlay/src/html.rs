//! The HTML allowed in `key` and `credits`: `<small>`, `<b>`, `<i>`, `<br>` and character
//! references. Any other tag is shown as text, with a warning (the browser would have rendered
//! it; a fixed set of templates cannot).

/// A piece of text with the tags around it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Piece {
    /// Text, whitespace not yet collapsed; `"\n"` for a `<br>`.
    pub text: String,
    /// Inside `<small>`.
    pub small: bool,
    /// Inside `<b>`.
    pub bold: bool,
    /// Inside `<i>`.
    pub italic: bool,
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        n if n.starts_with("#x") || n.starts_with("#X") => char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?,
        n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?,
        _ => return None,
    })
}

/// Splits `html` into pieces; `warn` hears about unsupported tags.
pub fn parse(html: &str, warn: &mut dyn FnMut(&str)) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let (mut small, mut bold, mut italic) = (0u32, 0u32, 0u32);
    let mut text = String::new();
    let mut rest = html;
    let flush = |out: &mut Vec<Piece>, text: &mut String, small: u32, bold: u32, italic: u32| {
        if !text.is_empty() {
            out.push(Piece { text: std::mem::take(text), small: small > 0, bold: bold > 0, italic: italic > 0 });
        }
    };
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let tag = rest[1..end].trim().to_ascii_lowercase();
            let (closing, name) = tag.strip_prefix('/').map_or((false, tag.as_str()), |n| (true, n.trim()));
            let name = name.trim_end_matches('/').trim();
            if matches!(name, "small" | "b" | "strong" | "i" | "em") {
                flush(&mut out, &mut text, small, bold, italic);
                if closing {
                    match name {
                        "small" => small = small.saturating_sub(1),
                        "b" | "strong" => bold = bold.saturating_sub(1),
                        _ => italic = italic.saturating_sub(1),
                    }
                } else {
                    match name {
                        "small" => small += 1,
                        "b" | "strong" => bold += 1,
                        _ => italic += 1,
                    }
                }
                rest = &rest[end + 1..];
                continue;
            }
            if name == "br" {
                flush(&mut out, &mut text, small, bold, italic);
                out.push(Piece { text: "\n".into(), small: small > 0, bold: bold > 0, italic: italic > 0 });
                rest = &rest[end + 1..];
                continue;
            }
            warn(&format!("balise <{tag}> non prise en charge dans le texte : affichée telle quelle"));
        }
        if c == '&'
            && let Some(end) = rest[..rest.len().min(12)].find(';')
            && let Some(ch) = entity(&rest[1..end])
        {
            text.push(ch);
            rest = &rest[end + 1..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut out, &mut text, small, bold, italic);
    out
}

/// Collapses white space as `white-space: normal` does inside one block: runs of spaces, tabs
/// and newlines become one space; spaces at the block's start and end, and around a `<br>`,
/// are dropped.
pub fn collapse(pieces: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut last_space = true;
    for p in pieces {
        if p.text == "\n" {
            if let Some(prev) = out.last_mut() {
                let trimmed = prev.text.trim_end_matches(' ').len();
                prev.text.truncate(trimmed);
            }
            out.push(p.clone());
            last_space = true;
            continue;
        }
        let mut text = String::new();
        for c in p.text.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                if !last_space {
                    text.push(' ');
                }
                last_space = true;
            } else {
                text.push(c);
                last_space = false;
            }
        }
        if !text.is_empty() {
            out.push(Piece { text, ..p.clone() });
        }
    }
    if let Some(last) = out.last_mut() {
        let trimmed = last.text.trim_end_matches(' ').len();
        last.text.truncate(trimmed);
    }
    out.retain(|p| !p.text.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_allowed_tags() {
        let mut warnings = Vec::new();
        let p = parse("L'assistant<small>rédige &amp; valide</small>", &mut |w| warnings.push(w.to_owned()));
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].text, "rédige & valide");
        assert!(p[1].small && !p[0].small);
        assert!(warnings.is_empty(), "{warnings:?}");
        let p = parse("<b>Titre</b>Un<br>deux <u>x</u>", &mut |w| warnings.push(w.to_owned()));
        assert_eq!(p.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Titre", "Un", "\n", "deux <u>x</u>"]);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn collapses_white_space() {
        let p = collapse(&parse("  a \n b <br> c  ", &mut |_| {}));
        assert_eq!(p.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["a b", "\n", "c"]);
    }
}
