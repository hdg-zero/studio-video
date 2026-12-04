//! Bottom dock (`Jobs.tsx`): the running job with its progress, the queue, and the log of each
//! job.

use crate::api;
use crate::assistant::{ask_assistant, error_excerpt};
use crate::format::{clock, seconds};
use crate::store::live;
use crate::toast::attempt;
use crate::ui::{Button, Icon, Progress};
use chronophone_core::log::Level;
use chronophone_protocol::{ActionKind, JobInfo, JobState};
use leptos::prelude::*;
use leptos::task::spawn_local;

fn kind_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Tts => "Voix",
        ActionKind::Timeline => "Timeline",
        ActionKind::Music => "Musique",
        ActionKind::Stills => "Planche",
        ActionKind::Render => "Rendu",
        ActionKind::Make => "Chaîne complète",
    }
}

fn label(j: &JobInfo) -> String {
    format!("{}{}", kind_label(j.kind), if j.options.draft == Some(true) { " brouillon" } else { "" })
}

fn state_id(s: JobState) -> &'static str {
    match s {
        JobState::Queued => "queued",
        JobState::Running => "running",
        JobState::Done => "done",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

fn state_label(s: JobState) -> &'static str {
    match s {
        JobState::Queued => "en file",
        JobState::Running => "en cours",
        JobState::Done => "terminé",
        JobState::Failed => "échec",
        JobState::Cancelled => "annulé",
    }
}

fn level_id(l: Level) -> String {
    serde_json::to_value(l).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn progress_text(job: &JobInfo) -> Option<String> {
    let p = job.progress.as_ref()?;
    let rate = p.rate.map(|r| format!(" · {}/s", chronophone_core::js::to_fixed(r, 1))).unwrap_or_default();
    let eta = p.eta.filter(|_| p.done < p.total).map(|e| format!(" · reste {}", seconds(e))).unwrap_or_default();
    Some(format!("{}/{} {}{rate}{eta}", p.done, p.total, p.unit.as_deref().unwrap_or("")))
}

fn cancel(id: String) {
    spawn_local(async move {
        attempt(api::cancel(&id)).await;
    });
}

/// The job dock.
#[component]
pub fn Jobs() -> impl IntoView {
    let l = live();
    let open = RwSignal::new(false);
    let selected = RwSignal::new(None::<String>);
    let console = NodeRef::<leptos::html::Div>::new();

    let running = Memo::new(move |_| l.jobs.with(|j| j.iter().find(|j| j.state == JobState::Running).cloned()));
    let queued = Memo::new(move |_| l.jobs.with(|j| j.iter().filter(|j| j.state == JobState::Queued).count()));
    let latest = Memo::new(move |_| running.get().or_else(|| l.jobs.with(|j| j.last().cloned())));
    let focus = Memo::new(move |_| {
        let sel = selected.get();
        l.jobs.with(|j| sel.and_then(|s| j.iter().find(|j| j.id == s).cloned())).or_else(|| latest.get())
    });
    let lines = Memo::new(move |_| {
        let f = focus.with(|f| f.as_ref().map(|f| f.id.clone()));
        l.logs.with(|logs| match f {
            Some(id) => logs.iter().filter(|x| x.job_id.as_deref() == Some(id.as_str())).cloned().collect::<Vec<_>>(),
            None => logs.clone(),
        })
    });

    // open the dock when a job fails, so its error is seen
    let last_failed =
        Memo::new(move |_| l.jobs.with(|j| j.iter().rev().find(|j| j.state == JobState::Failed).map(|j| j.id.clone())));
    Effect::new(move |_| {
        if let Some(id) = last_failed.get() {
            open.set(true);
            selected.set(Some(id));
        }
    });
    Effect::new(move |_| {
        lines.with(Vec::len);
        open.track();
        if let Some(el) = console.get() {
            el.set_scroll_top(el.scroll_height());
        }
    });

    let bar = move || {
        if let Some(r) = running.get() {
            let ratio = r.progress.as_ref().map(|p| p.done as f64 / p.total.max(1) as f64);
            let id = r.id.clone();
            view! {
                <span class="spinner" />
                <b>{label(&r)}</b>
                <span class="muted">{r.project.clone()}</span>
                <div class="dock-progress">
                    <Progress value=ratio />
                </div>
                {progress_text(&r).map(|t| view! { <span class="small mono">{t}</span> })}
                <Button small=true variant="danger" icon="stop" on_click=move |()| cancel(id.clone())>
                    "Arrêter"
                </Button>
            }
            .into_any()
        } else if let Some(j) = latest.get() {
            let icon = match j.state {
                JobState::Done => "check",
                JobState::Failed => "alert",
                _ => "close",
            };
            view! {
                <span class=format!("job-line job-{}", state_id(j.state))>
                    <Icon name=icon size=14 />
                    {format!("{} · {} · {}", label(&j), j.project, state_label(j.state))}
                    {j.error.as_ref().map(|e| view! { <span class="muted">{format!(" · {}", e.split('\n').next().unwrap_or_default())}</span> })}
                </span>
            }
            .into_any()
        } else {
            view! { <span class="muted">"Aucune tâche lancée"</span> }.into_any()
        }
    };

    view! {
        <section class=move || if open.get() { "dock dock-open" } else { "dock" }>
            <div class="dock-bar">
                {bar}
                {move || (queued.get() > 0).then(|| view! { <span class="badge">{format!("{} en file", queued.get())}</span> })}
                <div class="grow" />
                <Button
                    small=true
                    variant="ghost"
                    icon=Signal::derive(move || Some(if open.get() { "down" } else { "up" }))
                    on_click=move |()| open.update(|o| *o = !*o)
                >
                    "Journal"
                </Button>
            </div>
            <Show when=move || open.get()>
                <div class="dock-body">
                    <ul class="job-list">
                        {move || {
                            let focused = focus.with(|f| f.as_ref().map(|f| f.id.clone()));
                            let jobs = l.jobs.get();
                            let empty = jobs.is_empty();
                            let items = jobs
                                .into_iter()
                                .rev()
                                .map(|j| {
                                    let (id, cancel_id) = (j.id.clone(), j.id.clone());
                                    let active = focused.as_deref() == Some(j.id.as_str());
                                    let took = j.started.zip(j.ended).map(|(s, e)| format!(" · {}", seconds((e - s) / 1000.0))).unwrap_or_default();
                                    view! {
                                        <li>
                                            <button
                                                type="button"
                                                class=if active { "job-item active" } else { "job-item" }
                                                on:click=move |_| selected.set(Some(id.clone()))
                                            >
                                                <span class=format!("dot dot-{}", state_id(j.state)) />
                                                <span>
                                                    <b>{label(&j)}</b>
                                                    " "
                                                    <span class="muted">{j.project.clone()}</span>
                                                </span>
                                                <span class="small muted">{format!("{} · {}{took}", clock(j.created), state_label(j.state))}</span>
                                            </button>
                                            {(j.state == JobState::Queued).then(|| {
                                                view! {
                                                    <Button small=true variant="ghost" icon="close" title="Retirer de la file" on_click=move |()| cancel(cancel_id.clone()) />
                                                }
                                            })}
                                        </li>
                                    }
                                })
                                .collect_view();
                            view! {
                                {items}
                                {empty.then(|| view! { <li class="muted small">"Les étapes lancées depuis l’interface apparaissent ici."</li> })}
                            }
                        }}
                    </ul>
                    <div class="console mono" node_ref=console>
                        {move || lines.with(Vec::is_empty).then(|| view! { <div class="muted">"journal vide"</div> })}
                        {move || {
                            lines
                                .get()
                                .into_iter()
                                .map(|line| {
                                    view! {
                                        <div class=format!("log log-{}", level_id(line.level))>
                                            <span class="log-time">{clock(line.time)}</span>
                                            <span class="log-msg">{line.msg}</span>
                                        </div>
                                    }
                                })
                                .collect_view()
                        }}
                        {move || {
                            focus.get().and_then(|f| {
                                let error = f.error.clone()?;
                                let failed = f.state == JobState::Failed;
                                let ask = move |()| {
                                    ask_assistant(
                                        &f.project,
                                        format!(
                                            "La tâche « {} » a échoué :\n{}\nTrouve la cause ; si elle vient d'une scène ou de la capsule, corrige-la, sinon dis quoi faire.",
                                            f.kind.name(),
                                            error_excerpt(f.error.as_deref().unwrap_or_default()),
                                        ),
                                        &format!("Analyser l’échec de « {} »", f.kind.name()),
                                        None,
                                    );
                                };
                                Some(view! {
                                    <div class="log log-error">
                                        {error}
                                        {failed.then(|| view! {
                                            <Button small=true icon="sparkle" variant="accent-soft" on_click=ask>
                                                "Demander à l’assistant"
                                            </Button>
                                        })}
                                    </div>
                                })
                            })
                        }}
                    </div>
                </div>
            </Show>
        </section>
    }
}
