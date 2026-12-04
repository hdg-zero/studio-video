//! Scattered dust gathers into a play button, behind the title.

use chronophone_scene::prelude::*;

use crate::shared::build_morph;

pub fn scene() -> SceneDef {
    define_scene("intro", |ctx| {
        let group = ctx.group;
        let morph = build_morph(ctx.world, group, &mut ctx.rng);
        move |f: &Frame<'_>, w: &mut World| {
            morph.pose(w, smooth(0.0, f.len * 0.8, f.u), f.t);
            w.camera.position.set(sin(f.u * 0.05) * 3.0, 0.5, lerp(26.0, 21.0, smooth(0.0, f.len, f.u)));
            w.camera.look_at(0.0, 0.0, 0.0);
            // faint behind the title
            w.mat(morph.points).opacity = lerp(0.35, 0.5, smooth(f.len * 0.4, f.len * 0.85, f.u));
            w.bloom.strength = 0.4;
        }
    })
}
