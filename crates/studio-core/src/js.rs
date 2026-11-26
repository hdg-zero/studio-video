//! JavaScript arithmetic the TypeScript studio relied on, reproduced exactly.

/// `Math.round(x)`: rounds half up (towards +∞), unlike [`f64::round`].
pub fn math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `Math.round(x * 1000) / 1000`, the studio's millisecond rounding.
pub fn round3(x: f64) -> f64 {
    math_round(x * 1000.0) / 1000.0
}

/// `fs.Stats.mtimeMs` of a modification time.
pub fn mtime_ms(t: std::time::SystemTime) -> f64 {
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6,
        Err(e) => -(e.duration().as_secs() as f64 * 1000.0 + f64::from(e.duration().subsec_nanos()) / 1e6),
    }
}

/// `x.toFixed(digits)` for finite values below 1e21.
///
/// Both JavaScript and Rust round the exact binary value; they differ only on exact ties
/// (`0.5`, `1.25`…), which JavaScript rounds away from zero and Rust to even.
pub fn to_fixed(x: f64, digits: usize) -> String {
    let exact = format!("{x:.1100}");
    let exact = exact.trim_end_matches('0');
    let decimals = exact.split_once('.').map_or(0, |(_, d)| d.len());
    if decimals == digits + 1 && exact.ends_with('5') {
        let step = 10f64.powi(-(digits as i32) - 1) * 5.0;
        let away = if x >= 0.0 { x + step } else { x - step };
        return format!("{away:.digits$}");
    }
    format!("{x:.digits$}")
}

/// Length in UTF-16 code units, as JavaScript's `String.prototype.length`.
pub fn str_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.padEnd(width)`.
pub fn pad_end(s: &str, width: usize) -> String {
    let n = width.saturating_sub(str_len(s));
    format!("{s}{}", " ".repeat(n))
}

/// `s.padStart(width)`.
pub fn pad_start(s: &str, width: usize) -> String {
    let n = width.saturating_sub(str_len(s));
    format!("{}{s}", " ".repeat(n))
}

/// `s.slice(0, n)`, then written as UTF-8 the way Node writes strings (a surrogate pair cut in
/// half becomes U+FFFD).
pub fn slice_start(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&units)
}

/// `a < b` in JavaScript's default `Array.prototype.sort` order (UTF-16 code units).
pub fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `s.replace(pattern, replacement)` with a string pattern: first occurrence only, and the
/// replacement's `$$`, `$&`, `` $` `` and `$'` patterns expanded.
pub fn replace_first(s: &str, pattern: &str, replacement: &str) -> String {
    let Some(at) = s.find(pattern) else {
        return s.to_owned();
    };
    let (before, after) = (&s[..at], &s[at + pattern.len()..]);
    let mut out = String::with_capacity(s.len() + replacement.len());
    out.push_str(before);
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('$') => out.push('$'),
            Some('&') => out.push_str(pattern),
            Some('`') => out.push_str(before),
            Some('\'') => out.push_str(after),
            _ => {
                out.push('$');
                continue;
            }
        }
        chars.next();
    }
    out.push_str(after);
    out
}

/// `Number(s)` for command-line values: trimmed, empty is 0, decimal, `0x`/`0o`/`0b`, `Infinity`.
pub fn to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    let radix = |p: &str, r: u32| u64::from_str_radix(p, r).map_or(f64::NAN, |n| n as f64);
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return radix(h, 16);
    }
    if let Some(o) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        return radix(o, 8);
    }
    if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        return radix(b, 2);
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let valid = t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && t.bytes().any(|c| c.is_ascii_digit());
    if valid { t.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// Node's `path` functions on POSIX paths, purely lexical like Node.
pub mod path {
    use std::path::{Component, Path, PathBuf};

    /// `path.resolve(base, p)`, normalised (`.` and `..` removed), without touching the disk.
    pub fn resolve(base: &Path, p: &Path) -> PathBuf {
        let joined = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
        let mut out = PathBuf::from("/");
        for c in joined.components() {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::Normal(x) => out.push(x),
                Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            }
        }
        out
    }

    /// `path.resolve(p)` from the current directory.
    pub fn resolve_cwd(p: &Path) -> PathBuf {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        resolve(&cwd, p)
    }

    /// `path.relative(from, to)` for two absolute paths.
    pub fn relative(from: &Path, to: &Path) -> String {
        let (from, to) = (resolve(Path::new("/"), from), resolve(Path::new("/"), to));
        let f: Vec<_> = from.components().skip(1).collect();
        let t: Vec<_> = to.components().skip(1).collect();
        let common = f.iter().zip(&t).take_while(|(a, b)| a == b).count();
        let mut parts: Vec<String> = std::iter::repeat_n("..".to_owned(), f.len() - common).collect();
        parts.extend(t[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
        parts.join("/")
    }

    /// `path.basename(p)`.
    pub fn basename(p: &Path) -> String {
        p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// A path as a JavaScript string.
    pub fn text(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_like_javascript() {
        assert_eq!(math_round(2.5), 3.0);
        assert_eq!(math_round(-2.5), -2.0);
        assert_eq!(math_round(-0.4), -0.0);
        assert_eq!(round3(1.0005), 1.001); // node: Math.round(1.0005 * 1000) / 1000
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(round3(3.2), 3.2);
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(1.25, 1), "1.3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
    }

    #[test]
    fn strings_like_javascript() {
        assert_eq!(pad_end("é", 3), "é  ");
        assert_eq!(pad_start("1.5", 5), "  1.5");
        assert_eq!(slice_start("a😀b", 2), "a\u{fffd}");
        assert_eq!(
            replace_first("Nouvelle capsule, Nouvelle capsule", "Nouvelle capsule", "A$&$$"),
            "ANouvelle capsule$, Nouvelle capsule"
        );
        assert_eq!(to_number(" 12 "), 12.0);
        assert_eq!(to_number(""), 0.0);
        assert!(to_number("12abc").is_nan());
        assert_eq!(to_number("0x10"), 16.0);
    }

    #[test]
    fn paths_like_node() {
        use std::path::Path;
        assert_eq!(path::relative(Path::new("/a/b/p"), Path::new("/a/s/c.json")), "../../s/c.json");
        assert_eq!(path::resolve(Path::new("/a/b"), Path::new("../c/./d")), Path::new("/a/c/d"));
        assert_eq!(path::relative(Path::new("/a"), Path::new("/a")), "");
    }
}
