//! The overlays against the TypeScript studio's (`tests/fixtures/oracle`, made by
//! `tests/fixtures/make-oracle.sh`): a landscape capsule with line subtitles and a portrait one
//! with word-by-word subtitles, over black, at instants covering the title card, the labels,
//! the headlines, the subtitles, the closing line, the credits and the dips; then again with
//! `styled.css` as the project's `styles.css`.

use std::collections::HashSet;
use std::path::Path;

use chronophone_overlay::{OverlaySpec, Overlays};

const TIMES: [&str; 7] = ["3", "5", "14", "20", "28", "34.2", "38"];
/// Mean absolute difference per channel (0–255).
const MAX_MEAN: f64 = 0.25;
/// Share of pixels differing by more than 24 on a channel.
const MAX_FAR: f64 = 0.003;

fn read_png(file: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).expect("oracle image")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut buf).expect("a frame");
    let channels = info.color_type.samples();
    let rgb = buf[..info.buffer_size()].chunks(channels).flat_map(|p| [p[0], p[1], p[2]]).collect();
    (info.width, info.height, rgb)
}

fn check(name: &str, styled: bool) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let capsule: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(name).join("capsule.json")).unwrap()).unwrap();
    let capsule = chronophone_core::capsule::parse_capsule(&capsule, "capsule.json").unwrap();
    let timeline: chronophone_core::timeline::Timeline =
        serde_json::from_str(&std::fs::read_to_string(dir.join(name).join("timeline.json")).unwrap()).unwrap();
    let mut spec = OverlaySpec::from_capsule(&capsule, HashSet::new());
    let mut warnings = Vec::new();
    if styled {
        let css = std::fs::read_to_string(dir.join("styled.css")).unwrap();
        spec.styles = chronophone_overlay::styles::Styles::new(&css, &mut |w| warnings.push(w.to_owned()));
    }
    let oracle_dir = if styled { format!("{name}-styled") } else { name.to_owned() };
    let mut overlays = Overlays::new(&spec, &timeline, &mut |w| warnings.push(w.to_owned()));
    assert!(warnings.is_empty(), "{warnings:?}");
    let (w, h) = overlays.size();
    let mut failures = Vec::new();
    for t in TIMES {
        let (ow, oh, oracle) = read_png(&dir.join(format!("oracle/{oracle_dir}/t{t}.png")));
        assert_eq!((ow, oh), (w, h), "{name} t={t}: frame size");
        let mut frame = tiny_skia::Pixmap::new(w, h).unwrap();
        frame.fill(tiny_skia::Color::BLACK);
        overlays.paint(t.parse().unwrap(), &mut frame);
        let mut sum = 0u64;
        let mut far = 0usize;
        for (px, o) in frame.data().chunks(4).zip(oracle.chunks(3)) {
            let d = (0..3).map(|c| px[c].abs_diff(o[c])).collect::<Vec<_>>();
            sum += d.iter().map(|&v| u64::from(v)).sum::<u64>();
            far += usize::from(d.iter().any(|&v| v > 24));
        }
        let mean = sum as f64 / (f64::from(w) * f64::from(h) * 3.0);
        let far = far as f64 / (f64::from(w) * f64::from(h));
        eprintln!("{oracle_dir} t={t}: mean {mean:.3}, > 24: {:.3} %", far * 100.0);
        if mean > MAX_MEAN || far > MAX_FAR {
            failures.push(format!("t={t}: mean {mean:.3}, > 24: {:.3} %", far * 100.0));
        }
    }
    assert!(failures.is_empty(), "{oracle_dir}: {failures:?}");
}

#[test]
fn landscape_matches_the_oracle() {
    check("landscape", false);
}

#[test]
fn landscape_with_project_styles_matches_the_oracle() {
    check("landscape", true);
}

#[test]
fn portrait_matches_the_oracle() {
    check("portrait", false);
}

#[test]
fn portrait_with_project_styles_matches_the_oracle() {
    check("portrait", true);
}
