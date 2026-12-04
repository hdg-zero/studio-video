//! An image as a grid of numbers: up close, each pixel is a column whose height is its
//! brightness; the camera rises, the columns flatten, and a sunset appears.

use chronophone_scene::prelude::*;

use crate::shared::MONO;

const W: usize = 64;
const H: usize = 36;
const S: f64 = 0.22;

/// Colour of the pixel (i, j) of a procedural sunset over the sea, components in [0, 1].
fn sunset(i: usize, j: usize) -> Color {
    let x = i as f64 / (W - 1) as f64;
    let y = 1.0 - j as f64 / (H - 1) as f64;
    let horizon = 0.42;
    let dx = x - 0.62;
    let sun = dx.hypot((y - 0.55) * 0.9);
    if y > horizon {
        let h = (y - horizon) / (1.0 - horizon);
        let sky = Color::rgb(lerp(0.95, 0.12, h), lerp(0.45, 0.1, h), lerp(0.25, 0.3, h));
        if sun < 0.11 { Color::rgb(1.0, 0.85, 0.55) } else { sky.lerp(Color::rgb(1.0, 0.6, 0.3), clamp01(0.18 - sun * 0.8) * 2.0) }
    } else {
        let d = (horizon - y) / horizon;
        let shimmer = dx.abs() < 0.08 - d * 0.04 && (j + i % 3) % 3 == 0;
        if shimmer {
            Color::rgb(0.95, 0.65, 0.35)
        } else {
            Color::rgb(lerp(0.3, 0.04, d), lerp(0.18, 0.08, d), lerp(0.25, 0.18, d))
        }
    }
}

pub fn scene() -> SceneDef {
    define_scene("image", |ctx| {
        let group = ctx.group;
        let n = W * H;
        let mesh = ctx.instanced_mesh(
            geometry::box_geometry(S * 0.9, S * 0.9, 1.0, 1, 1, 1),
            Material { color: 0xffffff.into(), ..Material::mesh_lambert() },
            n,
        );
        ctx.add(group, mesh);
        let front = ctx.directional_light(0xffffff, 1.6);
        ctx[front].position.set(6.0, -8.0, 12.0);
        ctx.add(group, front);
        let mut lum = vec![0.0f32; n];
        for j in 0..H {
            for i in 0..W {
                let c = sunset(i, j);
                lum[j * W + i] = (0.3 * c.r + 0.6 * c.g + 0.1 * c.b) as f32;
                // moderate brightness so the bloom does not wash the picture out
                ctx.set_color_at(mesh, j * W + i, c.scaled(0.72));
            }
        }
        let (ox, oy) = (2.4, -0.7);
        // the three numbers of one pixel, shown at the start
        let probe = 18 * W + 40;
        let c = sunset(40, 18);
        let rgb = text_sprite(
            ctx.world,
            &format!("({}, {}, {})", round(c.r * 255.0), round(c.g * 255.0), round(c.b * 255.0)),
            &TextSpriteOptions { font: MONO.into(), color: "#7cf0c8".into(), scale: 0.6 },
        );
        ctx.add(group, rgb);
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, voice_at) = (f.u, f.len, f.voice_at);
            let flat = smooth(voice_at + 3.0, voice_at + 9.0, u);
            for j in 0..H {
                for i in 0..W {
                    let id = j * W + i;
                    let h = lerp(0.1 + f64::from(lum[id]) * 1.8, 0.04, flat);
                    let mut m = Matrix4::make_scale(1.0, 1.0, h);
                    m.set_position(ox + (i as f64 - (W / 2) as f64) * S, oy + ((H / 2) as f64 - j as f64) * S, h / 2.0);
                    w.set_matrix_at(mesh, id, &m);
                }
            }
            w.instances_need_update(mesh);
            let (pi, pj) = ((probe % W) as f64, (probe / W) as f64);
            w[rgb].position.set(
                ox + (pi - (W / 2) as f64) * S + 0.2,
                oy + ((H / 2) as f64 - pj) * S + 0.3,
                lerp(0.1 + f64::from(lum[probe]) * 1.8, 0.04, flat) + 0.35,
            );
            w.mat(rgb).opacity =
                smooth(voice_at + 1.5, voice_at + 2.5, u) * (1.0 - smooth(voice_at + 6.0, voice_at + 7.5, u));

            let k = smooth(0.0, len * 0.8, u);
            let a = lerp(0.95, 0.0, k);
            let dist = lerp(9.5, 14.5, k);
            w.camera.position.set(ox + lerp(4.5, -1.2, k), oy - sin(a) * dist, 0.5 + cos(a) * dist);
            w.camera.look_at(ox + lerp(1.6, -2.0, k), oy + lerp(0.2, 0.6, k), 0.0);
            w.fog.density = 0.004;
            w.bloom.strength = 0.45;
        }
    })
}
