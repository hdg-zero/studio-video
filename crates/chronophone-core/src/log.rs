//! Leveled logger with structured events.
//!
//! Every message and progress update is published as an [`Event`]. The console sink renders them
//! for people (colours on a terminal, plain lines otherwise) on stderr; other sinks, such as the
//! web UI's event stream, subscribe with [`on_event`].

use crate::js::to_fixed;
use crate::util::format_duration;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Message level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Shown with `--verbose` only.
    Debug,
    /// Plain line.
    Info,
    /// `▸` step.
    Step,
    /// `✓` success.
    Ok,
    /// `!` warning.
    Warn,
    /// `✗` error.
    Error,
}

/// Progress of a long task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// What is progressing (`render`, `tts`…).
    pub task: String,
    /// Items done.
    pub done: u64,
    /// Items in all.
    pub total: u64,
    /// Items per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
    /// Estimated seconds left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta: Option<f64>,
    /// Unit of the items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// A log or progress event, as the web UI receives it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    /// A message.
    Log {
        /// Level.
        level: Level,
        /// Text.
        msg: String,
        /// `Date.now()`.
        time: f64,
    },
    /// A progress update.
    Progress {
        /// `Date.now()`.
        time: f64,
        /// The update.
        #[serde(flatten)]
        progress: Progress,
    },
}

type Listener = Box<dyn Fn(&Event) + Send + Sync>;

static LISTENERS: LazyLock<Mutex<Vec<(u64, Listener)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT_ID: AtomicU64 = AtomicU64::new(0);
static VERBOSE: LazyLock<AtomicBool> =
    LazyLock::new(|| AtomicBool::new(crate::env::var_os("DEBUG").is_some_and(|v| !v.is_empty())));
static STATUS_SHOWN: AtomicBool = AtomicBool::new(false);
static LAST_PLAIN_PROGRESS: Mutex<f64> = Mutex::new(0.0);

/// A non-empty environment variable (JavaScript truthiness of `process.env.X`).
fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// Colours on when stderr is a terminal and `NO_COLOR` is unset or empty.
pub static TTY: LazyLock<bool> = LazyLock::new(|| std::io::stderr().is_terminal() && !env_set("NO_COLOR"));

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// ANSI colours, applied only on a terminal.
pub mod color {
    fn paint(code: u8, s: &str) -> String {
        if *super::TTY { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_owned() }
    }
    /// Dim.
    pub fn dim(s: &str) -> String {
        paint(2, s)
    }
    /// Red.
    pub fn red(s: &str) -> String {
        paint(31, s)
    }
    /// Green.
    pub fn green(s: &str) -> String {
        paint(32, s)
    }
    /// Yellow.
    pub fn yellow(s: &str) -> String {
        paint(33, s)
    }
    /// Cyan.
    pub fn cyan(s: &str) -> String {
        paint(36, s)
    }
    /// Bold.
    pub fn bold(s: &str) -> String {
        paint(1, s)
    }
}

/// Subscribes to every event; returns an id for [`off_event`].
pub fn on_event(listener: impl Fn(&Event) + Send + Sync + 'static) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    LISTENERS.lock().expect("log listeners").push((id, Box::new(listener)));
    id
}

/// Unsubscribes a listener.
pub fn off_event(id: u64) {
    LISTENERS.lock().expect("log listeners").retain(|(i, _)| *i != id);
}

/// `--verbose`.
pub fn set_verbose(v: bool) {
    VERBOSE.store(v, Ordering::Relaxed);
}

fn publish(e: &Event) {
    for (_, l) in LISTENERS.lock().expect("log listeners").iter() {
        l(e);
    }
}

fn clear_status(err: &mut impl Write) {
    if STATUS_SHOWN.swap(false, Ordering::Relaxed) {
        let _ = err.write_all(b"\r\x1b[2K");
    }
}

fn emit(level: Level, msg: &str) {
    if level == Level::Debug && !VERBOSE.load(Ordering::Relaxed) {
        return;
    }
    publish(&Event::Log { level, msg: msg.to_owned(), time: now_ms() });
    let prefix = match level {
        Level::Debug | Level::Info => String::new(),
        Level::Step => format!("{} ", color::cyan("▸")),
        Level::Ok => format!("{} ", color::green("✓")),
        Level::Warn => format!("{} ", color::yellow("!")),
        Level::Error => format!("{} ", color::red("✗")),
    };
    let body = if level == Level::Debug { color::dim(msg) } else { msg.to_owned() };
    let mut err = std::io::stderr().lock();
    clear_status(&mut err);
    let _ = writeln!(err, "{prefix}{body}");
}

/// Plain line.
pub fn info(msg: &str) {
    emit(Level::Info, msg);
}
/// `▸` step.
pub fn step(msg: &str) {
    emit(Level::Step, msg);
}
/// `✓` success.
pub fn ok(msg: &str) {
    emit(Level::Ok, msg);
}
/// `!` warning.
pub fn warn(msg: &str) {
    emit(Level::Warn, msg);
}
/// `✗` error.
pub fn error(msg: &str) {
    emit(Level::Error, msg);
}
/// Debug line (with `--verbose` or `CHRONOPHONE_DEBUG`).
pub fn debug(msg: &str) {
    emit(Level::Debug, msg);
}

/// Progress update: an event, and a status line rewritten in place on a terminal (one line every
/// 10 s otherwise).
pub fn progress(p: Progress) {
    let time = now_ms();
    let mut line = format!("  {}/{} {}", p.done, p.total, p.unit.as_deref().unwrap_or(""));
    if let Some(r) = p.rate {
        let _ = write!(line, " · {}/s", to_fixed(r, 1));
    }
    if let Some(eta) = p.eta.filter(|e| e.is_finite()) {
        let _ = write!(line, " · reste ~{}", format_duration(eta));
    }
    let last = p.done == p.total;
    publish(&Event::Progress { time, progress: p });
    let mut err = std::io::stderr().lock();
    if *TTY {
        let _ = write!(err, "\r\x1b[2K{line}");
        STATUS_SHOWN.store(true, Ordering::Relaxed);
    } else {
        let mut lastp = LAST_PLAIN_PROGRESS.lock().expect("progress clock");
        if time - *lastp > 10_000.0 || last {
            *lastp = time;
            let _ = writeln!(err, "{line}");
        }
    }
}
