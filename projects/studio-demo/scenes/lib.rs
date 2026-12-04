//! Démonstration du studio: world setup and the scenes.
//! The other segments are ready-made shots in capsule.json.

use chronophone_scene::prelude::*;

mod cerveau;
mod intro;
mod musique;
mod outro;
mod panoptique;
mod plans;
mod reseau;
mod scenes;
mod shared;
mod web;

fn capsule() -> CapsuleDef {
    CapsuleDef::new(vec![
        intro::scene(),
        web::scene(),
        musique::scene(),
        scenes::scene(),
        reseau::scene(),
        plans::scene(),
        outro::scene(),
    ])
    .fonts(&["600 44px \"JetBrains Mono\"", "600 64px \"Space Grotesk\"", "500 60px \"Space Grotesk\""])
    .setup(|ctx| {
        let mut rng = create_rng("dust");
        let dust = make_points(ctx.world, starfield(2500, &mut rng, 60.0, 180.0), 0x8fa8d8, 0.4, 0.5);
        ctx.mat(dust).fog = false;
        let ambient = ctx.ambient_light(0x8090b0, 0.45);
        let hemisphere = ctx.hemisphere_light(0x8090b0, 0x101218, 0.5);
        let root = ctx.scene;
        ctx.add_all(root, &[dust, ambient, hemisphere]);
        let key = ctx.directional_light(0xb0c0e0, 1.5);
        ctx[key].position.set(-10.0, 20.0, 12.0);
        ctx.add(root, key);
        move |t: f64, w: &mut World| {
            w[dust].rotation.y = t * 0.004;
        }
    })
}

chronophone_scene::capsule!(capsule());
