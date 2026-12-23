//! Every other field of capsule.json as a form (`Settings.tsx`). Only the fields the user
//! touches are written, so a capsule keeps relying on the defaults it does not set.

use crate::api;
use crate::json::{get_path, js_number, number, set_path};
use crate::project::Ctx;
use crate::steps::StepIntro;
use crate::toast::attempt;
use crate::ui::{Button, Field, sync_value};
use chronophone_protocol::VoiceSearchResult;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};
use wasm_bindgen::JsCast as _;

/// How a field is edited.
#[derive(Clone)]
enum Kind {
    Text,
    TextArea,
    Number { step: Option<f64>, min: Option<f64>, max: Option<f64> },
    Range { step: f64, min: f64, max: f64 },
    Color,
    Bool,
    Select(Vec<(Value, String)>),
}

/// A field of the form.
#[derive(Clone)]
struct Def {
    path: &'static str,
    label: &'static str,
    hint: Option<&'static str>,
    kind: Kind,
    wide: bool,
}

const fn def(path: &'static str, label: &'static str, kind: Kind) -> Def {
    Def { path, label, hint: None, kind, wide: false }
}

impl Def {
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
}

fn num(step: Option<f64>, min: Option<f64>, max: Option<f64>) -> Kind {
    Kind::Number { step, min, max }
}

fn range(min: f64, max: f64, step: f64) -> Kind {
    Kind::Range { step, min, max }
}

const NOTES: [&str; 12] = ["do", "do♯", "ré", "ré♯", "mi", "fa", "fa♯", "sol", "sol♯", "la", "la♯", "si"];

/// "la4" for MIDI note 69.
fn note_name(midi: i64) -> String {
    format!("{}{}", NOTES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

/// A section of the form.
struct Section {
    title: &'static str,
    intro: Option<&'static str>,
    fields: Vec<Def>,
}

fn sections() -> Vec<Section> {
    vec![
        Section {
            title: "Textes",
            intro: None,
            fields: vec![
                def("title", "Titre", Kind::Text).hint("carton d’ouverture et nom du fichier"),
                def("kicker", "Surtitre", Kind::Text).hint("petite ligne au-dessus du titre"),
                def("language", "Langue", Kind::Text).hint("code BCP 47, ex. fr"),
                def("closingLine", "Phrase finale", Kind::TextArea).wide(),
                def("credits", "Générique", Kind::TextArea)
                    .hint("HTML ; <b>…</b> pour la ligne de titre. Doit citer la voix réellement utilisée.")
                    .wide(),
            ],
        },
        Section {
            title: "Voix",
            intro: Some("Changer de modèle ou de voix invalide tous les clips (ils seront régénérés)."),
            fields: vec![
                def("voice.model", "Modèle (OpenRouter)", Kind::Text).wide(),
                def("voice.voice", "Voix fixe", Kind::Text).hint("reference_id Fish Audio, nom de voix…").wide(),
                def("voice.credit", "Crédit", Kind::Text).wide(),
                def("voice.concurrency", "Requêtes en parallèle", num(None, Some(1.0), Some(16.0))),
            ],
        },
        Section {
            title: "Musique",
            intro: None,
            fields: vec![
                def("music.enabled", "Musique", Kind::Bool),
                def(
                    "music.root",
                    "Tonique",
                    Kind::Select((36..=72).map(|m| (json!(m), format!("{} ({m})", note_name(m)))).collect()),
                ),
                def(
                    "music.major",
                    "Mode",
                    Kind::Select(vec![(json!(false), "mineur".into()), (json!(true), "majeur".into())]),
                ),
                def("music.gain", "Volume de la musique", range(0.0, 2.0, 0.05)),
                def("music.duck", "Retrait sous la voix", range(0.0, 1.0, 0.05)),
                def("music.seed", "Graine", num(Some(1.0), None, None)).hint("change les motifs"),
            ],
        },
        Section {
            title: "Apparence",
            intro: None,
            fields: vec![
                def("look.background", "Fond", Kind::Color),
                def("look.accent", "Accent", Kind::Color),
                def("look.bloom", "Halo (bloom)", range(0.0, 2.0, 0.05)),
                def("look.exposure", "Exposition", range(0.3, 2.0, 0.05)),
                def("look.fogDensity", "Brouillard", range(0.0, 0.08, 0.001)),
                def(
                    "look.msaa",
                    "Anticrénelage",
                    Kind::Select(vec![
                        (json!(0), "aucun".into()),
                        (json!(2), "2×".into()),
                        (json!(4), "4×".into()),
                        (json!(8), "8×".into()),
                    ]),
                )
                .hint("appliqué seulement sur GPU"),
            ],
        },
        Section {
            title: "Rythme",
            intro: Some("Chaque segment dure amorce + voix + respiration."),
            fields: vec![
                def("timing.introLead", "Amorce du premier segment (s)", num(Some(0.1), Some(0.0), None)),
                def("timing.lead", "Amorce (s)", num(Some(0.1), Some(0.0), None)),
                def("timing.tail", "Respiration (s)", num(Some(0.1), Some(0.0), None)),
                def("timing.outroTail", "Respiration finale (s)", num(Some(0.1), Some(0.0), None)),
                def("timing.credits", "Générique (s)", num(Some(0.5), Some(0.0), None)).hint("0 : pas de générique"),
                def("timing.readingSpeed", "Lecture estimée (car./s)", num(Some(0.5), Some(1.0), None)),
                def("timing.dips", "Fondus au noir (ouverture, entre segments)", Kind::Bool),
                def(
                    "timing.clock",
                    "Horloge des mouvements lents (3D)",
                    Kind::Select(vec![
                        (json!("video"), "continue sur la vidéo".into()),
                        (json!("segment"), "propre à chaque segment".into()),
                    ]),
                )
                .hint("par segment : retoucher une phrase ne refait que son segment"),
            ],
        },
        Section {
            title: "Format",
            intro: None,
            fields: vec![
                def("format.width", "Largeur (px)", num(Some(2.0), Some(2.0), None)),
                def("format.height", "Hauteur (px)", num(Some(2.0), Some(2.0), None)),
                def("format.fps", "Images/s", num(Some(1.0), Some(1.0), Some(120.0))),
                def("format.pixelRatio", "Densité", num(Some(0.25), Some(0.5), None))
                    .hint("pixels de sortie par pixel CSS (1,5 : mise en page 1280×720 rendue en 1080p)"),
                def(
                    "format.container",
                    "Fichier vidéo",
                    Kind::Select(vec![(json!("mp4"), "MP4".into()), (json!("mkv"), "MKV (Matroska)".into())]),
                ),
            ],
        },
        Section {
            title: "Sous-titres",
            intro: Some(
                "Incrustés dans l’image, et/ou à part : un fichier .srt à côté de la vidéo, ou une piste que le lecteur affiche à la demande.",
            ),
            fields: vec![
                def(
                    "subtitles.style",
                    "Style incrusté",
                    Kind::Select(vec![
                        (json!("auto"), "automatique (mot par mot en vertical)".into()),
                        (json!("line"), "une phrase à la fois".into()),
                        (json!("words"), "mot par mot".into()),
                    ]),
                ),
                def("subtitles.burn", "Incrustés dans l’image", Kind::Bool),
                def("subtitles.srt", "Fichier .srt à côté de la vidéo", Kind::Bool),
                def("subtitles.track", "Piste de sous-titres dans la vidéo", Kind::Bool)
                    .hint("MP4 : mov_text ; MKV : SubRip"),
            ],
        },
    ]
}

/// `String(value)` of JavaScript, to compare select options.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map(js_number).unwrap_or_default(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => String::new(),
    }
}

fn input_value(e: &leptos::ev::Event) -> Option<web_sys::HtmlInputElement> {
    e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
}

/// The fields of one section as a grid (also used by the Voix and Musique steps).
#[component]
pub fn SectionFields(ctx: Ctx, title: &'static str) -> impl IntoView {
    let Some(section) = sections().into_iter().find(|s| s.title == title) else { return ().into_any() };
    let resolved = Memo::new(move |_| ctx.d(|d| serde_json::to_value(&d.resolved).unwrap_or(Value::Null)));
    view! {
        <div class="form-grid">
            {section
                .fields
                .into_iter()
                .map(|def| {
                    let path = def.path;
                    let raw = Memo::new(move |_| ctx.draft.with(|c| get_path(c, path).cloned()));
                    let value = Signal::derive(move || raw.get().or_else(|| resolved.with(|r| get_path(r, path).cloned())));
                    let error = Signal::derive(move || ctx.issues.with(|l| l.iter().find(|i| i.path == path).map(|i| i.message.clone())));
                    let set = Callback::new(move |v: Option<Value>| ctx.set_draft(move |c| set_path(c, path, v)));
                    view! {
                        <Field label=def.label hint=def.hint.map(str::to_owned) error=error wide=def.wide>
                            <Input kind=def.kind.clone() value=value is_default=Signal::derive(move || raw.with(Option::is_none)) on_change=set />
                        </Field>
                    }
                })
                .collect_view()}
        </div>
    }
    .into_any()
}

/// The settings screen: everything that is not part of a production step.
#[component]
pub fn Settings(ctx: Ctx) -> impl IntoView {
    view! {
        <div class="settings-page">
            <StepIntro
                title="Réglages"
                lead="Textes fixes de la vidéo, apparence, rythme et format. Les champs grisés gardent la valeur par défaut ; seuls les champs modifiés sont écrits dans capsule.json."
                    .into_any()
            />
            <div class="settings">
                {sections()
                    .into_iter()
                    .filter(|s| s.title != "Voix" && s.title != "Musique")
                    .map(|s| {
                        view! {
                            <section class="panel settings-section">
                                <h3>{s.title}</h3>
                                {s.intro.map(|i| view! { <p class="small muted">{i}</p> })}
                                <SectionFields ctx=ctx title=s.title />
                            </section>
                        }
                    })
                    .collect_view()}
            </div>
        </div>
    }
}

#[component]
fn Input(
    kind: Kind,
    value: Signal<Option<Value>>,
    is_default: Signal<bool>,
    on_change: Callback<Option<Value>>,
) -> impl IntoView {
    let cls = move || if is_default.get() { "is-default" } else { "" };
    let text = move || value.with(|v| v.as_ref().and_then(Value::as_str).unwrap_or_default().to_owned());
    let number_value = move || value.with(|v| v.as_ref().and_then(Value::as_f64));
    match kind {
        Kind::Text => view! {
            <input class=cls prop:value=text on:input=move |e| on_change.run(Some(Value::String(event_target_value(&e)))) />
        }
        .into_any(),
        Kind::TextArea => view! {
            <textarea class=cls rows=3 prop:value=text on:input=move |e| on_change.run(Some(Value::String(event_target_value(&e))))></textarea>
        }
        .into_any(),
        Kind::Number { step, min, max } => {
            let node = NodeRef::new();
            sync_value(node, move || number_value().map(js_number).unwrap_or_default());
            view! {
            <input
                node_ref=node
                class=cls
                type="number"
                step=step.map_or_else(|| "any".to_owned(), js_number)
                min=min.map(js_number)
                max=max.map(js_number)
                on:input=move |e| {
                    let n = input_value(&e).map_or(f64::NAN, |i| i.value_as_number());
                    on_change.run(n.is_finite().then(|| number(n)));
                }
            />
            }
            .into_any()
        }
        Kind::Range { step, min, max } => view! {
            <div class="range">
                <input
                    type="range"
                    min=js_number(min)
                    max=js_number(max)
                    step=js_number(step)
                    prop:value=move || js_number(number_value().unwrap_or(0.0))
                    on:input=move |e| {
                        let n = input_value(&e).map_or(f64::NAN, |i| i.value_as_number());
                        on_change.run(Some(number(n)));
                    }
                />
                <span class="mono small">
                    {move || number_value().map_or_else(|| "–".to_owned(), |v| chronophone_core::js::to_fixed(v, if step < 0.01 { 3 } else { 2 }))}
                </span>
            </div>
        }
        .into_any(),
        Kind::Color => view! {
            <div class="color">
                <input
                    type="color"
                    prop:value=move || value.with(|v| v.as_ref().and_then(Value::as_str).unwrap_or("#000000").to_owned())
                    on:input=move |e| on_change.run(Some(Value::String(event_target_value(&e))))
                />
                <span class="mono small">{text}</span>
            </div>
        }
        .into_any(),
        Kind::Bool => {
            let on = move || value.with(|v| v.as_ref() == Some(&Value::Bool(true)));
            view! {
                <label class="switch">
                    <input
                        type="checkbox"
                        prop:checked=on
                        on:change=move |e| on_change.run(Some(Value::Bool(input_value(&e).is_some_and(|i| i.checked()))))
                    />
                    <span>{move || if on() { "activée" } else { "coupée" }}</span>
                </label>
            }
            .into_any()
        }
        Kind::Select(options) => {
            let current = move || value.with(|v| v.as_ref().map_or_else(|| "undefined".to_owned(), js_string));
            let choices = options.clone();
            view! {
                <select
                    class=cls
                    on:change=move |e| {
                        let picked = event_target_value(&e);
                        if let Some((v, _)) = choices.iter().find(|(v, _)| js_string(v) == picked) {
                            on_change.run(Some(v.clone()));
                        }
                    }
                >
                    {options
                        .into_iter()
                        .map(|(v, label)| {
                            let key = js_string(&v);
                            let k = key.clone();
                            view! {
                                <option value=key prop:selected=move || current() == k>
                                    {label}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
            }
            .into_any()
        }
    }
}

/// Searches Fish Audio's voice library; `on_pick` receives the voice's id and title.
#[component]
pub fn VoiceSearch(#[prop(into)] lang: Signal<String>, on_pick: Callback<(String, String)>) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let results = RwSignal::new(None::<Vec<VoiceSearchResult>>);
    let busy = RwSignal::new(false);
    let search = move |e: leptos::ev::SubmitEvent| {
        e.prevent_default();
        busy.set(true);
        let (l, q) = (lang.get_untracked(), query.get_untracked());
        spawn_local(async move {
            let found = attempt(api::voices(&l, &q)).await;
            if busy.is_disposed() {
                return;
            }
            if let Some(r) = found {
                results.set(Some(r));
            }
            busy.set(false);
        });
    };
    view! {
        <div class="voice-search">
            <form class="row" on:submit=search>
                <input
                    placeholder="Chercher une voix Fish Audio (ex. narrat)"
                    prop:value=move || query.get()
                    on:input=move |e| query.set(event_target_value(&e))
                />
                <Button submit=true icon="search" disabled=busy>
                    {move || if busy.get() { "Recherche…" } else { "Chercher" }}
                </Button>
            </form>
            {move || {
                results
                    .get()
                    .map(|list| {
                        let empty = list.is_empty();
                        view! {
                            <ul class="voice-results">
                                {empty.then(|| view! { <li class="muted">"aucun résultat"</li> })}
                                {list
                                    .into_iter()
                                    .map(|v| {
                                        let (id, title) = (v.id.clone(), v.title.clone());
                                        view! {
                                            <li>
                                                <div>
                                                    <b>{v.title.clone()}</b>
                                                    " "
                                                    <span class="small muted">
                                                        {format!("{} · {} usages", v.languages.join(", "), js_number(v.uses))}
                                                    </span>
                                                    <div class="small muted">{v.description.clone()}</div>
                                                </div>
                                                <Button small=true on_click=move |()| on_pick.run((id.clone(), title.clone()))>
                                                    "Choisir"
                                                </Button>
                                            </li>
                                        }
                                    })
                                    .collect_view()}
                            </ul>
                        }
                    })
            }}
            <p class="small muted">"Évitez les voix qui imitent des personnes réelles ou des personnages."</p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_and_option_keys() {
        assert_eq!(note_name(69), "la4");
        assert_eq!(note_name(36), "do2");
        assert_eq!(note_name(61), "do♯4");
        assert_eq!(js_string(&json!(false)), "false");
        assert_eq!(js_string(&json!(4)), "4");
        assert_eq!(js_string(&json!(0.5)), "0.5");
    }
}
