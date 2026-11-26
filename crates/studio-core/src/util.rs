//! Small file and formatting utilities shared by the commands.

use crate::js::{math_round, to_fixed};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

/// `sha256(...parts)` of the TypeScript studio: every part is followed by a NUL byte.
pub fn sha256<I, P>(parts: I) -> String
where
    I: IntoIterator<Item = P>,
    P: AsRef<[u8]>,
{
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_ref());
        h.update([0u8]);
    }
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Writes through a temporary file and a rename, so readers never see a half-written file.
pub fn write_file_atomic(file: &Path, data: impl AsRef<[u8]>) -> io::Result<()> {
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    let r = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, file));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// `formatDuration`: `42s`, `3min07`, `1h05`, `?` when not finite.
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "?".to_owned();
    }
    let s = math_round(seconds) as i64;
    let h = s.div_euclid(3600);
    let m = s.rem_euclid(3600).div_euclid(60);
    if h != 0 {
        format!("{h}h{m:02}")
    } else if m != 0 {
        format!("{m}min{:02}", s.rem_euclid(60))
    } else {
        format!("{s}s")
    }
}

/// `formatBytes`: `12 Ko`, `3.4 Mo`, `1.25 Go`.
pub fn format_bytes(n: f64) -> String {
    const MIB: f64 = (1u64 << 20) as f64;
    const GIB: f64 = (1u64 << 30) as f64;
    if n > GIB {
        format!("{} Go", to_fixed(n / GIB, 2))
    } else if n > MIB {
        format!("{} Mo", to_fixed(n / MIB, 1))
    } else {
        format!("{} Ko", crate::json::format_number(math_round(n / 1024.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_parts_are_nul_terminated() {
        // node -e "c=require('crypto').createHash('sha256');c.update('a').update('\0');console.log(c.digest('hex'))"
        assert_eq!(sha256(["a"]), "ffe9aaeaa2a2d5048174df0b80599ef0197ec024c4b051bc9860cff58ef7f9f3");
        assert_ne!(sha256(["ab"]), sha256(["a", "b"]));
    }

    #[test]
    fn formats() {
        assert_eq!(format_duration(42.4), "42s");
        assert_eq!(format_duration(187.0), "3min07");
        assert_eq!(format_duration(3900.0), "1h05");
        assert_eq!(format_duration(f64::NAN), "?");
        assert_eq!(format_bytes(2048.0), "2 Ko");
        assert_eq!(format_bytes(3.5 * 1_048_576.0), "3.5 Mo");
    }
}
