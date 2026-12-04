//! Live preview (`Preview.tsx`): the project's preview page in an iframe (`?embed`), driven by
//! this component's clock. When a mix exists the audio element is the clock, so picture and
//! sound stay in step; the page draws whatever time it is sent (`chronophone ui` renders the frame).

use crate::api::{file_url, relative_to};
use crate::assistant::{ask_assistant, error_excerpt};
use crate::format::{seconds, timecode};
use crate::json::{encode, js_number};
use crate::moods::mood_color;
use crate::project::Ctx;
use crate::ui::{Button, Icon};
use chronophone_core::status::Freshness;
use leptos::prelude::*;
use wasm_bindgen::{JsCast as _, JsValue};

fn performance_now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}

fn origin() -> String {
    web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default()
}

fn prop(v: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(v, &JsValue::from_str(key)).ok().filter(|x| !x.is_undefined() && !x.is_null())
}

/// The player's clock: the time shown, and when it was 0 in `performance.now()` time.
#[derive(Clone, Copy)]
struct Clock {
    t: StoredValue<f64>,
    origin: StoredValue<f64>,
}

/// Everything the playback loop touches.
#[derive(Clone, Copy)]
struct Player {
    frame: NodeRef<leptos::html::Iframe>,
    audio: NodeRef<leptos::html::Audio>,
    clock: Clock,
    t: RwSignal<f64>,
    playing: RwSignal<bool>,
    duration: Memo<f64>,
    /// Bumped at each start, so a loop left from a quick pause and play stops.
    run: StoredValue<u32>,
}

impl Player {
    fn post(self, time: f64) {
        let Some(win) = self.frame.get_untracked().and_then(|f| f.content_window()) else { return };
        let msg = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&msg, &"studio".into(), &"seek".into());
        let _ = js_sys::Reflect::set(&msg, &"t".into(), &time.into());
        let _ = win.post_message(&msg, &origin());
    }

    fn seek(self, time: f64) {
        let c = time.max(0.0).min(self.duration.get_untracked());
        self.clock.t.set_value(c);
        self.clock.origin.set_value(performance_now());
        if let Some(a) = self.audio.get_untracked() {
            a.set_current_time(c);
        }
        self.t.set(c);
        self.post(c);
    }

    /// One frame of playback; schedules the next while playing.
    fn tick(self, run: u32) {
        if self.t.is_disposed() || !self.playing.get_untracked() || self.run.get_value() != run {
            return;
        }
        let audio = self.audio.get_untracked().filter(|a| !a.paused());
        let now =
            audio.map_or_else(|| (performance_now() - self.clock.origin.get_value()) / 1000.0, |a| a.current_time());
        let duration = self.duration.get_untracked();
        if now >= duration {
            self.clock.t.set_value(duration);
            self.playing.set(false);
        } else {
            self.clock.t.set_value(now);
        }
        let t = self.clock.t.get_value();
        self.t.set(t);
        self.post(t);
        let _ = request_animation_frame_with_handle(move || self.tick(run));
    }
}

/// The preview with its transport and scrubber.
#[component]
pub fn Preview(ctx: Ctx) -> impl IntoView {
    let duration = Memo::new(move |_| ctx.d(|d| d.timeline.duration));
    let start = ctx.seek_request.get_untracked().unwrap_or(0.0);
    let player = Player {
        frame: NodeRef::new(),
        audio: NodeRef::new(),
        clock: Clock { t: StoredValue::new(start), origin: StoredValue::new(0.0) },
        t: RwSignal::new(start),
        playing: RwSignal::new(false),
        duration,
        run: StoredValue::new(0),
    };
    let muted = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let gpu = RwSignal::new(None::<String>);
    let bar = NodeRef::<leptos::html::Div>::new();
    let music = Memo::new(move |_| ctx.d(|d| d.status.music.clone()));
    let audio_url = Memo::new(move |_| {
        let m = music.get();
        m.mtime.map(|mtime| ctx.d(|d| file_url(&ctx.name(), &relative_to(&d.status.root, &m.file), Some(mtime))))
    });

    // messages from the page: ready (first load and after each live reload), errors
    let on_message = window_event_listener(leptos::ev::message, move |e: web_sys::MessageEvent| {
        let from_frame = player
            .frame
            .get_untracked()
            .and_then(|f| f.content_window())
            .zip(e.source())
            .is_some_and(|(w, s)| JsValue::from(w) == JsValue::from(s));
        if e.origin() != origin() || !from_frame {
            return;
        }
        let data = e.data();
        match prop(&data, "studio").and_then(|s| s.as_string()).as_deref() {
            Some("ready") => {
                error.set(None);
                gpu.set(prop(&data, "gpu").and_then(|g| g.as_string()));
                player.post(player.clock.t.get_value());
            }
            Some("error") => {
                error.set(Some(prop(&data, "message").and_then(|m| m.as_string()).unwrap_or_else(|| "erreur".into())));
            }
            _ => {}
        }
    });

    // the clock: audio when there is a mix, else wall time
    Effect::new(move |_| {
        let audio = player.audio.get_untracked();
        if player.playing.get() {
            player.clock.origin.set_value(performance_now() - player.clock.t.get_value() * 1000.0);
            if let Some(a) = &audio {
                a.set_current_time(player.clock.t.get_value());
                if let Ok(p) = a.play() {
                    // a refused play (no user gesture) leaves the wall clock running
                    leptos::task::spawn_local(async move {
                        let _ = wasm_bindgen_futures::JsFuture::from(p).await;
                    });
                }
            }
            let run = player.run.get_value().wrapping_add(1);
            player.run.set_value(run);
            let _ = request_animation_frame_with_handle(move || player.tick(run));
        } else if let Some(a) = audio {
            let _ = a.pause();
        }
    });

    Effect::new(move |_| {
        if let Some(t) = ctx.seek_request.get() {
            player.seek(t);
        }
    });

    let on_key = window_event_listener(leptos::ev::keydown, move |e| {
        let typing = e.target().is_some_and(|t| {
            t.is_instance_of::<web_sys::HtmlInputElement>() || t.is_instance_of::<web_sys::HtmlTextAreaElement>()
        });
        if typing {
            return;
        }
        let t = player.clock.t.get_value();
        let step = if e.shift_key() { 5.0 } else { 1.0 };
        match e.key().as_str() {
            " " => {
                e.prevent_default();
                player.playing.update(|p| *p = !*p);
            }
            "ArrowLeft" => player.seek(t - step),
            "ArrowRight" => player.seek(t + step),
            "Home" => player.seek(0.0),
            _ => {}
        }
    });
    on_cleanup(move || {
        on_message.remove();
        on_key.remove();
        if let Some(a) = player.audio.get_untracked() {
            let _ = a.pause();
        }
    });

    let from_pointer = move |e: &web_sys::PointerEvent| {
        bar.get_untracked().map_or(0.0, |b| {
            let r = b.get_bounding_client_rect();
            (f64::from(e.client_x()) - r.left()) / r.width() * duration.get_untracked()
        })
    };
    let current = Memo::new(move |_| {
        let t = player.t.get();
        ctx.d(|d| {
            let segs = &d.timeline.segments;
            segs.iter()
                .find(|s| t >= s.t0 && t < s.t1)
                .or(segs.last())
                .map(|s| (s.spec.id.clone(), s.spec.mood.clone()))
        })
    });
    let portrait = Memo::new(move |_| ctx.d(|d| d.resolved.format.height > d.resolved.format.width));
    let fix = move |()| {
        let Some(e) = error.get_untracked() else { return };
        let cur = current.get_untracked();
        let t = player.t.get_untracked();
        let at = cur
            .as_ref()
            .map(|(id, _)| format!(" (segment « {id} », t = {} s)", chronophone_core::js::to_fixed(t, 1)))
            .unwrap_or_default();
        ask_assistant(
            &ctx.name(),
            format!("L'aperçu affiche cette erreur{at} :\n{}\nTrouve la cause et corrige-la.", error_excerpt(&e)),
            "Corriger l’erreur de l’aperçu",
            cur.map(|(id, _)| id).filter(|id| id != chronophone_core::capsule::CREDITS_ID),
        );
    };

    view! {
        <div class=move || if portrait.get() { "preview portrait" } else { "preview" }>
            <div class="stage">
                <iframe node_ref=player.frame src=format!("/preview/{}/?embed", encode(&ctx.name())) title="Aperçu"></iframe>
                {move || {
                    error.get().map(|e| {
                        view! {
                            <div class="stage-error">
                                <Icon name="alert" />
                                <pre>{e}</pre>
                                <Button small=true icon="sparkle" variant="accent-soft" on_click=fix>
                                    "Corriger avec l’assistant"
                                </Button>
                            </div>
                        }
                    })
                }}
            </div>
            <div class="transport">
                <Button
                    icon=Signal::derive(move || Some(if player.playing.get() { "pause" } else { "play" }))
                    variant="primary"
                    on_click=move |()| player.playing.update(|p| *p = !*p)
                    title="Lecture (espace)"
                />
                <span class="timecode mono">
                    {move || timecode(player.t.get())}
                    " "
                    <span class="muted">{move || format!("/ {}", timecode(duration.get()))}</span>
                </span>
                <span class="current-seg">
                    <i style=move || format!("background: {}", mood_color(&current.get().map(|c| c.1).unwrap_or_default())) />
                    {move || current.get().map(|c| c.0)}
                </span>
                <div class="grow" />
                {move || {
                    if music.with(|m| m.mtime.is_some()) {
                        view! {
                            {(music.with(|m| m.state != Freshness::Fresh)).then(|| view! { <span class="small warn">"son pas à jour"</span> })}
                            <Button
                                small=true
                                variant="ghost"
                                icon=Signal::derive(move || Some(if muted.get() { "mute" } else { "volume" }))
                                title=Signal::derive(move || Some(if muted.get() { "Activer le son" } else { "Couper le son" }.to_owned()))
                                on_click=move |()| muted.update(|m| *m = !*m)
                            />
                        }
                            .into_any()
                    } else {
                        view! { <span class="small muted">"pas de son (étape Musique)"</span> }.into_any()
                    }
                }}
            </div>
            <div
                class="scrubber"
                node_ref=bar
                on:pointerdown=move |e| {
                    if let Some(el) = e.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                        let _ = el.set_pointer_capture(e.pointer_id());
                    }
                    player.seek(from_pointer(&e));
                }
                on:pointermove=move |e| {
                    if e.buttons() == 1 {
                        player.seek(from_pointer(&e));
                    }
                }
            >
                {move || {
                    let total = duration.get();
                    ctx.d(|d| {
                        d.timeline
                            .segments
                            .iter()
                            .map(|s| {
                                let mood = if s.spec.mood == "finale" && s.spec.id == chronophone_core::capsule::CREDITS_ID { "credits" } else { s.spec.mood.as_str() };
                                let span = s.t1 - s.t0;
                                let voice = s.voice.filter(|_| s.dur > 0.0).map(|v| {
                                    view! {
                                        <span
                                            class="scrub-voice"
                                            style=format!("left: {}%; width: {}%", js_number(100.0 * (v - s.t0) / span), js_number(100.0 * s.dur / span))
                                        />
                                    }
                                });
                                view! {
                                    <div
                                        class="scrub-seg"
                                        style=format!(
                                            "left: {}%; width: {}%; --mood: {}",
                                            js_number(100.0 * s.t0 / total),
                                            js_number(100.0 * span / total),
                                            mood_color(mood),
                                        )
                                        title=format!("{} · {} → {}", s.spec.id, seconds(s.t0), seconds(s.t1))
                                    >
                                        {voice}
                                        <span class="scrub-label">{s.spec.id.clone()}</span>
                                    </div>
                                }
                            })
                            .collect_view()
                    })
                }}
                <div class="playhead" style=move || format!("left: {}%", js_number(100.0 * player.t.get() / duration.get())) />
            </div>
            <p class="small muted">
                "Espace : lecture · ← → : 1 s (Maj : 5 s) · l’aperçu se recharge à chaque sauvegarde d’une scène ou de la capsule."
                {move || (!ctx.d(|d| d.estimated.is_empty())).then_some(" Durées estimées pour les segments sans voix à jour.")}
                {move || gpu.get().map(|g| format!(" · rendu : {g}"))}
            </p>
            {move || {
                audio_url.get().map(|url| view! { <audio node_ref=player.audio src=url preload="auto" prop:muted=move || muted.get()></audio> })
            }}
        </div>
    }
}
