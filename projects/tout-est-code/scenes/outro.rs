//! Under the credits: the field of digits slows down and the camera drifts back into the dark.

use chronophone_scene::prelude::*;

use crate::shared::binary_field;

pub fn scene() -> SceneDef {
    define_scene("outro", |ctx| {
        let field = binary_field(ctx.world, &mut ctx.rng, 2200);
        let group = ctx.group;
        ctx.add(group, field.group);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t) = (f.u, f.len, f.t);
            let k = smooth(0.0, len + 8.0, u);
            field.pose(w, t, lerp(3.0, 0.8, k), lerp(2.0, 0.6, k), 1.0 - smooth(len - 1.0, len + 2.0, u) * 0.75);
            w.camera.position.set(sin(u * 0.05) * 3.0, lerp(0.0, 3.0, k), lerp(14.0, 22.0, k));
            w.camera.look_at(0.0, 0.0, -30.0);
            w.fog.density = 0.02;
            w.bloom.strength = 0.8;
        }
    })
}
