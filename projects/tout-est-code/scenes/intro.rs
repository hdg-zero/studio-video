//! The camera flies through a cloud of flickering ones and zeros: everything on screen is numbers.

use chronophone_scene::prelude::*;

use crate::shared::{MINT, binary_field};

pub fn scene() -> SceneDef {
    define_scene("intro", |ctx| {
        let field = binary_field(ctx.world, &mut ctx.rng, 2600);
        let group = ctx.group;
        ctx.add(group, field.group);
        let glow = make_points(ctx.world, vec![0.0, 0.0, -60.0], MINT, 40.0, 0.35);
        ctx.mat(glow).fog = false;
        ctx.add(group, glow);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t) = (f.u, f.len, f.t);
            let k = smooth(0.0, len, u);
            field.pose(w, t, lerp(4.0, 14.0, k), 3.0, smooth(0.0, 1.5, u));
            w.camera.position.set(sin(u * 0.15) * 1.5, cos(u * 0.12) * 0.8, 14.0);
            w.camera.look_at(sin(u * 0.1) * 2.0, 0.0, -40.0);
            w.camera.rotation.z = lerp(0.1, -0.05, k);
            w.fog.density = 0.018;
            w.bloom.strength = 0.9;
        }
    })
}
