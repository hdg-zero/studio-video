//! Builds the project template's scenes with cargo, loads the library and renders a few frames:
//! the whole path a project's scenes take, end to end. The first run compiles the SDK into the
//! studio's cache (`~/.cache/studio-video/target`), later runs only the template.

#![allow(clippy::unreadable_literal)]

use std::path::Path;

use chronophone_scene_abi::{Config, Look, Segment, VisualKind};

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

fn segment(id: &str, t0: f64, t1: f64, voice: Option<f64>) -> Segment {
    Segment { id: id.into(), mood: "pulse".into(), t0, t1, voice, dur: t1 - t0 - 1.0, ..Segment::default() }
}

/// The template's segments, plus the credits.
pub fn template_config(width: u32, height: u32) -> Config {
    let segments = vec![
        segment("intro", 0.0, 6.0, Some(0.5)),
        segment("idee", 6.0, 14.0, Some(6.4)),
        segment("outro", 14.0, 20.0, Some(14.4)),
        segment("credits", 20.0, 26.0, None),
    ];
    Config {
        visuals: vec![VisualKind::None; segments.len()],
        segments,
        duration: 26.0,
        width,
        height,
        look: Look { background: 0x01030a, accent: 0xffb35c, fog_density: 0.015, bloom: 0.9, exposure: 1.1 },
        segment_clock: false,
    }
}

#[test]
fn builds_loads_and_renders_the_template() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/capsule");
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("modele");
    copy_dir(&root, &project);
    let built = chronophone_scenes::build(&project, &mut |l| eprintln!("{}", chronophone_scenes::strip_ansi(l)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let lib = chronophone_scenes::Library::open(&built.library).unwrap();
    let config = template_config(1280, 720);
    let handler: chronophone_scenes::HostHandler =
        Box::new(|req| chronophone_canvas2d::handle(req, &mut |m| eprintln!("{m}")));
    let mut instance = chronophone_scenes::Instance::new(lib, &config, handler).unwrap();
    assert_eq!(instance.info.scenes, ["intro", "idee", "outro"]);
    assert_eq!(instance.info.credits_scene.as_deref(), Some("outro"));
    assert!(instance.info.warnings.is_empty(), "{:?}", instance.info.warnings);

    let gpu = chronophone_gfx::Gpu::new(chronophone_gfx::GpuChoice::Auto).ok();
    let mut renderer = gpu.map(chronophone_gfx::Renderer::new);
    let dump = std::env::var("CHRONOPHONE_SCENES_DUMP").ok();
    for t in [3.0, 10.0, 17.0, 23.0] {
        let frame = instance.frame(t).unwrap();
        assert!(!frame.draws.is_empty(), "t={t}: nothing drawn");
        if let Some(r) = renderer.as_mut() {
            let target = chronophone_gfx::Target { width: 640, height: 360, pixel_ratio: 0.5, msaa: 4, exposure: 1.1 };
            let image = r.render(&frame, &target).unwrap();
            let lit = image.data.as_chunks::<4>().0.iter().filter(|p| p[0] > 40 || p[1] > 40 || p[2] > 40).count();
            assert!(lit > 100, "t={t}: the frame is almost black ({lit} lit pixels)");
            if let Some(d) = &dump {
                let file = std::fs::File::create(Path::new(d).join(format!("template-{t}.png"))).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
                enc.set_color(png::ColorType::Rgba);
                enc.write_header().unwrap().write_image_data(&image.data).unwrap();
            }
        }
    }
    // a panic in a scene comes back as an error, not a crash
    assert!(instance.frame(f64::NAN).is_ok() || instance.frame(1.0).is_ok());
}
