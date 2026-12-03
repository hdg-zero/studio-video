//! Hash routes, `#/<project>/<step>`, so a reload or a shared link reopens the same view
//! (`router.ts`).

use crate::json::{decode, encode};
use leptos::prelude::*;
use std::sync::OnceLock;

/// The production steps in order, then the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Narration.
    Ecrire,
    /// Voices.
    Voix,
    /// Soundtrack.
    Musique,
    /// Preview and contact sheet.
    Verifier,
    /// Renders.
    Exporter,
    /// Every other field of the capsule.
    Reglages,
}

impl Tab {
    /// Every tab, in order.
    pub const ALL: [Self; 6] =
        [Self::Ecrire, Self::Voix, Self::Musique, Self::Verifier, Self::Exporter, Self::Reglages];

    /// The name in the URL.
    pub fn id(self) -> &'static str {
        match self {
            Self::Ecrire => "ecrire",
            Self::Voix => "voix",
            Self::Musique => "musique",
            Self::Verifier => "verifier",
            Self::Exporter => "exporter",
            Self::Reglages => "reglages",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == s)
    }
}

/// What the address shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// The open project.
    pub project: Option<String>,
    /// Its step.
    pub tab: Tab,
}

fn parse(hash: &str) -> Route {
    let rest = hash.strip_prefix('#').unwrap_or(hash);
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let mut parts = rest.split('/').map(decode);
    let project = parts.next().filter(|p| !p.is_empty());
    let tab = parts.next().and_then(|t| Tab::parse(&t)).unwrap_or(Tab::Ecrire);
    Route { project, tab }
}

fn hash() -> String {
    web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default()
}

/// The current route.
pub fn route() -> RwSignal<Route> {
    static ROUTE: OnceLock<RwSignal<Route>> = OnceLock::new();
    *ROUTE.get_or_init(|| crate::store::global(|| RwSignal::new(parse(&hash()))))
}

/// Follows the address bar.
pub fn listen() {
    let r = route();
    window_event_listener(leptos::ev::hashchange, move |_| r.set(parse(&hash())));
}

/// `#/<project>/<tab>`.
pub fn href(project: &str, tab: Tab) -> String {
    format!("#/{}/{}", encode(project), tab.id())
}

/// Opens a step of a project (the home page without one).
pub fn open(project: Option<&str>, tab: Tab) {
    let next = project.map_or_else(|| "#/".to_owned(), |p| href(p, tab));
    if let Some(w) = web_sys::window() {
        let _ = w.location().set_hash(&next);
    }
}

/// Opens another step of the current project.
pub fn open_tab(tab: Tab) {
    open(parse(&hash()).project.as_deref(), tab);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes() {
        assert_eq!(parse(""), Route { project: None, tab: Tab::Ecrire });
        assert_eq!(parse("#/"), Route { project: None, tab: Tab::Ecrire });
        assert_eq!(parse("#/la%20tour/voix"), Route { project: Some("la tour".into()), tab: Tab::Voix });
        assert_eq!(parse("#/demo/nope"), Route { project: Some("demo".into()), tab: Tab::Ecrire });
        assert_eq!(href("la tour", Tab::Reglages), "#/la%20tour/reglages");
    }
}
