//! Step 1, Écrire (`WriteStep.tsx`): the narration as a list of segments. The text said by the
//! voice comes first; headline, chapter tag, mood and identifier are secondary.

use super::{NextStep, StepIntro};
use crate::api::file_url;
use crate::format::{now, seconds};
use crate::json::{segments, segments_mut, text};
use crate::moods::{mood_color, mood_label};
use crate::project::Ctx;
use crate::router::Tab;
use crate::ui::{Button, Icon, Menu, MenuItem};
use crate::visual::VisualEditor;
use chronophone_core::js::str_len;
use chronophone_core::status::Freshness;
use leptos::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::time::Duration;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

/// A segment id not used yet: `segment-<n>`.
fn unique_id(list: &[Value]) -> String {
    let ids: HashSet<String> = list.iter().map(|s| text(s.get("id"))).collect();
    let mut n = list.len() + 1;
    while ids.contains(&format!("segment-{n}")) {
        n += 1;
    }
    format!("segment-{n}")
}

/// A prompt about one segment, from its id.
type Prompt = fn(&str) -> String;

/// What the assistant can do for one segment.
const AI_ACTIONS: [(&str, Prompt); 6] = [
    ("Réécrire plus clairement", |id| {
        format!(
            "Réécris le texte du segment « {id} » pour qu'il soit plus clair et plus vivant à l'oral, sans changer le sens ni la longueur."
        )
    }),
    ("Raccourcir", |id| format!("Raccourcis le texte du segment « {id} » d'environ un tiers en gardant l'essentiel.")),
    ("Préparer pour la voix", |id| {
        format!(
            "Dans le segment « {id} », écris en toutes lettres les nombres, dates et sigles, et reformule ce qui se lit mal à voix haute."
        )
    }),
    ("Proposer titre et chapitre", |id| {
        format!("Propose un titre à l'écran (key) et un repère de chapitre (label) pour le segment « {id} ».")
    }),
    ("Choisir un plan sans code", |id| {
        format!(
            "Propose pour le segment « {id} » le plan tout prêt (visual) qui l'illustre le mieux : titre, citation, chiffre, liste, graphique, frise, ou image / vidéo si un fichier de media/ convient. Pas de scène 3D."
        )
    }),
    ("Écrire la scène 3D", |id| {
        format!(
            "Écris la scène 3D du segment « {id} » : le fichier scenes/{id}.rs complet. L'image illustre le texte, le sujet reste à droite quand un titre est affiché en haut à gauche, et la caméra bouge."
        )
    }),
];

/// The voice duration of each segment of the draft: measured when its clip is up to date with
/// its text, else estimated from the text.
fn durations(ctx: Ctx) -> Vec<f64> {
    ctx.draft.with(|c| {
        ctx.d(|d| {
            let speed = d.resolved.timing.reading_speed;
            segments(c)
                .iter()
                .map(|s| {
                    let id = text(s.get("id"));
                    let t = text(s.get("text"));
                    let st = d.status.segments.iter().find(|x| x.id == id);
                    let saved = d.resolved.segments.iter().find(|x| x.id == id).map(|x| x.text.as_str());
                    match st {
                        Some(st) if st.voice == Freshness::Fresh && saved == Some(t.as_str()) => st.dur,
                        _ => str_len(&t) as f64 / speed,
                    }
                })
                .collect()
        })
    })
}

fn scroll_to(i: usize) {
    if let Some(el) =
        web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&format!("seg-{i}")))
    {
        let opts = web_sys::ScrollIntoViewOptions::new();
        opts.set_behavior(web_sys::ScrollBehavior::Smooth);
        opts.set_block(web_sys::ScrollLogicalPosition::Center);
        el.scroll_into_view_with_scroll_into_view_options(&opts);
    }
}

/// The narration editor.
#[component]
pub fn WriteStep(ctx: Ctx) -> impl IntoView {
    let subject = RwSignal::new(String::new());
    let count = Memo::new(move |_| ctx.draft.with(|d| segments(d).len()));
    let durations = Memo::new(move |_| durations(ctx));
    let global_issues = Memo::new(move |_| {
        ctx.issues.with(|list| {
            list.iter()
                .filter(|x| {
                    let rest = x.path.strip_prefix("segments.");
                    !rest.is_some_and(|r| {
                        r.split_once('.').is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                    })
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let write = move |e: leptos::ev::SubmitEvent| {
        e.prevent_default();
        let s = subject.get_untracked().trim().to_owned();
        if s.is_empty() {
            return;
        }
        ctx.ask(
            format!("Écris la narration complète d'une capsule sur ce sujet : {s}\nUtilise une seule opération replace avec tous les segments, puis des set pour le titre (title), le surtitre (kicker) et la phrase finale (closingLine). Pas de scène pour l'instant."),
            Some(format!("Écrire la narration : {s}")),
            None,
        );
        subject.set(String::new());
    };
    let lead = view! {
        "Un segment par idée : le " <b>"texte"</b> " est exactement ce que dira la voix, le " <b>"titre"</b>
        " s'affiche à l'écran, l'" <b>"ambiance"</b> " guide la musique. Tout s'enregistre automatiquement."
    }
    .into_any();

    view! {
        <div class="write">
            <StepIntro title="Écrire la narration" lead=lead>
                <form class="ai-subject" on:submit=write>
                    <Icon name="sparkle" />
                    <input
                        placeholder="Sujet de la capsule, ex. « la tour de Babel » : l'assistant écrit une première version"
                        prop:value=move || subject.get()
                        on:input=move |e| subject.set(event_target_value(&e))
                    />
                    <Button submit=true variant="accent-soft" disabled=Signal::derive(move || subject.with(|s| s.trim().is_empty()))>
                        "Écrire"
                    </Button>
                    <Button
                        variant="ghost"
                        on_click=move |()| {
                            ctx.ask(
                                "Relis toute la narration : clarté à l’oral, rythme, enchaînements, longueur des segments, cohérence entre l’accroche et la fin. Donne tes remarques principales puis propose les modifications."
                                    .to_owned(),
                                Some("Relire toute la narration".to_owned()),
                                None,
                            );
                        }
                    >
                        "Relire tout"
                    </Button>
                </form>
            </StepIntro>

            <div class="timeline-bar" aria-label="Durée de chaque segment">
                {move || {
                    let d = durations.get();
                    ctx.draft
                        .with(|c| {
                            segments(c)
                                .iter()
                                .enumerate()
                                .map(|(i, s)| (i, text(s.get("id")), text(s.get("mood")), d.get(i).copied().unwrap_or(0.0)))
                                .collect::<Vec<_>>()
                        })
                        .into_iter()
                        .map(|(i, id, mood, dur)| {
                            let mood = if mood.is_empty() { "calm".to_owned() } else { mood };
                            view! {
                                <button
                                    type="button"
                                    style=format!("flex-grow: {}; --mood: {}", crate::json::js_number(dur + 2.0), mood_color(&mood))
                                    title=format!("{id} · {}", seconds(dur))
                                    on:click=move |_| scroll_to(i)
                                >
                                    <span>{id.clone()}</span>
                                </button>
                            }
                        })
                        .collect_view()
                }}
            </div>
            <p class="small muted">
                {move || {
                    format!(
                        "Voix ≈ {} · vidéo ≈ {} avec les respirations et le générique",
                        seconds(durations.with(|d| d.iter().sum())),
                        seconds(ctx.d(|d| d.timeline.duration)),
                    )
                }}
            </p>

            <For each=move || global_issues.get() key=|x| x.path.clone() let:x>
                <div class="banner banner-error">
                    <Icon name="alert" />
                    {format!(" {} : {}", if x.path.is_empty() { "capsule" } else { &x.path }, x.message)}
                </div>
            </For>

            <div class="segments">
                <For each=move || 0..count.get() key=|i| *i let:i>
                    <SegmentCard ctx=ctx index=i count=count durations=durations />
                </For>
            </div>
            <NextStep ctx=ctx to=Tab::Voix label="Étape suivante : les voix" />
        </div>
    }
}

#[component]
fn SegmentCard(ctx: Ctx, index: usize, count: Memo<usize>, durations: Memo<Vec<f64>>) -> impl IntoView {
    let i = index;
    let field =
        move |name: &'static str| move || ctx.draft.with(|c| text(segments(c).get(i).and_then(|s| s.get(name))));
    let id = Memo::new(move |_| field("id")());
    let mood = Memo::new(move |_| {
        let m = field("mood")();
        if m.is_empty() { "calm".to_owned() } else { m }
    });
    let body = Memo::new(move |_| field("text")());
    let issue = move |name: &'static str| {
        move || {
            ctx.issues
                .with(|list| list.iter().find(|x| x.path == format!("segments.{i}.{name}")).map(|x| x.message.clone()))
        }
    };
    let set_field = move |name: &'static str, value: String| {
        ctx.set_draft(move |c| {
            if let Some(Value::Object(s)) = segments_mut(c).get_mut(i) {
                s.insert(name.to_owned(), Value::String(value));
            }
        });
    };
    let status = Memo::new(move |_| ctx.d(|d| d.status.segments.iter().find(|s| s.id == id.get()).cloned()));
    let changed = Memo::new(move |_| {
        ctx.d(|d| d.resolved.segments.iter().find(|s| s.id == id.get()).is_some_and(|s| s.text != body.get()))
    });
    let at = Memo::new(move |_| ctx.d(|d| d.timeline.segments.iter().find(|s| s.spec.id == id.get()).map(|s| s.t0)));
    let has_visual = Memo::new(move |_| {
        ctx.draft.with(|c| segments(c).get(i).and_then(|s| s.get("visual")).is_some_and(|v| !v.is_null()))
    });
    let voice = Memo::new(move |_| match status.get() {
        None => "nouveau",
        Some(st) if changed.get() || st.voice == Freshness::Stale => "à refaire",
        Some(st) if st.voice == Freshness::Fresh => "prête",
        Some(_) => "à générer",
    });

    let move_by = move |by: isize| {
        ctx.set_draft(move |c| {
            let list = segments_mut(c);
            let j = i as isize + by;
            if j >= 0 && (j as usize) < list.len() {
                list.swap(i, j as usize);
            }
        });
    };
    let insert = move |at: usize| {
        ctx.set_draft(move |c| {
            let list = segments_mut(c);
            let mut seg = Map::new();
            seg.insert("id".into(), Value::String(unique_id(list)));
            seg.insert("mood".into(), json!("calm"));
            seg.insert("text".into(), json!(""));
            list.insert(at.min(list.len()), Value::Object(seg));
        });
        set_timeout(
            move || {
                let area = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id(&format!("seg-{at}")))
                    .and_then(|el| el.query_selector("textarea").ok().flatten())
                    .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok());
                if let Some(a) = area {
                    let _ = a.focus();
                }
            },
            Duration::from_millis(30),
        );
    };
    let remove = move || {
        let (sid, t) = (id.get_untracked(), body.get_untracked());
        if !t.trim().is_empty() {
            let ok = web_sys::window()
                .and_then(|w| w.confirm_with_message(&format!("Supprimer le segment « {sid} » ?")).ok())
                .unwrap_or(false);
            if !ok {
                return;
            }
        }
        ctx.set_draft(move |c| {
            let list = segments_mut(c);
            if i < list.len() {
                list.remove(i);
            }
        });
    };
    let ai_items = Signal::derive(move || {
        let sid = id.get();
        AI_ACTIONS
            .iter()
            .map(|(label, prompt)| {
                let (p, display, seg) = (prompt(&sid), format!("{label} · {sid}"), sid.clone());
                MenuItem::new(*label, move || ctx.ask(p.clone(), Some(display.clone()), Some(seg.clone())))
            })
            .collect::<Vec<_>>()
    });
    let more_items = Signal::derive(move || {
        let n = count.get();
        let mut items = vec![
            MenuItem::new("Monter", move || move_by(-1)).icon("up").disabled(i == 0),
            MenuItem::new("Descendre", move || move_by(1)).icon("down").disabled(i + 1 == n),
            MenuItem::new("Insérer un segment après", move || insert(i + 1)).icon("plus"),
        ];
        if let Some(t0) = at.get() {
            items.push(MenuItem::new("Voir dans l’aperçu", move || ctx.seek(t0)).icon("play"));
        }
        items.push(MenuItem::new("Supprimer", remove).icon("trash").danger());
        items
    });

    view! {
        <div>
            <article id=format!("seg-{i}") class="segment" style=move || format!("--mood: {}", mood_color(&mood.get()))>
                <header class="segment-head">
                    <span class="segment-num">{i + 1}</span>
                    <input
                        class=move || if issue("id")().is_some() { "segment-id mono invalid" } else { "segment-id mono" }
                        prop:value=move || id.get()
                        aria-label="Identifiant (nom du fichier de scène)"
                        title=move || issue("id")().unwrap_or_else(|| "Identifiant : nomme aussi le fichier de la scène, scenes/<id>.rs".to_owned())
                        on:input=move |e| set_field("id", event_target_value(&e))
                    />
                    <label class="mood-select" title="Ambiance : guide la musique">
                        <i />
                        <select on:change=move |e| set_field("mood", event_target_value(&e))>
                            {move || {
                                ctx.d(|d| d.moods.clone())
                                    .into_iter()
                                    .map(|m| {
                                        let label = mood_label(&m).map_or_else(|| m.clone(), str::to_owned);
                                        let value = m.clone();
                                        view! {
                                            <option value=value prop:selected=move || mood.get() == m>
                                                {label}
                                            </option>
                                        }
                                    })
                                    .collect_view()
                            }}
                        </select>
                    </label>
                    <Show when=move || status.with(|st| st.as_ref().is_some_and(|st| !st.scene)) && !has_visual.get()>
                        <span class="tag tag-warn" title=move || format!("Pas de fichier scenes/{}.rs : image par défaut", id.get())>
                            "sans scène"
                        </span>
                    </Show>
                    <div class="grow" />
                    <Menu label="Assistant" icon="sparkle" variant="accent-soft" items=ai_items />
                    <Menu title="Plus d’actions" items=more_items />
                </header>
                <textarea
                    class=move || if issue("text")().is_some() { "segment-text invalid" } else { "segment-text" }
                    rows=move || (str_len(&body.get()).div_ceil(90)).max(2)
                    placeholder="Ce que dit la voix. Phrases courtes, nombres en toutes lettres."
                    prop:value=move || body.get()
                    on:input=move |e| set_field("text", event_target_value(&e))
                ></textarea>
                {move || issue("text")().map(|m| view! { <p class="field-msg">{m}</p> })}
                <div class="segment-meta">
                    <label>
                        <span>"Titre à l’écran"</span>
                        <input
                            prop:value=field("key")
                            placeholder="facultatif · <small> pour une 2e ligne"
                            on:input=move |e| set_field("key", event_target_value(&e))
                        />
                    </label>
                    <label>
                        <span>"Chapitre"</span>
                        <input
                            prop:value=field("label")
                            placeholder="facultatif · ex. 1786 · Russie"
                            on:input=move |e| set_field("label", event_target_value(&e))
                        />
                    </label>
                </div>
                <VisualEditor ctx=ctx index=i />
                <footer class="segment-foot">
                    <span class=move || {
                        format!(
                            "voice-state voice-{}",
                            match voice.get() {
                                "prête" => "ok",
                                "à refaire" => "stale",
                                _ => "none",
                            },
                        )
                    }>
                        <Icon name="mic" size=13 />
                        {move || format!(" voix {}", voice.get())}
                    </span>
                    <span class="muted">
                        {move || {
                            format!(
                                "{} caractères · {}",
                                str_len(&body.get()),
                                seconds(durations.with(|d| d.get(i).copied().unwrap_or(0.0))),
                            )
                        }}
                    </span>
                    {move || issue("id")().map(|m| view! { <span class="field-msg">"identifiant : " {m}</span> })}
                    <div class="grow" />
                    {move || {
                        let show = status.with(|st| st.as_ref().is_some_and(|st| st.voice != Freshness::Missing)) && !changed.get();
                        show.then(|| view! { <VoicePlayer project=ctx.name() id=id.get() /> })
                    }}
                </footer>
            </article>
            <button type="button" class="insert-here" on:click=move |_| insert(i + 1) title="Insérer un segment ici">
                <Icon name="plus" size=14 />
            </button>
        </div>
    }
}

/// Plays a segment's voice clip.
#[component]
pub fn VoicePlayer(project: String, id: String) -> impl IntoView {
    let playing = RwSignal::new(false);
    let audio = web_sys::HtmlAudioElement::new().ok();
    if let Some(a) = &audio {
        let stop = Closure::<dyn Fn()>::new(move || {
            let _ = playing.try_set(false);
        });
        a.set_onended(Some(stop.as_ref().unchecked_ref()));
        a.set_onpause(Some(stop.as_ref().unchecked_ref()));
        stop.forget();
    }
    let audio = StoredValue::new_local(audio);
    on_cleanup(move || {
        if let Some(a) = audio.try_get_value().flatten() {
            let _ = a.pause();
        }
    });
    let click = move |()| {
        let Some(a) = audio.get_value() else { return };
        if playing.get_untracked() {
            let _ = a.pause();
            return;
        }
        a.set_src(&file_url(&project, &format!("voice/{id}.wav"), Some(now())));
        if let Ok(p) = a.play() {
            leptos::task::spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                    let _ = playing.try_set(true);
                }
            });
        }
    };
    view! {
        <Button
            small=true
            variant="ghost"
            icon=Signal::derive(move || Some(if playing.get() { "pause" } else { "volume" }))
            on_click=click
        >
            "Écouter"
        </Button>
    }
}
