//! Shell: the project list on the left, the open project in the middle, jobs at the bottom
//! (`App.tsx`).

use crate::api;
use crate::format::ago;
use crate::jobs::Jobs;
use crate::project::ProjectView;
use crate::router::{Tab, href, route};
use crate::store::live;
use crate::toast::{Toasts, attempt, notify};
use crate::ui::{Button, Empty, Field, Icon};
use chronophone_core::status::ProjectSummary;
use chronophone_protocol::DoctorReport;
use leptos::prelude::*;
use leptos::task::spawn_local;
use unicode_normalization::UnicodeNormalization as _;

/// The folder name proposed for a title: accents dropped, lowercase, runs of other characters
/// as `-`, 40 characters at most.
pub fn project_slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        let c = c.to_lowercase().next().unwrap_or(c);
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}

/// The whole page.
#[component]
pub fn App() -> impl IntoView {
    let projects = RwSignal::new(None::<Vec<ProjectSummary>>);
    let doctor = RwSignal::new(None::<DoctorReport>);
    let l = live();
    // the list follows every change of a project's files
    let total = Memo::new(move |_| l.versions.with(|v| v.values().sum::<u32>()));
    Effect::new(move |_| {
        // read, not only tracked: a memo never read has no sources and never changes
        total.get();
        spawn_local(async move {
            if let Some(p) = attempt(api::projects()).await {
                projects.set(Some(p));
            }
        });
    });
    spawn_local(async move {
        if let Some(d) = attempt(api::doctor(false)).await {
            doctor.set(Some(d));
        }
    });
    let r = route();
    // the open project, apart from its step: a project view lives while its project is open
    let open = Memo::new(move |_| r.with(|r| r.project.clone()));

    view! {
        <div class="app">
            <aside class="sidebar">
                <a class="brand" href="#/">
                    <span class="brand-mark">
                        <Icon name="play" size=14 />
                    </span>
                    "Chronophone"
                </a>
                <nav class="projects">
                    <div class="nav-title">"Projets"</div>
                    {move || {
                        let current = r.get();
                        projects
                            .get()
                            .unwrap_or_default()
                            .into_iter()
                            .map(|p| {
                                let active = current.project.as_deref() == Some(p.name.as_str());
                                let tab = if active { current.tab } else { Tab::Ecrire };
                                view! {
                                    <a
                                        href=href(&p.name, tab)
                                        class=if active { "project-link active" } else { "project-link" }
                                        title=p.error.clone().unwrap_or_else(|| p.root.clone())
                                    >
                                        <span class="project-title">{p.title.clone()}</span>
                                        <span class="project-meta">
                                            {if p.error.is_some() {
                                                view! { <span class="warn">"capsule invalide"</span> }.into_any()
                                            } else {
                                                format!("{} segments · {}", p.segments, ago(p.mtime)).into_any()
                                            }}
                                        </span>
                                    </a>
                                }
                            })
                            .collect_view()
                    }}
                </nav>
                <NewProject />
                <footer class="sidebar-foot">
                    <span class=move || if l.connected.get() { "dot dot-ok" } else { "dot dot-off" } />
                    {move || if l.connected.get() { "connecté" } else { "serveur injoignable" }}
                    {move || {
                        doctor
                            .get()
                            .and_then(|d| d.gpu)
                            .map(|gpu| {
                                view! {
                                    <span class="gpu" title=gpu.renderer>
                                        <Icon name="cpu" size=12 />
                                        {if gpu.hardware { " GPU" } else { " CPU (lent)" }}
                                    </span>
                                }
                            })
                    }}
                </footer>
            </aside>
            <main class="main">
                {move || match open.get() {
                    Some(name) => view! { <ProjectView name=name /> }.into_any(),
                    None => view! { <Home projects=projects doctor=doctor /> }.into_any(),
                }}
            </main>
            <Jobs />
            <Toasts />
        </div>
    }
}

#[component]
fn NewProject() -> impl IntoView {
    let open = RwSignal::new(false);
    let title = RwSignal::new(String::new());
    let vertical = RwSignal::new(false);
    let name = Memo::new(move |_| title.with(|t| project_slug(t)));
    let submit = move |e: leptos::ev::SubmitEvent| {
        e.prevent_default();
        let n = name.get_untracked();
        if n.is_empty() {
            return;
        }
        let t = title.get_untracked().trim().to_owned();
        let v = vertical.get_untracked();
        spawn_local(async move {
            let Some(created) = attempt(api::create_project(&n, &t, v)).await else { return };
            notify(format!("projet « {t} » créé"), false);
            open.set(false);
            title.set(String::new());
            vertical.set(false);
            crate::router::open(Some(&created.name), Tab::Ecrire);
        });
    };
    view! {
        <Show
            when=move || open.get()
            fallback=move || {
                view! {
                    <Button icon="plus" variant="ghost" class="new-project" on_click=move |()| open.set(true)>
                        "Nouveau projet"
                    </Button>
                }
            }
        >
            <form class="new-project-form" on:submit=submit>
                <Field
                    label="Titre"
                    hint=Signal::derive(move || {
                        let n = name.get();
                        Some(if n.is_empty() { "ex. « La tour de Babel »".to_owned() } else { format!("dossier : projects/{n}") })
                    })
                >
                    <input
                        autofocus
                        prop:value=move || title.get()
                        on:input=move |e| title.set(event_target_value(&e))
                        on:keydown=move |e| {
                            if e.key() == "Escape" {
                                open.set(false);
                            }
                        }
                    />
                </Field>
                <Field
                    label="Format"
                    hint=Signal::derive(move || {
                        Some(
                            if vertical.get() { "1080×1920, pour Shorts, Reels, TikTok" } else { "1920×1080, capsule classique" }
                                .to_owned(),
                        )
                    })
                >
                    <select
                        prop:value=move || if vertical.get() { "vertical" } else { "horizontal" }
                        on:change=move |e| vertical.set(event_target_value(&e) == "vertical")
                    >
                        <option value="horizontal">"Horizontal (16:9)"</option>
                        <option value="vertical">"Vertical court (9:16)"</option>
                    </select>
                </Field>
                <div class="row">
                    <Button submit=true variant="primary" small=true disabled=Signal::derive(move || name.with(String::is_empty))>
                        "Créer"
                    </Button>
                    <Button small=true variant="ghost" on_click=move |()| open.set(false)>
                        "Annuler"
                    </Button>
                </div>
            </form>
        </Show>
    }
}

#[component]
fn Home(projects: RwSignal<Option<Vec<ProjectSummary>>>, doctor: RwSignal<Option<DoctorReport>>) -> impl IntoView {
    let checking = RwSignal::new(false);
    let refresh = move |()| {
        checking.set(true);
        spawn_local(async move {
            if let Some(d) = attempt(api::doctor(true)).await {
                doctor.set(Some(d));
            }
            checking.set(false);
        });
    };
    view! {
        <div class="home">
            <header class="page-head">
                <h1>"Capsules"</h1>
                <p class="muted">"Écrire la narration, générer voix et musique, vérifier le cadrage, rendre la vidéo."</p>
            </header>
            <Show when=move || projects.with(|p| p.as_ref().is_some_and(Vec::is_empty))>
                <Empty icon="folder" title="Aucun projet">
                    <p>"Créez-en un avec « Nouveau projet » dans la colonne de gauche."</p>
                </Empty>
            </Show>
            <div class="cards">
                {move || {
                    projects
                        .get()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| {
                            view! {
                                <a class="card project-card" href=href(&p.name, Tab::Ecrire)>
                                    <h3>{p.title.clone()}</h3>
                                    <p class="muted">
                                        {match &p.error {
                                            Some(e) => {
                                                view! { <span class="warn">{e.split('\n').next().unwrap_or_default().to_owned()}</span> }
                                                    .into_any()
                                            }
                                            None => format!("{} segments", p.segments).into_any(),
                                        }}
                                    </p>
                                    <p class="small muted">"modifié " {ago(p.mtime)}</p>
                                </a>
                            }
                        })
                        .collect_view()
                }}
            </div>
            <section class="panel doctor">
                <div class="panel-head">
                    <h2>"Machine"</h2>
                    <Button small=true icon="refresh" variant="ghost" disabled=checking on_click=refresh>
                        {move || if checking.get() { "Diagnostic…" } else { "Refaire le diagnostic" }}
                    </Button>
                </div>
                {move || match doctor.get() {
                    Some(d) => {
                        view! {
                            <ul class="checks">
                                <li class="muted small">{d.cpu_threads} " threads CPU"</li>
                                {d
                                    .checks
                                    .into_iter()
                                    .map(|c| {
                                        let (cls, icon) = if c.ok {
                                            ("ok", "check")
                                        } else if c.blocking {
                                            ("bad", "close")
                                        } else {
                                            ("warn", "alert")
                                        };
                                        view! {
                                            <li class=cls>
                                                <Icon name=icon size=14 />
                                                <b>{c.label}</b>
                                                <span class="muted small">{c.detail}</span>
                                            </li>
                                        }
                                    })
                                    .collect_view()}
                            </ul>
                        }
                            .into_any()
                    }
                    None => view! { <p class="muted">"Diagnostic en cours (GPU, ffmpeg, compilateur Rust)…"</p> }.into_any(),
                }}
                <Show when=move || doctor.with(|d| d.as_ref().and_then(|d| d.gpu.as_ref()).is_some_and(|g| !g.hardware))>
                    <p class="note">
                        "Rendu sur rasteriseur logiciel : nettement plus lent. Voir docs/performance.md pour activer le GPU sous Arch Linux."
                    </p>
                </Show>
            </section>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::project_slug;

    #[test]
    fn slugs_like_the_typescript_ui() {
        assert_eq!(project_slug("La tour de Babel"), "la-tour-de-babel");
        assert_eq!(project_slug("  Été : l'œuvre — n°2 ?"), "ete-l-uvre-n-2");
        assert_eq!(project_slug("¿¡!"), "");
        assert_eq!(project_slug(&"a".repeat(50)), "a".repeat(40));
        assert_eq!(project_slug(&format!("{} y", "x".repeat(39))), format!("{}-", "x".repeat(39)));
    }
}
