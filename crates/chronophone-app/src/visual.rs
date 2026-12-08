//! The shot of a segment, chosen without code (`visual.rs` of the web UI): a 3D scene (a coded
//! file), or a ready-made shot the engine draws from a few fields (picture that moves, video
//! clip, title, quote, key figure, list, chart, dates, and shots without text: animated
//! gradient, moving pattern). Pictures and clips are imported into the
//! project's `media/` folder.

use crate::draft::{num_text, number, segments, segments_mut, text};
use crate::forms;
use crate::project::{ProjectView, Shell};
use crate::services::Slot;
use crate::{icons, theme};
use chronophone_protocol::MediaFile;
use eframe::egui::{self, RichText};
use serde_json::{Map, Value, json};

/// The kinds of shot: type (empty for a 3D scene), label, icon, hint.
const TYPES: [(&str, &str, &str, &str); 11] = [
    ("", "Scène 3D", "cpu", "Scène programmée (scenes/<id>.rs), écrite par l’assistant"),
    ("image", "Image", "image", "Une photo ou une illustration qui bouge doucement"),
    ("video", "Vidéo", "film", "Un extrait vidéo, sans son"),
    ("title", "Titre", "text", "Un grand titre au centre"),
    ("quote", "Citation", "text", "Une citation et son auteur"),
    ("stat", "Chiffre", "bolt", "Un chiffre clé qui défile jusqu’à sa valeur"),
    ("list", "Liste", "more", "Des points qui apparaissent avec la voix"),
    ("chart", "Graphique", "timeline", "Barres ou courbe"),
    ("dates", "Frise", "timeline", "Des dates sur une ligne du temps"),
    ("gradient", "Dégradé", "sparkle", "Un fond de couleurs qui ondule, sans texte"),
    ("pattern", "Motif", "dot", "Un motif géométrique en mouvement, sans texte"),
];

const GRADIENT_MOTIONS: [(&str, &str); 3] = [("drift", "Dérive"), ("pulse", "Respiration"), ("still", "Fixe")];

const PATTERNS: [(&str, &str); 5] =
    [("grid", "Grille"), ("dots", "Points"), ("lines", "Rayures"), ("waves", "Vagues"), ("rings", "Cercles")];

const MOTIONS: [(&str, &str); 7] = [
    ("zoom-in", "Zoom avant"),
    ("zoom-out", "Zoom arrière"),
    ("pan-left", "Glisse vers la gauche"),
    ("pan-right", "Glisse vers la droite"),
    ("pan-up", "Monte"),
    ("pan-down", "Descend"),
    ("still", "Fixe"),
];

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<Map<_, _>>())
}

/// The headline of a segment without its second line and markup.
fn headline(key: &str) -> String {
    let first = key.find("<small>").map_or(key, |i| &key[..i]);
    let mut out = String::new();
    let mut in_tag = false;
    for c in first.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// A new shot of `kind`, prefilled from what the segment already says.
fn starter(kind: &str, seg: &Value, media: &[MediaFile]) -> Value {
    let key = headline(&text(seg.get("key")));
    match kind {
        "image" | "video" => object(vec![
            ("type", json!(kind)),
            ("src", json!(media.iter().find(|m| m.kind == kind).map(|m| m.name.clone()).unwrap_or_default())),
        ]),
        "title" => {
            object(vec![("type", json!(kind)), ("text", json!(if key.is_empty() { text(seg.get("id")) } else { key }))])
        }
        "quote" => object(vec![("type", json!(kind)), ("text", json!("")), ("author", json!(""))]),
        "stat" => object(vec![("type", json!(kind)), ("value", json!(0)), ("label", json!(key))]),
        "list" => object(vec![("type", json!(kind)), ("items", json!([]))]),
        "chart" => object(vec![("type", json!(kind)), ("kind", json!("bar")), ("data", json!([]))]),
        "gradient" => object(vec![("type", json!(kind)), ("motion", json!("drift"))]),
        "pattern" => object(vec![("type", json!(kind)), ("pattern", json!("grid"))]),
        _ => object(vec![("type", json!(kind)), ("events", json!([]))]),
    }
}

/// `parseFloat` of JavaScript: the longest number at the start of the text, else NaN.
fn parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    for inf in ["Infinity", "+Infinity"] {
        if s.starts_with(inf) {
            return f64::INFINITY;
        }
    }
    if s.starts_with("-Infinity") {
        return f64::NEG_INFINITY;
    }
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let digits = |i: &mut usize| {
        let start = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    let mut ok = digits(&mut i);
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        if digits(&mut j) || ok {
            ok = true;
            i = j;
        }
    }
    if !ok {
        return f64::NAN;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        if digits(&mut j) {
            i = j;
        }
    }
    s[..i].parse().unwrap_or(f64::NAN)
}

/// « Afrique : 2 140 » → `{ label, value }` (spaces and a decimal comma accepted).
fn parse_point(line: &str) -> Value {
    let (label, raw) = line.rfind(':').map_or(("", line), |i| (&line[..i], &line[i + 1..]));
    let raw: String = raw.chars().filter(|c| !(c.is_whitespace() || *c == '\u{a0}' || *c == '\u{202f}')).collect();
    let raw = raw.replacen(',', ".", 1);
    object(vec![("label", json!(label.trim())), ("value", number(parse_float(&raw)))])
}

/// « 1789 : texte » → `{ date, text }`.
fn parse_event(line: &str) -> Value {
    let (date, rest) = line.split_once(':').unwrap_or((line, ""));
    object(vec![("date", json!(date.trim())), ("text", json!(rest.trim()))])
}

/// Changes one field of a shot; an emptied field goes back to its default. The field moves
/// last, as `{ ...rest, [name]: value }` does.
fn with_field(visual: &Value, name: &str, value: Option<Value>) -> Value {
    let mut rest = visual.as_object().cloned().unwrap_or_default();
    rest.shift_remove(name);
    match value {
        Some(v) if v != json!("") => {
            rest.insert(name.to_owned(), v);
        }
        _ => {}
    }
    Value::Object(rest)
}

/// A file being imported into `media/`: the segment it is for, and the outcome.
pub struct Import {
    segment: usize,
    result: Slot<Option<Result<String, String>>>,
}

/// Imports in progress, by segment.
#[derive(Default)]
pub struct Imports(Vec<Import>);

impl Imports {
    fn busy(&self, i: usize) -> bool {
        self.0.iter().any(|x| x.segment == i)
    }
}

fn set_visual(view: &mut ProjectView, i: usize, next: Option<Value>) {
    view.edit(|c| {
        if let Some(Value::Object(s)) = segments_mut(c).get_mut(i) {
            match next {
                Some(v) => {
                    s.insert("visual".into(), v);
                }
                None => {
                    s.shift_remove("visual");
                }
            }
        }
    });
}

/// The shot editor of segment `i`.
pub fn editor(view: &mut ProjectView, ui: &mut egui::Ui, i: usize, cx: &mut Shell<'_>) {
    finish_imports(view, i, cx);
    let visual = segments(&view.draft).get(i).and_then(|s| s.get("visual")).filter(|v| v.is_object()).cloned();
    let kind = text(visual.as_ref().and_then(|v| v.get("type")));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(theme::small("À l’écran"));
        for &(t, label, icon, hint) in &TYPES {
            let on = kind == t;
            let colour = if on { theme::ACCENT_INK } else { theme::MUTED };
            let chip = egui::Button::image_and_text(
                icons::image(ui.ctx(), icon, 13.0, colour),
                RichText::new(label).small().color(colour),
            )
            .fill(if on { theme::ACCENT } else { theme::PANEL_2 })
            .corner_radius(12);
            if ui.add(chip).on_hover_text(hint).clicked() {
                if t.is_empty() {
                    set_visual(view, i, None);
                } else if !on {
                    let seg = segments(&view.draft).get(i).cloned().unwrap_or(Value::Null);
                    let media = view.detail().map(|d| d.media.clone()).unwrap_or_default();
                    set_visual(view, i, Some(starter(t, &seg, &media)));
                }
            }
        }
    });
    let Some(v) = visual else { return };
    let mut change: Option<(&'static str, Option<Value>)> = None;
    let get = |name: &str| v.get(name).cloned();
    let project = view.name().to_owned();
    let id = |name: &str| egui::Id::unique(("visual", project.as_str(), i, name));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(12.0, 8.0);
        match kind.as_str() {
            "image" | "video" => media_fields(view, ui, i, &kind, &v, cx, &mut change),
            "title" => {
                let w = ui.available_width().min(520.0);
                if let Some(s) = forms::labelled(ui, "Titre", &text(v.get("text")), "", w) {
                    change = Some(("text", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Sous-titre", &text(v.get("sub")), "", w) {
                    change = Some(("sub", Some(json!(s))));
                }
            }
            "quote" => {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    forms::caption(ui, "Citation");
                    if let Some(s) = forms::area(ui, &text(v.get("text")), "", 2) {
                        change = Some(("text", Some(json!(s))));
                    }
                });
                if let Some(s) = forms::labelled(ui, "Auteur", &text(v.get("author")), "", 240.0) {
                    change = Some(("author", Some(json!(s))));
                }
            }
            "stat" => {
                if let Some(n) = forms::number_field(ui, id("value"), "Valeur", v.get("value")) {
                    change = Some(("value", n));
                }
                if let Some(s) = forms::labelled(ui, "Avant", &text(v.get("prefix")), "ex. +", 110.0) {
                    change = Some(("prefix", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Après", &text(v.get("suffix")), "ex. %", 110.0) {
                    change = Some(("suffix", Some(json!(s))));
                }
                if let Some(n) = forms::number_field(ui, id("decimals"), "Décimales", v.get("decimals")) {
                    change = Some(("decimals", n));
                }
                if let Some(s) = forms::labelled(ui, "Légende", &text(v.get("label")), "", 360.0) {
                    change = Some(("label", Some(json!(s))));
                }
            }
            "list" => {
                ui.vertical(|ui| {
                    let items: Vec<String> = get("items")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .map(|x| text(Some(x)))
                        .collect();
                    if let Some(items) = forms::lines(ui, id("items"), "Points (un par ligne, 7 au plus)", &items) {
                        change = Some(("items", Some(json!(items))));
                    }
                    if let Some(b) = forms::check(ui, "Numérotés", get("numbered") == Some(json!(true))) {
                        change = Some(("numbered", Some(json!(b))));
                    }
                });
            }
            "chart" => {
                let k = text(v.get("kind"));
                let k = if k.is_empty() { "bar".to_owned() } else { k };
                if let Some(s) = forms::choice(ui, id("kind"), "Forme", &k, &[("bar", "Barres"), ("line", "Courbe")]) {
                    change = Some(("kind", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Titre", &text(v.get("title")), "", 240.0) {
                    change = Some(("title", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Unité", &text(v.get("unit")), "ex. %", 110.0) {
                    change = Some(("unit", Some(json!(s))));
                }
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    let lines: Vec<String> = get("data")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .map(|d| format!("{} : {}", text(d.get("label")), num_text(d.get("value"))))
                        .collect();
                    if let Some(lines) =
                        forms::lines(ui, id("data"), "Données (« étiquette : valeur », une par ligne)", &lines)
                    {
                        change = Some(("data", Some(Value::Array(lines.iter().map(|l| parse_point(l)).collect()))));
                    }
                });
            }
            "dates" => {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    let lines: Vec<String> = get("events")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .map(|e| format!("{} : {}", text(e.get("date")), text(e.get("text"))))
                        .collect();
                    if let Some(lines) =
                        forms::lines(ui, id("events"), "Dates (« date : texte », une par ligne, 6 au plus)", &lines)
                    {
                        change = Some(("events", Some(Value::Array(lines.iter().map(|l| parse_event(l)).collect()))));
                    }
                });
            }
            "gradient" => {
                let m = text(v.get("motion"));
                let m = if m.is_empty() { "drift".to_owned() } else { m };
                if let Some(s) = forms::choice(ui, id("motion"), "Mouvement", &m, &GRADIENT_MOTIONS) {
                    change = Some(("motion", Some(json!(s))));
                }
                if let Some(n) = forms::number_field(ui, id("angle"), "Angle (°)", v.get("angle")) {
                    change = Some(("angle", n));
                }
                ui.vertical(|ui| {
                    let colours: Vec<String> = get("colors")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .map(|x| text(Some(x)))
                        .collect();
                    let label = "Couleurs (#rrggbb, une par ligne, 2 à 4 ; vide : fond et accent du thème)";
                    if let Some(colours) = forms::lines(ui, id("colors"), label, &colours) {
                        change = Some(("colors", (!colours.is_empty()).then(|| json!(colours))));
                    }
                });
            }
            "pattern" => {
                let p = text(v.get("pattern"));
                let p = if p.is_empty() { "grid".to_owned() } else { p };
                if let Some(s) = forms::choice(ui, id("pattern"), "Motif", &p, &PATTERNS) {
                    change = Some(("pattern", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Couleur", &text(v.get("color")), "accent du thème", 130.0) {
                    change = Some(("color", Some(json!(s))));
                }
                if let Some(s) = forms::labelled(ui, "Fond", &text(v.get("background")), "fond du thème", 130.0) {
                    change = Some(("background", Some(json!(s))));
                }
                if let Some(n) = forms::number_field(ui, id("speed"), "Vitesse (0 à 4)", v.get("speed")) {
                    change = Some(("speed", n));
                }
            }
            _ => {}
        }
    });
    if let Some((name, value)) = change {
        set_visual(view, i, Some(with_field(&v, name, value)));
    }
    let prefix = format!("segments.{i}.visual");
    for p in view.issues.iter().filter(|x| x.path.starts_with(&prefix)) {
        let rest = p.path[prefix.len()..].trim_start_matches('.');
        forms::issue(ui, &format!("{} : {}", if rest.is_empty() { "plan" } else { rest }, p.message));
    }
}

#[allow(clippy::too_many_arguments, reason = "the fields of one form")]
fn media_fields(
    view: &mut ProjectView,
    ui: &mut egui::Ui,
    i: usize,
    kind: &str,
    v: &Value,
    cx: &mut Shell<'_>,
    change: &mut Option<(&'static str, Option<Value>)>,
) {
    let files: Vec<String> = view
        .detail()
        .map(|d| d.media.iter().filter(|m| m.kind == kind).map(|m| m.name.clone()).collect())
        .unwrap_or_default();
    let src = text(v.get("src"));
    let known = files.contains(&src);
    let project = view.name().to_owned();
    let id = |name: &str| egui::Id::unique(("visual", project.as_str(), i, name));
    if kind == "image" && known {
        let path = cx.services.root.join(view.name()).join("media").join(&src);
        if let Some(Ok(t)) = cx.pictures.get(ui.ctx(), cx.services, &path) {
            let size = t.resolution_vec2();
            let h = 64.0;
            ui.add(egui::Image::new((t.id(), egui::vec2(size.x / size.y * h, h))).corner_radius(6));
        }
    }
    ui.vertical(|ui| {
        forms::caption(ui, if kind == "image" { "Image (dossier media/)" } else { "Vidéo (dossier media/)" });
        let shown = if src.is_empty() { "— choisir —".to_owned() } else { src.clone() };
        egui::ComboBox::from_id_salt(id("src")).width(220.0).selected_text(shown).show_ui(ui, |ui| {
            for f in &files {
                if ui.selectable_label(*f == src, f).clicked() {
                    *change = Some(("src", Some(json!(f))));
                }
            }
        });
    });
    ui.vertical(|ui| {
        forms::caption(ui, " ");
        let busy = view.steps.imports.busy(i);
        let label = if busy { "Import…" } else { "Importer…" };
        if ui.add_enabled(!busy, icons::button(ui, "folder", label).small()).clicked() {
            start_import(view, i, kind, cx);
        }
    });
    if kind == "image" {
        let m = text(v.get("motion"));
        let m = if m.is_empty() { "zoom-in".to_owned() } else { m };
        if let Some(s) = forms::choice(ui, id("motion"), "Mouvement", &m, &MOTIONS) {
            *change = Some(("motion", Some(json!(s))));
        }
    } else {
        if let Some(n) = forms::number_field(ui, id("start"), "Début (s)", v.get("start")) {
            *change = Some(("start", n));
        }
        ui.vertical(|ui| {
            forms::caption(ui, " ");
            if let Some(b) = forms::check(ui, "En boucle", v.get("loop") != Some(&json!(false))) {
                *change = Some(("loop", Some(json!(b))));
            }
        });
    }
    let fit = text(v.get("fit"));
    let fit = if fit.is_empty() { "cover".to_owned() } else { fit };
    if let Some(s) =
        forms::choice(ui, id("fit"), "Cadrage", &fit, &[("cover", "Plein cadre"), ("contain", "Image entière")])
    {
        *change = Some(("fit", Some(json!(s))));
    }
    if let Some(s) = forms::labelled(ui, "Légende", &text(v.get("caption")), "", 240.0) {
        *change = Some(("caption", Some(json!(s))));
    }
    if let Some(s) = forms::labelled(ui, "Source / crédit", &text(v.get("credit")), "ex. Wikimedia, CC BY-SA", 240.0) {
        *change = Some(("credit", Some(json!(s))));
    }
}

/// Asks for a file (the desktop's file dialog), then copies it into `media/`.
fn start_import(view: &mut ProjectView, i: usize, kind: &str, cx: &Shell<'_>) {
    let Ok(dir) = crate::services::project_dir(&cx.services.root, view.name()) else { return };
    let (name, extensions): (&str, &[&str]) = if kind == "image" {
        ("Images", &["png", "jpg", "jpeg", "webp", "gif"])
    } else {
        ("Vidéos", &["mp4", "webm", "mov", "m4v", "mkv"])
    };
    let result = Slot::default();
    let out = result.clone();
    let waker = cx.services.waker.clone();
    cx.services.runtime.spawn(async move {
        let picked = rfd::AsyncFileDialog::new().add_filter(name, extensions).pick_file().await;
        let outcome = match picked {
            None => None,
            Some(file) => {
                let src = file.path().to_owned();
                let copied =
                    tokio::task::spawn_blocking(move || chronophone_studio::projects::import_media(&dir, &src))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.message));
                Some(copied)
            }
        };
        out.put(outcome);
        waker.wake();
    });
    view.steps.imports.0.push(Import { segment: i, result });
}

fn finish_imports(view: &mut ProjectView, i: usize, cx: &mut Shell<'_>) {
    let Some(at) = view.steps.imports.0.iter().position(|x| x.segment == i) else { return };
    let Some(outcome) = view.steps.imports.0[at].result.take() else { return };
    view.steps.imports.0.remove(at);
    match outcome {
        None => {}
        Some(Ok(name)) => {
            if let Some(v) = segments(&view.draft).get(i).and_then(|s| s.get("visual")).cloned() {
                set_visual(view, i, Some(with_field(&v, "src", Some(json!(name)))));
            }
            cx.toasts.notify(format!("{name} ajouté au dossier media/"), false);
            view.stale();
        }
        Some(Err(e)) => cx.toasts.notify(e, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_like_the_web_ui() {
        assert_eq!(headline("Le <em>grand</em> titre<small>sous</small>"), "Le grand titre");
        let seg = json!({"id": "a", "key": ""});
        assert_eq!(starter("title", &seg, &[]), json!({"type": "title", "text": "a"}));
        assert_eq!(starter("pattern", &seg, &[]), json!({"type": "pattern", "pattern": "grid"}));
        assert_eq!(parse_float("2140abc"), 2140.0);
        assert_eq!(parse_float("-1.5e3"), -1500.0);
        assert!(parse_float("x").is_nan());
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("5."), 5.0);
        assert_eq!(parse_point("Afrique : 2 140,5").to_string(), r#"{"label":"Afrique","value":2140.5}"#);
        assert_eq!(parse_point("12").to_string(), r#"{"label":"","value":12}"#);
        assert_eq!(parse_point("a : x").to_string(), r#"{"label":"a","value":null}"#);
        assert_eq!(
            parse_event("1789 : Révolution : début").to_string(),
            r#"{"date":"1789","text":"Révolution : début"}"#
        );
        let v = json!({"type": "stat", "value": 1, "label": "x"});
        assert_eq!(with_field(&v, "value", Some(json!(2))).to_string(), r#"{"type":"stat","label":"x","value":2}"#);
        assert_eq!(with_field(&v, "label", Some(json!(""))).to_string(), r#"{"type":"stat","value":1}"#);
    }
}
