//! Display helpers, in French (`format.ts`); the relative times follow
//! `Intl.RelativeTimeFormat('fr', { numeric: 'auto' })`.

use chronophone_core::js::{math_round, to_fixed};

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

/// Milliseconds since the epoch, as `Date.now()`.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// `Intl.RelativeTimeFormat('fr', { numeric: 'auto' }).format(value, unit)` for the units used.
fn relative(value: f64, unit: &str) -> String {
    let n = value.abs();
    match (unit, value as i64) {
        ("day", 0) => return "aujourd’hui".to_owned(),
        ("day", -1) => return "hier".to_owned(),
        ("day", -2) => return "avant-hier".to_owned(),
        ("day", 1) => return "demain".to_owned(),
        ("day", 2) => return "après-demain".to_owned(),
        ("hour", 0) => return "cette heure-ci".to_owned(),
        ("minute", 0) => return "cette minute-ci".to_owned(),
        _ => {}
    }
    let word = match unit {
        "minute" => "minute",
        "hour" => "heure",
        _ => "jour",
    };
    let plural = if n >= 2.0 { "s" } else { "" };
    if value < 0.0 { format!("il y a {n} {word}{plural}") } else { format!("dans {n} {word}{plural}") }
}

/// "à l’instant", "il y a 3 minutes", "hier"… for a time in milliseconds since the epoch.
pub fn ago(time: f64) -> String {
    ago_from(time, now())
}

fn ago_from(time: f64, now: f64) -> String {
    let s = (time - now) / 1000.0;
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

/// "14:03:59" (local time) for a time in milliseconds since the epoch.
pub fn clock(time: f64) -> String {
    let secs = (time / 1000.0).floor() as i64 + local_offset();
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, day / 60 % 60, day % 60)
}

/// The local offset from UTC in seconds, from `TZ`/`/etc/localtime` through `date +%z`, read once.
fn local_offset() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output().ok();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        parse_offset(&text).unwrap_or(0)
    })
}

/// "+0100" → 3600.
fn parse_offset(text: &str) -> Option<i64> {
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if digits.len() != 4 {
        return None;
    }
    let h: i64 = digits[..2].parse().ok()?;
    let m: i64 = digits[2..].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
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

    #[test]
    fn relative_times_like_intl() {
        let now = 1_000_000_000_000.0;
        assert_eq!(ago_from(now - 10_000.0, now), "à l’instant");
        assert_eq!(ago_from(now - 60_000.0, now), "il y a 1 minute");
        assert_eq!(ago_from(now - 180_000.0, now), "il y a 3 minutes");
        assert_eq!(ago_from(now - 2.0 * 3_600_000.0, now), "il y a 2 heures");
        assert_eq!(ago_from(now - 86_400_000.0, now), "hier");
        assert_eq!(ago_from(now - 2.0 * 86_400_000.0, now), "avant-hier");
        assert_eq!(ago_from(now - 5.0 * 86_400_000.0, now), "il y a 5 jours");
        assert_eq!(parse_offset("+0100"), Some(3600));
        assert_eq!(parse_offset("-0530"), Some(-19_800));
    }
}
