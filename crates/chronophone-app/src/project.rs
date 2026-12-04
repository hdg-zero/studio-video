//! One project (`project.rs` of the web UI): a header with the guided steps (Écrire → Voix →
//! Musique → Vérifier → Exporter), the current step's screen, and the assistant drawer. Holds
//! the capsule draft, saved a moment after each edit (Ctrl+S saves at once).

use crate::draft::fingerprint;
use crate::services::{Services, Slot, project_dir};
use crate::steps;
use crate::toast::Toasts;
use crate::{Route, format};
use crate::{icons, theme};
use chronophone_protocol::{ActionKind, ActionOptions, ApiIssue, JobInfo, ProjectDetail};
use chronophone_studio::projects::{self, SaveError};
use eframe::egui::{self, RichText};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Delay between the last edit and the automatic save.
const AUTOSAVE: Duration = Duration::from_millis(800);

/// The production steps in order, then the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Narration.
    Ecrire,
    /// Voices.
    Voix,
    /// Soundtrack.
    Musique,
    /// Preview and contact sheet.
    Verifier,
    /// Renders.
    Exporter,
    /// Every other field of the capsule.
    Reglages,
}

impl Tab {
    /// The name the assistant receives (the web UI's URL segment).
    pub fn id(self) -> &'static str {
        match self {
            Self::Ecrire => "ecrire",
            Self::Voix => "voix",
            Self::Musique => "musique",
            Self::Verifier => "verifier",
            Self::Exporter => "exporter",
            Self::Reglages => "reglages",
        }
    }
}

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

/// What the window lends a project screen for one frame.
pub struct Shell<'a> {
    /// The services.
    pub services: &'a Services,
    /// The messages in the corner.
    pub toasts: &'a mut Toasts,
    /// Every job (the project's are filtered by [`ProjectView::jobs`]).
    pub jobs: &'a [JobInfo],
    /// The sound output.
    pub audio: &'a mut crate::audio::Audio,
    /// Pictures of the project's files.
    pub pictures: &'a mut crate::pictures::Pictures,
}

type Saved = Result<ProjectDetail, SaveError>;

/// The open project.
pub struct ProjectView {
    name: String,
    detail: Option<ProjectDetail>,
    error: Option<String>,
    loaded: Slot<Result<ProjectDetail, String>>,
    loading: bool,
    reload: bool,
    /// capsule.json as edited.
    pub draft: Value,
    saved: String,
    save_state: SaveState,
    /// Validation problems of the last save.
    pub issues: Vec<ApiIssue>,
    edited: Option<Instant>,
    saving: Option<String>,
    saved_slot: Slot<Saved>,
    conflict: bool,
    queued: Option<Vec<Step>>,
    /// Time the check step's player should open at.
    pub seek: Option<f64>,
    go: Option<Tab>,
    /// Per-step screen state.
    pub steps: steps::State,
}

impl ProjectView {
    /// Opens `name` (loaded in the background).
    pub fn open(services: &Services, name: &str) -> Self {
        let mut view = Self {
            name: name.to_owned(),
            detail: None,
            error: None,
            loaded: Slot::default(),
            loading: false,
            reload: true,
            draft: Value::Object(serde_json::Map::new()),
            // the empty draft counts as saved until the first load
            saved: "{}".to_owned(),
            save_state: SaveState::Saved,
            issues: Vec::new(),
            edited: None,
            saving: None,
            saved_slot: Slot::default(),
            conflict: false,
            queued: None,
            seek: None,
            go: None,
            steps: steps::State::default(),
        };
        view.load(services);
        view
    }

    /// The project's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The project as last loaded or saved.
    pub fn detail(&self) -> Option<&ProjectDetail> {
        self.detail.as_ref()
    }

    /// Its files changed on disk: reload.
    pub fn stale(&mut self) {
        self.reload = true;
    }

    /// A job changed.
    pub fn on_job(&mut self, job: &JobInfo) {
        if job.project == self.name && !job.state.is_active() {
            self.reload = true;
        }
    }

    /// This project's jobs.
    pub fn jobs<'a>(&self, all: &'a [JobInfo]) -> Vec<&'a JobInfo> {
        all.iter().filter(|j| j.project == self.name).collect()
    }

    fn load(&mut self, services: &Services) {
        self.reload = false;
        if self.loading {
            // a change during a load: load again once it is in
            self.reload = true;
            return;
        }
        self.loading = true;
        let slot = self.loaded.clone();
        let dir = project_dir(&services.root, &self.name);
        services
            .blocking(move || dir.and_then(|d| projects::detail(&d).map_err(|e| e.to_string())), move |r| slot.put(r));
    }

    /// Edits the draft; it is saved a moment later.
    pub fn edit(&mut self, f: impl FnOnce(&mut Value)) {
        f(&mut self.draft);
        self.save_state = SaveState::Pending;
        self.edited = Some(Instant::now());
    }

    /// Where the draft stands against capsule.json.
    pub fn save_state(&self) -> SaveState {
        self.save_state
    }

    /// Edits not written yet.
    pub fn dirty(&self) -> bool {
        self.detail.is_some() && fingerprint(&self.draft) != self.saved
    }

    /// Saves pending edits now (in the background).
    pub fn save(&mut self, services: &Services) {
        self.edited = None;
        if self.saving.is_some() {
            // written again once the current save is in
            self.edited = Some(Instant::now().checked_sub(AUTOSAVE).unwrap_or_else(Instant::now));
            return;
        }
        let text = fingerprint(&self.draft);
        if text == self.saved {
            self.after_save(services, true, None);
            return;
        }
        if let Err(issues) = projects::validate(&self.draft) {
            self.issues = issues;
            self.save_state = SaveState::Invalid;
            self.after_save(services, false, None);
            return;
        }
        let Ok(dir) = project_dir(&services.root, &self.name) else {
            self.save_state = SaveState::Error;
            return;
        };
        self.save_state = SaveState::Saving;
        self.saving = Some(text);
        let (raw, slot) = (self.draft.clone(), self.saved_slot.clone());
        services.blocking(move || projects::save_capsule(&dir, &raw), move |r| slot.put(r));
    }

    /// Writes the draft at once, on this thread (the window is closing).
    pub fn save_now(&mut self, services: &Services) {
        if !self.dirty() || projects::validate(&self.draft).is_err() {
            return;
        }
        if let Ok(dir) = project_dir(&services.root, &self.name) {
            let _ = projects::save_capsule(&dir, &self.draft);
        }
    }

    /// Saves pending edits, then queues the steps in order (the queue runs one job at a time).
    pub fn run(&mut self, services: &Services, steps: Vec<Step>) {
        self.queued = Some(steps);
        self.save(services);
    }

    fn after_save(&mut self, services: &Services, ok: bool, toasts: Option<&mut Toasts>) {
        let Some(steps) = self.queued.take() else { return };
        if !ok {
            if let Some(t) = toasts {
                t.notify("La capsule contient des erreurs (en rouge) : corrigez-les avant de lancer une étape.", true);
            } else {
                // reported at the next frame, which has the toasts
                self.queued = Some(Vec::new());
                self.save_state = SaveState::Invalid;
            }
            return;
        }
        for (kind, options) in steps {
            services.jobs.submit(&self.name, kind, options);
        }
    }

    /// Opens the check step's player at `t`.
    pub fn seek_to(&mut self, t: f64) {
        self.seek = Some(t);
        self.go = Some(Tab::Verifier);
    }

    /// Sends a request to the assistant (and opens it), once pending edits are saved.
    pub fn ask(&mut self, prompt: String, display: Option<String>, segment: Option<String>) {
        self.steps.assistant_open = true;
        self.steps.asks.push(steps::Ask { prompt, display, segment });
    }

    /// Opens another step.
    pub fn go(&mut self, tab: Tab) {
        self.go = Some(tab);
    }

    fn adopt(&mut self, d: ProjectDetail, replace: bool) {
        let text = fingerprint(&d.capsule);
        if replace {
            self.saved = text;
            self.draft = d.capsule.clone();
            self.conflict = false;
        } else if text != self.saved {
            self.conflict = true;
        }
        self.detail = Some(d);
    }

    /// Takes what the background work brought, and saves when the edits have settled.
    fn poll(&mut self, cx: &mut Shell<'_>) {
        if let Some(r) = self.loaded.take() {
            self.loading = false;
            match r {
                Ok(d) => {
                    self.error = None;
                    // with edits pending, keep them; a different capsule on disk is then a conflict
                    let replace = fingerprint(&self.draft) == self.saved && self.saving.is_none();
                    self.adopt(d, replace);
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(r) = self.saved_slot.take() {
            let text = self.saving.take().unwrap_or_default();
            match r {
                Ok(d) => {
                    self.saved.clone_from(&text);
                    self.detail = Some(d);
                    self.issues.clear();
                    // edits typed while saving stay pending
                    let now = fingerprint(&self.draft);
                    self.save_state = if now == text { SaveState::Saved } else { SaveState::Pending };
                    self.after_save(cx.services, true, Some(cx.toasts));
                }
                Err(SaveError::Invalid(issues)) => {
                    self.issues = issues;
                    self.save_state = SaveState::Invalid;
                    self.after_save(cx.services, false, Some(cx.toasts));
                }
                Err(SaveError::Failed(e)) => {
                    self.save_state = SaveState::Error;
                    cx.toasts.notify(e.to_string(), true);
                    self.after_save(cx.services, false, Some(cx.toasts));
                }
            }
        }
        if self.queued.as_ref().is_some_and(Vec::is_empty) && self.save_state == SaveState::Invalid {
            self.queued = None;
            cx.toasts
                .notify("La capsule contient des erreurs (en rouge) : corrigez-les avant de lancer une étape.", true);
        }
        self.steps.chat.poll();
        if self.reload {
            self.load(cx.services);
        }
        if let Some(at) = self.edited {
            let left = AUTOSAVE.saturating_sub(at.elapsed());
            if left.is_zero() {
                self.save(cx.services);
            } else {
                cx.services.waker.wake_after(left);
            }
        }
    }

    /// Draws the project at `tab`; returns where to go when the user moves.
    pub fn ui(&mut self, ui: &mut egui::Ui, tab: Tab, cx: &mut Shell<'_>) -> Option<Route> {
        self.poll(cx);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save(cx.services);
        }
        let Some(detail) = &self.detail else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                if let Some(e) = &self.error {
                    ui.label(theme::h2("Projet illisible"));
                    ui.label(RichText::new(e).monospace().color(theme::BAD));
                } else {
                    ui.spinner();
                    ui.label(theme::muted("Chargement…"));
                }
            });
            return None;
        };
        let title = self
            .draft
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map_or_else(|| detail.status.title.clone(), str::to_owned);
        let summary = format!(
            "{} segments · {}{}",
            detail.status.segments.len(),
            format::seconds(detail.timeline.duration),
            if detail.estimated.is_empty() { "" } else { " (durée estimée)" }
        );
        if self.steps.assistant_open {
            // the step screens need about 640 points: the drawer takes what is left
            let room = (ui.available_width() - 660.0).max(320.0);
            egui::Panel::right("assistant")
                .resizable(true)
                .default_size(380.0_f32.min(room))
                .min_size(320.0)
                .max_size(room.max(320.0))
                .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(14)))
                .show(ui, |ui| crate::assistant::drawer(self, ui, tab, cx));
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 28, right: 28, top: 20, bottom: 8 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.heading(title);
                        ui.label(theme::small(summary));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = if self.steps.assistant_open {
                            icons::button(ui, "sparkle", "Assistant")
                        } else {
                            egui::Button::image_and_text(
                                icons::image(ui.ctx(), "sparkle", 16.0, theme::ACCENT),
                                RichText::new("Assistant").color(theme::ACCENT),
                            )
                            .fill(theme::ACCENT.linear_multiply(0.12))
                        };
                        if ui.add(button).clicked() {
                            self.steps.assistant_open = !self.steps.assistant_open;
                        }
                        let settings = ui.add(icons::button(ui, "settings", "Réglages").selected(tab == Tab::Reglages));
                        if settings.clicked() {
                            self.go = Some(Tab::Reglages);
                        }
                        self.save_indicator(ui, cx.services);
                    });
                });
                if self.conflict {
                    ui.add_space(8.0);
                    theme::panel().stroke(egui::Stroke::new(1.0, theme::WARN)).inner_margin(10).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            icons::show(ui, "alert", 16.0, theme::WARN);
                            ui.label("capsule.json a été modifié ailleurs pendant que vous écriviez.");
                            if ui.small_button("Prendre la version du disque").clicked() {
                                if let Some(d) = self.detail.clone() {
                                    self.adopt(d, true);
                                }
                                self.edited = None;
                                self.save_state = SaveState::Saved;
                                self.reload = true;
                            }
                            if ui.add(egui::Button::new("Garder la mienne").small().frame(false)).clicked() {
                                self.conflict = false;
                            }
                        });
                    });
                }
                ui.add_space(10.0);
                if let Some(t) = steps::stepper(self, ui, tab, cx.jobs) {
                    self.go = Some(t);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt(("step", tab)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(28, 16)).show(ui, |ui| {
                    steps::screen(self, ui, tab, cx);
                });
            });
        });
        self.go.take().map(|t| Route::Project(self.name.clone(), t))
    }

    fn save_indicator(&mut self, ui: &mut egui::Ui, services: &Services) {
        let (mark, label, colour) = match self.save_state {
            SaveState::Saved => ("check", "Enregistré", theme::MUTED),
            SaveState::Pending => ("dot", "Modifié…", theme::WARN),
            SaveState::Saving => ("dot", "Enregistrement…", theme::INFO),
            SaveState::Invalid => ("alert", "Erreurs à corriger", theme::BAD),
            SaveState::Error => ("alert", "Non enregistré", theme::BAD),
        };
        if self.save_state == SaveState::Error && ui.add(egui::Button::new("Réessayer").small().frame(false)).clicked()
        {
            self.save(services);
        }
        ui.label(RichText::new(label).small().color(colour))
            .on_hover_text("Enregistrement automatique (Ctrl+S pour forcer)");
        icons::show(ui, mark, 14.0, colour);
    }
}
