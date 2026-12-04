//! Rendered videos (`out/*.mp4`) with a player, and the render launcher with its options
//! (`Renders.tsx`).

use crate::api::{file_url, relative_to};
use crate::format::{ago, bytes};
use crate::moods::mood_color;
use crate::project::Ctx;
use crate::ui::{Button, Empty, Field};
use chronophone_protocol::{ActionKind, ActionOptions};
use leptos::prelude::*;

/// The renders and the render form.
#[component]
pub fn Renders(ctx: Ctx) -> impl IntoView {
    let selected = RwSignal::new(None::<String>);
    let shown = Memo::new(move |_| {
        let sel = selected.get();
        ctx.d(|d| {
            let s = &d.status;
            let by = |n: &str| s.renders.iter().find(|r| r.name == n);
            sel.as_deref()
                .and_then(by)
                .or_else(|| by(&s.outputs.final_))
                .or_else(|| by(&s.outputs.draft))
                .or(s.renders.first())
                .cloned()
        })
    });
    let portrait = Memo::new(move |_| ctx.d(|d| d.resolved.format.height > d.resolved.format.width));
    view! {
        <div class="renders">
            <div class="renders-main">
                {move || match shown.get() {
                    Some(r) => {
                        let src = ctx.d(|d| file_url(&ctx.name(), &relative_to(&d.status.root, &r.file), Some(r.mtime)));
                        view! {
                            <video class=if portrait.get() { "player portrait" } else { "player" } controls preload="metadata" src=src></video>
                            <div class="small muted">
                                {format!("{} · {} · {}", r.file, bytes(r.size as f64), ago(r.mtime))}
                                {r.stale.then(|| view! { <span class="warn">" · plus ancien que les dernières modifications"</span> })}
                            </div>
                        }
                            .into_any()
                    }
                    None => view! {
                        <Empty icon="film" title="Aucun rendu">
                            <p>"Lancez un brouillon 720p pour juger du rythme, puis le rendu final."</p>
                        </Empty>
                    }
                    .into_any(),
                }}
                <ul class="render-list">
                    {move || {
                        let current = shown.get().map(|r| r.name);
                        ctx.d(|d| d.status.renders.clone())
                            .into_iter()
                            .map(|r| {
                                let name = r.name.clone();
                                let active = current.as_deref() == Some(r.name.as_str());
                                view! {
                                    <li>
                                        <button
                                            type="button"
                                            class=if active { "render-item active" } else { "render-item" }
                                            on:click=move |_| selected.set(Some(name.clone()))
                                        >
                                            <b>{r.name.clone()}</b>
                                            <span class="small muted">
                                                {format!("{}{} · {}", if r.draft { "brouillon · " } else { "" }, bytes(r.size as f64), ago(r.mtime))}
                                            </span>
                                            {r.stale.then(|| view! { <span class="status status-stale"><i />"périmé"</span> })}
                                        </button>
                                    </li>
                                }
                            })
                            .collect_view()
                    }}
                </ul>
            </div>
            <RenderForm ctx=ctx />
        </div>
    }
}

#[component]
fn RenderForm(ctx: Ctx) -> impl IntoView {
    let only = RwSignal::new(Vec::<String>::new());
    let gpu = RwSignal::new("auto".to_owned());
    let workers = RwSignal::new(String::new());
    let options = move |draft: bool| ActionOptions {
        draft: Some(draft),
        gpu: Some(gpu.get_untracked()),
        only: Some(only.get_untracked()).filter(|o| !o.is_empty()),
        workers: workers.with_untracked(|w| w.trim().parse::<f64>().ok()).filter(|w| *w != 0.0).map(|w| w as u32),
        ..ActionOptions::default()
    };
    let toggle = move |id: String| {
        only.update(|o| {
            if let Some(i) = o.iter().position(|x| *x == id) {
                o.remove(i);
            } else {
                o.push(id);
            }
        });
    };
    view! {
        <details class="panel render-form">
            <summary>
                <b>"Rendu partiel et options"</b>
                <span class="small muted">"quelques segments seulement, GPU ou CPU, nombre de workers"</span>
            </summary>
            <Field
                label="Segments"
                hint=Signal::derive(move || {
                    Some(
                        if only.with(Vec::is_empty) { "tous (cliquer pour n’en rendre que certains)" } else { "le son suit si la sélection est contiguë" }
                            .to_owned(),
                    )
                })
            >
                <div class="chips">
                    {move || {
                        ctx.d(|d| {
                            d.timeline
                                .segments
                                .iter()
                                .map(|s| {
                                    let id = s.spec.id.clone();
                                    let mood = if id == chronophone_core::capsule::CREDITS_ID { "credits".to_owned() } else { s.spec.mood.clone() };
                                    let (k, t) = (id.clone(), id.clone());
                                    view! {
                                        <button
                                            type="button"
                                            class=move || if only.with(|o| o.contains(&k)) { "chip chip-on" } else { "chip" }
                                            style=format!("--mood: {}", mood_color(&mood))
                                            on:click=move |_| toggle(t.clone())
                                        >
                                            {id}
                                        </button>
                                    }
                                })
                                .collect_view()
                        })
                    }}
                </div>
            </Field>
            <div class="row">
                <Field label="Rendu" hint="auto : GPU si disponible">
                    <select on:change=move |e| gpu.set(event_target_value(&e))>
                        <option value="auto" prop:selected=move || gpu.get() == "auto">"auto"</option>
                        <option value="gpu" prop:selected=move || gpu.get() == "gpu">"GPU obligatoire"</option>
                        <option value="cpu" prop:selected=move || gpu.get() == "cpu">"CPU (rasteriseur logiciel)"</option>
                    </select>
                </Field>
                <Field label="Workers en parallèle" hint="vide : moitié des threads">
                    <input type="number" min=1 max=32 prop:value=move || workers.get() on:input=move |e| workers.set(event_target_value(&e)) />
                </Field>
            </div>
            <p class="small muted">
                {move || {
                    ctx.d(|d| {
                        format!(
                            "Cache : {} morceaux ({}). Seuls les morceaux dont la scène, le texte ou les réglages ont changé sont rendus de nouveau ; un rendu arrêté reprend où il en était.",
                            d.status.cache.chunks,
                            bytes(d.status.cache.bytes as f64),
                        )
                    })
                }}
            </p>
            <div class="row">
                <Button icon="film" variant="accent-soft" on_click=move |()| ctx.run(vec![(ActionKind::Render, options(true))])>
                    "Brouillon avec ces options"
                </Button>
                <Button icon="film" on_click=move |()| ctx.run(vec![(ActionKind::Render, options(false))])>
                    "Final avec ces options"
                </Button>
            </div>
        </details>
    }
}
