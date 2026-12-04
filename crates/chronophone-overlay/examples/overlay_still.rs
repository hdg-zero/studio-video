//! Paints the overlays (or, with `--visuals`, the ready-made shots only) of a project at given
//! times over black, for comparisons with the TypeScript studio:
//! `cargo run -p chronophone-overlay --example overlay_still -- [--visuals] <project dir> <timeline.json> <out dir> <t>...`
//!
//! The project directory holds `capsule.json` and, for the shots, `media/`.

use std::collections::HashSet;
use std::path::Path;

use chronophone_overlay::{OverlaySpec, Overlays, Visuals, frame_at};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let visuals_only = args.first().is_some_and(|a| a == "--visuals");
    if visuals_only {
        args.remove(0);
    }
    let [project, timeline, out, times @ ..] = args.as_slice() else {
        eprintln!("usage: overlay_still [--visuals] <project dir> <timeline.json> <out dir> <t>...");
        std::process::exit(2);
    };
    let project = Path::new(project);
    let capsule: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(project.join("capsule.json")).unwrap()).unwrap();
    let capsule = chronophone_core::capsule::parse_capsule(&capsule, "capsule.json").unwrap();
    let timeline: chronophone_core::timeline::Timeline =
        serde_json::from_str(&std::fs::read_to_string(timeline).unwrap()).unwrap();
    let frames = std::env::temp_dir().join("chronophone-overlay-frames");
    let resolved = chronophone_overlay::media::resolve(&capsule, &project.join("media"), &frames, true).unwrap();
    let own: HashSet<String> = capsule
        .segments
        .iter()
        .filter(|s| s.visual.as_ref().is_some_and(chronophone_overlay::visuals::own_headline))
        .map(|s| s.id.clone())
        .collect();
    let spec = OverlaySpec::from_capsule(&capsule, own);
    let warn = &mut |w: &str| eprintln!("warning: {w}");
    let mut overlays = Overlays::new(&spec, &timeline, warn);
    let mut visuals = Visuals::new(&spec, &capsule.language, &timeline, &resolved.media, warn);
    let last = timeline.segments.iter().rev().find(|s| s.spec.id != "credits").map(|s| s.spec.id.clone());
    let source = last.filter(|id| visuals.has(id));
    let (w, h) = overlays.size();
    std::fs::create_dir_all(out).unwrap();
    for t in times {
        let t_value: f64 = t.parse().unwrap();
        let mut frame = tiny_skia::Pixmap::new(w, h).unwrap();
        frame.fill(tiny_skia::Color::BLACK);
        let start = std::time::Instant::now();
        if let Some((id, info, credits)) = frame_at(&timeline, t_value, source.as_deref()) {
            visuals.paint(&id, &info, credits, &mut frame);
        }
        if !visuals_only {
            overlays.paint(t_value, &mut frame);
        }
        eprintln!("t={t}: {:?}", start.elapsed());
        frame.save_png(format!("{out}/t{t}.png")).unwrap();
    }
}
