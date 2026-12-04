//! World setup and ordered scenes of the capsule.
//! One scene per segment of capsule.json, in `scenes/<segment id>.rs` (the render cache tracks each file).

use chronophone_scene::prelude::*;

mod idee;
mod intro;
mod outro;

fn capsule() -> CapsuleDef {
    CapsuleDef::new(vec![intro::scene(), idee::scene(), outro::scene()])
        .fonts(&["600 64px \"Space Grotesk\""])
        .setup(|ctx| {
            let mut rng = create_rng("stars");
            let stars = make_points(ctx.world, starfield(3000, &mut rng, 60.0, 180.0), 0x9fb8ff, 0.5, 0.7);
            ctx.mat(stars).fog = false;
            let ambient = ctx.ambient_light(0x8090b0, 0.4);
            let root = ctx.scene;
            ctx.add_all(root, &[stars, ambient]);
            let key = ctx.directional_light(0xffffff, 1.5);
            ctx[key].position.set(-10.0, 20.0, 10.0);
            ctx.add(root, key);
            move |t: f64, w: &mut World| {
                w[stars].rotation.y = t * 0.004;
            }
        })
}

chronophone_scene::capsule!(capsule());
