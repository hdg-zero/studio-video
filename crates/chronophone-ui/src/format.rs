//! Display helpers, in French (`format.ts`).

use chronophone_core::js::{math_round, to_fixed};
use wasm_bindgen::prelude::wasm_bindgen;

/// 83.4 → "1 min 23", 4.25 → "4,3 s".
pub fn seconds(s: f64) -> String {
    if !s.is_finite() {
        return "–".to_owned();
    }
    let m = (s / 60.0).floor();
    let r = s - m * 60.0;
    if m == 0.0 { format!("{} s", to_fixed(r, 1).replace('.', ",")) } else { format!("{m} min {:0>2}", math_round(r)) }
}

/// 83.4 → "1:23.4" (timecode of the player).
pub fn timecode(s: f64) -> String {
    let m = (s / 60.0).floor();
    let r = s - m * 60.0;
    format!("{m}:{:0>4}", to_fixed(r, 1))
}

/// Size of a file: "512 Ko", "3,4 Mo", "1,25 Go".
pub fn bytes(n: f64) -> String {
    const MIB: f64 = 1_048_576.0;
    const GIB: f64 = 1_073_741_824.0;
    if n > GIB {
        format!("{} Go", to_fixed(n / GIB, 2).replace('.', ","))
    } else if n > MIB {
        format!("{} Mo", to_fixed(n / MIB, 1).replace('.', ","))
    } else {
        format!("{} Ko", math_round(n / 1024.0))
    }
}

#[wasm_bindgen(inline_js = "
const rtf = new Intl.RelativeTimeFormat('fr', { numeric: 'auto' });
export function relative(value, unit) { return rtf.format(value, unit); }
export function clock(time) {
  return new Date(time).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}
export function now() { return Date.now(); }
")]
extern "C" {
    fn relative(value: f64, unit: &str) -> String;
    /// "14:03:59" for a `Date.now()` value.
    pub fn clock(time: f64) -> String;
    /// `Date.now()`.
    pub fn now() -> f64;
}

/// "à l’instant", "il y a 3 minutes", "hier"… for a `Date.now()` value.
pub fn ago(time: f64) -> String {
    let s = (time - now()) / 1000.0;
    let abs = s.abs();
    if abs < 45.0 {
        "à l’instant".to_owned()
    } else if abs < 3600.0 {
        relative(math_round(s / 60.0), "minute")
    } else if abs < 86_400.0 {
        relative(math_round(s / 3600.0), "hour")
    } else {
        relative(math_round(s / 86_400.0), "day")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_the_typescript_ui() {
        assert_eq!(seconds(4.25), "4,3 s");
        assert_eq!(seconds(0.0), "0,0 s");
        assert_eq!(seconds(83.4), "1 min 23");
        assert_eq!(seconds(119.6), "1 min 60");
        assert_eq!(seconds(f64::NAN), "–");
        assert_eq!(timecode(83.4), "1:23.4");
        assert_eq!(timecode(5.0), "0:05.0");
        assert_eq!(bytes(2048.0), "2 Ko");
        assert_eq!(bytes(3.5 * 1_048_576.0), "3,5 Mo");
        assert_eq!(bytes(1.25 * 1_073_741_824.0), "1,25 Go");
    }
}
