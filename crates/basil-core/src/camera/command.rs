use crate::coords::{Vec3, is_finite_vec};
use crate::geom::Aabb;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The camera command vocabulary. This is the stable *input* half of the camera contract.
/// Angles are radians; screen deltas are logical pixels (+x right, +y down).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CameraCommand {
    /// Turntable orbit around the pivot. `yaw` turns about world +Z; `pitch` raises the view
    /// direction (positive looks up), clamped to the model's pitch limit.
    Orbit { yaw: f64, pitch: f64 },
    /// Turn the view in place: like `Orbit`, but about the eye instead of the pivot. The eye
    /// never moves; the pivot swings with the view. Positive `yaw` turns left (about world +Z),
    /// positive `pitch` looks up (clamped to the model's pitch limit).
    Turn { yaw: f64, pitch: f64 },
    /// Drag the view plane. Content at pivot depth follows the cursor exactly.
    Pan { dx: f64, dy: f64 },
    /// Scale the eye's distance to the pivot by `factor` (< 1 moves closer), within limits.
    Dolly { factor: f64 },
    /// Move eye and pivot together by `delta`, expressed in `frame`.
    Translate {
        #[ts(type = "[number, number, number]")]
        delta: Vec3,
        frame: MoveFrame,
    },
    /// Move the orbit pivot. Never moves the camera.
    SetPivot {
        #[ts(type = "[number, number, number]")]
        point: Vec3,
    },
    /// Keep orientation; move so `bounds` fills the view, with the pivot at its center.
    Frame { bounds: Aabb },
    /// Place the eye and look at `target`, which becomes the pivot.
    LookAt {
        #[ts(type = "[number, number, number]")]
        eye: Vec3,
        #[ts(type = "[number, number, number]")]
        target: Vec3,
    },
    /// Set the vertical field of view (radians).
    SetFov { fov: f64 },
    /// Switch between a perspective and a parallel (axonometric) view. A parallel view shows
    /// the pivot at the same scale the perspective view does, so the switch doesn't jump there.
    SetProjection { parallel: bool },
}

/// Coordinate frame for [`CameraCommand::Translate`]. Components are always ordered
/// `(sideways, forward, up)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MoveFrame {
    /// World axes: x = +X (east), y = +Y (north), z = +Z (up).
    World,
    /// Camera axes: x = right, y = view direction, z = camera up.
    Camera,
    /// Walk/fly axes: x = right, y = heading projected onto XY, z = world up. With z = 0 the
    /// camera's height never changes.
    Horizontal,
}

impl CameraCommand {
    /// True when every numeric field is finite. Domain checks (factor > 0, etc.) are separate.
    pub fn is_finite(&self) -> bool {
        match *self {
            CameraCommand::Orbit { yaw, pitch } | CameraCommand::Turn { yaw, pitch } => {
                yaw.is_finite() && pitch.is_finite()
            }
            CameraCommand::Pan { dx, dy } => dx.is_finite() && dy.is_finite(),
            CameraCommand::Dolly { factor } => factor.is_finite(),
            CameraCommand::Translate { delta, .. } => is_finite_vec(delta),
            CameraCommand::SetPivot { point } => is_finite_vec(point),
            CameraCommand::Frame { bounds } => {
                is_finite_vec(bounds.min) && is_finite_vec(bounds.max)
            }
            CameraCommand::LookAt { eye, target } => is_finite_vec(eye) && is_finite_vec(target),
            CameraCommand::SetFov { fov } => fov.is_finite(),
            CameraCommand::SetProjection { .. } => true,
        }
    }
}
