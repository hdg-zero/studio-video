//! The neurons of the memory capsule, reused as they are.

use chronophone_scene::prelude::*;

use crate::cerveau::{NetworkOptions, build_network, build_neuron, neuron_pulses};

pub fn scene() -> SceneDef {
    define_scene("reseau", |ctx| {
        let group = ctx.group;
        let net = build_network(ctx.world, group, &NetworkOptions { seed: "demo", ..NetworkOptions::default() });
        let hero = build_neuron(ctx.world, group, &mut create_rng("demo-hero"), 0x3fb6c8, 7, 6.0);
        ctx[hero.group].position.set(1.0, 0.5, 0.0);
        let pulses = neuron_pulses(ctx.world, group, hero.branches, 90, "demo-pulses", 0xffc46b, 0.35);
        move |f: &Frame<'_>, w: &mut World| {
            net.pose(w, f.t, 1.0);
            pulses.pose(w, f.t, 1.0);
            w[hero.group].rotation.y = f.t * 0.08;
            let k = smooth(0.0, f.len, f.u);
            w.camera.position.set(lerp(-5.0, 1.0, k), lerp(4.0, 1.5, k), lerp(20.0, 12.0, k));
            w.camera.look_at(1.0, 0.0, 0.0);
            w.fog.density = 0.008;
            w.bloom.strength = 1.05;
        }
    })
}
