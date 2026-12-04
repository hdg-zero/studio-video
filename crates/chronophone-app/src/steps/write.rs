//! Step 1, Écrire (`steps/write.rs` of the web UI): the narration as a list of segments. The
//! text said by the voice comes first; headline, chapter tag, mood and identifier are secondary.

use super::{intro, next_step};
use crate::draft::{segments, segments_mut, text};
use crate::format::seconds;
use crate::moods::{mood_color, mood_label};
use crate::project::{ProjectView, Shell, Tab};
use crate::{forms, icons, theme, visual};
use chronophone_core::js::str_len;
use chronophone_core::status::Freshness;
use eframe::egui::{self, RichText};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::Path;

/// What the narration screen remembers.
#[derive(Default)]
pub struct State {
    subject: String,
    scroll_to: Option<usize>,
    focus: Option<usize>,
    confirm_delete: Option<usize>,
}

/// A segment id not used yet: `segment-<n>`.
fn unique_id(list: &[Value]) -> String {
    let ids: HashSet<String> = list.iter().map(|s| text(s.get("id"))).collect();
    let mut n = list.len() + 1;
    while ids.contains(&format!("segment-{n}")) {
        n += 1;
    }
    format!("segment-{n}")
}

/// A prompt about one segment, from its id.
type Prompt = fn(&str) -> String;

/// What the assistant can do for one segment.
const AI_ACTIONS: [(&str, Prompt); 6] = [
    ("Réécrire plus clairement", |id| {
        format!(
            "Réécris le texte du segment « {id} » pour qu'il soit plus clair et plus vivant à l'oral, sans changer le sens ni la longueur."
        )
    }),
    ("Raccourcir", |id| format!("Raccourcis le texte du segment « {id} » d'environ un tiers en gardant l'essentiel.")),
    ("Préparer pour la voix", |id| {
        format!(
            "Dans le segment « {id} », écris en toutes lettres les nombres, dates et sigles, et reformule ce qui se lit mal à voix haute."
        )
    }),
    ("Proposer titre et chapitre", |id| {
        format!("Propose un titre à l'écran (key) et un repère de chapitre (label) pour le segment « {id} ».")
    }),
    ("Choisir un plan sans code", |id| {
        format!(
            "Propose pour le segment « {id} » le plan tout prêt (visual) qui l'illustre le mieux : titre, citation, chiffre, liste, graphique, frise, ou image / vidéo si un fichier de media/ convient. Pas de scène 3D."
        )
    }),
    ("Écrire la scène 3D", |id| {
        format!(
            "Écris la scène 3D du segment « {id} » : le fichier scenes/{id}.rs complet. L'image illustre le texte, le sujet reste à droite quand un titre est affiché en haut à gauche, et la caméra bouge."
        )
    }),
];

/// The voice duration of each segment of the draft: measured when its clip is up to date with
/// its text, else estimated from the text.
fn durations(view: &ProjectView) -> Vec<f64> {
    let Some(d) = view.detail() else { return Vec::new() };
    let speed = d.resolved.timing.reading_speed;
    segments(&view.draft)
        .iter()
        .map(|s| {
            let id = text(s.get("id"));
            let t = text(s.get("text"));
            let st = d.status.segments.iter().find(|x| x.id == id);
            let saved = d.resolved.segments.iter().find(|x| x.id == id).map(|x| x.text.as_str());
            match st {
                Some(st) if st.voice == Freshness::Fresh && saved == Some(t.as_str()) => st.dur,
                _ => str_len(&t) as f64 / speed,
            }
        })
        .collect()
}

/// The colour of a mood.
pub fn mood_colour(mood: &str) -> egui::Color32 {
    egui::Color32::from_hex(mood_color(mood)).unwrap_or(theme::MUTED)
}

fn set_field(view: &mut ProjectView, i: usize, name: &str, value: String) {
    view.edit(|c| {
        if let Some(Value::Object(s)) = segments_mut(c).get_mut(i) {
            s.insert(name.to_owned(), Value::String(value));
        }
    });
}

fn insert(view: &mut ProjectView, at: usize) {
    view.edit(|c| {
        let list = segments_mut(c);
        let mut seg = Map::new();
        seg.insert("id".into(), Value::String(unique_id(list)));
        seg.insert("mood".into(), json!("calm"));
        seg.insert("text".into(), json!(""));
        list.insert(at.min(list.len()), Value::Object(seg));
    });
    view.steps.write.focus = Some(at);
    view.steps.write.scroll_to = Some(at);
}

fn move_by(view: &mut ProjectView, i: usize, by: isize) {
    view.edit(|c| {
        let list = segments_mut(c);
        let j = i as isize + by;
        if j >= 0 && (j as usize) < list.len() {
            list.swap(i, j as usize);
        }
    });
}

fn remove(view: &mut ProjectView, i: usize) {
    view.edit(|c| {
        let list = segments_mut(c);
        if i < list.len() {
            list.remove(i);
        }
    });
}

/// The narration editor.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let mut ask: Option<(String, String)> = None;
    intro(
        ui,
        cx,
        "Écrire la narration",
        |ui| {
            theme::rich(
                ui,
                &[
                    ("Un segment par idée : le ", false),
                    ("texte", true),
                    (" est exactement ce que dira la voix, le ", false),
                    ("titre", true),
                    (" s'affiche à l'écran, l'", false),
                    ("ambiance", true),
                    (" guide la musique. Tout s'enregistre automatiquement.", false),
                ],
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                icons::show(ui, "sparkle", 16.0, theme::ACCENT);
                let state = &mut view.steps.write;
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut state.subject)
                        .hint_text("Sujet de la capsule, ex. « la tour de Babel » : l'assistant écrit une première version")
                        .desired_width(ui.available_width() - 190.0),
                );
                let subject = state.subject.trim().to_owned();
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!subject.is_empty(), egui::Button::new("Écrire")).clicked() || enter)
                    && !subject.is_empty()
                {
                    ask = Some((
                        format!("Écris la narration complète d'une capsule sur ce sujet : {subject}\nUtilise une seule opération replace avec tous les segments, puis des set pour le titre (title), le surtitre (kicker) et la phrase finale (closingLine). Pas de scène pour l'instant."),
                        format!("Écrire la narration : {subject}"),
                    ));
                    state.subject.clear();
                }
                if ui.add(egui::Button::new("Relire tout").frame(false)).clicked() {
                    ask = Some((
                        "Relis toute la narration : clarté à l’oral, rythme, enchaînements, longueur des segments, cohérence entre l’accroche et la fin. Donne tes remarques principales puis propose les modifications.".to_owned(),
                        "Relire toute la narration".to_owned(),
                    ));
                }
            });
        },
        None,
        None::<fn(&mut egui::Ui)>,
    );
    if let Some((prompt, display)) = ask {
        view.ask(prompt, Some(display), None);
    }

    let durations = durations(view);
    timeline_bar(view, ui, &durations);
    let video = view.detail().map_or(0.0, |d| d.timeline.duration);
    ui.label(theme::small(format!(
        "Voix ≈ {} · vidéo ≈ {} avec les respirations et le générique",
        seconds(durations.iter().sum()),
        seconds(video),
    )));
    ui.add_space(8.0);

    let global: Vec<(String, String)> = view
        .issues
        .iter()
        .filter(|x| {
            !x.path.strip_prefix("segments.").is_some_and(|r| {
                r.split_once('.').is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
        })
        .map(|x| (if x.path.is_empty() { "capsule".to_owned() } else { x.path.clone() }, x.message.clone()))
        .collect();
    for (path, message) in global {
        theme::panel().stroke(egui::Stroke::new(1.0, theme::BAD)).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icons::show(ui, "alert", 16.0, theme::BAD);
                ui.label(format!("{path} : {message}"));
            });
        });
    }

    let count = segments(&view.draft).len();
    for i in 0..count {
        segment_card(view, ui, i, count, &durations, cx);
        ui.vertical_centered(|ui| {
            if icons::bare(ui, "plus", 14.0, theme::MUTED, "Insérer un segment ici").clicked() {
                insert(view, i + 1);
            }
        });
    }
    if count == 0 && ui.add(icons::button(ui, "plus", "Ajouter un segment")).clicked() {
        insert(view, 0);
    }
    confirm_delete(view, ui);
    next_step(view, ui, Tab::Voix, "Étape suivante : les voix");
}

/// One bar per segment, as long as its voice; a click shows the segment.
fn timeline_bar(view: &mut ProjectView, ui: &mut egui::Ui, durations: &[f64]) {
    let bars: Vec<(String, String, f64)> = segments(&view.draft)
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mood = text(s.get("mood"));
            (
                text(s.get("id")),
                if mood.is_empty() { "calm".to_owned() } else { mood },
                durations.get(i).copied().unwrap_or(0.0),
            )
        })
        .collect();
    let total: f64 = bars.iter().map(|b| b.2 + 2.0).sum();
    if bars.is_empty() || total <= 0.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
    let gap = 3.0;
    let width = rect.width() - gap * (bars.len() - 1) as f32;
    let mut x = rect.left();
    for (i, (id, mood, dur)) in bars.into_iter().enumerate() {
        let w = (width * ((dur + 2.0) / total) as f32).max(2.0);
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height()));
        let response = ui.interact(r, ui.scope_id().with(("bar", i)), egui::Sense::click());
        let colour = mood_colour(&mood);
        let fill = if response.hovered() { colour } else { colour.linear_multiply(0.55) };
        ui.painter().rect_filled(r, 5, fill);
        let galley = ui.painter().layout_no_wrap(id.clone(), egui::FontId::proportional(11.0), theme::ACCENT_INK);
        if galley.size().x + 8.0 < w {
            ui.painter().galley(r.left_center() + egui::vec2(6.0, -galley.size().y / 2.0), galley, theme::ACCENT_INK);
        }
        if response.on_hover_text(format!("{id} · {}", seconds(dur))).clicked() {
            view.steps.write.scroll_to = Some(i);
        }
        x += w + gap;
    }
    ui.add_space(4.0);
}

fn segment_card(
    view: &mut ProjectView,
    ui: &mut egui::Ui,
    i: usize,
    count: usize,
    durations: &[f64],
    cx: &mut Shell<'_>,
) {
    let seg = segments(&view.draft).get(i).cloned().unwrap_or(Value::Null);
    let id = text(seg.get("id"));
    let mood = text(seg.get("mood"));
    let mood = if mood.is_empty() { "calm".to_owned() } else { mood };
    let body = text(seg.get("text"));
    let issue =
        |name: &str| view.issues.iter().find(|x| x.path == format!("segments.{i}.{name}")).map(|x| x.message.clone());
    let (id_issue, text_issue) = (issue("id"), issue("text"));
    let detail = view.detail().expect("screens show once the project is loaded");
    let status = detail.status.segments.iter().find(|s| s.id == id).cloned();
    let changed = detail.resolved.segments.iter().find(|s| s.id == id).is_some_and(|s| s.text != body);
    let at = detail.timeline.segments.iter().find(|s| s.spec.id == id).map(|s| s.t0);
    let moods = detail.moods.clone();
    let has_visual = seg.get("visual").is_some_and(|v| !v.is_null());
    let voice = match &status {
        None => "nouveau",
        Some(st) if changed || st.voice == Freshness::Stale => "à refaire",
        Some(st) if st.voice == Freshness::Fresh => "prête",
        Some(_) => "à générer",
    };
    let colour = mood_colour(&mood);

    let frame = theme::panel().inner_margin(egui::Margin { left: 18, right: 16, top: 12, bottom: 12 });
    let card = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new((i + 1).to_string()).font(egui::FontId::new(15.0, theme::strong())).color(colour));
            ui.scope(|ui| {
                forms::invalid_frame(ui, id_issue.is_some());
                let mut value = id.clone();
                let r = ui
                    .add(egui::TextEdit::singleline(&mut value).font(egui::TextStyle::Monospace).desired_width(170.0));
                let r =
                    r.on_hover_text(id_issue.clone().unwrap_or_else(|| {
                        "Identifiant : nomme aussi le fichier de la scène, scenes/<id>.rs".to_owned()
                    }));
                if r.changed() {
                    set_field(view, i, "id", value);
                }
            });
            let label = mood_label(&mood).map_or_else(|| mood.clone(), str::to_owned);
            theme::dot(ui, colour);
            egui::ComboBox::from_id_salt(("mood", i))
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for m in &moods {
                        let name = mood_label(m).map_or_else(|| m.clone(), str::to_owned);
                        if ui.selectable_label(*m == mood, RichText::new(name).color(mood_colour(m))).clicked() {
                            set_field(view, i, "mood", m.clone());
                        }
                    }
                })
                .response
                .on_hover_text("Ambiance : guide la musique");
            if status.as_ref().is_some_and(|st| !st.scene) && !has_visual {
                ui.label(RichText::new("sans scène").small().color(theme::WARN))
                    .on_hover_text(format!("Pas de fichier scenes/{id}.rs : image par défaut"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                more_menu(view, ui, i, count, at);
                let button = egui::Button::image_and_text(
                    icons::image(ui.ctx(), "sparkle", 16.0, theme::ACCENT),
                    RichText::new("Assistant").color(theme::ACCENT),
                )
                .fill(theme::ACCENT.linear_multiply(0.12));
                egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                    for (label, prompt) in &AI_ACTIONS {
                        if ui.button(*label).clicked() {
                            view.ask(prompt(&id), Some(format!("{label} · {id}")), Some(id.clone()));
                            ui.close();
                        }
                    }
                });
            });
        });
        ui.scope(|ui| {
            forms::invalid_frame(ui, text_issue.is_some());
            let mut value = body.clone();
            let rows = str_len(&body).div_ceil(90).max(2);
            let r = ui.add(
                egui::TextEdit::multiline(&mut value)
                    .hint_text("Ce que dit la voix. Phrases courtes, nombres en toutes lettres.")
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY),
            );
            if view.steps.write.focus == Some(i) {
                r.request_focus();
                view.steps.write.focus = None;
            }
            if r.changed() {
                set_field(view, i, "text", value);
            }
        });
        if let Some(m) = &text_issue {
            forms::issue(ui, m);
        }
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 12.0) / 2.0).max(200.0);
            if let Some(s) = forms::labelled(
                ui,
                "Titre à l’écran",
                &text(seg.get("key")),
                "facultatif · <small> pour une 2e ligne",
                w,
            ) {
                set_field(view, i, "key", s);
            }
            if let Some(s) =
                forms::labelled(ui, "Chapitre", &text(seg.get("label")), "facultatif · ex. 1786 · Russie", w)
            {
                set_field(view, i, "label", s);
            }
        });
        visual::editor(view, ui, i, cx);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let vc = match voice {
                "prête" => theme::OK,
                "à refaire" => theme::WARN,
                _ => theme::MUTED,
            };
            icons::show(ui, "mic", 13.0, vc);
            ui.label(RichText::new(format!("voix {voice}")).small().color(vc));
            ui.label(theme::small(format!(
                "{} caractères · {}",
                str_len(&body),
                seconds(durations.get(i).copied().unwrap_or(0.0))
            )));
            if let Some(m) = &id_issue {
                forms::issue(ui, &format!("identifiant : {m}"));
            }
            let has_clip = status.as_ref().is_some_and(|st| st.voice != Freshness::Missing) && !changed;
            if has_clip {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let path = cx.services.root.join(view.name()).join("voice").join(format!("{id}.wav"));
                    voice_player(ui, cx, &format!("{}/{id}", view.name()), &path);
                });
            }
        });
    });
    // the mood's stripe on the left edge
    let r = card.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(r.left_top() + egui::vec2(1.0, 8.0), egui::pos2(r.left() + 4.0, r.bottom() - 8.0)),
        2,
        colour,
    );
    if view.steps.write.scroll_to == Some(i) {
        card.response.scroll_to_me(Some(egui::Align::Center));
        view.steps.write.scroll_to = None;
    }
}

fn more_menu(view: &mut ProjectView, ui: &mut egui::Ui, i: usize, count: usize, at: Option<f64>) {
    let more =
        egui::Button::new(icons::image(ui.ctx(), "more", 16.0, theme::TEXT).alt_text("Plus d’actions")).frame(false);
    egui::containers::menu::MenuButton::from_button(more).ui(ui, |ui| {
        if ui.add_enabled(i > 0, icons::button(ui, "up", "Monter")).clicked() {
            move_by(view, i, -1);
            ui.close();
        }
        if ui.add_enabled(i + 1 < count, icons::button(ui, "down", "Descendre")).clicked() {
            move_by(view, i, 1);
            ui.close();
        }
        if ui.add(icons::button(ui, "plus", "Insérer un segment après")).clicked() {
            insert(view, i + 1);
            ui.close();
        }
        if let Some(t0) = at
            && ui.add(icons::button(ui, "play", "Voir dans l’aperçu")).clicked()
        {
            view.seek_to(t0);
            ui.close();
        }
        let danger = egui::Button::image_and_text(
            icons::image(ui.ctx(), "trash", 16.0, theme::BAD),
            RichText::new("Supprimer").color(theme::BAD),
        );
        if ui.add(danger).clicked() {
            let empty = segments(&view.draft).get(i).is_some_and(|s| text(s.get("text")).trim().is_empty());
            if empty {
                remove(view, i);
            } else {
                view.steps.write.confirm_delete = Some(i);
            }
            ui.close();
        }
    });
}

fn confirm_delete(view: &mut ProjectView, ui: &mut egui::Ui) {
    let Some(i) = view.steps.write.confirm_delete else { return };
    let id = segments(&view.draft).get(i).map(|s| text(s.get("id"))).unwrap_or_default();
    let modal = egui::Modal::new(egui::Id::unique(("confirm-delete", i))).show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        ui.label(format!("Supprimer le segment « {id} » ?"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(theme::primary("Supprimer")).clicked() {
                remove(view, i);
                ui.close();
            }
            if ui.button("Annuler").clicked() {
                ui.close();
            }
        });
    });
    if modal.should_close() {
        view.steps.write.confirm_delete = None;
    }
}

/// Plays a voice clip (`Écouter` / pause).
pub fn voice_player(ui: &mut egui::Ui, cx: &mut Shell<'_>, key: &str, path: &Path) {
    let state = cx.audio.state(key);
    let playing = state != crate::audio::State::Stopped;
    let icon = if playing { "pause" } else { "volume" };
    if ui.add(icons::button(ui, icon, "Écouter").small().frame(false)).clicked() {
        if playing {
            cx.audio.stop();
        } else if let Err(e) = cx.audio.play_file(key, path, 0.0) {
            cx.toasts.notify(e, true);
        }
    }
    if playing {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// A player for a long clip: play / pause, position, seek.
pub fn audio_player(ui: &mut egui::Ui, cx: &mut Shell<'_>, key: &str, path: &Path, length: f64) {
    use crate::audio::State;
    let state = cx.audio.state(key);
    ui.horizontal(|ui| {
        let (icon, label) = match state {
            State::Stopped => ("play", "Lire"),
            State::Loading => ("dot", "Chargement…"),
            State::Playing(..) => ("pause", "Pause"),
        };
        if ui.add(icons::button(ui, icon, label)).clicked() {
            let r = if state == State::Stopped {
                cx.audio.play_file(key, path, 0.0)
            } else {
                cx.audio.stop();
                Ok(())
            };
            if let Err(e) = r {
                cx.toasts.notify(e, true);
            }
        }
        let (mut t, total) = match state {
            State::Playing(t, total) => (t, total.max(length)),
            _ => (0.0, length),
        };
        ui.label(
            RichText::new(format!("{} / {}", crate::format::timecode(t), crate::format::timecode(total)))
                .monospace()
                .small(),
        );
        ui.spacing_mut().slider_width = (ui.available_width() - 10.0).max(80.0);
        let slider = egui::Slider::new(&mut t, 0.0..=total.max(0.01)).show_value(false);
        let r = ui.add_enabled(matches!(state, State::Playing(..)), slider);
        if (r.drag_stopped() || (r.changed() && !r.dragged()))
            && let Err(e) = cx.audio.seek(key, t)
        {
            cx.toasts.notify(e, true);
        }
    });
    if state != State::Stopped {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}
