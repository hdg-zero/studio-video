//! Point cloud shared by the opening and the closing: scattered dust that gathers into a play button.

use chronophone_scene::prelude::*;

const N: usize = 16000;

fn play(ctx: &mut Canvas, w: f64, h: f64) {
    ctx.begin_path();
    ctx.move_to(w * 0.38, h * 0.2);
    ctx.line_to(w * 0.68, h * 0.5);
    ctx.line_to(w * 0.38, h * 0.8);
    ctx.close_path();
    ctx.fill();
}

pub struct Morph {
    pub points: Obj,
    a: Vec<f32>,
    b: Vec<f32>,
    delay: Vec<f32>,
}

impl Morph {
    /// `k = 0`: scattered dust, `k = 1`: the play button.
    pub fn pose(&self, w: &mut World, k: f64, t: f64) {
        let attr = &mut w.geo(self.points).position;
        let out = &mut attr.array;
        for i in 0..N {
            let j = i * 3;
            let d = f64::from(self.delay[i]);
            let wk = smooth(d, d + 0.65, k);
            let swirl = sin(wk * PI) * 1.6;
            for c in 0..3 {
                out[j + c] = (f64::from(self.a[j + c]) * (1.0 - wk) + f64::from(self.b[j + c]) * wk) as f32;
            }
            out[j + 2] = (f64::from(out[j + 2]) + swirl * sin(i as f64 * 12.9 + t)) as f32;
        }
        attr.needs_update();
    }
}

pub fn build_morph(w: &mut World, parent: Obj, rng: &mut Rng) -> Morph {
    let opts = SampleOptions { width: 900, height: 500, size_x: 34.0, size_y: 19.0, depth: 0.6 };
    let mut a = vec![0.0f32; N * 3];
    for i in 0..N {
        let r = 14.0 + rng.next() * 22.0;
        let th = rng.next() * PI * 2.0;
        a[i * 3] = (cos(th) * r) as f32;
        a[i * 3 + 1] = (sin(th) * r * 0.6) as f32;
        a[i * 3 + 2] = ((rng.next() - 0.5) * 30.0) as f32;
    }
    let b = sample_points(play, N, rng, &opts);
    let delay: Vec<f32> = (0..N).map(|_| (rng.next() * 0.35) as f32).collect();
    let pts = make_points(w, a.clone(), 0xffb35c, 0.1, 0.5);
    w.mat(pts).fog = false;
    w.add(parent, pts);
    Morph { points: pts, a, b, delay }
}
