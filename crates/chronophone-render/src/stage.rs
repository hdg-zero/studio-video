//! The pictures of a frame: the scene library (built by `chronophone build`) drawn on the GPU, under
//! the 2-D layer (ready-made shots and overlays, `chronophone-overlay`).

use std::sync::Arc;
use std::time::Instant;

use chronophone_core::log;
use chronophone_core::project::Project;
use chronophone_core::timeline::Timeline;
use chronophone_core::{Error, Result};
use chronophone_scene_abi as abi;

/// Compiles the project's scenes; returns the library to load.
pub fn build_scenes(project: &Project) -> Result<chronophone_scenes::Built> {
    let started = Instant::now();
    log::step(&format!("compilation des scènes de {}", project.name));
    let built = chronophone_scenes::build(&project.paths.root, &mut |rendered| {
        log::debug(&chronophone_scenes::strip_ansi(rendered));
    })
    .map_err(|e| Error::msg(e.to_string()))?;
    for w in &built.warnings {
        let at = match (&w.file, w.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: "),
            _ => String::new(),
        };
        let first = chronophone_scenes::strip_ansi(&w.rendered);
        log::warn(&format!("{at}{}", first.lines().next().unwrap_or_default()));
    }
    log::ok(&format!(
        "scènes compilées en {:.1} s : {}",
        started.elapsed().as_secs_f64(),
        chronophone_core::js::path::text(&built.library)
    ));
    Ok(built)
}

fn hex(css: &str) -> u32 {
    u32::from_str_radix(css.trim_start_matches('#'), 16).unwrap_or(0)
}

/// CSS layout size (`layoutOf`).
pub fn layout(project: &Project) -> (u32, u32) {
    let f = &project.capsule.format;
    let w = chronophone_core::js::math_round(f.width as f64 / f.pixel_ratio) as u32;
    let h = chronophone_core::js::math_round(f.height as f64 / f.pixel_ratio) as u32;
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
                chronophone_core::capsule::VisualSpec::Image { fit, .. }
                | chronophone_core::capsule::VisualSpec::Video { fit, .. },
            ) if fit == "cover" => abi::VisualKind::Opaque,
            // they paint the whole frame: no 3-D scene under them
            Some(
                chronophone_core::capsule::VisualSpec::Gradient { .. }
                | chronophone_core::capsule::VisualSpec::Pattern { .. },
            ) => abi::VisualKind::Opaque,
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
        segment_clock: project.capsule.timing.clock == chronophone_core::capsule::Clock::Segment,
    }
}

/// `--gpu auto|gpu|cpu`.
pub fn gpu_choice(value: Option<&str>) -> Result<chronophone_gfx::GpuChoice> {
    match value.unwrap_or("auto") {
        "auto" => Ok(chronophone_gfx::GpuChoice::Auto),
        "gpu" => Ok(chronophone_gfx::GpuChoice::Gpu),
        "cpu" => Ok(chronophone_gfx::GpuChoice::Cpu),
        other => Err(Error::msg(format!("--gpu must be auto, gpu or cpu (got \"{other}\")"))),
    }
}

/// The project's `styles.css`, or nothing.
pub fn project_styles(project: &Project) -> Result<String> {
    match std::fs::read_to_string(&project.paths.styles) {
        Ok(css) => Ok(css),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(Error::msg(format!("{}: {e}", project.paths.styles.display()))),
    }
}

/// The scenes of one worker, ready to render frames.
pub struct Stage {
    instance: chronophone_scenes::Instance,
    renderer: chronophone_gfx::Renderer,
    target: chronophone_gfx::Target,
}

/// A frame's time for the messages (as JavaScript prints numbers).
pub fn js_number(t: f64) -> String {
    ryu_js::Buffer::new().format(t).to_owned()
}

/// The render target of `project` at `scale` times its pixel ratio (a draft is smaller); no MSAA on
/// a software rasteriser, as the TypeScript studio.
pub fn target(project: &Project, gpu: &chronophone_gfx::Gpu, scale: f64) -> chronophone_gfx::Target {
    let look = &project.capsule.look;
    let format = &project.capsule.format;
    let (w, h) = layout(project);
    let ratio = format.pixel_ratio * scale;
    // even sizes, as yuv420p needs (`Math.round(w * ratio / 2) * 2`)
    let even = |x: u32| (chronophone_core::js::math_round(f64::from(x) * ratio / 2.0) * 2.0) as u32;
    let (width, height) = if scale == 1.0 { (format.width as u32, format.height as u32) } else { (even(w), even(h)) };
    chronophone_gfx::Target {
        width,
        height,
        pixel_ratio: ratio as f32,
        msaa: if gpu.is_software() { 0 } else { look.msaa },
        exposure: look.exposure as f32,
    }
}

impl Stage {
    /// One instance of `library` on `gpu`, drawing into `target`.
    pub fn new(
        library: Arc<chronophone_scenes::Library>,
        config: &abi::Config,
        gpu: Arc<chronophone_gfx::Gpu>,
        target: chronophone_gfx::Target,
    ) -> Result<Self> {
        let instance = instance(library, config)?;
        let mut renderer = chronophone_gfx::Renderer::new(gpu);
        renderer.set_shaders(&instance.info.shaders);
        renderer.take_warnings().iter().for_each(|w| log::warn(w));
        Ok(Self { instance, renderer, target })
    }

    /// Draws into a frame of another size (the preview takes the 2-D layer's size).
    pub fn resize(&mut self, width: u32, height: u32) {
        self.target.width = width;
        self.target.height = height;
    }

    /// What the library reported.
    pub fn info(&self) -> &abi::CapsuleInfo {
        &self.instance.info
    }

    /// The scenes at `t`, as an RGBA picture of the target's size.
    pub fn render(&mut self, t: f64) -> Result<chronophone_gfx::Image> {
        let at = |e: &dyn std::fmt::Display| Error::msg(format!("t={}: {e}", js_number(t)));
        let frame = self.instance.frame(t).map_err(|e| at(&e))?;
        let image = self.renderer.render(&frame, &self.target).map_err(|e| at(&e))?;
        self.renderer.take_warnings().iter().for_each(|w| log::warn(&format!("t={}: {w}", js_number(t))));
        Ok(image)
    }
}

/// The capsule built by `library` (setup and every scene), without a GPU.
pub fn instance(
    library: Arc<chronophone_scenes::Library>,
    config: &abi::Config,
) -> Result<chronophone_scenes::Instance> {
    let handler: chronophone_scenes::HostHandler =
        Box::new(|req| chronophone_canvas2d::handle(req, &mut |m| log::warn(m)));
    chronophone_scenes::Instance::new(library, config, handler).map_err(|e| Error::msg(e.to_string()))
}
