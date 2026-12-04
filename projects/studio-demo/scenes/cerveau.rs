//! The neurons of the capsule `cerveau-memoire` (port of its `scenes/shared.ts`, the parts this
//! capsule uses): a network of neurons with pulses travelling along its axons (`build_network`)
//! and a close-up neuron made of tubes (`build_neuron`).

use chronophone_scene::prelude::*;

pub const GOLD: u32 = 0xffc46b;
pub const DEEP: u32 = 0x1c4a66;

/// Position along a polyline stored as a flat `[x, y, z, …]` array, `k ∈ [0, 1]`.
fn along(path: &[f32], k: f64, out: &mut [f32], at: usize) {
    let n = path.len() / 3 - 1;
    let f = k * n as f64;
    let i = (floor(f) as usize).min(n - 1);
    let w = f - i as f64;
    for c in 0..3 {
        let a = f64::from(path[i * 3 + c]);
        let b = f64::from(path[(i + 1) * 3 + c]);
        out[at + c] = (a + (b - a) * w) as f32;
    }
}

fn jitter(rng: &mut Rng) -> Vector3 {
    let x = rng.next() - 0.5;
    let y = rng.next() - 0.5;
    let z = rng.next() - 0.5;
    vec3(x, y, z)
}

pub struct NetworkOptions {
    pub seed: &'static str,
    pub neurons: usize,
    /// Half-size of the volume, in world units.
    pub spread: [f64; 3],
    pub links: usize,
    pub pulses: usize,
    pub soma_size: f64,
}

impl Default for NetworkOptions {
    fn default() -> Self {
        Self { seed: "network", neurons: 170, spread: [24.0, 12.0, 24.0], links: 3, pulses: 420, soma_size: 0.2 }
    }
}

pub struct Network {
    #[allow(dead_code)]
    pub group: Obj,
    paths: Vec<Vec<f32>>,
    somas: Obj,
    sparks: Obj,
    phase: Vec<f32>,
    speed: Vec<f32>,
    route: Vec<u16>,
    firing: Vec<f32>,
    rate: Vec<f32>,
}

/// Neurons scattered in a box, linked to their neighbours, with pulses running on the links.
pub fn build_network(w: &mut World, parent: Obj, o: &NetworkOptions) -> Network {
    let NetworkOptions { seed, neurons, spread, links, pulses, soma_size } = *o;
    let mut rng = create_rng(seed);
    let group = w.group();
    w.add(parent, group);
    let mut pos: Vec<Vector3> = Vec::with_capacity(neurons);
    for _ in 0..neurons {
        let x = (rng.next() * 2.0 - 1.0) * spread[0];
        let y = (rng.next() * 2.0 - 1.0) * spread[1];
        let z = (rng.next() * 2.0 - 1.0) * spread[2];
        pos.push(vec3(x, y, z));
    }
    let mut lines: Vec<f64> = Vec::new();
    let mut paths: Vec<Vec<f32>> = Vec::new();
    let add_curve = |curve: &CatmullRomCurve3, samples: usize, lines: &mut Vec<f64>| -> Vec<f32> {
        let pts = curve.get_points(samples);
        let mut path = vec![0.0f32; pts.len() * 3];
        for (i, p) in pts.iter().enumerate() {
            path[i * 3..i * 3 + 3].copy_from_slice(&[p.x as f32, p.y as f32, p.z as f32]);
            if let Some(q) = pts.get(i + 1) {
                lines.extend([p.x, p.y, p.z, q.x, q.y, q.z]);
            }
        }
        path
    };
    let wobble = |a: Vector3, b: Vector3, amount: f64, rng: &mut Rng| -> CatmullRomCurve3 {
        let mut mid = |k: f64| a.lerp(b, k) + jitter(rng) * amount;
        let m1 = mid(0.33);
        let m2 = mid(0.66);
        CatmullRomCurve3::new(vec![a, m1, m2, b])
    };
    for (i, &a) in pos.iter().enumerate() {
        let mut near: Vec<(usize, f64)> =
            pos.iter().enumerate().map(|(j, &b)| (j, a.distance_to_squared(b))).filter(|n| n.0 != i).collect();
        near.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
        for l in 0..links {
            let b = pos[near.get(l).map_or(0, |n| n.0)];
            let curve = wobble(a, b, a.distance_to(b) * 0.35, &mut rng);
            paths.push(add_curve(&curve, 9, &mut lines));
        }
        // short dendrites around the soma
        for _ in 0..5 {
            let tip = a + jitter(&mut rng) * 2.6;
            let curve = wobble(a, tip, 0.5, &mut rng);
            add_curve(&curve, 4, &mut lines);
        }
    }

    let geometry = BufferGeometry { position: Attribute::from_f64(&lines, 3), ..BufferGeometry::default() };
    let segments = w.line_segments(
        geometry,
        Material {
            color: 0x2f8fa8.into(),
            transparent: true,
            opacity: 0.5,
            blending: Blending::Additive,
            depth_write: false,
            ..Material::line_basic()
        },
    );
    w.add(group, segments);

    let somas = w.instanced_mesh(
        geometry::icosahedron_geometry(1.0, 1),
        Material { color: 0xffffff.into(), ..Material::mesh_basic() },
        neurons,
    );
    for (i, p) in pos.iter().enumerate() {
        let s = soma_size * (0.7 + rng.next() * 0.8);
        let mut m = Matrix4::make_scale(s, s, s);
        m.set_position(p.x, p.y, p.z);
        w.set_matrix_at(somas, i, &m);
        w.set_color_at(somas, i, Color::hex(DEEP));
    }
    w.add(group, somas);

    let phase: Vec<f32> = (0..pulses).map(|_| rng.next() as f32).collect();
    let speed: Vec<f32> = (0..pulses).map(|_| (0.18 + rng.next() * 0.3) as f32).collect();
    let route: Vec<u16> = (0..pulses).map(|_| floor(rng.next() * paths.len() as f64) as u16).collect();
    let firing: Vec<f32> = (0..neurons).map(|_| (rng.next() * 40.0) as f32).collect();
    let rate: Vec<f32> = (0..neurons).map(|_| (0.5 + rng.next() * 1.2) as f32).collect();
    let sparks = make_points(w, vec![0.0; pulses * 3], GOLD, 0.34, 1.0);
    w.add(group, sparks);
    Network { group, paths, somas, sparks, phase, speed, route, firing, rate }
}

impl Network {
    /// Poses pulses and somas; `level` scales the activity (0: silent network).
    pub fn pose(&self, w: &mut World, t: f64, level: f64) {
        let attr = &mut w.geo(self.sparks).position;
        for i in 0..self.phase.len() {
            let k = (t * f64::from(self.speed[i]) + f64::from(self.phase[i])) % 1.0;
            along(&self.paths[usize::from(self.route[i])], k, &mut attr.array, i * 3);
        }
        attr.needs_update();
        w.mat(self.sparks).opacity = level;
        let dim = Color::hex(DEEP);
        let hot = Color::hex(GOLD);
        for i in 0..self.rate.len() {
            let beat = sin(t * f64::from(self.rate[i]) + f64::from(self.firing[i]));
            let flash = pow(beat.max(0.0), 10.0) * level;
            w.set_color_at(self.somas, i, dim.lerp(hot, flash * 0.85));
        }
        w.instances_need_update(self.somas);
    }
}

pub struct Neuron {
    pub group: Obj,
    #[allow(dead_code)]
    pub material: Mat,
    /// Polylines of the branches, for pulses.
    pub branches: Vec<Vec<f32>>,
}

struct Grower<'a> {
    w: &'a mut World,
    rng: &'a mut Rng,
    group: Obj,
    material: Mat,
    branches: Vec<Vec<f32>>,
}

impl Grower<'_> {
    fn grow(&mut self, from: Vector3, dir: Vector3, length: f64, radius: f64, depth: u32) {
        let mut pts = vec![from];
        let mut d = dir;
        for i in 0..4 {
            d = (d + jitter(self.rng) * 0.6).normalized();
            pts.push(pts[i].add_scaled(d, length / 4.0));
        }
        let end = pts[4];
        let curve = CatmullRomCurve3::new(pts);
        let tube = self.w.mesh(geometry::tube_geometry(&curve, 16, radius, 6, false), self.material);
        self.w.add(self.group, tube);
        let sampled = curve.get_points(24);
        let path: Vec<f32> = sampled.iter().flat_map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect();
        self.branches.push(path);
        if depth > 0 {
            for _ in 0..2 {
                self.grow(end, d, length * 0.62, radius * 0.6, depth - 1);
            }
        }
    }
}

/// A close-up neuron: a soma and branching tubes that thin towards their tips.
pub fn build_neuron(w: &mut World, parent: Obj, rng: &mut Rng, color: u32, branch_count: usize, reach: f64) -> Neuron {
    let group = w.group();
    w.add(parent, group);
    let material = w.material(Material {
        color: color.into(),
        emissive: color.into(),
        emissive_intensity: 0.25,
        roughness: 0.5,
        metalness: 0.1,
        ..Material::mesh_standard()
    });
    let soma = w.mesh(geometry::icosahedron_geometry(0.85, 3), material);
    w[soma].scale.set(1.0, 0.85, 0.95);
    w.add(group, soma);
    let mut grower = Grower { w, rng, group, material, branches: Vec::new() };
    for b in 0..branch_count {
        let a = b as f64 / branch_count as f64 * PI * 2.0 + grower.rng.next();
        let y = (grower.rng.next() - 0.5) * 1.2;
        let dir = vec3(cos(a), y, sin(a)).normalized();
        let from = dir * 0.6;
        let length = reach * (0.7 + grower.rng.next() * 0.5);
        grower.grow(from, dir, length, 0.13, 2);
    }
    Neuron { group, material, branches: grower.branches }
}

pub struct Pulses {
    branches: Vec<Vec<f32>>,
    route: Vec<u16>,
    phase: Vec<f32>,
    points: Obj,
}

/// Moves `count` dots along `branches`, away from the soma.
pub fn neuron_pulses(
    w: &mut World,
    parent: Obj,
    branches: Vec<Vec<f32>>,
    count: usize,
    seed: &str,
    color: u32,
    size: f64,
) -> Pulses {
    let mut rng = create_rng(seed);
    let route: Vec<u16> = (0..count).map(|_| floor(rng.next() * branches.len() as f64) as u16).collect();
    let phase: Vec<f32> = (0..count).map(|_| rng.next() as f32).collect();
    let points = make_points(w, vec![0.0; count * 3], color, size, 1.0);
    w.add(parent, points);
    Pulses { branches, route, phase, points }
}

impl Pulses {
    pub fn pose(&self, w: &mut World, t: f64, level: f64) {
        let attr = &mut w.geo(self.points).position;
        for i in 0..self.route.len() {
            let k = (t * 0.4 + f64::from(self.phase[i])) % 1.0;
            along(&self.branches[usize::from(self.route[i])], k, &mut attr.array, i * 3);
        }
        attr.needs_update();
        w.mat(self.points).opacity = level;
    }
}
