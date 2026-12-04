//! Particles spiralling into a glowing core while the title card is shown.

use chronophone_scene::prelude::*;

const N: usize = 5000;

pub fn scene() -> SceneDef {
    define_scene("intro", |ctx| {
        // Float32Array.from: the draws are kept as 32-bit floats
        let radius: Vec<f32> = (0..N).map(|_| (4.0 + ctx.rng.next() * 14.0) as f32).collect();
        let angle: Vec<f32> = (0..N).map(|_| (ctx.rng.next() * PI * 2.0) as f32).collect();
        let height: Vec<f32> = (0..N).map(|_| ((ctx.rng.next() - 0.5) * 2.0) as f32).collect();
        let cloud = make_points(ctx.world, vec![0.0; N * 3], 0x7fe3ff, 0.08, 1.0);
        let core = make_points(ctx.world, vec![0.0; 3], 0xffc861, 3.0, 1.0);
        let group = ctx.group;
        ctx.add_all(group, &[cloud, core]);

        move |f: &Frame<'_>, w: &mut World| {
            let k = smooth(0.0, f.len, f.u);
            let pos = &mut w.geo(cloud).position;
            for i in 0..N {
                let r = f64::from(radius[i]) * pow(1.0 - k * 0.85, 2.2);
                let a = f64::from(angle[i]) + f.t * (0.6 / r.max(0.3));
                pos.set_xyz(i, cos(a) * r, f64::from(height[i]) * r * 0.15, sin(a) * r);
            }
            pos.needs_update();
            w.mat(core).size = 3.0 + sin(f.t * 3.0) * 0.4;
            w.camera.position.set(0.0, lerp(14.0, 6.0, k), lerp(22.0, 12.0, k));
            w.camera.look_at(0.0, 0.0, 0.0);
        }
    })
}
