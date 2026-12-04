//! Short messages in a corner (`Toasts.tsx`): an action's outcome, an error.

use crate::{icons, theme};
use eframe::egui;
use std::time::{Duration, Instant};

/// How long a message stays.
const SHOWN: Duration = Duration::from_secs(5);

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

/// The messages shown.
#[derive(Default)]
pub struct Toasts(Vec<Toast>);

impl Toasts {
    /// Shows a message.
    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        self.0.push(Toast { text: text.into(), error, until: Instant::now() + SHOWN });
    }

    /// Draws the messages, bottom right.
    pub fn ui(&mut self, ui: &egui::Ui) {
        let now = Instant::now();
        self.0.retain(|t| t.until > now);
        if self.0.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let mut closed = None;
                for (i, t) in self.0.iter().enumerate() {
                    let colour = if t.error { theme::BAD } else { theme::OK };
                    theme::panel().stroke(egui::Stroke::new(1.0, colour)).show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.horizontal(|ui| {
                            ui.label(&t.text);
                            if icons::bare(ui, "close", 12.0, theme::MUTED, "Fermer").clicked() {
                                closed = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = closed {
                    self.0.remove(i);
                }
            });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}
