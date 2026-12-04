//! The word CODE written in bits: four rows of eight cubes (its ASCII codes), lit for 1, dark
//! for 0.

use chronophone_scene::prelude::*;

use crate::shared::{MINT, MONO};

const WORD: &str = "CODE";

struct Cube {
    mesh: Obj,
    bit: bool,
    row: usize,
    col: usize,
}

pub fn scene() -> SceneDef {
    define_scene("shannon", |ctx| {
        let group = ctx.group;
        let mut cubes = Vec::new();
        let mut digits = Vec::new();
        let mut letters = Vec::new();
        let geo = ctx.geometry(geometry::box_geometry(0.82, 0.82, 0.82, 1, 1, 1));
        for (r, ch) in WORD.chars().enumerate() {
            let code = ch as u32;
            let y = 1.65 - r as f64 * 1.1;
            let letter = text_sprite(
                ctx.world,
                &ch.to_string(),
                &TextSpriteOptions { font: "600 64px \"Space Grotesk\"".into(), color: "#6f86a3".into(), scale: 1.1 },
            );
            ctx[letter].position.set(-1.6, y, 0.0);
            ctx.add(group, letter);
            letters.push(letter);
            for c in 0..8 {
                let bit = (code >> (7 - c)) & 1 == 1;
                let mesh = ctx.mesh(
                    geo,
                    Material {
                        color: (if bit { 0x2a5c50 } else { 0x2a3446 }).into(),
                        emissive: (if bit { MINT } else { 0x000000 }).into(),
                        emissive_intensity: 0.0,
                        roughness: 0.5,
                        metalness: 0.3,
                        transparent: true,
                        ..Material::mesh_standard()
                    },
                );
                ctx[mesh].position.set(f64::from(c), y, 0.0);
                ctx.add(group, mesh);
                cubes.push(Cube { mesh, bit, row: r, col: c as usize });
                let d = text_sprite(
                    ctx.world,
                    if bit { "1" } else { "0" },
                    &TextSpriteOptions {
                        font: MONO.into(),
                        color: (if bit { "#04110d" } else { "#7f8aa0" }).into(),
                        scale: 0.42,
                    },
                );
                ctx[d].position.set(f64::from(c), y, 0.43);
                ctx[d].render_order = 2;
                ctx.add(group, d);
                digits.push(d);
            }
        }
        move |f: &Frame<'_>, w: &mut World| {
            let (u, len, voice_at) = (f.u, f.len, f.voice_at);
            for (cube, &d) in cubes.iter().zip(&digits) {
                let start = voice_at + 1.2 + cube.row as f64 * 1.3 + cube.col as f64 * 0.09;
                let k = smooth(start, start + 0.5, u);
                w[cube.mesh].rotation.set(lerp(PI, 0.0, k), 0.0, 0.0);
                w[cube.mesh].scale.set_scalar(k.max(0.0001));
                let m = w.mat(cube.mesh);
                m.opacity = k;
                m.emissive_intensity = if cube.bit { 0.55 * k } else { 0.0 };
                w.mat(d).opacity = smooth(start + 0.3, start + 0.6, u);
            }
            for (r, &l) in letters.iter().enumerate() {
                let r = r as f64;
                w.mat(l).opacity = smooth(voice_at + 0.8 + r * 1.3, voice_at + 1.3 + r * 1.3, u);
            }
            let k = smooth(0.0, len, u);
            let a = lerp(-0.35, 0.25, k);
            let dist = lerp(13.0, 10.5, k);
            w.camera.position.set(2.8 + sin(a) * dist, lerp(1.2, -0.3, k), cos(a) * dist);
            w.camera.look_at(2.0, 0.0, 0.0);
            w.fog.density = 0.01;
            w.bloom.strength = 0.7 + 0.15 * clamp01(sin(u * 2.0) * 0.5 + 0.5);
        }
    })
}
