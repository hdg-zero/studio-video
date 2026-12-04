//! A program types itself; when it is complete, the wave it computes flows out below it.

use chronophone_scene::prelude::*;

use crate::shared::{WARM, code_panel};

const CODE: &[&str] = &[
    "// un son calculé, pas enregistré",
    "for (let n = 0; n < 17 * rate; n++) {",
    "  t = n / rate",
    "  s = sin(2 * PI * 440 * t)",
    "  s += 0.5 * sin(2 * PI * 660 * t)",
    "  s *= enveloppe(t)",
    "  out(s)",
    "}",
];

const P: usize = 500;
const X0: f64 = -5.0;
const X1: f64 = 10.0;

pub fn scene() -> SceneDef {
    define_scene("mathews", |ctx| {
        let group = ctx.group;
        let mut panel = code_panel(ctx.world, CODE, 6.2, 1024);
        ctx[panel.mesh].position.set(3.4, 0.9, 0.0);
        ctx.add(group, panel.mesh);
        let wave = make_points(ctx.world, vec![0.0; P * 3], WARM, 0.14, 0.9);
        ctx.add(group, wave);
        let line = ctx.line(
            BufferGeometry::from_positions(vec![0.0; P * 3]),
            Material { color: WARM.into(), transparent: true, opacity: 0.8, ..Material::line_basic() },
        );
        ctx.add(group, line);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            let typed = smooth(voice_at + 0.5, voice_at + 9.0, u);
            panel.show(w, typed, floor(u * 2.5) % 2.0 == 0.0 || typed < 1.0, 1.0);
            let flow = smooth(voice_at + 9.0, voice_at + 13.0, u);
            // the points and the line share one position array in the TypeScript scene
            for o in [wave, line] {
                let pos = &mut w.geo(o).position;
                for i in 0..P {
                    let f = i as f64 / (P - 1) as f64;
                    let x = lerp(X0, X1, f);
                    let env = pow(sin(PI * f), 0.6);
                    let shown = f <= flow;
                    let y = if shown { -2.3 + env * 0.7 * (sin(x * 4.0 - t * 6.0) + 0.5 * sin(x * 6.0 - t * 9.0)) } else { -2.3 };
                    pos.set_xyz(i, x, y, if shown { 0.0 } else { -300.0 });
                }
                pos.needs_update();
            }
            w.geo(line).set_draw_range(0, floor(P as f64 * flow) as usize);
            let k = smooth(0.0, len, u);
            w.camera.position.set(lerp(4.2, 2.2, k), lerp(0.2, -0.6, k), lerp(9.5, 11.5, k));
            w.camera.look_at(lerp(2.6, 2.2, k), -0.4, 0.0);
            w.fog.density = 0.006;
            w.bloom.strength = 0.6;
        }
    })
}
