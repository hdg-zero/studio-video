//! Turns the edits a model wrote into edits the studio can apply, fixing what has an obvious
//! meaning instead of rejecting it, one edit at a time (`ai/normalize.ts`):
//!
//! - op names: add → insert, delete → remove, edit → update, rewrite/narration → replace;
//! - shapes: fields given at the top level, `segment` missing, `after` missing;
//! - identifiers: « Mon Segment » → mon-segment, duplicates numbered, `credits` avoided;
//! - moods: French names (« montée »), unknown ones → calm;
//! - conflicts: insert of an existing id → update; remove of a missing id → ignored.
//!
//! What cannot be fixed is reported per edit, and only that edit is left out. The result lists
//! the edits as applied (`after` resolved), so applying them again gives exactly what was checked.

use chronophone_core::capsule::{CREDITS_ID, MOODS};
use chronophone_protocol::assistant::{StudioEdit, apply_edits, is_settable};
use serde_json::{Map, Value};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization as _;

type Obj = Map<String, Value>;

/// Edits resolved against a capsule.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// The capsule with the edits that apply.
    pub capsule: Obj,
    /// The edits that apply, in a strict form.
    pub edits: Vec<StudioEdit>,
    /// Fixed silently, shown to the user.
    pub warnings: Vec<String>,
    /// Edits left out, phrased for the model.
    pub errors: Vec<String>,
}

fn op_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "update" | "edit" | "modify" | "change" | "rewrite" => "update",
        "insert" | "add" | "create" | "append" | "new" => "insert",
        "remove" | "delete" | "del" | "drop" => "remove",
        "move" | "reorder" => "move",
        "set" => "set",
        "replace" | "replaceall" | "replacesegments" | "setsegments" | "narration" => "replace",
        _ => return None,
    })
}

fn mood_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "ouverture" | "introduction" => "intro",
        "calme" | "pose" => "calm",
        "pulsation" | "rythme" => "pulse",
        "montee" | "crescendo" => "build",
        "choc" | "impact" => "explosion",
        "tension" | "mystere" => "suspense",
        "lumineux" | "espoir" => "bright",
        "sombre" | "grave" => "dark",
        "depouille" | "epure" => "minimal",
        "final" | "conclusion" | "fin" => "finale",
        _ => return None,
    })
}

fn shot_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "image" | "photo" | "picture" => "image",
        "video" | "clip" => "video",
        "title" | "titre" => "title",
        "quote" | "citation" => "quote",
        "stat" | "chiffre" | "nombre" | "number" | "figure" => "stat",
        "list" | "liste" | "bullets" => "list",
        "chart" | "graph" | "graphique" => "chart",
        "dates" | "frise" | "timeline" => "dates",
        "gradient" | "degrade" | "couleurs" | "colors" => "gradient",
        "pattern" | "motif" | "texture" => "pattern",
        _ => return None,
    })
}

/// A pattern name in French or English → the engine's name (`PATTERNS` of the capsule).
fn pattern_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "grid" | "grille" | "quadrillage" => "grid",
        "dots" | "dot" | "points" | "pois" => "dots",
        "lines" | "stripes" | "rayures" | "lignes" => "lines",
        "waves" | "wave" | "vagues" | "ondes" => "waves",
        "rings" | "circles" | "cercles" | "anneaux" => "rings",
        _ => return None,
    })
}

/// Any JSON value as text (objects as JSON rather than « [object Object] »).
fn str_of(v: Option<&Value>) -> String {
    match v {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => chronophone_core::json::format_number(n.as_f64().unwrap_or(0.0)),
        Some(Value::Bool(b)) => b.to_string(),
        Some(other) => chronophone_core::json::stringify(other),
    }
}

/// Accents dropped, lower case, trimmed.
fn plain(s: &str) -> String {
    s.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase().trim().to_owned()
}

/// Any string → a valid segment id (lowercase, digits, - and _).
fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in plain(s).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches(['-', '_']).chars().take(48).collect()
}

/// `undefined`/`null` → none, a string trimmed, anything else as text.
fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.trim().to_owned()),
        other => Some(str_of(other)),
    }
}

/// `a ?? b`.
fn either<'a>(o: &'a Obj, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| o.get(*k).filter(|v| !v.is_null()))
}

fn js_num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
        Value::from(x as i64)
    } else {
        chronophone_core::json::num(x)
    }
}

/// `"8 100"` → 8100, `"3,5"` → 3.5; anything else unchanged.
fn to_number(v: &Value) -> Value {
    let Value::String(s) = v else { return v.clone() };
    if s.trim().is_empty() {
        return v.clone();
    }
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}').collect();
    let x = chronophone_core::js::to_number(&cleaned.replacen(',', ".", 1));
    if x.is_finite() { js_num(x) } else { v.clone() }
}

fn mood_of(value: Option<&Value>, warn: &mut Vec<String>, r#where: &str) -> &'static str {
    let given = match value {
        None | Some(Value::Null) => return "calm",
        Some(Value::String(s)) if s.is_empty() => return "calm",
        Some(v) => v,
    };
    let name = plain(&str_of(Some(given)));
    if let Some(m) = MOODS.iter().find(|m| **m == name) {
        return m;
    }
    if let Some(m) = mood_name(&name) {
        return m;
    }
    warn.push(format!("{where} : ambiance « {} » inconnue, « calm » à la place", str_of(Some(given))));
    "calm"
}

/// A ready-made shot as the model wrote it → the capsule's form. `None`: remove the shot.
fn shot_from(value: Option<&Value>, r#where: &str) -> Result<Option<Obj>, String> {
    let v = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) if matches!(s.as_str(), "none" | "scene" | "") => return Ok(None),
        Some(Value::Object(o)) => o,
        Some(_) => {
            return Err(format!(
                "{where} : \"visual\" doit être un objet, ex. {{\"type\": \"title\", \"text\": \"…\"}}"
            ));
        }
    };
    let mut o = v.clone();
    let raw_type = o.get("type").or_else(|| o.get("kind")).cloned();
    let Some(kind) = shot_type(&plain(&str_of(raw_type.as_ref()))) else {
        return Err(format!(
            "{where} : type de plan « {} » inconnu (image, video, title, quote, stat, list, chart, dates, gradient, pattern)",
            str_of(o.get("type"))
        ));
    };
    if o.contains_key("kind") && !o.contains_key("type") {
        o.shift_remove("kind");
    }
    o.insert("type".to_owned(), Value::from(kind));
    if let Some(Value::String(src)) = o.get("src") {
        let src = src.strip_prefix("./").unwrap_or(src);
        let src = src.strip_prefix('/').unwrap_or(src);
        let src = src.strip_prefix("media/").unwrap_or(src).to_owned();
        o.insert("src".to_owned(), Value::from(src));
    }
    for k in ["value", "decimals", "start", "dim", "angle", "speed"] {
        if let Some(v) = o.get(k).cloned() {
            o.insert(k.to_owned(), to_number(&v));
        }
    }
    if kind == "chart"
        && let Some(Value::Object(data)) = o.get("data").cloned()
    {
        let list = data.into_iter().map(|(label, value)| serde_json::json!({"label": label, "value": value})).collect();
        o.insert("data".to_owned(), Value::Array(list));
    }
    if kind == "chart"
        && let Some(Value::Array(data)) = o.get("data").cloned()
    {
        let list = data
            .into_iter()
            .map(|d| match d {
                Value::Object(mut m) => {
                    if let Some(v) = m.get("value").cloned() {
                        m.insert("value".to_owned(), to_number(&v));
                    }
                    Value::Object(m)
                }
                other => other,
            })
            .collect();
        o.insert("data".to_owned(), Value::Array(list));
    }
    if kind == "list"
        && let Some(Value::String(items)) = o.get("items").cloned()
    {
        let lines = items.split('\n').filter(|l| !l.trim().is_empty()).map(Value::from).collect();
        o.insert("items".to_owned(), Value::Array(lines));
    }
    if kind == "gradient"
        && let Some(Value::String(colours)) = o.get("colors").cloned()
    {
        let list = colours.split([',', ' ']).filter(|c| !c.is_empty()).map(Value::from).collect();
        o.insert("colors".to_owned(), Value::Array(list));
    }
    if kind == "pattern"
        && let Some(name) = pattern_name(&plain(&str_of(o.get("pattern"))))
    {
        o.insert("pattern".to_owned(), Value::from(name));
    }
    if kind == "dates"
        && o.get("events").is_none_or(Value::is_null)
        && let Some(items @ Value::Array(_)) = o.get("items").cloned()
    {
        o.insert("events".to_owned(), items);
    }
    Ok(Some(o))
}

fn segment_ids(capsule: &Obj) -> Vec<String> {
    match capsule.get("segments") {
        Some(Value::Array(list)) => list.iter().map(|s| str_of(s.get("id"))).collect(),
        _ => Vec::new(),
    }
}

fn fresh_id(wanted: &str, segment_text: &str, taken: &mut HashSet<String>) -> String {
    let first_words = segment_text.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    let mut id = Some(slug(wanted))
        .filter(|s| !s.is_empty())
        .or_else(|| Some(slug(&first_words)).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "segment".to_owned());
    if id == CREDITS_ID {
        id = format!("{CREDITS_ID}-2");
    }
    if !id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) {
        id = format!("s{id}");
    }
    let base = id.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    taken.insert(id.clone());
    id
}

fn segment_from(o: &Obj, r#where: &str, taken: &mut HashSet<String>, warn: &mut Vec<String>) -> Result<Obj, String> {
    let t = text(either(o, &["text", "texte", "narration", "voice"])).filter(|t| !t.is_empty());
    let Some(t) = t else { return Err(format!("{where} : texte manquant")) };
    let wanted = text(o.get("id")).unwrap_or_default();
    let id = fresh_id(&wanted, &t, taken);
    if !wanted.is_empty() && id != wanted {
        warn.push(format!("{where} : identifiant « {wanted} » devenu « {id} »"));
    }
    let key = text(either(o, &["key", "title", "titre"]));
    let label = text(either(o, &["label", "chapter", "chapitre"]));
    let shot = either(o, &["visual", "plan"]);
    let visual = if shot.is_none() { None } else { shot_from(shot, r#where)? };
    let mut seg = Obj::new();
    seg.insert("id".to_owned(), Value::from(id));
    seg.insert("text".to_owned(), Value::from(t));
    seg.insert("mood".to_owned(), Value::from(mood_of(either(o, &["mood", "ambiance"]), warn, r#where)));
    if let Some(k) = key {
        seg.insert("key".to_owned(), Value::from(k));
    }
    if let Some(l) = label {
        seg.insert("label".to_owned(), Value::from(l));
    }
    if let Some(v) = visual {
        seg.insert("visual".to_owned(), Value::Object(v));
    }
    Ok(seg)
}

/// Applies the model's edits one by one to the capsule, fixing or leaving out each one.
pub fn resolve_edits(capsule: &Obj, raw: &[Value]) -> Resolved {
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mut edits: Vec<StudioEdit> = Vec::new();
    let mut current = capsule.clone();
    // where an insert without `after` goes: after the previous insert of this block, else at the end
    let mut last_inserted: Option<String> = None;

    for (n, item) in raw.iter().enumerate() {
        let mut local = Vec::new();
        let empty = Obj::new();
        let o = item.as_object().unwrap_or(&empty);
        let ids = segment_ids(&current);
        let find_id = |value: Option<&Value>| -> Option<String> {
            let want = text(value).filter(|w| !w.is_empty())?;
            if ids.contains(&want) {
                return Some(want);
            }
            let s = slug(&want);
            ids.iter().find(|id| **id == s).cloned()
        };
        let op_name: String =
            plain(&str_of(either(o, &["op", "action", "type"]))).chars().filter(char::is_ascii_lowercase).collect();
        let op = op_of(&op_name);
        let r#where = format!("edits[{n}]{}", op.map(|o| format!(" ({o})")).unwrap_or_default());
        let id_or_segment = either(o, &["id", "segment"]);

        let result: Result<Option<StudioEdit>, String> = (|| {
            match op {
                None => Err(format!(
                    "{where} : opération « {} » inconnue (update, insert, remove, move, set, replace)",
                    str_of(o.get("op"))
                )),
                Some("update") => {
                    let id = find_id(id_or_segment)
                        .ok_or_else(|| format!("{where} : segment « {} » introuvable", str_of(o.get("id"))))?;
                    let src = match o.get("fields") {
                        Some(Value::Object(f)) => f,
                        _ => o,
                    };
                    let mut fields = Obj::new();
                    if src.contains_key("visual") || src.contains_key("plan") {
                        // `"visual": null` returns to the 3-D scene (the TypeScript studio
                        // rejected it, see the parity register)
                        let shot = if src.contains_key("visual") { src.get("visual") } else { src.get("plan") };
                        let v = shot_from(shot, &r#where)?;
                        fields.insert("visual".to_owned(), v.map_or(Value::Null, Value::Object));
                    }
                    if let Some(t) = text(either(src, &["text", "texte"])) {
                        if t.is_empty() {
                            return Err(format!("{where} : texte vide pour « {id} »"));
                        }
                        fields.insert("text".to_owned(), Value::from(t));
                    }
                    if let Some(k) = text(either(src, &["key", "title", "titre"])) {
                        fields.insert("key".to_owned(), Value::from(k));
                    }
                    if let Some(l) = text(either(src, &["label", "chapter", "chapitre"])) {
                        fields.insert("label".to_owned(), Value::from(l));
                    }
                    if src.get("mood").is_some() || src.get("ambiance").is_some() {
                        let m = mood_of(either(src, &["mood", "ambiance"]), &mut local, &r#where);
                        fields.insert("mood".to_owned(), Value::from(m));
                    }
                    // a rename only when asked inside `fields` (at the top level, `id` names the segment)
                    let rename = match o.get("fields") {
                        Some(Value::Object(f)) => text(f.get("id")),
                        _ => None,
                    };
                    if let Some(r) = rename.filter(|r| !r.is_empty() && *r != id) {
                        let mut taken: HashSet<String> = ids.iter().cloned().collect();
                        let t = fields.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
                        fields.insert("id".to_owned(), Value::from(fresh_id(&r, &t, &mut taken)));
                    }
                    if fields.is_empty() {
                        return Err(format!("{where} : aucun champ à modifier pour « {id} »"));
                    }
                    Ok(Some(StudioEdit::Update { id, fields }))
                }
                Some("insert") => {
                    let seg = match o.get("segment") {
                        Some(Value::Object(s)) => s,
                        _ => o,
                    };
                    let existing = find_id(seg.get("id"));
                    if let Some(existing) = existing.filter(|_| text(seg.get("text")).is_some_and(|t| !t.is_empty())) {
                        local.push(format!("{where} : « {existing} » existe déjà, mis à jour au lieu d'être ajouté"));
                        let mut fields = Obj::new();
                        fields.insert("text".to_owned(), Value::from(text(seg.get("text")).unwrap_or_default()));
                        if seg.get("mood").is_some() {
                            let m = mood_of(seg.get("mood"), &mut local, &r#where);
                            fields.insert("mood".to_owned(), Value::from(m));
                        }
                        for f in ["key", "label"] {
                            if let Some(v) = text(seg.get(f)) {
                                fields.insert(f.to_owned(), Value::from(v));
                            }
                        }
                        return Ok(Some(StudioEdit::Update { id: existing, fields }));
                    }
                    let mut taken: HashSet<String> = ids.iter().cloned().collect();
                    let segment = segment_from(seg, &r#where, &mut taken, &mut local)?;
                    let fallback = || last_inserted.clone().or_else(|| ids.last().cloned());
                    let after = match o.get("after") {
                        Some(Value::Null) => None,
                        None => fallback(),
                        Some(a) => find_id(Some(a)).or_else(|| {
                            let f = fallback();
                            local.push(format!(
                                "{where} : « {} » introuvable, inséré {}",
                                str_of(Some(a)),
                                f.as_ref().map_or_else(|| "en tête".to_owned(), |x| format!("après « {x} »"))
                            ));
                            f
                        }),
                    };
                    Ok(Some(StudioEdit::Insert { after, segment }))
                }
                Some("remove") => {
                    let found = find_id(id_or_segment);
                    if found.is_none() {
                        local.push(format!("{where} : « {} » déjà absent, ignoré", str_of(o.get("id"))));
                    }
                    Ok(found.map(|id| StudioEdit::Remove { id }))
                }
                Some("move") => {
                    let id = find_id(id_or_segment)
                        .ok_or_else(|| format!("{where} : segment « {} » introuvable", str_of(o.get("id"))))?;
                    let after = match o.get("after") {
                        None | Some(Value::Null) => None,
                        // given but empty (`""`, `false`): first, as in JavaScript
                        Some(a) if matches!(a, Value::Bool(false)) || text(Some(a)).is_some_and(|t| t.is_empty()) => {
                            None
                        }
                        Some(a) => Some(
                            find_id(Some(a)).ok_or_else(|| format!("{where} : « {} » introuvable", str_of(Some(a))))?,
                        ),
                    };
                    Ok(Some(StudioEdit::Move { id, after }))
                }
                Some("set") => {
                    let path = str_of(either(o, &["path", "key"]));
                    if !is_settable(&path) {
                        return Err(format!("{where} : « {path} » ne peut pas être modifié par l'assistant"));
                    }
                    let mut value = o.get("value").cloned().unwrap_or(Value::Null);
                    // numbers and booleans sometimes come as strings
                    if let Value::String(s) = &value {
                        if matches!(
                            path.as_str(),
                            "music.root"
                                | "music.gain"
                                | "music.duck"
                                | "music.seed"
                                | "look.bloom"
                                | "look.exposure"
                                | "look.fogDensity"
                        ) {
                            value =
                                chronophone_core::json::num(chronophone_core::js::to_number(&s.replacen(',', ".", 1)));
                            if let Some(x) = value.as_f64() {
                                value = js_num(x);
                            }
                        } else if matches!(path.as_str(), "music.major" | "music.enabled") {
                            value = Value::Bool(matches!(s.to_lowercase().as_str(), "true" | "oui" | "vrai" | "1"));
                        }
                    }
                    Ok(Some(StudioEdit::Set { path, value }))
                }
                Some(_) => {
                    let list = either(o, &["segments", "narration", "value"]);
                    let Some(Value::Array(list)) = list.filter(|l| l.as_array().is_some_and(|a| !a.is_empty())) else {
                        return Err(format!("{where} : il faut \"segments\": [...]"));
                    };
                    let mut taken = HashSet::new();
                    let mut segments = Vec::new();
                    for (k, s) in list.iter().enumerate() {
                        let seg = s.as_object().cloned().unwrap_or_default();
                        // one bad segment does not lose the narration
                        match segment_from(&seg, &format!("{where}.segments[{k}]"), &mut taken, &mut local) {
                            Ok(s) => segments.push(s),
                            Err(e) => errors.push(e),
                        }
                    }
                    if segments.is_empty() {
                        return Err(format!("{where} : aucun segment utilisable"));
                    }
                    Ok(Some(StudioEdit::Replace { segments }))
                }
            }
        })();

        match result {
            Ok(None) => warnings.append(&mut local),
            Ok(Some(edit)) => {
                // a correction often repeats edits already kept
                if edits.contains(&edit) {
                    continue;
                }
                match apply_edits(&current, std::slice::from_ref(&edit)) {
                    Ok(next) => {
                        match &edit {
                            StudioEdit::Insert { segment, .. } => {
                                last_inserted = segment.get("id").and_then(Value::as_str).map(str::to_owned);
                            }
                            StudioEdit::Replace { segments } => {
                                last_inserted = segments
                                    .last()
                                    .and_then(|s| s.get("id"))
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                            }
                            _ => {}
                        }
                        current = next;
                        edits.push(edit);
                        warnings.append(&mut local);
                    }
                    Err(e) => errors.push(e),
                }
            }
            Err(e) => errors.push(e),
        }
    }
    Resolved { capsule: current, edits, warnings, errors }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn capsule() -> Obj {
        json!({"segments": [{"id": "intro", "mood": "intro", "text": "A."}, {"id": "idee", "mood": "calm", "text": "B."}, {"id": "outro", "mood": "finale", "text": "C."}]})
            .as_object()
            .cloned()
            .unwrap()
    }

    #[test]
    fn obvious_meanings_are_fixed() {
        let raw = vec![
            json!({"op": "add", "segment": {"id": "Nouvelle Idée", "mood": "montée", "text": "Il dit \"oui\" puis\ns'en va."}}),
            json!({"op": "edit", "id": "intro", "text": "Autre accroche.", "mood": "joyeux"}),
            json!({"op": "delete", "id": "fantome"}),
        ];
        let r = resolve_edits(&capsule(), &raw);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(
            serde_json::to_value(&r.edits).unwrap(),
            json!([
                {"op": "insert", "after": "outro", "segment": {"id": "nouvelle-idee", "text": "Il dit \"oui\" puis\ns'en va.", "mood": "build"}},
                {"op": "update", "id": "intro", "fields": {"text": "Autre accroche.", "mood": "calm"}},
            ])
        );
        assert!(r.warnings.join("\n").contains("joyeux"));
        assert!(r.warnings.join("\n").contains("fantome"));
    }

    #[test]
    fn a_narration_keeps_its_good_segments() {
        let raw = vec![json!({"op": "replace", "segments": [
            {"id": "accroche", "mood": "intro", "text": "Une question."},
            {"id": "accroche", "text": "Même identifiant."},
            {"id": "vide", "text": ""},
            {"id": "credits", "mood": "finale", "text": "La fin."},
        ]})];
        let r = resolve_edits(&capsule(), &raw);
        assert!(r.errors.join("\n").contains("segments[2] : texte manquant"));
        let StudioEdit::Replace { segments } = &r.edits[0] else { panic!() };
        let ids: Vec<&str> = segments.iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["accroche", "accroche-2", "credits-2"]);
    }

    #[test]
    fn loose_shots_are_read() {
        let raw = vec![json!({"op": "replace", "segments": [
            {"id": "a", "text": "Un.", "visual": {"type": "chiffre", "value": "8 100", "suffix": " hab."}},
            {"id": "b", "text": "Deux.", "visual": {"type": "graphique", "data": {"Afrique": 2140, "Asie": "2290"}}},
            {"id": "c", "text": "Trois.", "visual": {"type": "image", "src": "media/tour.jpg"}},
        ]})];
        let r = resolve_edits(&capsule(), &raw);
        let StudioEdit::Replace { segments } = &r.edits[0] else { panic!() };
        assert_eq!(segments[0]["visual"]["value"], json!(8100));
        assert_eq!(
            segments[1]["visual"]["data"],
            json!([{"label": "Afrique", "value": 2140}, {"label": "Asie", "value": 2290}])
        );
        assert_eq!(segments[2]["visual"]["src"], "tour.jpg");
        let off = resolve_edits(&capsule(), &[json!({"op": "update", "id": "idee", "fields": {"visual": null}})]);
        assert_eq!(
            serde_json::to_value(&off.edits).unwrap(),
            json!([{"op": "update", "id": "idee", "fields": {"visual": null}}])
        );
    }

    #[test]
    fn shots_without_text_are_read() {
        let raw = vec![json!({"op": "replace", "segments": [
            {"id": "a", "text": "Un.", "visual": {"type": "Dégradé", "colors": "#000000, #ffffff", "angle": "90"}},
            {"id": "b", "text": "Deux.", "visual": {"type": "motif", "pattern": "Cercles", "speed": "2"}},
        ]})];
        let r = resolve_edits(&capsule(), &raw);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let StudioEdit::Replace { segments } = &r.edits[0] else { panic!() };
        assert_eq!(segments[0]["visual"], json!({"type": "gradient", "colors": ["#000000", "#ffffff"], "angle": 90}));
        assert_eq!(segments[1]["visual"], json!({"type": "pattern", "pattern": "rings", "speed": 2}));
    }
}
