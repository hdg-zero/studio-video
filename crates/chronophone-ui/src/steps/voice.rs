//! Step 2, Voix (`VoiceStep.tsx`): which voice reads the narration, and one clip per segment.

use super::{NextStep, StepIntro, VoicePlayer, job_signal};
use crate::format::seconds;
use crate::project::Ctx;
use crate::router::Tab;
use crate::settings::{SectionFields, VoiceSearch};
use crate::ui::{Button, Icon};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use leptos::prelude::*;
use serde_json::{Map, Value};

/// The voices step.
#[component]
pub fn VoiceStep(ctx: Ctx) -> impl IntoView {
    let choose = RwSignal::new(false);
    let api_key = Memo::new(move |_| ctx.d(|d| d.status.api_key));
    let todo = Memo::new(move |_| ctx.d(|d| d.status.segments.iter().filter(|x| x.voice != Freshness::Fresh).count()));
    let total = Memo::new(move |_| ctx.d(|d| d.status.segments.len()));
    let timeline_fresh = Memo::new(move |_| ctx.d(|d| d.status.timeline.state == Freshness::Fresh));
    let timeline = || (ActionKind::Timeline, ActionOptions::default());

    let actions = move || {
        if api_key.get() {
            view! {
                <Button
                    variant="primary"
                    icon="mic"
                    disabled=Signal::derive(move || todo.get() == 0 && timeline_fresh.get())
                    on_click=move |()| {
                        let mut steps = Vec::new();
                        if todo.get_untracked() > 0 {
                            steps.push((ActionKind::Tts, ActionOptions::default()));
                        }
                        steps.push(timeline());
                        ctx.run(steps);
                    }
                >
                    {move || match todo.get() {
                        0 => "Voix à jour".to_owned(),
                        n if n == total.get() => "Générer les voix".to_owned(),
                        n => format!("Générer {n} voix"),
                    }}
                </Button>
                <Show when=move || todo.get() == 0>
                    <Button
                        variant="ghost"
                        on_click=move |()| {
                            ctx.run(vec![(ActionKind::Tts, ActionOptions { force: Some(true), ..ActionOptions::default() }), timeline()]);
                        }
                    >
                        "Tout régénérer"
                    </Button>
                </Show>
            }
                .into_any()
        } else {
            view! {
                <Button
                    variant="primary"
                    on_click=move |()| {
                        ctx.run(vec![(ActionKind::Timeline, ActionOptions { estimate: Some(true), ..ActionOptions::default() })]);
                    }
                >
                    "Continuer sans voix"
                </Button>
            }
                .into_any()
        }
    };

    let pick = move |id: String, title: String| {
        ctx.set_draft(move |c| {
            let voice = c.get("voice").and_then(Value::as_object).cloned().unwrap_or_else(Map::new);
            let mut voice = voice;
            voice.insert("voice".into(), Value::String(id));
            voice.insert("credit".into(), Value::String(format!("« {title} », Fish Audio")));
            crate::json::set_path(c, "voice", Some(Value::Object(voice)));
        });
    };

    view! {
        <div class="voice">
            <StepIntro
                title="Les voix"
                lead="Une voix de synthèse lit chaque segment ; la durée des voix fixe le rythme de toute la vidéo. Seuls les segments nouveaux ou modifiés sont regénérés."
                    .into_any()
                actions=actions
                job=job_signal(ctx, &[ActionKind::Tts, ActionKind::Timeline])
            >
                <Show when=move || !api_key.get()>
                    <div class="callout">
                        <Icon name="key" />
                        <div>
                            <b>"Pas de clé OpenRouter."</b>
                            " Pour générer les voix (et utiliser l’assistant), arrêtez l’interface puis relancez-la ainsi : "
                            <code>"OPENROUTER_API_KEY=sk-or-… chronophone ui"</code>
                            ". En attendant, « Continuer sans voix » estime les durées depuis le texte."
                        </div>
                    </div>
                </Show>
            </StepIntro>

            <section class="panel">
                <div class="panel-head">
                    <div>
                        <h3>"Voix utilisée"</h3>
                        <p class="small muted">
                            {move || {
                                ctx.d(|d| {
                                    let v = &d.resolved.voice;
                                    format!(
                                        "{}{}",
                                        v.model,
                                        v.voice.as_ref().filter(|x| !x.is_empty()).map_or_else(|| " · voix aléatoire".to_owned(), |x| format!(" · {x}")),
                                    )
                                })
                            }}
                        </p>
                    </div>
                    <Button small=true variant="ghost" on_click=move |()| choose.update(|c| *c = !*c)>
                        {move || if choose.get() { "Fermer" } else { "Changer de voix" }}
                    </Button>
                </div>
                <Show when=move || choose.get()>
                    <SectionFields ctx=ctx title="Voix" />
                    <VoiceSearch lang=Signal::derive(move || ctx.d(|d| d.resolved.language.clone())) on_pick=Callback::new(move |(id, title)| pick(id, title)) />
                </Show>
            </section>

            <ul class="clip-list">
                {move || {
                    let name = ctx.name();
                    ctx.d(|d| {
                        d.status
                            .segments
                            .iter()
                            .enumerate()
                            .map(|(i, seg)| {
                                let text = d.resolved.segments.iter().find(|x| x.id == seg.id).map(|x| x.text.clone());
                                let state = match seg.voice {
                                    Freshness::Fresh => seconds(seg.dur),
                                    Freshness::Stale => "texte modifié".to_owned(),
                                    Freshness::Missing => "à générer".to_owned(),
                                };
                                let player = if seg.voice == Freshness::Missing {
                                    view! { <span class="clip-play" /> }.into_any()
                                } else {
                                    view! { <VoicePlayer project=name.clone() id=seg.id.clone() /> }.into_any()
                                };
                                view! {
                                    <li class=format!("clip clip-{}", crate::ui::fresh_id(seg.voice))>
                                        <span class="clip-num">{i + 1}</span>
                                        <div class="clip-text">
                                            <b>{seg.id.clone()}</b>
                                            <span class="muted">{text}</span>
                                        </div>
                                        <span class="clip-state">{state}</span>
                                        {player}
                                    </li>
                                }
                            })
                            .collect_view()
                    })
                }}
            </ul>
            <NextStep ctx=ctx to=Tab::Musique label="Étape suivante : la musique" />
        </div>
    }
}
