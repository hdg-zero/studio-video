//! The assistant's part of the contract (`ai/blocks.ts`, `ai/edits.ts` and the assistant types of
//! `ui/protocol.ts`): the answer format, capsule edits, the checked plan, the chat events and the
//! request schemas. Pure functions only: the web front-end uses them too.
//!
//! An answer is free text with fenced blocks the studio understands:
//!
//! ```text
//! ```studio-edits        {"edits": [...]}            changes to capsule.json
//! ```scene:<id>          full scenes/<id>.rs          new or rewritten scene
//! ```scene-patch:<id>    SEARCH/REPLACE pairs         small change to an existing scene
//! ```
//!
//! Models do not always follow it to the letter: a ```` ```json ```` block holding `{"edits": …}`
//! and a ```` ```rust ```` block holding `define_scene("<id>"` are read as the blocks they
//! obviously are.

use chronophone_core::capsule::{MOODS, is_segment_id};
use chronophone_core::schema::{Pattern, Schema, StrCheck, array, def, opt, req, string};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::LazyLock;

// ---------------------------------------------------------------------------------------------
// Answer format

/// A part of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Prose.
    Text(String),
    /// A code block the studio does not apply.
    Code {
        /// Language of the fence.
        lang: String,
        /// Content.
        code: String,
        /// Closed (false while it is being written, or when the answer was cut).
        complete: bool,
    },
    /// A `studio-edits` block.
    Edits {
        /// JSON text.
        body: String,
        /// Closed.
        complete: bool,
    },
    /// A full scene file.
    Scene {
        /// Segment id.
        id: String,
        /// Content.
        code: String,
        /// Closed.
        complete: bool,
    },
    /// SEARCH/REPLACE pairs for a scene.
    Patch {
        /// Segment id.
        id: String,
        /// The pairs.
        body: String,
        /// Closed.
        complete: bool,
    },
}

impl Part {
    /// A block the studio applies (edits, scene, patch).
    pub fn is_block(&self) -> bool {
        matches!(self, Self::Edits { .. } | Self::Scene { .. } | Self::Patch { .. })
    }

    /// Whether the block is closed (text is always complete).
    pub fn complete(&self) -> bool {
        match self {
            Self::Text(_) => true,
            Self::Code { complete, .. }
            | Self::Edits { complete, .. }
            | Self::Scene { complete, .. }
            | Self::Patch { complete, .. } => *complete,
        }
    }
}

/// Start of each line of `s`.
fn line_starts(s: &str, from: usize) -> impl Iterator<Item = usize> + '_ {
    let first = (from == 0 || s.as_bytes().get(from - 1) == Some(&b'\n')).then_some(from);
    first
        .into_iter()
        .chain(s[from..].match_indices('\n').map(move |(i, _)| from + i + 1).filter(move |&i| i <= s.len()))
}

/// End of the closing fence that starts at `at` (```` ``` ```` then spaces or tabs to the end of
/// the line), if the line is one.
fn closing_fence(s: &str, at: usize) -> Option<usize> {
    let rest = s[at..].strip_prefix("```")?;
    let line = rest.split('\n').next().unwrap_or_default();
    line.chars().all(|c| c == ' ' || c == '\t').then(|| at + 3 + line.len())
}

/// `scenes/Idee.rs` → `idee` (what the model writes after `scene:` varies).
fn scene_id(raw: &str) -> String {
    let t = raw.trim();
    let t = t.rsplit('/').next().unwrap_or(t);
    let t = [".rs", ".ts", ".js"].iter().find_map(|x| t.strip_suffix(x)).unwrap_or(t);
    t.to_lowercase()
}

/// `studio-edits`, `scene-patch:<id>`, `scene:<id>` (case and separator loose): the kind and the id.
fn fence_tag(lang: &str) -> Option<(&'static str, String)> {
    let lower = lang.to_lowercase();
    let sep = |s: &str| s.strip_prefix(['-', '_', ' ']).unwrap_or(s).to_owned();
    let (kind, rest) = if let Some(r) =
        lower.strip_prefix("studio").and_then(|r| sep(r).strip_prefix("edits").map(str::to_owned))
    {
        ("studioedits", r)
    } else if let Some(r) = lower.strip_prefix("scene").and_then(|r| sep(r).strip_prefix("patch").map(str::to_owned)) {
        ("scenepatch", r)
    } else {
        ("scene", lower.strip_prefix("scene")?.to_owned())
    };
    // the id keeps the original case until `scene_id` lowers it
    let original = &lang[lang.len() - rest.len()..];
    let rest = original.trim_start();
    if rest.is_empty() {
        return Some((kind, String::new()));
    }
    let id = rest.strip_prefix(':')?.trim_start();
    Some((kind, scene_id(id)))
}

/// The id a Rust scene declares: `define_scene("<id>"`.
pub fn declared_scene(code: &str) -> Option<&str> {
    let mut rest = code;
    while let Some(i) = rest.find("define_scene(") {
        let after = rest[i + "define_scene(".len()..].trim_start();
        if let Some(lit) = after.strip_prefix('"')
            && let Some(end) = lit.find('"').filter(|&e| e > 0)
        {
            return Some(&lit[..end]);
        }
        rest = &rest[i + 1..];
    }
    None
}

/// Splits an answer (possibly still streaming) into text, code and studio blocks.
pub fn parse_answer(content: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut last = 0;
    let mut pos = 0;
    while pos < content.len() {
        // the next fence opening at the start of a line, its info string free of backticks
        let opening = line_starts(content, pos).find_map(|ls| {
            let info_line = content[ls..].strip_prefix("```")?;
            let nl = info_line.find('\n')?;
            let info = &info_line[..nl];
            (!info.contains('`')).then_some((ls, info, ls + 3 + nl + 1))
        });
        let Some((start, info, body_start)) = opening else { break };
        let close = line_starts(content, body_start).find_map(|l| closing_fence(content, l).map(|end| (l, end)));
        let (body, end, complete) = match close {
            Some((l, end)) => (&content[body_start..l], end, true),
            None => (&content[body_start..], content.len(), false),
        };
        if start > last {
            parts.push(Part::Text(content[last..start].to_owned()));
        }
        last = end;
        pos = end.max(start + 1);
        let lang = info.trim();
        let body = body.to_owned();
        let part = match fence_tag(lang) {
            Some(("studioedits", _)) => Part::Edits { body, complete },
            Some(("scenepatch", id)) if !id.is_empty() => Part::Patch { id, body, complete },
            Some(("scene", id)) if !id.is_empty() => Part::Scene { id, code: body, complete },
            _ if matches!(lang.to_lowercase().as_str(), "json" | "json5")
                && body.trim_start().strip_prefix('{').is_some_and(|r| {
                    r.trim_start().starts_with("\"edits\"")
                        && r.trim_start()["\"edits\"".len()..].trim_start().starts_with(':')
                }) =>
            {
                Part::Edits { body, complete }
            }
            _ if matches!(lang.to_lowercase().as_str(), "" | "rust" | "rs") && body.contains("define_scene(") => {
                match declared_scene(&body) {
                    Some(id) => Part::Scene { id: id.to_owned(), code: body, complete },
                    None => Part::Code { lang: lang.to_owned(), code: body, complete },
                }
            }
            _ => Part::Code { lang: lang.to_owned(), code: body, complete },
        };
        parts.push(part);
    }
    if last < content.len() {
        parts.push(Part::Text(content[last..].to_owned()));
    }
    parts.retain(|p| !matches!(p, Part::Text(t) if t.trim().is_empty()));
    parts
}

/// What became of an earlier answer's proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Validated and applied.
    Applied,
    /// Not applied.
    #[default]
    Pending,
    /// Applied, then undone.
    Undone,
}

/// An earlier answer as sent back to the model: its blocks are replaced by a one-line summary
/// (the current files and capsule are in the system prompt anyway).
pub fn compact_answer(content: &str, outcome: Outcome) -> String {
    let state = match outcome {
        Outcome::Applied => "validé et appliqué",
        Outcome::Pending => "non appliqué",
        Outcome::Undone => "appliqué puis annulé",
    };
    parse_answer(content)
        .iter()
        .map(|p| match p {
            Part::Text(t) => t.trim().to_owned(),
            Part::Code { lang, .. } => {
                format!("[bloc {} omis]", if lang.is_empty() { "de code" } else { lang })
            }
            Part::Edits { .. } => format!("[bloc studio-edits, {state}]"),
            Part::Scene { id, .. } => format!("[scenes/{id}.rs complet, {state}]"),
            Part::Patch { id, .. } => format!("[retouche de scenes/{id}.rs, {state}]"),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

// ---------------------------------------------------------------------------------------------
// Capsule edits

/// One change to capsule.json. Segments and shots are JSON objects, their keys in the order
/// they were written (the capsule keeps it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum StudioEdit {
    /// Changes some fields of a segment (`visual: null` removes its shot).
    Update {
        /// Segment.
        id: String,
        /// Fields.
        fields: Map<String, Value>,
    },
    /// Inserts a segment after `after` (`null`: first).
    Insert {
        /// Anchor.
        after: Option<String>,
        /// The segment.
        segment: Map<String, Value>,
    },
    /// Removes a segment.
    Remove {
        /// Segment.
        id: String,
    },
    /// Moves a segment after `after` (`null`: first).
    Move {
        /// Segment.
        id: String,
        /// Anchor.
        after: Option<String>,
    },
    /// Sets a setting (see [`is_settable`]).
    Set {
        /// Dotted path.
        path: String,
        /// Value.
        #[serde(default, skip_serializing_if = "Value::is_null")]
        value: Value,
    },
    /// The whole narration at once.
    Replace {
        /// The segments.
        segments: Vec<Map<String, Value>>,
    },
}

impl StudioEdit {
    /// The operation's name.
    pub fn op(&self) -> &'static str {
        match self {
            Self::Update { .. } => "update",
            Self::Insert { .. } => "insert",
            Self::Remove { .. } => "remove",
            Self::Move { .. } => "move",
            Self::Set { .. } => "set",
            Self::Replace { .. } => "replace",
        }
    }

    /// The narration text it writes, if any (shown on the validation card).
    pub fn segment_text(&self) -> Option<&str> {
        match self {
            Self::Update { fields, .. } => fields.get("text").and_then(Value::as_str),
            Self::Insert { segment, .. } => segment.get("text").and_then(Value::as_str),
            _ => None,
        }
    }
}

/// Settings the assistant may change with `set` (the rest stays under the user's control).
pub fn is_settable(path: &str) -> bool {
    matches!(path, "title" | "kicker" | "closingLine" | "credits" | "language")
        || path
            .strip_prefix("music.")
            .is_some_and(|k| matches!(k, "root" | "major" | "gain" | "duck" | "seed" | "enabled"))
        || path
            .strip_prefix("look.")
            .is_some_and(|k| matches!(k, "accent" | "background" | "bloom" | "exposure" | "fogDensity"))
}

/// Reads a `studio-edits` block (repairing common JSON slips); a message for the model otherwise.
pub fn read_edits(body: &str) -> Result<Vec<Value>, String> {
    let data = lenient_json(body).map_err(|e| format!("bloc studio-edits : JSON invalide ({e})"))?;
    match data {
        Value::Array(items) => Ok(items),
        Value::Object(mut o) => match o.shift_remove("edits") {
            Some(Value::Array(items)) => Ok(items),
            Some(other) => {
                o.insert("edits".to_owned(), other);
                read_single(o)
            }
            None => read_single(o),
        },
        _ => Err("bloc studio-edits : il faut un objet {\"edits\": [...]}".to_owned()),
    }
}

fn read_single(o: Map<String, Value>) -> Result<Vec<Value>, String> {
    if o.get("op").is_some_and(Value::is_string) {
        Ok(vec![Value::Object(o)])
    } else {
        Err("bloc studio-edits : il faut un objet {\"edits\": [...]}".to_owned())
    }
}

/// `JSON.parse`, then a second try after fixing what models get wrong in long JSON: comments,
/// trailing commas, raw line breaks in strings, unescaped quotes inside a text, missing closing
/// brackets at the very end. The first error is the one reported.
fn lenient_json(text: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(text).or_else(|first| serde_json::from_str(&repair_json(text)).map_err(|_| first))
}

fn trim_trailing_comma(out: &mut String) {
    let trimmed = out.trim_end().len();
    if out[..trimmed].ends_with(',') {
        out.truncate(trimmed - 1);
    }
}

fn repair_json(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut in_string = false;
    let mut stack: Vec<char> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            match c {
                '\\' => {
                    out.push(c);
                    if let Some(n) = chars.get(i + 1) {
                        out.push(*n);
                    }
                    i += 1;
                }
                '"' => {
                    // a quote that does not end the string (next significant character is not , : } ]) is text
                    let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                    if next.is_none_or(|n| ",:}]".contains(*n)) {
                        in_string = false;
                        out.push(c);
                    } else {
                        out.push_str("\\\"");
                    }
                }
                '\n' => out.push_str("\\n"),
                '\r' => {}
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            let end = (i + 2..chars.len().saturating_sub(1)).find(|&k| chars[k] == '*' && chars[k + 1] == '/');
            i = end.map_or(chars.len(), |e| e + 2);
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => stack.push('}'),
            '[' => stack.push(']'),
            '}' | ']' => {
                trim_trailing_comma(&mut out);
                stack.pop();
            }
            _ => {}
        }
        out.push(c);
        i += 1;
    }
    if in_string {
        out.push('"');
    }
    trim_trailing_comma(&mut out);
    out.extend(stack.iter().rev());
    out
}

/// Applies edits to a raw capsule (never mutated); a message for the model on a bad edit. Keys
/// keep their place, new ones come last, as with JavaScript's object spread.
pub fn apply_edits(capsule: &Map<String, Value>, edits: &[StudioEdit]) -> Result<Map<String, Value>, String> {
    let mut segments: Vec<Map<String, Value>> = match capsule.get("segments") {
        Some(Value::Array(list)) => list.iter().map(|s| s.as_object().cloned().unwrap_or_default()).collect(),
        _ => Vec::new(),
    };
    let mut out = capsule.clone();
    for (n, e) in edits.iter().enumerate() {
        let r#where = format!("edits[{n}] ({})", e.op());
        let index_of = |segments: &[Map<String, Value>], id: &str| {
            segments
                .iter()
                .position(|s| s.get("id").and_then(Value::as_str) == Some(id))
                .ok_or_else(|| format!("{where} : segment « {id} » introuvable"))
        };
        let position = |segments: &[Map<String, Value>], after: Option<&str>| match after {
            None => Ok(0),
            Some(a) => index_of(segments, a).map(|i| i + 1),
        };
        match e {
            StudioEdit::Update { id, fields } => {
                let i = index_of(&segments, id)?;
                let next = &mut segments[i];
                for (k, v) in fields {
                    if k == "visual" {
                        match v {
                            Value::Null => {
                                next.shift_remove("visual");
                            }
                            Value::Object(_) => {
                                next.insert(k.clone(), v.clone());
                            }
                            _ => {}
                        }
                    } else {
                        next.insert(k.clone(), v.clone());
                    }
                }
            }
            StudioEdit::Insert { after, segment } => {
                let id = segment.get("id").and_then(Value::as_str).unwrap_or_default();
                if segments.iter().any(|s| s.get("id").and_then(Value::as_str) == Some(id)) {
                    return Err(format!("{where} : le segment « {id} » existe déjà (utiliser update)"));
                }
                let at = position(&segments, after.as_deref())?;
                segments.insert(at, with_calm(segment));
            }
            StudioEdit::Remove { id } => {
                let i = index_of(&segments, id)?;
                segments.remove(i);
            }
            StudioEdit::Move { id, after } => {
                let i = index_of(&segments, id)?;
                let seg = segments.remove(i);
                let at = position(&segments, after.as_deref())?;
                segments.insert(at, seg);
            }
            StudioEdit::Replace { segments: list } => {
                if list.is_empty() {
                    return Err(format!("{where} : aucun segment fourni"));
                }
                segments = list.iter().map(with_calm).collect();
            }
            StudioEdit::Set { path, value } => {
                if !is_settable(path) {
                    return Err(format!("{where} : « {path} » ne peut pas être modifié par l'assistant"));
                }
                match path.split_once('.') {
                    None => {
                        out.insert(path.clone(), value.clone());
                    }
                    Some((head, key)) => {
                        let mut block = out.get(head).and_then(Value::as_object).cloned().unwrap_or_default();
                        block.insert(key.to_owned(), value.clone());
                        out.insert(head.to_owned(), Value::Object(block));
                    }
                }
            }
        }
    }
    out.insert("segments".to_owned(), Value::Array(segments.into_iter().map(Value::Object).collect()));
    Ok(out)
}

/// `{ mood: 'calm', ...segment }`.
fn with_calm(segment: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("mood".to_owned(), Value::from("calm"));
    for (k, v) in segment {
        m.insert(k.clone(), v.clone());
    }
    m
}

fn field_name(f: &str) -> &str {
    match f {
        "text" => "texte",
        "key" => "titre",
        "label" => "chapitre",
        "mood" => "ambiance",
        "id" => "identifiant",
        "visual" => "plan à l’écran",
        other => other,
    }
}

/// One line per edit, for the validation card.
pub fn describe_edit(e: &StudioEdit) -> String {
    let place =
        |after: &Option<String>| after.as_ref().map_or_else(|| " en tête".to_owned(), |a| format!(" après « {a} »"));
    let id_of = |s: &Map<String, Value>| s.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    match e {
        StudioEdit::Update { id, fields } => {
            format!("« {id} » : {}", fields.keys().map(|k| field_name(k)).collect::<Vec<_>>().join(", "))
        }
        StudioEdit::Insert { after, segment } => format!("nouveau segment « {} »{}", id_of(segment), place(after)),
        StudioEdit::Remove { id } => format!("supprimer « {id} »"),
        StudioEdit::Move { id, after } => format!("déplacer « {id} »{}", place(after)),
        StudioEdit::Set { path, value } => format!("{path} → {}", chronophone_core::json::stringify(value)),
        StudioEdit::Replace { segments } => format!(
            "narration remplacée : {} segments ({})",
            segments.len(),
            segments.iter().map(id_of).collect::<Vec<_>>().join(", ")
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// Plan, usage, models, chat events

/// A scene file of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedScene {
    /// Segment id.
    pub id: String,
    /// The file.
    pub code: String,
    /// The file does not exist yet.
    pub created: bool,
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
}

/// A checked proposal, as shown on the validation card and sent back to apply it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// Capsule edits.
    pub edits: Vec<StudioEdit>,
    /// Scene files.
    pub scenes: Vec<PlannedScene>,
    /// What the studio fixed by itself (identifier, mood, position…).
    pub warnings: Vec<String>,
    /// Parts left out because they still fail: the rest can be applied.
    pub dropped: Vec<String>,
}

impl Plan {
    /// Nothing to apply.
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.scenes.is_empty()
    }
}

/// Tokens and cost of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Prompt tokens read from the provider's cache.
    pub cached_tokens: u64,
    /// US dollars, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

impl Usage {
    /// Sum of two calls (an answer and its corrections).
    #[must_use]
    pub fn add(a: Option<Self>, b: Self) -> Self {
        let Some(a) = a else { return b };
        Self {
            prompt_tokens: a.prompt_tokens + b.prompt_tokens,
            completion_tokens: a.completion_tokens + b.completion_tokens,
            cached_tokens: a.cached_tokens + b.cached_tokens,
            cost: match (a.cost, b.cost) {
                (None, None) => None,
                (x, y) => Some(x.unwrap_or(0.0) + y.unwrap_or(0.0)),
            },
        }
    }
}

/// A model offered by OpenRouter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Id (`anthropic/claude-sonnet-4`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Context length (tokens).
    pub context: u64,
    /// US dollars per million prompt tokens.
    pub prompt: f64,
    /// US dollars per million completion tokens.
    pub completion: f64,
    /// Creation time (Unix seconds).
    pub created: u64,
}

/// An event of the chat stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ChatEvent {
    /// The model asked.
    Start {
        /// Model.
        model: String,
    },
    /// The model that actually answers, when it differs.
    Model {
        /// Model.
        model: String,
    },
    /// Text of the answer.
    Delta {
        /// Text.
        text: String,
    },
    /// Something to know while waiting (retry, continuation).
    Notice {
        /// Message.
        message: String,
    },
    /// The checks failed; the model is asked to correct.
    Repair {
        /// Round (1-based).
        round: u32,
        /// Errors sent back.
        errors: Vec<String>,
    },
    /// Checked proposal, ready to validate.
    Plan {
        /// The plan.
        plan: Plan,
    },
    /// Still failing after the corrections: shown, not applicable.
    Invalid {
        /// Errors.
        errors: Vec<String>,
    },
    /// The answer is complete.
    Done {
        /// Tokens and cost, when reported.
        usage: Option<Usage>,
    },
    /// The answer failed.
    Error {
        /// Message.
        message: String,
    },
}

/// A message of the conversation, as the browser sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// Text.
    pub content: String,
    /// What became of an earlier answer's proposal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
}

/// Where the user is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Focus {
    /// Screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Segment the request is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment: Option<String>,
}

/// Web search before answering: off, OpenRouter's plugin (`true`) or a named provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebChoice {
    /// `false`: none; `true`: OpenRouter.
    Flag(bool),
    /// `openrouter`, `brave` or `tavily`.
    Provider(String),
}

impl Default for WebChoice {
    fn default() -> Self {
        Self::Flag(false)
    }
}

impl WebChoice {
    /// The provider to use, if any.
    pub fn provider(&self) -> Option<&str> {
        match self {
            Self::Flag(false) => None,
            Self::Flag(true) => Some("openrouter"),
            Self::Provider(p) => Some(p),
        }
    }
}

/// `POST /api/ai/chat` body, once validated (the project is read apart, as in the TS server).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Model; the default one otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The conversation.
    pub messages: Vec<ChatMessage>,
    /// Where the user is.
    #[serde(default)]
    pub focus: Focus,
    /// The last message is an interrupted answer to continue.
    #[serde(default)]
    pub resume: bool,
    /// Web search.
    #[serde(default)]
    pub web: WebChoice,
}

/// A scene file to write, as the browser sends a plan back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneFile {
    /// Segment id.
    pub id: String,
    /// The file.
    pub code: String,
}

/// The plan as sent back to apply it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanToApply {
    /// Capsule edits.
    pub edits: Vec<StudioEdit>,
    /// Scene files.
    pub scenes: Vec<SceneFile>,
}

/// `POST /api/ai/apply` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplyRequest {
    /// Project.
    pub project: String,
    /// What to apply.
    pub plan: PlanToApply,
    /// Then bring the video up to date (voices, timeline, music, 720p draft).
    #[serde(default)]
    pub update: bool,
}

/// `POST /api/ai/undo` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoRequest {
    /// Project.
    pub project: String,
    /// Key returned by apply.
    pub undo: String,
}

/// `POST /api/ai/apply` answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplyResult {
    /// Key to undo the change.
    pub undo: String,
    /// Files written, relative to the project.
    pub files: Vec<String>,
    /// The update job, if asked.
    pub job: Option<crate::JobInfo>,
}

/// `POST /api/ai/undo` answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoResult {
    /// Files put back.
    pub files: Vec<String>,
}

/// Web search providers, in the panel's order.
pub const SEARCH_PROVIDERS: [&str; 3] = ["openrouter", "brave", "tavily"];

// ---------------------------------------------------------------------------------------------
// Request schemas (zod's, with its French messages)

const ID: Pattern = Pattern { source: "^[a-z0-9][a-z0-9_-]*$", test: is_segment_id };

fn id() -> Schema {
    string([StrCheck::Pattern(ID, "identifiant : minuscules, chiffres, - et _")])
}

fn text() -> Schema {
    string([StrCheck::MaxLen(5000)])
}

fn segment() -> Schema {
    Schema::Strict(vec![
        req("id", id()),
        req("text", text()),
        opt("mood", Schema::Enum(MOODS)),
        opt("label", text()),
        opt("key", text()),
        opt("visual", Schema::Record),
    ])
}

/// `EditSpec`: edits as the studio sends them back to apply a plan.
pub static EDIT: LazyLock<Schema> = LazyLock::new(|| {
    let op = |name: &'static str| req("op", Schema::Literal(name));
    let nullable_string = || Schema::Nullable(Box::new(string([])));
    Schema::Union {
        key: "op",
        options: vec![
            Schema::Object(vec![
                op("update"),
                req("id", string([])),
                req(
                    "fields",
                    Schema::Strict(vec![
                        opt("id", id()),
                        opt("mood", Schema::Enum(MOODS)),
                        opt("label", text()),
                        opt("key", text()),
                        opt("text", text()),
                        opt("visual", Schema::Nullable(Box::new(Schema::Record))),
                    ]),
                ),
            ]),
            Schema::Object(vec![op("insert"), req("after", nullable_string()), req("segment", segment())]),
            Schema::Object(vec![op("remove"), req("id", string([]))]),
            Schema::Object(vec![op("move"), req("id", string([])), req("after", nullable_string())]),
            Schema::Object(vec![op("set"), req("path", string([])), req("value", Schema::Any)]),
            Schema::Object(vec![op("replace"), req("segments", array(segment(), Some(1), Some(200)))]),
        ],
    }
});

/// `ChatRequestSpec` (the `project` key is read apart).
pub static CHAT_REQUEST: LazyLock<Schema> = LazyLock::new(|| {
    Schema::Object(vec![
        opt("model", string([StrCheck::MinLen(1, None)])),
        req(
            "messages",
            array(
                Schema::Object(vec![
                    req("role", Schema::Enum(&["user", "assistant"])),
                    req("content", string([StrCheck::MaxLen(200_000)])),
                    opt("outcome", Schema::Enum(&["applied", "pending", "undone"])),
                ]),
                Some(1),
                Some(200),
            ),
        ),
        def(
            "focus",
            Schema::Object(vec![
                opt("step", string([StrCheck::MaxLen(40)])),
                opt("segment", string([StrCheck::MaxLen(80)])),
            ]),
            Value::Object(Map::new()),
        ),
        def("resume", Schema::Bool, false),
        def("web", Schema::OneOf(vec![Schema::Bool, Schema::Enum(&SEARCH_PROVIDERS)]), false),
    ])
});

/// `ApplySpec`.
pub static APPLY: LazyLock<Schema> = LazyLock::new(|| {
    Schema::Object(vec![
        req("project", string([])),
        req(
            "plan",
            Schema::Object(vec![
                req("edits", array(EDIT.clone(), None, Some(300))),
                req(
                    "scenes",
                    array(
                        Schema::Object(vec![
                            req("id", string([])),
                            req("code", string([StrCheck::MinLen(1, None), StrCheck::MaxLen(500_000)])),
                        ]),
                        None,
                        Some(30),
                    ),
                ),
            ]),
        ),
        def("update", Schema::Bool, false),
    ])
});

/// zod 4's `z.uuid()`.
pub fn is_uuid(s: &str) -> bool {
    if s == "00000000-0000-0000-0000-000000000000" || s == "ffffffff-ffff-ffff-ffff-ffffffffffff" {
        return true;
    }
    let b = s.as_bytes();
    let groups = [8, 4, 4, 4, 12];
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts.iter().zip(groups).all(|(p, n)| p.len() == n && p.bytes().all(|c| c.is_ascii_hexdigit()))
        && (b'1'..=b'8').contains(&b[14])
        && matches!(b[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

/// `UndoSpec`.
pub static UNDO: LazyLock<Schema> = LazyLock::new(|| {
    Schema::Object(vec![
        req("project", string([])),
        req("undo", string([StrCheck::Pattern(Pattern { source: "uuid", test: is_uuid }, "UUID invalide")])),
    ])
});

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kinds(parts: &[Part]) -> Vec<&'static str> {
        parts
            .iter()
            .map(|p| match p {
                Part::Text(_) => "text",
                Part::Code { .. } => "code",
                Part::Edits { .. } => "edits",
                Part::Scene { .. } => "scene",
                Part::Patch { .. } => "patch",
            })
            .collect()
    }

    #[test]
    fn splits_text_studio_blocks_and_code() {
        let answer = [
            "Voici :",
            "```studio-edits",
            "{\"edits\":[{\"op\":\"remove\",\"id\":\"b\"}]}",
            "```",
            "```scene:a",
            "let s = \"```\";",
            "```",
            "```scene-patch:c",
            "<<<<<<< SEARCH",
            "x",
            "=======",
            "y",
            ">>>>>>> REPLACE",
            "```",
            "```js",
            "x()",
            "```",
            "Fin.",
        ]
        .join("\n");
        let parts = parse_answer(&answer);
        assert_eq!(kinds(&parts), ["text", "edits", "scene", "patch", "code", "text"]);
        assert_eq!(parts[2], Part::Scene { id: "a".into(), code: "let s = \"```\";\n".into(), complete: true });
        assert!(matches!(&parts[3], Part::Patch { id, complete: true, .. } if id == "c"));
    }

    #[test]
    fn a_block_being_written_is_incomplete() {
        let parts = parse_answer("Je propose :\n```studio-edits\n{\"edits\":[{\"op\":");
        assert!(matches!(parts.last(), Some(Part::Edits { complete: false, .. })));
    }

    #[test]
    fn loose_blocks_are_recognised() {
        let parts = parse_answer(
            "```json\n{ \"edits\" : []}\n```\n```rust\npub fn scene() -> SceneDef {\n    define_scene(\"neuf\", |ctx| {})\n}\n```\n```Scene-Patch: scenes/Idee.rs\nx\n```",
        );
        assert_eq!(kinds(&parts), ["edits", "scene", "patch"]);
        assert!(matches!(&parts[1], Part::Scene { id, .. } if id == "neuf"));
        assert!(matches!(&parts[2], Part::Patch { id, .. } if id == "idee"));
    }

    #[test]
    fn edits_are_read_leniently() {
        assert_eq!(read_edits("{\"edits\":[1]}").unwrap(), [json!(1)]);
        assert_eq!(read_edits("[2]").unwrap(), [json!(2)]);
        assert!(read_edits("{oops}").unwrap_err().contains("JSON invalide"));
        assert!(read_edits("{\"changes\":[]}").unwrap_err().contains("\"edits\""));
        let loose = "{\"edits\": [\n  {\"op\": \"add\", \"text\": \"Il dit \"oui\" puis\ns'en va.\"}, // note\n]}";
        assert_eq!(read_edits(loose).unwrap(), [json!({"op": "add", "text": "Il dit \"oui\" puis\ns'en va."})]);
        assert_eq!(
            read_edits("{\"edits\":[{\"op\":\"remove\",\"id\":\"a\"}").unwrap(),
            [json!({"op": "remove", "id": "a"})]
        );
    }

    fn capsule() -> Map<String, Value> {
        json!({
            "title": "Titre",
            "music": {"root": 50},
            "segments": [
                {"id": "a", "mood": "calm", "text": "Un."},
                {"id": "b", "mood": "pulse", "text": "Deux."},
                {"id": "c", "mood": "calm", "text": "Trois."},
            ],
        })
        .as_object()
        .cloned()
        .unwrap()
    }

    fn edits(v: Value) -> Vec<StudioEdit> {
        serde_json::from_value(v).unwrap()
    }

    fn ids(c: &Map<String, Value>) -> Vec<&str> {
        c["segments"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn edits_apply_without_touching_the_input() {
        let input = capsule();
        let out = apply_edits(
            &input,
            &edits(json!([
                {"op": "update", "id": "a", "fields": {"text": "Un, réécrit."}},
                {"op": "insert", "after": "a", "segment": {"id": "n", "text": "Nouveau."}},
                {"op": "move", "id": "c", "after": null},
                {"op": "remove", "id": "b"},
            ])),
        )
        .unwrap();
        assert_eq!(ids(&out), ["c", "a", "n"]);
        assert_eq!(out["segments"][1]["text"], "Un, réécrit.");
        assert_eq!(
            chronophone_core::json::stringify(&out["segments"][2]),
            r#"{"mood":"calm","id":"n","text":"Nouveau."}"#
        );
        assert_eq!(ids(&input), ["a", "b", "c"]);
        let set = apply_edits(
            &input,
            &edits(json!([{"op": "set", "path": "title", "value": "Autre"}, {"op": "set", "path": "music.major", "value": true}])),
        )
        .unwrap();
        assert_eq!(set["title"], "Autre");
        assert_eq!(set["music"], json!({"root": 50, "major": true}));
    }

    #[test]
    fn a_failing_edit_is_named() {
        let c = capsule();
        assert_eq!(
            apply_edits(&c, &edits(json!([{"op": "remove", "id": "z"}]))).unwrap_err(),
            "edits[0] (remove) : segment « z » introuvable"
        );
        let dup = edits(json!([{"op": "insert", "after": null, "segment": {"id": "a", "text": ""}}]));
        assert!(apply_edits(&c, &dup).unwrap_err().contains("existe déjà"));
        let fps = edits(json!([{"op": "set", "path": "format.fps", "value": 60}]));
        assert!(apply_edits(&c, &fps).unwrap_err().contains("ne peut pas"));
        assert_eq!(
            describe_edit(&edits(json!([{"op": "update", "id": "a", "fields": {"text": "x", "key": "y"}}]))[0]),
            "« a » : texte, titre"
        );
    }

    #[test]
    fn earlier_answers_are_compacted() {
        let answer = "Voici.\n```scene:a\nlong code\n```\n```studio-edits\n{\"edits\":[]}\n```";
        assert_eq!(
            compact_answer(answer, Outcome::Applied),
            "Voici.\n\n[scenes/a.rs complet, validé et appliqué]\n\n[bloc studio-edits, validé et appliqué]"
        );
    }

    #[test]
    fn requests_are_validated_like_zod() {
        let ok = crate::validate(
            &CHAT_REQUEST,
            &json!({"project": "x", "messages": [{"role": "user", "content": "Bonjour"}], "web": "brave"}),
        )
        .unwrap();
        assert_eq!(
            ok,
            json!({"messages": [{"role": "user", "content": "Bonjour"}], "focus": {}, "resume": false, "web": "brave"})
        );
        let bad = crate::validate(&CHAT_REQUEST, &json!({"messages": [], "web": "bing"})).unwrap_err();
        assert_eq!(bad[0].message, "Trop petit : tableau doit avoir >=1 éléments");
        assert_eq!(bad[1].path, "web");
        let r: ChatRequest = serde_json::from_value(ok).unwrap();
        assert_eq!(r.web.provider(), Some("brave"));
        let undo = crate::validate(&UNDO, &json!({"project": "x", "undo": "nope"})).unwrap_err();
        assert_eq!(undo[0].message, "UUID invalide");
        assert!(is_uuid("1b4e28ba-2fa1-41d2-883f-0016d3cca427"));
        let apply = crate::validate(
            &APPLY,
            &json!({"project": "x", "plan": {"edits": [{"op": "update", "id": "a", "fields": {"text": "x", "visual": null, "foo": 1}}], "scenes": []}}),
        )
        .unwrap_err();
        assert_eq!(apply[0].path, "plan.edits.0.fields");
        assert_eq!(apply[0].message, "Clé non reconnue : \"foo\"");
    }
}
