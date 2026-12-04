//! The assistant's conversations (`conversation.rs` of the web UI): one per project, kept on
//! disk under the user's data folder (same JSON as the web UI kept in the browser), answered by
//! `chronophone-ai` in this process, and the preferences (model, web search) in the user's
//! configuration folder.

use chronophone_protocol::assistant::{CHAT_REQUEST, ChatEvent, ChatRequest, Plan, Usage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Messages kept per project.
const KEPT: usize = 40;
/// Messages sent back to the model.
const HISTORY: usize = 12;
/// While an answer is written, it is saved at most this often.
const SAVE_EVERY: Duration = Duration::from_millis(1500);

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

/// A message of the conversation, as the web UI keeps it (same JSON).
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
    #[allow(clippy::option_option, reason = "absent (not done) and null (not reported) differ, as in the web UI")]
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
    /// A message of `role`.
    pub fn new(role: &str, content: impl Into<String>) -> Self {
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

/// `$XDG_<kind>_HOME/chronophone`, else `~/<fallback>/chronophone`.
fn xdg(kind: &str, fallback: &str) -> Option<PathBuf> {
    let base = std::env::var_os(format!("XDG_{kind}_HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))?;
    Some(base.join("chronophone"))
}

fn conversation_file(project: &str) -> Option<PathBuf> {
    // the tests never touch the user's folders
    if cfg!(test) {
        return None;
    }
    xdg("DATA", ".local/share").map(|d| d.join("conversations").join(format!("{project}.json")))
}

/// Writes `text` to `path` through a temporary file, so a crash never leaves half a file.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// The user's choices for the assistant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    /// Model; the default one otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Web search provider (off by default: searches are billed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
}

impl Prefs {
    fn file() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        xdg("CONFIG", ".config").map(|d| d.join("app.json"))
    }

    /// The saved choices.
    pub fn load() -> Self {
        let mut p: Self = Self::file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        p.web = p.web.filter(|w| SEARCH.iter().any(|(id, ..)| id == w));
        p
    }

    /// Saves them (a failure keeps them for this session).
    pub fn save(&self) {
        if let Some(f) = Self::file() {
            let _ = write_atomic(&f, &serde_json::to_string_pretty(self).unwrap_or_default());
        }
    }
}

/// A project's conversation.
pub struct Conversation {
    project: String,
    /// Messages, oldest first.
    pub messages: Vec<Message>,
    events: Option<mpsc::Receiver<ChatEvent>>,
    cancel: Option<CancellationToken>,
    saved_at: Instant,
}

impl Conversation {
    /// The conversation of `project`, as saved.
    pub fn load(project: &str) -> Self {
        let messages = conversation_file(project)
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { project: project.to_owned(), messages, events: None, cancel: None, saved_at: Instant::now() }
    }

    /// An answer is being received.
    pub fn streaming(&self) -> bool {
        self.events.is_some()
    }

    fn save(&mut self) {
        self.saved_at = Instant::now();
        let from = self.messages.len().saturating_sub(KEPT);
        let text = serde_json::to_string(&self.messages[from..]).unwrap_or_default();
        // a disk that refuses keeps the conversation in memory
        if let Some(f) = conversation_file(&self.project) {
            let _ = write_atomic(&f, &text);
        }
    }

    /// Records what became of the plan of message `index`.
    pub fn set_applied(&mut self, index: usize, applied: Applied) {
        if let Some(m) = self.messages.get_mut(index) {
            m.applied = Some(applied);
            self.save();
        }
    }

    /// Starts a new conversation.
    pub fn clear(&mut self) {
        self.stop();
        self.messages.clear();
        self.save();
    }

    /// Stops the answer being received.
    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.events = None;
        self.save();
    }

    /// Takes the events received; true when something changed.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.events else { return false };
        let mut changed = false;
        let mut ended = false;
        loop {
            match rx.try_recv() {
                Ok(e) => {
                    if let Some(m) = self.messages.last_mut() {
                        apply_event(m, e);
                    }
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            self.events = None;
            self.cancel = None;
            self.save();
        } else if changed && self.saved_at.elapsed() > SAVE_EVERY {
            // saved while an answer is written too: a crash keeps what was received
            self.save();
        }
        changed || ended
    }

    /// Sends a user message and streams the answer into the conversation.
    pub fn send(&mut self, services: &crate::services::Services, content: &str, opts: &SendOptions) {
        if self.streaming() {
            return;
        }
        let mut user = Message::new("user", content);
        user.display.clone_from(&opts.display);
        let mut answer = Message::new("assistant", "");
        answer.partial = Some(true);
        self.messages.push(user);
        let sent = self.messages.clone();
        self.messages.push(answer);
        self.start(services, &sent, opts, false);
    }

    /// Continues the last answer where it stopped: what was received is kept.
    pub fn resume(&mut self, services: &crate::services::Services, opts: &SendOptions) {
        let ok = !self.streaming() && self.messages.last().is_some_and(|m| m.role == "assistant" && m.is_partial());
        if !ok {
            return;
        }
        if let Some(m) = self.messages.last_mut() {
            m.error = None;
        }
        let sent = self.messages.clone();
        self.start(services, &sent, opts, true);
    }

    fn start(&mut self, services: &crate::services::Services, sent: &[Message], opts: &SendOptions, resuming: bool) {
        self.save();
        let fail = |this: &mut Self, message: String| {
            if let Some(m) = this.messages.last_mut() {
                m.error = Some(message);
            }
            this.save();
        };
        if !chronophone_ai::openrouter::available() {
            fail(self, NO_KEY.to_owned());
            return;
        }
        let body = chat_body(&self.project, sent, opts, resuming);
        let request: ChatRequest = match chronophone_protocol::parse(&CHAT_REQUEST, &body) {
            Ok(r) => r,
            Err(issues) => {
                fail(self, issues.iter().map(|i| i.message.clone()).collect::<Vec<_>>().join(" ; "));
                return;
            }
        };
        let dir = match crate::services::project_dir(&services.root, &self.project) {
            Ok(d) => d,
            Err(e) => {
                fail(self, e);
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        let cancel = CancellationToken::new();
        let (token, waker) = (cancel.clone(), services.waker.clone());
        services.runtime.spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || {
                chronophone_core::project::load_project(&chronophone_core::js::path::text(&dir))
            })
            .await;
            let project = match loaded {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => {
                    let _ = tx.send(ChatEvent::Error { message: e.to_string() });
                    waker.wake();
                    return;
                }
                Err(e) => {
                    let _ = tx.send(ChatEvent::Error { message: e.to_string() });
                    waker.wake();
                    return;
                }
            };
            let (atx, mut arx) = tokio::sync::mpsc::unbounded_channel();
            let answer = tokio::spawn(chronophone_ai::chat::stream_chat(project, request, token, atx));
            while let Some(e) = arx.recv().await {
                if tx.send(e).is_err() {
                    break;
                }
                waker.wake();
            }
            let _ = answer.await;
            // the sender drops here: the window sees the end
            drop(tx);
            waker.wake();
        });
        self.events = Some(rx);
        self.cancel = Some(cancel);
    }
}

/// The answer without a key.
pub const NO_KEY: &str =
    "pas de clé OpenRouter : relancer `chronophone app` depuis un terminal où OPENROUTER_API_KEY est définie";

/// Search providers: id, label and what it costs.
pub const SEARCH: [(&str, &str, &str); 3] = [
    (
        "openrouter",
        "OpenRouter",
        "Greffon web d’OpenRouter : environ 0,02 $ de plus par question, parfois plus selon le modèle.",
    ),
    ("brave", "Brave Search", "API Brave Search (clé BRAVE_API_KEY) : offre gratuite limitée par mois."),
    ("tavily", "Tavily", "API Tavily (clé TAVILY_API_KEY) : crédits gratuits chaque mois."),
];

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

/// What is sent to the model: the last messages, with the fate of earlier proposals.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_read_what_the_web_ui_saved() {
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
    fn events_build_the_answer() {
        let mut m = Message::new("assistant", "");
        m.partial = Some(true);
        apply_event(&mut m, ChatEvent::Delta { text: "Bon".into() });
        apply_event(&mut m, ChatEvent::Delta { text: "jour".into() });
        apply_event(&mut m, ChatEvent::Repair { round: 1, errors: vec!["x".into()] });
        apply_event(&mut m, ChatEvent::Done { usage: None });
        assert_eq!(m.content, "Bonjour\n\n");
        assert!(!m.is_partial());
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
