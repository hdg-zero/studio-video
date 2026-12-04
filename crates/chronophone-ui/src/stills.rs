//! Contact sheet (`Stills.tsx`): one frame per segment, to check framing before spending time
//! on a render.

use crate::api::{file_url, relative_to};
use crate::format::ago;
use crate::project::Ctx;
use crate::ui::{Empty, Status};
use chronophone_core::status::Freshness;
use leptos::prelude::*;

/// The contact sheet, its tiles open the preview at their time.
#[component]
pub fn Stills(ctx: Ctx) -> impl IntoView {
    let stills = Memo::new(move |_| ctx.d(|d| d.status.stills.clone()));
    view! {
        <div class="stills">
            <div class="toolbar">
                <h3>"Planche contact"</h3>
                <Status state=Signal::derive(move || stills.with(|s| s.state)) />
                {move || {
                    stills.with(|s| s.mtime).map(|m| {
                        view! { <span class="small muted">{format!("faite {} · cliquer une image ouvre l’aperçu à cet instant", ago(m))}</span> }
                    })
                }}
            </div>
            {move || {
                let s = stills.get();
                match s.mtime {
                    None => view! {
                        <Empty icon="image" title="Pas encore de planche contact">
                            <p>
                                "Une image au milieu de chaque segment, en pleine résolution : le moyen le plus rapide de vérifier le cadrage."
                            </p>
                        </Empty>
                    }
                    .into_any(),
                    Some(mtime) => {
                        let (src, tiles) = ctx.d(|d| {
                            let src = file_url(&ctx.name(), &relative_to(&d.status.root, &s.file), Some(mtime));
                            let tiles: Vec<(String, f64)> = d
                                .timeline
                                .segments
                                .iter()
                                .map(|seg| (seg.spec.id.clone(), seg.voice.map_or(f64::midpoint(seg.t0, seg.t1), |v| v + seg.dur / 2.0)))
                                .collect();
                            (src, tiles)
                        });
                        let rows = tiles.len().div_ceil(2);
                        view! {
                            <div class="sheet">
                                <img src=src alt="Planche contact" />
                                {(s.state == Freshness::Fresh).then(|| {
                                    view! {
                                        <div class="sheet-grid" style=format!("grid-template-rows: repeat({rows}, 1fr)")>
                                            {tiles
                                                .into_iter()
                                                .map(|(id, t)| {
                                                    view! {
                                                        <button type="button" class="sheet-tile" title="Ouvrir l’aperçu à cet instant" on:click=move |_| ctx.seek(t)>
                                                            <span>{id}</span>
                                                        </button>
                                                    }
                                                })
                                                .collect_view()}
                                        </div>
                                    }
                                })}
                            </div>
                        }
                        .into_any()
                    }
                }
            }}
        </div>
    }
}
