//! The five production steps (`steps/` of the web UI), and what their screens share: the
//! stepper, the step's header card with its running job, the link to the next step.

use crate::format::seconds;
use crate::project::{ProjectView, Shell, Step, Tab};
use crate::{icons, theme};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions, JobInfo, JobState, ProjectDetail};
use eframe::egui::{self, RichText};

mod export;
mod music;
mod review;
mod voice;
mod write;

pub use write::{audio_player, mood_colour, voice_player};

/// A request for the assistant, sent once its drawer is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// What is asked.
    pub prompt: String,
    /// What the conversation shows of it.
    pub display: Option<String>,
    /// The segment it is about.
    pub segment: Option<String>,
}

/// What the screens of a project remember between frames.
#[derive(Default)]
pub struct State {
    /// The assistant drawer is open.
    pub assistant_open: bool,
    /// Requests waiting for the assistant.
    pub asks: Vec<Ask>,
    /// The assistant's conversation and choices.
    pub chat: crate::assistant::State,
    /// The narration screen.
    pub write: write::State,
    /// The voices screen.
    pub voice: voice::State,
    /// The export screen.
    pub export: export::State,
    /// Media being imported.
    pub imports: crate::visual::Imports,
    /// The live preview, once the check step opened.
    pub preview: Option<crate::preview::Pane>,
    /// Bring the preview into view (a contact sheet tile was clicked).
    pub scroll_to_preview: bool,
}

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
pub fn active_job<'a>(jobs: &[&'a JobInfo], kinds: &[ActionKind]) -> Option<&'a JobInfo> {
    jobs.iter()
        .find(|j| j.state == JobState::Running && kinds.contains(&j.kind))
        .or_else(|| jobs.iter().find(|j| j.state == JobState::Queued && kinds.contains(&j.kind)))
        .copied()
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

/// The colour of a state.
pub fn fresh_colour(state: Freshness) -> egui::Color32 {
    match state {
        Freshness::Fresh => theme::OK,
        Freshness::Stale => theme::WARN,
        Freshness::Missing => theme::MUTED,
    }
}

/// The guided path through a project: five steps with their state; returns the one clicked.
pub fn stepper(view: &ProjectView, ui: &mut egui::Ui, tab: Tab, all: &[JobInfo]) -> Option<Tab> {
    let detail = view.detail()?;
    let running = all.iter().find(|j| j.project == view.name() && j.state == JobState::Running).map(|j| j.kind);
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let infos = step_infos(detail);
        let width = ((ui.available_width() - 6.0 * 4.0) / 5.0).max(120.0);
        for (i, s) in infos.into_iter().enumerate() {
            let busy = running.is_some_and(|k| step_of(k) == s.id);
            let current = tab == s.id;
            let colour = fresh_colour(s.state);
            let frame = egui::Frame::new()
                .fill(if current { theme::PANEL_3 } else { theme::PANEL })
                .stroke(egui::Stroke::new(1.0, if current { theme::ACCENT } else { theme::LINE }))
                .corner_radius(theme::RADIUS)
                .inner_margin(egui::Margin::symmetric(10, 8));
            let inner = frame.show(ui, |ui| {
                // the frame adds its margin (2 × 10) and its stroke (2 × 1)
                ui.set_width(width - 22.0);
                ui.horizontal_top(|ui| {
                    if busy {
                        ui.spinner();
                    } else if s.state == Freshness::Fresh {
                        icons::show(ui, "check", 14.0, colour);
                    } else {
                        ui.label(RichText::new((i + 1).to_string()).color(colour).strong());
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(s.label).font(egui::FontId::new(14.0, theme::strong())));
                        ui.label(theme::small(if busy { "en cours…".to_owned() } else { s.summary }));
                    });
                });
            });
            let r = ui.interact(inner.response.rect, ui.scope_id().with(("stepper", i)), egui::Sense::click());
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(s.id);
            }
        }
    });
    clicked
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

/// The progress of a job, with its stop button.
pub fn job_progress(ui: &mut egui::Ui, job: &JobInfo, cx: &Shell<'_>) {
    let p = job.progress.as_ref();
    let queued = job.state == JobState::Queued;
    let ratio = p.filter(|p| p.total > 0).map(|p| p.done as f32 / p.total as f32);
    let text = if queued {
        "en attente de la tâche en cours".to_owned()
    } else if let Some(p) = p {
        let eta = p.eta.filter(|_| p.done < p.total).map(|e| format!(" · encore {}", seconds(e))).unwrap_or_default();
        format!("{}/{} {}{eta}", p.done, p.total, p.unit.as_deref().unwrap_or(""))
    } else {
        "en cours…".to_owned()
    };
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(job_label(job.kind)).font(egui::FontId::new(14.0, theme::strong())));
            ui.label(theme::muted(text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(icons::button(ui, "stop", "Arrêter").small().frame(false)).clicked() {
                    cx.services.jobs.cancel(&job.id);
                }
            });
        });
        let bar = egui::ProgressBar::new(if queued { 0.0 } else { ratio.unwrap_or(0.0) }).desired_height(6.0);
        ui.add(if ratio.is_none() && !queued { bar.animate(true) } else { bar.fill(theme::ACCENT) });
    });
}

/// Header of a step screen: what the step is for, and its main actions (replaced by the
/// progress of its job while one runs).
pub fn intro(
    ui: &mut egui::Ui,
    cx: &Shell<'_>,
    title: &str,
    lead: impl FnOnce(&mut egui::Ui),
    job: Option<&JobInfo>,
    actions: Option<impl FnOnce(&mut egui::Ui)>,
) {
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let side = job.is_some() || actions.is_some();
        ui.horizontal_top(|ui| {
            let text_width = if side { (ui.available_width() * 0.55).max(320.0) } else { ui.available_width() };
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.label(RichText::new(title).font(egui::FontId::new(18.0, theme::strong())));
                lead(ui);
            });
            match (job, actions) {
                (Some(j), _) => {
                    ui.vertical(|ui| job_progress(ui, j, cx));
                }
                (None, Some(a)) => {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), a);
                }
                (None, None) => {}
            }
        });
    });
    ui.add_space(14.0);
}

/// The link to the next step.
pub fn next_step(view: &mut ProjectView, ui: &mut egui::Ui, to: Tab, label: &str) {
    ui.add_space(16.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let arrow = icons::image(ui.ctx(), "arrow", 16.0, theme::TEXT);
        if ui.add(egui::Button::new((label, arrow)).frame(false)).clicked() {
            view.go(to);
        }
    });
}

/// Steps to queue first so the timeline is up to date.
pub fn timeline_first(d: &ProjectDetail) -> Vec<Step> {
    let s = &d.status;
    if s.timeline.state == Freshness::Fresh {
        Vec::new()
    } else {
        vec![(
            ActionKind::Timeline,
            ActionOptions { estimate: Some(s.voice != Freshness::Fresh), ..ActionOptions::default() },
        )]
    }
}

/// The screen of `tab`.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, tab: Tab, cx: &mut Shell<'_>) {
    match tab {
        Tab::Ecrire => write::screen(view, ui, cx),
        Tab::Voix => voice::screen(view, ui, cx),
        Tab::Musique => music::screen(view, ui, cx),
        Tab::Verifier => review::screen(view, ui, cx),
        Tab::Exporter => export::screen(view, ui, cx),
        Tab::Reglages => crate::settings::screen(view, ui, cx),
    }
}
