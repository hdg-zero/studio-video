//! `chronophone stills`: a few frames as PNG and a contact sheet, to check the framing, with the 3-D
//! layer, the 2-D layer or both.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chronophone_core::log::{self, Progress};
use chronophone_core::project::{Project, load_timeline};
use chronophone_core::timeline::Timeline;
use chronophone_core::{Error, Result};

use crate::stage::{self, Stage, js_number};

/// One time per segment: the middle of its voice (or of the segment when silent).
fn segment_times(timeline: &Timeline) -> Vec<f64> {
    timeline
        .segments
        .iter()
        .map(|s| {
            // `(a + b) / 2` as the TypeScript studio, not `f64::midpoint`
            #[allow(clippy::manual_midpoint)]
            let t = s.voice.map_or((s.t0 + s.t1) / 2.0, |v| v + s.dur / 2.0);
            chronophone_core::js::math_round(t * 10.0) / 10.0
        })
        .collect()
}

fn write_png(file: &Path, image: &chronophone_gfx::Image) -> Result<()> {
    let tmp = file.with_extension("png.part");
    let f = std::fs::File::create(&tmp).map_err(|e| Error::msg(format!("{}: {e}", tmp.display())))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), image.width, image.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_compression(png::Compression::Fast);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&image.data))
        .map_err(|e| Error::msg(format!("{}: {e}", file.display())))?;
    std::fs::rename(&tmp, file).map_err(|e| Error::msg(format!("{}: {e}", file.display())))
}

/// The layers `chronophone stills` paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layers {
    /// The scenes only.
    ThreeD,
    /// The ready-made shots and the overlays, over black.
    Ui,
    /// Everything, as the video shows it.
    All,
}

/// `--layer 3d|ui|all`.
pub fn layers_choice(value: Option<&str>) -> Result<Layers> {
    match value.unwrap_or("all") {
        "3d" => Ok(Layers::ThreeD),
        "ui" => Ok(Layers::Ui),
        "all" => Ok(Layers::All),
        other => Err(Error::msg(format!("--layer must be 3d, ui or all (got \"{other}\")"))),
    }
}

/// The 2-D layer of `project`; `credits_source` as the scene library decided.
pub fn ui_layer(
    project: &Project,
    timeline: &Timeline,
    credits_source: Option<String>,
    strict: bool,
) -> Result<chronophone_overlay::Ui> {
    let styles = stage::project_styles(project)?;
    chronophone_overlay::Ui::new(
        &project.capsule,
        timeline,
        &styles,
        &project.paths.media,
        &project.paths.frames,
        credits_source,
        strict,
        &mut |w| log::warn(w),
    )
    .map_err(Error::msg)
}

/// Renders `layers` at `times` (default: one per segment) into `.studio/stills`, then the contact
/// sheet; returns the image files and the sheet.
pub fn render_stills(
    project: &Project,
    times: &[f64],
    layers: Layers,
    gpu: chronophone_gfx::GpuChoice,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<(Vec<PathBuf>, PathBuf)> {
    let timeline = load_timeline(project)?;
    let times = if times.is_empty() { segment_times(&timeline) } else { times.to_vec() };
    let mut stage = if layers == Layers::Ui {
        None
    } else {
        let built = stage::build_scenes(project)?;
        let library = chronophone_scenes::Library::open(&built.library).map_err(|e| Error::msg(e.to_string()))?;
        let gpu = chronophone_gfx::Gpu::new(gpu).map_err(|e| Error::msg(e.to_string()))?;
        log::debug(&format!("adaptateur : {}", gpu.describe()));
        let target = stage::target(project, &gpu, 1.0);
        let stage = Stage::new(library, &stage::config(project, &timeline), Arc::clone(&gpu), target)?;
        stage.info().warnings.iter().for_each(|w| log::warn(w));
        Some(stage)
    };
    let mut ui = if layers == Layers::ThreeD {
        None
    } else {
        let source = stage.as_ref().and_then(|s| s.info().credits_scene.clone());
        Some(ui_layer(project, &timeline, source, true)?)
    };
    let format = &project.capsule.format;
    let dir = &project.paths.stills;
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::msg(format!("{}: {e}", dir.display()))),
    }
    std::fs::create_dir_all(dir).map_err(|e| Error::msg(format!("{}: {e}", dir.display())))?;
    let mut files = Vec::new();
    let progress = |done: usize| {
        log::progress(Progress {
            task: "stills".into(),
            done: done as u64,
            total: times.len() as u64,
            rate: None,
            eta: None,
            unit: Some("images".into()),
        });
    };
    for (i, &t) in times.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(Error::Aborted);
        }
        progress(i);
        let image = match (&mut stage, &mut ui) {
            (Some(stage), ui) => {
                let mut image = stage.render(t)?;
                if let Some(ui) = ui
                    && !ui.paint_rgba(t, &mut image.data)
                {
                    let (w, h) = ui.size();
                    return Err(Error::msg(format!(
                        "image 3-D de {}×{}, calque 2-D de {w}×{h}",
                        image.width, image.height
                    )));
                }
                image
            }
            (None, Some(ui)) => {
                let (width, height) = ui.size();
                chronophone_gfx::Image { width, height, data: ui.paint_black(t) }
            }
            (None, None) => unreachable!("at least one layer"),
        };
        let file = dir.join(format!("t{}.png", js_number(t)));
        write_png(&file, &image)?;
        files.push(file);
    }
    progress(times.len());
    let sheet = project.paths.work.join("contact_sheet.png");
    contact_sheet(&files, &sheet, format.width, format.height)?;
    Ok((files, sheet))
}

/// An `xstack` contact sheet: 2 columns of 640 px for 16:9, 4 columns of 360 px for 9:16.
pub(crate) fn contact_sheet(images: &[PathBuf], output: &Path, width: u64, height: u64) -> Result<()> {
    if images.is_empty() {
        return Err(Error::msg("no image for the contact sheet"));
    }
    let (w, h, cols) = if height > width { (360, 640, 4) } else { (640, 360, 2) };
    let scaled: Vec<String> = (0..images.len())
        .map(|i| format!("[{i}]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:-1:-1[v{i}]"))
        .collect();
    let layout: Vec<String> = (0..images.len()).map(|i| format!("{}_{}", (i % cols) * w, (i / cols) * h)).collect();
    let pads = (0..images.len()).map(|i| format!("[v{i}]")).collect::<Vec<_>>().concat();
    let graph = if images.len() == 1 {
        scaled[0].replace("[v0]", "")
    } else {
        format!("{};{pads}xstack=inputs={}:layout={}:fill=black", scaled.join(";"), images.len(), layout.join("|"))
    };
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into()];
    for f in images {
        args.push("-i".into());
        args.push(f.to_string_lossy().into_owned());
    }
    args.extend(["-filter_complex".into(), graph, output.to_string_lossy().into_owned()]);
    let status =
        std::process::Command::new("ffmpeg").args(&args).status().map_err(|e| Error::msg(format!("ffmpeg: {e}")))?;
    if status.success() { Ok(()) } else { Err(Error::msg(format!("ffmpeg a échoué ({status})"))) }
}
