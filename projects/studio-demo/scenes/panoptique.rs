//! The panopticon of the capsule `panoptique` (port of its `scenes/shared.ts`, the parts this
//! capsule uses): the ring of cells, the inspection tower and the sweeping gaze cone.

use chronophone_scene::prelude::*;

pub const AMBER: u32 = 0xffb35c;

/// A standing silhouette (body + head), origin at the feet, about 1 unit tall.
fn silhouette_geometry() -> BufferGeometry {
    let mut body = Shape::new();
    body.move_to(-0.17, 0.0);
    body.line_to(0.17, 0.0);
    body.line_to(0.21, 0.5);
    body.quadratic_curve_to(0.0, 0.6, -0.21, 0.5);
    body.close_path();
    let mut head = Shape::new();
    head.absarc(0.0, 0.7, 0.12, 0.0, PI * 2.0, false);
    geometry::shape_geometry(&[body, head], 6)
}

/// Vertical slits for the lit blinds of the inspection lodge.
fn slit_texture(w: &mut World) -> Tex {
    let mut ctx = Canvas::new(256, 64);
    ctx.fill_style("#000");
    ctx.fill_rect(0.0, 0.0, 256.0, 64.0);
    ctx.fill_style("#fff");
    for i in 0..16 {
        ctx.fill_rect(f64::from(i * 16 + 6), 8.0, 4.0, 48.0);
    }
    let mut texture = Texture::canvas(ctx.image());
    texture.wrap_s = Wrapping::Repeat;
    texture.repeat = Vector2::new(3.0, 1.0);
    w.texture(texture)
}

fn rotated_x(mut g: BufferGeometry, angle: f64) -> BufferGeometry {
    g.rotate_x(angle);
    g
}

pub struct Options {
    /// Outer radius of the ring.
    pub r: f64,
    pub floors: usize,
    /// Cells per floor.
    pub n: usize,
    /// Floor height.
    pub fh: f64,
    /// Cell depth.
    pub depth: f64,
    pub ground: bool,
    /// Fraction of occupied cells.
    pub fill: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self { r: 9.0, floors: 4, n: 28, fh: 1.6, depth: 1.8, ground: true, fill: 0.8 }
    }
}

pub struct Pose {
    /// Gaze direction: the cone points to (sin φ, cos φ).
    pub phi: f64,
    pub cone: f64,
    pub win: f64,
    pub band: f64,
    pub light: f64,
    /// Opacity of the amber "internalised gaze" eyes in every head.
    pub eyes: f64,
    /// Construction progress 0..1 (floors rise one after another).
    pub grow: f64,
    pub tower: f64,
}

impl Default for Pose {
    fn default() -> Self {
        Self { phi: 0.0, cone: 1.0, win: 1.0, band: 1.0, light: 1.0, eyes: 0.0, grow: 1.0, tower: 1.0 }
    }
}

pub struct Panopticon {
    /// Height of the tower.
    pub th: f64,
    floors: usize,
    n: usize,
    angles: Vec<f64>,
    vary: RandomTable,
    floor_groups: Vec<Obj>,
    windows: Vec<Obj>,
    silhouettes: Vec<Obj>,
    roof: Obj,
    tower: Obj,
    tower_m: Mat,
    band_m: Mat,
    cone: Obj,
    eyes: Obj,
}

#[allow(clippy::too_many_lines)]
pub fn build_panopticon(w: &mut World, g: Obj, o: &Options) -> Panopticon {
    let Options { r, floors, n, fh, depth, ground, fill } = *o;
    // stable per-instance variation shared by every scene
    let vary = random_table(20_000, "panoptique");
    let silhouette = w.geometry(silhouette_geometry());
    let stone = w.material(Material { color: 0x50555e.into(), roughness: 0.9, ..Material::mesh_standard() });
    let wall_m = w.material(Material {
        color: 0x24272d.into(),
        roughness: 1.0,
        side: Side::Double,
        ..Material::mesh_standard()
    });
    let mut d = Object3D::new();
    let mut head_pts: Vec<f32> = Vec::new();
    let angles: Vec<f64> = (0..n).map(|i| (i as f64 + 0.5) / n as f64 * PI * 2.0).collect();
    let mut floor_groups = Vec::new();
    let mut windows = Vec::new();
    let mut silhouettes = Vec::new();

    for f in 0..floors {
        let fg = w.group();
        w[fg].position.y = f as f64 * fh;
        w.add(g, fg);
        floor_groups.push(fg);
        let slab = w.mesh(
            rotated_x(geometry::ring_geometry(r - depth - 0.35, r + 0.15, 96, 1, 0.0, PI * 2.0), -PI / 2.0),
            stone,
        );
        w[slab].position.y = 0.01;
        w.add(fg, slab);
        let wall = w.mesh(geometry::cylinder_geometry_full(r + 0.15, r + 0.15, fh, 96, 1, true, 0.0, PI * 2.0), wall_m);
        w[wall].position.y = fh / 2.0;
        w.add(fg, wall);
        let div = w.instanced_mesh(geometry::box_geometry(0.07, fh, depth, 1, 1, 1), stone, n);
        let win = w.instanced_mesh(
            geometry::plane_geometry(0.5, 0.8, 1, 1),
            Material { color: 0xffffff.into(), ..Material::mesh_basic() },
            n,
        );
        let sil = w.instanced_mesh(
            silhouette,
            Material { color: 0xffffff.into(), side: Side::Double, ..Material::mesh_basic() },
            n,
        );
        let mut bars: Vec<f64> = Vec::new();
        for i in 0..n {
            let a = angles[i];
            let a2 = i as f64 / n as f64 * PI * 2.0;
            d.position.set(cos(a2) * (r - depth / 2.0), fh / 2.0, sin(a2) * (r - depth / 2.0));
            d.look_at(0.0, fh / 2.0, 0.0);
            d.update_matrix();
            w.set_matrix_at(div, i, &d.matrix);
            d.position.set(cos(a) * (r - 0.06), fh * 0.55, sin(a) * (r - 0.06));
            d.look_at(0.0, fh * 0.55, 0.0);
            d.update_matrix();
            w.set_matrix_at(win, i, &d.matrix);
            w.set_color_at(win, i, Color::rgb(1.3, 0.9, 0.5));
            let fi = f as i64;
            let ii = i as i64;
            let occupied = vary.get(fi * 97 + ii) < fill;
            let rr = r - 0.5 - vary.get(fi * 131 + ii) * 0.5;
            let s = if occupied { 0.9 + vary.get(fi * 53 + ii) * 0.25 } else { 0.0001 };
            d.position.set(cos(a) * rr, 0.02, sin(a) * rr);
            d.look_at(0.0, 0.02, 0.0);
            d.scale.set_scalar(s);
            d.update_matrix();
            w.set_matrix_at(sil, i, &d.matrix);
            d.scale.set_scalar(1.0);
            w.set_color_at(sil, i, Color::rgb(0.012, 0.012, 0.016));
            if occupied {
                head_pts.extend([
                    (cos(a) * (rr - 0.05)) as f32,
                    (f as f64 * fh + 0.7 * s) as f32,
                    (sin(a) * (rr - 0.05)) as f32,
                ]);
            }
            for b in 0..5 {
                let ab = a2 + f64::from(b + 1) / 6.0 * (PI * 2.0 / n as f64);
                let rb = r - depth;
                bars.extend([cos(ab) * rb, 0.0, sin(ab) * rb, cos(ab) * rb, fh, sin(ab) * rb]);
            }
        }
        w.add_all(fg, &[div, win, sil]);
        windows.push(win);
        silhouettes.push(sil);
        let bg = BufferGeometry { position: Attribute::from_f64(&bars, 3), ..BufferGeometry::default() };
        let lines = w.line_segments(bg, Material { color: 0x6a7078.into(), ..Material::line_basic() });
        w.add(fg, lines);
    }

    let roof =
        w.mesh(rotated_x(geometry::ring_geometry(r - depth - 0.35, r + 0.3, 96, 1, 0.0, PI * 2.0), -PI / 2.0), stone);
    w[roof].position.y = floors as f64 * fh;
    w.add(g, roof);

    // the tower, its lit band of blinds and its cap
    let th = floors as f64 * fh + 1.6;
    let tower = w.group();
    w.add(g, tower);
    let tower_m =
        w.material(Material { color: 0x2c3038.into(), roughness: 0.8, transparent: true, ..Material::mesh_standard() });
    let body = w.mesh(geometry::cylinder_geometry(1.4, 1.7, th, 40, 1), tower_m);
    w[body].position.y = th / 2.0;
    w.add(tower, body);
    let map = slit_texture(w);
    let band_m = w.material(Material {
        map: Some(map),
        color: AMBER.into(),
        transparent: true,
        blending: Blending::Additive,
        depth_write: false,
        ..Material::mesh_basic()
    });
    let band = w.mesh(geometry::cylinder_geometry_full(1.47, 1.5, fh * 1.6, 40, 1, true, 0.0, PI * 2.0), band_m);
    w[band].position.y = th * 0.62;
    w.add(tower, band);
    let cap = w.mesh(geometry::cone_geometry(2.1, 1.3, 40, 1, false), tower_m);
    w[cap].position.y = th + 0.65;
    w.add(tower, cap);

    // gaze cone: apex in the lodge, opening toward the cells
    let mut cone_geo = geometry::cone_geometry(1.0, 1.0, 40, 1, true);
    cone_geo.translate(0.0, -0.5, 0.0);
    cone_geo.rotate_x(-PI / 2.0);
    let cone = w.mesh(
        cone_geo,
        Material {
            color: 0xffc070.into(),
            transparent: true,
            opacity: 0.1,
            blending: Blending::Additive,
            depth_write: false,
            side: Side::Double,
            ..Material::mesh_basic()
        },
    );
    w[cone].position.y = th * 0.62;
    w[cone].scale.set(2.2, 1.6, r - 1.0);
    w.add(g, cone);

    // internalised gaze: a small amber eye in every head
    let eyes = make_points(w, head_pts, AMBER, 0.22, 0.0);
    w.add(g, eyes);

    if ground {
        let gr = w.mesh(
            rotated_x(geometry::circle_geometry(160.0, 64, 0.0, PI * 2.0), -PI / 2.0),
            Material { color: 0x0c0e13.into(), roughness: 1.0, ..Material::mesh_standard() },
        );
        w[gr].position.y = -0.02;
        w.add(g, gr);
    }

    Panopticon {
        th,
        floors,
        n,
        angles,
        vary,
        floor_groups,
        windows,
        silhouettes,
        roof,
        tower,
        tower_m,
        band_m,
        cone,
        eyes,
    }
}

impl Panopticon {
    pub fn pose(&self, w: &mut World, p: &Pose) {
        let Pose { phi, cone: cone_k, win, band: band_k, light, eyes: eyes_k, grow, tower: tower_k } = *p;
        let dx = sin(phi);
        let dz = cos(phi);
        w[self.cone].rotation.y = phi;
        w.mat(self.cone).opacity = 0.1 * cone_k;
        w[self.cone].visible = cone_k > 0.01;
        w[self.band_m].opacity = band_k;
        w[self.tower_m].opacity = tower_k;
        w[self.tower_m].depth_write = tower_k > 0.95;
        w.mat(self.eyes).opacity = eyes_k;
        let floors = self.floors as f64;
        for f in 0..self.floors {
            let fg = self.floor_groups[f];
            let win_mesh = self.windows[f];
            let sil_mesh = self.silhouettes[f];
            let k = smooth(f as f64 / floors, (f + 1) as f64 / floors, grow);
            w[fg].scale.y = k.max(0.001);
            w[fg].visible = k > 0.01;
            for i in 0..self.n {
                let a = self.angles[i];
                let dd = cos(a) * dx + sin(a) * dz;
                let lit = light * pow(clamp01((dd - 0.86) / 0.14), 2.0) * cone_k;
                let flick = 0.85 + 0.15 * sin(self.vary.get((f * 40 + i) as i64) * 50.0 + phi * 3.0);
                w.set_color_at(
                    win_mesh,
                    i,
                    Color::rgb(
                        (1.2 * flick + lit * 1.2) * win,
                        (0.8 * flick + lit * 1.0) * win,
                        (0.42 * flick + lit * 0.7) * win,
                    ),
                );
                w.set_color_at(sil_mesh, i, Color::rgb(0.012 + lit * 0.5, 0.012 + lit * 0.38, 0.016 + lit * 0.25));
            }
            w.instances_need_update(win_mesh);
            w.instances_need_update(sil_mesh);
        }
        w[self.roof].visible = grow > 0.98;
        w[self.tower].scale.y = smooth(0.15, 1.0, grow).max(0.001);
        let ty = w[self.tower].scale.y;
        w[self.cone].position.y = self.th * 0.62 * ty;
    }
}
