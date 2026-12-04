//! The style rules of the headlines and subtitles, resolved as CSS cascades them: the runtime's
//! own rules (the part of its `styles.css` these overlays read, embedded below) followed by the
//! project's `styles.css`, so that a project rule wins over a runtime rule of the same
//! specificity, and loses to a more specific one (`.portrait .sub` beats a project's `.sub`).
//!
//! Only plain rules are understood: selectors made of tag names and classes joined by the
//! descendant combinator, and the properties the overlays read. Anything else in a project's
//! `styles.css` is reported and left out.

use chronophone_canvas2d::css::{self, Rgba};

/// The runtime's rules for the headline (`.key`) and the subtitles (`.sub`), as in its
/// `styles.css`.
const RUNTIME: &str = r"
.key { left: 56px; top: 84px; max-width: 720px; font-size: 40px; font-weight: 600; line-height: 1.12; letter-spacing: -0.01em; }
.key small { font-size: 20px; font-weight: 300; color: #c3c9d4; margin-top: 10px; letter-spacing: 0; }
.sub { left: 0; right: 0; bottom: 40px; font-size: 25px; padding: 0 150px; line-height: 1.3; }
.sub span { background: rgba(0, 0, 0, 0.45); padding: 3px 10px; border-radius: 3px; }
.sub.words { bottom: 64px; padding: 0 120px; font-size: 40px; font-weight: 700; line-height: 1.15; letter-spacing: -0.01em; word-spacing: 0.12em; }
.sub.words span { background: none; padding: 0; border-radius: 0; }
.portrait .key { left: 48px; right: 104px; top: 148px; max-width: none; font-size: 36px; }
.portrait .key small { font-size: 19px; }
.portrait .sub { bottom: 300px; padding: 0 96px 0 48px; font-size: 25px; }
.portrait .sub.words { bottom: auto; top: calc(var(--h) * 0.6); padding: 0 88px 0 56px; font-size: 46px; }
";

/// Properties a project may set.
const PROPERTIES: [&str; 20] = [
    "font-size",
    "font-weight",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "color",
    "left",
    "right",
    "top",
    "bottom",
    "max-width",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "margin-top",
    "background-color",
    "border-radius",
    // shorthands, expanded when read
    "padding",
    "background",
];

/// Properties a child takes from its parent when no rule sets them.
const INHERITED: [&str; 6] = ["font-size", "font-weight", "line-height", "letter-spacing", "word-spacing", "color"];

/// Classes and tags of the elements these rules can reach.
const CLASSES: [&str; 6] = ["portrait", "o", "key", "sub", "words", "on"];
const TAGS: [&str; 3] = ["div", "span", "small"];

#[derive(Debug, Clone, PartialEq)]
struct Compound {
    tag: Option<String>,
    classes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    selector: Vec<Compound>,
    specificity: (usize, usize),
    order: usize,
    declarations: Vec<(String, String)>,
}

/// An element of the overlay tree: its tag and classes.
#[derive(Debug, Clone, Copy)]
pub struct Node<'a> {
    /// Tag name.
    pub tag: &'a str,
    /// Classes.
    pub classes: &'a [&'a str],
}

impl Compound {
    fn matches(&self, node: &Node<'_>) -> bool {
        self.tag.as_deref().is_none_or(|t| t == node.tag)
            && self.classes.iter().all(|c| node.classes.contains(&c.as_str()))
    }
}

impl Rule {
    /// Whether the rule's selector matches the last node of `path` (root first).
    fn matches(&self, path: &[Node<'_>]) -> bool {
        let Some((subject, ancestors)) = self.selector.split_last() else { return false };
        let Some((node, mut up)) = path.split_last() else { return false };
        if !subject.matches(node) {
            return false;
        }
        for compound in ancestors.iter().rev() {
            let Some(i) = up.iter().rposition(|n| compound.matches(n)) else { return false };
            up = &up[..i];
        }
        true
    }
}

fn parse_compound(text: &str) -> Option<Compound> {
    let mut parts = text.split('.');
    let tag = parts.next()?;
    let tag = (!tag.is_empty()).then(|| tag.to_ascii_lowercase());
    let classes: Vec<String> = parts.map(str::to_owned).collect();
    let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (tag.as_deref().is_none_or(ident) && classes.iter().all(|c| ident(c)) && (tag.is_some() || !classes.is_empty()))
        .then_some(Compound { tag, classes })
}

/// Removes `/* … */` comments.
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        rest = rest[i + 2..].find("*/").map_or("", |j| &rest[i + 2 + j + 2..]);
    }
    out.push_str(rest);
    out
}

/// The overlays' style sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Styles {
    rules: Vec<Rule>,
}

impl Default for Styles {
    fn default() -> Self {
        Self::new("", &mut |_| {})
    }
}

impl Styles {
    /// The runtime's rules followed by `project` (a project's `styles.css`); what cannot apply is
    /// reported through `warn` and left out.
    pub fn new(project: &str, warn: &mut dyn FnMut(&str)) -> Self {
        let mut rules = Vec::new();
        parse_into(RUNTIME, &mut rules, &mut |w| unreachable!("runtime rules: {w}"));
        parse_into(project, &mut rules, warn);
        Self { rules }
    }

    /// The value the cascade gives `property` on the last node of `path` (root first), inherited
    /// from the parents for text properties; `None` when no rule sets it.
    pub fn get(&self, path: &[Node<'_>], property: &str) -> Option<&str> {
        let own = self
            .rules
            .iter()
            .filter(|r| r.matches(path))
            .flat_map(|r| r.declarations.iter().filter(|(p, _)| p == property).map(move |(_, v)| (r, v)))
            .max_by_key(|(r, _)| (r.specificity, r.order))
            .map(|(_, v)| v.as_str());
        match own {
            Some(v) => Some(v),
            None if INHERITED.contains(&property) && path.len() > 1 => self.get(&path[..path.len() - 1], property),
            None => None,
        }
    }

    /// A length in CSS px: `12px`, `0`, `0.5em` (of the element's font size), `calc(var(--h) * k)`
    /// (of `height`); `None` for `auto`, `none` or no rule.
    pub fn px(&self, path: &[Node<'_>], property: &str, height: f32) -> Option<f32> {
        let v = self.get(path, property)?;
        let em = || self.px(path, "font-size", height).unwrap_or(16.0);
        length(v, em, height)
    }

    /// A length as [`Styles::px`], `fallback` when unset.
    pub fn px_or(&self, path: &[Node<'_>], property: &str, height: f32, fallback: f32) -> f32 {
        self.px(path, property, height).unwrap_or(fallback)
    }

    /// A unitless number (`line-height: 1.3`, `font-weight: 600`).
    pub fn number(&self, path: &[Node<'_>], property: &str) -> Option<f32> {
        let v = self.get(path, property)?;
        match v {
            "normal" if property == "font-weight" => Some(400.0),
            "bold" if property == "font-weight" => Some(700.0),
            _ => v.parse().ok(),
        }
    }

    /// A colour; `None` for `none`, `transparent` or no rule.
    pub fn color(&self, path: &[Node<'_>], property: &str) -> Option<Rgba> {
        let v = self.get(path, property)?;
        if v == "none" || v == "transparent" { None } else { css::parse(v) }
    }
}

fn length(v: &str, em: impl Fn() -> f32, height: f32) -> Option<f32> {
    let v = v.trim();
    if v == "0" {
        return Some(0.0);
    }
    if let Some(n) = v.strip_suffix("px") {
        return n.trim().parse().ok();
    }
    if let Some(n) = v.strip_suffix("em") {
        return n.trim().parse::<f32>().ok().map(|k| k * em());
    }
    let inner = v.strip_prefix("calc(var(--h) *").and_then(|r| r.strip_suffix(')'))?;
    inner.trim().parse::<f32>().ok().map(|k| k * height)
}

/// Parses `css` and appends its rules, expanding the shorthands.
fn parse_into(css: &str, rules: &mut Vec<Rule>, warn: &mut dyn FnMut(&str)) {
    let text = strip_comments(css);
    let mut rest = text.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = rest[..open].trim();
        let Some(close) = rest[open..].find('}') else {
            warn(&format!("styles.css : accolade non fermée après « {selectors} »"));
            return;
        };
        let body = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        if selectors.starts_with('@') {
            warn(&format!("styles.css : « {selectors} » ignoré (règles @ non prises en charge)"));
            continue;
        }
        let mut declarations = Vec::new();
        for decl in body.split(';').map(str::trim).filter(|d| !d.is_empty()) {
            let Some((name, value)) = decl.split_once(':') else {
                warn(&format!("styles.css : déclaration « {decl} » illisible"));
                continue;
            };
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim().trim_end_matches("!important").trim());
            if !PROPERTIES.contains(&name.as_str()) {
                warn(&format!("styles.css : « {selectors} {{ {name} }} » ignoré (propriété non prise en charge)"));
                continue;
            }
            declarations.extend(expand(&name, value));
        }
        for selector in selectors.split(',').map(str::trim) {
            let compounds: Option<Vec<Compound>> = selector.split_whitespace().map(parse_compound).collect();
            let reachable = compounds.as_ref().is_some_and(|cs| {
                cs.iter().all(|c| {
                    c.tag.as_deref().is_none_or(|t| TAGS.contains(&t))
                        && c.classes.iter().all(|k| CLASSES.contains(&k.as_str()))
                })
            });
            let Some(selector_parts) = compounds.filter(|_| reachable) else {
                warn(&format!("styles.css : « {selector} » ignoré (seuls .key, .sub et leurs éléments sont repris)"));
                continue;
            };
            let specificity = (
                selector_parts.iter().map(|c| c.classes.len()).sum(),
                selector_parts.iter().filter(|c| c.tag.is_some()).count(),
            );
            rules.push(Rule {
                selector: selector_parts,
                specificity,
                order: rules.len(),
                declarations: declarations.clone(),
            });
        }
    }
    if !rest.trim().is_empty() {
        warn(&format!("styles.css : « {} » ignoré", rest.trim()));
    }
}

/// `padding` and `background` as their longhands.
fn expand(name: &str, value: &str) -> Vec<(String, String)> {
    match name {
        "padding" => {
            // 1 to 4 values: top, right, bottom, left, the missing ones repeating the opposite side
            let values: Vec<&str> = value.split_whitespace().collect();
            let side = |i: usize| match (values.len(), i) {
                (0, _) => None,
                (1, _) | (2 | 3, 0) | (2, 2) => values.first(),
                (2 | 3, 1 | 3) => values.get(1),
                _ => values.get(i),
            };
            ["padding-top", "padding-right", "padding-bottom", "padding-left"]
                .iter()
                .enumerate()
                .filter_map(|(i, n)| side(i).map(|v| ((*n).to_owned(), (*v).to_owned())))
                .collect()
        }
        "background" => vec![("background-color".to_owned(), value.to_owned())],
        _ => vec![(name.to_owned(), value.to_owned())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGE: Node<'static> = Node { tag: "div", classes: &[] };
    const PORTRAIT: Node<'static> = Node { tag: "div", classes: &["portrait"] };
    const SUB: Node<'static> = Node { tag: "div", classes: &["o", "sub"] };
    const SPAN: Node<'static> = Node { tag: "span", classes: &[] };

    #[test]
    fn the_runtime_rules_apply() {
        let s = Styles::default();
        assert_eq!(s.px(&[STAGE, SUB], "font-size", 720.0), Some(25.0));
        assert_eq!(s.px(&[STAGE, SUB], "padding-left", 720.0), Some(150.0));
        assert_eq!(s.px(&[PORTRAIT, SUB], "padding-left", 1280.0), Some(48.0));
        assert_eq!(s.px(&[STAGE, SUB, SPAN], "font-size", 720.0), Some(25.0), "inherited");
        assert!(s.color(&[STAGE, SUB, SPAN], "background-color").is_some());
    }

    #[test]
    fn a_project_rule_wins_only_at_equal_or_higher_specificity() {
        let mut warnings = Vec::new();
        let s = Styles::new(
            "/* bigger */ .sub { font-size: 31px; padding: 0 90px; bottom: 30px; transform: none } .sub span { background: none }",
            &mut |w| warnings.push(w.to_owned()),
        );
        assert_eq!(s.px(&[STAGE, SUB], "font-size", 720.0), Some(31.0));
        assert_eq!(s.px(&[STAGE, SUB], "padding-right", 720.0), Some(90.0));
        assert_eq!(s.color(&[STAGE, SUB, SPAN], "background-color"), None);
        // `.portrait .sub` is more specific than the project's `.sub`
        assert_eq!(s.px(&[PORTRAIT, SUB], "font-size", 1280.0), Some(25.0));
        assert_eq!(s.px(&[PORTRAIT, SUB], "bottom", 1280.0), Some(300.0));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn padding_shorthands() {
        let side = |v: &str| expand("padding", v).into_iter().map(|(_, v)| v).collect::<Vec<_>>().join(" ");
        assert_eq!(side("1px"), "1px 1px 1px 1px");
        assert_eq!(side("1px 2px"), "1px 2px 1px 2px");
        assert_eq!(side("1px 2px 3px"), "1px 2px 3px 2px");
        assert_eq!(side("1px 2px 3px 4px"), "1px 2px 3px 4px");
    }

    #[test]
    fn unreachable_selectors_are_reported() {
        let mut warnings = Vec::new();
        let _ =
            Styles::new("#ui { display: none } .title .t { font-size: 10px }", &mut |w| warnings.push(w.to_owned()));
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn lengths() {
        let s = Styles::default();
        let words = Node { tag: "div", classes: &["o", "sub", "words"] };
        assert_eq!(s.px(&[PORTRAIT, words], "top", 1280.0), Some(768.0));
        assert_eq!(s.px(&[PORTRAIT, words], "bottom", 1280.0), None);
        assert!((s.px(&[STAGE, words], "word-spacing", 720.0).unwrap() - 4.8).abs() < 1e-5);
    }
}
