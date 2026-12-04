//! Step 4, Vérifier (`steps/review.rs` of the web UI): the live preview, then the contact sheet.

use super::{active_job, fresh_colour, intro, next_step, timeline_first};
use crate::format::ago;
use crate::project::{ProjectView, Shell, Tab};
use crate::{icons, theme};
use chronophone_core::status::Freshness;
use chronophone_protocol::{ActionKind, ActionOptions};
use eframe::egui::{self, RichText};

/// The check step.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("screens show once the project is loaded");
    let stills = d.status.stills.clone();
    let first = timeline_first(d);
    let jobs = view.jobs(cx.jobs);
    let job = active_job(&jobs, &[ActionKind::Stills]).cloned();
    let mut make = false;
    intro(
        ui,
        cx,
        "Vérifier les images",
        |ui| {
            ui.label("L’aperçu joue la vidéo en direct, avec le son. La planche contact montre une image par segment en pleine qualité : le plus rapide pour repérer un texte qui chevauche le sujet ou une image trop claire.");
        },
        job.as_ref(),
        Some(|ui: &mut egui::Ui| {
            let label = if stills.mtime.is_some() { "Refaire la planche" } else { "Faire la planche contact" };
            let button = if stills.state == Freshness::Fresh {
                icons::button(ui, "image", label)
            } else {
                egui::Button::image_and_text(
                    icons::image(ui.ctx(), "image", 16.0, theme::ACCENT_INK),
                    RichText::new(label).color(theme::ACCENT_INK),
                )
                .fill(theme::ACCENT)
            };
            make = ui.add(button).clicked();
        }),
    );
    if make {
        let mut steps = first;
        steps.push((ActionKind::Stills, ActionOptions::default()));
        view.run(cx.services, steps);
    }
    crate::preview::ui(view, ui, cx);
    ui.add_space(16.0);
    sheet(view, ui, cx);
    next_step(view, ui, Tab::Exporter, "Étape suivante : exporter la vidéo");
}

/// The contact sheet; its tiles open the preview at their time.
fn sheet(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("loaded");
    let s = d.status.stills.clone();
    let file = std::path::PathBuf::from(&d.status.root).join(&s.file);
    let tiles: Vec<(String, f64)> = d
        .timeline
        .segments
        .iter()
        .map(|seg| (seg.spec.id.clone(), seg.voice.map_or(f64::midpoint(seg.t0, seg.t1), |v| v + seg.dur / 2.0)))
        .collect();
    ui.horizontal(|ui| {
        ui.label(theme::h2("Planche contact"));
        let (label, colour) = match s.state {
            Freshness::Fresh => ("à jour", fresh_colour(s.state)),
            Freshness::Stale => ("à refaire", fresh_colour(s.state)),
            Freshness::Missing => ("à faire", fresh_colour(s.state)),
        };
        ui.label(RichText::new(label).small().color(colour));
        if let Some(m) = s.mtime {
            ui.label(theme::small(format!("faite {} · cliquer une image ouvre l’aperçu à cet instant", ago(m))));
        }
    });
    if s.mtime.is_none() {
        theme::panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::h2("Pas encore de planche contact"));
            ui.label(theme::muted(
                "Une image au milieu de chaque segment, en pleine résolution : le moyen le plus rapide de vérifier le cadrage.",
            ));
        });
        return;
    }
    let Some(picture) = cx.pictures.get(ui.ctx(), cx.services, &file) else {
        ui.spinner();
        return;
    };
    let texture = match picture {
        Ok(t) => t,
        Err(e) => {
            ui.label(RichText::new(e).color(theme::BAD));
            return;
        }
    };
    let size = texture.resolution_vec2();
    let width = ui.available_width();
    let shown = egui::vec2(width, width * size.y / size.x);
    let response = ui.add(egui::Image::new((texture.id(), shown)).corner_radius(8));
    if s.state != Freshness::Fresh {
        return;
    }
    // the sheet is two columns of frames, in segment order
    let rows = tiles.len().div_ceil(2).max(1);
    let rect = response.rect;
    let (tw, th) = (rect.width() / 2.0, rect.height() / rows as f32);
    let mut seek = None;
    for (i, (id, t)) in tiles.into_iter().enumerate() {
        let (col, row) = (i % 2, i / 2);
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(col as f32 * tw, row as f32 * th), egui::vec2(tw, th));
        let tile = ui.interact(r, ui.scope_id().with(("tile", i)), egui::Sense::click());
        if tile.hovered() {
            ui.painter().rect_stroke(r.shrink(2.0), 6, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Inside);
            ui.painter().text(
                r.left_top() + egui::vec2(10.0, 8.0),
                egui::Align2::LEFT_TOP,
                &id,
                egui::FontId::new(13.0, theme::strong()),
                theme::ACCENT,
            );
        }
        if tile.on_hover_text("Ouvrir l’aperçu à cet instant").clicked() {
            seek = Some(t);
        }
    }
    if let Some(t) = seek {
        view.seek_to(t);
        view.steps.scroll_to_preview = true;
    }
}
