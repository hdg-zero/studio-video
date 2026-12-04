//! A sound wave, then the same wave measured at regular intervals: bars appear left to right,
//! and once the curve fades only the list of numbers (the samples) remains.

use chronophone_scene::prelude::*;

use crate::shared::{BLUE, MINT, WARM};

const X0: f64 = -5.0;
const X1: f64 = 9.0;
const N: usize = 56;
const LINE_POINTS: usize = 400;

fn wave(x: f64, t: f64) -> f64 {
    1.1 * sin(x * 1.1 - t * 1.2) + 0.45 * sin(x * 2.6 + 1.0 - t * 1.9) + 0.22 * sin(x * 5.3 - t * 2.4)
}

pub fn scene() -> SceneDef {
    define_scene("son", |ctx| {
        let group = ctx.group;
        let line = ctx.line(
            BufferGeometry::from_positions(vec![0.0; LINE_POINTS * 3]),
            Material { color: BLUE.into(), transparent: true, ..Material::line_basic() },
        );
        ctx.add(group, line);
        let glow = make_points(ctx.world, vec![0.0; LINE_POINTS * 3], BLUE, 0.12, 0.5);
        ctx.add(group, glow);
        let bars = ctx.instanced_mesh(
            geometry::box_geometry(0.1, 1.0, 0.1, 1, 1, 1),
            Material { color: MINT.into(), transparent: true, opacity: 0.85, ..Material::mesh_basic() },
            N,
        );
        ctx.add(group, bars);
        let tips = make_points(ctx.world, vec![0.0; N * 3], WARM, 0.3, 1.0);
        ctx.add(group, tips);
        let axis = ctx.line(
            BufferGeometry::from_points(&[vec3(X0 - 0.5, 0.0, 0.0), vec3(X1 + 0.5, 0.0, 0.0)]),
            Material { color: 0x334055.into(), transparent: true, opacity: 0.8, ..Material::line_basic() },
        );
        ctx.add(group, axis);
        let hidden = Matrix4::make_scale(0.0001, 0.0001, 0.0001);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            let tt = t * 0.4;
            for o in [line, glow] {
                let pos = &mut w.geo(o).position;
                for i in 0..LINE_POINTS {
                    let x = lerp(X0, X1, i as f64 / (LINE_POINTS - 1) as f64);
                    pos.set_xyz(i, x, wave(x, tt), 0.0);
                }
                pos.needs_update();
            }
            let curve = 1.0 - smooth(voice_at + 11.0, voice_at + 13.5, u) * 0.85;
            w.mat(line).opacity = curve;
            w.mat(glow).opacity = 0.5 * curve;

            let sweep = smooth(voice_at + 4.5, voice_at + 9.0, u);
            for i in 0..N {
                let x = lerp(X0, X1, (i as f64 + 0.5) / N as f64);
                let on = sweep * N as f64 > i as f64;
                let y = wave(x, tt);
                if on && y.abs() > 0.01 {
                    let mut m = Matrix4::make_scale(1.0, y.abs(), 1.0);
                    m.set_position(x, y / 2.0, 0.0);
                    w.set_matrix_at(bars, i, &m);
                    w.geo(tips).position.set_xyz(i, x, y, 0.0);
                } else {
                    w.set_matrix_at(bars, i, &hidden);
                    w.geo(tips).position.set_xyz(i, x, 0.0, -200.0);
                }
            }
            w.instances_need_update(bars);
            w.geo(tips).position.needs_update();

            let k = smooth(0.0, len, u);
            w.camera.position.set(lerp(1.5, 3.2, k), lerp(0.6, 1.6, k), lerp(12.0, 10.5, k));
            w.camera.look_at(lerp(1.6, 2.6, k), -0.3, 0.0);
            w.fog.density = 0.008;
            w.bloom.strength = 0.75;
        }
    })
}
