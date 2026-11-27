//! three.js r160's curves (`Curve`, `CatmullRomCurve3`, `QuadraticBezierCurve3`, `LineCurve`,
//! `EllipseCurve`, `Path`, `Shape`), ported line for line.

use std::ops::{Add, Mul, Sub};

use crate::js::{PI, acos, cos, floor, pow, sin};
use crate::math::clamp;
use crate::math3d::{Matrix4, Vector2, Vector3};

/// A point of a curve: `Vector2` or `Vector3`.
pub trait CurvePoint: Copy + PartialEq + Add<Output = Self> + Sub<Output = Self> + Mul<f64, Output = Self> {
    /// `distanceTo`.
    fn distance(self, other: Self) -> f64;
    /// `normalize()`.
    #[must_use]
    fn unit(self) -> Self;
}

impl CurvePoint for Vector2 {
    fn distance(self, other: Self) -> f64 {
        self.distance_to(other)
    }
    fn unit(self) -> Self {
        self.normalized()
    }
}

impl CurvePoint for Vector3 {
    fn distance(self, other: Self) -> f64 {
        self.distance_to(other)
    }
    fn unit(self) -> Self {
        self.normalized()
    }
}

/// `THREE.Curve`: implement [`Curve::get_point`], the rest follows three.js.
pub trait Curve<P: CurvePoint> {
    /// `getPoint(t)`, `t` in [0, 1].
    fn get_point(&self, t: f64) -> P;

    /// `arcLengthDivisions` (200).
    fn arc_length_divisions(&self) -> usize {
        200
    }

    /// `getPoints(divisions)`.
    fn get_points(&self, divisions: usize) -> Vec<P> {
        (0..=divisions).map(|d| self.get_point(d as f64 / divisions as f64)).collect()
    }

    /// `getSpacedPoints(divisions)`.
    fn get_spaced_points(&self, divisions: usize) -> Vec<P> {
        let lengths = self.get_lengths(self.arc_length_divisions());
        (0..=divisions).map(|d| self.get_point(u_to_t(&lengths, d as f64 / divisions as f64))).collect()
    }

    /// `getLengths(divisions)`: cumulated lengths, `divisions + 1` of them.
    fn get_lengths(&self, divisions: usize) -> Vec<f64> {
        let mut cache = Vec::with_capacity(divisions + 1);
        let mut last = self.get_point(0.0);
        let mut sum = 0.0;
        cache.push(0.0);
        for p in 1..=divisions {
            let current = self.get_point(p as f64 / divisions as f64);
            sum += current.distance(last);
            cache.push(sum);
            last = current;
        }
        cache
    }

    /// `getLength()`.
    fn get_length(&self) -> f64 {
        *self.get_lengths(self.arc_length_divisions()).last().unwrap_or(&0.0)
    }

    /// `getPointAt(u)`: the point at the fraction `u` of the length.
    fn get_point_at(&self, u: f64) -> P {
        let lengths = self.get_lengths(self.arc_length_divisions());
        self.get_point(u_to_t(&lengths, u))
    }

    /// `getTangent(t)`.
    fn get_tangent(&self, t: f64) -> P {
        let delta = 0.0001;
        let t1 = if t - delta < 0.0 { 0.0 } else { t - delta };
        let t2 = if t + delta > 1.0 { 1.0 } else { t + delta };
        (self.get_point(t2) - self.get_point(t1)).unit()
    }

    /// `getTangentAt(u)`.
    fn get_tangent_at(&self, u: f64) -> P {
        let lengths = self.get_lengths(self.arc_length_divisions());
        self.get_tangent(u_to_t(&lengths, u))
    }
}

/// `getUtoTmapping(u)` over precomputed arc lengths (three.js caches them on the curve).
pub fn u_to_t(arc_lengths: &[f64], u: f64) -> f64 {
    let il = arc_lengths.len();
    let target = u * arc_lengths[il - 1];
    let (mut low, mut high) = (0_i64, il as i64 - 1);
    while low <= high {
        let i = low + (high - low) / 2;
        let comparison = arc_lengths[i as usize] - target;
        if comparison < 0.0 {
            low = i + 1;
        } else if comparison > 0.0 {
            high = i - 1;
        } else {
            high = i;
            break;
        }
    }
    let i = high.max(0) as usize;
    if arc_lengths[i] == target {
        return i as f64 / (il - 1) as f64;
    }
    let before = arc_lengths[i];
    let after = arc_lengths[i + 1];
    let fraction = (target - before) / (after - before);
    (i as f64 + fraction) / (il - 1) as f64
}

/// Tangents, normals and binormals along a 3-D curve (`computeFrenetFrames`).
#[derive(Debug, Clone)]
pub struct FrenetFrames {
    /// Unit tangents, `segments + 1` of them.
    pub tangents: Vec<Vector3>,
    /// Normals.
    pub normals: Vec<Vector3>,
    /// Binormals.
    pub binormals: Vec<Vector3>,
}

/// `curve.computeFrenetFrames(segments, closed)`.
pub fn compute_frenet_frames(curve: &(impl Curve<Vector3> + ?Sized), segments: usize, closed: bool) -> FrenetFrames {
    let lengths = curve.get_lengths(curve.arc_length_divisions());
    let tangents: Vec<Vector3> =
        (0..=segments).map(|i| curve.get_tangent(u_to_t(&lengths, i as f64 / segments as f64))).collect();
    let mut normals = vec![Vector3::ZERO; segments + 1];
    let mut binormals = vec![Vector3::ZERO; segments + 1];
    let mut min = f64::MAX;
    let (tx, ty, tz) = (tangents[0].x.abs(), tangents[0].y.abs(), tangents[0].z.abs());
    let mut normal = Vector3::ZERO;
    if tx <= min {
        min = tx;
        normal = Vector3::new(1.0, 0.0, 0.0);
    }
    if ty <= min {
        min = ty;
        normal = Vector3::new(0.0, 1.0, 0.0);
    }
    if tz <= min {
        normal = Vector3::new(0.0, 0.0, 1.0);
    }
    let mut vec = tangents[0].cross(normal).normalized();
    normals[0] = tangents[0].cross(vec);
    binormals[0] = tangents[0].cross(normals[0]);
    for i in 1..=segments {
        normals[i] = normals[i - 1];
        binormals[i] = binormals[i - 1];
        vec = tangents[i - 1].cross(tangents[i]);
        if vec.length() > f64::EPSILON {
            vec = vec.normalized();
            let theta = acos(clamp(tangents[i - 1].dot(tangents[i]), -1.0, 1.0));
            normals[i] = normals[i].apply_matrix4(&Matrix4::make_rotation_axis(vec, theta));
        }
        binormals[i] = tangents[i].cross(normals[i]);
    }
    if closed {
        let mut theta = acos(clamp(normals[0].dot(normals[segments]), -1.0, 1.0));
        theta /= segments as f64;
        if tangents[0].dot(normals[0].cross(normals[segments])) > 0.0 {
            theta = -theta;
        }
        for i in 1..=segments {
            normals[i] = normals[i].apply_matrix4(&Matrix4::make_rotation_axis(tangents[i], theta * i as f64));
            binormals[i] = tangents[i].cross(normals[i]);
        }
    }
    FrenetFrames { tangents, normals, binormals }
}

/// `CatmullRom` interpolation of `Interpolations.js`.
fn quadratic_bezier(t: f64, p0: f64, p1: f64, p2: f64) -> f64 {
    let k = 1.0 - t;
    k * k * p0 + 2.0 * (1.0 - t) * t * p1 + t * t * p2
}

fn cubic_bezier(t: f64, p0: f64, p1: f64, p2: f64, p3: f64) -> f64 {
    let k = 1.0 - t;
    k * k * k * p0 + 3.0 * k * k * t * p1 + 3.0 * (1.0 - t) * t * t * p2 + t * t * t * p3
}

/// Kind of Catmull-Rom spline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CurveType {
    /// `'centripetal'` (default).
    #[default]
    Centripetal,
    /// `'chordal'`.
    Chordal,
    /// `'catmullrom'`, with the tension.
    CatmullRom,
}

/// `THREE.CatmullRomCurve3`.
#[derive(Debug, Clone, PartialEq)]
pub struct CatmullRomCurve3 {
    /// Control points.
    pub points: Vec<Vector3>,
    /// Closed loop.
    pub closed: bool,
    /// Kind of spline.
    pub curve_type: CurveType,
    /// Tension of the `CatmullRom` kind (0.5).
    pub tension: f64,
}

impl CatmullRomCurve3 {
    /// `new CatmullRomCurve3(points)` (open, centripetal).
    pub fn new(points: Vec<Vector3>) -> Self {
        Self { points, closed: false, curve_type: CurveType::Centripetal, tension: 0.5 }
    }
}

#[derive(Default)]
struct CubicPoly {
    c0: f64,
    c1: f64,
    c2: f64,
    c3: f64,
}

impl CubicPoly {
    fn init(x0: f64, x1: f64, t0: f64, t1: f64) -> Self {
        Self { c0: x0, c1: t0, c2: -3.0 * x0 + 3.0 * x1 - 2.0 * t0 - t1, c3: 2.0 * x0 - 2.0 * x1 + t0 + t1 }
    }
    fn catmull_rom(x0: f64, x1: f64, x2: f64, x3: f64, tension: f64) -> Self {
        Self::init(x1, x2, tension * (x2 - x0), tension * (x3 - x1))
    }
    #[allow(clippy::too_many_arguments)]
    fn nonuniform(x0: f64, x1: f64, x2: f64, x3: f64, dt0: f64, dt1: f64, dt2: f64) -> Self {
        let mut t1 = (x1 - x0) / dt0 - (x2 - x0) / (dt0 + dt1) + (x2 - x1) / dt1;
        let mut t2 = (x2 - x1) / dt1 - (x3 - x1) / (dt1 + dt2) + (x3 - x2) / dt2;
        t1 *= dt1;
        t2 *= dt1;
        Self::init(x1, x2, t1, t2)
    }
    fn calc(&self, t: f64) -> f64 {
        let t2 = t * t;
        let t3 = t2 * t;
        self.c0 + self.c1 * t + self.c2 * t2 + self.c3 * t3
    }
}

impl Curve<Vector3> for CatmullRomCurve3 {
    fn get_point(&self, t: f64) -> Vector3 {
        let points = &self.points;
        let l = points.len();
        let li = l as i64;
        let p = (l as f64 - if self.closed { 0.0 } else { 1.0 }) * t;
        let mut int_point = floor(p) as i64;
        let mut weight = p - int_point as f64;
        if self.closed {
            int_point += if int_point > 0 { 0 } else { (int_point.abs() / li + 1) * li };
        } else if weight == 0.0 && int_point == li - 1 {
            int_point = li - 2;
            weight = 1.0;
        }
        // JavaScript's % keeps the sign of the dividend
        let at = |i: i64| points[(i % li) as usize];
        let p0 = if self.closed || int_point > 0 { at(int_point - 1) } else { (points[0] - points[1]) + points[0] };
        let p1 = at(int_point);
        let p2 = at(int_point + 1);
        let p3 = if self.closed || int_point + 2 < li {
            at(int_point + 2)
        } else {
            (points[l - 1] - points[l - 2]) + points[l - 1]
        };
        let (px, py, pz) = match self.curve_type {
            CurveType::Centripetal | CurveType::Chordal => {
                let pw = if self.curve_type == CurveType::Chordal { 0.5 } else { 0.25 };
                let mut dt0 = pow(p0.distance_to_squared(p1), pw);
                let mut dt1 = pow(p1.distance_to_squared(p2), pw);
                let mut dt2 = pow(p2.distance_to_squared(p3), pw);
                if dt1 < 1e-4 {
                    dt1 = 1.0;
                }
                if dt0 < 1e-4 {
                    dt0 = dt1;
                }
                if dt2 < 1e-4 {
                    dt2 = dt1;
                }
                (
                    CubicPoly::nonuniform(p0.x, p1.x, p2.x, p3.x, dt0, dt1, dt2),
                    CubicPoly::nonuniform(p0.y, p1.y, p2.y, p3.y, dt0, dt1, dt2),
                    CubicPoly::nonuniform(p0.z, p1.z, p2.z, p3.z, dt0, dt1, dt2),
                )
            }
            CurveType::CatmullRom => (
                CubicPoly::catmull_rom(p0.x, p1.x, p2.x, p3.x, self.tension),
                CubicPoly::catmull_rom(p0.y, p1.y, p2.y, p3.y, self.tension),
                CubicPoly::catmull_rom(p0.z, p1.z, p2.z, p3.z, self.tension),
            ),
        };
        Vector3::new(px.calc(weight), py.calc(weight), pz.calc(weight))
    }
}

/// `THREE.QuadraticBezierCurve3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadraticBezierCurve3 {
    /// Start.
    pub v0: Vector3,
    /// Control point.
    pub v1: Vector3,
    /// End.
    pub v2: Vector3,
}

impl Curve<Vector3> for QuadraticBezierCurve3 {
    fn get_point(&self, t: f64) -> Vector3 {
        let (v0, v1, v2) = (self.v0, self.v1, self.v2);
        Vector3::new(
            quadratic_bezier(t, v0.x, v1.x, v2.x),
            quadratic_bezier(t, v0.y, v1.y, v2.y),
            quadratic_bezier(t, v0.z, v1.z, v2.z),
        )
    }
}

/// `THREE.LineCurve3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineCurve3 {
    /// Start.
    pub v1: Vector3,
    /// End.
    pub v2: Vector3,
}

impl Curve<Vector3> for LineCurve3 {
    fn get_point(&self, t: f64) -> Vector3 {
        if t == 1.0 { self.v2 } else { (self.v2 - self.v1) * t + self.v1 }
    }
    fn get_point_at(&self, u: f64) -> Vector3 {
        self.get_point(u)
    }
    fn get_tangent(&self, _t: f64) -> Vector3 {
        (self.v2 - self.v1).normalized()
    }
    fn get_tangent_at(&self, u: f64) -> Vector3 {
        self.get_tangent(u)
    }
}

/// A 2-D curve of a [`Path`].
#[derive(Debug, Clone, PartialEq)]
pub enum Curve2 {
    /// `LineCurve`.
    Line {
        /// Start.
        v1: Vector2,
        /// End.
        v2: Vector2,
    },
    /// `QuadraticBezierCurve`.
    Quadratic {
        /// Start.
        v0: Vector2,
        /// Control point.
        v1: Vector2,
        /// End.
        v2: Vector2,
    },
    /// `CubicBezierCurve`.
    Cubic {
        /// Start.
        v0: Vector2,
        /// First control point.
        v1: Vector2,
        /// Second control point.
        v2: Vector2,
        /// End.
        v3: Vector2,
    },
    /// `EllipseCurve`.
    Ellipse(EllipseCurve),
}

/// `THREE.EllipseCurve`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseCurve {
    /// Centre x.
    pub ax: f64,
    /// Centre y.
    pub ay: f64,
    /// Radius along x.
    pub x_radius: f64,
    /// Radius along y.
    pub y_radius: f64,
    /// Start angle.
    pub start_angle: f64,
    /// End angle.
    pub end_angle: f64,
    /// Clockwise.
    pub clockwise: bool,
    /// Rotation of the ellipse.
    pub rotation: f64,
}

impl Curve<Vector2> for EllipseCurve {
    fn get_point(&self, t: f64) -> Vector2 {
        let two_pi = PI * 2.0;
        let mut delta = self.end_angle - self.start_angle;
        let same_points = delta.abs() < f64::EPSILON;
        while delta < 0.0 {
            delta += two_pi;
        }
        while delta > two_pi {
            delta -= two_pi;
        }
        if delta < f64::EPSILON {
            delta = if same_points { 0.0 } else { two_pi };
        }
        if self.clockwise && !same_points {
            delta = if delta == two_pi { -two_pi } else { delta - two_pi };
        }
        let angle = self.start_angle + t * delta;
        let mut x = self.ax + self.x_radius * cos(angle);
        let mut y = self.ay + self.y_radius * sin(angle);
        if self.rotation != 0.0 {
            let (c, s) = (cos(self.rotation), sin(self.rotation));
            let (tx, ty) = (x - self.ax, y - self.ay);
            x = tx * c - ty * s + self.ax;
            y = tx * s + ty * c + self.ay;
        }
        Vector2::new(x, y)
    }
}

impl Curve<Vector2> for Curve2 {
    fn get_point(&self, t: f64) -> Vector2 {
        match *self {
            Self::Line { v1, v2 } => {
                if t == 1.0 {
                    v2
                } else {
                    (v2 - v1) * t + v1
                }
            }
            Self::Quadratic { v0, v1, v2 } => {
                Vector2::new(quadratic_bezier(t, v0.x, v1.x, v2.x), quadratic_bezier(t, v0.y, v1.y, v2.y))
            }
            Self::Cubic { v0, v1, v2, v3 } => {
                Vector2::new(cubic_bezier(t, v0.x, v1.x, v2.x, v3.x), cubic_bezier(t, v0.y, v1.y, v2.y, v3.y))
            }
            Self::Ellipse(e) => e.get_point(t),
        }
    }
    fn get_point_at(&self, u: f64) -> Vector2 {
        if let Self::Line { .. } = self {
            self.get_point(u)
        } else {
            let lengths = self.get_lengths(self.arc_length_divisions());
            self.get_point(u_to_t(&lengths, u))
        }
    }
    fn get_tangent(&self, t: f64) -> Vector2 {
        if let Self::Line { v1, v2 } = *self {
            (v2 - v1).normalized()
        } else {
            let delta = 0.0001;
            let t1 = if t - delta < 0.0 { 0.0 } else { t - delta };
            let t2 = if t + delta > 1.0 { 1.0 } else { t + delta };
            (self.get_point(t2) - self.get_point(t1)).normalized()
        }
    }
}

/// `THREE.Path`: a sequence of 2-D curves drawn like a canvas path.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Path {
    /// The curves, in order.
    pub curves: Vec<Curve2>,
    /// `autoClose`.
    pub auto_close: bool,
    current_point: Vector2,
}

impl Path {
    /// `new Path()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `new Path(points)` / `setFromPoints(points)`.
    pub fn from_points(points: &[Vector2]) -> Self {
        let mut p = Self::new();
        if let Some(first) = points.first() {
            p.move_to(first.x, first.y);
            for q in &points[1..] {
                p.line_to(q.x, q.y);
            }
        }
        p
    }

    /// `moveTo(x, y)`.
    pub fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.current_point = Vector2::new(x, y);
        self
    }

    /// `lineTo(x, y)`.
    pub fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.curves.push(Curve2::Line { v1: self.current_point, v2: Vector2::new(x, y) });
        self.current_point = Vector2::new(x, y);
        self
    }

    /// `quadraticCurveTo(cpx, cpy, x, y)`.
    pub fn quadratic_curve_to(&mut self, cpx: f64, cpy: f64, x: f64, y: f64) -> &mut Self {
        self.curves.push(Curve2::Quadratic {
            v0: self.current_point,
            v1: Vector2::new(cpx, cpy),
            v2: Vector2::new(x, y),
        });
        self.current_point = Vector2::new(x, y);
        self
    }

    /// `bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y)`.
    pub fn bezier_curve_to(&mut self, cp1x: f64, cp1y: f64, cp2x: f64, cp2y: f64, x: f64, y: f64) -> &mut Self {
        self.curves.push(Curve2::Cubic {
            v0: self.current_point,
            v1: Vector2::new(cp1x, cp1y),
            v2: Vector2::new(cp2x, cp2y),
            v3: Vector2::new(x, y),
        });
        self.current_point = Vector2::new(x, y);
        self
    }

    /// `arc(x, y, radius, start, end, clockwise)`, relative to the current point.
    pub fn arc(&mut self, x: f64, y: f64, radius: f64, start: f64, end: f64, clockwise: bool) -> &mut Self {
        let (x0, y0) = (self.current_point.x, self.current_point.y);
        self.absarc(x + x0, y + y0, radius, start, end, clockwise)
    }

    /// `absarc(x, y, radius, start, end, clockwise)`.
    pub fn absarc(&mut self, x: f64, y: f64, radius: f64, start: f64, end: f64, clockwise: bool) -> &mut Self {
        self.absellipse(x, y, radius, radius, start, end, clockwise, 0.0)
    }

    /// `absellipse(x, y, xRadius, yRadius, start, end, clockwise, rotation)`.
    #[allow(clippy::too_many_arguments)]
    pub fn absellipse(
        &mut self,
        x: f64,
        y: f64,
        x_radius: f64,
        y_radius: f64,
        start: f64,
        end: f64,
        clockwise: bool,
        rotation: f64,
    ) -> &mut Self {
        let curve =
            EllipseCurve { ax: x, ay: y, x_radius, y_radius, start_angle: start, end_angle: end, clockwise, rotation };
        if !self.curves.is_empty() {
            let first = curve.get_point(0.0);
            if first != self.current_point {
                self.line_to(first.x, first.y);
            }
        }
        self.curves.push(Curve2::Ellipse(curve));
        self.current_point = curve.get_point(1.0);
        self
    }

    /// `closePath()`.
    pub fn close_path(&mut self) -> &mut Self {
        if let (Some(first), Some(last)) = (self.curves.first(), self.curves.last()) {
            let start = first.get_point(0.0);
            let end = last.get_point(1.0);
            if start != end {
                self.curves.push(Curve2::Line { v1: end, v2: start });
            }
        }
        self
    }

    /// `getPoints(divisions)` (default 12): each curve sampled at its own resolution, without
    /// consecutive duplicates.
    pub fn get_points(&self, divisions: usize) -> Vec<Vector2> {
        let mut points: Vec<Vector2> = Vec::new();
        let mut last: Option<Vector2> = None;
        for curve in &self.curves {
            let resolution = match curve {
                Curve2::Ellipse(_) => divisions * 2,
                Curve2::Line { .. } => 1,
                _ => divisions,
            };
            for point in curve.get_points(resolution) {
                if last == Some(point) {
                    continue;
                }
                points.push(point);
                last = Some(point);
            }
        }
        if self.auto_close && points.len() > 1 && points[points.len() - 1] != points[0] {
            points.push(points[0]);
        }
        points
    }
}

/// `THREE.Shape`: an outline and its holes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    /// The outline.
    pub path: Path,
    /// The holes.
    pub holes: Vec<Path>,
}

impl Shape {
    /// `new Shape()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `new Shape(points)`.
    pub fn from_points(points: &[Vector2]) -> Self {
        Self { path: Path::from_points(points), holes: Vec::new() }
    }

    /// `extractPoints(divisions)`: the outline and the holes, sampled.
    pub fn extract_points(&self, divisions: usize) -> (Vec<Vector2>, Vec<Vec<Vector2>>) {
        (self.path.get_points(divisions), self.holes.iter().map(|h| h.get_points(divisions)).collect())
    }
}

impl std::ops::Deref for Shape {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl std::ops::DerefMut for Shape {
    fn deref_mut(&mut self) -> &mut Path {
        &mut self.path
    }
}
