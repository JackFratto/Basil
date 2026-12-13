use super::Viewport;
use crate::coords::{Mat4, Vec3};
use crate::geom::Ray;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How the view is projected onto the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Projection {
    /// Lines converge toward vanishing points; nearer things are larger.
    #[default]
    Perspective,
    /// Parallel (axonometric): no vanishing points, and `height` meters of the world fill the
    /// viewport's height at every depth, so parallel lines stay parallel and lengths along any
    /// one direction stay comparable.
    Parallel { height: f64 },
}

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
    /// Vertical field of view, radians (of the perspective view, which sets a parallel view's
    /// scale too).
    pub fov_y: f64,
    /// Perspective or parallel, and a parallel view's scale.
    #[serde(default)]
    pub projection: Projection,
    /// Near and far clip planes along the view direction from the eye (meters). In a parallel
    /// view the near plane may be behind the eye.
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

    /// Ray through a screen pixel (logical px, origin top-left): from the eye in perspective;
    /// in a parallel view straight along the view direction, starting at the near plane so it
    /// meets everything drawn.
    pub fn screen_ray(&self, x: f64, y: f64, viewport: &Viewport) -> Ray {
        let ndc_x = 2.0 * x / viewport.width - 1.0;
        let ndc_y = 1.0 - 2.0 * y / viewport.height;
        match self.projection {
            Projection::Perspective => {
                let tan_half = (self.fov_y * 0.5).tan();
                let dir = self.forward
                    + self.right * (ndc_x * tan_half * viewport.aspect())
                    + self.up * (ndc_y * tan_half);
                Ray::new(self.eye, dir)
            }
            Projection::Parallel { height } => {
                let half = height * 0.5;
                let side =
                    self.right * (ndc_x * half * viewport.aspect()) + self.up * (ndc_y * half);
                Ray::new(
                    self.eye + side + self.forward * self.near.min(0.0),
                    self.forward,
                )
            }
        }
    }

    /// The point on a screen pixel's line of sight at `depth` meters in front of the eye
    /// (along the view direction).
    pub fn screen_point(&self, x: f64, y: f64, depth: f64, viewport: &Viewport) -> Vec3 {
        let ray = self.screen_ray(x, y, viewport);
        let along = (ray.origin - self.eye).dot(self.forward);
        let per_meter = ray.dir.dot(self.forward).max(1e-12);
        ray.at((depth - along) / per_meter)
    }

    /// World size (meters) of one logical pixel at `p`: depending on its depth in perspective,
    /// the same everywhere in a parallel view.
    pub fn pixel_size(&self, p: Vec3, viewport: &Viewport) -> f64 {
        match self.projection {
            Projection::Perspective => {
                let depth = (p - self.eye).dot(self.forward).max(self.near);
                depth * 2.0 * (self.fov_y * 0.5).tan() / viewport.height
            }
            Projection::Parallel { height } => height / viewport.height,
        }
    }

    /// Whether this is a parallel (axonometric) view.
    pub fn is_parallel(&self) -> bool {
        matches!(self.projection, Projection::Parallel { .. })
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
