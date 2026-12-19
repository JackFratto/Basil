//! Dimensions: an entity's measured extents drawn as dimension strings in solid lines of one
//! weight: extension lines from the element, a dimension line between them ending in arrowheads,
//! and a label.
//!
//! Strings are placed on the sides of the element that face the viewer and offset outward,
//! so they never cover it. Spacing is constant on screen (in logical pixels) at any zoom.

use basil_core::{CameraObservation, Entity, Geometry, Viewport};
use basil_render::AnnotationLine;
use glam::DVec3;

/// Edge → dimension line, logical px.
pub const OFFSET_PX: f64 = 24.0;
/// Gap between the element and the start of an extension line.
const GAP_PX: f64 = 4.0;
/// Extension lines run this far past the dimension line.
const BEYOND_PX: f64 = 6.0;
/// Arrowheads: length along the dimension line, and half their width.
const ARROW_PX: f64 = 7.0;
const ARROW_HALF_PX: f64 = 2.6;
/// Every stroke's width (logical px): solid lines, one weight.
pub const STROKE_PX: f32 = 1.5;
/// Label center, beyond the dimension line.
const LABEL_PX: f64 = 12.0;
/// Dimensions shorter than this on screen are left out (edge-on views).
const MIN_PX: f64 = 16.0;

/// One measured extent of an entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimension {
    /// Which of the entity's own axes this measures: 0 = width (x), 1 = depth (y), 2 = height (z).
    pub axis: usize,
    /// Meters.
    pub length: f64,
    /// The measured edge, on the entity.
    pub from: DVec3,
    pub to: DVec3,
    /// Unit direction from the edge out to the dimension line.
    pub outward: DVec3,
    /// World size of one logical pixel at this dimension's depth.
    pub pixel: f64,
}

/// A dimension's text and where to draw it (viewport logical px).
#[derive(Clone, Debug, PartialEq)]
pub struct DimensionLabel {
    pub axis: usize,
    pub text: String,
    pub x: f64,
    pub y: f64,
    /// Screen angle of the dimension line in radians, clockwise from +x, kept upright
    /// (-π/2..π/2], so text can be rotated to run along the line.
    pub angle: f64,
}

/// `"4.20 m"`, or `"450 mm"` below a meter.
pub fn format_length(meters: f64) -> String {
    if meters < 0.9995 {
        format!("{:.0} mm", meters * 1000.0)
    } else {
        format!("{meters:.2} m")
    }
}

impl Dimension {
    /// The dimension line (between the ticks).
    pub fn line(&self) -> (DVec3, DVec3) {
        let o = self.outward * OFFSET_PX * self.pixel;
        (self.from + o, self.to + o)
    }

    pub fn label(&self) -> String {
        format_length(self.length)
    }

    pub fn label_anchor(&self) -> DVec3 {
        let (a, b) = self.line();
        (a + b) * 0.5 + self.outward * LABEL_PX * self.pixel
    }

    /// The strokes, in `color` (the palette's annotation ink): two extension lines, the
    /// dimension line between them, and an arrowhead at each end pointing out to its extension
    /// line. All solid, one weight.
    pub fn strokes(&self, color: [f32; 3]) -> Vec<AnnotationLine> {
        let px = self.pixel;
        let (a, b) = self.line();
        let along = (self.to - self.from).normalize_or_zero();
        let gap = self.outward * GAP_PX * px;
        let beyond = self.outward * (OFFSET_PX + BEYOND_PX) * px;
        let (back, side) = (along * ARROW_PX * px, self.outward * ARROW_HALF_PX * px);
        let pen = |a, b| AnnotationLine {
            a,
            b,
            color,
            width: STROKE_PX,
        };
        vec![
            pen(self.from + gap, self.from + beyond),
            pen(self.to + gap, self.to + beyond),
            pen(a, b),
            pen(a, a + back + side),
            pen(a, a + back - side),
            pen(b, b - back + side),
            pen(b, b - back - side),
        ]
    }

    /// Where to draw the text, or `None` if the anchor is behind the camera.
    pub fn screen_label(&self, obs: &CameraObservation, vp: &Viewport) -> Option<DimensionLabel> {
        let (x, y) = obs.project_to_screen(self.label_anchor(), vp)?;
        let (a, b) = self.line();
        let (ax, ay) = obs.project_to_screen(a, vp)?;
        let (bx, by) = obs.project_to_screen(b, vp)?;
        let mut angle = (by - ay).atan2(bx - ax);
        if angle > std::f64::consts::FRAC_PI_2 {
            angle -= std::f64::consts::PI;
        } else if angle <= -std::f64::consts::FRAC_PI_2 {
            angle += std::f64::consts::PI;
        }
        Some(DimensionLabel {
            axis: self.axis,
            text: self.label(),
            x,
            y,
            angle,
        })
    }
}

/// World size of one logical pixel at `p`, or `None` behind a perspective camera (a parallel
/// view has no "behind").
fn pixel_at(p: DVec3, obs: &CameraObservation, vp: &Viewport) -> Option<f64> {
    let in_front = obs.is_parallel() || (p - obs.eye).dot(obs.forward) > 0.0;
    in_front.then(|| obs.pixel_size(p, vp))
}

/// Width, depth and height of `e`, each on a side that faces the viewer: width and depth along
/// the base edges nearest the camera, height up the outline corner further right on screen.
/// Extents too short to read on screen (seen end-on) are left out.
pub fn dimensions(e: &Entity, obs: &CameraObservation, vp: &Viewport) -> Vec<Dimension> {
    let Geometry::Box { size } = e.geometry;
    let h = size * 0.5;
    let local_eye = e.rotation.inverse() * (obs.eye - e.origin);
    let toward = |axis: usize| if local_eye[axis] >= 0.0 { 1.0 } else { -1.0 };
    let (sx, sy) = (toward(0), toward(1));
    // The base edges, unless looking up from below the element.
    let base = if local_eye.z < -h.z { 1.0 } else { -1.0 };
    let world = |p: DVec3| e.origin + e.rotation * p;
    let axis_dir = |i: usize| e.rotation * DVec3::AXES[i];

    let mut candidates = vec![
        (
            0,
            DVec3::new(-h.x, sy * h.y, base * h.z),
            DVec3::new(h.x, sy * h.y, base * h.z),
            axis_dir(1) * sy,
        ),
        (
            1,
            DVec3::new(sx * h.x, -h.y, base * h.z),
            DVec3::new(sx * h.x, h.y, base * h.z),
            axis_dir(0) * sx,
        ),
    ];
    // Height: the two outline corners are (sx, -sy) and (-sx, sy); each is offset away from
    // its one visible side face.
    let corners = [
        (DVec3::new(sx * h.x, -sy * h.y, 0.0), axis_dir(1) * -sy),
        (DVec3::new(-sx * h.x, sy * h.y, 0.0), axis_dir(0) * -sx),
    ];
    let screen_x = |p: DVec3| obs.project_to_screen(world(p), vp).map(|(x, _)| x);
    let right = match (screen_x(corners[0].0), screen_x(corners[1].0)) {
        (Some(a), Some(b)) if b > a => corners[1],
        (None, Some(_)) => corners[1],
        _ => corners[0],
    };
    candidates.push((
        2,
        right.0 - DVec3::Z * h.z,
        right.0 + DVec3::Z * h.z,
        right.1,
    ));

    candidates
        .into_iter()
        .filter_map(|(axis, a, b, outward)| {
            let (from, to) = (world(a), world(b));
            let pixel = pixel_at((from + to) * 0.5, obs, vp)?;
            let d = Dimension {
                axis,
                length: size[axis],
                from,
                to,
                outward,
                pixel,
            };
            let (la, lb) = d.line();
            let (ax, ay) = obs.project_to_screen(la, vp)?;
            let (bx, by) = obs.project_to_screen(lb, vp)?;
            ((bx - ax).hypot(by - ay) >= MIN_PX).then_some(d)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_like_drawings() {
        assert_eq!(format_length(4.2), "4.20 m");
        assert_eq!(format_length(12.0), "12.00 m");
        assert_eq!(format_length(0.45), "450 mm");
        assert_eq!(format_length(0.9999), "1.00 m");
        assert_eq!(format_length(0.05), "50 mm");
    }
}
