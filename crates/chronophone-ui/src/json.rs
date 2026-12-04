//! The capsule draft is edited as JSON, like the TypeScript UI's `Record<string, unknown>`:
//! only the fields the user touches are written, keys keep their place, new keys go last.

use serde_json::{Map, Value};
use std::fmt::Write as _;

/// A string field, or `""` (`str` of the TypeScript UI).
pub fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A finite number as text, or `""`.
pub fn num_text(v: Option<&Value>) -> String {
    v.and_then(Value::as_f64).filter(|n| n.is_finite()).map(js_number).unwrap_or_default()
}

/// `String(n)` of JavaScript for the numbers a form holds.
pub fn js_number(n: f64) -> String {
    chronophone_core::json::stringify(&number(n))
}

/// A number as JSON, integral values as integers (what `JSON.stringify` writes).
pub fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// The value at a dotted path.
pub fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |o, k| o.as_object().and_then(|m| m.get(k)))
}

/// Sets the value at a dotted path, creating the objects on the way; `None` removes the field
/// so it goes back to its default (`setPath` of the TypeScript settings).
pub fn set_path(obj: &mut Value, path: &str, value: Option<Value>) {
    if !obj.is_object() {
        *obj = Value::Object(Map::new());
    }
    let map = obj.as_object_mut().expect("an object");
    match path.split_once('.') {
        None => match value {
            Some(v) => {
                map.insert(path.to_owned(), v);
            }
            None => {
                map.shift_remove(path);
            }
        },
        Some((head, rest)) => {
            let child = map.entry(head.to_owned()).or_insert_with(|| Value::Object(Map::new()));
            set_path(child, rest, value);
        }
    }
}

/// The segments of a capsule draft.
pub fn segments(c: &Value) -> &[Value] {
    c.get("segments").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The segments of a capsule draft, to change them (an array is created when missing).
pub fn segments_mut(c: &mut Value) -> &mut Vec<Value> {
    if !c.is_object() {
        *c = Value::Object(Map::new());
    }
    let map = c.as_object_mut().expect("an object");
    let entry = map.entry("segments").or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    entry.as_array_mut().expect("an array")
}

/// Compact JSON of a draft, to tell whether it differs from what is on disk.
pub fn fingerprint(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// `encodeURIComponent`.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `decodeURIComponent`, keeping the text as it is when it does not decode.
pub fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |k: usize| bytes.get(k).and_then(|c| char::from(*c).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_keep_key_order() {
        let mut c = json!({"title": "a", "look": {"bloom": 1}, "segments": []});
        set_path(&mut c, "look.accent", Some(json!("#fff")));
        set_path(&mut c, "title", Some(json!("b")));
        set_path(&mut c, "timing.lead", None);
        assert_eq!(fingerprint(&c), r##"{"title":"b","look":{"bloom":1,"accent":"#fff"},"segments":[],"timing":{}}"##);
        set_path(&mut c, "title", None);
        assert_eq!(fingerprint(&c), r##"{"look":{"bloom":1,"accent":"#fff"},"segments":[],"timing":{}}"##);
        assert_eq!(get_path(&c, "look.bloom"), Some(&json!(1)));
        assert_eq!(get_path(&c, "look.bloom.x"), None);
    }

    #[test]
    fn numbers_and_urls_like_javascript() {
        assert_eq!(fingerprint(&number(1920.0)), "1920");
        assert_eq!(fingerprint(&number(0.05)), "0.05");
        assert_eq!(js_number(1.5), "1.5");
        assert_eq!(num_text(Some(&json!(3))), "3");
        assert_eq!(encode("é a/b?"), "%C3%A9%20a%2Fb%3F");
        assert_eq!(decode("%C3%A9%20a"), "é a");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%FF"), "%FF");
    }
}
