//! A slow pull-back on a glowing sphere; replayed under the credits.

use chronophone_scene::prelude::*;

pub fn scene() -> SceneDef {
    define_scene("outro", |ctx| {
        let sphere = ctx.mesh(
            geometry::sphere_geometry(2.0, 48, 32),
            Material {
                color: 0x223044.into(),
                emissive: 0x7fe3ff.into(),
                emissive_intensity: 0.2,
                ..Material::mesh_standard()
            },
        );
        let group = ctx.group;
        ctx.add(group, sphere);

        move |f: &Frame<'_>, w: &mut World| {
            let k = smooth(0.0, f.len + 6.0, f.u);
            w.camera.position.set(0.0, lerp(1.0, 6.0, k), lerp(8.0, 24.0, k));
            w.camera.look_at(0.0, 0.0, 0.0);
        }
    })
}
