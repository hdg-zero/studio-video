//! Every other field of capsule.json as a form (`settings.rs` of the web UI). Only the fields
//! the user touches are written, so a capsule keeps relying on the defaults it does not set.

use crate::draft::{get_path, js_number, number, set_path};
use crate::project::{ProjectView, Shell};
use crate::services::Slot;
use crate::steps::intro;
use crate::{forms, icons, theme};
use chronophone_protocol::VoiceSearchResult;
use eframe::egui::{self, RichText};
use serde_json::{Value, json};

/// How a field is edited.
#[derive(Clone)]
enum Kind {
    Text,
    TextArea,
    Number,
    Range { min: f64, max: f64, step: f64 },
    Color,
    Bool,
    Select(Vec<(Value, String)>),
}

/// A field of the form.
#[derive(Clone)]
struct Def {
    path: &'static str,
    label: &'static str,
    hint: Option<&'static str>,
    kind: Kind,
    wide: bool,
}

const fn def(path: &'static str, label: &'static str, kind: Kind) -> Def {
    Def { path, label, hint: None, kind, wide: false }
}

impl Def {
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
}

/// A number; its bounds are checked by the capsule's validation, with a message.
fn num(_min: Option<f64>, _max: Option<f64>) -> Kind {
    Kind::Number
}

fn range(min: f64, max: f64, step: f64) -> Kind {
    Kind::Range { min, max, step }
}

const NOTES: [&str; 12] = ["do", "do♯", "ré", "ré♯", "mi", "fa", "fa♯", "sol", "sol♯", "la", "la♯", "si"];

/// "la4" for MIDI note 69.
fn note_name(midi: i64) -> String {
    format!("{}{}", NOTES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

/// A section of the form.
struct Section {
    title: &'static str,
    intro: Option<&'static str>,
    fields: Vec<Def>,
}

fn sections() -> Vec<Section> {
    vec![
        Section {
            title: "Textes",
            intro: None,
            fields: vec![
                def("title", "Titre", Kind::Text).hint("carton d’ouverture et nom du fichier"),
                def("kicker", "Surtitre", Kind::Text).hint("petite ligne au-dessus du titre"),
                def("language", "Langue", Kind::Text).hint("code BCP 47, ex. fr"),
                def("closingLine", "Phrase finale", Kind::TextArea).wide(),
                def("credits", "Générique", Kind::TextArea)
                    .hint("HTML ; <b>…</b> pour la ligne de titre. Doit citer la voix réellement utilisée.")
                    .wide(),
            ],
        },
        Section {
            title: "Voix",
            intro: Some("Changer de modèle ou de voix invalide tous les clips (ils seront régénérés)."),
            fields: vec![
                def("voice.model", "Modèle (OpenRouter)", Kind::Text).wide(),
                def("voice.voice", "Voix fixe", Kind::Text).hint("reference_id Fish Audio, nom de voix…").wide(),
                def("voice.credit", "Crédit", Kind::Text).wide(),
                def("voice.concurrency", "Requêtes en parallèle", num(Some(1.0), Some(16.0))),
            ],
        },
        Section {
            title: "Musique",
            intro: None,
            fields: vec![
                def("music.enabled", "Musique", Kind::Bool),
                def(
                    "music.root",
                    "Tonique",
                    Kind::Select((36..=72).map(|m| (json!(m), format!("{} ({m})", note_name(m)))).collect()),
                ),
                def(
                    "music.major",
                    "Mode",
                    Kind::Select(vec![(json!(false), "mineur".into()), (json!(true), "majeur".into())]),
                ),
                def("music.gain", "Volume de la musique", range(0.0, 2.0, 0.05)),
                def("music.duck", "Retrait sous la voix", range(0.0, 1.0, 0.05)),
                def("music.seed", "Graine", num(None, None)).hint("change les motifs"),
            ],
        },
        Section {
            title: "Apparence",
            intro: None,
            fields: vec![
                def("look.background", "Fond", Kind::Color),
                def("look.accent", "Accent", Kind::Color),
                def("look.bloom", "Halo (bloom)", range(0.0, 2.0, 0.05)),
                def("look.exposure", "Exposition", range(0.3, 2.0, 0.05)),
                def("look.fogDensity", "Brouillard", range(0.0, 0.08, 0.001)),
                def(
                    "look.msaa",
                    "Anticrénelage",
                    Kind::Select(vec![
                        (json!(0), "aucun".into()),
                        (json!(2), "2×".into()),
                        (json!(4), "4×".into()),
                        (json!(8), "8×".into()),
                    ]),
                )
                .hint("appliqué seulement sur GPU"),
            ],
        },
        Section {
            title: "Rythme",
            intro: Some("Chaque segment dure amorce + voix + respiration."),
            fields: vec![
                def("timing.introLead", "Amorce du premier segment (s)", num(Some(0.0), None)),
                def("timing.lead", "Amorce (s)", num(Some(0.0), None)),
                def("timing.tail", "Respiration (s)", num(Some(0.0), None)),
                def("timing.outroTail", "Respiration finale (s)", num(Some(0.0), None)),
                def("timing.credits", "Générique (s)", num(Some(0.0), None)).hint("0 : pas de générique"),
                def("timing.readingSpeed", "Lecture estimée (car./s)", num(Some(1.0), None)),
                def("timing.dips", "Fondus au noir (ouverture, entre segments)", Kind::Bool),
                def(
                    "timing.clock",
                    "Horloge des mouvements lents (3D)",
                    Kind::Select(vec![
                        (json!("video"), "continue sur la vidéo".into()),
                        (json!("segment"), "propre à chaque segment".into()),
                    ]),
                )
                .hint("par segment : retoucher une phrase ne refait que son segment"),
            ],
        },
        Section {
            title: "Format",
            intro: None,
            fields: vec![
                def("format.width", "Largeur (px)", num(Some(2.0), None)),
                def("format.height", "Hauteur (px)", num(Some(2.0), None)),
                def("format.fps", "Images/s", num(Some(1.0), Some(120.0))),
                def("format.pixelRatio", "Densité", num(Some(0.5), None))
                    .hint("pixels de sortie par pixel CSS (1,5 : mise en page 1280×720 rendue en 1080p)"),
                def(
                    "format.container",
                    "Fichier vidéo",
                    Kind::Select(vec![(json!("mp4"), "MP4".into()), (json!("mkv"), "MKV (Matroska)".into())]),
                ),
            ],
        },
        Section {
            title: "Sous-titres",
            intro: Some(
                "Incrustés dans l’image, et/ou à part : un fichier .srt à côté de la vidéo, ou une piste que le lecteur affiche à la demande.",
            ),
            fields: vec![
                def(
                    "subtitles.style",
                    "Style incrusté",
                    Kind::Select(vec![
                        (json!("auto"), "automatique (mot par mot en vertical)".into()),
                        (json!("line"), "une phrase à la fois".into()),
                        (json!("words"), "mot par mot".into()),
                    ]),
                ),
                def("subtitles.burn", "Incrustés dans l’image", Kind::Bool),
                def("subtitles.srt", "Fichier .srt à côté de la vidéo", Kind::Bool),
                def("subtitles.track", "Piste de sous-titres dans la vidéo", Kind::Bool)
                    .hint("MP4 : mov_text ; MKV : SubRip"),
            ],
        },
    ]
}

/// The fields of one section as a grid (also used by the Voix and Musique steps).
pub fn section_fields(view: &mut ProjectView, ui: &mut egui::Ui, title: &str) {
    let Some(section) = sections().into_iter().find(|s| s.title == title) else { return };
    let resolved = view.detail().map(|d| serde_json::to_value(&d.resolved).unwrap_or(Value::Null)).unwrap_or_default();
    // two fields a row; a wide one alone
    let mut rows: Vec<Vec<&Def>> = Vec::new();
    for def in &section.fields {
        match rows.last_mut() {
            Some(row) if !def.wide && row.len() == 1 && !row[0].wide => row.push(def),
            _ => rows.push(vec![def]),
        }
    }
    let mut change: Option<(&'static str, Option<Value>)> = None;
    let field = |ui: &mut egui::Ui, def: &Def, change: &mut Option<(&'static str, Option<Value>)>| {
        let raw = get_path(&view.draft, def.path).cloned();
        let value = raw.clone().or_else(|| get_path(&resolved, def.path).cloned());
        let error = view.issues.iter().find(|i| i.path == def.path).map(|i| i.message.clone());
        forms::caption(ui, def.label);
        ui.scope(|ui| {
            forms::invalid_frame(ui, error.is_some());
            if raw.is_none() {
                // a default: greyed until set
                ui.visuals_mut().override_text_color = Some(theme::MUTED);
            }
            let id = egui::Id::unique(("setting", view.name(), def.path));
            if let Some(v) = input(ui, id, &def.kind, value.as_ref()) {
                *change = Some((def.path, v));
            }
        });
        if let Some(e) = &error {
            forms::issue(ui, e);
        } else if let Some(h) = def.hint {
            ui.add(egui::Label::new(theme::small(h)).wrap());
        }
    };
    for row in rows {
        if let [only] = row.as_slice()
            && only.wide
        {
            field(ui, only, &mut change);
        } else {
            ui.columns(2, |cols| {
                for (col, def) in cols.iter_mut().zip(&row) {
                    field(col, def, &mut change);
                }
            });
        }
        ui.add_space(8.0);
    }
    if let Some((path, v)) = change {
        view.edit(|c| set_path(c, path, v));
    }
}

/// `String(value)` of JavaScript, to compare select options.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map(js_number).unwrap_or_default(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => String::new(),
    }
}

/// `#rrggbb` → colour.
fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    let s = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect::<String>() } else { s.to_owned() };
    if s.len() != 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// One field; the new value when edited (`Some(None)` removes the field).
#[allow(clippy::option_option, reason = "not edited, emptied and set differ")]
fn input(ui: &mut egui::Ui, id: egui::Id, kind: &Kind, value: Option<&Value>) -> Option<Option<Value>> {
    let text = value.and_then(Value::as_str).unwrap_or_default();
    match kind {
        Kind::Text => forms::line(ui, text, "", ui.available_width()).map(|s| Some(Value::String(s))),
        Kind::TextArea => forms::area(ui, text, "", 3).map(|s| Some(Value::String(s))),
        Kind::Number => forms::number_input(ui, id, value, 140.0),
        Kind::Range { min, max, step } => {
            let mut n = value.and_then(Value::as_f64).unwrap_or(0.0);
            let decimals = if *step < 0.01 { 3 } else { 2 };
            let slider = egui::Slider::new(&mut n, *min..=*max).step_by(*step).fixed_decimals(decimals);
            ui.add(slider).changed().then(|| Some(number((n / step).round() * step)))
        }
        Kind::Color => {
            let mut rgb = parse_hex(text).unwrap_or([0, 0, 0]);
            ui.horizontal(|ui| {
                let changed = ui.color_edit_button_srgb(&mut rgb).changed();
                ui.label(RichText::new(text).monospace().small());
                changed.then(|| Some(Value::String(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))))
            })
            .inner
        }
        Kind::Bool => {
            let on = value == Some(&Value::Bool(true));
            forms::check(ui, if on { "activée" } else { "coupée" }, on).map(|b| Some(Value::Bool(b)))
        }
        Kind::Select(options) => {
            let current = value.map_or_else(|| "undefined".to_owned(), js_string);
            let shown =
                options.iter().find(|(v, _)| js_string(v) == current).map_or(current.clone(), |(_, l)| l.clone());
            let mut picked = None;
            egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
                for (v, label) in options {
                    if ui.selectable_label(js_string(v) == current, label).clicked() {
                        picked = Some(Some(v.clone()));
                    }
                }
            });
            picked
        }
    }
}

/// The settings screen: everything that is not part of a production step.
pub fn screen(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    intro(
        ui,
        cx,
        "Réglages",
        |ui| {
            ui.label("Textes fixes de la vidéo, apparence, rythme et format. Les champs grisés gardent la valeur par défaut ; seuls les champs modifiés sont écrits dans capsule.json.");
        },
        None,
        None::<fn(&mut egui::Ui)>,
    );
    for s in sections().into_iter().filter(|s| s.title != "Voix" && s.title != "Musique") {
        theme::panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::h2(s.title));
            if let Some(i) = s.intro {
                ui.label(theme::small(i));
            }
            ui.add_space(6.0);
            section_fields(view, ui, s.title);
        });
        ui.add_space(12.0);
    }
}

/// The voice library search (Fish Audio's public catalogue).
#[derive(Default)]
pub struct VoiceSearch {
    query: String,
    results: Option<Vec<VoiceSearchResult>>,
    pending: Option<Slot<Result<Vec<VoiceSearchResult>, String>>>,
}

/// Searches Fish Audio's voice library; returns the voice picked (id, title).
pub fn voice_search(
    state: &mut VoiceSearch,
    ui: &mut egui::Ui,
    lang: &str,
    cx: &mut Shell<'_>,
) -> Option<(String, String)> {
    if let Some(r) = state.pending.as_ref().and_then(Slot::take) {
        state.pending = None;
        match r {
            Ok(list) => state.results = Some(list),
            Err(e) => cx.toasts.notify(e, true),
        }
    }
    let busy = state.pending.is_some();
    let mut picked = None;
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut state.query)
                .hint_text("Chercher une voix Fish Audio (ex. narrat)")
                .desired_width(ui.available_width() - 140.0),
        );
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let label = if busy { "Recherche…" } else { "Chercher" };
        if (ui.add_enabled(!busy, icons::button(ui, "search", label)).clicked() || enter) && !busy {
            let slot = Slot::default();
            let (out, waker) = (slot.clone(), cx.services.waker.clone());
            let (lang, query) = (lang.to_owned(), state.query.clone());
            cx.services.runtime.spawn(async move {
                let found = chronophone_tts::search_voices(&lang, &query, 30).await.map_err(|e| e.to_string());
                out.put(found);
                waker.wake();
            });
            state.pending = Some(slot);
        }
    });
    if let Some(list) = &state.results {
        if list.is_empty() {
            ui.label(theme::muted("aucun résultat"));
        }
        for v in list {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 90.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&v.title).strong());
                        ui.label(theme::small(format!("{} · {} usages", v.languages.join(", "), js_number(v.uses))));
                    });
                    if !v.description.is_empty() {
                        ui.label(theme::small(&v.description));
                    }
                });
                if ui.small_button("Choisir").clicked() {
                    picked = Some((v.id.clone(), v.title.clone()));
                }
            });
            ui.separator();
        }
    }
    ui.label(theme::small("Évitez les voix qui imitent des personnes réelles ou des personnages."));
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_option_keys_and_colours() {
        assert_eq!(note_name(69), "la4");
        assert_eq!(note_name(36), "do2");
        assert_eq!(note_name(61), "do♯4");
        assert_eq!(js_string(&json!(false)), "false");
        assert_eq!(js_string(&json!(4)), "4");
        assert_eq!(js_string(&json!(0.5)), "0.5");
        assert_eq!(parse_hex("#ffb35c"), Some([0xff, 0xb3, 0x5c]));
        assert_eq!(parse_hex("#fff"), Some([255, 255, 255]));
        assert_eq!(parse_hex("red"), None);
    }
}
