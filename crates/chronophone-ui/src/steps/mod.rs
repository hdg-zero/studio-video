//! The five production steps (`steps/*.tsx`), and what their screens share: the stepper, the
//! step's header card with its running job, the link to the next step (`common.tsx`,
//! `Stepper.tsx`).

mod export;
mod music;
mod review;
mod voice;
mod write;

pub use export::ExportStep;
pub use music::MusicStep;
pub use review::ReviewStep;
pub use voice::VoiceStep;
pub use write::{VoicePlayer, WriteStep};

use crate::api;
use crate::format::seconds;
use crate::project::{Ctx, Step};
use crate::router::{Tab, href};
use crate::toast::attempt;
use crate::ui::{Button, Icon, Progress};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions, JobInfo, JobState, ProjectDetail};
use leptos::prelude::*;
use leptos::task::spawn_local;

/// A production step as the stepper shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct StepInfo {
    /// Its tab.
    pub id: Tab,
    /// Name.
    pub label: &'static str,
    /// State.
    pub state: Freshness,
    /// One line under the label: what is done or missing.
    pub summary: String,
}

/// State of each production step.
pub fn step_infos(d: &ProjectDetail) -> Vec<StepInfo> {
    let s = &d.status;
    let voiced = s.segments.iter().filter(|x| x.voice == Freshness::Fresh).count();
    let render = |name: &str| match s.renders.iter().find(|r| r.name == name) {
        None => Freshness::Missing,
        Some(r) if r.stale => Freshness::Stale,
        Some(_) => Freshness::Fresh,
    };
    let final_state = render(&s.outputs.final_);
    let draft_state = render(&s.outputs.draft);
    let voice_state =
        if s.voice == Freshness::Fresh && s.timeline.state != Freshness::Fresh { Freshness::Stale } else { s.voice };
    let n = s.segments.len();
    vec![
        StepInfo {
            id: Tab::Ecrire,
            label: "Écrire",
            state: if s.segments.iter().all(|x| x.chars > 0) { Freshness::Fresh } else { Freshness::Missing },
            summary: format!("{n} segments"),
        },
        StepInfo {
            id: Tab::Voix,
            label: "Voix",
            state: voice_state,
            summary: if voiced == n { "toutes prêtes".to_owned() } else { format!("{voiced}/{n} prêtes") },
        },
        StepInfo {
            id: Tab::Musique,
            label: "Musique",
            state: s.music.state,
            summary: match s.music.state {
                Freshness::Fresh => "mixée",
                Freshness::Stale => "à refaire",
                Freshness::Missing => "à composer",
            }
            .to_owned(),
        },
        StepInfo {
            id: Tab::Verifier,
            label: "Vérifier",
            state: s.stills.state,
            summary: if s.stills.state == Freshness::Fresh { "planche à jour" } else { "aperçu, planche" }.to_owned(),
        },
        StepInfo {
            id: Tab::Exporter,
            label: "Exporter",
            state: if final_state == Freshness::Fresh {
                Freshness::Fresh
            } else if draft_state == Freshness::Fresh || final_state == Freshness::Stale {
                Freshness::Stale
            } else {
                Freshness::Missing
            },
            summary: if final_state == Freshness::Fresh {
                "vidéo finale prête"
            } else if draft_state == Freshness::Fresh {
                "brouillon prêt"
            } else {
                "MP4"
            }
            .to_owned(),
        },
    ]
}

/// The running job of one of these kinds, else the first queued one.
pub fn active_job(jobs: &[JobInfo], kinds: &[ActionKind]) -> Option<JobInfo> {
    jobs.iter()
        .find(|j| j.state == JobState::Running && kinds.contains(&j.kind))
        .or_else(|| jobs.iter().find(|j| j.state == JobState::Queued && kinds.contains(&j.kind)))
        .cloned()
}

/// The step a running job belongs to.
fn step_of(kind: ActionKind) -> Tab {
    match kind {
        ActionKind::Tts | ActionKind::Timeline => Tab::Voix,
        ActionKind::Music => Tab::Musique,
        ActionKind::Stills => Tab::Verifier,
        ActionKind::Render | ActionKind::Make => Tab::Exporter,
    }
}

/// The guided path through a project: five steps with their state; the current one is open.
#[component]
pub fn Stepper(ctx: Ctx) -> impl IntoView {
    view! {
        <nav class="stepper" aria-label="Étapes">
            {move || {
                let tab = ctx.tab.get();
                let running = ctx.jobs.with(|j| j.iter().find(|j| j.state == JobState::Running).map(|j| j.kind));
                let name = ctx.name();
                ctx.d(step_infos)
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let busy = running.is_some_and(|k| step_of(k) == s.id);
                        let current = tab == s.id;
                        view! {
                            <a
                                href=href(&name, s.id)
                                class=format!(
                                    "stepper-item state-{}{}{}",
                                    crate::ui::fresh_id(s.state),
                                    if current { " current" } else { "" },
                                    if busy { " busy" } else { "" },
                                )
                                aria-current=current.then_some("step")
                            >
                                <span class="stepper-mark">
                                    {if busy {
                                        view! { <span class="spinner" /> }.into_any()
                                    } else if s.state == Freshness::Fresh {
                                        view! { <Icon name="check" size=14 /> }.into_any()
                                    } else {
                                        (i + 1).into_any()
                                    }}
                                </span>
                                <span class="stepper-text">
                                    <b>{s.label}</b>
                                    <small>{if busy { "en cours…".to_owned() } else { s.summary }}</small>
                                </span>
                            </a>
                        }
                    })
                    .collect_view()
            }}
        </nav>
    }
}

fn job_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Tts => "Génération des voix",
        ActionKind::Timeline => "Calcul de la timeline",
        ActionKind::Music => "Composition de la musique",
        ActionKind::Stills => "Rendu de la planche contact",
        ActionKind::Render => "Rendu de la vidéo",
        ActionKind::Make => "Chaîne complète",
    }
}

#[component]
fn JobProgress(job: JobInfo) -> impl IntoView {
    let p = job.progress.clone();
    let queued = job.state == JobState::Queued;
    let ratio = p.as_ref().filter(|p| p.total > 0).map(|p| p.done as f64 / p.total as f64);
    let text = if queued {
        "en attente de la tâche en cours".to_owned()
    } else if let Some(p) = &p {
        let eta = p.eta.filter(|_| p.done < p.total).map(|e| format!(" · encore {}", seconds(e))).unwrap_or_default();
        format!("{}/{} {}{eta}", p.done, p.total, p.unit.as_deref().unwrap_or(""))
    } else {
        "en cours…".to_owned()
    };
    let id = job.id.clone();
    view! {
        <div class="job-progress">
            <div class="job-progress-head">
                <span class="spinner" />
                <b>{job_label(job.kind)}</b>
                <span class="muted">{text}</span>
                <div class="grow" />
                <Button
                    small=true
                    variant="ghost"
                    icon="stop"
                    on_click=move |()| {
                        let id = id.clone();
                        spawn_local(async move {
                            attempt(api::cancel(&id)).await;
                        });
                    }
                >
                    "Arrêter"
                </Button>
            </div>
            <Progress value=if queued { Some(0.0) } else { ratio } />
        </div>
    }
}

/// Header of a step screen: what the step is for, and its main actions (replaced by the
/// progress of its job while one runs).
#[component]
pub fn StepIntro(
    title: &'static str,
    lead: AnyView,
    #[prop(optional, into)] actions: Option<ViewFn>,
    #[prop(optional, into)] job: Signal<Option<JobInfo>>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="step-intro">
            <div class="step-intro-text">
                <h2>{title}</h2>
                <p>{lead}</p>
                {children.map(|c| c())}
            </div>
            {move || match (job.get(), &actions) {
                (Some(j), _) => view! { <JobProgress job=j /> }.into_any(),
                (None, Some(a)) => view! { <div class="step-actions">{a.run()}</div> }.into_any(),
                (None, None) => ().into_any(),
            }}
        </div>
    }
}

/// The link to the next step.
#[component]
pub fn NextStep(ctx: Ctx, to: Tab, label: &'static str) -> impl IntoView {
    view! {
        <div class="next-step">
            <a class="btn btn-ghost" href=href(&ctx.name(), to)>
                <span>{label}</span>
                <Icon name="arrow" />
            </a>
        </div>
    }
}

/// Steps to queue first so the timeline is up to date.
pub fn timeline_first(ctx: Ctx) -> Vec<Step> {
    ctx.d(|d| {
        let s = &d.status;
        if s.timeline.state == Freshness::Fresh {
            Vec::new()
        } else {
            vec![(
                ActionKind::Timeline,
                ActionOptions { estimate: Some(s.voice != Freshness::Fresh), ..ActionOptions::default() },
            )]
        }
    })
}

/// The job of these kinds, as a signal.
pub fn job_signal(ctx: Ctx, kinds: &'static [ActionKind]) -> Signal<Option<JobInfo>> {
    Signal::derive(move || ctx.jobs.with(|j| active_job(j, kinds)))
}
