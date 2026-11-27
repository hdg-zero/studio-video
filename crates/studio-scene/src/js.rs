//! JavaScript's `Math` functions, as V8 computes them.
//!
//! V8 implements `Math.sin`, `cos`, `atan2`, `exp`, `log`… with a port of fdlibm; the `libm`
//! crate is a port of musl's, itself fdlibm. Using it rather than the platform's C library keeps
//! the geometry and the scene animations on the values the TypeScript scenes computed.

/// `Math.sin`.
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}
/// `Math.cos`.
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}
/// `Math.tan`.
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}
/// `Math.atan`.
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}
/// `Math.atan2`.
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
/// `Math.acos`.
pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}
/// `Math.asin`.
pub fn asin(x: f64) -> f64 {
    libm::asin(x)
}
/// `Math.exp`.
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}
/// `Math.log`.
pub fn log(x: f64) -> f64 {
    libm::log(x)
}
/// `Math.pow` and `**`.
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}
/// `Math.sqrt` (correctly rounded everywhere).
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}
/// `Math.ceil`.
pub fn ceil(x: f64) -> f64 {
    x.ceil()
}
/// `Math.floor`.
pub fn floor(x: f64) -> f64 {
    x.floor()
}
/// `Math.round`: halves go up.
pub fn round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}
/// `Math.PI`.
pub const PI: f64 = std::f64::consts::PI;
