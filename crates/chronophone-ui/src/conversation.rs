//! Assistant client (`assistant.ts`, `assistantPrefs.ts`): conversations per project (kept in this
//! browser), the streamed request, and applying or undoing a checked proposal.

use crate::api::{self, ApiResult};
use chronophone_protocol::assistant::{ApplyResult, ChatEvent, Plan, Usage};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Messages kept in the browser per project.
const KEPT: usize = 40;
/// Messages sent back to the server.
const HISTORY: usize = 12;
/// While an answer is written, it is saved at most this often (ms).
const SAVE_EVERY: f64 = 1500.0;

/// What became of a plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Applied {
    /// Applied, with the key to undo it.
    Done {
        /// Undo key.
        undo: String,
    },
    /// Applied then undone (`"undone"`).
    Undone(UndoneTag),
}

/// The `"undone"` string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndoneTag {
    /// `"undone"`.
    #[serde(rename = "undone")]
    Undone,
}

/// A message of the conversation, as the TypeScript UI keeps it in `localStorage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// `user` or `assistant`.
    pub role: String,
    /// Text (the model's answer, with its blocks).
    pub content: String,
    /// Short label shown instead of a long generated prompt (quick actions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// Model that answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Tokens and cost, once the answer is done (`null` when not reported).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "reported")]
    #[allow(
        clippy::option_option,
        reason = "absent (not done) and null (not reported) differ, as in the TypeScript UI"
    )]
    pub usage: Option<Option<Usage>>,
    /// Failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Shown while waiting (retry, continuation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notices: Option<Vec<String>>,
    /// Automatic correction rounds: the errors sent back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repairs: Option<Vec<Vec<String>>>,
    /// Checked proposal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
    /// Errors left after the corrections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Vec<String>>,
    /// Applied, or applied then undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<Applied>,
    /// Being written, or cut before its end: can be resumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<bool>,
}

/// A present `usage`, `null` included.
#[allow(clippy::option_option, reason = "see `Message::usage`")]
fn reported<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Usage>>, D::Error> {
    Option::<Usage>::deserialize(d).map(Some)
}

impl Message {
    fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_owned(),
            content: content.into(),
            display: None,
            model: None,
            usage: None,
            error: None,
            notices: None,
            repairs: None,
            plan: None,
            invalid: None,
            applied: None,
            partial: None,
        }
    }

    /// Still being written or cut.
    pub fn is_partial(&self) -> bool {
        self.partial == Some(true)
    }
}

/// A project's conversation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Conversation {
    /// Messages, oldest first.
    pub messages: Vec<Message>,
    /// An answer is being received.
    pub streaming: bool,
}

thread_local! {
    static CONVERSATIONS: RefCell<HashMap<String, RwSignal<Conversation>>> = RefCell::new(HashMap::new());
    static CONTROLLERS: RefCell<HashMap<String, web_sys::AbortController>> = RefCell::new(HashMap::new());
    static SAVED_AT: RefCell<f64> = const { RefCell::new(0.0) };
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

fn key(project: &str) -> String {
    format!("studio.chat.{project}")
}

/// The conversation of `project` (loaded from this browser the first time).
pub fn conversation(project: &str) -> RwSignal<Conversation> {
    CONVERSATIONS.with(|c| {
        *c.borrow_mut().entry(project.to_owned()).or_insert_with(|| {
            // private window or blocked storage: start empty
            let messages = storage()
                .and_then(|s| s.get_item(&key(project)).ok().flatten())
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            crate::store::global(|| RwSignal::new(Conversation { messages, streaming: false }))
        })
    })
}

fn update(project: &str, f: impl FnOnce(&mut Conversation)) {
    let c = conversation(project);
    c.update(f);
    let now = js_sys::Date::now();
    // saved while an answer is written too: a reload or a crash keeps what was received
    let due = c.with_untracked(|c| !c.streaming || now - SAVED_AT.with(|s| *s.borrow()) > SAVE_EVERY);
    if due {
        SAVED_AT.with(|s| *s.borrow_mut() = now);
        let text = c.with_untracked(|c| {
            let from = c.messages.len().saturating_sub(KEPT);
            serde_json::to_string(&c.messages[from..]).unwrap_or_default()
        });
        // storage full or blocked: the conversation stays in memory
        if let Some(s) = storage() {
            let _ = s.set_item(&key(project), &text);
        }
    }
}

fn patch_last(project: &str, f: impl FnOnce(&mut Message)) {
    update(project, |c| {
        if let Some(m) = c.messages.last_mut() {
            f(m);
        }
    });
}

/// Starts a new conversation.
pub fn clear(project: &str) {
    stop(project);
    update(project, |c| *c = Conversation::default());
}

/// Stops the answer being received.
pub fn stop(project: &str) {
    if let Some(c) = CONTROLLERS.with(|c| c.borrow_mut().remove(project)) {
        c.abort();
    }
}

// ---------------------------------------------------------------------------------------------
// preferences

/// Key of the model picked in this browser.
pub const MODEL_KEY: &str = "studio.ai.model";
/// Key of the web search picked in this browser.
pub const WEB_KEY: &str = "studio.ai.web";

/// Search providers: label and what it costs.
pub const SEARCH: [(&str, &str, &str); 3] = [
    (
        "openrouter",
        "OpenRouter",
        "Greffon web d’OpenRouter : environ 0,02 $ de plus par question, parfois plus selon le modèle.",
    ),
    ("brave", "Brave Search", "API Brave Search (clé BRAVE_API_KEY) : offre gratuite limitée par mois."),
    ("tavily", "Tavily", "API Tavily (clé TAVILY_API_KEY) : crédits gratuits chaque mois."),
];

/// The model picked in this browser, if any (else the server's default).
pub fn model_pref() -> Option<String> {
    storage().and_then(|s| s.get_item(MODEL_KEY).ok().flatten())
}

/// The web search picked in this browser, if any (off by default: searches are billed).
pub fn web_pref() -> Option<String> {
    let v = storage().and_then(|s| s.get_item(WEB_KEY).ok().flatten())?;
    // « 1 » was the on/off box of 1.6.0
    if v == "1" {
        return Some("openrouter".to_owned());
    }
    SEARCH.iter().any(|(p, ..)| *p == v).then_some(v)
}

/// Remembers a preference (`None`: forgets it).
pub fn set_pref(key: &str, value: Option<&str>) {
    // kept for this page only when storage is off
    if let Some(s) = storage() {
        let _ = match value {
            Some(v) => s.set_item(key, v),
            None => s.remove_item(key),
        };
    }
}

// ---------------------------------------------------------------------------------------------
// sending

/// How a message is sent.
#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    /// Model; the server's default otherwise.
    pub model: Option<String>,
    /// Search the web first, with this provider.
    pub web: Option<String>,
    /// Screen.
    pub step: Option<String>,
    /// Segment the request is about.
    pub segment: Option<String>,
    /// Label shown instead of the prompt.
    pub display: Option<String>,
}

/// Sends a user message and streams the answer into the conversation.
pub fn send(project: &str, content: &str, opts: SendOptions) {
    if conversation(project).with_untracked(|c| c.streaming) {
        return;
    }
    let mut user = Message::new("user", content);
    user.display.clone_from(&opts.display);
    let mut answer = Message::new("assistant", "");
    answer.partial = Some(true);
    update(project, |c| {
        c.messages.push(user);
        c.messages.push(answer);
        c.streaming = true;
    });
    let sent = conversation(project).with_untracked(|c| c.messages[..c.messages.len() - 1].to_vec());
    let project = project.to_owned();
    spawn_local(async move { stream(&project, &sent, &opts, false).await });
}

/// Continues the last answer where it stopped: what was received is kept, the model writes the rest.
pub fn resume(project: &str, opts: SendOptions) {
    let ok = conversation(project)
        .with_untracked(|c| !c.streaming && c.messages.last().is_some_and(|m| m.role == "assistant" && m.is_partial()));
    if !ok {
        return;
    }
    update(project, |c| {
        if let Some(m) = c.messages.last_mut() {
            m.error = None;
        }
        c.streaming = true;
    });
    let sent = conversation(project).with_untracked(|c| c.messages.clone());
    let project = project.to_owned();
    spawn_local(async move { stream(&project, &sent, &opts, true).await });
}

/// What is sent to the server: the last messages, with the fate of earlier proposals.
pub fn history(messages: &[Message]) -> Vec<Value> {
    let kept: Vec<&Message> = messages.iter().filter(|m| m.error.is_none() || !m.content.is_empty()).collect();
    kept[kept.len().saturating_sub(HISTORY)..]
        .iter()
        .map(|m| {
            let mut v = json!({"role": m.role, "content": m.content});
            if m.role == "assistant" && m.plan.is_some() {
                v["outcome"] = json!(match m.applied {
                    Some(Applied::Undone(_)) => "undone",
                    Some(Applied::Done { .. }) => "applied",
                    None => "pending",
                });
            }
            v
        })
        .collect()
}

/// The request body.
pub fn chat_body(project: &str, messages: &[Message], opts: &SendOptions, resuming: bool) -> Value {
    let mut body = json!({"project": project, "messages": history(messages)});
    if let Some(m) = opts.model.as_deref().filter(|m| !m.is_empty()) {
        body["model"] = json!(m);
    }
    if opts.step.is_some() || opts.segment.is_some() {
        let mut focus = serde_json::Map::new();
        if let Some(s) = &opts.step {
            focus.insert("step".into(), json!(s));
        }
        if let Some(s) = &opts.segment {
            focus.insert("segment".into(), json!(s));
        }
        body["focus"] = Value::Object(focus);
    }
    if resuming {
        body["resume"] = json!(true);
    }
    if let Some(w) = opts.web.as_deref().filter(|_| !resuming) {
        body["web"] = json!(w);
    }
    body
}

/// Applies an event of the stream to the answer being written.
pub fn apply_event(m: &mut Message, e: ChatEvent) {
    match e {
        ChatEvent::Start { model } | ChatEvent::Model { model } => m.model = Some(model),
        ChatEvent::Delta { text } => m.content.push_str(&text),
        ChatEvent::Notice { message } => m.notices.get_or_insert_with(Vec::new).push(message),
        ChatEvent::Repair { errors, .. } => {
            // the correction is appended to the same answer, after a separator
            m.content.push_str("\n\n");
            m.repairs.get_or_insert_with(Vec::new).push(errors);
        }
        ChatEvent::Plan { plan } => m.plan = Some(plan),
        ChatEvent::Invalid { errors } => m.invalid = Some(errors),
        ChatEvent::Done { usage } => {
            m.usage = Some(usage);
            m.partial = None;
        }
        ChatEvent::Error { message } => m.error = Some(message),
    }
}

/// Splits the complete frames off `buffer` and reads their events.
pub fn take_events(buffer: &mut Vec<u8>) -> Vec<ChatEvent> {
    let mut out = Vec::new();
    while let Some(sep) = buffer.windows(2).position(|w| w == b"\n\n") {
        let frame: Vec<u8> = buffer.drain(..sep + 2).collect();
        let frame = String::from_utf8_lossy(&frame[..sep]);
        if let Some(data) = frame.strip_prefix("data: ")
            && let Ok(e) = serde_json::from_str(data)
        {
            out.push(e);
        }
    }
    out
}

fn js_message(e: &JsValue) -> String {
    e.dyn_ref::<js_sys::Error>().map_or_else(|| format!("{e:?}"), |e| String::from(e.message()))
}

async fn stream(project: &str, messages: &[Message], opts: &SendOptions, resuming: bool) {
    let Ok(controller) = web_sys::AbortController::new() else { return };
    let signal = controller.signal();
    CONTROLLERS.with(|c| c.borrow_mut().insert(project.to_owned(), controller));
    let body = chat_body(project, messages, opts, resuming);
    if let Err(message) = read_stream(project, &body, &signal).await
        && !signal.aborted()
    {
        patch_last(project, |m| m.error = Some(message));
    }
    CONTROLLERS.with(|c| c.borrow_mut().remove(project));
    update(project, |c| c.streaming = false);
}

async fn read_stream(project: &str, body: &Value, signal: &web_sys::AbortSignal) -> Result<(), String> {
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    let headers = web_sys::Headers::new().map_err(|e| js_message(&e))?;
    headers.set("content-type", "application/json").map_err(|e| js_message(&e))?;
    init.set_headers(&headers);
    init.set_body(&JsValue::from_str(&body.to_string()));
    init.set_signal(Some(signal));
    let window = web_sys::window().ok_or("pas de fenêtre")?;
    let res: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init("/api/ai/chat", &init))
        .await
        .and_then(JsCast::dyn_into)
        .map_err(|e| js_message(&e))?;
    let reader = match res.body() {
        Some(b) if res.ok() => b.get_reader().unchecked_into::<web_sys::ReadableStreamDefaultReader>(),
        _ => {
            let text = match res.text() {
                Ok(p) => JsFuture::from(p).await.ok().and_then(|t| t.as_string()).unwrap_or_default(),
                Err(_) => String::new(),
            };
            let err = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| res.status_text());
            return Err(err);
        }
    };
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(|e| js_message(&e))?;
        let done = js_sys::Reflect::get(&chunk, &"done".into()).ok().and_then(|d| d.as_bool()).unwrap_or(true);
        if done {
            return Ok(());
        }
        if let Ok(value) = js_sys::Reflect::get(&chunk, &"value".into()) {
            buffer.extend(js_sys::Uint8Array::new(&value).to_vec());
        }
        for e in take_events(&mut buffer) {
            patch_last(project, |m| apply_event(m, e));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// applying

fn set_applied(project: &str, index: usize, applied: Applied) {
    update(project, |c| {
        if let Some(m) = c.messages.get_mut(index) {
            m.applied = Some(applied);
        }
    });
}

/// Writes a checked plan to the project; `update` then queues voices, music and a draft render.
pub async fn apply_plan(project: &str, index: usize, plan: &Plan, update: bool) -> ApiResult<ApplyResult> {
    let scenes: Vec<Value> = plan.scenes.iter().map(|s| json!({"id": s.id, "code": s.code})).collect();
    let body = json!({"project": project, "plan": {"edits": plan.edits, "scenes": scenes}, "update": update});
    let result: ApplyResult = api::post("/api/ai/apply", &body).await?;
    set_applied(project, index, Applied::Done { undo: result.undo.clone() });
    Ok(result)
}

/// Puts the files back as they were before the plan.
pub async fn undo_plan(project: &str, index: usize, undo: &str) -> ApiResult<()> {
    let _: Value = api::post("/api/ai/undo", &json!({"project": project, "undo": undo})).await?;
    set_applied(project, index, Applied::Undone(UndoneTag::Undone));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_read_what_the_typescript_ui_saved() {
        let saved = r#"[{"role":"user","content":"Relis","display":"Relire"},{"role":"assistant","content":"Ok","model":"m","usage":null,"plan":{"edits":[],"scenes":[],"warnings":[],"dropped":[]},"applied":"undone"},{"role":"assistant","content":"x","applied":{"undo":"k"},"partial":true}]"#;
        let m: Vec<Message> = serde_json::from_str(saved).unwrap();
        assert_eq!(m[0].display.as_deref(), Some("Relire"));
        assert_eq!(m[1].usage, Some(None));
        assert_eq!(m[1].applied, Some(Applied::Undone(UndoneTag::Undone)));
        assert_eq!(m[2].applied, Some(Applied::Done { undo: "k".into() }));
        assert_eq!(serde_json::to_string(&m).unwrap(), saved);
        let h = history(&m);
        assert_eq!(h[1], json!({"role": "assistant", "content": "Ok", "outcome": "undone"}));
        assert!(h[2].get("outcome").is_none());
    }

    #[test]
    fn frames_are_read_as_they_arrive() {
        let mut buffer = b"data: {\"type\":\"delta\",\"text\":\"Bon\"}\n\ndata: {\"type\":\"de".to_vec();
        let first = take_events(&mut buffer);
        assert_eq!(first, [ChatEvent::Delta { text: "Bon".into() }]);
        buffer.extend(b"lta\",\"text\":\"jour\"}\n\n");
        let mut m = Message::new("assistant", "");
        m.partial = Some(true);
        for e in first.into_iter().chain(take_events(&mut buffer)) {
            apply_event(&mut m, e);
        }
        apply_event(&mut m, ChatEvent::Repair { round: 1, errors: vec!["x".into()] });
        apply_event(&mut m, ChatEvent::Done { usage: None });
        assert_eq!(m.content, "Bonjour\n\n");
        assert!(!m.is_partial() && buffer.is_empty());
    }

    #[test]
    fn the_body_says_only_what_is_set() {
        let opts = SendOptions { web: Some("brave".into()), step: Some("ecrire".into()), ..SendOptions::default() };
        let b = chat_body("p", &[Message::new("user", "q")], &opts, false);
        assert_eq!(
            b,
            json!({"project": "p", "messages": [{"role": "user", "content": "q"}], "focus": {"step": "ecrire"}, "web": "brave"})
        );
        let b = chat_body("p", &[], &opts, true);
        assert_eq!(b["resume"], true);
        assert!(b.get("web").is_none());
    }
}
