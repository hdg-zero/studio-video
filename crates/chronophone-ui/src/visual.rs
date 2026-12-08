//! The shot of a segment, chosen without code (`VisualEditor.tsx`): a 3D scene (a coded file),
//! or a ready-made shot the engine draws from a few fields (picture that moves, video clip,
//! title, quote, key figure, list, chart, dates, and shots without text: animated gradient,
//! moving pattern). Pictures and clips are imported into the
//! project's `media/` folder.

use crate::api::{self, file_url};
use crate::json::{num_text, number, segments, segments_mut, text};
use crate::project::Ctx;
use crate::toast::{attempt, notify};
use crate::ui::{Icon, sync_value};
use chronophone_protocol::MediaFile;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Map, Value, json};
use wasm_bindgen::JsCast as _;

/// The kinds of shot: type (empty for a 3D scene), label, icon, hint.
const TYPES: [(&str, &str, &str, &str); 11] = [
    ("", "Scène 3D", "cpu", "Scène programmée (scenes/<id>.rs), écrite par l’assistant"),
    ("image", "Image", "image", "Une photo ou une illustration qui bouge doucement"),
    ("video", "Vidéo", "film", "Un extrait vidéo, sans son"),
    ("title", "Titre", "text", "Un grand titre au centre"),
    ("quote", "Citation", "text", "Une citation et son auteur"),
    ("stat", "Chiffre", "bolt", "Un chiffre clé qui défile jusqu’à sa valeur"),
    ("list", "Liste", "more", "Des points qui apparaissent avec la voix"),
    ("chart", "Graphique", "timeline", "Barres ou courbe"),
    ("dates", "Frise", "timeline", "Des dates sur une ligne du temps"),
    ("gradient", "Dégradé", "sparkle", "Un fond de couleurs qui ondule, sans texte"),
    ("pattern", "Motif", "dot", "Un motif géométrique en mouvement, sans texte"),
];

const MOTIONS: [(&str, &str); 7] = [
    ("zoom-in", "Zoom avant"),
    ("zoom-out", "Zoom arrière"),
    ("pan-left", "Glisse vers la gauche"),
    ("pan-right", "Glisse vers la droite"),
    ("pan-up", "Monte"),
    ("pan-down", "Descend"),
    ("still", "Fixe"),
];

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<Map<_, _>>())
}

/// The headline of a segment without its second line and markup.
fn headline(key: &str) -> String {
    let first = key.find("<small>").map_or(key, |i| &key[..i]);
    let mut out = String::new();
    let mut in_tag = false;
    for c in first.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// A new shot of `kind`, prefilled from what the segment already says.
fn starter(kind: &str, seg: &Value, media: &[MediaFile]) -> Value {
    let key = headline(&text(seg.get("key")));
    match kind {
        "image" | "video" => object(vec![
            ("type", json!(kind)),
            ("src", json!(media.iter().find(|m| m.kind == kind).map(|m| m.name.clone()).unwrap_or_default())),
        ]),
        "title" => {
            object(vec![("type", json!(kind)), ("text", json!(if key.is_empty() { text(seg.get("id")) } else { key }))])
        }
        "quote" => object(vec![("type", json!(kind)), ("text", json!("")), ("author", json!(""))]),
        "stat" => object(vec![("type", json!(kind)), ("value", json!(0)), ("label", json!(key))]),
        "list" => object(vec![("type", json!(kind)), ("items", json!([]))]),
        "chart" => object(vec![("type", json!(kind)), ("kind", json!("bar")), ("data", json!([]))]),
        "gradient" => object(vec![("type", json!(kind)), ("motion", json!("drift"))]),
        "pattern" => object(vec![("type", json!(kind)), ("pattern", json!("grid"))]),
        _ => object(vec![("type", json!(kind)), ("events", json!([]))]),
    }
}

/// `parseFloat` of JavaScript: the longest number at the start of the text, else NaN.
fn parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    for inf in ["Infinity", "+Infinity"] {
        if s.starts_with(inf) {
            return f64::INFINITY;
        }
    }
    if s.starts_with("-Infinity") {
        return f64::NEG_INFINITY;
    }
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let digits = |i: &mut usize| {
        let start = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    let mut ok = digits(&mut i);
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        if digits(&mut j) || ok {
            ok = true;
            i = j;
        }
    }
    if !ok {
        return f64::NAN;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        if digits(&mut j) {
            i = j;
        }
    }
    s[..i].parse().unwrap_or(f64::NAN)
}

/// « Afrique : 2 140 » → `{ label, value }` (spaces and a decimal comma accepted).
fn parse_point(line: &str) -> Value {
    let (label, raw) = line.rfind(':').map_or(("", line), |i| (&line[..i], &line[i + 1..]));
    let raw: String = raw.chars().filter(|c| !(c.is_whitespace() || *c == '\u{a0}' || *c == '\u{202f}')).collect();
    let raw = raw.replacen(',', ".", 1);
    object(vec![("label", json!(label.trim())), ("value", number(parse_float(&raw)))])
}

/// « 1789 : texte » → `{ date, text }`.
fn parse_event(line: &str) -> Value {
    let (date, rest) = line.split_once(':').unwrap_or((line, ""));
    object(vec![("date", json!(date.trim())), ("text", json!(rest.trim()))])
}

/// Changes one field of a shot; an emptied field goes back to its default. The field moves
/// last, as `{ ...rest, [name]: value }` does.
fn with_field(visual: &Value, name: &str, value: Option<Value>) -> Value {
    let mut rest = visual.as_object().cloned().unwrap_or_default();
    rest.shift_remove(name);
    match value {
        Some(v) if v != json!("") => {
            rest.insert(name.to_owned(), v);
        }
        _ => {}
    }
    Value::Object(rest)
}

/// Sets one field of the shot.
type SetField = Callback<(&'static str, Option<Value>)>;

/// The shot editor of segment `index`.
#[component]
pub fn VisualEditor(ctx: Ctx, index: usize) -> impl IntoView {
    let i = index;
    let visual = Memo::new(move |_| {
        ctx.draft.with(|c| segments(c).get(i).and_then(|s| s.get("visual")).filter(|v| v.is_object()).cloned())
    });
    let kind = Memo::new(move |_| visual.with(|v| text(v.as_ref().and_then(|v| v.get("type")))));
    let set = move |next: Option<Value>| {
        ctx.set_draft(move |c| {
            if let Some(Value::Object(s)) = segments_mut(c).get_mut(i) {
                match next {
                    Some(v) => {
                        s.insert("visual".into(), v);
                    }
                    None => {
                        s.shift_remove("visual");
                    }
                }
            }
        });
    };
    let field: SetField = Callback::new(move |(name, value): (&'static str, Option<Value>)| {
        if let Some(v) = visual.get_untracked() {
            set(Some(with_field(&v, name, value)));
        }
    });
    let get = move |name: &'static str| move || visual.with(|v| v.as_ref().and_then(|v| v.get(name)).cloned());
    let get_text = move |name: &'static str| Signal::derive(move || text(get(name)().as_ref()));

    let fields = move || {
        if visual.with(Option::is_none) {
            return ().into_any();
        }
        let body = match kind.get().as_str() {
            k @ ("image" | "video") => view! { <MediaFields ctx=ctx kind=if k == "image" { "image" } else { "video" } visual=visual field=field /> }.into_any(),
            "title" => view! {
                <Text label="Titre" value=get_text("text") on_input=move |v| field.run(("text", Some(json!(v)))) wide=true />
                <Text label="Sous-titre" value=get_text("sub") on_input=move |v| field.run(("sub", Some(json!(v)))) wide=true />
            }
            .into_any(),
            "quote" => view! {
                <Text label="Citation" value=get_text("text") on_input=move |v| field.run(("text", Some(json!(v)))) wide=true area=true />
                <Text label="Auteur" value=get_text("author") on_input=move |v| field.run(("author", Some(json!(v)))) />
            }
            .into_any(),
            "stat" => view! {
                <NumberField label="Valeur" value=Signal::derive(get("value")) on_input=move |v| field.run(("value", v)) />
                <Text label="Avant" value=get_text("prefix") placeholder="ex. +" on_input=move |v| field.run(("prefix", Some(json!(v)))) />
                <Text label="Après" value=get_text("suffix") placeholder="ex. %" on_input=move |v| field.run(("suffix", Some(json!(v)))) />
                <NumberField label="Décimales" value=Signal::derive(get("decimals")) on_input=move |v| field.run(("decimals", v)) />
                <Text label="Légende" value=get_text("label") on_input=move |v| field.run(("label", Some(json!(v)))) wide=true />
            }
            .into_any(),
            "list" => {
                let lines = get("items")().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().map(|x| text(Some(x))).collect();
                view! {
                    <Lines
                        label="Points (un par ligne, 7 au plus)"
                        lines=lines
                        on_change=Callback::new(move |items: Vec<String>| field.run(("items", Some(json!(items)))))
                    />
                    <Check
                        label="Numérotés"
                        value=Signal::derive(move || get("numbered")() == Some(json!(true)))
                        on_change=move |v| field.run(("numbered", Some(json!(v))))
                    />
                }
                .into_any()
            }
            "chart" => {
                let lines = get("data")()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .map(|d| format!("{} : {}", text(d.get("label")), num_text(d.get("value"))))
                    .collect();
                view! {
                    <Choice
                        label="Forme"
                        value=Signal::derive(move || {
                            let k = text(get("kind")().as_ref());
                            if k.is_empty() { "bar".to_owned() } else { k }
                        })
                        options=vec![("bar", "Barres"), ("line", "Courbe")]
                        on_change=move |v| field.run(("kind", Some(json!(v))))
                    />
                    <Text label="Titre" value=get_text("title") on_input=move |v| field.run(("title", Some(json!(v)))) />
                    <Text label="Unité" value=get_text("unit") placeholder="ex. %" on_input=move |v| field.run(("unit", Some(json!(v)))) />
                    <Lines
                        label="Données (« étiquette : valeur », une par ligne)"
                        lines=lines
                        on_change=Callback::new(move |lines: Vec<String>| {
                            field.run(("data", Some(Value::Array(lines.iter().map(|l| parse_point(l)).collect()))));
                        })
                    />
                }
                .into_any()
            }
            "dates" => {
                let lines = get("events")()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .map(|e| format!("{} : {}", text(e.get("date")), text(e.get("text"))))
                    .collect();
                view! {
                    <Lines
                        label="Dates (« date : texte », une par ligne, 6 au plus)"
                        lines=lines
                        on_change=Callback::new(move |lines: Vec<String>| {
                            field.run(("events", Some(Value::Array(lines.iter().map(|l| parse_event(l)).collect()))));
                        })
                    />
                }
                .into_any()
            }
            "gradient" => {
                let lines = get("colors")().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().map(|x| text(Some(x))).collect();
                view! {
                    <Choice
                        label="Mouvement"
                        value=Signal::derive(move || {
                            let m = text(get("motion")().as_ref());
                            if m.is_empty() { "drift".to_owned() } else { m }
                        })
                        options=vec![("drift", "Dérive"), ("pulse", "Respiration"), ("still", "Fixe")]
                        on_change=move |v| field.run(("motion", Some(json!(v))))
                    />
                    <NumberField label="Angle (°)" value=Signal::derive(get("angle")) on_input=move |v| field.run(("angle", v)) />
                    <Lines
                        label="Couleurs (#rrggbb, une par ligne, 2 à 4 ; vide : fond et accent du thème)"
                        lines=lines
                        on_change=Callback::new(move |colours: Vec<String>| {
                            field.run(("colors", (!colours.is_empty()).then(|| json!(colours))));
                        })
                    />
                }
                .into_any()
            }
            "pattern" => view! {
                <Choice
                    label="Motif"
                    value=Signal::derive(move || {
                        let p = text(get("pattern")().as_ref());
                        if p.is_empty() { "grid".to_owned() } else { p }
                    })
                    options=vec![("grid", "Grille"), ("dots", "Points"), ("lines", "Rayures"), ("waves", "Vagues"), ("rings", "Cercles")]
                    on_change=move |v| field.run(("pattern", Some(json!(v))))
                />
                <Text label="Couleur" value=get_text("color") placeholder="accent du thème" on_input=move |v| field.run(("color", Some(json!(v)))) />
                <Text label="Fond" value=get_text("background") placeholder="fond du thème" on_input=move |v| field.run(("background", Some(json!(v)))) />
                <NumberField label="Vitesse (0 à 4)" value=Signal::derive(get("speed")) on_input=move |v| field.run(("speed", v)) />
            }
            .into_any(),
            _ => ().into_any(),
        };
        view! { <div class="visual-fields">{body}</div> }.into_any()
    };

    let problems = move || {
        let prefix = format!("segments.{i}.visual");
        ctx.issues.with(|l| {
            l.iter()
                .filter(|x| x.path.starts_with(&prefix))
                .map(|p| {
                    let rest = p.path[prefix.len()..].trim_start_matches('.').to_owned();
                    let rest = if rest.is_empty() { "plan".to_owned() } else { rest };
                    view! { <p class="field-msg">{format!("{rest} : {}", p.message)}</p> }
                })
                .collect_view()
        })
    };

    view! {
        <section class="visual-editor">
            <div class="visual-types" role="radiogroup" aria-label="Image à l’écran">
                <span class="visual-caption">"À l’écran"</span>
                {TYPES
                    .iter()
                    .map(|&(t, label, icon, hint)| {
                        let on = move || kind.get() == t;
                        view! {
                            <button
                                type="button"
                                role="radio"
                                aria-checked=move || on().to_string()
                                class=move || if on() { "chip chip-on" } else { "chip" }
                                title=hint
                                on:click=move |_| {
                                    if t.is_empty() {
                                        set(None);
                                    } else if kind.get_untracked() == t {
                                        set(visual.get_untracked());
                                    } else {
                                        let seg = ctx.draft.with_untracked(|c| segments(c).get(i).cloned().unwrap_or(Value::Null));
                                        let media = ctx.d(|d| d.media.clone());
                                        set(Some(starter(t, &seg, &media)));
                                    }
                                }
                            >
                                <Icon name=icon size=13 />
                                {format!(" {label}")}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
            {fields}
            {problems}
        </section>
    }
}

#[component]
fn MediaFields(ctx: Ctx, kind: &'static str, visual: Memo<Option<Value>>, field: SetField) -> impl IntoView {
    let busy = RwSignal::new(false);
    let files = Memo::new(move |_| {
        ctx.d(|d| d.media.iter().filter(|m| m.kind == kind).map(|m| m.name.clone()).collect::<Vec<_>>())
    });
    let get = move |name: &'static str| move || visual.with(|v| v.as_ref().and_then(|v| v.get(name)).cloned());
    let src = Memo::new(move |_| text(get("src")().as_ref()));
    let known = Memo::new(move |_| files.with(|f| f.contains(&src.get())));
    let upload = move |file: web_sys::File| {
        busy.set(true);
        spawn_local(async move {
            let res = attempt(api::upload_media(&ctx.name(), &file)).await;
            if busy.is_disposed() {
                return;
            }
            busy.set(false);
            if let Some(name) = res {
                field.run(("src", Some(json!(name))));
                notify(format!("{name} ajouté au dossier media/"), false);
            }
        });
    };
    let text_of = move |name: &'static str| Signal::derive(move || text(get(name)().as_ref()));
    view! {
        <div class="media-pick wide">
            {move || {
                (kind == "image" && !src.get().is_empty() && known.get())
                    .then(|| view! { <img class="media-thumb" src=file_url(&ctx.name(), &format!("media/{}", src.get()), None) alt="" /> })
            }}
            <label>
                <span>{if kind == "image" { "Image (dossier media/)" } else { "Vidéo (dossier media/)" }}</span>
                <select on:change=move |e| field.run(("src", Some(json!(event_target_value(&e)))))>
                    {move || {
                        let s = src.get();
                        (!known.get()).then(|| {
                            let label = if s.is_empty() { "— choisir —".to_owned() } else { s.clone() };
                            view! { <option value=s prop:selected=true>{label}</option> }
                        })
                    }}
                    {move || {
                        files
                            .get()
                            .into_iter()
                            .map(|f| {
                                let (k, value) = (f.clone(), f.clone());
                                view! { <option value=value prop:selected=move || src.get() == k>{f}</option> }
                            })
                            .collect_view()
                    }}
                </select>
            </label>
            <label class="btn btn-ghost btn-sm upload">
                <Icon name="folder" size=14 />
                <span>{move || if busy.get() { "Import…" } else { "Importer…" }}</span>
                <input
                    type="file"
                    accept=if kind == "image" { "image/*" } else { "video/*" }
                    disabled=move || busy.get()
                    on:change=move |e| {
                        let Some(input) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
                        let file = input.files().and_then(|f| f.get(0));
                        input.set_value("");
                        if let Some(f) = file {
                            upload(f);
                        }
                    }
                />
            </label>
        </div>
        {if kind == "image" {
            view! {
                <Choice
                    label="Mouvement"
                    value=Signal::derive(move || {
                        let m = text(get("motion")().as_ref());
                        if m.is_empty() { "zoom-in".to_owned() } else { m }
                    })
                    options=MOTIONS.to_vec()
                    on_change=move |v| field.run(("motion", Some(json!(v))))
                />
            }
                .into_any()
        } else {
            view! {
                <NumberField label="Début (s)" value=Signal::derive(get("start")) on_input=move |v| field.run(("start", v)) />
                <Check
                    label="En boucle"
                    value=Signal::derive(move || get("loop")() != Some(json!(false)))
                    on_change=move |v| field.run(("loop", Some(json!(v))))
                />
            }
                .into_any()
        }}
        <Choice
            label="Cadrage"
            value=Signal::derive(move || {
                let f = text(get("fit")().as_ref());
                if f.is_empty() { "cover".to_owned() } else { f }
            })
            options=vec![("cover", "Plein cadre"), ("contain", "Image entière")]
            on_change=move |v| field.run(("fit", Some(json!(v))))
        />
        <Text label="Légende" value=text_of("caption") on_input=move |v| field.run(("caption", Some(json!(v)))) />
        <Text
            label="Source / crédit"
            value=text_of("credit")
            placeholder="ex. Wikimedia, CC BY-SA"
            on_input=move |v| field.run(("credit", Some(json!(v))))
        />
    }
}

#[component]
fn Text(
    label: &'static str,
    value: Signal<String>,
    #[prop(into)] on_input: Callback<String>,
    #[prop(optional)] placeholder: Option<&'static str>,
    #[prop(optional)] wide: bool,
    #[prop(optional)] area: bool,
) -> impl IntoView {
    view! {
        <label class=if wide { "wide" } else { "" }>
            <span>{label}</span>
            {if area {
                view! {
                    <textarea rows=2 prop:value=move || value.get() placeholder=placeholder on:input=move |e| on_input.run(event_target_value(&e))></textarea>
                }
                    .into_any()
            } else {
                view! { <input prop:value=move || value.get() placeholder=placeholder on:input=move |e| on_input.run(event_target_value(&e)) /> }
                    .into_any()
            }}
        </label>
    }
}

#[component]
fn NumberField(
    label: &'static str,
    value: Signal<Option<Value>>,
    #[prop(into)] on_input: Callback<Option<Value>>,
) -> impl IntoView {
    let node = NodeRef::new();
    sync_value(node, move || value.with(|v| num_text(v.as_ref())));
    view! {
        <label>
            <span>{label}</span>
            <input
                node_ref=node
                type="number"
                step="any"
                on:input=move |e| {
                    let n = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()).map_or(f64::NAN, |i| i.value_as_number());
                    on_input.run(n.is_finite().then(|| number(n)));
                }
            />
        </label>
    }
}

#[component]
fn Choice(
    label: &'static str,
    value: Signal<String>,
    options: Vec<(&'static str, &'static str)>,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    view! {
        <label>
            <span>{label}</span>
            <select on:change=move |e| on_change.run(event_target_value(&e))>
                {options
                    .into_iter()
                    .map(|(k, v)| view! { <option value=k prop:selected=move || value.get() == k>{v}</option> })
                    .collect_view()}
            </select>
        </label>
    }
}

#[component]
fn Check(label: &'static str, value: Signal<bool>, #[prop(into)] on_change: Callback<bool>) -> impl IntoView {
    view! {
        <label class="check">
            <input
                type="checkbox"
                prop:checked=move || value.get()
                on:change=move |e| {
                    on_change.run(e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()).is_some_and(|i| i.checked()));
                }
            />
            <span>{label}</span>
        </label>
    }
}

/// One entry per line; the text stays as typed (empty lines while typing), the entries
/// without them.
#[component]
fn Lines(label: &'static str, lines: Vec<String>, #[prop(into)] on_change: Callback<Vec<String>>) -> impl IntoView {
    let typed = RwSignal::new(lines.join("\n"));
    view! {
        <label class="wide">
            <span>{label}</span>
            <textarea
                rows=move || typed.with(|t| t.split('\n').count()).max(3)
                prop:value=move || typed.get()
                on:input=move |e| {
                    let v = event_target_value(&e);
                    let entries = v.split('\n').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
                    typed.set(v);
                    on_change.run(entries);
                }
            ></textarea>
        </label>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_like_the_typescript_ui() {
        assert_eq!(headline("Le <em>grand</em> titre<small>sous</small>"), "Le grand titre");
        let seg = json!({"id": "a", "key": ""});
        assert_eq!(starter("title", &seg, &[]), json!({"type": "title", "text": "a"}));
        assert_eq!(parse_float("2140abc"), 2140.0);
        assert_eq!(parse_float("-1.5e3"), -1500.0);
        assert!(parse_float("x").is_nan());
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("5."), 5.0);
        assert_eq!(parse_point("Afrique : 2 140,5").to_string(), r#"{"label":"Afrique","value":2140.5}"#);
        assert_eq!(parse_point("12").to_string(), r#"{"label":"","value":12}"#);
        assert_eq!(parse_point("a : x").to_string(), r#"{"label":"a","value":null}"#);
        assert_eq!(
            parse_event("1789 : Révolution : début").to_string(),
            r#"{"date":"1789","text":"Révolution : début"}"#
        );
        let v = json!({"type": "stat", "value": 1, "label": "x"});
        assert_eq!(with_field(&v, "value", Some(json!(2))).to_string(), r#"{"type":"stat","label":"x","value":2}"#);
        assert_eq!(with_field(&v, "label", Some(json!(""))).to_string(), r#"{"type":"stat","value":1}"#);
        assert_eq!(crate::json::js_number(2140.5), "2140.5");
    }
}
