use super::Viewport;
use crate::coords::{Mat4, Vec3};
use crate::geom::Ray;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Everything observable about a camera: the stable *output* half of the camera contract.
///
/// `view` maps world → view space (right-handed; camera looks down −Z, +Y up).
/// `proj` maps view → clip space with depth in [0, 1].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CameraObservation {
    #[ts(type = "[number, number, number]")]
    pub eye: Vec3,
    #[ts(type = "[number, number, number]")]
    pub pivot: Vec3,
    /// Unit view direction.
    #[ts(type = "[number, number, number]")]
    pub forward: Vec3,
    /// Unit screen-right direction.
    #[ts(type = "[number, number, number]")]
    pub right: Vec3,
    /// Unit screen-up direction.
    #[ts(type = "[number, number, number]")]
    pub up: Vec3,
    /// Vertical field of view, radians.
    pub fov_y: f64,
    pub near: f64,
    pub far: f64,
    /// Column-major 4×4.
    #[ts(type = "number[]")]
    pub view: Mat4,
    /// Column-major 4×4.
    #[ts(type = "number[]")]
    pub proj: Mat4,
}

impl CameraObservation {
    /// World point → view space (camera at origin, looking down −Z).
    pub fn to_view(&self, p: Vec3) -> Vec3 {
        self.view.transform_point3(p)
    }

    /// World point → normalized device coordinates, or `None` if at/behind the eye plane.
    pub fn project(&self, p: Vec3) -> Option<Vec3> {
        let clip = self.proj * self.view * p.extend(1.0);
        (clip.w > 0.0).then(|| clip.truncate() / clip.w)
    }

    /// NDC → logical screen pixels (origin top-left, +y down).
    pub fn ndc_to_screen(ndc: Vec3, viewport: &Viewport) -> (f64, f64) {
        (
            (ndc.x + 1.0) * 0.5 * viewport.width,
            (1.0 - ndc.y) * 0.5 * viewport.height,
        )
    }

    /// World point → logical screen pixels, or `None` if behind the camera.
    pub fn project_to_screen(&self, p: Vec3, viewport: &Viewport) -> Option<(f64, f64)> {
        self.project(p)
            .map(|ndc| Self::ndc_to_screen(ndc, viewport))
    }

    /// Ray from the eye through a screen pixel (logical px, origin top-left).
    pub fn screen_ray(&self, x: f64, y: f64, viewport: &Viewport) -> Ray {
        let ndc_x = 2.0 * x / viewport.width - 1.0;
        let ndc_y = 1.0 - 2.0 * y / viewport.height;
        let tan_half = (self.fov_y * 0.5).tan();
        let dir = self.forward
            + self.right * (ndc_x * tan_half * viewport.aspect())
            + self.up * (ndc_y * tan_half);
        Ray::new(self.eye, dir)
    }

    /// Distance from eye to pivot.
    pub fn pivot_distance(&self) -> f64 {
        (self.pivot - self.eye).length()
    }

    /// Pitch of the view direction in radians (positive = looking up).
    pub fn pitch(&self) -> f64 {
        self.forward.z.clamp(-1.0, 1.0).asin()
    }

    /// Heading of the view direction about +Z in radians (0 = +X, π/2 = +Y).
    pub fn yaw(&self) -> f64 {
        self.forward.y.atan2(self.forward.x)
    }
}
