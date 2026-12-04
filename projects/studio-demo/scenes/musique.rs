//! A waveform across the screen: it breathes with the beat and shrinks while the voice speaks.

use chronophone_scene::prelude::*;

const BARS: usize = 72;

pub fn scene() -> SceneDef {
    define_scene("musique", |ctx| {
        let mesh = ctx.instanced_mesh(
            geometry::box_geometry(0.24, 1.0, 0.24, 1, 1, 1),
            Material { color: 0xffffff.into(), ..Material::mesh_basic() },
            BARS,
        );
        let group = ctx.group;
        ctx.add(group, mesh);
        let table = random_table(BARS, "wave");
        let edge = Color::hex(0x3f6ad8);
        let middle = Color::hex(0xffb35c);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at, dur) = (f.u, f.len, f.t, f.voice_at, f.seg.dur);
            let duck = 1.0
                - 0.45
                    * smooth(voice_at - 0.2, voice_at + 0.5, u)
                    * (1.0 - smooth(voice_at + dur, voice_at + dur + 0.4, u));
            for i in 0..BARS {
                let p = i as f64 / (BARS - 1) as f64 - 0.5;
                let x = p * 25.0;
                let shape = exp(-pow(p / 0.28, 2.0));
                let wave = 0.72 + 0.28 * sin(x * 0.9 + t * 3.1 + table.get(i as i64) * 2.5);
                let beat = 0.82 + 0.18 * sin(t * 6.4);
                let h = 0.18 + duck * 15.0 * shape * wave * beat;
                let mut m = Matrix4::make_scale(1.0, h, 1.0);
                m.set_position(x, -0.4, 0.0);
                w.set_matrix_at(mesh, i, &m);
                w.set_color_at(mesh, i, edge.lerp(middle, shape));
            }
            w.instances_need_update(mesh);
            let k = smooth(0.0, len, u);
            w.camera.position.set(lerp(-2.0, 2.0, k), 0.5, lerp(19.0, 17.0, k));
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.65;
        }
    })
}
