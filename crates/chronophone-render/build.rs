//! Fingerprint of the sources that decide a frame's pixels (the scene SDK, the GPU renderer, the
//! 2-D layer, the fonts), for the render cache: a studio whose drawing changed re-renders every
//! chunk, as the TypeScript studio did when its runtime changed.

use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

const SOURCES: &[&str] = &[
    "../chronophone-scene/src",
    "../chronophone-scene-abi/src",
    "../chronophone-gfx/src",
    "../chronophone-canvas2d/src",
    "../chronophone-overlay/src",
    "../../assets/fonts",
];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let mut all = Vec::new();
    for s in SOURCES {
        let dir = root.join(s);
        println!("cargo:rerun-if-changed={}", dir.display());
        files(&dir, &mut all);
    }
    all.sort();
    let mut h = Sha256::new();
    for f in &all {
        let rel = f.strip_prefix(&root).unwrap_or(f);
        h.update(rel.to_string_lossy().replace('\\', "/").as_bytes());
        h.update([0]);
        h.update(std::fs::read(f).unwrap_or_default());
        h.update([0]);
    }
    let hex = h.finalize().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    });
    println!("cargo:rustc-env=CHRONOPHONE_PIPELINE_HASH={}", &hex[..16]);
}
