//! The assistant drawer (`Assistant.tsx`). The conversation itself comes with its server side
//! in phase P9; until then the drawer opens where the TypeScript UI opens it, and says why it
//! cannot answer: `studio ui` reports the assistant unavailable.

use crate::api;
use crate::ui::{Button, Icon};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::sync::OnceLock;
use studio_protocol::AiStatus;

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

/// The drawer.
#[component]
pub fn Assistant(on_close: Callback<()>) -> impl IntoView {
    let status = RwSignal::new(None::<AiStatus>);
    spawn_local(async move {
        let s =
            api::ai_status().await.unwrap_or(AiStatus { available: false, default_model: None, search: Vec::new() });
        if !status.is_disposed() {
            status.set(Some(s));
        }
    });
    view! {
        <aside class="assistant" aria-label="Assistant">
            <header class="assistant-head">
                <Icon name="sparkle" />
                <b>"Assistant"</b>
                <div class="grow" />
                <Button small=true variant="ghost" icon="close" title="Fermer" on_click=on_close />
            </header>
            {move || match status.get() {
                Some(s) if !s.available => {
                    view! {
                        <div class="assistant-empty">
                            <Icon name="key" size=26 />
                            <h3>"Clé OpenRouter manquante"</h3>
                            <p>
                                "L’assistant utilise OpenRouter, comme la voix. Arrêtez l’interface (Ctrl+C) puis relancez-la depuis un terminal avec votre clé :"
                            </p>
                            <pre>"OPENROUTER_API_KEY=sk-or-… studio-rs ui"</pre>
                            <p class="small muted">
                                "La clé reste dans l’environnement : elle n’est jamais écrite dans un fichier ni envoyée au navigateur."
                            </p>
                        </div>
                    }
                        .into_any()
                }
                Some(_) => {
                    view! {
                        <div class="assistant-empty">
                            <Icon name="sparkle" size=26 />
                            <h3>"Conversation à venir"</h3>
                            <p>"Le serveur peut répondre, mais cette interface n’a pas encore la conversation de l’assistant (phase P9)."</p>
                        </div>
                    }
                        .into_any()
                }
                None => ().into_any(),
            }}
        </aside>
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn excerpts_keep_the_end() {
        assert_eq!(super::error_excerpt("abc"), "abc");
        let long = format!("{}fin", "x".repeat(2000));
        let e = super::error_excerpt(&long);
        assert!(e.starts_with('…') && e.ends_with("fin") && e.encode_utf16().count() == 1501);
    }
}
