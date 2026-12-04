//! Live state pushed by the server (`/api/events`, `store.ts`): jobs, log lines, and a version
//! counter per project that bumps whenever its files change, so views refetch what they show.

use chronophone_protocol::{JobInfo, LogLine, ServerEvent};
use leptos::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

/// Log lines kept.
const MAX_LOGS: usize = 1500;

/// The live state, shared by every view.
#[derive(Clone, Copy)]
pub struct Live {
    /// The event stream is open.
    pub connected: RwSignal<bool>,
    /// Jobs of the queue, oldest first.
    pub jobs: RwSignal<Vec<JobInfo>>,
    /// Recent log lines.
    pub logs: RwSignal<Vec<LogLine>>,
    /// Bumped when a project's files change.
    pub versions: RwSignal<HashMap<String, u32>>,
}

/// Creates a global value under an owner of its own that lives as long as the page: created
/// under the component that first reads it, its signals would be disposed with that component.
pub fn global<T>(init: impl FnOnce() -> T) -> T {
    let owner = Owner::new_root(None);
    let value = owner.with(init);
    std::mem::forget(owner);
    value
}

/// The live state.
pub fn live() -> Live {
    static LIVE: OnceLock<Live> = OnceLock::new();
    *LIVE.get_or_init(|| {
        global(|| Live {
            connected: RwSignal::new(false),
            jobs: RwSignal::new(Vec::new()),
            logs: RwSignal::new(Vec::new()),
            versions: RwSignal::new(HashMap::new()),
        })
    })
}

fn apply(l: Live, e: ServerEvent) {
    match e {
        ServerEvent::Hello { jobs, logs } => {
            l.jobs.set(jobs);
            l.logs.set(logs);
        }
        ServerEvent::Job { job } => l.jobs.update(|jobs| match jobs.iter_mut().find(|j| j.id == job.id) {
            Some(j) => *j = job,
            None => jobs.push(job),
        }),
        ServerEvent::Log(line) => l.logs.update(|logs| {
            logs.push(line);
            if logs.len() > MAX_LOGS {
                logs.drain(..logs.len() - MAX_LOGS);
            }
        }),
        ServerEvent::Project { name } => l.versions.update(|v| *v.entry(name).or_default() += 1),
    }
}

/// Opens the event stream once; `EventSource` reconnects by itself after a server restart.
pub fn connect() {
    let Ok(source) = web_sys::EventSource::new("/api/events") else { return };
    let l = live();
    let on_open = Closure::<dyn Fn()>::new(move || l.connected.set(true));
    let on_error = Closure::<dyn Fn()>::new(move || l.connected.set(false));
    let on_message = Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |m: web_sys::MessageEvent| {
        let Some(text) = m.data().as_string() else { return };
        // an event this front-end does not know is ignored, as the TypeScript store does
        if let Ok(e) = serde_json::from_str::<ServerEvent>(&text) {
            apply(l, e);
        }
    });
    source.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    source.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    // the stream lives as long as the page
    on_open.forget();
    on_error.forget();
    on_message.forget();
    std::mem::forget(source);
}
