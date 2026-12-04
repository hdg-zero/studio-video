//! Step 4, Vérifier (`ReviewStep.tsx`): the live preview, then the contact sheet.

use super::{NextStep, StepIntro, job_signal, timeline_first};
use crate::preview::Preview;
use crate::project::Ctx;
use crate::router::Tab;
use crate::stills::Stills;
use crate::ui::Button;
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use leptos::prelude::*;

/// The check step.
#[component]
pub fn ReviewStep(ctx: Ctx) -> impl IntoView {
    let stills = Memo::new(move |_| ctx.d(|d| (d.status.stills.state, d.status.stills.mtime.is_some())));
    let actions = move || {
        view! {
            <Button
                variant=Signal::derive(move || Some(if stills.get().0 == Freshness::Fresh { "default" } else { "primary" }))
                icon="image"
                on_click=move |()| {
                    let mut steps = timeline_first(ctx);
                    steps.push((ActionKind::Stills, ActionOptions::default()));
                    ctx.run(steps);
                }
            >
                {move || if stills.get().1 { "Refaire la planche" } else { "Faire la planche contact" }}
            </Button>
        }
    };
    view! {
        <div class="review">
            <StepIntro
                title="Vérifier les images"
                lead="L’aperçu joue la vidéo en direct, avec le son. La planche contact montre une image par segment en pleine qualité : le plus rapide pour repérer un texte qui chevauche le sujet ou une image trop claire."
                    .into_any()
                job=job_signal(ctx, &[ActionKind::Stills])
                actions=actions
            />
            <Preview ctx=ctx />
            <Stills ctx=ctx />
            <NextStep ctx=ctx to=Tab::Exporter label="Étape suivante : exporter la vidéo" />
        </div>
    }
}
