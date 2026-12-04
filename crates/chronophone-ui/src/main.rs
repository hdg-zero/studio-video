//! The studio's web UI, compiled to WebAssembly (`packages/ui` of the TypeScript studio, a
//! Preact application): the project list, the five production steps of a project (write,
//! voices, music, check, export), the settings, the live preview and the job dock.
//!
//! It talks to `chronophone ui` through the same HTTP API and event stream as the TypeScript
//! front-end, with the types of `chronophone-protocol`, and uses the same stylesheet: either
//! front-end works against either server. `cargo xtask ui` builds it into `ui/dist`.

mod api;
mod app;
mod assistant;
mod conversation;
mod format;
mod jobs;
mod json;
mod markdown;
mod moods;
mod preview;
mod project;
mod renders;
mod router;
mod settings;
mod steps;
mod stills;
mod store;
mod toast;
mod ui;
mod visual;

use wasm_bindgen::JsCast as _;

fn main() {
    // a panic says where it happened in the browser console, not only `unreachable`
    std::panic::set_hook(Box::new(|info| leptos::logging::error!("{info}")));
    store::connect();
    router::listen();
    let root = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("app"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        .expect("index.html has #app");
    leptos::mount::mount_to(root, app::App).forget();
}
