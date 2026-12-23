//! What a frame costs, stage by stage: `cargo xtask bench <project> [--gpu auto|gpu|cpu] [--json]`.
//!
//! For each segment, the mean of a few frames around its middle, on one thread: the scene's own
//! code, the 3-D picture (scene, GPU and read-back), the 2-D layer. Then the encoder, on
//! consecutive pictures. A render overlaps these stages on several workers: its frame rate is what
//! `chronophone render` prints. The timeline must exist (`chronophone timeline --estimate`).

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use chronophone_core::project::{load_project, load_timeline};
use chronophone_core::{Error, Result};
use chronophone_render::encoder::{Codec, EncodeSettings, FrameEncoder, encoder_args};
use chronophone_render::stage::{self, Stage};
use chronophone_render::{Quality, stills};

/// Frames measured per segment, after `WARM_UP` more (pictures to decode, texts to lay out).
const FRAMES: u32 = 6;
const WARM_UP: u32 = 2;
/// Consecutive frames encoded, from the middle of the video.
const ENCODED: u32 = 45;

/// Runs `f`; returns its result and adds its duration (ms) to `total` when `counts`.
fn timed<T>(total: &mut f64, counts: bool, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    if counts {
        *total += start.elapsed().as_secs_f64() * 1000.0;
    }
    out
}

fn bench(project: &str, gpu: Option<&str>, json: bool) -> Result<()> {
    let project = load_project(project)?;
    let timeline = load_timeline(&project)?;
    let built = stage::build_scenes(&project)?;
    let library = chronophone_scenes::Library::open(&built.library).map_err(|e| Error::msg(e.to_string()))?;
    let config = stage::config(&project, &timeline);
    let gpu = chronophone_gfx::Gpu::new(stage::gpu_choice(gpu)?).map_err(|e| Error::msg(e.to_string()))?;
    let adapter = gpu.describe();
    let target = stage::target(&project, &gpu, 1.0);
    let mut logic = stage::instance(Arc::clone(&library), &config)?;
    let mut stage = Stage::new(library, &config, gpu, target)?;
    let mut ui = stills::ui_layer(&project, &timeline, stage.info().credits_scene.clone(), true)?;

    let fps = f64::from(project.capsule.format.fps);
    let mean = |total: f64| total / f64::from(FRAMES);
    let mut rows = Vec::new();
    for s in &timeline.segments {
        let (mut scene, mut picture, mut layer) = (0.0, 0.0, 0.0);
        for k in 0..WARM_UP + FRAMES {
            let t = f64::midpoint(s.t0, s.t1) + f64::from(k) / fps;
            let counts = k >= WARM_UP;
            timed(&mut scene, counts, || logic.frame(t).map(std::hint::black_box))
                .map_err(|e| Error::msg(e.to_string()))?;
            let mut image = timed(&mut picture, counts, || stage.render(t))?;
            timed(&mut layer, counts, || ui.paint_rgba(t, &mut image.data));
        }
        rows.push((s.spec.id.clone(), mean(scene), mean(picture), mean(layer)));
    }

    let pictures = (0..ENCODED)
        .map(|k| {
            let t = timeline.duration / 2.0 + f64::from(k) / fps;
            let mut image = stage.render(t)?;
            ui.paint_rgba(t, &mut image.data);
            Ok(image.data)
        })
        .collect::<Result<Vec<_>>>()?;
    let (_, quality, preset) = Quality::Final.preset();
    let encode = EncodeSettings {
        codec: Codec::X264,
        fps: project.capsule.format.fps,
        quality,
        preset,
        width: target.width,
        height: target.height,
    };
    let file = std::env::temp_dir().join(format!("chronophone-bench-{}.mp4", std::process::id()));
    let mut total = 0.0;
    let encoded = timed(&mut total, true, || {
        let mut encoder = FrameEncoder::spawn(&encoder_args(&encode, 1, "", &file))?;
        pictures.iter().try_for_each(|p| encoder.write(p))?;
        encoder.finish()
    });
    let _ = std::fs::remove_file(&file);
    encoded.map_err(Error::msg)?;
    let x264 = total / f64::from(ENCODED);

    if json {
        let segments: Vec<_> = rows
            .iter()
            .map(|(id, scene, picture, layer)| {
                serde_json::json!({"id": id, "sceneMs": scene, "pictureMs": picture, "layerMs": layer})
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "adapter": adapter, "width": target.width, "height": target.height,
                "segments": segments, "x264Ms": x264,
            })
        );
        return Ok(());
    }
    println!("{adapter}, {}×{}, ms par image", target.width, target.height);
    println!("{:<20}{:>10}{:>12}{:>12}", "segment", "scène", "image 3D", "calque 2D");
    for (id, scene, picture, layer) in &rows {
        println!("{id:<20}{scene:>10.2}{picture:>12.1}{layer:>12.1}");
    }
    println!("encodage x264 {preset}, un thread : {x264:.1}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let gpu = args.iter().position(|a| a == "--gpu").and_then(|i| args.get(i + 1)).map(String::as_str);
    let Some(project) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("usage : cargo xtask bench <projet> [--gpu auto|gpu|cpu] [--json]");
        return ExitCode::FAILURE;
    };
    match bench(project, gpu, args.iter().any(|a| a == "--json")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
