//! The production steps as plain functions of (project, options, cancellation), so the CLI
//! commands and the web UI's job queue run exactly the same code (`core/actions.ts`).

use chronophone_core::log;
use chronophone_core::project::Project;
use chronophone_core::{Error, Result, steps};
use chronophone_protocol::{ActionKind, ActionOptions, ActionResult};
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

/// Runs one step of `project`.
pub async fn run_action(
    project: Project,
    kind: ActionKind,
    opts: &ActionOptions,
    cancel: &CancellationToken,
) -> Result<ActionResult> {
    match kind {
        ActionKind::Tts => {
            let tts = chronophone_tts::TtsOptions { only: opts.only.clone(), force: opts.force.unwrap_or(false) };
            let manifest = chronophone_tts::generate_voices(&project, &tts, cancel).await?;
            if opts.check.unwrap_or(false) {
                chronophone_audio::step::check_voices(&project, cancel).await?;
            }
            Ok(ActionResult::Tts { clips: manifest.clips.len() })
        }
        ActionKind::Timeline => {
            let tl = steps::write_timeline(&project, opts.estimate.unwrap_or(false))?;
            Ok(ActionResult::Timeline { duration: tl.duration, segments: tl.segments.len() })
        }
        ActionKind::Music => {
            let file =
                chronophone_audio::step::mix_soundtrack(&project, opts.no_voice.unwrap_or(false), cancel).await?;
            Ok(ActionResult::Music { file })
        }
        ActionKind::Stills => {
            let times = opts.times.clone().unwrap_or_default();
            let layers = chronophone_render::stills::layers_choice(opts.layer.as_deref())?;
            let gpu = chronophone_render::stage::gpu_choice(opts.gpu.as_deref())?;
            let cancel = cancel.clone();
            let (_files, sheet) =
                blocking(move || chronophone_render::stills::render_stills(&project, &times, layers, gpu, &cancel))
                    .await?;
            Ok(ActionResult::Stills { file: chronophone_core::js::path::text(&sheet) })
        }
        ActionKind::Render => Ok(ActionResult::Render(render_with(project, opts, cancel).await?)),
        ActionKind::Make => {
            let has_key = chronophone_core::voice::api_key_available();
            if has_key {
                let tts = chronophone_tts::TtsOptions { only: None, force: false };
                chronophone_tts::generate_voices(&project, &tts, cancel).await?;
            } else {
                log::warn("pas de clé OpenRouter : voix en cache uniquement");
            }
            steps::write_timeline(&project, !has_key)?;
            let estimated = steps::compute_timeline(&project)?.estimated;
            if cancel.is_cancelled() {
                return Err(Error::Aborted);
            }
            let no_voice = estimated.len() == project.capsule.segments.len();
            chronophone_audio::step::mix_soundtrack(&project, no_voice, cancel).await?;
            Ok(ActionResult::Make(render_with(project, opts, cancel).await?))
        }
    }
}

/// The options of `render` and `make`.
pub fn render_options(opts: &ActionOptions) -> Result<chronophone_render::RenderOptions> {
    Ok(chronophone_render::RenderOptions {
        quality: if opts.draft.unwrap_or(false) {
            chronophone_render::Quality::Draft
        } else {
            chronophone_render::Quality::Final
        },
        gpu: chronophone_render::stage::gpu_choice(opts.gpu.as_deref())?,
        codec: chronophone_render::encoder::Codec::parse(opts.codec.as_deref()).map_err(Error::msg)?,
        workers: opts.workers.map(|n| n as usize),
        chunk_frames: opts.chunk_frames.map_or(90, |n| n as usize),
        only: opts.only.clone().unwrap_or_default(),
        output: opts.output.as_ref().map(PathBuf::from),
    })
}

async fn render_with(
    project: Project,
    opts: &ActionOptions,
    cancel: &CancellationToken,
) -> Result<chronophone_render::RenderSummary> {
    let render = render_options(opts)?;
    let cancel = cancel.clone();
    blocking(move || chronophone_render::render(&project, &render, &cancel)).await
}

/// Runs CPU- or GPU-bound work off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::msg(e.to_string()))?
}
