//! Step 3, Musique (`MusicStep.tsx`): the soundtrack follows the moods; the voice is mixed
//! over it.

use super::{NextStep, StepIntro, job_signal, timeline_first};
use crate::api::{file_url, relative_to};
use crate::format::seconds;
use crate::json::js_number;
use crate::moods::{mood_color, mood_label};
use crate::project::Ctx;
use crate::router::Tab;
use crate::settings::SectionFields;
use crate::ui::Button;
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use leptos::prelude::*;

/// The music step.
#[component]
pub fn MusicStep(ctx: Ctx) -> impl IntoView {
    let music = Memo::new(move |_| ctx.d(|d| d.status.music.clone()));
    let no_voice = Memo::new(move |_| ctx.d(|d| d.estimated.len() == d.status.segments.len()));
    let compose = move |()| {
        let mut steps = timeline_first(ctx);
        steps.push((
            ActionKind::Music,
            ActionOptions { no_voice: Some(no_voice.get_untracked()), ..ActionOptions::default() },
        ));
        ctx.run(steps);
    };
    let actions = move || {
        view! {
            <Button
                variant=Signal::derive(move || Some(if music.with(|m| m.state == Freshness::Fresh) { "default" } else { "primary" }))
                icon="music"
                on_click=compose
            >
                {move || {
                    music.with(|m| {
                        if m.mtime.is_none() {
                            "Composer la musique"
                        } else if m.state == Freshness::Fresh {
                            "Recomposer"
                        } else {
                            "Mettre à jour la musique"
                        }
                    })
                }}
            </Button>
        }
    };
    view! {
        <div class="music">
            <StepIntro
                title="La musique"
                lead="Composée automatiquement à partir de l’ambiance de chaque segment, puis mixée sous la voix (la musique s’efface quand la voix parle) et normalisée pour le web."
                    .into_any()
                job=job_signal(ctx, &[ActionKind::Music, ActionKind::Timeline])
                actions=actions
            >
                <Show when=move || no_voice.get()>
                    <p class="small warn">"Pas encore de voix : la musique sera mixée seule."</p>
                </Show>
            </StepIntro>

            <section class="panel">
                <h3>"Ambiances"</h3>
                <div class="mood-track">
                    {move || {
                        ctx.d(|d| {
                            d.timeline
                                .segments
                                .iter()
                                .map(|s| {
                                    let credits = s.spec.id == chronophone_core::capsule::CREDITS_ID;
                                    let mood = if credits { "credits" } else { s.spec.mood.as_str() };
                                    let label = if credits {
                                        "générique".to_owned()
                                    } else {
                                        mood_label(&s.spec.mood).map_or_else(|| s.spec.mood.clone(), str::to_owned)
                                    };
                                    view! {
                                        <div
                                            style=format!("flex-grow: {}; --mood: {}", js_number(s.t1 - s.t0), mood_color(mood))
                                            title=format!("{} · {}", s.spec.id, seconds(s.t1 - s.t0))
                                        >
                                            <b>{label}</b>
                                            <span>{s.spec.id.clone()}</span>
                                        </div>
                                    }
                                })
                                .collect_view()
                        })
                    }}
                </div>
                <p class="small muted">"Les ambiances se changent à l’étape Écrire, segment par segment."</p>
            </section>

            {move || {
                let m = music.get();
                m.mtime.map(|mtime| {
                    let src = ctx.d(|d| file_url(&ctx.name(), &relative_to(&d.status.root, &m.file), Some(mtime)));
                    view! {
                        <section class="panel">
                            <div class="panel-head">
                                <h3>"Écouter le mixage"</h3>
                                {(m.state != Freshness::Fresh).then(|| view! { <span class="small warn">"pas à jour"</span> })}
                            </div>
                            <audio class="audio" controls preload="none" src=src></audio>
                        </section>
                    }
                })
            }}

            <section class="panel">
                <h3>"Réglages"</h3>
                <SectionFields ctx=ctx title="Musique" />
            </section>
            <NextStep ctx=ctx to=Tab::Verifier label="Étape suivante : vérifier les images" />
        </div>
    }
}
