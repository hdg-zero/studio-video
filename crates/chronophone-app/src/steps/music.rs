//! Step 3, Musique (`steps/music.rs` of the web UI): the soundtrack follows the moods; the voice
//! is mixed over it.

use super::{active_job, audio_player, intro, mood_colour, next_step, timeline_first};
use crate::format::seconds;
use crate::moods::mood_label;
use crate::project::{ProjectView, Shell, Tab};
use crate::settings::section_fields;
use crate::{icons, theme};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use eframe::egui::{self, RichText};

/// The music step.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("screens show once the project is loaded");
    let music = d.status.music.clone();
    let no_voice = d.estimated.len() == d.status.segments.len();
    let root = std::path::PathBuf::from(&d.status.root);
    let length = d.timeline.duration;
    let first = timeline_first(d);
    let bands: Vec<(String, String, f64)> = d
        .timeline
        .segments
        .iter()
        .map(|s| {
            let credits = s.spec.id == chronophone_core::capsule::CREDITS_ID;
            let mood = if credits { "credits".to_owned() } else { s.spec.mood.clone() };
            let label = if credits {
                "générique".to_owned()
            } else {
                mood_label(&s.spec.mood).map_or_else(|| s.spec.mood.clone(), str::to_owned)
            };
            (format!("{label}\u{1f}{}", s.spec.id), mood, s.t1 - s.t0)
        })
        .collect();
    let jobs = view.jobs(cx.jobs);
    let job = active_job(&jobs, &[ActionKind::Music, ActionKind::Timeline]).cloned();
    let mut compose = false;
    intro(
        ui,
        cx,
        "La musique",
        |ui| {
            ui.label("Composée automatiquement à partir de l’ambiance de chaque segment, puis mixée sous la voix (la musique s’efface quand la voix parle) et normalisée pour le web.");
            if no_voice {
                ui.label(RichText::new("Pas encore de voix : la musique sera mixée seule.").small().color(theme::WARN));
            }
        },
        job.as_ref(),
        Some(|ui: &mut egui::Ui| {
            let label = if music.mtime.is_none() {
                "Composer la musique"
            } else if music.state == Freshness::Fresh {
                "Recomposer"
            } else {
                "Mettre à jour la musique"
            };
            let button = if music.state == Freshness::Fresh {
                icons::button(ui, "music", label)
            } else {
                egui::Button::image_and_text(
                    icons::image(ui.ctx(), "music", 16.0, theme::ACCENT_INK),
                    RichText::new(label).color(theme::ACCENT_INK),
                )
                .fill(theme::ACCENT)
            };
            compose = ui.add(button).clicked();
        }),
    );
    if compose {
        let mut steps = first;
        steps.push((ActionKind::Music, ActionOptions { no_voice: Some(no_voice), ..ActionOptions::default() }));
        view.run(cx.services, steps);
    }

    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::h2("Ambiances"));
        let total: f64 = bands.iter().map(|b| b.2).sum();
        if total > 0.0 {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
            let gap = 3.0;
            let width = rect.width() - gap * (bands.len().saturating_sub(1)) as f32;
            let mut left = rect.left();
            for (i, (label, mood, dur)) in bands.iter().enumerate() {
                let w = (width * (dur / total) as f32).max(2.0);
                let r = egui::Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(w, rect.height()));
                let colour = mood_colour(mood);
                ui.painter().rect_filled(r, 6, colour.linear_multiply(0.6));
                let (name, id) = label.split_once('\u{1f}').unwrap_or((label, ""));
                let p = ui.painter().with_clip_rect(r.shrink(4.0));
                p.text(
                    r.left_top() + egui::vec2(6.0, 6.0),
                    egui::Align2::LEFT_TOP,
                    name,
                    egui::FontId::new(12.0, theme::strong()),
                    theme::ACCENT_INK,
                );
                p.text(
                    r.left_bottom() + egui::vec2(6.0, -6.0),
                    egui::Align2::LEFT_BOTTOM,
                    id,
                    egui::FontId::proportional(11.0),
                    theme::ACCENT_INK,
                );
                ui.interact(r, ui.scope_id().with(("band", i)), egui::Sense::hover())
                    .on_hover_text(format!("{id} · {}", seconds(*dur)));
                left += w + gap;
            }
        }
        ui.label(theme::small("Les ambiances se changent à l’étape Écrire, segment par segment."));
    });
    ui.add_space(12.0);

    if music.mtime.is_some() {
        theme::panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::h2("Écouter le mixage"));
                if music.state != Freshness::Fresh {
                    ui.label(RichText::new("pas à jour").small().color(theme::WARN));
                }
            });
            let file = root.join(&music.file);
            audio_player(ui, cx, &format!("{}/music", view.name()), &file, length);
        });
        ui.add_space(12.0);
    }

    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::h2("Réglages"));
        ui.add_space(6.0);
        section_fields(view, ui, "Musique");
    });
    next_step(view, ui, Tab::Verifier, "Étape suivante : vérifier les images");
}
