//! CSS colours as `fillStyle` accepts them (CSS Color 4 legacy syntaxes), to sRGB + alpha.

use chronophone_scene_abi::color_names::named_color;

/// An sRGB colour with alpha, each channel in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Alpha.
    pub a: f32,
}

impl Rgba {
    const TRANSPARENT: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    fn hex(v: u32, a: f32) -> Self {
        let c = |s: u32| ((v >> s) & 0xff) as f32 / 255.0;
        Self { r: c(16), g: c(8), b: c(0), a }
    }
}

/// Parses a CSS colour; `None` when invalid (the canvas then keeps its previous style).
pub fn parse(css: &str) -> Option<Rgba> {
    let s = css.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(open) = s.find('(') {
        let name = s[..open].trim().to_ascii_lowercase();
        let inner = s[open + 1..].strip_suffix(')')?;
        let parts = split_args(inner)?;
        return match name.as_str() {
            "rgb" | "rgba" => parse_rgb(&parts),
            "hsl" | "hsla" => parse_hsl(&parts),
            _ => None,
        };
    }
    if s.eq_ignore_ascii_case("transparent") {
        return Some(Rgba::TRANSPARENT);
    }
    named_color(s).map(|v| Rgba::hex(v, 1.0))
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    let d: Vec<u32> = hex.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let pair = |i: usize| (d[i] * 16 + d[i + 1]) as f32 / 255.0;
    let single = |i: usize| (d[i] * 17) as f32 / 255.0;
    Some(match d.len() {
        3 => Rgba { r: single(0), g: single(1), b: single(2), a: 1.0 },
        4 => Rgba { r: single(0), g: single(1), b: single(2), a: single(3) },
        6 => Rgba { r: pair(0), g: pair(2), b: pair(4), a: 1.0 },
        8 => Rgba { r: pair(0), g: pair(2), b: pair(4), a: pair(6) },
        _ => return None,
    })
}

/// Comma-separated (legacy) or space-separated with an optional `/ alpha` (modern) arguments.
fn split_args(inner: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = if inner.contains(',') {
        inner.split(',').map(|p| p.trim().to_owned()).collect()
    } else {
        let (main, alpha) = match inner.split_once('/') {
            Some((m, a)) => (m, Some(a.trim())),
            None => (inner, None),
        };
        let mut v: Vec<String> = main.split_whitespace().map(str::to_owned).collect();
        if let Some(a) = alpha {
            v.push(a.to_owned());
        }
        v
    };
    (parts.len() == 3 || parts.len() == 4).then_some(parts)
}

fn number_or_percent(p: &str, full: f32) -> Option<f32> {
    match p.strip_suffix('%') {
        Some(v) => v.trim().parse::<f32>().ok().map(|v| v / 100.0 * full),
        None => p.parse::<f32>().ok(),
    }
}

fn alpha(parts: &[String]) -> Option<f32> {
    parts.get(3).map_or(Some(1.0), |a| number_or_percent(a, 1.0)).map(|a| a.clamp(0.0, 1.0))
}

fn parse_rgb(parts: &[String]) -> Option<Rgba> {
    let c = |p: &str| number_or_percent(p, 255.0).map(|v| v.round().clamp(0.0, 255.0) / 255.0);
    Some(Rgba { r: c(&parts[0])?, g: c(&parts[1])?, b: c(&parts[2])?, a: alpha(parts)? })
}

fn parse_hsl(parts: &[String]) -> Option<Rgba> {
    let h = parts[0].trim_end_matches("deg").parse::<f32>().ok()?.rem_euclid(360.0) / 360.0;
    let s = (parts[1].strip_suffix('%')?.parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
    let l = (parts[2].strip_suffix('%')?.parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
    // CSS Color 4 `hslToRgb`, then quantised to 8 bits like the browsers' computed value
    let f = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        let a = s * l.min(1.0 - l);
        let v = l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round() / 255.0
    };
    Some(Rgba { r: f(0.0), g: f(8.0), b: f(4.0), a: alpha(parts)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(c: Rgba) -> [u8; 4] {
        [c.r, c.g, c.b, c.a].map(|v| (v * 255.0).round() as u8)
    }

    #[test]
    fn parses_the_scenes_colours() {
        assert_eq!(bytes(parse("#fff").unwrap()), [255, 255, 255, 255]);
        assert_eq!(bytes(parse("#e8f1ff").unwrap()), [232, 241, 255, 255]);
        assert_eq!(bytes(parse("rgba(255,255,255,.7)").unwrap()), [255, 255, 255, 179]);
        assert_eq!(bytes(parse("rgb(10 20 30 / 50%)").unwrap()), [10, 20, 30, 128]);
        assert_eq!(bytes(parse("hsl(120, 100%, 25%)").unwrap()), [0, 128, 0, 255]);
        assert_eq!(bytes(parse("White").unwrap()), [255, 255, 255, 255]);
        assert_eq!(parse("transparent").unwrap().a, 0.0);
        assert_eq!(parse("nope"), None);
        assert_eq!(parse("#12345"), None);
    }
}
