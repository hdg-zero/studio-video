//! A slowly turning wireframe form; the subject stays in the right half, away from the headline
//! (in a vertical video: centred, in the free space between the headline and the subtitles).

use chronophone_scene::prelude::*;

pub fn scene() -> SceneDef {
    define_scene("idee", |ctx| {
        let form = ctx.mesh(
            geometry::icosahedron_geometry(3.0, 1),
            Material { color: 0xffb35c.into(), wireframe: true, transparent: true, ..Material::mesh_basic() },
        );
        if ctx.portrait {
            ctx[form].position.y = 1.0;
        } else {
            ctx[form].position.x = 3.0;
        }
        let group = ctx.group;
        ctx.add(group, form);

        move |f: &Frame<'_>, w: &mut World| {
            w[form].rotation.set(f.t * 0.2, f.t * 0.3, 0.0);
            w.mat(form).opacity = smooth(0.0, 1.0, f.u) * (1.0 - smooth(f.len - 0.6, f.len, f.u));
            w[form].scale.set_scalar(0.8 + 0.2 * smooth(f.voice_at, f.voice_at + 2.0, f.u));
            w.camera.position.set(sin(f.u * 0.05) * 14.0, 2.0, cos(f.u * 0.05) * 14.0);
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.8;
        }
    })
}
