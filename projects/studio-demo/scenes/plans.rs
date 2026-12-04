//! The eight ready-made shots orbit the number: their names come out with the voice.

use chronophone_scene::prelude::*;

const NAMES: [&str; 8] = ["Image", "Vidéo", "Titre", "Citation", "Chiffre", "Liste", "Graphique", "Frise"];

pub fn scene() -> SceneDef {
    define_scene("plans", |ctx| {
        let group = ctx.group;
        let opts = TextSpriteOptions {
            color: "#ffd9a0".to_owned(),
            font: "500 60px \"Space Grotesk\"".to_owned(),
            scale: 1.15,
        };
        let labels: Vec<Obj> = NAMES
            .iter()
            .map(|name| {
                let sprite = text_sprite(ctx.world, name, &opts);
                ctx.add(group, sprite);
                sprite
            })
            .collect();
        move |f: &Frame<'_>, w: &mut World| {
            for (i, &sprite) in labels.iter().enumerate() {
                let a = i as f64 / NAMES.len() as f64 * PI * 2.0 + f.u * 0.16;
                w[sprite].position.set(cos(a) * 11.5, 0.6 + sin(a) * 4.8, sin(a) * 2.0);
                let at = f.voice_at + i as f64 * 0.28;
                w.mat(sprite).opacity = smooth(at, at + 0.4, f.u);
            }
            w.camera.position.set(0.0, 0.0, 18.0);
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.25;
        }
    })
}
