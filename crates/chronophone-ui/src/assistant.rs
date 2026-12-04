//! The assistant drawer (`Assistant.tsx`, `AssistantMessage.tsx`, `PlanCard.tsx`): a conversation
//! that knows the project, with suggestions for the current step. Its proposals (narration
//! edits, scene files) are checked by the server, then applied in one click.

use crate::api;
use crate::conversation::{self as chat, Applied, Message, SEARCH, SendOptions};
use crate::markdown::Markdown;
use crate::project::Ctx;
use crate::router::Tab;
use crate::toast::{attempt, notify};
use crate::ui::{Button, Icon};
use chronophone_protocol::AiStatus;
use chronophone_protocol::assistant::{ModelInfo, Part, Plan, StudioEdit, Usage, describe_edit, parse_answer};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::sync::OnceLock;

/// A request for the assistant, made outside a project view (job dock, preview errors).
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// The project it is about.
    pub project: String,
    /// What the model receives.
    pub prompt: String,
    /// What the conversation shows.
    pub display: String,
    /// The segment it is about.
    pub segment: Option<String>,
}

/// The last request made outside a project view; the open project takes it.
pub fn requests() -> RwSignal<Option<Ask>> {
    static ASK: OnceLock<RwSignal<Option<Ask>>> = OnceLock::new();
    *ASK.get_or_init(|| crate::store::global(|| RwSignal::new(None)))
}

/// Asks the assistant about `project` (`askAssistant` of the TypeScript UI).
pub fn ask_assistant(project: &str, prompt: String, display: &str, segment: Option<String>) {
    requests().set(Some(Ask { project: project.to_owned(), prompt, display: display.to_owned(), segment }));
}

/// The end of a long error message, for a prompt.
pub fn error_excerpt(text: &str) -> String {
    const MAX: usize = 1500;
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= MAX {
        text.to_owned()
    } else {
        format!("…{}", String::from_utf16_lossy(&units[units.len() - MAX..]))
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

/// The drawer.
#[component]
pub fn Assistant(ctx: Ctx, on_close: Callback<()>) -> impl IntoView {
    let name = ctx.name();
    let conv = chat::conversation(&name);
    let status = RwSignal::new(None::<AiStatus>);
    let models = RwSignal::new(Vec::<ModelInfo>::new());
    let model = RwSignal::new(chat::model_pref().unwrap_or_default());
    let web = RwSignal::new(chat::web_pref());
    let input = RwSignal::new(String::new());
    let scroller = NodeRef::<leptos::html::Div>::new();

    spawn_local(async move {
        let s =
            api::ai_status().await.unwrap_or(AiStatus { available: false, default_model: None, search: Vec::new() });
        if status.is_disposed() {
            return;
        }
        let available = s.available;
        status.set(Some(s));
        if available
            && let Ok(m) = api::ai_models().await
            && !models.is_disposed()
        {
            models.set(m);
        }
    });
    // follows the answer while the list is scrolled to its end
    Effect::new(move |_| {
        conv.track();
        if let Some(el) = scroller.get_untracked()
            && el.scroll_height() - el.scroll_top() - el.client_height() < 160
        {
            el.set_scroll_top(el.scroll_height());
        }
    });

    let streaming = Memo::new(move |_| conv.with(|c| c.streaming));
    let project = StoredValue::new(name);
    let submit = move |text: String, display: Option<String>| {
        if text.trim().is_empty() || streaming.get_untracked() {
            return;
        }
        chat::send(
            &project.get_value(),
            text.trim(),
            SendOptions {
                model: Some(model.get_untracked()).filter(|m| !m.is_empty()),
                web: web.get_untracked(),
                step: Some(ctx.tab.get_untracked().id().to_owned()),
                segment: None,
                display,
            },
        );
        input.set(String::new());
    };
    let pick_model = move |id: String| {
        chat::set_pref(chat::MODEL_KEY, Some(id.as_str()).filter(|s| !s.is_empty()));
        model.set(id);
    };
    let pick_web = move |v: String| {
        let v = Some(v).filter(|v| !v.is_empty());
        chat::set_pref(chat::WEB_KEY, v.as_deref());
        web.set(v);
    };
    let usage = move || {
        conv.with(|c| {
            c.messages.last().filter(|m| m.role == "assistant").and_then(|m| m.usage.flatten()).map(|u| usage_line(&u))
        })
    };
    let web_title = move || match web.get() {
        Some(p) => {
            let hint = SEARCH.iter().find(|(id, ..)| *id == p).map_or("", |(_, _, h)| *h);
            format!("Le modèle reçoit des résultats du web avant de répondre et cite ses sources. {hint}")
        }
        None => "Recherche web avant de répondre (dates, chiffres, citations à vérifier).".to_owned(),
    };

    let conversation_view = move || {
        view! {
            <div class="assistant-model">
                <label>
                    <span>"Modèle"</span>
                    <input
                        list="ai-models"
                        prop:value=move || model.get()
                        placeholder=move || {
                            status
                                .with(|s| s.as_ref().and_then(|s| s.default_model.clone()))
                                .unwrap_or_else(|| "par défaut".into())
                        }
                        on:change=move |e| pick_model(event_target_value(&e).trim().to_owned())
                    />
                </label>
                <label class="assistant-web" title=web_title>
                    <Icon name="search" size=14 />
                    <select
                        aria-label="Recherche web"
                        prop:value=move || web.get().unwrap_or_default()
                        on:change=move |e| pick_web(event_target_value(&e))
                    >
                        <option value="">"Web : non"</option>
                        {SEARCH
                            .iter()
                            .map(|(id, label, _)| {
                                let ready = move || {
                                    status
                                        .with(|s| {
                                            s.as_ref().map_or(*id == "openrouter", |s| s.search.iter().any(|p| p == id))
                                        })
                                };
                                view! {
                                    <option value=*id disabled=move || !ready()>
                                        {*label}
                                        {move || if ready() { "" } else { " (clé absente)" }}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>
                </label>
                <datalist id="ai-models">
                    {move || {
                        models
                            .with(|m| {
                                m.iter()
                                    .take(400)
                                    .map(|m| view! { <option value=m.id.clone()>{model_label(m)}</option> })
                                    .collect_view()
                            })
                    }}
                </datalist>
            </div>

            <div class="assistant-messages" node_ref=scroller>
                <Show when=move || conv.with(|c| c.messages.is_empty())>
                    <div class="assistant-hello">
                        <p>
                            "Je connais la narration, les durées et le code des scènes de ce projet. Demandez-moi d’écrire, de relire ou de programmer une scène : je propose, vous appliquez."
                        </p>
                    </div>
                </Show>
                {move || {
                    let (messages, streaming) = conv.with(|c| (c.messages.clone(), c.streaming));
                    let last = messages.len().saturating_sub(1);
                    messages
                        .into_iter()
                        .enumerate()
                        .map(|(i, m)| view! { <MessageView message=m index=i ctx=ctx live=streaming && i == last /> })
                        .collect_view()
                }}
            </div>

            <div class="assistant-suggestions">
                {move || {
                    suggestions(ctx.tab.get())
                        .iter()
                        .map(|(label, prompt)| {
                            view! {
                                <button
                                    type="button"
                                    class="suggestion"
                                    disabled=move || streaming.get()
                                    on:click=move |_| submit((*prompt).to_owned(), Some((*label).to_owned()))
                                >
                                    {*label}
                                </button>
                            }
                        })
                        .collect_view()
                }}
            </div>

            <form
                class="assistant-input"
                on:submit=move |e| {
                    e.prevent_default();
                    submit(input.get_untracked(), None);
                }
            >
                <textarea
                    rows=move || input.with(|t| t.split('\n').count().clamp(2, 8))
                    placeholder="Demandez quelque chose… (Entrée pour envoyer, Maj+Entrée pour aller à la ligne)"
                    prop:value=move || input.get()
                    on:input=move |e| input.set(event_target_value(&e))
                    on:keydown=move |e| {
                        if e.key() == "Enter" && !e.shift_key() {
                            e.prevent_default();
                            submit(input.get_untracked(), None);
                        }
                    }
                ></textarea>
                {move || {
                    if streaming.get() {
                        view! {
                            <Button
                                icon="stop"
                                variant="danger"
                                title="Arrêter la réponse"
                                on_click=move |()| chat::stop(&project.get_value())
                            />
                        }
                            .into_any()
                    } else {
                        view! {
                            <Button
                                submit=true
                                icon="send"
                                variant="primary"
                                title="Envoyer"
                                disabled=Signal::derive(move || input.with(|t| t.trim().is_empty()))
                            />
                        }
                            .into_any()
                    }
                }}
            </form>
            {move || usage().map(|u| view! { <p class="assistant-usage">{u}</p> })}
        }
    };

    view! {
        <aside class="assistant" aria-label="Assistant">
            <header class="assistant-head">
                <Icon name="sparkle" />
                <b>"Assistant"</b>
                <div class="grow" />
                <Show when=move || conv.with(|c| !c.messages.is_empty())>
                    <Button
                        small=true
                        variant="ghost"
                        icon="trash"
                        title="Nouvelle conversation"
                        on_click=move |()| chat::clear(&project.get_value())
                    />
                </Show>
                <Button small=true variant="ghost" icon="close" title="Fermer" on_click=on_close />
            </header>
            {move || {
                if status.with(|s| s.as_ref().is_some_and(|s| !s.available)) {
                    view! {
                        <div class="assistant-empty">
                            <Icon name="key" size=26 />
                            <h3>"Clé OpenRouter manquante"</h3>
                            <p>
                                "L’assistant utilise OpenRouter, comme la voix. Arrêtez l’interface (Ctrl+C) puis relancez-la depuis un terminal avec votre clé :"
                            </p>
                            <pre>"OPENROUTER_API_KEY=sk-or-… chronophone ui"</pre>
                            <p class="small muted">
                                "La clé reste dans l’environnement : elle n’est jamais écrite dans un fichier ni envoyée au navigateur."
                            </p>
                        </div>
                    }
                        .into_any()
                } else {
                    conversation_view().into_any()
                }
            }}
        </aside>
    }
}

/// One message: text, compact blocks, checks and the validation card.
#[component]
fn MessageView(message: Message, index: usize, ctx: Ctx, live: bool) -> impl IntoView {
    if message.role == "user" {
        return view! {
            <div class="msg msg-user">
                <p>{message.display.clone().unwrap_or(message.content)}</p>
            </div>
        }
        .into_any();
    }
    // each correction round starts after a blank line appended to the content (conversation.rs)
    let parts = parse_answer(&message.content);
    let checking = live
        && message.plan.is_none()
        && message.invalid.is_none()
        && parts.iter().any(|p| p.is_block() && p.complete());
    let body = parts
        .into_iter()
        .map(|p| match p {
            Part::Text(t) => view! { <Markdown text=t /> }.into_any(),
            Part::Code { code, .. } => view! { <pre class="code">{code}</pre> }.into_any(),
            block => view! { <BlockChip part=block /> }.into_any(),
        })
        .collect_view();
    let repairs = message
        .repairs
        .clone()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(k, errors)| {
            let n = errors.len();
            let sent = if n > 1 { format!("{n} erreurs renvoyées") } else { format!("{n} erreur renvoyée") };
            view! {
                <details class="msg-repair">
                    <summary>
                        <Icon name="refresh" size=13 />
                        {format!(" Correction automatique {} : {sent} au modèle", k + 1)}
                    </summary>
                    <ul>{errors.into_iter().map(|e| view! { <li>{e}</li> }).collect_view()}</ul>
                </details>
            }
        })
        .collect_view();
    let notice = live.then(|| message.notices.as_ref().and_then(|n| n.last().cloned())).flatten();
    let typing = live && message.content.is_empty();
    let invalid = message.invalid.clone().map(|errors| {
        let retry = format!(
            "Ta proposition échoue encore aux vérifications :\n{}\nReprends-la autrement.",
            errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n")
        );
        view! {
            <div class="proposal proposal-error">
                <div class="proposal-head">
                    <Icon name="alert" size=14 />
                    <b>"Proposition refusée par les vérifications"</b>
                </div>
                <ul>{errors.into_iter().map(|e| view! { <li>{e}</li> }).collect_view()}</ul>
                <Button
                    small=true
                    icon="refresh"
                    on_click=move |()| ctx.ask(retry.clone(), Some("Réessayer autrement".into()), None)
                >
                    "Réessayer autrement"
                </Button>
            </div>
        }
    });
    let interrupted = (message.is_partial() && !live && !message.content.trim().is_empty()).then(|| {
        view! {
            <div class="msg-interrupted">
                <span>"Réponse interrompue : ce qui a été reçu est gardé."</span>
                <Button
                    small=true
                    icon="refresh"
                    variant="accent-soft"
                    on_click=move |()| {
                        chat::resume(
                            &ctx.name(),
                            SendOptions {
                                model: chat::model_pref(),
                                step: Some(ctx.tab.get_untracked().id().to_owned()),
                                ..SendOptions::default()
                            },
                        );
                    }
                >
                    "Reprendre"
                </Button>
            </div>
        }
    });
    let applied = message.applied.clone();
    let plan = message.plan.clone().map(|plan| view! { <PlanCard plan=plan applied=applied index=index ctx=ctx /> });
    let error = message.error.clone().map(|e| {
        view! {
            <p class="msg-error">
                <Icon name="alert" size=14 />
                " "
                {e}
            </p>
        }
    });
    let model = message.model.clone().filter(|_| !live).map(|m| view! { <span class="msg-model">{m}</span> });
    view! {
        <div class="msg msg-assistant">
            {body}
            {repairs}
            {notice.map(|n| view! { <p class="msg-notice">{n}</p> })}
            {typing
                .then(|| {
                    view! {
                        <span class="typing">
                            <i />
                            <i />
                            <i />
                        </span>
                    }
                })}
            {checking
                .then(|| {
                    view! {
                        <div class="proposal proposal-pending">
                            <span class="spinner" />
                            " Vérification (capsule et compilation des scènes)…"
                        </div>
                    }
                })}
            {plan}
            {invalid}
            {error}
            {interrupted}
            {model}
        </div>
    }
    .into_any()
}

/// A block of the answer, shown compactly: the validation card gathers what will be applied.
#[component]
fn BlockChip(part: Part) -> impl IntoView {
    let open = RwSignal::new(false);
    let (label, body, icon) = match &part {
        Part::Edits { body, .. } => ("modifications de la capsule".to_owned(), body.clone(), "text"),
        Part::Scene { id, code, .. } => (format!("scenes/{id}.rs"), code.clone(), "image"),
        Part::Patch { id, body, .. } => (format!("retouche de scenes/{id}.rs"), body.clone(), "image"),
        Part::Text(t) | Part::Code { code: t, .. } => (String::new(), t.clone(), "text"),
    };
    let complete = part.complete();
    view! {
        <div class="block-chip">
            <button type="button" class="link" on:click=move |_| open.update(|o| *o = !*o)>
                {if complete {
                    view! { <Icon name=icon size=13 /> }.into_any()
                } else {
                    view! { <span class="spinner" /> }.into_any()
                }}
                {label}
                {(!complete).then_some(" (en cours d’écriture…)")}
            </button>
            <Show when=move || open.get()>
                <pre class="code">{body.clone()}</pre>
            </Show>
        </div>
    }
}

/// The text of a segment an edit writes.
fn segment_text(e: &StudioEdit) -> Option<String> {
    let text = match e {
        StudioEdit::Update { fields, .. } => fields.get("text"),
        StudioEdit::Insert { segment, .. } => segment.get("text"),
        _ => None,
    };
    text.and_then(serde_json::Value::as_str).map(str::to_owned)
}

/// `3 points laissés`, `1 point laissé`.
fn plural_s(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

/// The validation card of a checked proposal: what will change, then apply (and update the
/// video) or undo.
#[component]
fn PlanCard(plan: Plan, applied: Option<Applied>, index: usize, ctx: Ctx) -> impl IntoView {
    let update = RwSignal::new(true);
    let busy = RwSignal::new(false);
    let code = RwSignal::new(None::<String>);
    let show_all = RwSignal::new(false);
    let stored = StoredValue::new(plan.clone());
    let validate = move |()| {
        busy.set(true);
        spawn_local(async move {
            // edits typed in the editor must be on disk first: the plan applies to capsule.json
            if ctx.save().await {
                let p = stored.get_value();
                if let Some(result) = attempt(chat::apply_plan(&ctx.name(), index, &p, update.get_untracked())).await {
                    notify(
                        if result.job.is_some() {
                            "modifications appliquées : mise à jour de la vidéo lancée"
                        } else {
                            "modifications appliquées"
                        },
                        false,
                    );
                    if let Some(first) = p.scenes.first()
                        && let Some(t0) =
                            ctx.d(|d| d.timeline.segments.iter().find(|s| s.spec.id == first.id).map(|s| s.t0))
                    {
                        ctx.seek(t0);
                    }
                }
            }
            if !busy.is_disposed() {
                busy.set(false);
            }
        });
    };
    let undo_key = match &applied {
        Some(Applied::Done { undo }) => Some(undo.clone()),
        _ => None,
    };
    let done = applied.is_some();
    let undone = matches!(applied, Some(Applied::Undone(_)));
    let dropped = (!plan.dropped.is_empty()).then(|| {
        let s = plural_s(plan.dropped.len());
        view! {
            <details class="proposal-dropped">
                <summary>
                    <Icon name="alert" size=13 />
                    {format!(
                        " {} point{s} laissé{s} de côté (toujours en erreur) : le reste peut être appliqué",
                        plan.dropped.len(),
                    )}
                </summary>
                <ul>{plan.dropped.iter().map(|e| view! { <li>{e.clone()}</li> }).collect_view()}</ul>
            </details>
        }
    });
    let warnings = (!plan.warnings.is_empty()).then(|| {
        let s = plural_s(plan.warnings.len());
        view! {
            <details class="proposal-warnings">
                <summary>{format!("{} ajustement{s} automatique{s}", plan.warnings.len())}</summary>
                <ul>{plan.warnings.iter().map(|e| view! { <li>{e.clone()}</li> }).collect_view()}</ul>
            </details>
        }
    });
    let edits = plan
        .edits
        .iter()
        .map(|e| {
            let replace = match e {
                StudioEdit::Replace { segments } => {
                    let rows = segments
                        .iter()
                        .map(|seg| {
                            let field =
                                |k: &str| seg.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
                            let key = field("key");
                            let meta = format!(
                                " · {}{}",
                                field("mood"),
                                if key.is_empty() { String::new() } else { format!(" · {key}") }
                            );
                            view! {
                                <li>
                                    <b>{field("id")}</b>
                                    {meta}
                                    <q>{field("text")}</q>
                                </li>
                            }
                        })
                        .collect_view();
                    Some(view! {
                        " "
                        <button type="button" class="link" on:click=move |_| show_all.update(|o| *o = !*o)>
                            {move || if show_all.get() { "masquer" } else { "lire" }}
                        </button>
                        <ol class="proposal-segments" style:display=move || if show_all.get() { "" } else { "none" }>
                            {rows}
                        </ol>
                    })
                }
                _ => None,
            };
            view! {
                <li>
                    {describe_edit(e)}
                    {segment_text(e).map(|t| view! { <q>{t}</q> })}
                    {replace}
                </li>
            }
        })
        .collect_view();
    let scenes = plan
        .scenes
        .iter()
        .map(|s| {
            let id = StoredValue::new(s.id.clone());
            let label = if s.created {
                format!("nouvelle scène « {} »", s.id)
            } else {
                format!("scène « {} » : +{} −{} lignes", s.id, s.added, s.removed)
            };
            let is_open = move || code.with(|c| id.with_value(|id| c.as_deref() == Some(id.as_str())));
            let source = s.code.clone();
            view! {
                <li>
                    {label}
                    " "
                    <button
                        type="button"
                        class="link"
                        on:click=move |_| {
                            let open = is_open();
                            code.set(if open { None } else { Some(id.get_value()) });
                        }
                    >
                        {move || if is_open() { "masquer" } else { "voir le code" }}
                    </button>
                    <pre class="code" style:display=move || if is_open() { "" } else { "none" }>
                        {source}
                    </pre>
                </li>
            }
        })
        .collect_view();
    let checked = format!("vérifié : capsule valide{}", if plan.scenes.is_empty() { "" } else { ", scènes compilées" });
    view! {
        <div class=if done { "proposal proposal-done" } else { "proposal" }>
            <div class="proposal-head">
                <Icon name=if done { "check" } else { "sparkle" } size=14 />
                <b>{if undone { "Annulé" } else if done { "Appliqué" } else { "Prêt à appliquer" }}</b>
                {(!done).then(|| view! { <span class="small muted">{checked}</span> })}
            </div>
            {dropped}
            {warnings}
            <ul>{edits}{scenes}</ul>
            {(!done)
                .then(|| {
                    view! {
                        <label class="proposal-option">
                            <input
                                type="checkbox"
                                prop:checked=move || update.get()
                                on:change=move |e| update.set(event_target_checked(&e))
                            />
                            "Puis mettre à jour la vidéo (voix, musique, brouillon 720p)"
                        </label>
                        <Button
                            variant="primary"
                            icon="check"
                            disabled=Signal::derive(move || busy.get())
                            on_click=validate
                        >
                            "Valider"
                        </Button>
                    }
                })}
            {undo_key
                .map(|key| {
                    let key = StoredValue::new(key);
                    view! {
                        <Button
                            small=true
                            variant="ghost"
                            icon="close"
                            disabled=Signal::derive(move || busy.get())
                            on_click=move |()| {
                                busy.set(true);
                                spawn_local(async move {
                                    if attempt(chat::undo_plan(&ctx.name(), index, &key.get_value())).await.is_some() {
                                        notify("modifications annulées", false);
                                    }
                                    if !busy.is_disposed() {
                                        busy.set(false);
                                    }
                                });
                            }
                        >
                            "Annuler ces modifications"
                        </Button>
                    }
                })}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpts_keep_the_end() {
        assert_eq!(error_excerpt("abc"), "abc");
        let long = format!("{}fin", "x".repeat(2000));
        let e = error_excerpt(&long);
        assert!(e.starts_with('…') && e.ends_with("fin") && e.encode_utf16().count() == 1501);
    }

    #[test]
    fn labels() {
        let u = Usage { prompt_tokens: 1000, completion_tokens: 50, cached_tokens: 800, cost: Some(0.001) };
        assert_eq!(usage_line(&u), "1050 jetons (dont 800 en cache) · 0.0010 $");
        assert_eq!(suggestions(Tab::Voix).len(), 1);
        let free = ModelInfo { id: "a".into(), name: "A".into(), context: 0, prompt: 0.0, completion: 0.0, created: 0 };
        assert_eq!(model_label(&free), "A · gratuit");
    }
}
