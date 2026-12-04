//! A language model (a cloud of points) streams text into an editor; the program it writes
//! builds an object that appears beside it.

use chronophone_scene::prelude::*;

use crate::shared::{BLUE, MINT, code_panel};

const CODE: &[&str] = &[
    "# écrit par le modèle",
    "from studio import scene, noeud",
    "",
    "forme = noeud(p=2, q=3)",
    "scene.ajoute(forme)",
    "scene.anime(rotation=0.2)",
    "scene.rendu(\"video.mp4\")",
];
const N: usize = 1800;
const FLOW: usize = 300;

pub fn scene() -> SceneDef {
    define_scene("ia", |ctx| {
        let group = ctx.group;
        let brain_c = vec3(-3.6, -0.9, 0.0);
        let mut base = vec![0.0f32; N * 3];
        for i in 0..N {
            let a = ctx.rng.next() * PI * 2.0;
            let c = 2.0 * ctx.rng.next() - 1.0;
            let r = 1.6 * ctx.rng.next().cbrt();
            let s = sqrt(1.0 - c * c);
            base[i * 3..i * 3 + 3].copy_from_slice(&[(cos(a) * s * r) as f32, (c * r * 0.85) as f32, (sin(a) * s * r) as f32]);
        }
        let brain = make_points(ctx.world, base.clone(), BLUE, 0.07, 0.8);
        ctx.add(group, brain);

        let mut panel = code_panel(ctx.world, CODE, 6.2, 1024);
        ctx[panel.mesh].position.set(2.0, 0.3, 0.0);
        ctx.add(group, panel.mesh);

        let flow = make_points(ctx.world, vec![0.0; FLOW * 3], MINT, 0.09, 0.9);
        ctx.add(group, flow);
        let seeds: Vec<f32> = (0..FLOW * 2).map(|_| ctx.rng.next() as f32).collect();

        let knot_geo = ctx.geometry(geometry::torus_knot_geometry(0.9, 0.28, 160, 16, 2.0, 3.0));
        let knot = ctx.mesh(
            knot_geo,
            Material {
                color: 0x1d5446.into(),
                emissive: MINT.into(),
                emissive_intensity: 0.35,
                roughness: 0.4,
                metalness: 0.4,
                ..Material::mesh_standard()
            },
        );
        ctx[knot].position.set(7.2, 0.3, 0.0);
        ctx.add(group, knot);
        let wire = ctx.mesh(
            knot_geo,
            Material { color: MINT.into(), wireframe: true, transparent: true, opacity: 0.25, ..Material::mesh_basic() },
        );
        ctx.add(knot, wire);

        let target = {
            let p = ctx[panel.mesh].position;
            vec3(p.x - 2.9, p.y, 0.0)
        };
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            let pos = &mut w.geo(brain).position;
            for i in 0..N {
                let k = 1.0 + 0.04 * sin(t * 2.0 + i as f64 * 0.37);
                let b = |c: usize| f64::from(base[i * 3 + c]) * k;
                pos.set_xyz(i, brain_c.x + b(0), brain_c.y + b(1), brain_c.z + b(2));
            }
            pos.needs_update();

            let typing = smooth(voice_at + 5.0, voice_at + 13.0, u);
            panel.show(w, typing, floor(u * 2.5) % 2.0 == 0.0 || typing < 1.0, 1.0);
            let streaming =
                smooth(voice_at + 4.0, voice_at + 5.0, u) * (1.0 - smooth(voice_at + 13.0, voice_at + 14.0, u));
            let pos = &mut w.geo(flow).position;
            for i in 0..FLOW {
                let f = (t * 0.6 + f64::from(seeds[i * 2])) % 1.0;
                let y0 = (f64::from(seeds[i * 2 + 1]) - 0.5) * 1.2;
                pos.set_xyz(
                    i,
                    lerp(brain_c.x + 1.2, target.x, f),
                    lerp(brain_c.y + y0, target.y + y0 * 0.6, f) + sin(f * PI) * 0.5,
                    0.0,
                );
            }
            pos.needs_update();
            w.mat(flow).opacity = 0.9 * streaming;

            let built = smooth(voice_at + 12.5, voice_at + 14.5, u);
            w[knot].scale.set_scalar(built.max(0.0001));
            w[knot].rotation.set(t * 0.3, t * 0.45, 0.0);

            let k = smooth(0.0, len, u);
            w.camera.position.set(lerp(0.8, 2.0, k), lerp(0.8, 0.2, k), lerp(13.5, 12.5, k));
            w.camera.look_at(lerp(0.9, 1.6, k), -0.3, 0.0);
            w.fog.density = 0.006;
            w.bloom.strength = 0.7;
        }
    })
}
