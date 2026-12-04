//! Live coding: the code of a loop is typed on a big screen while bars around it pulse to the
//! beat.

use chronophone_scene::prelude::*;

use crate::shared::{BLUE, MINT, PINK, code_panel};

const CODE: &[&str] = &[
    "live_loop :pulse do",
    "  sample :bd_haus",
    "  sleep 0.5",
    "end",
    "",
    "live_loop :nappe do",
    "  play chord(:e3, :minor).choose",
    "  sleep 0.25",
    "end",
];

const BARS: usize = 40;
const BPM: f64 = 120.0;

pub fn scene() -> SceneDef {
    define_scene("livecoding", |ctx| {
        let group = ctx.group;
        let mut panel = code_panel(ctx.world, CODE, 5.6, 1024);
        ctx[panel.mesh].position.set(2.6, 1.0, 0.0);
        ctx.add(group, panel.mesh);
        let bars = ctx.instanced_mesh(
            geometry::box_geometry(0.22, 1.0, 0.22, 1, 1, 1),
            Material { color: 0xffffff.into(), ..Material::mesh_basic() },
            BARS,
        );
        ctx.add(group, bars);
        // new THREE.GridHelper(40, 40, 0x1d3a44, 0x111a26)
        let floor_grid = ctx.line_segments(
            geometry::grid_helper_geometry(40.0, 40, Color::hex(0x1d3a44), Color::hex(0x111a26)),
            Material { vertex_colors: true, tone_mapped: false, ..Material::line_basic() },
        );
        ctx[floor_grid].position.y = -2.4;
        ctx.add(group, floor_grid);
        let (mint, blue, pink) = (Color::hex(MINT), Color::hex(BLUE), Color::hex(PINK));
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            let typed = smooth(voice_at + 0.3, voice_at + 7.0, u);
            panel.show(w, typed, floor(u * 2.5) % 2.0 == 0.0 || typed < 1.0, 1.0);
            let beat = t * BPM / 60.0;
            let kick = exp(-(beat % 1.0) * 5.0);
            let hat = exp(-((beat * 2.0) % 1.0) * 9.0);
            let live = smooth(voice_at + 2.0, voice_at + 4.0, u);
            for i in 0..BARS {
                let fi = i as f64;
                let a = PI * (0.1 + 0.8 * fi / (BARS - 1) as f64);
                let x = 2.6 + cos(a) * 7.5;
                let z = -sin(a) * 5.0 - 1.5;
                let band = sin(fi * 1.7) * 0.5 + 0.5;
                let h = 0.15 + live * (kick * (1.6 - band) * 2.2 + hat * band * 1.4 + 0.3 * sin(t * 3.0 + fi));
                let h = h.max(0.05);
                let mut m = Matrix4::make_scale(1.0, h, 1.0);
                m.set_position(x, -2.4 + h / 2.0, z);
                w.set_matrix_at(bars, i, &m);
                let c = mint.lerp(if i % 2 == 1 { pink } else { blue }, band).scaled(0.5 + 0.2 * kick * live);
                w.set_color_at(bars, i, c);
            }
            w.instances_need_update(bars);
            let k = smooth(0.0, len, u);
            let a = lerp(0.3, -0.2, k);
            w.camera.position.set(2.2 + sin(a) * 11.0, lerp(1.6, 0.9, k), cos(a) * 11.0 + 1.0);
            w.camera.look_at(2.2, 0.0, -1.0);
            w.fog.density = 0.012;
            w.bloom.strength = 0.65 + 0.25 * kick * live;
        }
    })
}
