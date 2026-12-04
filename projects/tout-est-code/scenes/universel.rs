//! One universal machine: a core of code sends streams of particles to a sound, an image, a text
//! and another program, which light up one after the other.

use chronophone_scene::prelude::*;

use crate::shared::{BLUE, MINT, PINK, WARM};

const TARGETS: [(&str, u32, f64); 4] =
    [("son", WARM, 2.4), ("image", BLUE, 0.75), ("texte", PINK, -0.75), ("programme", MINT, -2.4)];
const PER: usize = 260;
const R: f64 = 4.2;

pub fn scene() -> SceneDef {
    define_scene("universel", |ctx| {
        let group = ctx.group;
        let center = vec3(2.6, -0.2, 0.0);
        let core = ctx.mesh(
            geometry::icosahedron_geometry(1.1, 1),
            Material { color: MINT.into(), wireframe: true, transparent: true, opacity: 0.7, ..Material::mesh_basic() },
        );
        ctx[core].position = center;
        ctx.add(group, core);
        let core_glow = make_points(ctx.world, vec![center.x as f32, center.y as f32, center.z as f32], MINT, 4.0, 0.5);
        ctx.add(group, core_glow);
        let brace = text_sprite(
            ctx.world,
            "{ }",
            &TextSpriteOptions { font: "600 64px \"JetBrains Mono\"".into(), color: "#e9fff8".into(), scale: 0.8 },
        );
        ctx[brace].position = center;
        ctx.add(group, brace);

        let ends: Vec<Vector3> = TARGETS
            .iter()
            .map(|&(_, _, angle)| vec3(center.x + cos(angle) * R, center.y + sin(angle) * R * 0.62, 0.0))
            .collect();
        let labels: Vec<Obj> = TARGETS
            .iter()
            .zip(&ends)
            .map(|(&(label, color, _), &end)| {
                let opts = TextSpriteOptions {
                    font: "600 64px \"Space Grotesk\"".into(),
                    color: format!("#{:06x}", Color::hex(color).get_hex()),
                    scale: 0.75,
                };
                let s = text_sprite(ctx.world, label, &opts);
                ctx[s].position = end;
                ctx.add(group, s);
                s
            })
            .collect();
        let streams: Vec<(Obj, Vec<f32>)> = TARGETS
            .iter()
            .map(|&(_, color, _)| {
                let pts = make_points(ctx.world, vec![0.0; PER * 3], color, 0.11, 0.9);
                ctx.add(group, pts);
                (pts, (0..PER * 2).map(|_| ctx.rng.next() as f32).collect())
            })
            .collect();
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            w[core].rotation.set(t * 0.2, t * 0.3, 0.0);
            for (i, ((&label, &end), (pts, seed))) in labels.iter().zip(&ends).zip(&streams).enumerate() {
                let start = voice_at + 9.0 + i as f64 * 1.6;
                let on = smooth(start, start + 1.0, u);
                w.mat(label).opacity = on;
                let ctrl = center.lerp(end, 0.5) + vec3(0.0, 0.0, 2.2);
                let pos = &mut w.geo(*pts).position;
                for j in 0..PER {
                    let f = ((t * 0.35 + f64::from(seed[j * 2])) % 1.0) * 0.92;
                    let wob = (f64::from(seed[j * 2 + 1]) - 0.5) * 0.4;
                    let a = 1.0 - f;
                    pos.set_xyz(
                        j,
                        a * a * center.x + 2.0 * a * f * ctrl.x + f * f * end.x,
                        a * a * center.y + 2.0 * a * f * (ctrl.y + wob) + f * f * end.y,
                        a * a * center.z + 2.0 * a * f * (ctrl.z + wob) + f * f * end.z,
                    );
                }
                pos.needs_update();
                w.mat(*pts).opacity = 0.9 * on;
            }
            let k = smooth(0.0, len, u);
            let a = lerp(0.35, -0.3, k);
            w.camera.position.set(center.x - 0.8 + sin(a) * 12.0, lerp(1.5, 0.4, k), cos(a) * 12.0);
            w.camera.look_at(center.x - 0.8, center.y, 0.0);
            w.fog.density = 0.006;
            w.bloom.strength = 0.75;
        }
    })
}
