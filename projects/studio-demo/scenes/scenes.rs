//! The panopticon of the first capsule, reused as it is: it rises floor by floor, then the tower's gaze sweeps.

use chronophone_scene::prelude::*;

use crate::panoptique::{Options, Pose, build_panopticon};

pub fn scene() -> SceneDef {
    define_scene("scenes", |ctx| {
        let group = ctx.group;
        let pan = build_panopticon(ctx.world, group, &Options { ground: false, ..Options::default() });
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len) = (f.u, f.len);
            // stops before the roof closes: the cells stay visible from above
            let grow = 0.8 * smooth(0.1, len * 0.5, u);
            let lit = smooth(len * 0.3, len * 0.55, u);
            pan.pose(w, &Pose { phi: 2.2 + u * 0.6, cone: lit * 0.7, grow, band: lit, light: 1.2, ..Pose::default() });
            let ang = 2.2 + u * 0.1;
            let r = lerp(23.0, 19.0, smooth(0.0, len, u));
            w.camera.position.set(sin(ang) * r, lerp(15.0, 12.0, smooth(0.0, len, u)), cos(ang) * r);
            w.camera.look_at(-3.0, 2.0, 0.0);
            w.fog.density = 0.006;
            w.bloom.strength = 0.6;
        }
    })
}
