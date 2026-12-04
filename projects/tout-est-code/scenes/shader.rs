//! A plane whose every pixel is computed by a small formula (a real fragment shader), next to
//! that formula; a scanline sweeps down to reveal it.

use chronophone_scene::prelude::*;

use crate::shared::code_panel;

const CODE: &[&str] = &[
    "// pour chaque pixel :",
    "vec2 p = uv * 3.0;",
    "float v = sin(p.x * 2.0 + t)",
    "        + sin(p.y * 3.0 - t)",
    "        + sin(length(p) * 4.0);",
    "color = palette(v);",
];

const FRAG: &str = "
fn palette(v: f32) -> vec3f {
    return 0.5 + 0.45 * cos(6.2831 * (vec3f(0.0, 0.33, 0.67) + v * 0.18 + vec3f(0.1, 0.2, 0.35)));
}

fn fragment(in: ShaderInput) -> vec4f {
    let p = (in.uv - 0.5) * vec2f(16.0 / 9.0, 1.0) * 3.0;
    let t = u.uTime;
    let v = sin(p.x * 2.0 + t) + sin(p.y * 3.0 - t) + sin(length(p + vec2f(sin(t * 0.3), 0.0)) * 4.0);
    var col = palette(v) * 0.62;
    let line = 1.0 - in.uv.y;
    let shown = step(line, u.uReveal);
    // GLSL's smoothstep(0.02, 0.0, x), whose edges are reversed
    let edge = (1.0 - smoothstep(0.0, 0.02, abs(line - u.uReveal))) * (1.0 - step(1.0, u.uReveal));
    col = col * shown + vec3f(0.5, 0.95, 0.8) * edge;
    return vec4f(col, 1.0);
}
";

pub fn scene() -> SceneDef {
    define_scene("shader", |ctx| {
        let group = ctx.group;
        let mat = ctx.shader_material(ShaderDef::new(FRAG).uniform("uTime", 0.0).uniform("uReveal", 0.0));
        let screen = ctx.mesh(geometry::plane_geometry(8.0, 4.5, 1, 1), mat);
        ctx[screen].position.set(3.6, 0.2, 0.0);
        ctx[screen].rotation.y = -0.18;
        ctx.add(group, screen);
        let frame = ctx.line_segments(
            geometry::edges_geometry(&geometry::plane_geometry(8.12, 4.62, 1, 1), 1.0),
            Material { color: 0x7cf0c8.into(), transparent: true, opacity: 0.5, ..Material::line_basic() },
        );
        ctx[frame].position = ctx[screen].position;
        ctx[frame].rotation = ctx[screen].rotation;
        ctx.add(group, frame);
        let mut panel = code_panel(ctx.world, CODE, 4.4, 1024);
        ctx[panel.mesh].position.set(-1.6, -1.6, 1.6);
        ctx[panel.mesh].rotation.y = 0.2;
        ctx.add(group, panel.mesh);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, t, voice_at) = (f.u, f.len, f.t, f.voice_at);
            panel.show(w, smooth(voice_at, voice_at + 5.0, u), true, 1.0);
            let m = &mut w[mat];
            m.set_uniform("uTime", t * 0.8);
            m.set_uniform("uReveal", smooth(voice_at + 3.0, voice_at + 8.0, u) * 1.02);
            let k = smooth(0.0, len, u);
            let a = lerp(-0.25, 0.12, k);
            w.camera.position.set(2.0 + sin(a) * 11.0, lerp(0.8, 0.2, k), cos(a) * 11.0);
            w.camera.look_at(lerp(2.0, 2.4, k), -0.2, 0.0);
            w.fog.density = 0.005;
            w.bloom.strength = 0.55;
        }
    })
}
