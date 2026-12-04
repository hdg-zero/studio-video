//! Step 5, Exporter (`steps/export.rs` and `renders.rs` of the web UI): a quick 720p draft, then
//! the final 1080p video; the videos of `out/`, and the render options.

use super::{active_job, intro, mood_colour, timeline_first};
use crate::format::{ago, bytes};
use crate::project::{ProjectView, Shell};
use crate::services::Slot;
use crate::{forms, icons, theme};
use chronophone_core::status::{Freshness, RenderFile};
use chronophone_protocol::{ActionKind, ActionOptions};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What the export screen remembers.
#[derive(Default)]
pub struct State {
    selected: Option<String>,
    options_open: bool,
    only: Vec<String>,
    gpu: String,
    workers: String,
    posters: HashMap<(String, u64), Poster>,
}

enum Poster {
    Loading(Slot<Result<egui::ColorImage, String>>),
    Ready(egui::TextureHandle),
    Failed,
}

/// A frame from the middle of a video, through ffmpeg (no file written).
fn poster(file: &Path) -> Result<egui::ColorImage, String> {
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(file)
        .output()
        .map_err(|e| e.to_string())?;
    let duration: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap_or(0.0);
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{:.2}", duration / 2.0), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale=960:-2", "-f", "image2pipe", "-vcodec", "png", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let img = image::load_from_memory(&out.stdout).map_err(|e| e.to_string())?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Opens a file or folder with the desktop's default application.
pub fn open_externally(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    std::process::Command::new(program).arg(path).spawn().map(drop).map_err(|e| format!("{program} : {e}"))
}

/// The export step.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("screens show once the project is loaded");
    let has_draft = d.status.renders.iter().any(|r| r.name == d.status.outputs.draft && !r.stale);
    let music_fresh = d.status.music.state == Freshness::Fresh;
    let first = timeline_first(d);
    let jobs = view.jobs(cx.jobs);
    let job = active_job(&jobs, &[ActionKind::Render, ActionKind::Make]).cloned();
    let mut render = None;
    intro(
        ui,
        cx,
        "Exporter la vidéo",
        |ui| {
            ui.label("Commencez par un brouillon 720p pour juger du rythme, puis lancez la vidéo finale 1080p. Seuls les morceaux modifiés depuis le dernier rendu sont recalculés, et un rendu arrêté reprend où il en était.");
            if !music_fresh {
                ui.label(
                    RichText::new("La musique n’est pas à jour : la vidéo sortira avec l’ancien son ou sans son.")
                        .small()
                        .color(theme::WARN),
                );
            }
        },
        job.as_ref(),
        Some(|ui: &mut egui::Ui| {
            let button = |ui: &egui::Ui, label: &str, primary: bool| {
                if primary {
                    egui::Button::image_and_text(
                        icons::image(ui.ctx(), "film", 16.0, theme::ACCENT_INK),
                        RichText::new(label).color(theme::ACCENT_INK),
                    )
                    .fill(theme::ACCENT)
                } else {
                    icons::button(ui, "film", label.to_owned())
                }
            };
            if ui.add(button(ui, "Vidéo finale 1080p", has_draft)).clicked() {
                render = Some(false);
            }
            if ui.add(button(ui, "Brouillon 720p", !has_draft)).clicked() {
                render = Some(true);
            }
        }),
    );
    if let Some(draft) = render {
        let mut steps = first;
        steps.push((ActionKind::Render, ActionOptions { draft: draft.then_some(true), ..ActionOptions::default() }));
        view.run(cx.services, steps);
    }
    renders(view, ui, cx);
    ui.add_space(12.0);
    render_form(view, ui, cx);
}

fn renders(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let status = &view.detail().expect("loaded").status;
    let root = PathBuf::from(&status.root);
    let list = status.renders.clone();
    let by = |n: &str| list.iter().find(|r| r.name == n);
    let shown: Option<RenderFile> = view
        .steps
        .export
        .selected
        .as_deref()
        .and_then(by)
        .or_else(|| by(&status.outputs.final_))
        .or_else(|| by(&status.outputs.draft))
        .or(list.first())
        .cloned();
    let Some(r) = shown else {
        theme::panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::h2("Aucun rendu"));
            ui.label(theme::muted("Lancez un brouillon 720p pour juger du rythme, puis le rendu final."));
        });
        return;
    };
    let file = root.join(&r.file);
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() * 0.62).min(760.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                let state = &mut view.steps.export;
                let key = (r.name.clone(), r.mtime.to_bits());
                let entry = state.posters.entry(key).or_insert_with(|| {
                    let slot = Slot::default();
                    let (out, f) = (slot.clone(), file.clone());
                    cx.services.blocking(move || poster(&f), move |p| out.put(p));
                    Poster::Loading(slot)
                });
                if let Poster::Loading(slot) = entry
                    && let Some(p) = slot.take()
                {
                    *entry = match p {
                        Ok(img) => Poster::Ready(ui.ctx().load_texture(
                            format!("poster-{}", r.name),
                            img,
                            egui::TextureOptions::LINEAR,
                        )),
                        Err(_) => Poster::Failed,
                    };
                }
                let frame_h = width * 9.0 / 16.0;
                match entry {
                    Poster::Ready(t) => {
                        let size = t.resolution_vec2();
                        let h = (width * size.y / size.x).min(frame_h * 1.8);
                        ui.add(egui::Image::new((t.id(), egui::vec2(h * size.x / size.y, h))).corner_radius(8));
                    }
                    Poster::Loading(_) => {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, frame_h), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 8, egui::Color32::BLACK);
                    }
                    Poster::Failed => {}
                }
                ui.horizontal(|ui| {
                    let play = egui::Button::image_and_text(
                        icons::image(ui.ctx(), "play", 16.0, theme::ACCENT_INK),
                        RichText::new("Lire la vidéo").color(theme::ACCENT_INK),
                    )
                    .fill(theme::ACCENT);
                    if ui.add(play).on_hover_text("Dans le lecteur vidéo du système").clicked()
                        && let Err(e) = open_externally(&file)
                    {
                        cx.toasts.notify(e, true);
                    }
                    if ui.add(icons::button(ui, "folder", "Ouvrir le dossier")).clicked()
                        && let Err(e) = open_externally(file.parent().unwrap_or(&root))
                    {
                        cx.toasts.notify(e, true);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::small(format!("{} · {} · {}", r.file, bytes(r.size as f64), ago(r.mtime))));
                    if r.stale {
                        ui.label(
                            RichText::new("· plus ancien que les dernières modifications").small().color(theme::WARN),
                        );
                    }
                });
            });
            ui.vertical(|ui| {
                for item in &list {
                    let active = item.name == r.name;
                    let frame = egui::Frame::new()
                        .fill(if active { theme::PANEL_3 } else { egui::Color32::TRANSPARENT })
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(10, 6));
                    let inner = frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&item.name).strong());
                        ui.horizontal(|ui| {
                            ui.label(theme::small(format!(
                                "{}{} · {}",
                                if item.draft { "brouillon · " } else { "" },
                                bytes(item.size as f64),
                                ago(item.mtime)
                            )));
                            if item.stale {
                                ui.label(RichText::new("périmé").small().color(theme::WARN));
                            }
                        });
                    });
                    let resp = ui.interact(
                        inner.response.rect,
                        ui.scope_id().with(("render", &item.name)),
                        egui::Sense::click(),
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        view.steps.export.selected = Some(item.name.clone());
                    }
                }
            });
        });
    });
}

fn render_form(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("loaded");
    let segments: Vec<(String, String)> = d
        .timeline
        .segments
        .iter()
        .map(|s| {
            let mood = if s.spec.id == chronophone_core::capsule::CREDITS_ID {
                "credits".to_owned()
            } else {
                s.spec.mood.clone()
            };
            (s.spec.id.clone(), mood)
        })
        .collect();
    let cache = format!(
        "Cache : {} morceaux ({}). Seuls les morceaux dont la scène, le texte ou les réglages ont changé sont rendus de nouveau ; un rendu arrêté reprend où il en était.",
        d.status.cache.chunks,
        bytes(d.status.cache.bytes as f64),
    );
    let state = &mut view.steps.export;
    if state.gpu.is_empty() {
        "auto".clone_into(&mut state.gpu);
    }
    let mut run = None;
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let header = ui.horizontal(|ui| {
            let icon = if state.options_open { "down" } else { "chevron" };
            icons::show(ui, icon, 14.0, theme::MUTED);
            ui.label(RichText::new("Rendu partiel et options").strong());
            ui.label(theme::small("quelques segments seulement, GPU ou CPU, nombre de workers"));
        });
        let toggle = ui.interact(header.response.rect, ui.scope_id().with("options"), egui::Sense::click());
        if toggle.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            state.options_open = !state.options_open;
        }
        if !state.options_open {
            return;
        }
        ui.add_space(8.0);
        forms::caption(ui, "Segments");
        ui.horizontal_wrapped(|ui| {
            for (id, mood) in &segments {
                let on = state.only.contains(id);
                let colour = mood_colour(mood);
                let chip = egui::Button::new(RichText::new(id).small().color(if on {
                    theme::ACCENT_INK
                } else {
                    theme::TEXT
                }))
                .fill(if on { colour } else { theme::PANEL_2 })
                .stroke(egui::Stroke::new(1.0, colour))
                .corner_radius(12);
                if ui.add(chip).clicked() {
                    if let Some(i) = state.only.iter().position(|x| x == id) {
                        state.only.remove(i);
                    } else {
                        state.only.push(id.clone());
                    }
                }
            }
        });
        ui.label(theme::small(if state.only.is_empty() {
            "tous (cliquer pour n’en rendre que certains)"
        } else {
            "le son suit si la sélection est contiguë"
        }));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let options = [("auto", "auto"), ("gpu", "GPU obligatoire"), ("cpu", "CPU (rasteriseur logiciel)")];
            ui.vertical(|ui| {
                if let Some(g) = forms::choice(ui, egui::Id::unique("render-gpu"), "Rendu", &state.gpu, &options) {
                    state.gpu = g;
                }
                ui.label(theme::small("auto : GPU si disponible"));
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                forms::caption(ui, "Workers en parallèle");
                ui.add(egui::TextEdit::singleline(&mut state.workers).desired_width(80.0));
                ui.label(theme::small("vide : moitié des threads"));
            });
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(theme::small(&cache)).wrap());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let draft = egui::Button::image_and_text(
                icons::image(ui.ctx(), "film", 16.0, theme::ACCENT),
                RichText::new("Brouillon avec ces options").color(theme::ACCENT),
            )
            .fill(theme::ACCENT.linear_multiply(0.12));
            if ui.add(draft).clicked() {
                run = Some(true);
            }
            if ui.add(icons::button(ui, "film", "Final avec ces options")).clicked() {
                run = Some(false);
            }
        });
    });
    if let Some(draft) = run {
        let s = &view.steps.export;
        let options = ActionOptions {
            draft: Some(draft),
            gpu: Some(s.gpu.clone()),
            only: Some(s.only.clone()).filter(|o| !o.is_empty()),
            workers: s.workers.trim().parse::<f64>().ok().filter(|w| *w != 0.0).map(|w| w as u32),
            ..ActionOptions::default()
        };
        view.run(cx.services, vec![(ActionKind::Render, options)]);
    }
}
