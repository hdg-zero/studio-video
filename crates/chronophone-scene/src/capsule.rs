//! Capsules and scenes: what `defineCapsule`, `defineScene` and the engine's `renderAt` did,
//! minus the overlays (drawn by the studio).
//!
//! A project's `scenes/src/lib.rs` ends with `chronophone_scene::capsule!(…)`, which exports the C
//! entry points of [`chronophone_scene_abi::ffi`]; each worker of the studio builds its own
//! [`Engine`] and asks it for one [`abi::Frame`] per image.

use std::collections::HashMap;

use chronophone_scene_abi as abi;
use chronophone_scene_abi::{Decode, Encode};

use crate::helpers::{make_points, starfield};
use crate::js::{PI, atan, sin, tan};
use crate::math::{Rng, create_rng, smooth};
use crate::math3d::Color;
use crate::render::Renderer;
use crate::world::{Bloom, FogExp2, Obj, PerspectiveCamera, World};

pub use chronophone_scene_abi::Segment;

/// The segment id of the credits.
pub const CREDITS_ID: &str = "credits";

/// Everything a scene update needs to pose itself for one frame (`FrameInfo`).
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// Local time: seconds since the segment start.
    pub u: f64,
    /// Segment length (s).
    pub len: f64,
    /// Global time (s): since the start of the video, or of the segment when the capsule asks for a
    /// clock per segment (`timing.clock`).
    pub t: f64,
    /// Local time at which the voice starts (`seg.voice - seg.t0`, or 0).
    pub voice_at: f64,
    /// The segment.
    pub seg: &'a Segment,
}

/// CSS layout size of the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// Width (px).
    pub width: u32,
    /// Height (px).
    pub height: u32,
}

/// The timeline.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timeline {
    /// Segments, sorted and contiguous.
    pub segments: Vec<Segment>,
    /// Duration (s).
    pub duration: f64,
}

impl Timeline {
    /// Looks up a segment by id.
    ///
    /// # Panics
    /// If there is none (`segment(id)` throws in the runtime).
    pub fn segment(&self, id: &str) -> &Segment {
        self.segments.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("unknown segment \"{id}\""))
    }
}

/// What `setup` receives (`WorldContext`).
pub struct WorldContext<'a> {
    /// The world (also reachable through `Deref`).
    pub world: &'a mut World,
    /// The timeline.
    pub timeline: &'a Timeline,
    /// CSS layout size.
    pub layout: Layout,
    /// Taller than wide: the camera keeps a 45° horizontal field of view.
    pub portrait: bool,
}

/// What a scene's build receives (`SceneContext`).
pub struct SceneContext<'a> {
    /// The world (also reachable through `Deref`).
    pub world: &'a mut World,
    /// The timeline.
    pub timeline: &'a Timeline,
    /// CSS layout size.
    pub layout: Layout,
    /// Taller than wide.
    pub portrait: bool,
    /// Group owned by this scene; only visible while the scene's segment plays.
    pub group: Obj,
    /// Seeded from the scene id.
    pub rng: Rng,
}

macro_rules! deref_world {
    ($t:ident) => {
        impl std::ops::Deref for $t<'_> {
            type Target = World;
            fn deref(&self) -> &World {
                self.world
            }
        }
        impl std::ops::DerefMut for $t<'_> {
            fn deref_mut(&mut self) -> &mut World {
                self.world
            }
        }
        impl $t<'_> {
            /// Looks up a segment by id.
            pub fn segment(&self, id: &str) -> &Segment {
                self.timeline.segment(id)
            }
        }
    };
}

deref_world!(WorldContext);
deref_world!(SceneContext);

/// A scene's per-frame update: a pure function of the frame.
pub type Update = Box<dyn FnMut(&Frame<'_>, &mut World)>;
/// The capsule's per-frame world update (`everyFrame`).
pub type EveryFrame = Box<dyn FnMut(f64, &mut World)>;
type Build = Box<dyn Fn(&mut SceneContext<'_>) -> Update>;
type Setup = Box<dyn Fn(&mut WorldContext<'_>) -> EveryFrame>;

/// A scene (`defineScene`).
pub struct SceneDef {
    /// Id: the segment it draws.
    pub id: String,
    build: Build,
}

/// `defineScene(id, build)`: `build` runs once and returns the update.
pub fn define_scene<F, U>(id: &str, build: F) -> SceneDef
where
    F: Fn(&mut SceneContext<'_>) -> U + 'static,
    U: FnMut(&Frame<'_>, &mut World) + 'static,
{
    SceneDef { id: id.to_owned(), build: Box::new(move |ctx| Box::new(build(ctx))) }
}

/// A capsule (`defineCapsule`).
pub struct CapsuleDef {
    fonts: Vec<String>,
    setup: Option<Setup>,
    scenes: Vec<SceneDef>,
    credits_scene: Option<String>,
}

impl CapsuleDef {
    /// A capsule with these scenes, in order.
    pub fn new(scenes: Vec<SceneDef>) -> Self {
        Self { fonts: Vec::new(), setup: None, scenes, credits_scene: None }
    }

    /// Font faces to load before anything is drawn on a canvas (`600 64px "Space Grotesk"`).
    #[must_use]
    pub fn fonts(mut self, fonts: &[&str]) -> Self {
        self.fonts = fonts.iter().map(|f| (*f).to_owned()).collect();
        self
    }

    /// Shared world built once before the scenes; returns the per-frame update that runs
    /// before the active scene (`setup` and `everyFrame`).
    #[must_use]
    pub fn setup<F, E>(mut self, setup: F) -> Self
    where
        F: Fn(&mut WorldContext<'_>) -> E + 'static,
        E: FnMut(f64, &mut World) + 'static,
    {
        self.setup = Some(Box::new(move |ctx| Box::new(setup(ctx))));
        self
    }

    /// Scene replayed under the credits (default: the last scene).
    #[must_use]
    pub fn credits_scene(mut self, id: &str) -> Self {
        self.credits_scene = Some(id.to_owned());
        self
    }
}

struct Mounted {
    group: Obj,
    update: Update,
}

struct Backdrop {
    group: Obj,
}

/// A built capsule for one worker: poses its world at any time, in any order.
pub struct Engine {
    world: World,
    renderer: Renderer,
    timeline: Timeline,
    /// The segments as the scenes see them when their clock is their own: starting at 0.
    own_clock: Option<Vec<Segment>>,
    look: abi::Look,
    visuals: Vec<abi::VisualKind>,
    mounted: Vec<Mounted>,
    by_scene: HashMap<String, usize>,
    every_frame: Option<EveryFrame>,
    credits_scene: Option<usize>,
    credits_source: Option<usize>,
    backdrop: Option<Backdrop>,
    cursor: usize,
    visible: Option<usize>,
}

/// Rounds to the nanosecond: the same local time wherever the segment starts, without the last
/// bits a subtraction leaves.
fn round9(t: f64) -> f64 {
    (t * 1e9).round() / 1e9
}

impl Engine {
    /// Builds the world: setup, then every scene in order (`boot`).
    #[allow(clippy::needless_pass_by_value, reason = "the definition is consumed by the capsule")]
    pub fn new(def: CapsuleDef, config: &abi::Config) -> Result<(Self, abi::CapsuleInfo), String> {
        let (width, height) = (config.width, config.height);
        let aspect = f64::from(width) / f64::from(height);
        let portrait = aspect < 1.0;
        let fov = if portrait { 2.0 * atan(tan(45.0 * PI / 360.0) / aspect) * 180.0 / PI } else { 45.0 };
        let look = config.look;
        let mut world = World::new(
            PerspectiveCamera::new(fov, aspect, 0.05, 500.0),
            Color::hex(look.background),
            FogExp2 { color: Color::hex(look.background), density: look.fog_density },
            Bloom { strength: look.bloom, radius: 0.6, threshold: 0.55 },
        );
        let timeline = Timeline { segments: config.segments.clone(), duration: config.duration };
        if timeline.segments.is_empty() {
            return Err("timeline has no segment".to_owned());
        }
        let layout = Layout { width, height };
        let every_frame = def.setup.as_ref().map(|setup| {
            let mut ctx = WorldContext { world: &mut world, timeline: &timeline, layout, portrait };
            setup(&mut ctx)
        });
        let mut mounted = Vec::new();
        let mut by_scene = HashMap::new();
        for scene in &def.scenes {
            if by_scene.contains_key(&scene.id) {
                return Err(format!("scene \"{}\" is defined twice", scene.id));
            }
            let group = world.group();
            world[group].visible = false;
            let root = world.scene;
            world.add(root, group);
            let mut ctx = SceneContext {
                world: &mut world,
                timeline: &timeline,
                layout,
                portrait,
                group,
                rng: create_rng(&scene.id),
            };
            let update = (scene.build)(&mut ctx);
            by_scene.insert(scene.id.clone(), mounted.len());
            mounted.push(Mounted { group, update });
        }
        let visual = |i: usize| config.visuals.get(i).copied().unwrap_or_default();
        let has_visual = |id: &str| {
            timeline.segments.iter().position(|s| s.id == id).is_some_and(|i| visual(i) != abi::VisualKind::None)
        };
        let needs_backdrop = timeline
            .segments
            .iter()
            .enumerate()
            .any(|(i, s)| visual(i) == abi::VisualKind::Overlay && !by_scene.contains_key(&s.id));
        let backdrop = needs_backdrop.then(|| {
            let group = world.group();
            world[group].visible = false;
            let root = world.scene;
            world.add(root, group);
            let mut rng = create_rng("studio:backdrop");
            let near = make_points(&mut world, starfield(900, &mut rng, 8.0, 40.0), look.accent, 0.12, 0.55);
            world.add(group, near);
            let far = make_points(&mut world, starfield(1400, &mut rng, 50.0, 140.0), 0xffffff, 0.35, 0.35);
            world.add(group, far);
            Backdrop { group }
        });
        let mut warnings = Vec::new();
        for (i, s) in timeline.segments.iter().enumerate() {
            if s.id != CREDITS_ID && !by_scene.contains_key(&s.id) && visual(i) == abi::VisualKind::None {
                warnings.push(format!("segment \"{}\" has no scene: fallback camera drift", s.id));
            }
        }
        let last_spoken = timeline.segments.iter().rev().find(|s| s.id != CREDITS_ID);
        let credits_id = def.credits_scene.clone().or_else(|| match last_spoken {
            Some(s) if by_scene.contains_key(&s.id) || has_visual(&s.id) => Some(s.id.clone()),
            _ => def.scenes.iter().rev().find(|d| timeline.segments.iter().any(|s| s.id == d.id)).map(|d| d.id.clone()),
        });
        let credits_scene = credits_id.as_ref().and_then(|id| by_scene.get(id).copied());
        let credits_source = credits_id.as_ref().and_then(|id| timeline.segments.iter().position(|s| &s.id == id));
        let info = abi::CapsuleInfo {
            sdk_version: env!("CARGO_PKG_VERSION").to_owned(),
            scenes: def.scenes.iter().map(|s| s.id.clone()).collect(),
            fonts: def.fonts.clone(),
            credits_scene: credits_id,
            warnings,
            shaders: world
                .shaders()
                .iter()
                .map(|d| abi::ShaderSource {
                    fragment: d.fragment.clone(),
                    uniforms: d.uniforms.iter().map(|(n, u)| (n.clone(), u.wgsl_type().to_owned())).collect(),
                })
                .collect(),
        };
        let own_clock = config.segment_clock.then(|| {
            let shifted = |s: &Segment| {
                let at = |t: f64| round9(t - s.t0);
                Segment { t0: 0.0, voice: s.voice.map(at), t1: at(s.t1), ..s.clone() }
            };
            timeline.segments.iter().map(shifted).collect()
        });
        let engine = Self {
            world,
            renderer: Renderer::new(),
            own_clock,
            timeline,
            look,
            visuals: config.visuals.clone(),
            mounted,
            by_scene,
            every_frame,
            credits_scene,
            credits_source,
            backdrop,
            cursor: 0,
            visible: None,
        };
        Ok((engine, info))
    }

    /// The world (for tests and tools).
    pub fn world(&self) -> &World {
        &self.world
    }

    fn find_segment(&mut self, t: f64) -> usize {
        let segs = &self.timeline.segments;
        if let Some(s) = segs.get(self.cursor)
            && t >= s.t0
            && t < s.t1
        {
            return self.cursor;
        }
        match segs.iter().position(|s| t >= s.t0 && t < s.t1) {
            Some(i) => {
                self.cursor = i;
                i
            }
            None => segs.len() - 1,
        }
    }

    /// Poses the world at time `t` (`renderAt` before `composer.render()`).
    pub fn pose(&mut self, t: f64) {
        let seg_index = self.find_segment(t);
        let is_credits = self.timeline.segments[seg_index].id == CREDITS_ID;
        let active = if is_credits {
            self.credits_scene
        } else {
            self.by_scene.get(&self.timeline.segments[seg_index].id).copied()
        };
        if active != self.visible {
            if let Some(v) = self.visible {
                let g = self.mounted[v].group;
                self.world[g].visible = false;
            }
            if let Some(a) = active {
                let g = self.mounted[a].group;
                self.world[g].visible = true;
            }
            self.visible = active;
        }
        // restore the capsule's look: a scene may change any of it for its own frames
        self.world.bloom.strength = self.look.bloom;
        self.world.fog.density = self.look.fog_density;
        self.world.fog.color = Color::hex(self.look.background);
        self.world.background = Color::hex(self.look.background);
        let mut u = t - self.timeline.segments[seg_index].t0;
        if self.own_clock.is_some() {
            u = round9(u);
        }
        // the scenes' segments and global time
        let segments = self.own_clock.as_ref().unwrap_or(&self.timeline.segments);
        let mut len = segments[seg_index].t1 - segments[seg_index].t0;
        let mut frame_index = seg_index;
        if is_credits && let Some(src) = self.credits_source {
            // the credits continue the source scene where it stopped, as if its segment went on
            let source = &segments[src];
            len = source.t1 - source.t0;
            u += len;
            frame_index = src;
        }
        let t = if self.own_clock.is_some() { u } else { t };
        if let Some(f) = self.every_frame.as_mut() {
            f(t, &mut self.world);
        }
        let frame_seg = &segments[frame_index];
        let frame = Frame { u, len, t, seg: frame_seg, voice_at: frame_seg.voice.map_or(0.0, |v| v - frame_seg.t0) };
        let has_visual = self.visuals.get(frame_index).copied().unwrap_or_default() != abi::VisualKind::None;
        if let Some(b) = &self.backdrop {
            self.world[b.group].visible = active.is_none() && has_visual;
        }
        if let Some(a) = active {
            (self.mounted[a].update)(&frame, &mut self.world);
        } else if let Some(b) = self.backdrop.as_ref().filter(|b| self.world[b.group].visible) {
            // each segment drifts its own way (seeded by its id): the camera never stands still
            let a = create_rng(&frame.seg.id).next() * PI * 2.0;
            let k = smooth(0.0, frame.len + 6.0, frame.u);
            self.world[b.group].rotation.set(0.15 * sin(a), a + k * 0.35, 0.0);
            self.world.camera.position.set(0.0, 0.0, 12.0 - 6.0 * k);
            self.world.camera.look_at(0.0, 0.0, 0.0);
        } else {
            self.world.camera.position.set(sin(t * 0.05) * 3.0, 0.0, 12.0 - u * 0.3);
            self.world.camera.look_at(0.0, 0.0, 0.0);
        }
    }

    /// The render list at time `t`.
    pub fn frame(&mut self, t: f64) -> abi::Frame {
        self.pose(t);
        self.renderer.frame(&mut self.world)
    }
}

impl abi::ffi::Capsule for Engine {
    fn frame(&mut self, t: f64) -> Result<Vec<u8>, String> {
        Ok(Engine::frame(self, t).to_bytes())
    }
}

/// Builds a capsule behind the C boundary (used by [`capsule!`](crate::capsule!)).
#[allow(clippy::needless_pass_by_value, reason = "the host moves into the drawing callback")]
pub fn build_for_host(
    host: abi::ffi::Host,
    config: &[u8],
    def: impl FnOnce() -> CapsuleDef,
) -> Result<(Box<dyn abi::ffi::Capsule>, Vec<u8>), String> {
    let config = abi::Config::from_bytes(config).map_err(|e| format!("configuration illisible : {e}"))?;
    crate::canvas::set_host(move |request| host.call(request));
    let (engine, info) = Engine::new(def(), &config)?;
    Ok((Box::new(engine), info.to_bytes()))
}

/// Exports a capsule from a scene library: `chronophone_scene::capsule!(capsule())` where
/// `capsule()` returns the [`CapsuleDef`].
#[macro_export]
macro_rules! capsule {
    ($def:expr) => {
        /// Version of the studio's scene ABI this library speaks.
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub extern "C" fn chronophone_abi_version() -> u32 {
            $crate::abi::ABI_VERSION
        }

        /// Builds the capsule for one worker.
        ///
        /// # Safety
        /// Called by the studio with valid pointers.
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn chronophone_new(
            host: *const $crate::abi::ffi::HostApi,
            config: $crate::abi::ffi::Bytes,
            instance: *mut *mut ::std::ffi::c_void,
            out: *mut $crate::abi::ffi::Bytes,
        ) -> i32 {
            fn build(
                host: $crate::abi::ffi::Host,
                config: &[u8],
            ) -> ::std::result::Result<(::std::boxed::Box<dyn $crate::abi::ffi::Capsule>, ::std::vec::Vec<u8>), String>
            {
                $crate::capsule::build_for_host(host, config, || $def)
            }
            // SAFETY: forwarded from the studio
            unsafe { $crate::abi::ffi::new_entry(host, config, build, instance, out) }
        }

        /// Poses the world at time `t` and returns the frame.
        ///
        /// # Safety
        /// Called by the studio with an instance from `chronophone_new`.
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn chronophone_frame(
            instance: *mut ::std::ffi::c_void,
            t: f64,
            out: *mut $crate::abi::ffi::Bytes,
        ) -> i32 {
            // SAFETY: forwarded from the studio
            unsafe { $crate::abi::ffi::frame_entry(instance, t, out) }
        }

        /// Frees an instance.
        ///
        /// # Safety
        /// Called by the studio once per instance.
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn chronophone_free(instance: *mut ::std::ffi::c_void) {
            // SAFETY: forwarded from the studio
            unsafe { $crate::abi::ffi::free_entry(instance) }
        }

        /// The capsule, for building it in the same process (tests).
        pub fn chronophone_capsule() -> $crate::capsule::CapsuleDef {
            $def
        }
    };
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    fn config(second_starts: f64, segment_clock: bool) -> abi::Config {
        let segment = |id: &str, t0: f64, voice: Option<f64>, t1: f64| Segment {
            id: id.into(),
            dur: 2.0,
            t0,
            voice,
            t1,
            ..Segment::default()
        };
        let s = second_starts;
        abi::Config {
            segments: vec![
                segment("a", 0.0, Some(0.5), s),
                segment("b", s, Some(s + 0.9), s + 4.0),
                segment(CREDITS_ID, s + 4.0, None, s + 10.0),
            ],
            duration: s + 10.0,
            width: 1280,
            height: 720,
            segment_clock,
            ..abi::Config::default()
        }
    }

    /// What scene `b` and the setup see `local` seconds after `b` starts.
    fn seen(second_starts: f64, segment_clock: bool, local: f64) -> Vec<f64> {
        let log = Rc::new(RefCell::new(Vec::new()));
        let (every, scene) = (Rc::clone(&log), Rc::clone(&log));
        let def = CapsuleDef::new(vec![define_scene("b", move |_| {
            let log = Rc::clone(&scene);
            move |f: &Frame<'_>, _: &mut World| {
                log.borrow_mut().extend([f.t, f.u, f.len, f.voice_at, f.seg.t0, f.seg.t1]);
            }
        })])
        .setup(move |_| {
            let log = Rc::clone(&every);
            move |t: f64, _: &mut World| log.borrow_mut().push(t)
        });
        let (mut engine, _) = Engine::new(def, &config(second_starts, segment_clock)).unwrap();
        engine.pose(second_starts + local);
        drop(engine);
        log.take()
    }

    #[test]
    fn a_clock_per_segment_makes_its_pictures_independent_of_the_past() {
        // 130 and 197 frames at 30 fps
        let (early, late) = (130.0 / 30.0, 197.0 / 30.0);
        let expected = vec![1.1, 1.1, 1.1, 4.0, 0.9, 0.0, 4.0];
        assert_eq!(seen(early, true, 1.1), expected);
        assert_eq!(seen(late, true, 1.1), expected);
        // the credits go on with the scene
        assert_eq!(seen(late, true, 4.5)[..3], [4.5, 4.5, 4.5]);
        // by default, the video's clock
        let video = seen(4.0, false, 1.0);
        assert_eq!(video[..2], [5.0, 5.0]);
        assert_eq!(video[5..], [4.0, 8.0]);
    }
}
