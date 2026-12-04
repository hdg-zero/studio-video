//! Step 2, Voix (`steps/voice.rs` of the web UI): which voice reads the narration, and one clip
//! per segment.

use super::{active_job, intro, next_step, voice_player};
use crate::draft::set_path;
use crate::format::seconds;
use crate::project::{ProjectView, Shell, Tab};
use crate::settings::{VoiceSearch, section_fields, voice_search};
use crate::{icons, theme};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use eframe::egui::{self, RichText};
use serde_json::{Map, Value};

/// What the voices screen remembers.
#[derive(Default)]
pub struct State {
    choose: bool,
    search: VoiceSearch,
}

/// The voices step.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("screens show once the project is loaded");
    let api_key = d.status.api_key;
    let todo = d.status.segments.iter().filter(|x| x.voice != Freshness::Fresh).count();
    let total = d.status.segments.len();
    let timeline_fresh = d.status.timeline.state == Freshness::Fresh;
    let language = d.resolved.language.clone();
    let voice_line = {
        let v = &d.resolved.voice;
        format!(
            "{}{}",
            v.model,
            v.voice
                .as_ref()
                .filter(|x| !x.is_empty())
                .map_or_else(|| " · voix aléatoire".to_owned(), |x| format!(" · {x}"))
        )
    };
    let jobs = view.jobs(cx.jobs);
    let job = active_job(&jobs, &[ActionKind::Tts, ActionKind::Timeline]).cloned();
    let timeline = || (ActionKind::Timeline, ActionOptions::default());
    let mut run = None;
    intro(
        ui,
        cx,
        "Les voix",
        |ui| {
            ui.label("Une voix de synthèse lit chaque segment ; la durée des voix fixe le rythme de toute la vidéo. Seuls les segments nouveaux ou modifiés sont regénérés.");
            if !api_key {
                ui.add_space(6.0);
                theme::panel().fill(theme::PANEL_2).inner_margin(10).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        icons::show(ui, "key", 16.0, theme::WARN);
                        theme::rich(
                            ui,
                            &[
                                ("Pas de clé OpenRouter.", true),
                                (" Pour générer les voix (et utiliser l’assistant), fermez l’application puis relancez-la ainsi : ", false),
                                ("OPENROUTER_API_KEY=sk-or-… chronophone app", true),
                                (". En attendant, « Continuer sans voix » estime les durées depuis le texte.", false),
                            ],
                        );
                    });
                });
            }
        },
        job.as_ref(),
        Some(|ui: &mut egui::Ui| {
            if api_key {
                if todo == 0 && ui.add(egui::Button::new("Tout régénérer").frame(false)).clicked() {
                    run = Some(vec![
                        (ActionKind::Tts, ActionOptions { force: Some(true), ..ActionOptions::default() }),
                        timeline(),
                    ]);
                }
                let label = match todo {
                    0 => "Voix à jour".to_owned(),
                    n if n == total => "Générer les voix".to_owned(),
                    n => format!("Générer {n} voix"),
                };
                let button = egui::Button::image_and_text(
                    icons::image(ui.ctx(), "mic", 16.0, theme::ACCENT_INK),
                    RichText::new(label).color(theme::ACCENT_INK),
                )
                .fill(theme::ACCENT);
                if ui.add_enabled(!(todo == 0 && timeline_fresh), button).clicked() {
                    let mut steps = Vec::new();
                    if todo > 0 {
                        steps.push((ActionKind::Tts, ActionOptions::default()));
                    }
                    steps.push(timeline());
                    run = Some(steps);
                }
            } else if ui.add(theme::primary("Continuer sans voix")).clicked() {
                run = Some(vec![(
                    ActionKind::Timeline,
                    ActionOptions { estimate: Some(true), ..ActionOptions::default() },
                )]);
            }
        }),
    );
    if let Some(steps) = run {
        view.run(cx.services, steps);
    }

    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(theme::h2("Voix utilisée"));
                ui.label(theme::small(&voice_line));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let state = &mut view.steps.voice;
                let label = if state.choose { "Fermer" } else { "Changer de voix" };
                if ui.add(egui::Button::new(label).small().frame(false)).clicked() {
                    state.choose = !state.choose;
                }
            });
        });
        if view.steps.voice.choose {
            ui.add_space(8.0);
            section_fields(view, ui, "Voix");
            ui.add_space(8.0);
            let mut search = std::mem::take(&mut view.steps.voice.search);
            if let Some((id, title)) = voice_search(&mut search, ui, &language, cx) {
                view.edit(|c| {
                    let mut voice = c.get("voice").and_then(Value::as_object).cloned().unwrap_or_else(Map::new);
                    voice.insert("voice".into(), Value::String(id));
                    voice.insert("credit".into(), Value::String(format!("« {title} », Fish Audio")));
                    set_path(c, "voice", Some(Value::Object(voice)));
                });
            }
            view.steps.voice.search = search;
        }
    });
    ui.add_space(12.0);

    let d = view.detail().expect("loaded");
    let rows: Vec<(String, Option<String>, Freshness, f64)> = d
        .status
        .segments
        .iter()
        .map(|seg| {
            let text = d.resolved.segments.iter().find(|x| x.id == seg.id).map(|x| x.text.clone());
            (seg.id.clone(), text, seg.voice, seg.dur)
        })
        .collect();
    let name = view.name().to_owned();
    for (i, (id, text, state, dur)) in rows.into_iter().enumerate() {
        theme::panel().inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let colour = super::fresh_colour(state);
                ui.label(RichText::new((i + 1).to_string()).color(colour).strong());
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 220.0);
                    ui.label(RichText::new(&id).strong());
                    if let Some(t) = &text {
                        ui.add(egui::Label::new(theme::muted(t)).truncate());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state != Freshness::Missing {
                        let path = cx.services.root.join(&name).join("voice").join(format!("{id}.wav"));
                        voice_player(ui, cx, &format!("{name}/{id}"), &path);
                    }
                    let label = match state {
                        Freshness::Fresh => seconds(dur),
                        Freshness::Stale => "texte modifié".to_owned(),
                        Freshness::Missing => "à générer".to_owned(),
                    };
                    ui.label(RichText::new(label).small().color(colour));
                });
            });
        });
        ui.add_space(4.0);
    }
    next_step(view, ui, Tab::Musique, "Étape suivante : la musique");
}
