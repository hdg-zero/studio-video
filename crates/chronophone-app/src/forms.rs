//! Form fields over the capsule draft: each frame shows the value of the draft, and an edit
//! returns the new value. A field whose text is not its value (a number being typed, lines with
//! blank ones) keeps what is typed while it has the focus.

use crate::draft::{js_number, number};
use crate::theme;
use eframe::egui::{self, RichText};
use serde_json::Value;

/// A label above a field (`<label><span>…</span>…</label>`).
pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::MUTED));
}

/// A field marked as invalid gets a red border.
pub fn invalid_frame(ui: &mut egui::Ui, invalid: bool) {
    if invalid {
        let v = ui.visuals_mut();
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, theme::BAD);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, theme::BAD);
        v.selection.stroke = egui::Stroke::new(1.0, theme::BAD);
    }
}

/// A one-line text field; the new text when edited.
pub fn line(ui: &mut egui::Ui, value: &str, hint: &str, width: f32) -> Option<String> {
    let mut text = value.to_owned();
    let edit = egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(width);
    ui.add(edit).changed().then_some(text)
}

/// A text area; the new text when edited.
pub fn area(ui: &mut egui::Ui, value: &str, hint: &str, rows: usize) -> Option<String> {
    let mut text = value.to_owned();
    let edit = egui::TextEdit::multiline(&mut text).hint_text(hint).desired_rows(rows).desired_width(f32::INFINITY);
    ui.add(edit).changed().then_some(text)
}

/// A labelled one-line field, in a column of `width`.
pub fn labelled(ui: &mut egui::Ui, label: &str, value: &str, hint: &str, width: f32) -> Option<String> {
    ui.vertical(|ui| {
        ui.set_width(width);
        caption(ui, label);
        line(ui, value, hint, width)
    })
    .inner
}

/// Text kept while a field has the focus, under `id`.
fn buffered(
    ui: &mut egui::Ui,
    id: egui::Id,
    shown: String,
    widget: impl FnOnce(&mut egui::Ui, &mut String) -> egui::Response,
) -> Option<String> {
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(shown);
    let response = widget(ui, &mut text);
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    response.changed().then_some(text)
}

/// A number input (`type="number"`): `Some(None)` when emptied or not a number, which removes
/// the field.
#[allow(clippy::option_option, reason = "not edited, emptied and set differ")]
pub fn number_input(ui: &mut egui::Ui, id: egui::Id, value: Option<&Value>, width: f32) -> Option<Option<Value>> {
    let shown = value.and_then(Value::as_f64).filter(|n| n.is_finite()).map(js_number).unwrap_or_default();
    buffered(ui, id, shown, |ui, text| ui.add(egui::TextEdit::singleline(text).desired_width(width)))
        .map(|t| t.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite()).map(number))
}

/// A labelled number input.
#[allow(clippy::option_option, reason = "not edited, emptied and set differ")]
pub fn number_field(ui: &mut egui::Ui, id: egui::Id, label: &str, value: Option<&Value>) -> Option<Option<Value>> {
    ui.vertical(|ui| {
        ui.set_width(110.0);
        caption(ui, label);
        number_input(ui, id, value, 110.0)
    })
    .inner
}

/// One entry per line; the text stays as typed (blank lines while typing), the entries come
/// without them.
pub fn lines(ui: &mut egui::Ui, id: egui::Id, label: &str, entries: &[String]) -> Option<Vec<String>> {
    caption(ui, label);
    let shown = entries.join("\n");
    let rows = shown.split('\n').count().max(3);
    buffered(ui, id, shown, |ui, text| {
        ui.add(egui::TextEdit::multiline(text).desired_rows(rows).desired_width(f32::INFINITY))
    })
    .map(|t| t.split('\n').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
}

/// A choice among `options` (value, label).
pub fn choice(ui: &mut egui::Ui, id: egui::Id, label: &str, value: &str, options: &[(&str, &str)]) -> Option<String> {
    let mut picked = None;
    ui.vertical(|ui| {
        caption(ui, label);
        let current = options.iter().find(|(k, _)| *k == value).map_or(value, |(_, v)| *v);
        egui::ComboBox::from_id_salt(id).selected_text(current).show_ui(ui, |ui| {
            for (k, v) in options {
                if ui.selectable_label(*k == value, *v).clicked() {
                    picked = Some((*k).to_owned());
                }
            }
        });
    });
    picked
}

/// A checkbox.
pub fn check(ui: &mut egui::Ui, label: &str, value: bool) -> Option<bool> {
    let mut v = value;
    ui.checkbox(&mut v, label).changed().then_some(v)
}

/// A validation message under a field.
pub fn issue(ui: &mut egui::Ui, message: &str) {
    ui.label(RichText::new(message).small().color(theme::BAD));
}
