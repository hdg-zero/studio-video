//! Transient notifications: errors of API calls, created project… (`toast.tsx`).

use crate::api::ApiResult;
use crate::ui::Icon;
use leptos::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;

/// A notification.
#[derive(Clone, PartialEq)]
pub struct Toast {
    id: u32,
    error: bool,
    text: String,
}

fn toasts() -> RwSignal<Vec<Toast>> {
    static TOASTS: OnceLock<RwSignal<Vec<Toast>>> = OnceLock::new();
    *TOASTS.get_or_init(|| crate::store::global(|| RwSignal::new(Vec::new())))
}

/// Shows a message for 3 s (8 s for an error).
pub fn notify(text: impl Into<String>, error: bool) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let list = toasts();
    list.update(|l| l.push(Toast { id, error, text: text.into() }));
    set_timeout(
        move || list.update(|l| l.retain(|t| t.id != id)),
        Duration::from_millis(if error { 8000 } else { 3000 }),
    );
}

/// Awaits an API call and reports its failure as a toast.
pub async fn attempt<T>(call: impl Future<Output = ApiResult<T>>) -> Option<T> {
    match call.await {
        Ok(v) => Some(v),
        Err(e) => {
            notify(e.to_string(), true);
            None
        }
    }
}

/// The notifications, bottom right.
#[component]
pub fn Toasts() -> impl IntoView {
    view! {
        <div class="toasts" role="status">
            <For each=move || toasts().get() key=|t| t.id let:t>
                <div class=if t.error { "toast toast-error" } else { "toast toast-ok" }>
                    <Icon name=if t.error { "alert" } else { "check" } />
                    <span>{t.text}</span>
                </div>
            </For>
        </div>
    }
}
