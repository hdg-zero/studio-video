//! The pictures: `studio build` (compiling the scenes) and `studio stills`, the 3-D layer
//! (scenes on the GPU) under the 2-D one (ready-made shots and overlays, `studio-overlay`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use studio_core::log::{self, Progress};
use studio_core::project::{Project, load_timeline};
use studio_core::timeline::Timeline;
use studio_core::{Error, Result};
use studio_scene_abi as abi;

/// Compiles the project's scenes; returns the library to load.
pub fn build_scenes(project: &Project) -> Result<studio_scenes::Built> {
    let started = Instant::now();
    log::step(&format!("compilation des scènes de {}", project.name));
    let built = studio_scenes::build(&project.paths.root, &mut |rendered| {
        log::debug(&studio_scenes::strip_ansi(rendered));
    })
    .map_err(|e| Error::msg(e.to_string()))?;
    for w in &built.warnings {
        let at = match (&w.file, w.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: "),
            _ => String::new(),
        };
        let first = studio_scenes::strip_ansi(&w.rendered);
        log::warn(&format!("{at}{}", first.lines().next().unwrap_or_default()));
    }
    log::ok(&format!(
        "scènes compilées en {:.1} s : {}",
        started.elapsed().as_secs_f64(),
        studio_core::js::path::text(&built.library)
    ));
    Ok(built)
}

fn hex(css: &str) -> u32 {
    u32::from_str_radix(css.trim_start_matches('#'), 16).unwrap_or(0)
}

/// CSS layout size (`layoutOf`).
pub fn layout(project: &Project) -> (u32, u32) {
    let f = &project.capsule.format;
    let w = studio_core::js::math_round(f.width as f64 / f.pixel_ratio) as u32;
    let h = studio_core::js::math_round(f.height as f64 / f.pixel_ratio) as u32;
    (w, h)
}

/// What the scene library is built with.
pub fn config(project: &Project, timeline: &Timeline) -> abi::Config {
    let (width, height) = layout(project);
    let look = &project.capsule.look;
    let visuals = timeline
        .segments
        .iter()
        .map(|s| match &s.spec.visual {
            None => abi::VisualKind::None,
            Some(
                studio_core::capsule::VisualSpec::Image { fit, .. }
                | studio_core::capsule::VisualSpec::Video { fit, .. },
            ) if fit == "cover" => abi::VisualKind::Opaque,
            Some(_) => abi::VisualKind::Overlay,
        })
        .collect();
    abi::Config {
        segments: timeline
            .segments
            .iter()
            .map(|s| abi::Segment {
                id: s.spec.id.clone(),
                mood: s.spec.mood.clone(),
                label: s.spec.label.clone(),
                key: s.spec.key.clone(),
                text: s.spec.text.clone(),
                dur: s.dur,
                t0: s.t0,
                voice: s.voice,
                t1: s.t1,
            })
            .collect(),
        duration: timeline.duration,
        width,
        height,
        visuals,
        look: abi::Look {
            background: hex(&look.background),
            accent: hex(&look.accent),
            fog_density: look.fog_density,
            bloom: look.bloom,
            exposure: look.exposure,
        },
    }
}

/// One time per segment: the middle of its voice (or of the segment when silent).
fn segment_times(timeline: &Timeline) -> Vec<f64> {
    timeline
        .segments
        .iter()
        .map(|s| {
            // `(a + b) / 2` as the TypeScript studio, not `f64::midpoint`
            #[allow(clippy::manual_midpoint)]
            let t = s.voice.map_or((s.t0 + s.t1) / 2.0, |v| v + s.dur / 2.0);
            studio_core::js::math_round(t * 10.0) / 10.0
        })
        .collect()
}

fn js_number(t: f64) -> String {
    ryu_js::Buffer::new().format(t).to_owned()
}

/// `--gpu auto|gpu|cpu`.
pub fn gpu_choice(value: Option<&str>) -> Result<studio_gfx::GpuChoice> {
    match value.unwrap_or("auto") {
        "auto" => Ok(studio_gfx::GpuChoice::Auto),
        "gpu" => Ok(studio_gfx::GpuChoice::Gpu),
        "cpu" => Ok(studio_gfx::GpuChoice::Cpu),
        other => Err(Error::msg(format!("--gpu must be auto, gpu or cpu (got \"{other}\")"))),
    }
}

fn write_png(file: &Path, image: &studio_gfx::Image) -> Result<()> {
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

/// The layers `studio stills` paints.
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
) -> Result<studio_overlay::Ui> {
    let styles = match std::fs::read_to_string(&project.paths.styles) {
        Ok(css) => css,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(Error::msg(format!("{}: {e}", project.paths.styles.display()))),
    };
    studio_overlay::Ui::new(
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

/// The scenes, ready to render frames.
struct Stage {
    instance: studio_scenes::Instance,
    renderer: studio_gfx::Renderer,
    target: studio_gfx::Target,
}

impl Stage {
    fn new(project: &Project, timeline: &Timeline, gpu: studio_gfx::GpuChoice) -> Result<Self> {
        let built = build_scenes(project)?;
        let library = studio_scenes::Library::open(&built.library).map_err(|e| Error::msg(e.to_string()))?;
        let config = config(project, timeline);
        let handler: studio_scenes::HostHandler = Box::new(|req| studio_canvas2d::handle(req, &mut |m| log::warn(m)));
        let instance =
            studio_scenes::Instance::new(library, &config, handler).map_err(|e| Error::msg(e.to_string()))?;
        instance.info.warnings.iter().for_each(|w| log::warn(w));
        let gpu = studio_gfx::Gpu::new(gpu).map_err(|e| Error::msg(e.to_string()))?;
        log::debug(&format!("adaptateur : {}", gpu.describe()));
        let look = &project.capsule.look;
        let format = &project.capsule.format;
        // as the TypeScript studio: no MSAA on a software rasteriser
        let msaa = if gpu.is_software() { 0 } else { look.msaa };
        let target = studio_gfx::Target {
            width: format.width as u32,
            height: format.height as u32,
            pixel_ratio: format.pixel_ratio as f32,
            msaa,
            exposure: look.exposure as f32,
        };
        Ok(Self { instance, renderer: studio_gfx::Renderer::new(gpu), target })
    }

    fn render(&mut self, t: f64) -> Result<studio_gfx::Image> {
        let at = |e: &dyn std::fmt::Display| Error::msg(format!("t={}: {e}", js_number(t)));
        let frame = self.instance.frame(t).map_err(|e| at(&e))?;
        let image = self.renderer.render(&frame, &self.target).map_err(|e| at(&e))?;
        self.renderer.take_warnings().iter().for_each(|w| log::warn(&format!("t={}: {w}", js_number(t))));
        Ok(image)
    }
}

/// Renders `layers` at `times` (default: one per segment) into `.studio/stills`, then the contact
/// sheet; returns the image files and the sheet.
pub fn render_stills(
    project: &Project,
    times: &[f64],
    layers: Layers,
    gpu: studio_gfx::GpuChoice,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<(Vec<PathBuf>, PathBuf)> {
    let timeline = load_timeline(project)?;
    let times = if times.is_empty() { segment_times(&timeline) } else { times.to_vec() };
    let mut stage = if layers == Layers::Ui { None } else { Some(Stage::new(project, &timeline, gpu)?) };
    let mut ui = if layers == Layers::ThreeD {
        None
    } else {
        let source = stage.as_ref().and_then(|s| s.instance.info.credits_scene.clone());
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
                studio_gfx::Image { width, height, data: ui.paint_black(t) }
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
fn contact_sheet(images: &[PathBuf], output: &Path, width: u64, height: u64) -> Result<()> {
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
