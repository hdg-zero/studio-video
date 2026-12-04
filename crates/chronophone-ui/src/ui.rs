//! Small presentational building blocks shared by every view (`ui.tsx`).

use chronophone_core::status::Freshness;
use leptos::prelude::*;

/// The path of an icon (24×24 view box).
fn icon_path(name: &str) -> &'static str {
    match name {
        "play" => "M8 5.5v13l11-6.5z",
        "pause" => "M7 5h4v14H7zM13 5h4v14h-4z",
        "stop" => "M6 6h12v12H6z",
        "plus" => "M11 5h2v6h6v2h-6v6h-2v-6H5v-2h6z",
        "trash" => "M9 3h6l1 2h4v2H4V5h4zM6 9h12l-1 12H7z",
        "up" => "M12 6l6 6-1.4 1.4L13 9.8V19h-2V9.8l-3.6 3.6L6 12z",
        "down" => "M12 18l-6-6 1.4-1.4 3.6 3.6V5h2v9.2l3.6-3.6L18 12z",
        "mic" => {
            "M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zm-7 9h2a5 5 0 0 0 10 0h2a7 7 0 0 1-6 6.9V21h-2v-2.1A7 7 0 0 1 5 12z"
        }
        "timeline" => "M3 6h8v4H3zM13 6h8v4h-8zM3 14h12v4H3zM17 14h4v4h-4z",
        "music" => "M19 3v12.5a3.5 3.5 0 1 1-2-3.15V7l-8 1.6v8.9A3.5 3.5 0 1 1 7 14.35V5z",
        "image" => "M4 5h16v14H4zm2 2v8l4-4 3 3 2-2 3 3V7zm9 1.5a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3z",
        "film" => "M4 4h16v16H4zm2 2v2h2V6zm10 0v2h2V6zM6 10v4h12v-4zm0 6v2h2v-2zm10 0v2h2v-2z",
        "settings" => {
            "M12 8.5a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7zM10.5 2h3l.5 2.6 1.9.8 2.2-1.5 2.1 2.1-1.5 2.2.8 1.9 2.5.4v3l-2.5.5-.8 1.9 1.5 2.2-2.1 2.1-2.2-1.5-1.9.8-.5 2.5h-3l-.5-2.5-1.9-.8-2.2 1.5-2.1-2.1 1.5-2.2-.8-1.9L2 13.5v-3l2.5-.5.8-1.9-1.5-2.2 2.1-2.1 2.2 1.5 1.9-.8z"
        }
        "text" => "M4 5h16v2H4zm0 4h10v2H4zm0 4h16v2H4zm0 4h10v2H4z",
        "check" => "M9.5 16.2L5.3 12l-1.4 1.4 5.6 5.6L20.1 8.4 18.7 7z",
        "close" => "M6.4 5L12 10.6 17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4L12 13.4 6.4 19 5 17.6 10.6 12 5 6.4z",
        "alert" => "M12 3l10 18H2zm-1 6v6h2V9zm0 8v2h2v-2z",
        "volume" => "M4 9h4l5-4v14l-5-4H4zm12.5 3a4.5 4.5 0 0 0-2.5-4v8a4.5 4.5 0 0 0 2.5-4z",
        "mute" => "M4 9h4l5-4v14l-5-4H4zm11.6.2l1.4-1.4 2 2 2-2 1.4 1.4-2 2 2 2-1.4 1.4-2-2-2 2-1.4-1.4 2-2z",
        "bolt" => "M13 2L4 14h7l-1 8 9-12h-7z",
        "folder" => "M3 5h7l2 2h9v12H3z",
        "refresh" => "M17.7 6.3A8 8 0 1 0 20 12h-2a6 6 0 1 1-1.8-4.2L13 11h7V4z",
        "chevron" => "M9 6l6 6-6 6-1.4-1.4 4.6-4.6-4.6-4.6z",
        "copy" => "M8 3h11v13h-2V5H8zM5 7h10v14H5z",
        "save" => "M5 3h11l3 3v15H5zm2 2v5h8V5zm5 9a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z",
        "undo" => "M12.5 8c-2.6 0-5 1-6.9 2.6L3 8v8h8l-2.9-2.9A7 7 0 0 1 19.5 16l2-.7A9 9 0 0 0 12.5 8z",
        "search" => {
            "M10 3a7 7 0 0 1 5.6 11.2l5.1 5.1-1.4 1.4-5.1-5.1A7 7 0 1 1 10 3zm0 2a5 5 0 1 0 0 10 5 5 0 0 0 0-10z"
        }
        "sparkle" => {
            "M12 2l1.9 5.6L19.5 9.5l-5.6 1.9L12 17l-1.9-5.6L4.5 9.5l5.6-1.9zM19 14l.9 2.1L22 17l-2.1.9L19 20l-.9-2.1L16 17l2.1-.9zM5 15l.7 1.6 1.6.7-1.6.7L5 19.6l-.7-1.6-1.6-.7 1.6-.7z"
        }
        "dot" => "M12 8a4 4 0 1 1 0 8 4 4 0 0 1 0-8z",
        "more" => {
            "M5 10a2 2 0 1 1 0 4 2 2 0 0 1 0-4zm7 0a2 2 0 1 1 0 4 2 2 0 0 1 0-4zm7 0a2 2 0 1 1 0 4 2 2 0 0 1 0-4z"
        }
        "send" => "M3 20l18-8L3 4v6l12 2-12 2z",
        "arrow" => "M4 11h12.2l-5.6-5.6L12 4l8 8-8 8-1.4-1.4 5.6-5.6H4z",
        "key" => {
            "M7 10a5 5 0 1 1 4.6 5H10v2H8v2H5v-3.4l4.1-4.1A5 5 0 0 1 7 10zm5-1.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3z"
        }
        "cpu" => {
            "M8 8h8v8H8zM9 2h2v3H9zm4 0h2v3h-2zM9 19h2v3H9zm4 0h2v3h-2zM2 9h3v2H2zm0 4h3v2H2zm17-4h3v2h-3zm0 4h3v2h-3zM6 6h12v12H6z"
        }
        _ => "",
    }
}

/// An icon, by name.
#[component]
pub fn Icon(#[prop(into)] name: Signal<&'static str>, #[prop(default = 16)] size: u32) -> impl IntoView {
    view! {
        <svg class="icon" width=size height=size viewBox="0 0 24 24" aria-hidden="true">
            <path d=move || icon_path(name.get()) fill="currentColor" fill-rule="evenodd" />
        </svg>
    }
}

/// A button: `btn btn-<variant>`, small, with an icon and an optional label.
#[component]
pub fn Button(
    #[prop(optional, into)] icon: MaybeProp<&'static str>,
    #[prop(optional, into)] variant: MaybeProp<&'static str>,
    #[prop(optional)] small: bool,
    #[prop(optional)] submit: bool,
    #[prop(optional, into)] class: Option<&'static str>,
    #[prop(optional, into)] title: MaybeProp<String>,
    #[prop(optional, into)] disabled: MaybeProp<bool>,
    #[prop(optional, into)] on_click: Option<Callback<()>>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    let has_label = children.is_some();
    let cls = move || {
        format!(
            "btn btn-{}{}{} {}",
            variant.get().unwrap_or("default"),
            if small { " btn-sm" } else { "" },
            if has_label { "" } else { " btn-icon" },
            class.unwrap_or("")
        )
    };
    view! {
        <button
            type=if submit { "submit" } else { "button" }
            class=cls
            title=move || title.get()
            disabled=move || disabled.get().unwrap_or(false)
            on:click=move |_| {
                if let Some(f) = on_click {
                    f.run(());
                }
            }
        >
            {move || icon.get().map(|name| view! { <Icon name=name size=if small { 14 } else { 16 } /> })}
            {children.map(|c| view! { <span>{c()}</span> })}
        </button>
    }
}

/// French name of a freshness state.
pub fn fresh_label(state: Freshness) -> &'static str {
    match state {
        Freshness::Fresh => "à jour",
        Freshness::Stale => "à refaire",
        Freshness::Missing => "absent",
    }
}

/// `fresh`, `stale` or `missing`.
pub fn fresh_id(state: Freshness) -> &'static str {
    match state {
        Freshness::Fresh => "fresh",
        Freshness::Stale => "stale",
        Freshness::Missing => "missing",
    }
}

/// A coloured dot and the state's name.
#[component]
pub fn Status(#[prop(into)] state: Signal<Freshness>) -> impl IntoView {
    view! {
        <span class=move || format!("status status-{}", fresh_id(state.get()))>
            <i />
            {move || fresh_label(state.get())}
        </span>
    }
}

/// A labelled form field with its hint or error.
#[component]
pub fn Field(
    #[prop(into)] label: String,
    #[prop(optional, into)] hint: MaybeProp<String>,
    #[prop(optional, into)] error: MaybeProp<String>,
    #[prop(optional)] wide: bool,
    children: Children,
) -> impl IntoView {
    view! {
        <label class=move || {
            format!(
                "field{}{}",
                if wide { " field-wide" } else { "" },
                if error.get().is_some() { " field-error" } else { "" },
            )
        }>
            <span class="field-label">{label}</span>
            {children()}
            {move || match (error.get(), hint.get()) {
                (Some(e), _) => Some(view! { <span class="field-msg">{e}</span> }.into_any()),
                (None, Some(h)) => Some(view! { <span class="field-hint">{h}</span> }.into_any()),
                _ => None,
            }}
        </label>
    }
}

/// A placeholder for an empty list.
#[component]
pub fn Empty(
    icon: &'static str,
    #[prop(into)] title: String,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="empty">
            <Icon name=icon size=28 />
            <h3>{title}</h3>
            {children.map(|c| c())}
        </div>
    }
}

/// A progress bar; `None` is indeterminate.
#[component]
pub fn Progress(#[prop(into)] value: Signal<Option<f64>>) -> impl IntoView {
    view! {
        <div class=move || if value.get().is_none() { "progress progress-indeterminate" } else { "progress" }>
            <div style:width=move || format!("{}%", chronophone_core::js::math_round(value.get().unwrap_or(0.3) * 100.0)) />
        </div>
    }
}

/// An action of a [`Menu`].
#[derive(Clone)]
pub struct MenuItem {
    /// Label.
    pub label: String,
    /// Icon.
    pub icon: Option<&'static str>,
    /// Shown in red.
    pub danger: bool,
    /// Greyed out.
    pub disabled: bool,
    /// What it does.
    pub on_select: Callback<()>,
}

impl MenuItem {
    /// An enabled item.
    pub fn new(label: impl Into<String>, on_select: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            label: label.into(),
            icon: None,
            danger: false,
            disabled: false,
            on_select: Callback::new(move |()| on_select()),
        }
    }

    /// With an icon.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Greyed out when `disabled`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shown in red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// A button that opens a small list of actions; it closes on a choice, a click outside or
/// Escape.
#[component]
pub fn Menu(
    #[prop(optional, into)] label: Option<String>,
    #[prop(default = "more")] icon: &'static str,
    #[prop(into)] items: Signal<Vec<MenuItem>>,
    #[prop(default = "ghost")] variant: &'static str,
    #[prop(optional, into)] title: Option<String>,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let root = NodeRef::<leptos::html::Div>::new();
    let close_outside = window_event_listener(leptos::ev::pointerdown, move |e| {
        if !open.get_untracked() {
            return;
        }
        let inside = root.get_untracked().zip(e.target()).is_some_and(|(el, t)| {
            use wasm_bindgen::JsCast as _;
            t.dyn_ref::<web_sys::Node>().is_some_and(|n| el.contains(Some(n)))
        });
        if !inside {
            open.set(false);
        }
    });
    let close_escape = window_event_listener(leptos::ev::keydown, move |e| {
        if open.get_untracked() && e.key() == "Escape" {
            open.set(false);
        }
    });
    on_cleanup(move || {
        close_outside.remove();
        close_escape.remove();
    });
    let has_label = label.is_some();
    view! {
        <div class="menu" node_ref=root>
            <button
                type="button"
                class=format!("btn btn-{variant} btn-sm{} ", if has_label { "" } else { " btn-icon" })
                title=title
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|o| *o = !*o)
            >
                <Icon name=icon size=14 />
                {label.map(|l| view! { <span>{l}</span> })}
            </button>
            <Show when=move || open.get()>
                <ul class="menu-list" role="menu">
                    {move || {
                        items
                            .get()
                            .into_iter()
                            .map(|it| {
                                let select = it.on_select;
                                view! {
                                    <li>
                                        <button
                                            type="button"
                                            role="menuitem"
                                            class=if it.danger { "danger" } else { "" }
                                            disabled=it.disabled
                                            on:click=move |_| {
                                                open.set(false);
                                                select.run(());
                                            }
                                        >
                                            {it.icon.map(|i| view! { <Icon name=i size=14 /> })}
                                            {it.label}
                                        </button>
                                    </li>
                                }
                            })
                            .collect_view()
                    }}
                </ul>
            </Show>
        </div>
    }
}

/// Keeps an input's text in step with `value`, writing it only when it differs: a number
/// field being typed (`1.`, `-`) reads as empty and must not be cleared (Preact's behaviour).
pub fn sync_value(node: NodeRef<leptos::html::Input>, value: impl Fn() -> String + 'static) {
    Effect::new(move |_| {
        let v = value();
        if let Some(el) = node.get()
            && el.value() != v
        {
            el.set_value(&v);
        }
    });
}
