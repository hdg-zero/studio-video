//! `BufferGeometry` and the generators of three.js r160 the scenes use, ported line for line
//! (three.js, MIT, © three.js authors) so that they give the same vertices in the same order.
//!
//! Generators compute in `f64` like JavaScript and store `f32` like `Float32BufferAttribute`;
//! normals computed from stored positions read the `f32` values back, as three.js does.

use glam::DVec3;

use crate::js::{PI, atan2, cos, sin, sqrt};

/// A vertex attribute: `item_size` floats per vertex.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Attribute {
    /// The values, `count * item_size` of them.
    pub array: Vec<f32>,
    /// Floats per vertex.
    pub item_size: usize,
    /// Bumped by every change, so the renderer knows what to upload again (`needsUpdate`).
    pub version: u64,
}

impl Attribute {
    /// An attribute from JavaScript numbers (`new Float32BufferAttribute(values, size)`).
    pub fn from_f64(values: &[f64], item_size: usize) -> Self {
        Self { array: values.iter().map(|&v| v as f32).collect(), item_size, version: 0 }
    }

    /// An attribute over existing 32-bit floats (`new BufferAttribute(float32Array, size)`).
    pub fn new(array: Vec<f32>, item_size: usize) -> Self {
        Self { array, item_size, version: 0 }
    }

    /// Number of vertices.
    pub fn count(&self) -> usize {
        self.array.len() / self.item_size.max(1)
    }

    /// `fromBufferAttribute`: the vertex `i` as a double-precision vector.
    pub fn get3(&self, i: usize) -> DVec3 {
        let j = i * self.item_size;
        DVec3::new(f64::from(self.array[j]), f64::from(self.array[j + 1]), f64::from(self.array[j + 2]))
    }

    /// `setXYZ`.
    pub fn set3(&mut self, i: usize, v: DVec3) {
        let j = i * self.item_size;
        self.array[j] = v.x as f32;
        self.array[j + 1] = v.y as f32;
        self.array[j + 2] = v.z as f32;
    }

    /// `needsUpdate = true`.
    pub fn needs_update(&mut self) {
        self.version += 1;
    }
}

/// A range of indices drawn with one material (`addGroup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// First index (or vertex, without an index).
    pub start: usize,
    /// Number of indices.
    pub count: usize,
    /// Material of the group.
    pub material_index: usize,
}

/// Vertices, their attributes and an optional index, like three.js' `BufferGeometry`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BufferGeometry {
    /// `position`.
    pub position: Attribute,
    /// `normal`, if any.
    pub normal: Option<Attribute>,
    /// `uv`, if any.
    pub uv: Option<Attribute>,
    /// `color` (per-vertex colours), if any.
    pub color: Option<Attribute>,
    /// Index of the triangles (or segments), if any.
    pub index: Option<Vec<u32>>,
    /// Material groups.
    pub groups: Vec<Group>,
    /// `setDrawRange(start, count)`; `None` draws everything.
    pub draw_range: (usize, Option<usize>),
    /// Bumped when the index or the draw range change.
    pub version: u64,
}

/// Three.js' `normalize()`: divides by the length, leaves a zero vector alone.
pub fn normalized(v: DVec3) -> DVec3 {
    let l = sqrt(v.x * v.x + v.y * v.y + v.z * v.z);
    let l = if l == 0.0 { 1.0 } else { l };
    v * (1.0 / l)
}

impl BufferGeometry {
    /// A geometry with positions only (`setAttribute('position', …)`).
    pub fn from_positions(array: Vec<f32>) -> Self {
        Self { position: Attribute::new(array, 3), ..Self::default() }
    }

    /// `setFromPoints(points)`.
    pub fn from_points(points: &[DVec3]) -> Self {
        let values: Vec<f64> = points.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
        Self { position: Attribute::from_f64(&values, 3), ..Self::default() }
    }

    fn with(index: Vec<u32>, position: &[f64], normal: &[f64], uv: &[f64]) -> Self {
        Self {
            position: Attribute::from_f64(position, 3),
            normal: Some(Attribute::from_f64(normal, 3)),
            uv: Some(Attribute::from_f64(uv, 2)),
            index: Some(index),
            ..Self::default()
        }
    }

    /// `setDrawRange(start, count)`.
    pub fn set_draw_range(&mut self, start: usize, count: usize) {
        if self.draw_range != (start, Some(count)) {
            self.draw_range = (start, Some(count));
            self.version += 1;
        }
    }

    fn add_group(&mut self, start: usize, count: usize, material_index: usize) {
        self.groups.push(Group { start, count, material_index });
    }

    /// `computeVertexNormals()`.
    pub fn compute_vertex_normals(&mut self) {
        let n = self.position.count();
        let mut normal = match self.normal.take() {
            Some(mut a) => {
                a.array.iter_mut().for_each(|v| *v = 0.0);
                a
            }
            None => Attribute::new(vec![0.0; n * 3], 3),
        };
        let p = &self.position;
        if let Some(index) = &self.index {
            for t in index.chunks_exact(3) {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                let cb = (p.get3(c) - p.get3(b)).cross(p.get3(a) - p.get3(b));
                for v in [a, b, c] {
                    let s = normal.get3(v) + cb;
                    normal.set3(v, s);
                }
            }
        } else {
            for i in (0..n.saturating_sub(2)).step_by(3) {
                let cb = (p.get3(i + 2) - p.get3(i + 1)).cross(p.get3(i) - p.get3(i + 1));
                for v in i..i + 3 {
                    normal.set3(v, cb);
                }
            }
        }
        self.normal = Some(normal);
        self.normalize_normals();
    }

    /// `normalizeNormals()`.
    pub fn normalize_normals(&mut self) {
        if let Some(normal) = &mut self.normal {
            for i in 0..normal.count() {
                let v = normalized(normal.get3(i));
                normal.set3(i, v);
            }
        }
    }
}

/// `new BoxGeometry(width, height, depth, widthSegments, heightSegments, depthSegments)`.
pub fn box_geometry(width: f64, height: f64, depth: f64, ws: u32, hs: u32, ds: u32) -> BufferGeometry {
    let mut g = Builder::default();
    let mut group_start = 0;
    let mut groups = Vec::new();
    let mut plane = |g: &mut Builder, axes: [usize; 3], udir: f64, vdir: f64, dims: [f64; 3], grid: [u32; 2], mat| {
        let [u, v, w] = axes;
        let [width, height, depth] = dims;
        let (grid_x, grid_y) = (grid[0] as usize, grid[1] as usize);
        let segment_width = width / grid[0] as f64;
        let segment_height = height / grid[1] as f64;
        let (width_half, height_half, depth_half) = (width / 2.0, height / 2.0, depth / 2.0);
        let (grid_x1, grid_y1) = (grid_x + 1, grid_y + 1);
        let start = g.vertex_count();
        let mut vector = [0.0f64; 3];
        for iy in 0..grid_y1 {
            let y = iy as f64 * segment_height - height_half;
            for ix in 0..grid_x1 {
                let x = ix as f64 * segment_width - width_half;
                vector[u] = x * udir;
                vector[v] = y * vdir;
                vector[w] = depth_half;
                g.position.extend(vector);
                vector[u] = 0.0;
                vector[v] = 0.0;
                vector[w] = if depth > 0.0 { 1.0 } else { -1.0 };
                g.normal.extend(vector);
                g.uv.push(ix as f64 / grid[0] as f64);
                g.uv.push(1.0 - iy as f64 / grid[1] as f64);
            }
        }
        let mut count = 0;
        for iy in 0..grid_y {
            for ix in 0..grid_x {
                let a = start + ix + grid_x1 * iy;
                let b = start + ix + grid_x1 * (iy + 1);
                let c = start + (ix + 1) + grid_x1 * (iy + 1);
                let d = start + (ix + 1) + grid_x1 * iy;
                g.tri(a, b, d);
                g.tri(b, c, d);
                count += 6;
            }
        }
        groups.push(Group { start: group_start, count, material_index: mat });
        group_start += count;
    };
    let (x, y, z) = (0, 1, 2);
    plane(&mut g, [z, y, x], -1.0, -1.0, [depth, height, width], [ds, hs], 0);
    plane(&mut g, [z, y, x], 1.0, -1.0, [depth, height, -width], [ds, hs], 1);
    plane(&mut g, [x, z, y], 1.0, 1.0, [width, depth, height], [ws, ds], 2);
    plane(&mut g, [x, z, y], 1.0, -1.0, [width, depth, -height], [ws, ds], 3);
    plane(&mut g, [x, y, z], 1.0, -1.0, [width, height, depth], [ws, hs], 4);
    plane(&mut g, [x, y, z], -1.0, -1.0, [width, height, -depth], [ws, hs], 5);
    let mut out = g.build();
    out.groups = groups;
    out
}

/// Buffers being filled by a generator, in JavaScript numbers.
#[derive(Default)]
struct Builder {
    index: Vec<u32>,
    position: Vec<f64>,
    normal: Vec<f64>,
    uv: Vec<f64>,
}

impl Builder {
    fn vertex_count(&self) -> usize {
        self.position.len() / 3
    }
    fn tri(&mut self, a: usize, b: usize, c: usize) {
        self.index.extend([a as u32, b as u32, c as u32]);
    }
    fn build(self) -> BufferGeometry {
        BufferGeometry::with(self.index, &self.position, &self.normal, &self.uv)
    }
}

/// `new PlaneGeometry(width, height, widthSegments, heightSegments)`.
pub fn plane_geometry(width: f64, height: f64, ws: u32, hs: u32) -> BufferGeometry {
    let mut g = Builder::default();
    let (width_half, height_half) = (width / 2.0, height / 2.0);
    let (grid_x, grid_y) = (ws as usize, hs as usize);
    let (grid_x1, grid_y1) = (grid_x + 1, grid_y + 1);
    let segment_width = width / f64::from(ws);
    let segment_height = height / f64::from(hs);
    for iy in 0..grid_y1 {
        let y = iy as f64 * segment_height - height_half;
        for ix in 0..grid_x1 {
            let x = ix as f64 * segment_width - width_half;
            g.position.extend([x, -y, 0.0]);
            g.normal.extend([0.0, 0.0, 1.0]);
            g.uv.push(ix as f64 / f64::from(ws));
            g.uv.push(1.0 - iy as f64 / f64::from(hs));
        }
    }
    for iy in 0..grid_y {
        for ix in 0..grid_x {
            let a = ix + grid_x1 * iy;
            let b = ix + grid_x1 * (iy + 1);
            let c = (ix + 1) + grid_x1 * (iy + 1);
            let d = (ix + 1) + grid_x1 * iy;
            g.tri(a, b, d);
            g.tri(b, c, d);
        }
    }
    g.build()
}

/// `new SphereGeometry(radius, widthSegments, heightSegments, phiStart, phiLength, thetaStart,
/// thetaLength)`.
#[allow(clippy::too_many_arguments)]
pub fn sphere_geometry_full(
    radius: f64,
    width_segments: u32,
    height_segments: u32,
    phi_start: f64,
    phi_length: f64,
    theta_start: f64,
    theta_length: f64,
) -> BufferGeometry {
    let ws = width_segments.max(3) as usize;
    let hs = height_segments.max(2) as usize;
    let theta_end = (theta_start + theta_length).min(PI);
    let mut g = Builder::default();
    let mut grid = Vec::with_capacity(hs + 1);
    let mut index = 0u32;
    for iy in 0..=hs {
        let mut row = Vec::with_capacity(ws + 1);
        let v = iy as f64 / hs as f64;
        let u_offset = if iy == 0 && theta_start == 0.0 {
            0.5 / ws as f64
        } else if iy == hs && theta_end == PI {
            -0.5 / ws as f64
        } else {
            0.0
        };
        for ix in 0..=ws {
            let u = ix as f64 / ws as f64;
            let vertex = DVec3::new(
                -radius * cos(phi_start + u * phi_length) * sin(theta_start + v * theta_length),
                radius * cos(theta_start + v * theta_length),
                radius * sin(phi_start + u * phi_length) * sin(theta_start + v * theta_length),
            );
            g.position.extend([vertex.x, vertex.y, vertex.z]);
            let n = normalized(vertex);
            g.normal.extend([n.x, n.y, n.z]);
            g.uv.extend([u + u_offset, 1.0 - v]);
            row.push(index);
            index += 1;
        }
        grid.push(row);
    }
    for iy in 0..hs {
        for ix in 0..ws {
            let a = grid[iy][ix + 1] as usize;
            let b = grid[iy][ix] as usize;
            let c = grid[iy + 1][ix] as usize;
            let d = grid[iy + 1][ix + 1] as usize;
            if iy != 0 || theta_start > 0.0 {
                g.tri(a, b, d);
            }
            if iy != hs - 1 || theta_end < PI {
                g.tri(b, c, d);
            }
        }
    }
    g.build()
}

/// `new SphereGeometry(radius, widthSegments, heightSegments)`.
pub fn sphere_geometry(radius: f64, width_segments: u32, height_segments: u32) -> BufferGeometry {
    sphere_geometry_full(radius, width_segments, height_segments, 0.0, PI * 2.0, 0.0, PI)
}

/// `new CylinderGeometry(radiusTop, radiusBottom, height, radialSegments, heightSegments,
/// openEnded, thetaStart, thetaLength)`.
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub fn cylinder_geometry_full(
    radius_top: f64,
    radius_bottom: f64,
    height: f64,
    radial_segments: u32,
    height_segments: u32,
    open_ended: bool,
    theta_start: f64,
    theta_length: f64,
) -> BufferGeometry {
    let rs = radial_segments as usize;
    let hs = height_segments as usize;
    let mut g = Builder::default();
    let mut groups = Vec::new();
    let mut index = 0usize;
    let half_height = height / 2.0;
    let mut group_start = 0;
    // torso
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let slope = (radius_bottom - radius_top) / height;
    for y in 0..=hs {
        let mut row = Vec::new();
        let v = y as f64 / hs as f64;
        let radius = v * (radius_bottom - radius_top) + radius_top;
        for x in 0..=rs {
            let u = x as f64 / rs as f64;
            let theta = u * theta_length + theta_start;
            let (s, c) = (sin(theta), cos(theta));
            g.position.extend([radius * s, -v * height + half_height, radius * c]);
            let n = normalized(DVec3::new(s, slope, c));
            g.normal.extend([n.x, n.y, n.z]);
            g.uv.extend([u, 1.0 - v]);
            row.push(index);
            index += 1;
        }
        rows.push(row);
    }
    let mut count = 0;
    for x in 0..rs {
        for y in 0..hs {
            let (a, b, c, d) = (rows[y][x], rows[y + 1][x], rows[y + 1][x + 1], rows[y][x + 1]);
            g.tri(a, b, d);
            g.tri(b, c, d);
            count += 6;
        }
    }
    groups.push(Group { start: group_start, count, material_index: 0 });
    group_start += count;
    let mut cap = |g: &mut Builder, top: bool| {
        let center_start = index;
        let radius = if top { radius_top } else { radius_bottom };
        let sign = if top { 1.0 } else { -1.0 };
        for _ in 1..=rs {
            g.position.extend([0.0, half_height * sign, 0.0]);
            g.normal.extend([0.0, sign, 0.0]);
            g.uv.extend([0.5, 0.5]);
            index += 1;
        }
        let center_end = index;
        for x in 0..=rs {
            let u = x as f64 / rs as f64;
            let theta = u * theta_length + theta_start;
            let (c, s) = (cos(theta), sin(theta));
            g.position.extend([radius * s, half_height * sign, radius * c]);
            g.normal.extend([0.0, sign, 0.0]);
            g.uv.extend([(c * 0.5) + 0.5, (s * 0.5 * sign) + 0.5]);
            index += 1;
        }
        let mut count = 0;
        for x in 0..rs {
            let c = center_start + x;
            let i = center_end + x;
            if top {
                g.tri(i, i + 1, c);
            } else {
                g.tri(i + 1, i, c);
            }
            count += 3;
        }
        groups.push(Group { start: group_start, count, material_index: if top { 1 } else { 2 } });
        group_start += count;
    };
    if !open_ended {
        if radius_top > 0.0 {
            cap(&mut g, true);
        }
        if radius_bottom > 0.0 {
            cap(&mut g, false);
        }
    }
    let mut out = g.build();
    out.groups = groups;
    out
}

/// `new CylinderGeometry(radiusTop, radiusBottom, height, radialSegments, heightSegments)`.
pub fn cylinder_geometry(radius_top: f64, radius_bottom: f64, height: f64, radial: u32, heights: u32) -> BufferGeometry {
    cylinder_geometry_full(radius_top, radius_bottom, height, radial, heights, false, 0.0, PI * 2.0)
}

/// `new ConeGeometry(radius, height, radialSegments, heightSegments, openEnded)`.
pub fn cone_geometry(radius: f64, height: f64, radial: u32, heights: u32, open_ended: bool) -> BufferGeometry {
    cylinder_geometry_full(0.0, radius, height, radial, heights, open_ended, 0.0, PI * 2.0)
}

/// `new CircleGeometry(radius, segments, thetaStart, thetaLength)`.
pub fn circle_geometry(radius: f64, segments: u32, theta_start: f64, theta_length: f64) -> BufferGeometry {
    let segments = segments.max(3) as usize;
    let mut g = Builder::default();
    g.position.extend([0.0, 0.0, 0.0]);
    g.normal.extend([0.0, 0.0, 1.0]);
    g.uv.extend([0.5, 0.5]);
    for s in 0..=segments {
        let segment = theta_start + s as f64 / segments as f64 * theta_length;
        let (x, y) = (radius * cos(segment), radius * sin(segment));
        g.position.extend([x, y, 0.0]);
        g.normal.extend([0.0, 0.0, 1.0]);
        g.uv.extend([(x / radius + 1.0) / 2.0, (y / radius + 1.0) / 2.0]);
    }
    for i in 1..=segments {
        g.tri(i, i + 1, 0);
    }
    g.build()
}

/// `new RingGeometry(innerRadius, outerRadius, thetaSegments, phiSegments, thetaStart,
/// thetaLength)`.
pub fn ring_geometry(
    inner_radius: f64,
    outer_radius: f64,
    theta_segments: u32,
    phi_segments: u32,
    theta_start: f64,
    theta_length: f64,
) -> BufferGeometry {
    let ts = theta_segments.max(3) as usize;
    let ps = phi_segments.max(1) as usize;
    let mut g = Builder::default();
    let mut radius = inner_radius;
    let radius_step = (outer_radius - inner_radius) / ps as f64;
    for _ in 0..=ps {
        for i in 0..=ts {
            let segment = theta_start + i as f64 / ts as f64 * theta_length;
            let (x, y) = (radius * cos(segment), radius * sin(segment));
            g.position.extend([x, y, 0.0]);
            g.normal.extend([0.0, 0.0, 1.0]);
            g.uv.extend([(x / outer_radius + 1.0) / 2.0, (y / outer_radius + 1.0) / 2.0]);
        }
        radius += radius_step;
    }
    for j in 0..ps {
        let level = j * (ts + 1);
        for i in 0..ts {
            let segment = i + level;
            let (a, b, c, d) = (segment, segment + ts + 1, segment + ts + 2, segment + 1);
            g.tri(a, b, d);
            g.tri(b, c, d);
        }
    }
    g.build()
}

/// `new PolyhedronGeometry(vertices, indices, radius, detail)`.
pub fn polyhedron_geometry(vertices: &[f64], indices: &[usize], radius: f64, detail: u32) -> BufferGeometry {
    let vertex_at = |i: usize| DVec3::new(vertices[i * 3], vertices[i * 3 + 1], vertices[i * 3 + 2]);
    let lerp = |a: DVec3, b: DVec3, k: f64| a + (b - a) * k;
    let mut vb: Vec<f64> = Vec::new();
    let cols = detail as usize + 1;
    for t in indices.chunks_exact(3) {
        let (a, b, c) = (vertex_at(t[0]), vertex_at(t[1]), vertex_at(t[2]));
        let mut v: Vec<Vec<DVec3>> = Vec::with_capacity(cols + 1);
        for i in 0..=cols {
            let aj = lerp(a, c, i as f64 / cols as f64);
            let bj = lerp(b, c, i as f64 / cols as f64);
            let rows = cols - i;
            v.push(
                (0..=rows)
                    .map(|j| if j == 0 && i == cols { aj } else { lerp(aj, bj, j as f64 / rows as f64) })
                    .collect(),
            );
        }
        for i in 0..cols {
            for j in 0..2 * (cols - i) - 1 {
                let k = j / 2;
                let tri = if j % 2 == 0 {
                    [v[i][k + 1], v[i + 1][k], v[i][k]]
                } else {
                    [v[i][k + 1], v[i + 1][k + 1], v[i + 1][k]]
                };
                for p in tri {
                    vb.extend([p.x, p.y, p.z]);
                }
            }
        }
    }
    for p in vb.chunks_exact_mut(3) {
        let n = normalized(DVec3::new(p[0], p[1], p[2])) * radius;
        p.copy_from_slice(&[n.x, n.y, n.z]);
    }
    let azimuth = |v: DVec3| atan2(v.z, -v.x);
    let inclination = |v: DVec3| atan2(-v.y, sqrt((v.x * v.x) + (v.z * v.z)));
    let mut uv: Vec<f64> = Vec::with_capacity(vb.len() / 3 * 2);
    for p in vb.chunks_exact(3) {
        let v = DVec3::new(p[0], p[1], p[2]);
        let u = azimuth(v) / 2.0 / PI + 0.5;
        let w = inclination(v) / PI + 0.5;
        uv.extend([u, 1.0 - w]);
    }
    // correctUVs
    for (tri, j) in vb.chunks_exact(9).zip((0..).step_by(6)) {
        let a = DVec3::new(tri[0], tri[1], tri[2]);
        let b = DVec3::new(tri[3], tri[4], tri[5]);
        let c = DVec3::new(tri[6], tri[7], tri[8]);
        let (ua, ub, uc) = (uv[j], uv[j + 2], uv[j + 4]);
        // divideScalar(3) multiplies by 1 / 3
        let centroid = (a + b + c) * (1.0 / 3.0);
        let azi = azimuth(centroid);
        for (u0, stride, vec) in [(ua, j, a), (ub, j + 2, b), (uc, j + 4, c)] {
            if azi < 0.0 && u0 == 1.0 {
                uv[stride] = u0 - 1.0;
            }
            if vec.x == 0.0 && vec.z == 0.0 {
                uv[stride] = azi / 2.0 / PI + 0.5;
            }
        }
    }
    // correctSeam
    for i in (0..uv.len().saturating_sub(5)).step_by(6) {
        let (x0, x1, x2) = (uv[i], uv[i + 2], uv[i + 4]);
        if x0.max(x1).max(x2) > 0.9 && x0.min(x1).min(x2) < 0.1 {
            for k in [i, i + 2, i + 4] {
                if uv[k] < 0.2 {
                    uv[k] += 1.0;
                }
            }
        }
    }
    let mut g = BufferGeometry {
        position: Attribute::from_f64(&vb, 3),
        normal: Some(Attribute::from_f64(&vb, 3)),
        uv: Some(Attribute::from_f64(&uv, 2)),
        ..BufferGeometry::default()
    };
    if detail == 0 {
        g.compute_vertex_normals();
    } else {
        g.normalize_normals();
    }
    g
}

/// `new IcosahedronGeometry(radius, detail)`.
pub fn icosahedron_geometry(radius: f64, detail: u32) -> BufferGeometry {
    let t = (1.0 + sqrt(5.0)) / 2.0;
    #[rustfmt::skip]
    let vertices = [
        -1.0, t, 0.0, 1.0, t, 0.0, -1.0, -t, 0.0, 1.0, -t, 0.0,
        0.0, -1.0, t, 0.0, 1.0, t, 0.0, -1.0, -t, 0.0, 1.0, -t,
        t, 0.0, -1.0, t, 0.0, 1.0, -t, 0.0, -1.0, -t, 0.0, 1.0,
    ];
    #[rustfmt::skip]
    let indices = [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11,
        1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8,
        3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9,
        4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1,
    ];
    polyhedron_geometry(&vertices, &indices, radius, detail)
}
