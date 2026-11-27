//! Paints the overlays of a project at given times over black, for comparisons:
//! `cargo run -p studio-overlay --example overlay_still -- <capsule.json> <timeline.json> <out dir> <t>...`

use std::collections::HashSet;

use studio_overlay::{OverlaySpec, Overlays};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [capsule, timeline, out, times @ ..] = args.as_slice() else {
        eprintln!("usage: overlay_still <capsule.json> <timeline.json> <out dir> <t>...");
        std::process::exit(2);
    };
    let capsule: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(capsule).unwrap()).unwrap();
    let capsule = studio_core::capsule::parse_capsule(&capsule, "capsule.json").unwrap();
    let timeline: studio_core::timeline::Timeline =
        serde_json::from_str(&std::fs::read_to_string(timeline).unwrap()).unwrap();
    let spec = OverlaySpec::from_capsule(&capsule, HashSet::new());
    let mut overlays = Overlays::new(&spec, &timeline, &mut |w| eprintln!("warning: {w}"));
    let (w, h) = overlays.size();
    std::fs::create_dir_all(out).unwrap();
    for t in times {
        let mut frame = tiny_skia::Pixmap::new(w, h).unwrap();
        frame.fill(tiny_skia::Color::BLACK);
        let start = std::time::Instant::now();
        overlays.paint(t.parse().unwrap(), &mut frame);
        eprintln!("t={t}: {:?}", start.elapsed());
        frame.save_png(format!("{out}/t{t}.png")).unwrap();
    }
}
