//! Cameras.
//!
//! A camera is a [`CameraModel`]: a pure reducer `apply(state, command) -> state` plus an
//! `observe(state) -> CameraObservation` projection. The conformance suite
//! (`basil-conformance`) tests models **only** through commands and observations, so a model's
//! internal state can take any form.

mod command;
mod observation;
mod projection;
mod turntable;

pub use command::{CameraCommand, MoveFrame};
pub use observation::{CameraObservation, Projection};
pub use projection::{clip_planes, orthographic, perspective};
pub use turntable::{TurntableCamera, TurntableState};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt::Debug;
use ts_rs::TS;

/// Drawable area in logical (CSS) pixels. Device-pixel scaling is a renderer concern.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

impl Viewport {
    pub const fn new(width: f64, height: f64) -> Self {
        Viewport { width, height }
    }

    pub fn is_valid(&self) -> bool {
        self.width.is_finite() && self.height.is_finite() && self.width >= 1.0 && self.height >= 1.0
    }

    pub fn aspect(&self) -> f64 {
        self.width / self.height
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport::new(1280.0, 720.0)
    }
}

/// Behavioral limits a camera model promises to respect. The conformance suite reads these to
/// know which bounds to check.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CameraLimits {
    /// Closest the camera may dolly toward the pivot (meters).
    pub min_distance: f64,
    /// Farthest the camera may dolly from the pivot (meters).
    pub max_distance: f64,
    /// Maximum |pitch| in radians. Always strictly below π/2, so the camera never flips.
    pub pitch_limit: f64,
    /// Allowed vertical field of view range in radians (inclusive).
    pub min_fov: f64,
    pub max_fov: f64,
}

impl Default for CameraLimits {
    fn default() -> Self {
        CameraLimits {
            min_distance: 0.05,
            max_distance: 1.0e8,
            pitch_limit: 89.5_f64.to_radians(),
            min_fov: 1.0_f64.to_radians(),
            max_fov: 150.0_f64.to_radians(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, thiserror::Error, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CameraError {
    #[error("command contains a non-finite value (NaN or infinity)")]
    NonFinite,
    #[error("dolly factor must be a finite number > 0, got {factor}")]
    InvalidFactor { factor: f64 },
    #[error("field of view must be within the camera limits, got {fov} rad")]
    InvalidFov { fov: f64 },
    #[error("viewport must be finite and at least 1x1")]
    InvalidViewport,
    #[error("bounds must be finite with min <= max on every axis")]
    InvalidBounds,
    #[error("eye and target must be distinct points")]
    DegenerateLookAt,
}

/// A camera implementation. Implementations must be deterministic: the same inputs always give
/// bit-identical outputs.
pub trait CameraModel {
    /// Internal state. Opaque to the conformance suite apart from serialization (CAM-018).
    type State: Clone + Debug + PartialEq + Serialize + DeserializeOwned;

    /// A sensible starting state.
    fn initial(&self) -> Self::State;

    /// Apply one command. Invalid commands return `Err`; callers keep the previous state.
    fn apply(
        &self,
        state: &Self::State,
        command: &CameraCommand,
        viewport: &Viewport,
    ) -> Result<Self::State, CameraError>;

    /// Everything observable about the camera for a given viewport.
    fn observe(&self, state: &Self::State, viewport: &Viewport) -> CameraObservation;

    fn limits(&self) -> CameraLimits;
}
