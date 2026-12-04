//! The play button again, slowly coming apart under the closing line and the credits.

use chronophone_scene::prelude::*;

use crate::shared::build_morph;

pub fn scene() -> SceneDef {
    define_scene("outro", |ctx| {
        let group = ctx.group;
        let morph = build_morph(ctx.world, group, &mut ctx.rng);
        move |f: &Frame<'_>, w: &mut World| {
            // clears the way for the closing line
            let end = f.voice_at + f.seg.dur;
            w.mat(morph.points).opacity = 0.75 - 0.6 * smooth(end - 0.6, end + 0.2, f.u);
            morph.pose(w, 1.0, f.t);
            w.camera.position.set(sin(f.u * 0.04) * 4.0, 0.5, lerp(20.0, 30.0, smooth(0.0, f.len + 6.0, f.u)));
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.4;
        }
    })
}
