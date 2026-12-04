//! Step 5, Exporter (`ExportStep.tsx`): a quick 720p draft, then the final 1080p video.

use super::{StepIntro, job_signal, timeline_first};
use crate::project::Ctx;
use crate::renders::Renders;
use crate::ui::Button;
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use leptos::prelude::*;

/// The export step.
#[component]
pub fn ExportStep(ctx: Ctx) -> impl IntoView {
    let has_draft =
        Memo::new(move |_| ctx.d(|d| d.status.renders.iter().any(|r| r.name == d.status.outputs.draft && !r.stale)));
    let music_fresh = Memo::new(move |_| ctx.d(|d| d.status.music.state == Freshness::Fresh));
    let render = move |draft: bool| {
        let mut steps = timeline_first(ctx);
        steps.push((ActionKind::Render, ActionOptions { draft: draft.then_some(true), ..ActionOptions::default() }));
        ctx.run(steps);
    };
    let actions = move || {
        view! {
            <Button
                variant=Signal::derive(move || Some(if has_draft.get() { "default" } else { "primary" }))
                icon="film"
                on_click=move |()| render(true)
            >
                "Brouillon 720p"
            </Button>
            <Button
                variant=Signal::derive(move || Some(if has_draft.get() { "primary" } else { "default" }))
                icon="film"
                on_click=move |()| render(false)
            >
                "Vidéo finale 1080p"
            </Button>
        }
    };
    view! {
        <div class="export">
            <StepIntro
                title="Exporter la vidéo"
                lead="Commencez par un brouillon 720p pour juger du rythme, puis lancez la vidéo finale 1080p. Seuls les morceaux modifiés depuis le dernier rendu sont recalculés, et un rendu arrêté reprend où il en était."
                    .into_any()
                job=job_signal(ctx, &[ActionKind::Render, ActionKind::Make])
                actions=actions
            >
                <Show when=move || !music_fresh.get()>
                    <p class="small warn">"La musique n’est pas à jour : la vidéo sortira avec l’ancien son ou sans son."</p>
                </Show>
            </StepIntro>
            <Renders ctx=ctx />
        </div>
    }
}
