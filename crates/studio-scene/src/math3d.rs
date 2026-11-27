//! three.js r160's `Vector2`, `Vector3`, `Quaternion`, `Euler`, `Matrix4` and `Color`, with the
//! same formulas (three.js, MIT, © three.js authors).
//!
//! These are not `glam`'s types on purpose: three.js' `lerp`, `normalize` or `divideScalar` do
//! not round like glam's, and a scene must compute the very numbers its TypeScript version did.
//! Values are `Copy`; mutating methods mirror three.js (`v.set(…)`, `v.normalize()`), the others
//! return a new value (`a.lerp(b, k)` is `a.clone().lerp(b, k)`).

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use crate::js::{acos, asin, atan2, cos, pow, sin, sqrt};
use crate::math::clamp;

/// `THREE.Vector2`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vector2 {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

impl Vector2 {
    /// `new Vector2(x, y)`.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    /// `distanceTo`.
    pub fn distance_to(self, v: Self) -> f64 {
        let (dx, dy) = (self.x - v.x, self.y - v.y);
        sqrt(dx * dx + dy * dy)
    }
    /// `length`.
    pub fn length(self) -> f64 {
        sqrt(self.x * self.x + self.y * self.y)
    }
    /// `normalize()` as a new value.
    #[must_use]
    pub fn normalized(self) -> Self {
        let l = self.length();
        self * (1.0 / if l == 0.0 { 1.0 } else { l })
    }
}

impl Add for Vector2 {
    type Output = Self;
    fn add(self, v: Self) -> Self {
        Self::new(self.x + v.x, self.y + v.y)
    }
}
impl Sub for Vector2 {
    type Output = Self;
    fn sub(self, v: Self) -> Self {
        Self::new(self.x - v.x, self.y - v.y)
    }
}
impl Mul<f64> for Vector2 {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

/// `THREE.Vector3`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vector3 {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
    /// z.
    pub z: f64,
}

/// `new THREE.Vector3(x, y, z)`.
pub const fn vec3(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3 { x, y, z }
}

impl Vector3 {
    /// `(0, 0, 0)`.
    pub const ZERO: Self = vec3(0.0, 0.0, 0.0);
    /// `(1, 1, 1)`.
    pub const ONE: Self = vec3(1.0, 1.0, 1.0);

    /// `new Vector3(x, y, z)`.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    /// `set(x, y, z)`.
    pub fn set(&mut self, x: f64, y: f64, z: f64) -> &mut Self {
        *self = Self::new(x, y, z);
        self
    }
    /// `setScalar(s)`.
    pub fn set_scalar(&mut self, s: f64) -> &mut Self {
        *self = Self::new(s, s, s);
        self
    }
    /// `addScaledVector(v, s)` as a new value.
    #[must_use]
    pub fn add_scaled(self, v: Self, s: f64) -> Self {
        Self::new(self.x + v.x * s, self.y + v.y * s, self.z + v.z * s)
    }
    /// `multiplyScalar(s)` as a new value (same as `* s`).
    #[must_use]
    pub fn scaled(self, s: f64) -> Self {
        self * s
    }
    /// `divideScalar(s)`: multiplies by `1 / s`, as three.js does.
    #[must_use]
    pub fn div_scalar(self, s: f64) -> Self {
        self * (1.0 / s)
    }
    /// `multiply(v)`: component-wise product.
    #[must_use]
    pub fn mul_vec(self, v: Self) -> Self {
        Self::new(self.x * v.x, self.y * v.y, self.z * v.z)
    }
    /// `lerp(v, alpha)` as a new value.
    #[must_use]
    pub fn lerp(self, v: Self, alpha: f64) -> Self {
        Self::new(self.x + (v.x - self.x) * alpha, self.y + (v.y - self.y) * alpha, self.z + (v.z - self.z) * alpha)
    }
    /// `lerpVectors(a, b, alpha)`.
    pub fn lerp_vectors(a: Self, b: Self, alpha: f64) -> Self {
        Self::new(a.x + (b.x - a.x) * alpha, a.y + (b.y - a.y) * alpha, a.z + (b.z - a.z) * alpha)
    }
    /// `dot(v)`.
    pub fn dot(self, v: Self) -> f64 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    /// `cross(v)` (`crossVectors(self, v)`).
    #[must_use]
    pub fn cross(self, b: Self) -> Self {
        let (ax, ay, az) = (self.x, self.y, self.z);
        let (bx, by, bz) = (b.x, b.y, b.z);
        Self::new(ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)
    }
    /// `lengthSq()`.
    pub fn length_sq(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }
    /// `length()`.
    pub fn length(self) -> f64 {
        sqrt(self.x * self.x + self.y * self.y + self.z * self.z)
    }
    /// `normalize()` as a new value: divides by the length, or by 1 for a zero vector.
    #[must_use]
    pub fn normalized(self) -> Self {
        let l = self.length();
        self.div_scalar(if l == 0.0 { 1.0 } else { l })
    }
    /// `normalize()` in place.
    pub fn normalize(&mut self) -> &mut Self {
        *self = self.normalized();
        self
    }
    /// `setLength(l)` as a new value.
    #[must_use]
    pub fn with_length(self, l: f64) -> Self {
        self.normalized() * l
    }
    /// `distanceToSquared(v)`.
    pub fn distance_to_squared(self, v: Self) -> f64 {
        let (dx, dy, dz) = (self.x - v.x, self.y - v.y, self.z - v.z);
        dx * dx + dy * dy + dz * dz
    }
    /// `distanceTo(v)`.
    pub fn distance_to(self, v: Self) -> f64 {
        sqrt(self.distance_to_squared(v))
    }
    /// `angleTo(v)`.
    pub fn angle_to(self, v: Self) -> f64 {
        let denominator = sqrt(self.length_sq() * v.length_sq());
        if denominator == 0.0 {
            return std::f64::consts::FRAC_PI_2;
        }
        acos(clamp(self.dot(v) / denominator, -1.0, 1.0))
    }
    /// `applyMatrix4(m)` as a new value (with the perspective divide).
    #[must_use]
    pub fn apply_matrix4(self, m: &Matrix4) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        let e = &m.elements;
        let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
        Self::new(
            (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
            (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
            (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
        )
    }
    /// `transformDirection(m)` as a new value.
    #[must_use]
    pub fn transform_direction(self, m: &Matrix4) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        let e = &m.elements;
        Self::new(e[0] * x + e[4] * y + e[8] * z, e[1] * x + e[5] * y + e[9] * z, e[2] * x + e[6] * y + e[10] * z)
            .normalized()
    }
    /// `applyQuaternion(q)` as a new value.
    #[must_use]
    pub fn apply_quaternion(self, q: Quaternion) -> Self {
        let (vx, vy, vz) = (self.x, self.y, self.z);
        let (qx, qy, qz, qw) = (q.x, q.y, q.z, q.w);
        let tx = 2.0 * (qy * vz - qz * vy);
        let ty = 2.0 * (qz * vx - qx * vz);
        let tz = 2.0 * (qx * vy - qy * vx);
        Self::new(vx + qw * tx + qy * tz - qz * ty, vy + qw * ty + qz * tx - qx * tz, vz + qw * tz + qx * ty - qy * tx)
    }
    /// `applyEuler(e)` as a new value.
    #[must_use]
    pub fn apply_euler(self, e: Euler) -> Self {
        self.apply_quaternion(Quaternion::from_euler(e))
    }
    /// `applyAxisAngle(axis, angle)` as a new value.
    #[must_use]
    pub fn apply_axis_angle(self, axis: Self, angle: f64) -> Self {
        self.apply_quaternion(Quaternion::from_axis_angle(axis, angle))
    }
    /// `setFromMatrixPosition(m)`.
    pub fn from_matrix_position(m: &Matrix4) -> Self {
        Self::new(m.elements[12], m.elements[13], m.elements[14])
    }
    /// `setFromSphericalCoords(radius, phi, theta)`.
    pub fn from_spherical_coords(radius: f64, phi: f64, theta: f64) -> Self {
        let sin_phi_radius = sin(phi) * radius;
        Self::new(sin_phi_radius * sin(theta), cos(phi) * radius, sin_phi_radius * cos(theta))
    }
    /// `min(v)` component-wise.
    #[must_use]
    pub fn min(self, v: Self) -> Self {
        Self::new(self.x.min(v.x), self.y.min(v.y), self.z.min(v.z))
    }
    /// `max(v)` component-wise.
    #[must_use]
    pub fn max(self, v: Self) -> Self {
        Self::new(self.x.max(v.x), self.y.max(v.y), self.z.max(v.z))
    }
    /// `toArray()`.
    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
}

impl From<[f64; 3]> for Vector3 {
    fn from([x, y, z]: [f64; 3]) -> Self {
        Self::new(x, y, z)
    }
}
impl Add for Vector3 {
    type Output = Self;
    fn add(self, v: Self) -> Self {
        Self::new(self.x + v.x, self.y + v.y, self.z + v.z)
    }
}
impl AddAssign for Vector3 {
    fn add_assign(&mut self, v: Self) {
        *self = *self + v;
    }
}
impl Sub for Vector3 {
    type Output = Self;
    fn sub(self, v: Self) -> Self {
        Self::new(self.x - v.x, self.y - v.y, self.z - v.z)
    }
}
impl SubAssign for Vector3 {
    fn sub_assign(&mut self, v: Self) {
        *self = *self - v;
    }
}
impl Mul<f64> for Vector3 {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}
impl MulAssign<f64> for Vector3 {
    fn mul_assign(&mut self, s: f64) {
        *self = *self * s;
    }
}
impl Neg for Vector3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// `THREE.Quaternion`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quaternion {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
    /// z.
    pub z: f64,
    /// w.
    pub w: f64,
}

impl Default for Quaternion {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quaternion {
    /// The identity.
    pub const IDENTITY: Self = Self { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    /// `new Quaternion(x, y, z, w)`.
    pub const fn new(x: f64, y: f64, z: f64, w: f64) -> Self {
        Self { x, y, z, w }
    }

    /// `setFromEuler(e)`.
    pub fn from_euler(e: Euler) -> Self {
        let (x, y, z) = (e.x, e.y, e.z);
        let (c1, c2, c3) = (cos(x / 2.0), cos(y / 2.0), cos(z / 2.0));
        let (s1, s2, s3) = (sin(x / 2.0), sin(y / 2.0), sin(z / 2.0));
        match e.order {
            EulerOrder::Xyz => Self::new(
                s1 * c2 * c3 + c1 * s2 * s3,
                c1 * s2 * c3 - s1 * c2 * s3,
                c1 * c2 * s3 + s1 * s2 * c3,
                c1 * c2 * c3 - s1 * s2 * s3,
            ),
            EulerOrder::Yxz => Self::new(
                s1 * c2 * c3 + c1 * s2 * s3,
                c1 * s2 * c3 - s1 * c2 * s3,
                c1 * c2 * s3 - s1 * s2 * c3,
                c1 * c2 * c3 + s1 * s2 * s3,
            ),
            EulerOrder::Zxy => Self::new(
                s1 * c2 * c3 - c1 * s2 * s3,
                c1 * s2 * c3 + s1 * c2 * s3,
                c1 * c2 * s3 + s1 * s2 * c3,
                c1 * c2 * c3 - s1 * s2 * s3,
            ),
            EulerOrder::Zyx => Self::new(
                s1 * c2 * c3 - c1 * s2 * s3,
                c1 * s2 * c3 + s1 * c2 * s3,
                c1 * c2 * s3 - s1 * s2 * c3,
                c1 * c2 * c3 + s1 * s2 * s3,
            ),
            EulerOrder::Yzx => Self::new(
                s1 * c2 * c3 + c1 * s2 * s3,
                c1 * s2 * c3 + s1 * c2 * s3,
                c1 * c2 * s3 - s1 * s2 * c3,
                c1 * c2 * c3 - s1 * s2 * s3,
            ),
            EulerOrder::Xzy => Self::new(
                s1 * c2 * c3 - c1 * s2 * s3,
                c1 * s2 * c3 - s1 * c2 * s3,
                c1 * c2 * s3 + s1 * s2 * c3,
                c1 * c2 * c3 + s1 * s2 * s3,
            ),
        }
    }

    /// `setFromAxisAngle(axis, angle)` (the axis must be normalised).
    pub fn from_axis_angle(axis: Vector3, angle: f64) -> Self {
        let half = angle / 2.0;
        let s = sin(half);
        Self::new(axis.x * s, axis.y * s, axis.z * s, cos(half))
    }

    /// `setFromRotationMatrix(m)` (the upper 3×3 must be a pure rotation).
    pub fn from_rotation_matrix(m: &Matrix4) -> Self {
        let te = &m.elements;
        let (m11, m12, m13) = (te[0], te[4], te[8]);
        let (m21, m22, m23) = (te[1], te[5], te[9]);
        let (m31, m32, m33) = (te[2], te[6], te[10]);
        let trace = m11 + m22 + m33;
        if trace > 0.0 {
            let s = 0.5 / sqrt(trace + 1.0);
            Self::new((m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s)
        } else if m11 > m22 && m11 > m33 {
            let s = 2.0 * sqrt(1.0 + m11 - m22 - m33);
            Self::new(0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s)
        } else if m22 > m33 {
            let s = 2.0 * sqrt(1.0 + m22 - m11 - m33);
            Self::new((m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s)
        } else {
            let s = 2.0 * sqrt(1.0 + m33 - m11 - m22);
            Self::new((m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s)
        }
    }

    /// `multiplyQuaternions(a, b)`.
    pub fn mul_quaternions(a: Self, b: Self) -> Self {
        let (qax, qay, qaz, qaw) = (a.x, a.y, a.z, a.w);
        let (qbx, qby, qbz, qbw) = (b.x, b.y, b.z, b.w);
        Self::new(
            qax * qbw + qaw * qbx + qay * qbz - qaz * qby,
            qay * qbw + qaw * qby + qaz * qbx - qax * qbz,
            qaz * qbw + qaw * qbz + qax * qby - qay * qbx,
            qaw * qbw - qax * qbx - qay * qby - qaz * qbz,
        )
    }

    /// `multiply(q)`: `self × q`.
    #[must_use]
    pub fn multiply(self, q: Self) -> Self {
        Self::mul_quaternions(self, q)
    }

    /// `premultiply(q)`: `q × self`.
    #[must_use]
    pub fn premultiply(self, q: Self) -> Self {
        Self::mul_quaternions(q, self)
    }

    /// `invert()` (the conjugate, for a unit quaternion).
    #[must_use]
    pub fn invert(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }

    /// `length()`.
    pub fn length(self) -> f64 {
        sqrt(self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w)
    }

    /// `normalize()` as a new value.
    #[must_use]
    pub fn normalized(self) -> Self {
        let l = self.length();
        if l == 0.0 {
            return Self::IDENTITY;
        }
        let l = 1.0 / l;
        Self::new(self.x * l, self.y * l, self.z * l, self.w * l)
    }
}

/// Order of the rotations of an [`Euler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EulerOrder {
    /// `'XYZ'`, three.js' default.
    #[default]
    Xyz,
    /// `'YXZ'`.
    Yxz,
    /// `'ZXY'`.
    Zxy,
    /// `'ZYX'`.
    Zyx,
    /// `'YZX'`.
    Yzx,
    /// `'XZY'`.
    Xzy,
}

/// `THREE.Euler`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Euler {
    /// Rotation about x (radians).
    pub x: f64,
    /// Rotation about y.
    pub y: f64,
    /// Rotation about z.
    pub z: f64,
    /// Order of the rotations.
    pub order: EulerOrder,
}

impl Euler {
    /// `new Euler(x, y, z)` (order XYZ).
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z, order: EulerOrder::Xyz }
    }

    /// `set(x, y, z)`, keeping the order.
    pub fn set(&mut self, x: f64, y: f64, z: f64) -> &mut Self {
        (self.x, self.y, self.z) = (x, y, z);
        self
    }

    /// `setFromRotationMatrix(m, order)`.
    pub fn from_rotation_matrix(m: &Matrix4, order: EulerOrder) -> Self {
        let te = &m.elements;
        let (m11, m12, m13) = (te[0], te[4], te[8]);
        let (m21, m22, m23) = (te[1], te[5], te[9]);
        let (m31, m32, m33) = (te[2], te[6], te[10]);
        let lim = 0.999_999_9;
        let (x, y, z) = match order {
            EulerOrder::Xyz => {
                let y = asin(clamp(m13, -1.0, 1.0));
                if m13.abs() < lim { (atan2(-m23, m33), y, atan2(-m12, m11)) } else { (atan2(m32, m22), y, 0.0) }
            }
            EulerOrder::Yxz => {
                let x = asin(-clamp(m23, -1.0, 1.0));
                if m23.abs() < lim { (x, atan2(m13, m33), atan2(m21, m22)) } else { (x, atan2(-m31, m11), 0.0) }
            }
            EulerOrder::Zxy => {
                let x = asin(clamp(m32, -1.0, 1.0));
                if m32.abs() < lim { (x, atan2(-m31, m33), atan2(-m12, m22)) } else { (x, 0.0, atan2(m21, m11)) }
            }
            EulerOrder::Zyx => {
                let y = asin(-clamp(m31, -1.0, 1.0));
                if m31.abs() < lim { (atan2(m32, m33), y, atan2(m21, m11)) } else { (0.0, y, atan2(-m12, m22)) }
            }
            EulerOrder::Yzx => {
                let z = asin(clamp(m21, -1.0, 1.0));
                if m21.abs() < lim { (atan2(-m23, m22), atan2(-m31, m11), z) } else { (0.0, atan2(m13, m33), z) }
            }
            EulerOrder::Xzy => {
                let z = asin(-clamp(m12, -1.0, 1.0));
                if m12.abs() < lim { (atan2(m32, m22), atan2(m13, m11), z) } else { (atan2(-m23, m33), 0.0, z) }
            }
        };
        Self { x, y, z, order }
    }

    /// `setFromQuaternion(q, order)`.
    pub fn from_quaternion(q: Quaternion, order: EulerOrder) -> Self {
        Self::from_rotation_matrix(&Matrix4::from_quaternion(q), order)
    }
}

/// `THREE.Matrix4`: column-major `elements`, like three.js.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix4 {
    /// The 16 elements, column after column.
    pub elements: [f64; 16],
}

impl Default for Matrix4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix4 {
    /// The identity.
    #[rustfmt::skip]
    pub const IDENTITY: Self = Self { elements: [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ] };

    /// `set(n11, n12, …, n44)`: arguments row after row, as three.js takes them.
    #[allow(clippy::too_many_arguments)]
    #[rustfmt::skip]
    pub const fn from_rows(
        n11: f64, n12: f64, n13: f64, n14: f64,
        n21: f64, n22: f64, n23: f64, n24: f64,
        n31: f64, n32: f64, n33: f64, n34: f64,
        n41: f64, n42: f64, n43: f64, n44: f64,
    ) -> Self {
        Self { elements: [
            n11, n21, n31, n41,
            n12, n22, n32, n42,
            n13, n23, n33, n43,
            n14, n24, n34, n44,
        ] }
    }

    /// `compose(position, quaternion, scale)`.
    pub fn compose(position: Vector3, q: Quaternion, scale: Vector3) -> Self {
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let (x2, y2, z2) = (x + x, y + y, z + z);
        let (xx, xy, xz) = (x * x2, x * y2, x * z2);
        let (yy, yz, zz) = (y * y2, y * z2, z * z2);
        let (wx, wy, wz) = (w * x2, w * y2, w * z2);
        let (sx, sy, sz) = (scale.x, scale.y, scale.z);
        Self {
            elements: [
                (1.0 - (yy + zz)) * sx,
                (xy + wz) * sx,
                (xz - wy) * sx,
                0.0,
                (xy - wz) * sy,
                (1.0 - (xx + zz)) * sy,
                (yz + wx) * sy,
                0.0,
                (xz + wy) * sz,
                (yz - wx) * sz,
                (1.0 - (xx + yy)) * sz,
                0.0,
                position.x,
                position.y,
                position.z,
                1.0,
            ],
        }
    }

    /// `makeRotationFromQuaternion(q)`.
    pub fn from_quaternion(q: Quaternion) -> Self {
        Self::compose(Vector3::ZERO, q, Vector3::ONE)
    }

    /// `makeScale(x, y, z)`.
    #[rustfmt::skip]
    pub const fn make_scale(x: f64, y: f64, z: f64) -> Self {
        Self::from_rows(
            x, 0.0, 0.0, 0.0,
            0.0, y, 0.0, 0.0,
            0.0, 0.0, z, 0.0,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `makeTranslation(x, y, z)`.
    #[rustfmt::skip]
    pub const fn make_translation(x: f64, y: f64, z: f64) -> Self {
        Self::from_rows(
            1.0, 0.0, 0.0, x,
            0.0, 1.0, 0.0, y,
            0.0, 0.0, 1.0, z,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `makeRotationX(theta)`.
    #[rustfmt::skip]
    pub fn make_rotation_x(theta: f64) -> Self {
        let (c, s) = (cos(theta), sin(theta));
        Self::from_rows(
            1.0, 0.0, 0.0, 0.0,
            0.0, c, -s, 0.0,
            0.0, s, c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `makeRotationY(theta)`.
    #[rustfmt::skip]
    pub fn make_rotation_y(theta: f64) -> Self {
        let (c, s) = (cos(theta), sin(theta));
        Self::from_rows(
            c, 0.0, s, 0.0,
            0.0, 1.0, 0.0, 0.0,
            -s, 0.0, c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `makeRotationZ(theta)`.
    #[rustfmt::skip]
    pub fn make_rotation_z(theta: f64) -> Self {
        let (c, s) = (cos(theta), sin(theta));
        Self::from_rows(
            c, -s, 0.0, 0.0,
            s, c, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `makeRotationAxis(axis, angle)` (the axis must be normalised).
    #[rustfmt::skip]
    pub fn make_rotation_axis(axis: Vector3, angle: f64) -> Self {
        let (c, s) = (cos(angle), sin(angle));
        let t = 1.0 - c;
        let (x, y, z) = (axis.x, axis.y, axis.z);
        let (tx, ty) = (t * x, t * y);
        Self::from_rows(
            tx * x + c, tx * y - s * z, tx * z + s * y, 0.0,
            tx * y + s * z, ty * y + c, ty * z - s * x, 0.0,
            tx * z - s * y, ty * z + s * x, t * z * z + c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        )
    }

    /// `setPosition(x, y, z)`.
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) -> &mut Self {
        self.elements[12] = x;
        self.elements[13] = y;
        self.elements[14] = z;
        self
    }

    /// `scale(v)` in place.
    pub fn scale(&mut self, v: Vector3) -> &mut Self {
        let te = &mut self.elements;
        for (i, s) in [v.x, v.y, v.z].into_iter().enumerate() {
            for k in 0..4 {
                te[i * 4 + k] *= s;
            }
        }
        self
    }

    /// `multiplyMatrices(a, b)`: `a × b`.
    pub fn mul_matrices(a: &Self, b: &Self) -> Self {
        let ae = &a.elements;
        let be = &b.elements;
        let (a11, a12, a13, a14) = (ae[0], ae[4], ae[8], ae[12]);
        let (a21, a22, a23, a24) = (ae[1], ae[5], ae[9], ae[13]);
        let (a31, a32, a33, a34) = (ae[2], ae[6], ae[10], ae[14]);
        let (a41, a42, a43, a44) = (ae[3], ae[7], ae[11], ae[15]);
        let (b11, b12, b13, b14) = (be[0], be[4], be[8], be[12]);
        let (b21, b22, b23, b24) = (be[1], be[5], be[9], be[13]);
        let (b31, b32, b33, b34) = (be[2], be[6], be[10], be[14]);
        let (b41, b42, b43, b44) = (be[3], be[7], be[11], be[15]);
        let mut te = [0.0; 16];
        te[0] = a11 * b11 + a12 * b21 + a13 * b31 + a14 * b41;
        te[4] = a11 * b12 + a12 * b22 + a13 * b32 + a14 * b42;
        te[8] = a11 * b13 + a12 * b23 + a13 * b33 + a14 * b43;
        te[12] = a11 * b14 + a12 * b24 + a13 * b34 + a14 * b44;
        te[1] = a21 * b11 + a22 * b21 + a23 * b31 + a24 * b41;
        te[5] = a21 * b12 + a22 * b22 + a23 * b32 + a24 * b42;
        te[9] = a21 * b13 + a22 * b23 + a23 * b33 + a24 * b43;
        te[13] = a21 * b14 + a22 * b24 + a23 * b34 + a24 * b44;
        te[2] = a31 * b11 + a32 * b21 + a33 * b31 + a34 * b41;
        te[6] = a31 * b12 + a32 * b22 + a33 * b32 + a34 * b42;
        te[10] = a31 * b13 + a32 * b23 + a33 * b33 + a34 * b43;
        te[14] = a31 * b14 + a32 * b24 + a33 * b34 + a34 * b44;
        te[3] = a41 * b11 + a42 * b21 + a43 * b31 + a44 * b41;
        te[7] = a41 * b12 + a42 * b22 + a43 * b32 + a44 * b42;
        te[11] = a41 * b13 + a42 * b23 + a43 * b33 + a44 * b43;
        te[15] = a41 * b14 + a42 * b24 + a43 * b34 + a44 * b44;
        Self { elements: te }
    }

    /// `multiply(m)`: `self × m`.
    #[must_use]
    pub fn multiply(&self, m: &Self) -> Self {
        Self::mul_matrices(self, m)
    }

    /// `premultiply(m)`: `m × self`.
    #[must_use]
    pub fn premultiply(&self, m: &Self) -> Self {
        Self::mul_matrices(m, self)
    }

    /// `lookAt(eye, target, up)`: the rotation part only, the rest is kept.
    pub fn look_at(&mut self, eye: Vector3, target: Vector3, up: Vector3) -> &mut Self {
        let mut z = eye - target;
        if z.length_sq() == 0.0 {
            z.z = 1.0;
        }
        z = z.normalized();
        let mut x = up.cross(z);
        if x.length_sq() == 0.0 {
            if up.z.abs() == 1.0 {
                z.x += 0.0001;
            } else {
                z.z += 0.0001;
            }
            z = z.normalized();
            x = up.cross(z);
        }
        x = x.normalized();
        let y = z.cross(x);
        let te = &mut self.elements;
        (te[0], te[4], te[8]) = (x.x, y.x, z.x);
        (te[1], te[5], te[9]) = (x.y, y.y, z.y);
        (te[2], te[6], te[10]) = (x.z, y.z, z.z);
        self
    }

    /// `extractRotation(m)`: the rotation of `m` without its scale.
    pub fn extract_rotation(m: &Self) -> Self {
        let me = &m.elements;
        let col = |i: usize| vec3(me[i], me[i + 1], me[i + 2]);
        let sx = 1.0 / col(0).length();
        let sy = 1.0 / col(4).length();
        let sz = 1.0 / col(8).length();
        let mut te = [0.0; 16];
        for (base, s) in [(0, sx), (4, sy), (8, sz)] {
            te[base] = me[base] * s;
            te[base + 1] = me[base + 1] * s;
            te[base + 2] = me[base + 2] * s;
            te[base + 3] = 0.0;
        }
        te[15] = 1.0;
        Self { elements: te }
    }

    /// `invert()` as a new value (all zeros when singular, as three.js).
    #[must_use]
    pub fn inverted(&self) -> Self {
        let te = &self.elements;
        let (n11, n21, n31, n41) = (te[0], te[1], te[2], te[3]);
        let (n12, n22, n32, n42) = (te[4], te[5], te[6], te[7]);
        let (n13, n23, n33, n43) = (te[8], te[9], te[10], te[11]);
        let (n14, n24, n34, n44) = (te[12], te[13], te[14], te[15]);
        let t11 =
            n23 * n34 * n42 - n24 * n33 * n42 + n24 * n32 * n43 - n22 * n34 * n43 - n23 * n32 * n44 + n22 * n33 * n44;
        let t12 =
            n14 * n33 * n42 - n13 * n34 * n42 - n14 * n32 * n43 + n12 * n34 * n43 + n13 * n32 * n44 - n12 * n33 * n44;
        let t13 =
            n13 * n24 * n42 - n14 * n23 * n42 + n14 * n22 * n43 - n12 * n24 * n43 - n13 * n22 * n44 + n12 * n23 * n44;
        let t14 =
            n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34 - n12 * n23 * n34;
        let det = n11 * t11 + n21 * t12 + n31 * t13 + n41 * t14;
        if det == 0.0 {
            return Self { elements: [0.0; 16] };
        }
        let d = 1.0 / det;
        let mut o = [0.0; 16];
        o[0] = t11 * d;
        o[1] = (n24 * n33 * n41 - n23 * n34 * n41 - n24 * n31 * n43 + n21 * n34 * n43 + n23 * n31 * n44
            - n21 * n33 * n44)
            * d;
        o[2] = (n22 * n34 * n41 - n24 * n32 * n41 + n24 * n31 * n42 - n21 * n34 * n42 - n22 * n31 * n44
            + n21 * n32 * n44)
            * d;
        o[3] = (n23 * n32 * n41 - n22 * n33 * n41 - n23 * n31 * n42 + n21 * n33 * n42 + n22 * n31 * n43
            - n21 * n32 * n43)
            * d;
        o[4] = t12 * d;
        o[5] = (n13 * n34 * n41 - n14 * n33 * n41 + n14 * n31 * n43 - n11 * n34 * n43 - n13 * n31 * n44
            + n11 * n33 * n44)
            * d;
        o[6] = (n14 * n32 * n41 - n12 * n34 * n41 - n14 * n31 * n42 + n11 * n34 * n42 + n12 * n31 * n44
            - n11 * n32 * n44)
            * d;
        o[7] = (n12 * n33 * n41 - n13 * n32 * n41 + n13 * n31 * n42 - n11 * n33 * n42 - n12 * n31 * n43
            + n11 * n32 * n43)
            * d;
        o[8] = t13 * d;
        o[9] = (n14 * n23 * n41 - n13 * n24 * n41 - n14 * n21 * n43 + n11 * n24 * n43 + n13 * n21 * n44
            - n11 * n23 * n44)
            * d;
        o[10] = (n12 * n24 * n41 - n14 * n22 * n41 + n14 * n21 * n42 - n11 * n24 * n42 - n12 * n21 * n44
            + n11 * n22 * n44)
            * d;
        o[11] = (n13 * n22 * n41 - n12 * n23 * n41 - n13 * n21 * n42 + n11 * n23 * n42 + n12 * n21 * n43
            - n11 * n22 * n43)
            * d;
        o[12] = t14 * d;
        o[13] = (n13 * n24 * n31 - n14 * n23 * n31 + n14 * n21 * n33 - n11 * n24 * n33 - n13 * n21 * n34
            + n11 * n23 * n34)
            * d;
        o[14] = (n14 * n22 * n31 - n12 * n24 * n31 - n14 * n21 * n32 + n11 * n24 * n32 + n12 * n21 * n34
            - n11 * n22 * n34)
            * d;
        o[15] = (n12 * n23 * n31 - n13 * n22 * n31 + n13 * n21 * n32 - n11 * n23 * n32 - n12 * n21 * n33
            + n11 * n22 * n33)
            * d;
        Self { elements: o }
    }

    /// `makePerspective(left, right, top, bottom, near, far)` (WebGL clip space, z in [-1, 1]).
    #[rustfmt::skip]
    pub fn make_perspective(left: f64, right: f64, top: f64, bottom: f64, near: f64, far: f64) -> Self {
        let x = 2.0 * near / (right - left);
        let y = 2.0 * near / (top - bottom);
        let a = (right + left) / (right - left);
        let b = (top + bottom) / (top - bottom);
        let c = -(far + near) / (far - near);
        let d = (-2.0 * far * near) / (far - near);
        Self::from_rows(
            x, 0.0, a, 0.0,
            0.0, y, b, 0.0,
            0.0, 0.0, c, d,
            0.0, 0.0, -1.0, 0.0,
        )
    }

    /// `getMaxScaleOnAxis()`.
    pub fn max_scale_on_axis(&self) -> f64 {
        let te = &self.elements;
        let sx = te[0] * te[0] + te[1] * te[1] + te[2] * te[2];
        let sy = te[4] * te[4] + te[5] * te[5] + te[6] * te[6];
        let sz = te[8] * te[8] + te[9] * te[9] + te[10] * te[10];
        sqrt(sx.max(sy).max(sz))
    }

    /// The elements as 32-bit floats, as WebGL uploads them.
    pub fn to_f32(&self) -> [f32; 16] {
        self.elements.map(|v| v as f32)
    }
}

/// `THREE.Sphere`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    /// Centre.
    pub center: Vector3,
    /// Radius (negative: empty).
    pub radius: f64,
}

impl Sphere {
    /// `makeEmpty()`.
    pub const EMPTY: Self = Self { center: Vector3::ZERO, radius: -1.0 };

    /// `isEmpty()`.
    pub fn is_empty(&self) -> bool {
        self.radius < 0.0
    }

    /// `applyMatrix4(m)` as a new value.
    #[must_use]
    pub fn apply_matrix4(self, m: &Matrix4) -> Self {
        Self { center: self.center.apply_matrix4(m), radius: self.radius * m.max_scale_on_axis() }
    }

    /// `expandByPoint(p)`.
    pub fn expand_by_point(&mut self, point: Vector3) {
        if self.is_empty() {
            *self = Self { center: point, radius: 0.0 };
            return;
        }
        let v = point - self.center;
        let length_sq = v.length_sq();
        if length_sq > self.radius * self.radius {
            let length = sqrt(length_sq);
            let delta = (length - self.radius) * 0.5;
            self.center = self.center.add_scaled(v, delta / length);
            self.radius += delta;
        }
    }

    /// `union(sphere)`.
    pub fn union(&mut self, s: Self) {
        if s.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = s;
            return;
        }
        if self.center == s.center {
            self.radius = self.radius.max(s.radius);
        } else {
            let v2 = (s.center - self.center).with_length(s.radius);
            self.expand_by_point(s.center + v2);
            self.expand_by_point(s.center - v2);
        }
    }
}

/// `SRGBToLinear(c)`.
pub fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 { c * 0.077_399_380_8 } else { pow(c * 0.947_867_298_6 + 0.052_132_701_4, 2.4) }
}

/// `LinearToSRGB(c)`.
pub fn linear_to_srgb(c: f64) -> f64 {
    if c < 0.003_130_8 { c * 12.92 } else { 1.055 * pow(c, 0.41666) - 0.055 }
}

/// `THREE.Color`: linear-sRGB components (three.js' working colour space with colour management
/// enabled, the default of r160). Hex values and CSS strings are sRGB and converted on the way in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red, linear.
    pub r: f64,
    /// Green, linear.
    pub g: f64,
    /// Blue, linear.
    pub b: f64,
}

impl Default for Color {
    fn default() -> Self {
        Self { r: 1.0, g: 1.0, b: 1.0 }
    }
}

fn hue2rgb(p: f64, q: f64, t: f64) -> f64 {
    let mut t = t;
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * 6.0 * (2.0 / 3.0 - t);
    }
    p
}

fn euclidean_modulo(n: f64, m: f64) -> f64 {
    ((n % m) + m) % m
}

/// What `new THREE.Color(…)` and `material.color.set(…)` accept.
pub trait IntoColor {
    /// The colour, in the working (linear) space.
    fn into_color(self) -> Color;
}
impl IntoColor for Color {
    fn into_color(self) -> Color {
        self
    }
}
impl IntoColor for u32 {
    fn into_color(self) -> Color {
        Color::hex(self)
    }
}
impl IntoColor for i32 {
    fn into_color(self) -> Color {
        Color::hex(self as u32)
    }
}
impl IntoColor for &str {
    fn into_color(self) -> Color {
        Color::style(self)
    }
}
impl IntoColor for &String {
    fn into_color(self) -> Color {
        Color::style(self)
    }
}

impl Color {
    /// `new Color(value)`: a hex number, a CSS string or a colour.
    pub fn new(value: impl IntoColor) -> Self {
        value.into_color()
    }

    /// `set(value)`.
    pub fn set(&mut self, value: impl IntoColor) -> &mut Self {
        *self = value.into_color();
        self
    }

    /// `new Color().setHex(hex)` (sRGB).
    pub fn hex(hex: u32) -> Self {
        let c = |v: u32| srgb_to_linear(f64::from(v & 255) / 255.0);
        Self { r: c(hex >> 16), g: c(hex >> 8), b: c(hex) }
    }

    /// `setHex(hex)`.
    pub fn set_hex(&mut self, hex: u32) -> &mut Self {
        *self = Self::hex(hex);
        self
    }

    /// `new Color(r, g, b)` / `setRGB(r, g, b)`: linear components, stored as given.
    pub const fn rgb(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    /// `setRGB(r, g, b, SRGBColorSpace)`: sRGB components.
    pub fn srgb(r: f64, g: f64, b: f64) -> Self {
        Self { r: srgb_to_linear(r), g: srgb_to_linear(g), b: srgb_to_linear(b) }
    }

    /// `setRGB(r, g, b)`.
    pub fn set_rgb(&mut self, r: f64, g: f64, b: f64) -> &mut Self {
        *self = Self::rgb(r, g, b);
        self
    }

    /// `setScalar(s)`.
    pub fn set_scalar(&mut self, s: f64) -> &mut Self {
        *self = Self::rgb(s, s, s);
        self
    }

    /// `setHSL(h, s, l)` in the working (linear) space, as three.js' default.
    pub fn hsl(h: f64, s: f64, l: f64) -> Self {
        let h = euclidean_modulo(h, 1.0);
        let s = clamp(s, 0.0, 1.0);
        let l = clamp(l, 0.0, 1.0);
        if s == 0.0 {
            return Self::rgb(l, l, l);
        }
        let p = if l <= 0.5 { l * (1.0 + s) } else { l + s - (l * s) };
        let q = (2.0 * l) - p;
        Self::rgb(hue2rgb(q, p, h + 1.0 / 3.0), hue2rgb(q, p, h), hue2rgb(q, p, h - 1.0 / 3.0))
    }

    /// `setHSL(h, s, l)`.
    pub fn set_hsl(&mut self, h: f64, s: f64, l: f64) -> &mut Self {
        *self = Self::hsl(h, s, l);
        self
    }

    /// `getHSL()` in the working space: `(h, s, l)`.
    pub fn get_hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r, self.g, self.b);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lightness = (min + max) / 2.0;
        if min == max {
            return (0.0, 0.0, lightness);
        }
        let delta = max - min;
        let saturation = if lightness <= 0.5 { delta / (max + min) } else { delta / (2.0 - max - min) };
        #[allow(clippy::float_cmp, reason = "three.js' `switch (max)`")]
        let hue = if max == r {
            (g - b) / delta + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (hue / 6.0, saturation, lightness)
    }

    /// `offsetHSL(h, s, l)`.
    pub fn offset_hsl(&mut self, h: f64, s: f64, l: f64) -> &mut Self {
        let (hh, ss, ll) = self.get_hsl();
        *self = Self::hsl(hh + h, ss + s, ll + l);
        self
    }

    /// `setStyle(css)`: `#rgb`, `#rrggbb`, `rgb()`, `rgba()`, `hsl()`, `hsla()` or a colour name.
    ///
    /// # Panics
    /// On a string three.js would not understand (it would warn and keep the previous colour,
    /// which is almost always a bug in the scene).
    pub fn style(css: &str) -> Self {
        Self::try_style(css).unwrap_or_else(|| panic!("THREE.Color: couleur CSS inconnue « {css} »"))
    }

    fn try_style(css: &str) -> Option<Self> {
        let s = css.trim();
        if let Some(hex) = s.strip_prefix('#') {
            let digits: Option<Vec<u32>> = hex.chars().map(|c| c.to_digit(16)).collect();
            let d = digits?;
            return match d.len() {
                3 => Some(Self::srgb(f64::from(d[0]) / 15.0, f64::from(d[1]) / 15.0, f64::from(d[2]) / 15.0)),
                6 => Some(Self::hex(u32::from_str_radix(hex, 16).ok()?)),
                _ => None,
            };
        }
        if let Some(open) = s.find('(') {
            let name = &s[..open];
            let inner = s[open + 1..].strip_suffix(')')?;
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() < 3 {
                return None;
            }
            return match name {
                "rgb" | "rgba" => {
                    if parts[..3].iter().all(|p| p.ends_with('%')) {
                        let v = |p: &str| {
                            p.trim_end_matches('%').parse::<u32>().ok().map(|v| f64::from(v.min(100)) / 100.0)
                        };
                        Some(Self::srgb(v(parts[0])?, v(parts[1])?, v(parts[2])?))
                    } else {
                        let v = |p: &str| p.parse::<u32>().ok().map(|v| f64::from(v.min(255)) / 255.0);
                        Some(Self::srgb(v(parts[0])?, v(parts[1])?, v(parts[2])?))
                    }
                }
                "hsl" | "hsla" => {
                    let h = parts[0].parse::<f64>().ok()? / 360.0;
                    let sat = parts[1].strip_suffix('%')?.parse::<f64>().ok()? / 100.0;
                    let l = parts[2].strip_suffix('%')?.parse::<f64>().ok()? / 100.0;
                    // setHSL(h, s, l, SRGBColorSpace): computed in sRGB, then converted
                    let c = Self::hsl(h, sat, l);
                    Some(Self::srgb(c.r, c.g, c.b))
                }
                _ => None,
            };
        }
        let lower = s.to_ascii_lowercase();
        let names = &crate::color_names::COLOR_NAMES;
        names.binary_search_by(|(n, _)| n.cmp(&lower.as_str())).ok().map(|i| Self::hex(names[i].1))
    }

    /// `getHex()`: the sRGB value.
    pub fn get_hex(self) -> u32 {
        let c = |v: f64| crate::js::round(clamp(linear_to_srgb(v) * 255.0, 0.0, 255.0)) as u32;
        c(self.r) * 65536 + c(self.g) * 256 + c(self.b)
    }

    /// `lerp(color, alpha)` as a new value.
    #[must_use]
    pub fn lerp(self, c: Self, alpha: f64) -> Self {
        Self::rgb(self.r + (c.r - self.r) * alpha, self.g + (c.g - self.g) * alpha, self.b + (c.b - self.b) * alpha)
    }

    /// `lerpColors(a, b, alpha)`.
    pub fn lerp_colors(a: Self, b: Self, alpha: f64) -> Self {
        Self::rgb(a.r + (b.r - a.r) * alpha, a.g + (b.g - a.g) * alpha, a.b + (b.b - a.b) * alpha)
    }

    /// `multiplyScalar(s)` as a new value.
    #[must_use]
    pub fn scaled(self, s: f64) -> Self {
        Self::rgb(self.r * s, self.g * s, self.b * s)
    }

    /// `multiply(c)` as a new value.
    #[must_use]
    pub fn mul_color(self, c: Self) -> Self {
        Self::rgb(self.r * c.r, self.g * c.g, self.b * c.b)
    }

    /// The components as 32-bit floats, as WebGL uploads them.
    pub fn to_f32(self) -> [f32; 3] {
        [self.r as f32, self.g as f32, self.b as f32]
    }
}

/// `add(c)`.
impl Add for Color {
    type Output = Self;
    fn add(self, c: Self) -> Self {
        Self::rgb(self.r + c.r, self.g + c.g, self.b + c.b)
    }
}

impl From<u32> for Color {
    fn from(v: u32) -> Self {
        Self::hex(v)
    }
}
impl From<&str> for Color {
    fn from(v: &str) -> Self {
        Self::style(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_follow_three() {
        let c = Color::hex(0x336699);
        assert_eq!(c.get_hex(), 0x336699);
        assert_eq!(Color::style("#369").get_hex(), 0x336699);
        assert_eq!(Color::style("rgb(51, 102, 153)").get_hex(), 0x336699);
        assert_eq!(Color::style("white").get_hex(), 0xffffff);
        assert_eq!(Color::hex(0xffffff), Color::rgb(1.0, 1.0, 1.0));
    }

    #[test]
    fn rotations_round_trip() {
        let e = Euler::new(0.3, -0.7, 1.1);
        let q = Quaternion::from_euler(e);
        let back = Euler::from_quaternion(q, EulerOrder::Xyz);
        assert!((back.x - e.x).abs() < 1e-12 && (back.y - e.y).abs() < 1e-12 && (back.z - e.z).abs() < 1e-12);
        let m = Matrix4::compose(vec3(1.0, 2.0, 3.0), q, vec3(2.0, 2.0, 2.0));
        let i = m.multiply(&m.inverted());
        for (k, v) in i.elements.iter().enumerate() {
            let want = if k % 5 == 0 { 1.0 } else { 0.0 };
            assert!((v - want).abs() < 1e-12);
        }
    }
}
