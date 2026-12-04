//! Bottom dock (`jobs.rs` of the web UI): the running job with its progress, the queue, and the
//! log of each job.

use crate::format::{clock, seconds};
use crate::preview::error_excerpt;
use crate::services::Services;
use crate::{icons, theme};
use chronophone_core::log::Level;
use chronophone_protocol::{ActionKind, JobInfo, JobState, LogLine};
use eframe::egui::{self, RichText};
use std::collections::VecDeque;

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

fn state_label(s: JobState) -> &'static str {
    match s {
        JobState::Queued => "en file",
        JobState::Running => "en cours",
        JobState::Done => "terminé",
        JobState::Failed => "échec",
        JobState::Cancelled => "annulé",
    }
}

fn state_colour(s: JobState) -> egui::Color32 {
    match s {
        JobState::Queued => theme::MUTED,
        JobState::Running => theme::INFO,
        JobState::Done => theme::OK,
        JobState::Failed => theme::BAD,
        JobState::Cancelled => theme::WARN,
    }
}

fn level_colour(l: Level) -> egui::Color32 {
    match l {
        Level::Error => theme::BAD,
        Level::Warn => theme::WARN,
        Level::Ok => theme::OK,
        Level::Debug => theme::MUTED,
        _ => theme::TEXT,
    }
}

fn progress_text(job: &JobInfo) -> Option<String> {
    let p = job.progress.as_ref()?;
    let rate = p.rate.map(|r| format!(" · {}/s", chronophone_core::js::to_fixed(r, 1))).unwrap_or_default();
    let eta = p.eta.filter(|_| p.done < p.total).map(|e| format!(" · reste {}", seconds(e))).unwrap_or_default();
    Some(format!("{}/{} {}{rate}{eta}", p.done, p.total, p.unit.as_deref().unwrap_or("")))
}

/// What the dock remembers.
#[derive(Default)]
pub struct Dock {
    open: bool,
    selected: Option<String>,
    seen_failure: Option<String>,
}

/// A request for the assistant of a project, from the dock.
pub type Ask = (String, String, String);

/// The job dock; returns a request for the assistant (project, prompt, shown text).
pub fn dock(
    state: &mut Dock,
    ui: &mut egui::Ui,
    services: &Services,
    jobs: &[JobInfo],
    logs: &VecDeque<LogLine>,
) -> Option<Ask> {
    // open the dock when a job fails, so its error is seen
    let failed = jobs.iter().rev().find(|j| j.state == JobState::Failed).map(|j| j.id.clone());
    if failed.is_some() && failed != state.seen_failure {
        state.open = true;
        state.selected.clone_from(&failed);
        state.seen_failure = failed;
    }
    let running = jobs.iter().find(|j| j.state == JobState::Running);
    let queued = jobs.iter().filter(|j| j.state == JobState::Queued).count();
    let latest = running.or(jobs.last());
    let focus = state.selected.as_ref().and_then(|s| jobs.iter().find(|j| j.id == *s)).or(latest);
    let mut ask = None;
    egui::Panel::bottom("jobs")
        .resizable(state.open)
        .default_size(if state.open { 260.0 } else { 40.0 })
        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14, 8)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(r) = running {
                    ui.spinner();
                    ui.label(RichText::new(label(r)).strong());
                    ui.label(theme::muted(&r.project));
                    let ratio = r.progress.as_ref().map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32);
                    ui.add(egui::ProgressBar::new(ratio).desired_width(220.0).desired_height(6.0).fill(theme::ACCENT));
                    if let Some(t) = progress_text(r) {
                        ui.label(RichText::new(t).monospace().small());
                    }
                    if ui.add(icons::button(ui, "stop", "Arrêter").small()).clicked() {
                        services.jobs.cancel(&r.id);
                    }
                } else if let Some(j) = latest {
                    let icon = match j.state {
                        JobState::Done => "check",
                        JobState::Failed => "alert",
                        _ => "close",
                    };
                    icons::show(ui, icon, 14.0, state_colour(j.state));
                    ui.label(format!("{} · {} · {}", label(j), j.project, state_label(j.state)));
                    if let Some(e) = &j.error {
                        ui.add(egui::Label::new(theme::muted(format!("· {}", e.split('\n').next().unwrap_or_default()))).truncate());
                    }
                } else {
                    ui.label(theme::muted("Aucune tâche lancée"));
                }
                if queued > 0 {
                    ui.label(RichText::new(format!("{queued} en file")).small().color(theme::INFO));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let icon = if state.open { "down" } else { "up" };
                    if ui.add(icons::button(ui, icon, "Journal").small().frame(false)).clicked() {
                        state.open = !state.open;
                    }
                });
            });
            if !state.open {
                return;
            }
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    egui::ScrollArea::vertical().id_salt("job-list").auto_shrink([false, false]).show(ui, |ui| {
                        if jobs.is_empty() {
                            ui.label(theme::small("Les étapes lancées depuis l’application apparaissent ici."));
                        }
                        for j in jobs.iter().rev() {
                            let active = focus.is_some_and(|f| f.id == j.id);
                            let took = j
                                .started
                                .zip(j.ended)
                                .map(|(s, e)| format!(" · {}", seconds((e - s) / 1000.0)))
                                .unwrap_or_default();
                            let frame = egui::Frame::new()
                                .fill(if active { theme::PANEL_3 } else { egui::Color32::TRANSPARENT })
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(8, 4));
                            let inner = frame.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    theme::dot(ui, state_colour(j.state));
                                    ui.label(RichText::new(label(j)).strong());
                                    ui.label(theme::muted(&j.project));
                                    if j.state == JobState::Queued
                                        && icons::bare(ui, "close", 12.0, theme::MUTED, "Retirer de la file").clicked()
                                    {
                                        services.jobs.cancel(&j.id);
                                    }
                                });
                                ui.label(theme::small(format!("{} · {}{took}", clock(j.created), state_label(j.state))));
                            });
                            let r = ui.interact(inner.response.rect, ui.scope_id().with(("job", &j.id)), egui::Sense::click());
                            if r.clicked() {
                                state.selected = Some(j.id.clone());
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("console").auto_shrink([false, false]).stick_to_bottom(true).show(
                        ui,
                        |ui| {
                            let id = focus.map(|f| f.id.as_str());
                            let mut empty = true;
                            for line in logs.iter().filter(|l| id.is_none() || l.job_id.as_deref() == id) {
                                empty = false;
                                ui.horizontal_top(|ui| {
                                    ui.label(RichText::new(clock(line.time)).monospace().small().color(theme::MUTED));
                                    ui.add(
                                        egui::Label::new(RichText::new(&line.msg).monospace().small().color(level_colour(line.level)))
                                            .wrap(),
                                    );
                                });
                            }
                            if empty {
                                ui.label(theme::small("journal vide"));
                            }
                            if let Some(f) = focus
                                && let Some(error) = &f.error
                            {
                                ui.add(egui::Label::new(RichText::new(error).monospace().small().color(theme::BAD)).wrap());
                                if f.state == JobState::Failed {
                                    let button = egui::Button::image_and_text(
                                        icons::image(ui.ctx(), "sparkle", 14.0, theme::ACCENT),
                                        RichText::new("Demander à l’assistant").small().color(theme::ACCENT),
                                    );
                                    if ui.add(button).clicked() {
                                        ask = Some((
                                            f.project.clone(),
                                            format!(
                                                "La tâche « {} » a échoué :\n{}\nTrouve la cause ; si elle vient d'une scène ou de la capsule, corrige-la, sinon dis quoi faire.",
                                                f.kind.name(),
                                                error_excerpt(error),
                                            ),
                                            format!("Analyser l’échec de « {} »", f.kind.name()),
                                        ));
                                    }
                                }
                            }
                        },
                    );
                });
            });
        });
    ask
}
