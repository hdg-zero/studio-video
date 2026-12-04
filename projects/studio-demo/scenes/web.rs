//! A globe of points on the right, with searches arcing from one point to another.

use chronophone_scene::prelude::*;

const ARCS: usize = 12;
const STEPS: usize = 40;

/// A random point on the globe's surface.
fn on(rng: &mut Rng) -> Vector3 {
    let y = rng.next() * 2.0 - 1.0;
    let a = rng.next() * PI * 2.0;
    let r = sqrt(1.0 - y * y);
    vec3(r * cos(a), y, r * sin(a)) * 5.0
}

pub fn scene() -> SceneDef {
    define_scene("web", |ctx| {
        let mut rng = create_rng("web-globe");
        let globe = ctx.group();
        ctx[globe].position.set(6.0, 1.4, 0.0);
        let group = ctx.group;
        ctx.add(group, globe);
        let mut cloud = vec![0.0f32; 9000];
        for i in 0..3000 {
            let p = on(&mut rng);
            cloud[i * 3..i * 3 + 3].copy_from_slice(&[p.x as f32, p.y as f32, p.z as f32]);
        }
        let points = make_points(ctx.world, cloud, 0x8fbaff, 0.13, 0.95);
        ctx.add(globe, points);
        let arcs: Vec<(Obj, f64)> = (0..ARCS)
            .map(|_| {
                let a = on(&mut rng);
                let b = on(&mut rng);
                let pts: Vec<Vector3> = (0..=STEPS)
                    .map(|i| {
                        let k = i as f64 / STEPS as f64;
                        a.lerp(b, k).normalized() * (5.0 + 1.4 * sin(k * PI))
                    })
                    .collect();
                let line = ctx.line(
                    BufferGeometry::from_points(&pts),
                    Material { color: 0xffb35c.into(), transparent: true, opacity: 0.9, ..Material::line_basic() },
                );
                ctx.add(globe, line);
                (line, rng.next() * 4.5)
            })
            .collect();
        move |f: &Frame<'_>, w: &mut World| {
            w[globe].rotation.y = f.u * 0.14;
            for &(line, at) in &arcs {
                let n = round(smooth(at, at + 0.9, f.u) * (STEPS + 1) as f64);
                w.geo(line).set_draw_range(0, n as usize);
            }
            w.camera.position.set(0.0, 0.0, 24.0 - 1.5 * smooth(0.0, f.len, f.u));
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.8;
        }
    })
}
