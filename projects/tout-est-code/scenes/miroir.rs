//! The camera faces the very code of this scene; its glyphs come loose as points and gather into
//! a turning sphere of light: what you are watching is that code, computed.

use chronophone_scene::prelude::*;

use crate::shared::{MINT, code_cloud, code_panel};

const CODE: &[&str] = &[
    "export default defineScene('miroir', (ctx) => {",
    "  const panel = codePanel(CODE, 7);",
    "  const cloud = codeCloud(CODE, N, rng);",
    "  return ({ u, len, t }) => {",
    "    const k = smooth(4, 10, u);",
    "    morph(cloud, sphere, k);",
    "    camera.lookAt(0, 0, 0);",
    "  };",
    "});",
];
const N: usize = 5000;
const W: f64 = 7.4;

pub fn scene() -> SceneDef {
    define_scene("miroir", |ctx| {
        let group = ctx.group;
        let mut panel = code_panel(ctx.world, CODE, W, 1280);
        ctx[panel.mesh].position.set(1.6, 0.0, 0.0);
        ctx.add(group, panel.mesh);
        let from = code_cloud(CODE, N, &mut ctx.rng, W, 1280);
        let mut to = vec![0.0f32; N * 3];
        let mut delay = vec![0.0f32; N];
        for i in 0..N {
            let y = 1.0 - 2.0 * (i as f64 + 0.5) / N as f64;
            let r = sqrt(1.0 - y * y);
            let a = i as f64 * 2.39996;
            to[i * 3..i * 3 + 3].copy_from_slice(&[(cos(a) * r * 2.2) as f32, (y * 2.2) as f32, (sin(a) * r * 2.2) as f32]);
            delay[i] = ((f64::from(from[i * 3]) / W + 0.5) * 0.5 + ctx.rng.next() * 0.2) as f32;
        }
        let pts = make_points(ctx.world, from.clone(), MINT, 0.05, 0.95);
        ctx.add(group, pts);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            let go = (u - (voice_at + 3.0)) / 6.0;
            let rot = t * 0.4;
            let (cr, sr) = (cos(rot), sin(rot));
            let pos = &mut w.geo(pts).position;
            for i in 0..N {
                let k = smooth(0.0, 1.0, clamp01(go - f64::from(delay[i])) * 1.4);
                let [tx, ty, tz] = [to[i * 3], to[i * 3 + 1], to[i * 3 + 2]].map(f64::from);
                let sx = tx * cr + tz * sr + 3.2;
                let sz = -tx * sr + tz * cr;
                let fx = f64::from(from[i * 3]) + 1.6;
                let [fy, fz] = [from[i * 3 + 1], from[i * 3 + 2]].map(f64::from);
                let lift = sin(k * PI) * 1.2;
                pos.set_xyz(i, lerp(fx, sx, k), lerp(fy, ty, k) + lift * 0.3, lerp(fz, sz, k) + lift);
            }
            pos.needs_update();
            let dissolve = smooth(voice_at + 2.5, voice_at + 5.0, u);
            panel.show(w, 1.0, false, 1.0 - dissolve);
            w.mat(pts).opacity = 0.95 * smooth(voice_at + 2.0, voice_at + 3.5, u);
            let k = smooth(0.0, len, u);
            w.camera.position.set(lerp(1.2, 2.2, k), lerp(-0.2, 0.6, k), lerp(7.5, 10.0, k));
            w.camera.look_at(lerp(1.4, 2.4, k), 0.0, 0.0);
            w.fog.density = 0.004;
            w.bloom.strength = 0.8;
        }
    })
}
