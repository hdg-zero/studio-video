//! Tout est code: world setup and the ordered list of coded scenes.
//! The other segments (title, quotes, figures, chart, list, dates) are ready-made shots in
//! capsule.json.

use chronophone_scene::prelude::*;

mod ia;
mod image;
mod intro;
mod livecoding;
mod mathews;
mod miroir;
mod outro;
mod shader;
mod shannon;
mod shared;
mod son;
mod universel;

fn capsule() -> CapsuleDef {
    CapsuleDef::new(vec![
        intro::scene(),
        shannon::scene(),
        son::scene(),
        image::scene(),
        mathews::scene(),
        shader::scene(),
        livecoding::scene(),
        universel::scene(),
        ia::scene(),
        miroir::scene(),
        outro::scene(),
    ])
    .fonts(&[
        "600 64px \"Space Grotesk\"",
        "400 30px \"JetBrains Mono\"",
        "600 30px \"JetBrains Mono\"",
        "600 84px \"JetBrains Mono\"",
    ])
    .setup(|ctx| {
        let mut rng = create_rng("stars");
        let stars = make_points(ctx.world, starfield(1800, &mut rng, 60.0, 180.0), 0x7f9cc8, 0.4, 0.35);
        ctx.mat(stars).fog = false;
        let ambient = ctx.ambient_light(0x8090b0, 0.5);
        let root = ctx.scene;
        ctx.add_all(root, &[stars, ambient]);
        let key = ctx.directional_light(0xe8f4ff, 1.3);
        ctx[key].position.set(-8.0, 14.0, 12.0);
        ctx.add(root, key);
        move |t: f64, w: &mut World| {
            w[stars].rotation.y = t * 0.003;
        }
    })
}

chronophone_scene::capsule!(capsule());
