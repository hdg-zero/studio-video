//! The assistant drawer (`assistant.rs` of the web UI): a conversation that knows the project,
//! with suggestions for the current step. Its proposals (narration edits, scene files) are
//! checked by `chronophone-ai`, then applied in one click, with an undo.
//!
//! Nothing here calls a paid API by itself: a question is sent only when the user sends it
//! (or asks from a step), and the model list is OpenRouter's free catalogue.

use crate::conversation::{Applied, Conversation, Message, Prefs, SEARCH, SendOptions};
use crate::project::{ProjectView, SaveState, Shell, Tab};
use crate::services::{Services, Slot, project_dir};
use crate::{icons, markdown, theme};
use chronophone_protocol::assistant::{
    ModelInfo, Part, Plan, PlanToApply, SceneFile, StudioEdit, Usage, describe_edit, parse_answer,
};
use chronophone_protocol::{ActionKind, ActionOptions};
use eframe::egui::{self, RichText};

/// Models listed in the picker.
const LISTED: usize = 200;

/// What a background application of a plan (or its undo) brings back.
enum Outcome {
    Applied { index: usize, undo: String, update: bool, first_scene: Option<String> },
    Undone { index: usize },
    Failed(String),
}

/// What the drawer remembers between frames.
pub struct State {
    conversation: Option<Conversation>,
    prefs: Prefs,
    /// A key is set (checked once: the environment does not change under the window).
    available: bool,
    /// Search providers whose key is set.
    providers: Vec<String>,
    models: Vec<ModelInfo>,
    models_slot: Slot<Result<Vec<ModelInfo>, String>>,
    models_asked: bool,
    input: String,
    /// A plan waiting for the draft to be saved: message index and "then update the video".
    apply: Option<(usize, bool)>,
    busy: bool,
    outcome: Slot<Outcome>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            conversation: None,
            prefs: Prefs::load(),
            available: chronophone_ai::openrouter::available(),
            providers: chronophone_ai::search::providers(),
            models: Vec::new(),
            models_slot: Slot::default(),
            models_asked: false,
            input: String::new(),
            apply: None,
            busy: false,
            outcome: Slot::default(),
        }
    }
}

impl State {
    fn conversation(&mut self, project: &str) -> &mut Conversation {
        self.conversation.get_or_insert_with(|| Conversation::load(project))
    }

    /// Takes the answer's events, even with the drawer closed; true when something changed.
    pub fn poll(&mut self) -> bool {
        self.conversation.as_mut().is_some_and(Conversation::poll)
    }

    fn options(&self, tab: Tab, segment: Option<String>, display: Option<String>) -> SendOptions {
        SendOptions {
            model: self.prefs.model.clone(),
            web: self.prefs.web.clone(),
            step: Some(tab.id().to_owned()),
            segment,
            display,
        }
    }

    fn default_model(&self) -> String {
        if self.models.is_empty() {
            "par défaut".to_owned()
        } else {
            chronophone_ai::openrouter::default_model(&self.models)
        }
    }
}

#[cfg(test)]
impl State {
    /// As with a key, without listing the models (no network), on these messages.
    pub fn offline(&mut self, project: &str, messages: Vec<Message>) {
        self.available = true;
        self.models_asked = true;
        self.conversation(project).messages = messages;
    }

    /// A plan is being applied or undone.
    pub fn is_busy(&self) -> bool {
        self.busy
    }
}

/// Quick requests offered on each step: label, prompt.
fn suggestions(tab: Tab) -> &'static [(&'static str, &'static str)] {
    match tab {
        Tab::Ecrire => &[
            ("Relire la narration", "Relis toute la narration et propose les améliorations les plus utiles."),
            (
                "Trouver une meilleure accroche",
                "Propose trois accroches plus fortes pour le premier segment, puis applique la meilleure.",
            ),
            ("Ajouter un segment", "Quelle idée manque à ce récit ? Propose un segment à insérer au bon endroit."),
        ],
        Tab::Voix => &[(
            "Préparer le texte pour la voix",
            "Repère dans tous les segments ce qui se lira mal par une voix de synthèse (nombres, sigles, parenthèses, phrases trop longues) et propose les corrections.",
        )],
        Tab::Musique => &[
            (
                "Choisir les ambiances",
                "Propose une ambiance (mood) pour chaque segment qui suive la progression dramatique du récit.",
            ),
            (
                "Régler la tonalité",
                "Propose une tonalité (music.root, music.major) adaptée au sujet et explique ton choix en une phrase.",
            ),
        ],
        Tab::Verifier => &[
            (
                "Écrire les scènes manquantes",
                "Écris la scène 3D des segments qui n’ont pas encore de fichier de scène.",
            ),
            (
                "Idées de mise en scène",
                "Pour chaque segment, propose en une ligne une idée de mise en scène 3D simple et forte.",
            ),
        ],
        Tab::Exporter => {
            &[("Titre et description", "Propose un titre et une description courte pour publier cette vidéo en ligne.")]
        }
        Tab::Reglages => &[
            (
                "Titre, surtitre, phrase finale",
                "Propose un titre, un surtitre et une phrase finale pour cette capsule.",
            ),
            ("Générique", "Rédige le générique (credits) : sources, voix utilisée, images Three.js, musique générée."),
        ],
    }
}

/// `1050 jetons (dont 800 en cache) · 0.0010 $`.
fn usage_line(u: &Usage) -> String {
    format!(
        "{} jetons{}{}",
        u.prompt_tokens + u.completion_tokens,
        if u.cached_tokens > 0 { format!(" (dont {} en cache)", u.cached_tokens) } else { String::new() },
        u.cost.map(|c| format!(" · {} $", chronophone_core::js::to_fixed(c, 4))).unwrap_or_default()
    )
}

/// A model of the list, with its price.
fn model_label(m: &ModelInfo) -> String {
    if m.prompt == 0.0 && m.completion == 0.0 {
        format!("{} · gratuit", m.name)
    } else {
        format!(
            "{} · {} / {} $ par M jetons",
            m.name,
            chronophone_core::js::to_fixed(m.prompt, 2),
            chronophone_core::js::to_fixed(m.completion, 2)
        )
    }
}

/// `3 points laissés`, `1 point laissé`.
fn plural_s(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

/// The plan as written back to the project.
fn to_apply(plan: &Plan) -> PlanToApply {
    PlanToApply {
        edits: plan.edits.clone(),
        scenes: plan.scenes.iter().map(|s| SceneFile { id: s.id.clone(), code: s.code.clone() }).collect(),
    }
}

/// Writes `plan` to the project on a background thread.
fn start_apply(services: &Services, project: &str, index: usize, plan: &Plan, update: bool, out: Slot<Outcome>) {
    let dir = project_dir(&services.root, project);
    let first_scene = plan.scenes.first().map(|s| s.id.clone());
    let plan = to_apply(plan);
    services.blocking(
        move || -> Result<String, String> {
            let dir = dir?;
            let project = chronophone_core::project::load_project(&chronophone_core::js::path::text(&dir))
                .map_err(|e| e.to_string())?;
            chronophone_ai::apply::apply_plan(&project, &plan).map(|a| a.undo).map_err(|e| match e {
                chronophone_ai::apply::ApplyError::Rejected(m) | chronophone_ai::apply::ApplyError::Failed(m) => m,
            })
        },
        move |r| {
            out.put(match r {
                Ok(undo) => Outcome::Applied { index, undo, update, first_scene },
                Err(e) => Outcome::Failed(e),
            });
        },
    );
}

/// Puts back the files a plan changed, on a background thread.
fn start_undo(services: &Services, project: &str, index: usize, key: String, out: Slot<Outcome>) {
    let dir = project_dir(&services.root, project);
    services.blocking(
        move || -> Result<(), String> {
            let dir = dir?;
            let project = chronophone_core::project::load_project(&chronophone_core::js::path::text(&dir))
                .map_err(|e| e.to_string())?;
            chronophone_ai::apply::undo_plan(&project, &key).map(drop)
        },
        move |r| out.put(r.map_or_else(Outcome::Failed, |()| Outcome::Undone { index })),
    );
}

/// Sends what is waiting (requests from the steps, a plan to apply) once the draft is written,
/// and takes what the background work brought.
fn settle(view: &mut ProjectView, tab: Tab, cx: &mut Shell<'_>) {
    let name = view.name().to_owned();
    let saving = matches!(view.save_state(), SaveState::Pending | SaveState::Saving);
    if saving
        && view.save_state() == SaveState::Pending
        && (!view.steps.asks.is_empty() || view.steps.chat.apply.is_some())
    {
        view.save(cx.services);
    }
    if !saving {
        // a capsule with errors is sent as it is on disk: the assistant may be asked to fix it
        let streaming = view.steps.chat.conversation(&name).streaming();
        if !streaming && !view.steps.asks.is_empty() {
            let ask = view.steps.asks.remove(0);
            let opts = view.steps.chat.options(tab, ask.segment, ask.display);
            view.steps.chat.conversation(&name).send(cx.services, &ask.prompt, &opts);
        }
        if let Some((index, update)) = view.steps.chat.apply.take() {
            if matches!(view.save_state(), SaveState::Invalid | SaveState::Error) {
                cx.toasts
                    .notify("La capsule contient des erreurs : corrigez-les avant d’appliquer la proposition.", true);
                view.steps.chat.busy = false;
            } else if let Some(plan) =
                view.steps.chat.conversation(&name).messages.get(index).and_then(|m| m.plan.clone())
            {
                let out = view.steps.chat.outcome.clone();
                start_apply(cx.services, &name, index, &plan, update, out);
            } else {
                view.steps.chat.busy = false;
            }
        }
    }
    if let Some(outcome) = view.steps.chat.outcome.take() {
        view.steps.chat.busy = false;
        match outcome {
            Outcome::Applied { index, undo, update, first_scene } => {
                view.steps.chat.conversation(&name).set_applied(index, Applied::Done { undo });
                let job = update.then(|| {
                    let options = ActionOptions { draft: Some(true), ..ActionOptions::default() };
                    cx.services.jobs.submit(&name, ActionKind::Make, options)
                });
                cx.toasts.notify(
                    if job.is_some() {
                        "modifications appliquées : mise à jour de la vidéo lancée"
                    } else {
                        "modifications appliquées"
                    },
                    false,
                );
                view.stale();
                let t0 = first_scene
                    .and_then(|id| view.detail()?.timeline.segments.iter().find(|s| s.spec.id == id).map(|s| s.t0));
                if let Some(t0) = t0 {
                    view.seek_to(t0);
                }
            }
            Outcome::Undone { index } => {
                view.steps
                    .chat
                    .conversation(&name)
                    .set_applied(index, Applied::Undone(crate::conversation::UndoneTag::Undone));
                cx.toasts.notify("modifications annulées", false);
                view.stale();
            }
            Outcome::Failed(e) => cx.toasts.notify(e, true),
        }
    }
    let s = &mut view.steps.chat;
    if let Some(r) = s.models_slot.take() {
        // without the list, the model is typed by hand
        s.models = r.unwrap_or_default();
    }
    if s.available && !s.models_asked {
        s.models_asked = true;
        let slot = s.models_slot.clone();
        let waker = cx.services.waker.clone();
        cx.services.runtime.spawn(async move {
            slot.put(chronophone_ai::openrouter::list_models().await);
            waker.wake();
        });
    }
}

/// What a click in the conversation asks for.
enum Action {
    Send(String, Option<String>),
    Resume,
    Apply(usize, bool),
    Undo(usize, String),
}

/// The drawer.
pub fn drawer(view: &mut ProjectView, ui: &mut egui::Ui, tab: Tab, cx: &mut Shell<'_>) {
    settle(view, tab, cx);
    let name = view.name().to_owned();
    let mut action = None;
    let mut close = false;
    {
        let s = &mut view.steps.chat;
        let empty = s.conversation(&name).messages.is_empty();
        ui.horizontal(|ui| {
            icons::show(ui, "sparkle", 18.0, theme::ACCENT);
            ui.label(theme::h2("Assistant"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = icons::bare(ui, "close", 16.0, theme::MUTED, "Fermer").clicked();
                if !empty && icons::bare(ui, "trash", 16.0, theme::MUTED, "Nouvelle conversation").clicked() {
                    s.conversation(&name).clear();
                }
            });
        });
        ui.separator();
        if s.available {
            settings(ui, s);
            ui.add_space(6.0);
            action = conversation(ui, s, &name, tab);
        } else {
            no_key(ui);
        }
    }
    if close {
        view.steps.assistant_open = false;
    }
    match action {
        Some(Action::Send(text, display)) => {
            let opts = view.steps.chat.options(tab, None, display);
            view.steps.chat.conversation(&name).send(cx.services, &text, &opts);
        }
        Some(Action::Resume) => {
            let opts = view.steps.chat.options(tab, None, None);
            view.steps.chat.conversation(&name).resume(cx.services, &opts);
        }
        Some(Action::Apply(index, update)) => {
            // edits typed in the editor must be on disk first: the plan applies to capsule.json
            view.steps.chat.busy = true;
            view.steps.chat.apply = Some((index, update));
            if view.dirty() {
                view.save(cx.services);
            }
            cx.services.waker.wake();
        }
        Some(Action::Undo(index, key)) => {
            view.steps.chat.busy = true;
            let out = view.steps.chat.outcome.clone();
            start_undo(cx.services, &name, index, key, out);
        }
        None => {}
    }
}

fn no_key(ui: &mut egui::Ui) {
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        icons::show(ui, "key", 26.0, theme::MUTED);
        ui.label(theme::h2("Clé OpenRouter manquante"));
    });
    ui.add_space(6.0);
    ui.add(egui::Label::new(
        "L’assistant utilise OpenRouter, comme la voix. Fermez l’application puis relancez-la depuis un terminal avec votre clé :",
    ).wrap());
    ui.add_space(4.0);
    ui.label(RichText::new("OPENROUTER_API_KEY=sk-or-… chronophone app").monospace());
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(theme::small("La clé reste dans l’environnement : elle n’est jamais écrite dans un fichier."))
            .wrap(),
    );
}

/// The model and the web search.
fn settings(ui: &mut egui::Ui, s: &mut State) {
    let mut model = s.prefs.model.clone().unwrap_or_default();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::small("Modèle"));
        let width = (ui.available_width() - 150.0).max(120.0);
        let edit = egui::TextEdit::singleline(&mut model).hint_text(s.default_model()).desired_width(width);
        changed |= ui.add(edit).changed();
        let list = egui::Button::image(icons::image(ui.ctx(), "down", 14.0, theme::MUTED).alt_text("Modèles"));
        egui::containers::menu::MenuButton::from_button(list).ui(ui, |ui| {
            ui.set_max_height(360.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                if s.models.is_empty() {
                    ui.label(theme::small("liste des modèles indisponible : tapez un identifiant"));
                }
                let typed = model.to_lowercase();
                let found = s
                    .models
                    .iter()
                    .filter(|m| typed.is_empty() || m.id.contains(&typed) || m.name.to_lowercase().contains(&typed));
                for m in found.take(LISTED) {
                    if ui.selectable_label(m.id == model, model_label(m)).on_hover_text(&m.id).clicked() {
                        model.clone_from(&m.id);
                        changed = true;
                        ui.close();
                    }
                }
            });
        });
        let web = s.prefs.web.clone();
        let shown =
            web.as_deref().and_then(|w| SEARCH.iter().find(|(id, ..)| *id == w)).map_or("Web : non", |(_, l, _)| *l);
        let hint = match web.as_deref().and_then(|w| SEARCH.iter().find(|(id, ..)| *id == w)) {
            Some((_, _, cost)) => {
                format!("Le modèle reçoit des résultats du web avant de répondre et cite ses sources. {cost}")
            }
            None => "Recherche web avant de répondre (dates, chiffres, citations à vérifier).".to_owned(),
        };
        egui::ComboBox::from_id_salt("assistant-web")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui.selectable_label(web.is_none(), "Web : non").clicked() {
                    s.prefs.web = None;
                    s.prefs.save();
                }
                for (id, label, _) in SEARCH {
                    let ready = s.providers.iter().any(|p| p == id);
                    let text = if ready { label.to_owned() } else { format!("{label} (clé absente)") };
                    let r = ui.add_enabled(ready, egui::Button::selectable(web.as_deref() == Some(id), text));
                    if r.clicked() {
                        s.prefs.web = Some(id.to_owned());
                        s.prefs.save();
                    }
                }
            })
            .response
            .on_hover_text(hint);
    });
    if changed {
        s.prefs.model = Some(model.trim().to_owned()).filter(|m| !m.is_empty());
        s.prefs.save();
    }
}

/// The messages, the suggestions and the input.
fn conversation(ui: &mut egui::Ui, s: &mut State, name: &str, tab: Tab) -> Option<Action> {
    let mut action = None;
    let busy = s.busy;
    let input_height = 150.0;
    let conv = s.conversation(name);
    let streaming = conv.streaming();
    let usage = conv.messages.last().filter(|m| m.role == "assistant").and_then(|m| m.usage.flatten());
    egui::ScrollArea::vertical()
        .id_salt("assistant-messages")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - input_height).max(120.0))
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if conv.messages.is_empty() {
                ui.add(egui::Label::new(theme::muted(
                    "Je connais la narration, les durées et le code des scènes de ce projet. Demandez-moi d’écrire, de relire ou de programmer une scène : je propose, vous appliquez.",
                )).wrap());
            }
            let last = conv.messages.len().saturating_sub(1);
            for (i, m) in conv.messages.iter().enumerate() {
                if let Some(a) = message(ui, m, i, streaming && i == last, busy) {
                    action = Some(a);
                }
                ui.add_space(10.0);
            }
        });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        for (label, prompt) in suggestions(tab) {
            if ui.add_enabled(!streaming, egui::Button::new(theme::small(*label))).clicked() {
                action = Some(Action::Send((*prompt).to_owned(), Some((*label).to_owned())));
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let rows = s.input.split('\n').count().clamp(2, 6);
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        let edit = egui::TextEdit::multiline(&mut s.input)
            .hint_text("Demandez quelque chose… (Entrée pour envoyer, Maj+Entrée pour aller à la ligne)")
            .desired_rows(rows)
            .desired_width(ui.available_width() - 40.0)
            .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter)));
        let r = ui.add(edit);
        let conv = s.conversation.as_mut().expect("loaded above");
        if streaming {
            if icons::bare(ui, "stop", 20.0, theme::BAD, "Arrêter la réponse").clicked() {
                conv.stop();
            }
        } else {
            let ready = !s.input.trim().is_empty();
            let send = ui.add_enabled_ui(ready, |ui| icons::bare(ui, "send", 20.0, theme::ACCENT, "Envoyer")).inner;
            if ready && (send.clicked() || (enter && r.has_focus())) {
                action = Some(Action::Send(s.input.trim().to_owned(), None));
                s.input.clear();
            }
        }
    });
    if let Some(u) = usage {
        ui.label(theme::small(usage_line(&u)));
    }
    action
}

/// One message: text, compact blocks, checks and the validation card.
fn message(ui: &mut egui::Ui, m: &Message, index: usize, live: bool, busy: bool) -> Option<Action> {
    if m.role == "user" {
        let frame = egui::Frame::new()
            .fill(theme::ACCENT.linear_multiply(0.14))
            .corner_radius(theme::RADIUS)
            .inner_margin(egui::Margin::symmetric(10, 6));
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            frame.show(ui, |ui| {
                ui.set_max_width(ui.available_width() * 0.85);
                ui.add(egui::Label::new(m.display.as_deref().unwrap_or(&m.content)).wrap());
            });
        });
        return None;
    }
    let mut action = None;
    let id = egui::Id::unique(("assistant-message", index));
    // each correction round starts after a blank line appended to the content (conversation.rs)
    let parts = parse_answer(&m.content);
    let checking =
        live && m.plan.is_none() && m.invalid.is_none() && parts.iter().any(|p| p.is_block() && p.complete());
    for (k, p) in parts.into_iter().enumerate() {
        match p {
            Part::Text(t) => markdown::show(ui, &t),
            Part::Code { code, .. } => code_block(ui, &code),
            block => chip(ui, id.with(("chip", k)), &block),
        }
    }
    for (k, errors) in m.repairs.iter().flatten().enumerate() {
        let n = errors.len();
        let sent = if n > 1 { format!("{n} erreurs renvoyées") } else { format!("{n} erreur renvoyée") };
        egui::CollapsingHeader::new(theme::small(format!("Correction automatique {} : {sent} au modèle", k + 1)))
            .id_salt(id.with(("repair", k)))
            .show(ui, |ui| bullets(ui, errors));
    }
    if live && let Some(n) = m.notices.as_ref().and_then(|n| n.last()) {
        ui.label(theme::small(n));
    }
    if live && m.content.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(theme::small("réflexion…"));
        });
    }
    if checking {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(theme::small("Vérification (capsule et compilation des scènes)…"));
        });
    }
    if let Some(plan) = &m.plan
        && let Some(a) = plan_card(ui, id, plan, m.applied.as_ref(), index, busy)
    {
        action = Some(a);
    }
    if let Some(errors) = &m.invalid {
        let frame = theme::panel().stroke(egui::Stroke::new(1.0, theme::BAD)).inner_margin(10);
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::show(ui, "alert", 14.0, theme::BAD);
                ui.label(RichText::new("Proposition refusée par les vérifications").strong());
            });
            bullets(ui, errors);
            if ui.add(icons::button(ui, "refresh", "Réessayer autrement").small()).clicked() {
                let retry = format!(
                    "Ta proposition échoue encore aux vérifications :\n{}\nReprends-la autrement.",
                    errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n")
                );
                action = Some(Action::Send(retry, Some("Réessayer autrement".to_owned())));
            }
        });
    }
    if let Some(e) = &m.error {
        ui.horizontal_top(|ui| {
            icons::show(ui, "alert", 14.0, theme::BAD);
            ui.add(egui::Label::new(RichText::new(e).color(theme::BAD)).wrap());
        });
    }
    if m.is_partial() && !live && !m.content.trim().is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::small("Réponse interrompue : ce qui a été reçu est gardé."));
            if ui.add(icons::button(ui, "refresh", "Reprendre").small()).clicked() {
                action = Some(Action::Resume);
            }
        });
    }
    if !live && let Some(model) = &m.model {
        ui.label(theme::small(model));
    }
    action
}

fn bullets(ui: &mut egui::Ui, items: &[String]) {
    for e in items {
        ui.horizontal_top(|ui| {
            ui.label(theme::muted("•"));
            ui.add(egui::Label::new(e).wrap());
        });
    }
}

fn code_block(ui: &mut egui::Ui, code: &str) {
    egui::Frame::new().fill(theme::PANEL_3).corner_radius(4).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(code).monospace().size(12.0)).wrap());
    });
}

/// A block of the answer, shown compactly: the validation card gathers what will be applied.
fn chip(ui: &mut egui::Ui, id: egui::Id, part: &Part) {
    let (label, body) = match part {
        Part::Edits { body, .. } => ("modifications de la capsule".to_owned(), body),
        Part::Scene { id, code, .. } => (format!("scenes/{id}.rs"), code),
        Part::Patch { id, body, .. } => (format!("retouche de scenes/{id}.rs"), body),
        Part::Text(t) | Part::Code { code: t, .. } => (String::new(), t),
    };
    let label = if part.complete() { label } else { format!("{label} (en cours d’écriture…)") };
    egui::CollapsingHeader::new(theme::small(label)).id_salt(id).show(ui, |ui| code_block(ui, body));
}

/// The validation card of a checked proposal: what will change, then apply (and update the
/// video) or undo.
fn plan_card(
    ui: &mut egui::Ui,
    id: egui::Id,
    plan: &Plan,
    applied: Option<&Applied>,
    index: usize,
    busy: bool,
) -> Option<Action> {
    let mut action = None;
    let done = applied.is_some();
    let undone = matches!(applied, Some(Applied::Undone(_)));
    let stroke = if done { theme::LINE } else { theme::ACCENT };
    theme::panel().stroke(egui::Stroke::new(1.0, stroke)).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            icons::show(ui, if done { "check" } else { "sparkle" }, 14.0, if done { theme::OK } else { theme::ACCENT });
            ui.label(
                RichText::new(if undone {
                    "Annulé"
                } else if done {
                    "Appliqué"
                } else {
                    "Prêt à appliquer"
                })
                .strong(),
            );
            if !done {
                let scenes = if plan.scenes.is_empty() { "" } else { ", scènes compilées" };
                ui.label(theme::small(format!("vérifié : capsule valide{scenes}")));
            }
        });
        if !plan.dropped.is_empty() {
            let (n, s) = (plan.dropped.len(), plural_s(plan.dropped.len()));
            let title = format!("{n} point{s} laissé{s} de côté (toujours en erreur) : le reste peut être appliqué");
            egui::CollapsingHeader::new(RichText::new(title).small().color(theme::WARN))
                .id_salt(id.with("dropped"))
                .show(ui, |ui| bullets(ui, &plan.dropped));
        }
        if !plan.warnings.is_empty() {
            let (n, s) = (plan.warnings.len(), plural_s(plan.warnings.len()));
            egui::CollapsingHeader::new(theme::small(format!("{n} ajustement{s} automatique{s}")))
                .id_salt(id.with("warnings"))
                .show(ui, |ui| bullets(ui, &plan.warnings));
        }
        for (k, e) in plan.edits.iter().enumerate() {
            ui.horizontal_top(|ui| {
                ui.label(theme::muted("•"));
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(describe_edit(e)).wrap());
                    if let Some(t) = e.segment_text() {
                        ui.add(
                            egui::Label::new(RichText::new(format!("« {t} »")).italics().color(theme::MUTED)).wrap(),
                        );
                    }
                    if let StudioEdit::Replace { segments } = e {
                        egui::CollapsingHeader::new(theme::small("lire")).id_salt(id.with(("replace", k))).show(
                            ui,
                            |ui| {
                                for seg in segments {
                                    let field =
                                        |k: &str| seg.get(k).and_then(serde_json::Value::as_str).unwrap_or_default();
                                    let key = field("key");
                                    let meta = format!(
                                        "{} · {}{}",
                                        field("id"),
                                        field("mood"),
                                        if key.is_empty() { String::new() } else { format!(" · {key}") }
                                    );
                                    ui.label(RichText::new(meta).strong().small());
                                    ui.add(egui::Label::new(field("text")).wrap());
                                }
                            },
                        );
                    }
                });
            });
        }
        for (k, sc) in plan.scenes.iter().enumerate() {
            let label = if sc.created {
                format!("nouvelle scène « {} »", sc.id)
            } else {
                format!("scène « {} » : +{} −{} lignes", sc.id, sc.added, sc.removed)
            };
            ui.horizontal_top(|ui| {
                ui.label(theme::muted("•"));
                ui.vertical(|ui| {
                    ui.label(label);
                    egui::CollapsingHeader::new(theme::small("voir le code"))
                        .id_salt(id.with(("scene", k)))
                        .show(ui, |ui| code_block(ui, &sc.code));
                });
            });
        }
        ui.add_space(6.0);
        if !done {
            let key = id.with("update");
            let mut update = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(true);
            if ui.checkbox(&mut update, "Puis mettre à jour la vidéo (voix, musique, brouillon 720p)").changed() {
                ui.data_mut(|d| d.insert_temp(key, update));
            }
            let validate = egui::Button::image_and_text(
                icons::image(ui.ctx(), "check", 16.0, theme::ACCENT_INK),
                RichText::new("Valider").color(theme::ACCENT_INK),
            )
            .fill(theme::ACCENT);
            if ui.add_enabled(!busy, validate).clicked() {
                action = Some(Action::Apply(index, update));
            }
        }
        if let Some(Applied::Done { undo }) = applied
            && ui.add_enabled(!busy, icons::button(ui, "undo", "Annuler ces modifications").small()).clicked()
        {
            action = Some(Action::Undo(index, undo.clone()));
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let u = Usage { prompt_tokens: 1000, completion_tokens: 50, cached_tokens: 800, cost: Some(0.001) };
        assert_eq!(usage_line(&u), "1050 jetons (dont 800 en cache) · 0.0010 $");
        assert_eq!(suggestions(Tab::Voix).len(), 1);
        let free = ModelInfo { id: "a".into(), name: "A".into(), context: 0, prompt: 0.0, completion: 0.0, created: 0 };
        assert_eq!(model_label(&free), "A · gratuit");
        assert_eq!(plural_s(1), "");
    }
}
