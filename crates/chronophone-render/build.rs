//! Fingerprint of the sources that decide a frame's pixels (the scene SDK, the GPU renderer, the
//! 2-D layer, the fonts) and of the versions of the libraries they draw with, for the render cache:
//! a studio whose drawing changed re-renders every chunk, as the TypeScript studio did when its
//! runtime changed.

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

/// The workspace's lock file.
const LOCK: &str = "../../Cargo.lock";
/// Dependencies that decide pixels (rasterisers, shader compiler, text shaping, picture decoders,
/// the scenes' maths): a name, or a prefix ending with `*`.
const DRAWING: &[&str] = &[
    "wgpu*",
    "naga*",
    "tiny-skia*",
    "harfrust",
    "skrifa",
    "read-fonts",
    "font-types",
    "image",
    "image-webp",
    "gif",
    "png",
    "zune-*",
    "libm",
];

/// `name version` of every locked package [`DRAWING`] names, in the lock file's (sorted) order.
///
/// # Panics
/// When a name matches nothing: the list would silently stop covering a renamed dependency.
fn drawing_versions(lock: &str) -> Vec<String> {
    let value = |line: &str, key: &str| {
        line.strip_prefix(key)
            .and_then(|v| v.strip_prefix(" = \""))
            .and_then(|v| v.strip_suffix('"'))
            .map(str::to_owned)
    };
    let mut packages = Vec::new();
    let mut name = String::new();
    for line in lock.lines() {
        if let Some(n) = value(line, "name") {
            name = n;
        } else if let Some(v) = value(line, "version") {
            packages.push((std::mem::take(&mut name), v));
        }
    }
    let matches = |pattern: &str, name: &str| {
        pattern.strip_suffix('*').map_or_else(|| pattern == name, |prefix| name.starts_with(prefix))
    };
    for p in DRAWING {
        assert!(packages.iter().any(|(n, _)| matches(p, n)), "{p}: not in Cargo.lock, update DRAWING in build.rs");
    }
    packages
        .into_iter()
        .filter(|(n, _)| DRAWING.iter().any(|p| matches(p, n)))
        .map(|(n, v)| format!("{n} {v}"))
        .collect()
}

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
    let lock = root.join(LOCK);
    println!("cargo:rerun-if-changed={}", lock.display());
    for v in drawing_versions(&std::fs::read_to_string(&lock).expect("the workspace's Cargo.lock")) {
        h.update(v.as_bytes());
        h.update([0]);
    }
    let hex = h.finalize().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    });
    println!("cargo:rustc-env=CHRONOPHONE_PIPELINE_HASH={}", &hex[..16]);
}
