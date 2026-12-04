//! The left column (brand, projects, new project, machine state) and the home page (project
//! cards, machine diagnosis): `app.rs` of the web UI.

use crate::project::Tab;
use crate::{App, Route, format};
use crate::{icons, theme};
use chronophone_protocol::DoctorReport;
use eframe::egui::{self, RichText};
use unicode_normalization::UnicodeNormalization as _;

/// The folder name proposed for a title: accents dropped, lowercase, runs of other characters
/// as `-`, 40 characters at most.
pub fn project_slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        let c = c.to_lowercase().next().unwrap_or(c);
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}

/// The "new project" form of the left column.
#[derive(Default)]
pub struct NewProject {
    open: bool,
    title: String,
    vertical: bool,
    focus: bool,
}

/// The left column.
pub fn sidebar(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::left("sidebar")
        .resizable(false)
        .exact_size(260.0)
        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 14)))
        .show(ui, |ui| {
            let brand = ui
                .horizontal(|ui| {
                    egui::Frame::new().fill(theme::ACCENT).corner_radius(6).inner_margin(5).show(ui, |ui| {
                        icons::show(ui, "play", 14.0, theme::ACCENT_INK);
                    });
                    ui.label(RichText::new("Chronophone").font(egui::FontId::new(17.0, theme::strong())));
                })
                .response;
            let brand = ui.interact(brand.rect, ui.scope_id().with("brand"), egui::Sense::click());
            if brand.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.open(Route::Home);
            }
            ui.add_space(10.0);
            egui::Panel::bottom("sidebar-foot")
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 8)))
                .show(ui, |ui| foot(app.doctor.as_ref(), ui));
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(theme::small("PROJETS"));
                    projects(app, ui);
                    ui.add_space(8.0);
                    new_project(app, ui);
                });
            });
        });
}

fn projects(app: &mut App, ui: &mut egui::Ui) {
    let current = match &app.route {
        Route::Project(name, tab) => Some((name.clone(), *tab)),
        Route::Home => None,
    };
    let mut go = None;
    for p in app.projects.as_deref().unwrap_or_default() {
        let active = current.as_ref().is_some_and(|(n, _)| *n == p.name);
        let tab = current.as_ref().filter(|_| active).map_or(Tab::Ecrire, |(_, t)| *t);
        let fill = if active { theme::PANEL_3 } else { egui::Color32::TRANSPARENT };
        let frame = egui::Frame::new().fill(fill).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6));
        let inner = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&p.title).font(egui::FontId::new(14.0, theme::strong())));
            if p.error.is_some() {
                ui.label(RichText::new("capsule invalide").small().color(theme::WARN));
            } else {
                ui.label(theme::small(format!("{} segments · {}", p.segments, format::ago(p.mtime))));
            }
        });
        let hover = p.error.clone().unwrap_or_else(|| p.root.clone());
        let response = ui.interact(inner.response.rect, ui.scope_id().with(("project", &p.name)), egui::Sense::click());
        if response.on_hover_text(hover).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            go = Some(Route::Project(p.name.clone(), tab));
        }
    }
    if let Some(route) = go {
        app.open(route);
    }
}

fn new_project(app: &mut App, ui: &mut egui::Ui) {
    let form = &mut app.new_project;
    if !form.open {
        if ui.add(icons::button(ui, "plus", "Nouveau projet").frame(false)).clicked() {
            form.open = true;
            form.focus = true;
        }
        return;
    }
    let name = project_slug(&form.title);
    let mut submit = false;
    theme::panel().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.label(theme::h2("Titre"));
        let edit = ui.add(egui::TextEdit::singleline(&mut form.title).desired_width(f32::INFINITY));
        if std::mem::take(&mut form.focus) {
            edit.request_focus();
        }
        if edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            form.open = false;
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit = true;
        }
        ui.label(theme::small(if name.is_empty() {
            "ex. « La tour de Babel »".to_owned()
        } else {
            format!("dossier : projects/{name}")
        }));
        ui.add_space(4.0);
        ui.label(theme::h2("Format"));
        egui::ComboBox::from_id_salt("format")
            .width(ui.available_width())
            .selected_text(if form.vertical { "Vertical court (9:16)" } else { "Horizontal (16:9)" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut form.vertical, false, "Horizontal (16:9)");
                ui.selectable_value(&mut form.vertical, true, "Vertical court (9:16)");
            });
        ui.label(theme::small(if form.vertical {
            "1080×1920, pour Shorts, Reels, TikTok"
        } else {
            "1920×1080, capsule classique"
        }));
        ui.horizontal(|ui| {
            if ui.add_enabled(!name.is_empty(), theme::primary("Créer")).clicked() {
                submit = true;
            }
            if ui.add(egui::Button::new("Annuler").frame(false)).clicked() {
                form.open = false;
            }
        });
    });
    if submit && !name.is_empty() {
        let title = form.title.trim().to_owned();
        let created =
            chronophone_core::scaffold::create_project(&name, Some(&title), Some(&app.services.root), form.vertical);
        match created {
            Ok(_) => {
                app.toasts.notify(format!("projet « {title} » créé"), false);
                *form = NewProject::default();
                app.projects_stale = true;
                app.open(Route::Project(name, Tab::Ecrire));
            }
            Err(e) => app.toasts.notify(e.to_string(), true),
        }
    }
}

fn foot(doctor: Option<&DoctorReport>, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if let Some(gpu) = doctor.and_then(|d| d.gpu.as_ref()) {
            let (text, colour) = if gpu.hardware { ("GPU", theme::OK) } else { ("CPU (lent)", theme::WARN) };
            icons::show(ui, "cpu", 12.0, colour);
            ui.label(theme::small(text)).on_hover_text(&gpu.renderer);
        } else {
            ui.label(theme::small("diagnostic…"));
        }
    });
}

/// The home page: the projects as cards, then the machine.
pub fn home(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(32, 28)).show(ui, |ui| {
            ui.heading("Capsules");
            ui.label(theme::muted(
                "Écrire la narration, générer voix et musique, vérifier le cadrage, rendre la vidéo.",
            ));
            ui.add_space(16.0);
            if app.projects.as_ref().is_some_and(Vec::is_empty) {
                theme::panel().show(ui, |ui| {
                    ui.label(theme::h2("Aucun projet"));
                    ui.label(theme::muted("Créez-en un avec « Nouveau projet » dans la colonne de gauche."));
                });
                ui.add_space(16.0);
            }
            cards(app, ui);
            ui.add_space(20.0);
            machine(app, ui);
        });
    });
}

fn cards(app: &mut App, ui: &mut egui::Ui) {
    let mut go = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);
        for p in app.projects.as_deref().unwrap_or_default() {
            let inner = theme::panel().show(ui, |ui| {
                ui.set_width(240.0);
                ui.set_min_height(86.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&p.title).font(egui::FontId::new(16.0, theme::strong())));
                    match &p.error {
                        Some(e) => ui.label(RichText::new(e.split('\n').next().unwrap_or_default()).color(theme::WARN)),
                        None => ui.label(theme::muted(format!("{} segments", p.segments))),
                    };
                    ui.label(theme::small(format!("modifié {}", format::ago(p.mtime))));
                });
            });
            let r = ui.interact(inner.response.rect, ui.scope_id().with(("card", &p.name)), egui::Sense::click());
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                go = Some(Route::Project(p.name.clone(), Tab::Ecrire));
            }
        }
    });
    if let Some(route) = go {
        app.open(route);
    }
}

fn machine(app: &mut App, ui: &mut egui::Ui) {
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width().min(760.0));
        ui.horizontal(|ui| {
            ui.label(theme::h2("Machine"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if app.checking { "Diagnostic…" } else { "Refaire le diagnostic" };
                if ui.add_enabled(!app.checking, icons::button(ui, "refresh", label).frame(false)).clicked() {
                    app.diagnose();
                }
            });
        });
        match &app.doctor {
            Some(d) => {
                ui.label(theme::small(format!("{} threads CPU", d.cpu_threads)));
                ui.spacing_mut().interact_size.y = 18.0;
                for c in &d.checks {
                    let (mark, colour) = if c.ok {
                        ("check", theme::OK)
                    } else if c.blocking {
                        ("close", theme::BAD)
                    } else {
                        ("alert", theme::WARN)
                    };
                    ui.horizontal(|ui| {
                        icons::show(ui, mark, 14.0, colour);
                        ui.label(RichText::new(&c.label).font(egui::FontId::new(14.0, theme::strong())));
                        ui.label(theme::small(&c.detail));
                    });
                }
                if d.gpu.as_ref().is_some_and(|g| !g.hardware) {
                    ui.add_space(6.0);
                    ui.label(RichText::new(
                        "Rendu sur rasteriseur logiciel : nettement plus lent. Voir docs/performance.md pour activer le GPU sous Arch Linux.",
                    ).color(theme::WARN));
                }
            }
            None => {
                ui.label(theme::muted("Diagnostic en cours (GPU, ffmpeg, compilateur Rust)…"));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::project_slug;

    #[test]
    fn slugs_like_the_web_ui() {
        assert_eq!(project_slug("La tour de Babel"), "la-tour-de-babel");
        assert_eq!(project_slug("  Été : l'œuvre — n°2 ?"), "ete-l-uvre-n-2");
        assert_eq!(project_slug("¿¡!"), "");
        assert_eq!(project_slug(&"a".repeat(50)), "a".repeat(40));
        assert_eq!(project_slug(&format!("{} y", "x".repeat(39))), format!("{}-", "x".repeat(39)));
    }
}
