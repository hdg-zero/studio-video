//! Live preview (`preview.rs` of the web UI, ADR 0020), drawn by the engine in this process: the
//! frame at the time shown comes from [`chronophone_studio::preview`] as pixels and becomes a
//! texture, one request in flight at a time (a moving clock asks again for the latest time once
//! answered). When a mix exists and the sound is on, the sound is the clock, so picture and
//! sound stay in step; else the wall clock is.

use crate::audio::State as Sound;
use crate::format::{seconds, timecode};
use crate::project::{ProjectView, Shell};
use crate::services::Slot;
use crate::steps::mood_colour;
use crate::{icons, theme};
use chronophone_core::capsule::CREDITS_ID;
use chronophone_core::status::Freshness;
use chronophone_gfx::Image;
use chronophone_studio::preview::{Preview, Status};
use eframe::egui::{self, RichText};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::broadcast;

/// The last `MAX` UTF-16 units of an error, for the assistant (`error_excerpt` of the web UI).
pub fn error_excerpt(text: &str) -> String {
    const MAX: usize = 1500;
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= MAX {
        text.to_owned()
    } else {
        format!("…{}", String::from_utf16_lossy(&units[units.len() - MAX..]))
    }
}

/// The preview of the open project, kept while it stays open (the scenes build once).
pub struct Pane {
    preview: Arc<Preview>,
    updates: broadcast::Receiver<Status>,
    status: Option<Status>,
    texture: Option<egui::TextureHandle>,
    inbox: Slot<Result<Image, String>>,
    in_flight: Option<f64>,
    shown: Option<f64>,
    t: f64,
    playing: bool,
    /// Wall-clock playback: the instant time 0 was.
    origin: Instant,
    muted: bool,
}

/// The instant a clock now at `t` seconds started.
fn started(t: f64) -> Instant {
    let now = Instant::now();
    now.checked_sub(std::time::Duration::from_secs_f64(t.max(0.0))).unwrap_or(now)
}

impl Pane {
    /// Starts the preview of project `name` (within the Tokio runtime: it watches the files).
    pub fn open(root: &std::path::Path, name: &str) -> Result<Self, String> {
        let dir = root.join(name);
        let project = chronophone_core::project::load_project(&chronophone_core::js::path::text(&dir))
            .map_err(|e| e.to_string())?;
        let preview = Preview::open(&project);
        let updates = preview.subscribe();
        Ok(Self {
            status: preview.status(),
            preview,
            updates,
            texture: None,
            inbox: Slot::default(),
            in_flight: None,
            shown: None,
            t: 0.0,
            playing: false,
            origin: Instant::now(),
            muted: false,
        })
    }

    /// A frame is shown, or the preview failed.
    #[cfg(test)]
    pub fn drawn(&self) -> bool {
        self.texture.is_some() || matches!(self.status, Some(Status::Error(_)))
    }

    /// The frame at `t` is shown.
    #[cfg(test)]
    pub fn shows(&self, t: f64) -> bool {
        self.shown == Some(t) && self.texture.is_some()
    }

    fn key(&self) -> String {
        format!("{}/preview", self.preview.name())
    }

    fn duration(view: &ProjectView) -> f64 {
        view.detail().map_or(0.0, |d| d.timeline.duration)
    }

    fn music(view: &ProjectView) -> Option<(PathBuf, Freshness)> {
        let d = view.detail()?;
        let m = &d.status.music;
        m.mtime.map(|_| (PathBuf::from(&d.status.root).join(&m.file), m.state))
    }

    /// Moves to `t`.
    pub fn seek(&mut self, view: &ProjectView, cx: &mut Shell<'_>, t: f64) {
        self.t = t.clamp(0.0, Self::duration(view));
        self.origin = started(self.t);
        if self.playing && matches!(cx.audio.state(&self.key()), Sound::Playing(..)) {
            let r = cx.audio.seek(&self.key(), self.t);
            if let Err(e) = r {
                cx.toasts.notify(e, true);
            }
        }
    }

    fn set_playing(&mut self, view: &ProjectView, cx: &mut Shell<'_>, on: bool) {
        self.playing = on;
        let key = self.key();
        if !on {
            if cx.audio.state(&key) != Sound::Stopped {
                cx.audio.stop();
            }
            return;
        }
        if self.t >= Self::duration(view) {
            self.t = 0.0;
        }
        self.origin = started(self.t);
        if !self.muted
            && let Some((file, _)) = Self::music(view)
            && let Err(e) = cx.audio.play_file(&key, &file, self.t)
        {
            cx.toasts.notify(e, true);
        }
    }

    /// Follows the clock, takes the frame that came, asks for the next.
    fn advance(&mut self, view: &ProjectView, cx: &mut Shell<'_>, ctx: &egui::Context) {
        while let Ok(s) = self.updates.try_recv() {
            // a reload: what is shown is to be drawn again
            self.status = Some(s);
            self.shown = None;
        }
        if self.status.is_none() {
            self.status = self.preview.status();
        }
        if self.playing {
            let duration = Self::duration(view);
            match cx.audio.state(&self.key()) {
                Sound::Playing(at, _) => {
                    self.t = at;
                    self.origin = started(at);
                }
                // the sound is being read: the picture waits for it
                Sound::Loading => {}
                Sound::Stopped => self.t = self.origin.elapsed().as_secs_f64(),
            }
            if self.t >= duration {
                self.t = duration;
                self.set_playing(view, cx, false);
            }
            ctx.request_repaint();
        }
        if let Some(r) = self.inbox.take() {
            let t = self.in_flight.take();
            match r {
                Ok(image) => {
                    let size = [image.width as usize, image.height as usize];
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.data);
                    match &mut self.texture {
                        Some(tex) => tex.set(pixels, egui::TextureOptions::LINEAR),
                        None => {
                            self.texture = Some(ctx.load_texture("preview", pixels, egui::TextureOptions::LINEAR));
                        }
                    }
                    self.shown = t;
                }
                Err(e) => {
                    self.status = Some(Status::Error(e));
                    self.shown = t;
                }
            }
        }
        let ready = matches!(self.status, Some(Status::Ready { .. })) || self.texture.is_some();
        if ready && self.in_flight.is_none() && self.shown != Some(self.t) {
            let (slot, waker) = (self.inbox.clone(), cx.services.waker.clone());
            self.in_flight = Some(self.t);
            self.preview.request(
                self.t,
                Box::new(move |r| {
                    slot.put(r);
                    waker.wake();
                }),
            );
        }
    }
}

/// The preview with its transport and scrubber.
pub fn ui(view: &mut ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    if view.steps.preview.is_none() {
        // the preview watches the files on the runtime
        let _entered = cx.services.runtime.enter();
        match Pane::open(&cx.services.root, view.name()) {
            Ok(p) => view.steps.preview = Some(p),
            Err(e) => {
                ui.label(RichText::new(e).color(theme::BAD));
                return;
            }
        }
    }
    let mut pane = view.steps.preview.take().expect("opened above");
    if let Some(t) = view.seek.take() {
        pane.seek(view, cx, t);
    }
    pane.advance(view, cx, ui.ctx());
    keys(&mut pane, view, ui, cx);
    stage(&mut pane, view, ui);
    transport(&mut pane, view, ui, cx);
    scrubber(&mut pane, view, ui, cx);
    let d = view.detail().expect("loaded");
    let mut note = "Espace : lecture · ← → : 1 s (Maj : 5 s) · l’aperçu se recharge à chaque sauvegarde d’une scène ou de la capsule.".to_owned();
    if !d.estimated.is_empty() {
        note.push_str(" Durées estimées pour les segments sans voix à jour.");
    }
    if let Some(Status::Ready { gpu, .. }) = &pane.status {
        let _ = write!(note, " · rendu : {gpu}");
    }
    ui.add(egui::Label::new(theme::small(note)).wrap());
    view.steps.preview = Some(pane);
}

fn current(view: &ProjectView, t: f64) -> Option<(String, String)> {
    let segs = &view.detail()?.timeline.segments;
    segs.iter().find(|s| t >= s.t0 && t < s.t1).or(segs.last()).map(|s| (s.spec.id.clone(), s.spec.mood.clone()))
}

fn keys(pane: &mut Pane, view: &ProjectView, ui: &egui::Ui, cx: &mut Shell<'_>) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let (space, left, right, home, shift) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
            i.key_pressed(egui::Key::ArrowLeft),
            i.key_pressed(egui::Key::ArrowRight),
            i.key_pressed(egui::Key::Home),
            i.modifiers.shift,
        )
    });
    let step = if shift { 5.0 } else { 1.0 };
    if space {
        let on = !pane.playing;
        pane.set_playing(view, cx, on);
    }
    if left {
        pane.seek(view, cx, pane.t - step);
    }
    if right {
        pane.seek(view, cx, pane.t + step);
    }
    if home {
        pane.seek(view, cx, 0.0);
    }
}

fn stage(pane: &mut Pane, view: &mut ProjectView, ui: &mut egui::Ui) {
    let d = view.detail().expect("loaded");
    let (w, h) = ((d.resolved.format.width as f32).max(1.0), (d.resolved.format.height as f32).max(1.0));
    let max_h = if h > w { 640.0 } else { 720.0 };
    let width = ui.available_width().min(max_h * w / h);
    let size = egui::vec2(width, width * h / w);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if std::mem::take(&mut view.steps.scroll_to_preview) {
            ui.scroll_to_rect(rect, Some(egui::Align::TOP));
        }
        ui.painter().rect_filled(rect, 8, egui::Color32::BLACK);
        if let Some(tex) = &pane.texture {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(tex.id(), rect, uv, egui::Color32::WHITE);
        } else if !matches!(pane.status, Some(Status::Error(_))) {
            ui.put(rect, |ui: &mut egui::Ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(rect.height() / 2.0 - 20.0);
                    ui.spinner();
                    ui.label(theme::muted("Compilation des scènes…"));
                })
                .response
            });
        }
        if let Some(Status::Error(e)) = pane.status.clone() {
            let inner = rect.shrink(16.0);
            let mut fix = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                theme::panel().fill(theme::PANEL.gamma_multiply(0.96)).stroke(egui::Stroke::new(1.0, theme::BAD)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::show(ui, "alert", 16.0, theme::BAD);
                            ui.label(RichText::new("Erreur de l’aperçu").color(theme::BAD).strong());
                        });
                        egui::ScrollArea::vertical().max_height(inner.height() - 90.0).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(&e).monospace().small()).wrap());
                        });
                        let button = egui::Button::image_and_text(
                            icons::image(ui.ctx(), "sparkle", 16.0, theme::ACCENT),
                            RichText::new("Corriger avec l’assistant").color(theme::ACCENT),
                        );
                        fix = ui.add(button).clicked();
                    },
                );
            });
            if fix {
                let cur = current(view, pane.t);
                let at = cur
                    .as_ref()
                    .map(|(id, _)| format!(" (segment « {id} », t = {} s)", chronophone_core::js::to_fixed(pane.t, 1)))
                    .unwrap_or_default();
                view.ask(
                    format!(
                        "L'aperçu affiche cette erreur{at} :\n{}\nTrouve la cause et corrige-la.",
                        error_excerpt(&e)
                    ),
                    Some("Corriger l’erreur de l’aperçu".to_owned()),
                    cur.map(|(id, _)| id).filter(|id| id != CREDITS_ID),
                );
            }
        }
    });
}

fn transport(pane: &mut Pane, view: &ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let duration = Pane::duration(view);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (icon, label) = if pane.playing { ("pause", "Pause (espace)") } else { ("play", "Lecture (espace)") };
        let image = icons::image(ui.ctx(), icon, 18.0, theme::ACCENT_INK).alt_text(label);
        if ui.add(egui::Button::new(image).fill(theme::ACCENT)).on_hover_text(label).clicked() {
            let on = !pane.playing;
            pane.set_playing(view, cx, on);
        }
        ui.label(RichText::new(timecode(pane.t)).monospace());
        ui.label(RichText::new(format!("/ {}", timecode(duration))).monospace().color(theme::MUTED));
        if let Some((id, mood)) = current(view, pane.t) {
            theme::dot(ui, mood_colour(&mood));
            ui.label(id);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match Pane::music(view) {
            Some((_, state)) => {
                let (icon, label) = if pane.muted { ("mute", "Activer le son") } else { ("volume", "Couper le son") };
                if icons::bare(ui, icon, 16.0, theme::TEXT, label).clicked() {
                    pane.muted = !pane.muted;
                    if pane.playing {
                        // the clock switches between sound and wall time
                        pane.set_playing(view, cx, false);
                        pane.set_playing(view, cx, true);
                    }
                }
                if state != Freshness::Fresh {
                    ui.label(RichText::new("son pas à jour").small().color(theme::WARN));
                }
            }
            None => {
                ui.label(theme::small("pas de son (étape Musique)"));
            }
        });
    });
}

fn scrubber(pane: &mut Pane, view: &ProjectView, ui: &mut egui::Ui, cx: &mut Shell<'_>) {
    let d = view.detail().expect("loaded");
    let total = d.timeline.duration.max(0.01);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click_and_drag());
    let x_of = |t: f64| rect.left() + rect.width() * (t / total) as f32;
    let painter = ui.painter_at(rect);
    for s in &d.timeline.segments {
        let mood = if s.spec.mood == "finale" && s.spec.id == CREDITS_ID { "credits" } else { s.spec.mood.as_str() };
        let r = egui::Rect::from_x_y_ranges(x_of(s.t0)..=x_of(s.t1) - 1.0, rect.y_range());
        painter.rect_filled(r, 4, mood_colour(mood).linear_multiply(0.35));
        if let Some(v) = s.voice.filter(|_| s.dur > 0.0) {
            let vr = egui::Rect::from_x_y_ranges(x_of(v)..=x_of(v + s.dur), r.bottom() - 6.0..=r.bottom() - 2.0);
            painter.rect_filled(vr, 2, mood_colour(mood));
        }
        painter.with_clip_rect(r.shrink(2.0)).text(
            r.left_top() + egui::vec2(5.0, 4.0),
            egui::Align2::LEFT_TOP,
            &s.spec.id,
            egui::FontId::proportional(11.0),
            theme::TEXT,
        );
    }
    let x = x_of(pane.t);
    painter
        .line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(2.0, theme::ACCENT));
    if let Some(pos) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged())
    {
        let t = f64::from((pos.x - rect.left()) / rect.width()) * total;
        pane.seek(view, cx, t);
    }
    if let Some(pos) = response.hover_pos() {
        let t = f64::from((pos.x - rect.left()) / rect.width()) * total;
        if let Some(s) = d.timeline.segments.iter().find(|s| t >= s.t0 && t < s.t1) {
            response.on_hover_text(format!("{} · {} → {}", s.spec.id, seconds(s.t0), seconds(s.t1)));
        }
    }
}
