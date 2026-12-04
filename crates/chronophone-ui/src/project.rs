//! One project (`ProjectView.tsx`): a header with the guided steps (Écrire → Voix → Musique →
//! Vérifier → Exporter), the current step's screen, and the assistant drawer. Holds the
//! capsule draft, saved a moment after each edit (Ctrl+S saves at once).

use crate::api::{self, RequestError};
use crate::assistant::{Assistant, requests};
use crate::format::seconds;
use crate::json::fingerprint;
use crate::router::{Tab, href, open_tab, route};
use crate::settings::Settings;
use crate::steps::{ExportStep, MusicStep, ReviewStep, Stepper, VoiceStep, WriteStep};
use crate::store::live;
use crate::toast::{attempt, notify};
use crate::ui::{Button, Empty, Icon};
use chronophone_protocol::{ActionKind, ActionOptions, ApiIssue, JobInfo, ProjectDetail};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use std::time::Duration;

/// Delay between the last edit and the automatic save.
const AUTOSAVE: Duration = Duration::from_millis(800);
/// Remembers whether the assistant drawer is open.
const ASSISTANT_KEY: &str = "studio.assistant";

/// Where the draft stands against capsule.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    /// Written.
    Saved,
    /// Edited, to be written.
    Pending,
    /// Being written.
    Saving,
    /// Rejected: the issues say why.
    Invalid,
    /// The write failed.
    Error,
}

/// A step to queue, with its options.
pub type Step = (ActionKind, ActionOptions);

/// What every screen of a project reads and does.
#[derive(Clone, Copy)]
pub struct Ctx {
    name: StoredValue<String>,
    detail: RwSignal<Option<ProjectDetail>>,
    /// capsule.json as edited.
    pub draft: RwSignal<Value>,
    /// Validation problems of the last save.
    pub issues: RwSignal<Vec<ApiIssue>>,
    /// Save state.
    pub save_state: RwSignal<SaveState>,
    /// This project's jobs.
    pub jobs: Memo<Vec<JobInfo>>,
    /// Time the check step's player should open at.
    pub seek_request: RwSignal<Option<f64>>,
    /// The open step.
    pub tab: Memo<Tab>,
    assistant_open: RwSignal<bool>,
    saved: StoredValue<String>,
    timer: StoredValue<Option<TimeoutHandle>>,
}

impl Ctx {
    /// The project's name.
    pub fn name(&self) -> String {
        self.name.get_value()
    }

    /// Reads the project as last loaded or saved (tracked).
    pub fn d<R>(&self, f: impl FnOnce(&ProjectDetail) -> R) -> R {
        self.detail.with(|d| f(d.as_ref().expect("screens show once the project is loaded")))
    }

    /// Edits the draft; it is saved a moment later.
    pub fn set_draft(&self, f: impl FnOnce(&mut Value)) {
        self.draft.update(f);
        self.save_state.set(SaveState::Pending);
        let this = *self;
        self.clear_timer();
        let handle = set_timeout_with_handle(
            move || {
                if !this.draft.is_disposed() {
                    spawn_local(async move {
                        this.save().await;
                    });
                }
            },
            AUTOSAVE,
        )
        .ok();
        self.timer.set_value(handle);
    }

    fn clear_timer(&self) {
        if let Some(h) = self.timer.try_update_value(Option::take).flatten() {
            h.clear();
        }
    }

    /// Saves pending edits now; false when the capsule is invalid or the save failed.
    pub async fn save(self) -> bool {
        self.clear_timer();
        let sent = self.draft.get_untracked();
        let text = fingerprint(&sent);
        if text == self.saved.get_value() {
            return true;
        }
        self.save_state.set(SaveState::Saving);
        let res = api::save_capsule(&self.name(), &sent).await;
        if self.draft.is_disposed() {
            return false;
        }
        match res {
            Ok(d) => {
                self.saved.set_value(text.clone());
                self.detail.set(Some(d));
                self.issues.set(Vec::new());
                // edits typed while saving stay pending
                let now = fingerprint(&self.draft.get_untracked());
                self.save_state.set(if now == text { SaveState::Saved } else { SaveState::Pending });
                true
            }
            Err(RequestError { body, .. }) if body.issues.is_some() => {
                self.issues.set(body.issues.unwrap_or_default());
                self.save_state.set(SaveState::Invalid);
                false
            }
            Err(e) => {
                self.save_state.set(SaveState::Error);
                notify(e.to_string(), true);
                false
            }
        }
    }

    /// Saves pending edits, then queues the steps in order (the queue runs one job at a time).
    pub fn run(&self, steps: Vec<Step>) {
        let this = *self;
        spawn_local(async move {
            if !this.save().await {
                notify("La capsule contient des erreurs (en rouge) : corrigez-les avant de lancer une étape.", true);
                return;
            }
            for (kind, options) in steps {
                if attempt(api::run(&this.name(), kind, &options)).await.is_none() {
                    return;
                }
            }
        });
    }

    /// Opens the check step's player at `t`.
    pub fn seek(&self, t: f64) {
        self.seek_request.set(Some(t));
        open_tab(Tab::Verifier);
    }

    /// Sends a request to the assistant (and opens it), once pending edits are saved.
    pub fn ask(&self, prompt: String, display: Option<String>, segment: Option<String>) {
        self.toggle_assistant(true);
        let this = *self;
        spawn_local(async move {
            this.save().await;
            crate::conversation::send(
                &this.name(),
                &prompt,
                crate::conversation::SendOptions {
                    model: crate::conversation::model_pref(),
                    web: crate::conversation::web_pref(),
                    step: Some(this.tab.get_untracked().id().to_owned()),
                    segment,
                    display,
                },
            );
        });
    }

    fn toggle_assistant(&self, open: bool) {
        self.assistant_open.set(open);
        if let Some(s) = storage() {
            // remembered for this page only when storage is off
            let _ = s.set_item(ASSISTANT_KEY, if open { "open" } else { "closed" });
        }
    }

    /// Replaces the draft with what is on disk.
    fn adopt(&self, d: ProjectDetail, replace: bool, conflict: RwSignal<bool>) {
        let text = fingerprint(&d.capsule);
        let capsule = d.capsule.clone();
        self.detail.set(Some(d));
        if replace {
            self.saved.set_value(text);
            self.draft.set(capsule);
            conflict.set(false);
        } else if text != self.saved.get_value() {
            conflict.set(true);
        }
    }

    fn dirty(&self) -> bool {
        self.detail.with_untracked(Option::is_some)
            && fingerprint(&self.draft.get_untracked()) != self.saved.get_value()
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

/// The project screen.
#[component]
pub fn ProjectView(name: String) -> impl IntoView {
    let l = live();
    let key = name.clone();
    let version = Memo::new(move |_| l.versions.with(|v| v.get(&key).copied().unwrap_or(0)));
    let key = name.clone();
    let jobs = Memo::new(move |_| l.jobs.with(|j| j.iter().filter(|j| j.project == key).cloned().collect::<Vec<_>>()));
    let r = route();
    let tab = Memo::new(move |_| r.with(|r| r.tab));
    let open = storage().and_then(|s| s.get_item(ASSISTANT_KEY).ok().flatten()).is_some_and(|v| v == "open");
    let ctx = Ctx {
        name: StoredValue::new(name),
        detail: RwSignal::new(None),
        draft: RwSignal::new(Value::Object(serde_json::Map::new())),
        issues: RwSignal::new(Vec::new()),
        save_state: RwSignal::new(SaveState::Saved),
        jobs,
        seek_request: RwSignal::new(None),
        tab,
        assistant_open: RwSignal::new(open),
        // the empty draft counts as saved until the first load
        saved: StoredValue::new("{}".to_owned()),
        timer: StoredValue::new(None),
    };
    let error = RwSignal::new(None::<String>);
    let conflict = RwSignal::new(false);

    // (re)load on open and whenever the project's files change on disk
    Effect::new(move |_| {
        // read, not only tracked: a memo never read has no sources and never changes
        version.get();
        spawn_local(async move {
            let res = api::project(&ctx.name()).await;
            if ctx.draft.is_disposed() {
                return;
            }
            match res {
                Ok(d) => {
                    error.set(None);
                    // with edits pending, keep them; a different capsule on disk is then a conflict
                    let replace = fingerprint(&ctx.draft.get_untracked()) == ctx.saved.get_value();
                    ctx.adopt(d, replace, conflict);
                }
                Err(e) => error.set(Some(e.to_string())),
            }
        });
    });

    // requests from outside the project view (error messages, job dock)
    Effect::new(move |_| {
        if let Some(a) = requests().get()
            && a.project == ctx.name()
        {
            requests().set(None);
            ctx.ask(a.prompt, Some(a.display), a.segment);
        }
    });

    // each step opens at its top
    let main = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        tab.get();
        if let Some(el) = main.get_untracked() {
            el.set_scroll_top(0);
        }
    });

    let on_key = window_event_listener(leptos::ev::keydown, move |e| {
        if (e.ctrl_key() || e.meta_key()) && e.key() == "s" {
            e.prevent_default();
            spawn_local(async move {
                ctx.save().await;
            });
        }
    });
    let on_leave = window_event_listener(leptos::ev::beforeunload, move |e| {
        if ctx.dirty() {
            e.prevent_default();
        }
    });
    on_cleanup(move || {
        on_key.remove();
        on_leave.remove();
        ctx.clear_timer();
    });

    let loaded = Memo::new(move |_| ctx.detail.with(Option::is_some));
    move || {
        if !loaded.get() {
            return match error.get() {
                Some(e) => view! {
                    <Empty icon="alert" title="Projet illisible">
                        <pre class="error-text">{e}</pre>
                    </Empty>
                }
                .into_any(),
                None => view! { <div class="loading">"Chargement…"</div> }.into_any(),
            };
        }
        view! { <Loaded ctx=ctx conflict=conflict main=main /> }.into_any()
    }
}

#[component]
fn Loaded(ctx: Ctx, conflict: RwSignal<bool>, main: NodeRef<leptos::html::Div>) -> impl IntoView {
    let title = move || {
        ctx.draft
            .with(|d| d.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned))
            .unwrap_or_else(|| ctx.d(|d| d.status.title.clone()))
    };
    let summary = move || {
        ctx.d(|d| {
            format!(
                "{} segments · {}{}",
                d.status.segments.len(),
                seconds(d.timeline.duration),
                if d.estimated.is_empty() { "" } else { " (durée estimée)" }
            )
        })
    };
    let take_disk = move |()| {
        spawn_local(async move {
            if let Some(d) = attempt(api::project(&ctx.name())).await {
                ctx.adopt(d, true, conflict);
                ctx.save_state.set(SaveState::Saved);
            }
        });
    };
    view! {
        <div class=move || if ctx.assistant_open.get() { "project with-assistant" } else { "project" }>
            <div class="project-main" node_ref=main>
                <header class="project-head">
                    <div class="project-heading">
                        <div>
                            <h1>{title}</h1>
                            <span class="muted small">{summary}</span>
                        </div>
                        <div class="grow" />
                        <SaveIndicator ctx=ctx />
                        <a
                            class=move || if ctx.tab.get() == Tab::Reglages { "btn btn-ghost active" } else { "btn btn-ghost" }
                            href=move || href(&ctx.name(), Tab::Reglages)
                        >
                            <Icon name="settings" />
                            " "
                            <span>"Réglages"</span>
                        </a>
                        <Button
                            icon="sparkle"
                            variant=Signal::derive(move || Some(if ctx.assistant_open.get() { "default" } else { "accent-soft" }))
                            on_click=move |()| ctx.toggle_assistant(!ctx.assistant_open.get_untracked())
                        >
                            "Assistant"
                        </Button>
                    </div>
                    <Show when=move || conflict.get()>
                        <div class="banner">
                            <Icon name="alert" />
                            <span>"capsule.json a été modifié ailleurs pendant que vous écriviez."</span>
                            <Button small=true on_click=take_disk>
                                "Prendre la version du disque"
                            </Button>
                            <Button small=true variant="ghost" on_click=move |()| conflict.set(false)>
                                "Garder la mienne"
                            </Button>
                        </div>
                    </Show>
                    <Stepper ctx=ctx />
                </header>
                <section class="step-body">
                    {move || match ctx.tab.get() {
                        Tab::Ecrire => view! { <WriteStep ctx=ctx /> }.into_any(),
                        Tab::Voix => view! { <VoiceStep ctx=ctx /> }.into_any(),
                        Tab::Musique => view! { <MusicStep ctx=ctx /> }.into_any(),
                        Tab::Verifier => view! { <ReviewStep ctx=ctx /> }.into_any(),
                        Tab::Exporter => view! { <ExportStep ctx=ctx /> }.into_any(),
                        Tab::Reglages => view! { <Settings ctx=ctx /> }.into_any(),
                    }}
                </section>
            </div>
            <Show when=move || ctx.assistant_open.get()>
                <Assistant ctx=ctx on_close=Callback::new(move |()| ctx.toggle_assistant(false)) />
            </Show>
        </div>
    }
}

#[component]
fn SaveIndicator(ctx: Ctx) -> impl IntoView {
    let state = ctx.save_state;
    let (cls, icon, label) = (
        move || {
            format!(
                "save-state save-{}",
                match state.get() {
                    SaveState::Saved => "saved",
                    SaveState::Pending => "pending",
                    SaveState::Saving => "saving",
                    SaveState::Invalid => "invalid",
                    SaveState::Error => "error",
                }
            )
        },
        Signal::derive(move || match state.get() {
            SaveState::Saved => "check",
            SaveState::Invalid | SaveState::Error => "alert",
            SaveState::Pending | SaveState::Saving => "dot",
        }),
        move || match state.get() {
            SaveState::Saved => "Enregistré",
            SaveState::Pending => "Modifié…",
            SaveState::Saving => "Enregistrement…",
            SaveState::Invalid => "Erreurs à corriger",
            SaveState::Error => "Non enregistré",
        },
    );
    view! {
        <span class=cls title="Enregistrement automatique (Ctrl+S pour forcer)">
            <Icon name=icon size=14 />
            {label}
            <Show when=move || state.get() == SaveState::Error>
                <Button
                    small=true
                    variant="ghost"
                    on_click=move |()| {
                        spawn_local(async move {
                            ctx.save().await;
                        });
                    }
                >
                    "Réessayer"
                </Button>
            </Show>
        </span>
    }
}
