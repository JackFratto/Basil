//! World coordinate conventions. Every other module relies on these; they are fixed for the
//! whole engine.
//!
//! - **Right-handed, Z-up.** +X east, +Y north, +Z up, matching IFC, Revit, and Navisworks,
//!   so BIM data imports without an axis swap.
//! - **Units are meters.**
//! - **Precision is `f64`.** Project coordinates are often survey-scale (state-plane or UTM
//!   offsets of 10^6–10^7 m). The GPU never sees these values: renderers receive positions
//!   relative to the camera eye, converted to `f32` only after that subtraction.

/// World-space vector/point (meters, f64).
pub type Vec3 = glam::DVec3;

/// World-space 4×4 matrix (f64, column-major).
pub type Mat4 = glam::DMat4;

/// The world up axis.
pub const WORLD_UP: Vec3 = Vec3::Z;

/// True when every component of `v` is finite (not NaN, not ±∞).
#[inline]
pub fn is_finite_vec(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}
