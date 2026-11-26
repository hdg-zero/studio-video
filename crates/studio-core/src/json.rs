//! JSON written exactly like JavaScript's `JSON.stringify(value, null, indent)`.
//!
//! The TypeScript studio wrote `timeline.json`, `voice/manifest.json` and the capsules with
//! `JSON.stringify`; other files hash their raw bytes (`mix.json` hashes the timeline file),
//! so the Rust studio must produce the same bytes: same key order, same escaping and, above all,
//! the same number formatting (`1` and not `1.0`, `1e21`, `0.1`…), which `ryu-js` implements.

use serde_json::Value;
use std::fmt::Write as _;

/// `JSON.stringify(value)`: compact, no whitespace.
pub fn stringify(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, None, 0);
    out
}

/// `JSON.stringify(value, null, indent)` with `indent` spaces per level.
pub fn stringify_pretty(value: &Value, indent: usize) -> String {
    let mut out = String::new();
    write_value(&mut out, value, Some(indent), 0);
    out
}

/// Formats a number the way JavaScript's `Number.prototype.toString` does.
pub fn format_number(x: f64) -> String {
    if !x.is_finite() {
        // JSON.stringify writes non-finite numbers as null
        return "null".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let mut buf = ryu_js::Buffer::new();
    buf.format_finite(x).to_owned()
}

fn number_of(n: &serde_json::Number) -> f64 {
    n.as_f64().unwrap_or(0.0)
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn newline(out: &mut String, indent: Option<usize>, depth: usize) {
    if let Some(n) = indent {
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', n * depth));
    }
}

fn write_value(out: &mut String, value: &Value, indent: Option<usize>, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&format_number(number_of(n))),
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, depth + 1);
                write_value(out, item, indent, depth + 1);
            }
            newline(out, indent, depth);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, v)) in js_key_order(map).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, depth + 1);
                write_string(out, k);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write_value(out, v, indent, depth + 1);
            }
            newline(out, indent, depth);
            out.push('}');
        }
    }
}

/// Whether `key` is an array index (`"0"`, `"17"`…, below 2³² − 1), which JavaScript objects
/// list first, in ascending order, before the other keys in insertion order.
fn array_index(key: &str) -> Option<u32> {
    let n: u32 = key.parse().ok()?;
    (n != u32::MAX && n.to_string() == key).then_some(n)
}

/// The order in which `JSON.stringify` visits the keys of a JavaScript object.
fn js_key_order(map: &serde_json::Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indices: Vec<(u32, (&String, &Value))> =
        map.iter().filter_map(|kv| array_index(kv.0).map(|n| (n, kv))).collect();
    if indices.is_empty() {
        return map.iter().collect();
    }
    indices.sort_by_key(|(n, _)| *n);
    let mut out: Vec<(&String, &Value)> = indices.into_iter().map(|(_, kv)| kv).collect();
    out.extend(map.iter().filter(|(k, _)| array_index(k).is_none()));
    out
}

/// A JSON number from an `f64` (non-finite values become `null`, as in JavaScript).
pub fn num(x: f64) -> Value {
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_like_javascript() {
        assert_eq!(format_number(1.0), "1");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(0.1), "0.1");
        assert_eq!(format_number(9.22), "9.22");
        assert_eq!(format_number(1e21), "1e+21");
        assert_eq!(format_number(1e-7), "1e-7");
        assert_eq!(format_number(123_456_789_012.0), "123456789012");
        assert_eq!(format_number(1_795_708_056_165.123), "1795708056165.123");
    }

    #[test]
    fn layout_like_json_stringify() {
        let v = json!({"a": [1, 2.5, {"b": []}], "c": {}, "d": "é\n\"\u{1}"});
        assert_eq!(stringify(&v), r#"{"a":[1,2.5,{"b":[]}],"c":{},"d":"é\n\"\u0001"}"#);
        assert_eq!(stringify_pretty(&json!({"a": [1]}), 1), "{\n \"a\": [\n  1\n ]\n}");
        // integer-like keys come first, as in any JavaScript object
        assert_eq!(stringify(&json!({"b": 1, "10": 2, "2": 3, "01": 4})), r#"{"2":3,"10":2,"b":1,"01":4}"#);
    }
}
