//! The ready-made shots against the TypeScript studio's (`tests/fixtures/visuals/oracle`, made by
//! `tests/fixtures/visuals/make-oracle.sh`): one segment of each kind (image, clip, title, quote,
//! figure, list, steps, bars, line, dates) in landscape and portrait, over black, while each
//! animates and once settled, plus the credits. The clip needs `ffmpeg` on the `PATH`.

use std::collections::HashSet;
use std::path::Path;

use chronophone_overlay::{OverlaySpec, Overlays, Visuals, frame_at};

const TIMES: [&str; 21] = [
    "1.6", "5.5", "7.6", "11.5", "13.6", "17.5", "19.6", "23.5", "25.6", "29.5", "31.6", "35.5", "37.6", "41.5",
    "43.6", "47.5", "49.6", "53.5", "55.6", "59.5", "61",
];
/// Mean absolute difference per channel (0–255): pictures are resampled by another filter.
const MAX_MEAN: f64 = 0.5;
/// Share of pixels differing by more than 24 on a channel.
const MAX_FAR: f64 = 0.008;

fn read_png(file: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).expect("oracle image")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut buf).expect("a frame");
    let channels = info.color_type.samples();
    let rgb = buf[..info.buffer_size()].chunks(channels).flat_map(|p| [p[0], p[1], p[2]]).collect();
    (info.width, info.height, rgb)
}

fn check(name: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/visuals");
    let capsule: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(name).join("capsule.json")).unwrap()).unwrap();
    let capsule = chronophone_core::capsule::parse_capsule(&capsule, "capsule.json").unwrap();
    let timeline: chronophone_core::timeline::Timeline =
        serde_json::from_str(&std::fs::read_to_string(dir.join(name).join("timeline.json")).unwrap()).unwrap();
    let frames = std::env::temp_dir().join(format!("chronophone-overlay-test-frames-{}", std::process::id()));
    let resolved = chronophone_overlay::media::resolve(&capsule, &dir.join("media"), &frames, true).unwrap();
    let own: HashSet<String> = capsule
        .segments
        .iter()
        .filter(|s| s.visual.as_ref().is_some_and(chronophone_overlay::visuals::own_headline))
        .map(|s| s.id.clone())
        .collect();
    let spec = OverlaySpec::from_capsule(&capsule, own);
    let mut warnings = Vec::new();
    let overlays = Overlays::new(&spec, &timeline, &mut |w| warnings.push(w.to_owned()));
    let mut visuals = Visuals::new(&spec, &capsule.language, &timeline, &resolved.media, &mut |w| {
        warnings.push(w.to_owned());
    });
    assert!(warnings.is_empty(), "{warnings:?}");
    let last = timeline.segments.iter().rev().find(|s| s.spec.id != "credits").map(|s| s.spec.id.clone());
    let source = last.filter(|id| visuals.has(id));
    let (w, h) = overlays.size();
    let mut failures = Vec::new();
    for t in TIMES {
        let (ow, oh, oracle) = read_png(&dir.join(format!("oracle/{name}/t{t}.png")));
        assert_eq!((ow, oh), (w, h), "{name} t={t}: frame size");
        let mut frame = tiny_skia::Pixmap::new(w, h).unwrap();
        frame.fill(tiny_skia::Color::BLACK);
        if let Some((id, info, credits)) = frame_at(&timeline, t.parse().unwrap(), source.as_deref()) {
            visuals.paint(&id, &info, credits, &mut frame);
        }
        let mut sum = 0u64;
        let mut far = 0usize;
        for (px, o) in frame.data().chunks(4).zip(oracle.chunks(3)) {
            let d = (0..3).map(|c| px[c].abs_diff(o[c])).collect::<Vec<_>>();
            sum += d.iter().map(|&v| u64::from(v)).sum::<u64>();
            far += usize::from(d.iter().any(|&v| v > 24));
        }
        let mean = sum as f64 / (f64::from(w) * f64::from(h) * 3.0);
        let far = far as f64 / (f64::from(w) * f64::from(h));
        eprintln!("{name} t={t}: mean {mean:.3}, > 24: {:.3} %", far * 100.0);
        if mean > MAX_MEAN || far > MAX_FAR {
            failures.push(format!("t={t}: mean {mean:.3}, > 24: {:.3} %", far * 100.0));
        }
    }
    let _ = std::fs::remove_dir_all(&frames);
    assert!(failures.is_empty(), "{name}: {failures:?}");
}

#[test]
fn landscape_shots_match_the_oracle() {
    check("landscape");
}

#[test]
fn portrait_shots_match_the_oracle() {
    check("portrait");
}
