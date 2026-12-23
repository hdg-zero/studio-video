//! The shots without text (`gradient`, `pattern`): they cover the whole frame, move with time
//! (unless still), and follow the project's colours when they set none.
//! `CHRONOPHONE_SHOTS=<dir>` writes a PNG of each.

use std::collections::{HashMap, HashSet};

use chronophone_overlay::{OverlaySpec, Visuals, frame_at};

fn capsule(
    visuals: &[serde_json::Value],
) -> (chronophone_core::capsule::Capsule, chronophone_core::timeline::Timeline) {
    let segments: Vec<_> = visuals
        .iter()
        .enumerate()
        .map(|(i, v)| serde_json::json!({"id": format!("s{i}"), "text": "x", "visual": v}))
        .collect();
    let raw = serde_json::json!({
        "title": "T",
        "format": {"width": 640, "height": 360, "pixelRatio": 0.5},
        "look": {"background": "#102030", "accent": "#ffb35c"},
        "segments": segments,
    });
    let capsule = chronophone_core::capsule::parse_capsule(&raw, "capsule.json").expect("a valid capsule");
    let timed: Vec<_> = capsule
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut v = serde_json::to_value(s).unwrap();
            let t0 = i as f64 * 10.0;
            v["dur"] = 8.0.into();
            v["t0"] = t0.into();
            v["voice"] = (t0 + 1.0).into();
            v["t1"] = (t0 + 10.0).into();
            v
        })
        .collect();
    let timeline =
        serde_json::from_value(serde_json::json!({"duration": visuals.len() as f64 * 10.0, "segments": timed}))
            .expect("a timeline");
    (capsule, timeline)
}

fn frame(visuals: &mut Visuals, timeline: &chronophone_core::timeline::Timeline, t: f64) -> tiny_skia::Pixmap {
    let mut frame = tiny_skia::Pixmap::new(1280, 720).unwrap();
    let (id, info, credits) = frame_at(timeline, t, None).unwrap();
    visuals.paint(&id, &info, credits, &mut frame);
    frame
}

#[test]
fn shots_without_text_cover_and_move() {
    let shots = [
        serde_json::json!({"type": "gradient"}),
        serde_json::json!({"type": "gradient", "colors": ["#ff0000", "#00ff00", "#0000ff"], "angle": 90, "motion": "pulse"}),
        serde_json::json!({"type": "gradient", "motion": "still"}),
        serde_json::json!({"type": "pattern", "pattern": "grid"}),
        serde_json::json!({"type": "pattern", "pattern": "dots", "color": "#7fd1ff"}),
        serde_json::json!({"type": "pattern", "pattern": "lines", "background": "#200010"}),
        serde_json::json!({"type": "pattern", "pattern": "waves", "speed": 2}),
        serde_json::json!({"type": "pattern", "pattern": "rings"}),
    ];
    let (capsule, timeline) = capsule(&shots);
    let spec = OverlaySpec::from_capsule(&capsule, HashSet::new());
    let mut warnings = Vec::new();
    let mut visuals = Visuals::new(&spec, "fr", &timeline, &HashMap::new(), &mut |w| warnings.push(w.to_owned()));
    assert!(warnings.is_empty(), "{warnings:?}");
    let out = std::env::var_os("CHRONOPHONE_SHOTS").map(std::path::PathBuf::from);
    for (i, shot) in shots.iter().enumerate() {
        let t0 = i as f64 * 10.0;
        let a = frame(&mut visuals, &timeline, t0 + 2.0);
        let b = frame(&mut visuals, &timeline, t0 + 4.5);
        assert!(a.pixels().iter().all(|p| p.alpha() == 255), "{shot}: covers the frame");
        let still = shot["motion"] == "still";
        assert_eq!(a.data() == b.data(), still, "{shot}: moves unless still");
        if let Some(dir) = &out {
            a.save_png(dir.join(format!("shot{i}.png"))).unwrap();
        }
    }
    // without colours: from the project's background (top left at 135°) to its accent
    let a = frame(&mut visuals, &timeline, 23.0);
    let (start, end) = (a.pixel(200, 120).unwrap(), a.pixel(1080, 600).unwrap());
    assert!(start.blue() > start.red() && start.red() < 0x40, "background: {start:?}");
    assert!(end.red() > 0x90 && end.red() > end.blue(), "accent: {end:?}");
}

/// [`chronophone_overlay::covers`] lets the renderer skip the 3-D picture: what is behind must not
/// show, even around a contained picture or through a transparent one.
#[test]
fn covering_shots_hide_what_is_behind() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("logo.png");
    let mut logo = tiny_skia::Pixmap::new(300, 500).unwrap();
    logo.fill(tiny_skia::Color::from_rgba8(200, 180, 20, 90));
    logo.save_png(&file).unwrap();
    let shots = [
        serde_json::json!({"type": "image", "src": "logo.png", "motion": "pan-left"}),
        serde_json::json!({"type": "image", "src": "logo.png", "fit": "contain", "motion": "zoom-out"}),
        serde_json::json!({"type": "gradient"}),
        serde_json::json!({"type": "pattern", "pattern": "dots"}),
        serde_json::json!({"type": "title", "text": "T"}),
    ];
    let (capsule, timeline) = capsule(&shots);
    let spec = OverlaySpec::from_capsule(&capsule, HashSet::new());
    let media: HashMap<_, _> =
        (0..2).map(|i| (format!("s{i}"), chronophone_overlay::Media::Image(file.clone()))).collect();
    let mut visuals = Visuals::new(&spec, "fr", &timeline, &media, &mut |w| panic!("{w}"));
    for (i, s) in timeline.segments.iter().enumerate() {
        let (id, info, credits) = frame_at(&timeline, i as f64 * 10.0 + 3.0, None).unwrap();
        let mut over = |color: tiny_skia::Color| {
            let mut frame = tiny_skia::Pixmap::new(1280, 720).unwrap();
            frame.fill(color);
            visuals.paint(&id, &info, credits, &mut frame);
            frame
        };
        let same = over(tiny_skia::Color::BLACK).data() == over(tiny_skia::Color::WHITE).data();
        assert_eq!(same, s.spec.visual.as_ref().is_some_and(chronophone_overlay::covers), "{}", shots[i]);
    }
    let covered = chronophone_overlay::covered_segments(&capsule, &timeline, None);
    assert_eq!(covered, ["s0", "s1", "s2", "s3"].map(str::to_owned).into());
}
