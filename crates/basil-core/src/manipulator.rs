//! The transform gizmo (manipulator): handle geometry, screen-space hit testing, and the drag
//! math that turns pointer motion into a new [`Pose`]. Pure functions of the camera
//! observation, so every behavior is testable without a browser.
//!
//! Drags are **absolute**: the target pose is computed from the pose and pointer position when
//! the drag started, never by accumulating increments, so a drag can't drift.
//!
//! One visual language for all three tools:
//!
//! - **Hue is identity.** X red, Y green, Z blue, always. A hovered or held handle gets
//!   heavier, never another color, so you can always tell which axis you have.
//! - **Hairlines.** Handles are thin, flat [`Mark`]s in full color with nothing around them, as
//!   fine as the drawing they lie on.
//! - **Depth without shading.** The far half of a rotate ring thins to a faint hairline; scale
//!   grips on faces turned away from you are hollow.
//! - **Fade, don't pop.** A handle turning to point at you fades out (and stops being
//!   grabbable) instead of vanishing at a threshold.
//! - **One thing at a time.** While dragging, only the held handle stays, with feedback
//!   ([`Manipulator::sketch_drag`]): a dashed ghost of where the element started, a guide along
//!   the constraint, and for rotations the swept wedge with its 15° stops.
//! - **Constraints come later.** Once a move is under way it can be locked to any axis or plane
//!   ([`Manipulator::lock`]), whichever handle started it, so planes need no handles of their own.

use crate::camera::{CameraObservation, Viewport};
use crate::coords::Vec3;
use crate::geom::Ray;
use crate::scene::Pose;
use crate::sketch::{Mark, MarkShape, Sketch, pixel_size, rgba};
use crate::snap::Freedom;
use glam::{DQuat, DVec2};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use ts_rs::TS;

/// What the pointer does with the selected element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    /// Nothing but selecting: no handles, and hosts show what is selected.
    #[default]
    Select,
    /// Arrows along world X/Y/Z; the center drags in the screen plane.
    Move,
    /// Rings about world X/Y/Z through the entity center.
    Rotate,
    /// A grip just outside each face, along the entity's own axes: dragging one moves that face
    /// only, stretching that one dimension while the opposite face stays put (there is no
    /// uniform scaling: a column made fatter isn't the same column).
    Scale,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Select, Tool::Move, Tool::Rotate, Tool::Scale];

    #[must_use]
    pub fn next(self) -> Tool {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Move => "Move",
            Tool::Rotate => "Rotate",
            Tool::Scale => "Scale",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn unit(self) -> Vec3 {
        match self {
            Axis::X => Vec3::X,
            Axis::Y => Vec3::Y,
            Axis::Z => Vec3::Z,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn letter(self) -> &'static str {
        ["X", "Y", "Z"][self.index()]
    }

    /// Conventional axis colors (sRGB): X red, Y green, Z blue, in drafting-ink tones.
    pub fn color(self) -> [f32; 3] {
        match self {
            Axis::X => [0.86, 0.22, 0.20],
            Axis::Y => [0.27, 0.62, 0.22],
            Axis::Z => [0.18, 0.42, 0.86],
        }
    }

    /// The other two axes, in cyclic order.
    pub fn others(self) -> (Axis, Axis) {
        match self {
            Axis::X => (Axis::Y, Axis::Z),
            Axis::Y => (Axis::Z, Axis::X),
            Axis::Z => (Axis::X, Axis::Y),
        }
    }
}

/// A part of the gizmo to drag, or what a move is locked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    /// A move arrow, or a rotate ring about this axis.
    Axis(Axis),
    /// Move only: within the plane perpendicular to this axis (`Plane(Z)` is the XY plane). It
    /// can't be grabbed: a move under way is locked to it ([`Manipulator::lock`]).
    Plane(Axis),
    /// Scale only: the face on the `positive` (or negative) side of this local axis.
    Face { axis: Axis, positive: bool },
    /// Move only: free drag in the screen plane. (Rotate and Scale have none.)
    Center,
}

/// What the pointer is doing with the gizmo, which decides how it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Idle,
    /// The pointer is over this handle: it gets heavier.
    Hover(Handle),
    /// This handle is being dragged: it is the only one drawn (for a plane, the center and the
    /// arrows along it).
    Drag(Handle),
}

impl Focus {
    fn hot(self) -> Option<Handle> {
        match self {
            Focus::Hover(h) | Focus::Drag(h) => Some(h),
            Focus::Idle => None,
        }
    }

    fn shows(self, h: Handle) -> bool {
        match (self, h) {
            (Focus::Drag(Handle::Plane(n)), Handle::Axis(a)) => a != n,
            (Focus::Drag(Handle::Plane(_)), Handle::Center) => true,
            (Focus::Drag(held), h) => held == h,
            _ => true,
        }
    }
}

/// A completed edit-tool drag: what one entity's pose was before and after. Hosts use these
/// for undo/redo (re-apply `before` with `Command::SetPose`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Edit {
    pub id: crate::scene::EntityId,
    pub before: Pose,
    pub after: Pose,
}

/// Snapping steps, used only while snapping is on.
pub const MOVE_SNAP: f64 = 0.1;
pub const ROTATE_SNAP: f64 = std::f64::consts::PI / 12.0; // 15°
pub const SIZE_SNAP: f64 = 0.1;
/// Smallest size a scale drag can produce (meters).
pub const MIN_SIZE: f64 = 0.01;
/// Gizmo arm length / ring radius on screen (logical px).
pub const GIZMO_PX: f64 = 115.0;
/// Pointer tolerance for grabbing a handle (logical px).
pub const PICK_PX: f64 = 11.0;
/// Radius of the center handle (logical px).
pub const CENTER_PX: f64 = 7.0;
/// Scale grips sit this far outside the middle of their face (logical px)...
pub const GRIP_GAP_PX: f64 = 18.0;
/// ...and are grabbed as squares this many px from center to side.
pub const GRIP_PX: f64 = 5.0;

/// Stroke widths (px): at rest, and hovered or held.
const STROKE: f64 = 1.5;
const STROKE_HOT: f64 = 2.5;
/// An arrow's head, `(length, width)` in px: at rest, and hovered or held.
const HEAD: (f64, f64) = (10.0, 7.0);
const HEAD_HOT: (f64, f64) = (13.0, 10.0);
/// The center handle's ring as drawn, and the disc it becomes when hovered (px).
const CENTER_RING_PX: f64 = 5.0;
const CENTER_HOT_PX: f64 = 6.0;
const RING_SEGMENTS: usize = 96;
/// Move arrows start this far out (fraction of the arm length).
const SHAFT_FROM: f64 = 0.17;
/// A handle along a direction fades out as |cos| to the viewer goes across this range...
const FACING_FADE: (f64, f64) = (0.93, 0.99);
/// ...and can be grabbed only while at least this visible.
const GRABBABLE: f64 = 0.25;
/// A plane seen flatter than this (sine of the angle) can't be pointed at: a move locked to it
/// goes across the view instead, as far as the plane allows.
const EDGE_ON: f64 = 0.1;
/// Toward a plane's horizon a pointer ray meets it ever farther off: rays flatter than this slope
/// count as this steep, so a move stops short of the horizon instead of flying past it.
const HORIZON: f64 = 0.05;

/// A gizmo anchored on an entity's pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manipulator {
    pub tool: Tool,
    pub pose: Pose,
    /// Arm length / ring radius in world units (constant size on screen).
    pub length: f64,
}

fn dist_to_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// Parameter `t` of the point on the line `c + t·u` (u unit) closest to `ray`.
fn line_param(c: Vec3, u: Vec3, ray: &Ray) -> Option<f64> {
    let w0 = c - ray.origin;
    let b = u.dot(ray.dir);
    let denom = 1.0 - b * b;
    (denom > 1e-6).then(|| (b * ray.dir.dot(w0) - u.dot(w0)) / denom)
}

/// Where `ray` meets the plane through `c` with normal `n`.
fn plane_hit(c: Vec3, n: Vec3, ray: &Ray) -> Option<Vec3> {
    let denom = n.dot(ray.dir);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = n.dot(c - ray.origin) / denom;
    (t >= 0.0).then(|| ray.at(t))
}

/// `pose` with its dimension along local `axis` set to `size` by moving the face on the
/// `positive` (or negative) side, the opposite face staying exactly where it was.
pub fn stretch(pose: Pose, axis: Axis, positive: bool, size: f64) -> Pose {
    let i = axis.index();
    let grow = size - pose.size[i];
    let mut size3 = pose.size;
    size3[i] = size;
    let u = (pose.rotation * axis.unit()).normalize() * if positive { 1.0 } else { -1.0 };
    Pose {
        origin: pose.origin + u * (grow * 0.5),
        size: size3,
        ..pose
    }
}

/// The eight corners of a pose's box, indexed by bits (x = 1, y = 2, z = 4 set: + side).
fn box_corners(pose: &Pose) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let s = |bit: usize| if i & bit != 0 { 0.5 } else { -0.5 };
        pose.origin + pose.rotation * (pose.size * Vec3::new(s(1), s(2), s(4)))
    })
}

/// The twelve edges of [`box_corners`].
const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

fn snap(v: f64, step: f64, on: bool) -> f64 {
    if on { (v / step).round() * step } else { v }
}

fn wrap_angle(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Any unit vector perpendicular to unit `u`.
fn perpendicular(u: Vec3) -> Vec3 {
    let helper = if u.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    u.cross(helper).normalize()
}

/// The basis a ring about `u` is parameterized in: angle 0 along the first, π/2 the second.
fn ring_basis(u: Vec3) -> (Vec3, Vec3) {
    let b1 = perpendicular(u);
    (b1, u.cross(b1))
}

impl Manipulator {
    /// A gizmo for `pose`, sized to [`GIZMO_PX`] on screen.
    pub fn new(
        tool: Tool,
        pose: Pose,
        obs: &CameraObservation,
        viewport: &Viewport,
    ) -> Manipulator {
        // In perspective, never closer than twice the near plane (a gizmo at the eye would
        // vanish); a parallel view is the same size everywhere.
        let at = if obs.is_parallel() {
            pose.origin
        } else {
            let depth = (pose.origin - obs.eye).dot(obs.forward);
            pose.origin + obs.forward * ((obs.near * 2.0) - depth).max(0.0)
        };
        let length = obs.pixel_size(at, viewport) * GIZMO_PX;
        Manipulator { tool, pose, length }
    }

    /// Outward direction of the face handle on `axis` (its local axis, for Scale).
    pub fn face_dir(&self, axis: Axis, positive: bool) -> Vec3 {
        let u = (self.pose.rotation * axis.unit()).normalize();
        if positive { u } else { -u }
    }

    /// Direction of an axis handle: world axes for Move/Rotate, local axes for Scale.
    pub fn axis_dir(&self, a: Axis) -> Vec3 {
        match self.tool {
            Tool::Scale => (self.pose.rotation * a.unit()).normalize(),
            _ => a.unit(),
        }
    }

    /// How a move handle constrains the element (`None` for rotate and scale handles).
    pub fn freedom(&self, handle: Handle) -> Option<Freedom> {
        if self.tool != Tool::Move {
            return None;
        }
        match handle {
            Handle::Axis(a) => Some(Freedom::Line(a.unit())),
            Handle::Plane(a) => Some(Freedom::Plane(a.unit())),
            Handle::Center => Some(Freedom::Free),
            Handle::Face { .. } => None,
        }
    }

    fn toward_viewer(&self, obs: &CameraObservation) -> Vec3 {
        (obs.eye - self.pose.origin).normalize_or_zero()
    }

    /// How visible a handle along `dir` is: 1 across the view, fading to 0 as it turns to point
    /// at the viewer (where dragging along it would be meaningless).
    pub fn facing_alpha(&self, dir: Vec3, obs: &CameraObservation) -> f64 {
        let f = dir.dot(self.toward_viewer(obs)).abs();
        1.0 - smoothstep(FACING_FADE.0, FACING_FADE.1, f)
    }

    /// The middle of the face on `axis` (`positive` side), and its scale grip just outside it.
    pub fn grip(
        &self,
        axis: Axis,
        positive: bool,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> (Vec3, Vec3) {
        let u = self.face_dir(axis, positive);
        let face = self.pose.origin + u * (self.pose.size[axis.index()] * 0.5);
        (face, face + u * (GRIP_GAP_PX * pixel_size(obs, vp, face)))
    }

    /// The corners of the face on `axis` (`positive` side), in order.
    fn face_corners(&self, axis: Axis, positive: bool) -> [Vec3; 4] {
        let (a, b) = axis.others();
        let half = self.pose.size * 0.5;
        let r = self.pose.rotation;
        let mid = self.pose.origin + self.face_dir(axis, positive) * half[axis.index()];
        let (ua, ub) = (
            r * a.unit() * half[a.index()],
            r * b.unit() * half[b.index()],
        );
        [mid - ua - ub, mid + ua - ub, mid + ua + ub, mid - ua + ub]
    }

    /// The point `t` meters along an axis handle from the center.
    pub fn axis_point(&self, a: Axis, t: f64) -> Vec3 {
        self.pose.origin + self.axis_dir(a) * t
    }

    /// The point at `angle` radians around a rotate ring.
    pub fn ring_point(&self, a: Axis, angle: f64) -> Vec3 {
        let (b1, b2) = ring_basis(a.unit());
        self.pose.origin + (b1 * angle.cos() + b2 * angle.sin()) * self.length
    }

    fn ring_points(&self, a: Axis) -> Vec<Vec3> {
        (0..=RING_SEGMENTS)
            .map(|i| self.ring_point(a, i as f64 * TAU / RING_SEGMENTS as f64))
            .collect()
    }

    /// 1 for a point on the near side of the gizmo's sphere, easing to 0 on the far side.
    fn nearness(&self, p: Vec3, obs: &CameraObservation) -> f64 {
        let w = (p - self.pose.origin).dot(self.toward_viewer(obs)) / self.length;
        smoothstep(-0.35, 0.05, w)
    }

    /// Where on the ring about `a` the screen point lies (radians, as [`Self::ring_point`]).
    pub fn ring_angle(
        &self,
        a: Axis,
        obs: &CameraObservation,
        vp: &Viewport,
        (x, y): (f64, f64),
    ) -> Option<f64> {
        let (u, c) = (a.unit(), self.pose.origin);
        let (b1, b2) = ring_basis(u);
        let ray = obs.screen_ray(x, y, vp);
        if ray.dir.dot(u).abs() > 0.2
            && let Some(hit) = plane_hit(c, u, &ray)
            && (hit - c).length() > 1e-9
        {
            let v = hit - c;
            return Some(v.dot(b2).atan2(v.dot(b1)));
        }
        // Grazing: the ring sample nearest on screen.
        let p = DVec2::new(x, y);
        (0..RING_SEGMENTS)
            .filter_map(|i| {
                let th = i as f64 * TAU / RING_SEGMENTS as f64;
                let (sx, sy) = obs.project_to_screen(self.ring_point(a, th), vp)?;
                Some((th, (DVec2::new(sx, sy) - p).length()))
            })
            .min_by(|l, r| l.1.total_cmp(&r.1))
            .map(|(th, _)| th)
    }

    /// The signed angle about world `a` that turns this gizmo's pose into `now` (radians, in
    /// (−π, π]; counter-clockwise looking down the axis is positive).
    pub fn rotation_delta(&self, a: Axis, now: &Pose) -> f64 {
        let (axis, angle) = (now.rotation * self.pose.rotation.inverse())
            .normalize()
            .to_axis_angle();
        wrap_angle(angle * axis.dot(a.unit()))
    }

    /// The handles as `focus` says: a hovered one heavier, a held one alone. `ink` (sRGB) draws
    /// the parts that belong to no axis.
    pub fn marks(
        &self,
        focus: Focus,
        ink: [f32; 3],
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Vec<Mark> {
        let (c, l) = (self.pose.origin, self.length);
        let hot = |h: Handle| focus.hot() == Some(h);
        let mut out = Vec::new();
        let mut mark = |shape: MarkShape, color: [f32; 4]| out.push(Mark { shape, color });
        match self.tool {
            Tool::Select => {}
            Tool::Move => {
                for a in Axis::ALL {
                    let h = Handle::Axis(a);
                    let u = a.unit();
                    let alpha = self.facing_alpha(u, obs) as f32;
                    if !focus.shows(h) || alpha <= 0.0 {
                        continue;
                    }
                    let (width, head) = if hot(h) {
                        (STROKE_HOT, HEAD_HOT)
                    } else {
                        (STROKE, HEAD)
                    };
                    let arrow = MarkShape::Arrow {
                        a: c + u * (SHAFT_FROM * l),
                        b: c + u * l,
                        width,
                        head_length: head.0,
                        head_width: head.1,
                    };
                    mark(arrow, rgba(a.color(), alpha));
                }
                if focus.shows(Handle::Center) {
                    let (radius, ring) = if hot(Handle::Center) {
                        (CENTER_HOT_PX, None)
                    } else {
                        (CENTER_RING_PX, Some(STROKE))
                    };
                    mark(MarkShape::Disc { c, radius, ring }, rgba(ink, 0.85));
                }
            }
            Tool::Rotate => {
                if !matches!(focus, Focus::Drag(_)) {
                    // The sphere the rings lie on, as a faint silhouette.
                    let sphere = MarkShape::Disc {
                        c,
                        radius: l / pixel_size(obs, vp, c),
                        ring: Some(1.0),
                    };
                    mark(sphere, rgba(ink, 0.14));
                }
                // The far halves first: near ones pass in front of them.
                for near in [false, true] {
                    for a in Axis::ALL {
                        let h = Handle::Axis(a);
                        if !focus.shows(h) {
                            continue;
                        }
                        let (near_width, far_alpha) = if hot(h) {
                            (STROKE_HOT, 0.5)
                        } else {
                            (STROKE, 0.28)
                        };
                        let points = self.ring_points(a);
                        let point = |i: usize| points[i % RING_SEGMENTS];
                        for i in 0..RING_SEGMENTS {
                            let (from, to) = (point(i), point(i + 1));
                            let k = self.nearness((from + to) * 0.5, obs);
                            if (k > 0.5) != near {
                                continue;
                            }
                            let stroke = MarkShape::Line {
                                a: from,
                                b: to,
                                width: lerp(1.0, near_width, k),
                                before: Some(point(i + RING_SEGMENTS - 1)),
                                after: Some(point(i + 2)),
                            };
                            mark(stroke, rgba(a.color(), lerp(far_alpha, 1.0, k) as f32));
                        }
                    }
                }
            }
            Tool::Scale => {
                for axis in Axis::ALL {
                    for positive in [true, false] {
                        let h = Handle::Face { axis, positive };
                        let u = self.face_dir(axis, positive);
                        let alpha = self.facing_alpha(u, obs) as f32;
                        if !focus.shows(h) || alpha <= 0.0 {
                            continue;
                        }
                        let (face, grip) = self.grip(axis, positive, obs, vp);
                        let facing_you = (obs.eye - face).dot(u) > 0.0;
                        // Grips on faces turned away: smaller, lighter and hollow.
                        let (width, half, ring, alpha) = if hot(h) {
                            (STROKE, GRIP_PX, None, alpha)
                        } else if facing_you {
                            (1.0, GRIP_PX - 1.0, None, alpha)
                        } else {
                            (1.0, GRIP_PX - 1.5, Some(1.0), alpha * 0.7)
                        };
                        let color = rgba(axis.color(), alpha);
                        // The stem ends at the square's side, so a hollow one stays empty.
                        let across = |p| obs.project_to_screen(p, vp).map(DVec2::from);
                        if let (Some(f), Some(g)) = (across(face), across(grip)) {
                            let side = half / (f - g).abs().max_element().max(1e-9);
                            if side < 1.0 {
                                let stem = MarkShape::Line {
                                    a: face,
                                    b: grip + (face - grip) * side,
                                    width,
                                    before: None,
                                    after: None,
                                };
                                mark(stem, color);
                            }
                        }
                        mark(
                            MarkShape::Square {
                                c: grip,
                                half,
                                ring,
                            },
                            color,
                        );
                    }
                }
            }
        }
        out
    }

    /// What lies under the handles: the face a hot scale grip moves, washed in its axis color.
    pub fn sketch(&self, focus: Focus, pen: &mut Sketch<'_>) {
        if let (Tool::Scale, Some(Handle::Face { axis, positive })) = (self.tool, focus.hot()) {
            let q = self.face_corners(axis, positive);
            pen.quad(q, rgba(axis.color(), 0.3));
            pen.polyline(&q, true, STROKE, rgba(axis.color(), 0.95));
        }
    }

    /// Feedback while `handle` of this gizmo (as it was when the drag started) is dragged and
    /// the element is now at `now`: a dashed ghost of where it started, a guide along the
    /// constraint, and for rotations the swept wedge with its snap stops. `ink` (sRGB) draws the
    /// parts that belong to no axis.
    pub fn sketch_drag(
        &self,
        handle: Handle,
        now: &Pose,
        from: (f64, f64),
        ink: [f32; 3],
        pen: &mut Sketch<'_>,
    ) {
        let obs = *pen.observation();
        let vp = *pen.viewport();
        let start = self.pose;
        let c = start.origin;
        let k = box_corners(&start);
        for (i, j) in BOX_EDGES {
            pen.dashed(k[i], k[j], 1.0, (5.0, 4.0), rgba(ink, 0.45));
        }
        let reach = self.length * 60.0;
        let travel = |pen: &mut Sketch<'_>| {
            if (now.origin - c).length() > 1e-9 {
                pen.dashed(c, now.origin, 1.25, (4.0, 3.0), rgba(ink, 0.7));
                pen.disc(c, 2.5, rgba(ink, 0.8));
            }
        };
        match (self.tool, handle) {
            (Tool::Move, Handle::Axis(a)) => {
                let u = a.unit();
                pen.line(c - u * reach, c + u * reach, 1.0, rgba(a.color(), 0.5));
                travel(pen);
            }
            (Tool::Move, Handle::Plane(n)) => {
                let (u, v) = n.others();
                for a in [u, v] {
                    let d = a.unit() * reach;
                    pen.line(c - d, c + d, 1.0, rgba(a.color(), 0.35));
                }
                travel(pen);
            }
            (Tool::Move, Handle::Center) => travel(pen),
            (Tool::Rotate, Handle::Axis(a)) => {
                let Some(start_angle) = self.ring_angle(a, &obs, &vp, from) else {
                    return;
                };
                let swept = self.rotation_delta(a, now);
                let col = a.color();
                // The snap stops, from where the drag started: longer every 90°.
                for i in 0..24 {
                    let p = self.ring_point(a, start_angle + i as f64 * ROTATE_SNAP);
                    let out = (p - c).normalize() * pen.pixel(p);
                    let len = if i % 6 == 0 { 9.0 } else { 5.0 };
                    pen.line(p, p + out * len, 1.25, rgba(col, 0.75));
                }
                // The wedge swept so far.
                let n = ((swept.abs() / (TAU / RING_SEGMENTS as f64)).ceil() as usize).max(1);
                let at = |i: usize| self.ring_point(a, start_angle + swept * i as f64 / n as f64);
                for i in 0..n {
                    pen.tri(c, at(i), at(i + 1), rgba(col, 0.16));
                }
                pen.dashed(c, at(0), 1.0, (4.0, 3.0), rgba(ink, 0.6));
                pen.line(c, at(n), 1.75, rgba(col, 1.0));
                pen.disc(c, 2.5, rgba(ink, 0.8));
            }
            (Tool::Scale, Handle::Face { axis, positive }) => {
                let u = self.face_dir(axis, positive);
                let face = c + u * (start.size[axis.index()] * 0.5);
                pen.line(
                    face - u * reach,
                    face + u * reach,
                    1.0,
                    rgba(axis.color(), 0.5),
                );
            }
            _ => {}
        }
    }

    /// The handle under a screen position (logical px), if any.
    pub fn hit_test(
        &self,
        obs: &CameraObservation,
        vp: &Viewport,
        x: f64,
        y: f64,
    ) -> Option<Handle> {
        let screen = |p: Vec3| obs.project_to_screen(p, vp).map(|(x, y)| DVec2::new(x, y));
        let p = DVec2::new(x, y);
        let origin = self.pose.origin;
        let c = screen(origin)?;
        // Nearest within reach wins; `penalty` px is added to handles that should lose ties.
        let mut best: Option<(Handle, f64)> = None;
        let mut consider = |h: Handle, d: f64, penalty: f64| {
            if d <= PICK_PX && best.is_none_or(|(_, b)| d + penalty < b) {
                best = Some((h, d + penalty));
            }
        };
        match self.tool {
            Tool::Select => {}
            Tool::Move => {
                if (p - c).length() <= CENTER_PX + 4.0 {
                    return Some(Handle::Center);
                }
                for a in Axis::ALL {
                    let u = a.unit();
                    if self.facing_alpha(u, obs) < GRABBABLE {
                        continue;
                    }
                    let (Some(base), Some(end)) = (
                        screen(origin + u * (SHAFT_FROM * self.length)),
                        screen(origin + u * self.length),
                    ) else {
                        continue;
                    };
                    consider(Handle::Axis(a), dist_to_segment(p, base, end), 0.0);
                }
            }
            Tool::Rotate => {
                // The near half of a ring wins over the far half of another where they cross.
                for a in Axis::ALL {
                    for w in self.ring_points(a).windows(2) {
                        let (Some(s0), Some(s1)) = (screen(w[0]), screen(w[1])) else {
                            continue;
                        };
                        let k = self.nearness((w[0] + w[1]) * 0.5, obs);
                        consider(Handle::Axis(a), dist_to_segment(p, s0, s1), (1.0 - k) * 8.0);
                    }
                }
            }
            Tool::Scale => {
                // The middle is no handle (there is no uniform scaling).
                if (p - c).length() <= 4.0 {
                    return None;
                }
                for a in Axis::ALL {
                    for positive in [true, false] {
                        let u = self.face_dir(a, positive);
                        if self.facing_alpha(u, obs) < GRABBABLE {
                            continue;
                        }
                        let (face, grip) = self.grip(a, positive, obs, vp);
                        let Some(g) = screen(grip) else { continue };
                        // Distance to the square's outline (0 inside it).
                        let d = ((p - g).abs().max_element() - GRIP_PX).max(0.0);
                        let facing_you = (obs.eye - face).dot(u) > 0.0;
                        let h = Handle::Face { axis: a, positive };
                        consider(h, d, if facing_you { 0.0 } else { 1.5 });
                    }
                }
            }
        }
        best.map(|(h, _)| h)
    }

    /// A point on `handle` that grabs it (its hit test says so), for tests, demos and scripts;
    /// `None` if it can't be grabbed from this view.
    pub fn grab_point(
        &self,
        handle: Handle,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Vec3> {
        let (c, l) = (self.pose.origin, self.length);
        let candidates: Vec<Vec3> = match (self.tool, handle) {
            (_, Handle::Center) => vec![c],
            (Tool::Rotate, Handle::Axis(a)) => {
                // Nearest the viewer first: the most natural place to take hold.
                let mut pts = self.ring_points(a);
                let toward = self.toward_viewer(obs);
                pts.sort_by(|p, q| (*q - c).dot(toward).total_cmp(&(*p - c).dot(toward)));
                pts
            }
            (_, Handle::Axis(a)) => [0.6, 0.5, 0.7, 0.4, 0.85]
                .iter()
                .map(|t| self.axis_point(a, t * l))
                .collect(),
            // Nothing to take hold of: a move is locked to it.
            (_, Handle::Plane(_)) => Vec::new(),
            (_, Handle::Face { axis, positive }) => vec![self.grip(axis, positive, obs, vp).1],
        };
        candidates.into_iter().find(|p| {
            obs.project_to_screen(*p, vp)
                .is_some_and(|(x, y)| self.hit_test(obs, vp, x, y) == Some(handle))
        })
    }

    /// Where to drag [`Self::grab_point`] to for a change of `along`: meters along an arrow,
    /// face or the screen's right (center), or radians around a ring.
    pub fn drag_point(
        &self,
        handle: Handle,
        obs: &CameraObservation,
        vp: &Viewport,
        along: f64,
    ) -> Option<Vec3> {
        let g = self.grab_point(handle, obs, vp)?;
        let c = self.pose.origin;
        Some(match (self.tool, handle) {
            (Tool::Rotate, Handle::Axis(a)) => {
                c + DQuat::from_axis_angle(a.unit(), along) * (g - c)
            }
            (_, Handle::Axis(a)) => g + self.axis_dir(a) * along,
            (_, Handle::Plane(_)) => return None,
            (_, Handle::Face { axis, positive }) => g + self.face_dir(axis, positive) * along,
            (_, Handle::Center) => g + obs.right * along,
        })
    }

    /// The pose produced by dragging `handle` from screen point `from` to `to`, starting from
    /// [`Manipulator::pose`]. For Scale, `Axis(a)` means the positive face of `a`. `snap` rounds to [`MOVE_SNAP`] / [`ROTATE_SNAP`] / [`SIZE_SNAP`].
    #[expect(
        clippy::match_same_arms,
        reason = "each no-op arm is a different unsupported tool and handle pair, kept in order"
    )]
    pub fn drag(
        &self,
        handle: Handle,
        obs: &CameraObservation,
        vp: &Viewport,
        from: (f64, f64),
        to: (f64, f64),
        snapping: bool,
    ) -> Pose {
        let start = self.pose;
        let c = start.origin;
        let ray = |p: (f64, f64)| obs.screen_ray(p.0, p.1, vp);
        match (self.tool, handle) {
            (Tool::Move, Handle::Axis(a)) => {
                let u = self.axis_dir(a);
                match (line_param(c, u, &ray(from)), line_param(c, u, &ray(to))) {
                    (Some(t0), Some(t1)) => Pose {
                        origin: c + u * snap(t1 - t0, MOVE_SNAP, snapping),
                        ..start
                    },
                    _ => start,
                }
            }
            (Tool::Move, Handle::Center) => {
                match (
                    plane_hit(c, obs.forward, &ray(from)),
                    plane_hit(c, obs.forward, &ray(to)),
                ) {
                    (Some(p0), Some(p1)) => {
                        let d = (p1 - p0).to_array().map(|v| snap(v, MOVE_SNAP, snapping));
                        Pose {
                            origin: c + Vec3::from(d),
                            ..start
                        }
                    }
                    _ => start,
                }
            }
            (Tool::Move, Handle::Plane(a)) => {
                let n = a.unit();
                match (plane_hit(c, n, &ray(from)), plane_hit(c, n, &ray(to))) {
                    (Some(p0), Some(p1)) => {
                        let d = Freedom::Plane(n).constrain(p1 - p0);
                        let d = if snapping {
                            Freedom::Plane(n).round(d)
                        } else {
                            d
                        };
                        Pose {
                            origin: c + d,
                            ..start
                        }
                    }
                    _ => start,
                }
            }
            (_, Handle::Plane(_)) => start,
            (Tool::Rotate, Handle::Axis(a)) => {
                let u = a.unit();
                let angle = snap(
                    self.rotation_angle(u, obs, vp, from, to),
                    ROTATE_SNAP,
                    snapping,
                );
                Pose {
                    rotation: (DQuat::from_axis_angle(u, angle) * start.rotation).normalize(),
                    ..start
                }
            }
            (Tool::Rotate, Handle::Center) => start,
            (Tool::Scale, Handle::Axis(axis) | Handle::Face { axis, .. }) => {
                let positive = !matches!(
                    handle,
                    Handle::Face {
                        positive: false,
                        ..
                    }
                );
                let u = self.face_dir(axis, positive);
                match (line_param(c, u, &ray(from)), line_param(c, u, &ray(to))) {
                    (Some(t0), Some(t1)) => {
                        let i = axis.index();
                        let size =
                            snap(start.size[i] + (t1 - t0), SIZE_SNAP, snapping).max(MIN_SIZE);
                        stretch(start, axis, positive, size)
                    }
                    _ => start,
                }
            }
            (Tool::Select, _) | (_, Handle::Face { .. }) => start,
            // One dimension at a time: no uniform scaling.
            (Tool::Scale, Handle::Center) => start,
        }
    }

    /// What a move locks to: along `axis`, or within the plane across it. `None` for an axis that
    /// points at you (as its arrow, which has faded out, can't be grabbed), and for other tools.
    pub fn lock(&self, axis: Axis, plane: bool, obs: &CameraObservation) -> Option<Handle> {
        if self.tool != Tool::Move {
            return None;
        }
        if plane {
            return Some(Handle::Plane(axis));
        }
        (self.facing_alpha(axis.unit(), obs) >= GRABBABLE).then_some(Handle::Axis(axis))
    }

    /// Like [`Manipulator::drag`] (without snapping) for a move locked to `lock` after it began.
    /// The element's center follows the pointer, wherever it was grabbed: the handle taken hold
    /// of may be nowhere near the axis or plane.
    pub fn drag_locked(
        &self,
        lock: Handle,
        obs: &CameraObservation,
        vp: &Viewport,
        from: (f64, f64),
        to: (f64, f64),
    ) -> Pose {
        let start = self.pose;
        let c = start.origin;
        let Some(at) = obs.project_to_screen(c, vp) else {
            return start;
        };
        let to = (at.0 + to.0 - from.0, at.1 + to.1 - from.1);
        let Handle::Plane(normal) = lock else {
            return self.drag(lock, obs, vp, at, to, false);
        };
        let n = normal.unit();
        let facing = obs.screen_ray(at.0, at.1, vp).dir.dot(n);
        let origin = if facing.abs() < EDGE_ON {
            let across = self.drag(Handle::Center, obs, vp, at, to, false).origin - c;
            c + Freedom::Plane(n).constrain(across)
        } else {
            let mut ray = obs.screen_ray(to.0, to.1, vp);
            let toward = n * facing.signum();
            let along = Freedom::Plane(n).constrain(ray.dir);
            if ray.dir.dot(toward) < HORIZON * along.length() {
                ray.dir = (along.normalize_or_zero() + toward * HORIZON).normalize();
            }
            plane_hit(c, n, &ray).map_or(c, |p| c + Freedom::Plane(n).constrain(p - c))
        };
        Pose { origin, ..start }
    }

    /// Signed rotation about `u` (through the center) implied by dragging `from` → `to`.
    fn rotation_angle(
        &self,
        u: Vec3,
        obs: &CameraObservation,
        vp: &Viewport,
        from: (f64, f64),
        to: (f64, f64),
    ) -> f64 {
        let c = self.pose.origin;
        let (r0, r1) = (
            obs.screen_ray(from.0, from.1, vp),
            obs.screen_ray(to.0, to.1, vp),
        );
        // Precise: intersect both rays with the ring's plane and measure the angle between.
        let facing = r0.dir.dot(u).abs() > 0.2 && r1.dir.dot(u).abs() > 0.2;
        if let (true, Some(p0), Some(p1)) = (facing, plane_hit(c, u, &r0), plane_hit(c, u, &r1)) {
            let (v0, v1) = (p0 - c, p1 - c);
            if v0.length() > 1e-9 && v1.length() > 1e-9 {
                return u.dot(v0.cross(v1)).atan2(v0.dot(v1));
            }
        }
        // Grazing view of the ring: use the screen-space angle around the projected center,
        // signed by how a small positive rotation appears on screen.
        let screen = |p: Vec3| obs.project_to_screen(p, vp).map(|(x, y)| DVec2::new(x, y));
        let Some(cs) = screen(c) else { return 0.0 };
        let ang = |p: DVec2| (p.y - cs.y).atan2(p.x - cs.x);
        let d = wrap_angle(ang(DVec2::from(to)) - ang(DVec2::from(from)));
        let b = perpendicular(u) * self.length;
        let sign = match (
            screen(c + b),
            screen(c + DQuat::from_axis_angle(u, 0.1) * b),
        ) {
            (Some(p), Some(q)) => wrap_angle(ang(q) - ang(p)).signum(),
            _ => 1.0,
        };
        d * sign
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraCommand, CameraModel, TurntableCamera};
    use crate::sketch::FlatTri;

    const INK: [f32; 3] = [0.1, 0.1, 0.1];

    fn camera_at(eye: Vec3) -> (CameraObservation, Viewport) {
        let m = TurntableCamera::default();
        let vp = Viewport::new(1200.0, 800.0);
        let s = m
            .apply(
                &m.initial(),
                &CameraCommand::LookAt {
                    eye,
                    target: Vec3::new(1.0, 2.0, 1.5),
                },
                &vp,
            )
            .unwrap();
        (m.observe(&s, &vp), vp)
    }

    fn camera() -> (CameraObservation, Viewport) {
        camera_at(Vec3::new(14.0, -18.0, 11.0))
    }

    fn pose() -> Pose {
        Pose {
            origin: Vec3::new(1.0, 2.0, 1.5),
            rotation: DQuat::from_rotation_z(0.3),
            size: Vec3::new(2.0, 1.0, 3.0),
        }
    }

    fn px(obs: &CameraObservation, vp: &Viewport, p: Vec3) -> (f64, f64) {
        obs.project_to_screen(p, vp).unwrap()
    }

    fn handles(tool: Tool) -> Vec<Handle> {
        match tool {
            Tool::Select => Vec::new(),
            Tool::Move => Axis::ALL
                .iter()
                .map(|&a| Handle::Axis(a))
                .chain([Handle::Center])
                .collect(),
            Tool::Rotate => Axis::ALL.iter().map(|&a| Handle::Axis(a)).collect(),
            Tool::Scale => Axis::ALL
                .iter()
                .flat_map(|&axis| [true, false].map(|positive| Handle::Face { axis, positive }))
                .collect(),
        }
    }

    fn draw(m: &Manipulator, focus: Focus) -> Vec<Mark> {
        let (obs, vp) = camera();
        m.marks(focus, INK, &obs, &vp)
    }

    /// The marks in `rgb`, at any opacity.
    fn of(marks: &[Mark], rgb: [f32; 3]) -> Vec<Mark> {
        marks
            .iter()
            .filter(|m| m.color[..3] == rgb)
            .copied()
            .collect()
    }

    /// How heavy marks are: the widths of their strokes and heads, and the sizes of the rest.
    fn weight(marks: &[Mark]) -> f64 {
        marks
            .iter()
            .map(|m| match m.shape {
                MarkShape::Line { width, .. } => width,
                MarkShape::Arrow {
                    width, head_width, ..
                } => width + head_width,
                MarkShape::Disc { radius, .. } => radius,
                MarkShape::Square { half, .. } => half,
            })
            .sum()
    }

    #[test]
    fn move_along_axis_is_exact() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        let c = m.pose.origin;
        let from = px(&obs, &vp, c + Vec3::X * (0.6 * m.length));
        let to = px(&obs, &vp, c + Vec3::X * (0.6 * m.length + 2.5));
        let p = m.drag(Handle::Axis(Axis::X), &obs, &vp, from, to, false);
        assert!(
            (p.origin - (c + Vec3::X * 2.5)).length() < 1e-6,
            "{:?}",
            p.origin
        );
        assert_eq!((p.rotation, p.size), (m.pose.rotation, m.pose.size));
        let snapped = m.drag(
            Handle::Axis(Axis::X),
            &obs,
            &vp,
            from,
            px(&obs, &vp, c + Vec3::X * (0.6 * m.length + 1.234)),
            true,
        );
        assert!((snapped.origin.x - (c.x + 1.2)).abs() < 1e-9);
    }

    #[test]
    fn move_center_stays_in_view_plane() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        let c0 = px(&obs, &vp, m.pose.origin);
        let p = m.drag(
            Handle::Center,
            &obs,
            &vp,
            c0,
            (c0.0 + 40.0, c0.1 - 25.0),
            false,
        );
        assert!((p.origin - m.pose.origin).dot(obs.forward).abs() < 1e-9);
        let moved = px(&obs, &vp, p.origin);
        assert!((moved.0 - (c0.0 + 40.0)).abs() < 1e-6 && (moved.1 - (c0.1 - 25.0)).abs() < 1e-6);
    }

    #[test]
    fn rotate_ring_drag_gives_the_swept_angle() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Rotate, pose(), &obs, &vp);
        let (c, r) = (m.pose.origin, m.length);
        let b = perpendicular(Vec3::Z) * r;
        let from = px(&obs, &vp, c + b);
        let to = px(&obs, &vp, c + DQuat::from_rotation_z(0.5) * b);
        let p = m.drag(Handle::Axis(Axis::Z), &obs, &vp, from, to, false);
        let expected = (DQuat::from_rotation_z(0.5) * m.pose.rotation).normalize();
        assert!(p.rotation.angle_between(expected) < 1e-6);
        assert_eq!(
            p.origin, m.pose.origin,
            "rotation is about the entity center"
        );
        assert!((m.rotation_delta(Axis::Z, &p) - 0.5).abs() < 1e-9);
        assert!(
            m.rotation_delta(Axis::X, &p).abs() < 1e-9,
            "no turn about X"
        );
        let snapped = m.drag(Handle::Axis(Axis::Z), &obs, &vp, from, to, true);
        // 0.5 rad ≈ 28.6° snaps to 30°.
        let want = (DQuat::from_rotation_z(ROTATE_SNAP * 2.0) * m.pose.rotation).normalize();
        assert!(snapped.rotation.angle_between(want) < 1e-6);
        // Where the pointer took hold of the ring, as a ring angle.
        let at = m.ring_angle(Axis::Z, &obs, &vp, from).unwrap();
        assert!(wrap_angle(at).abs() < 1e-6, "{at}");
    }

    #[test]
    fn scale_handles_move_one_face_only() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Scale, pose(), &obs, &vp);
        let u = m.axis_dir(Axis::X);
        let c = m.pose.origin;
        let l = m.length;
        // Center of the +X (s = 1) or -X (s = -1) face.
        let face = |p: &Pose, s: f64| p.origin + (p.rotation * Vec3::X) * (s * p.size.x * 0.5);
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-6;
        let pos = Handle::Face {
            axis: Axis::X,
            positive: true,
        };
        let neg = Handle::Face {
            axis: Axis::X,
            positive: false,
        };
        let from = px(&obs, &vp, c + u * (0.9 * l));
        let to = px(&obs, &vp, c + u * (0.9 * l + 1.5));
        let p = m.drag(pos, &obs, &vp, from, to, false);
        assert!((p.size.x - 3.5).abs() < 1e-6, "{:?}", p.size);
        assert_eq!(
            (p.size.y, p.size.z, p.rotation),
            (1.0, 3.0, m.pose.rotation)
        );
        assert!(
            close(face(&p, -1.0), face(&m.pose, -1.0)),
            "the far face stays put"
        );
        assert!(
            close(face(&p, 1.0), face(&m.pose, 1.0) + u * 1.5),
            "the dragged face follows"
        );
        // The other face, the other way.
        let from = px(&obs, &vp, c - u * (0.9 * l));
        let to = px(&obs, &vp, c - u * (0.9 * l + 0.5));
        let n = m.drag(neg, &obs, &vp, from, to, false);
        assert!((n.size.x - 2.5).abs() < 1e-6, "{:?}", n.size);
        assert!(close(face(&n, 1.0), face(&m.pose, 1.0)));
        // Dragging a face past the opposite one never inverts or zeroes the box, which stays
        // anchored on that face.
        let from = px(&obs, &vp, c + u * (0.9 * l));
        let past = m.drag(pos, &obs, &vp, from, px(&obs, &vp, c - u * l), false);
        assert_eq!(past.size.x, MIN_SIZE);
        assert!(close(face(&past, -1.0), face(&m.pose, -1.0)));
        // Snapping rounds the size, still from the anchored face.
        let to = px(&obs, &vp, c + u * (0.9 * l + 1.234));
        let snapped = m.drag(pos, &obs, &vp, from, to, true);
        assert!((snapped.size.x - 3.2).abs() < 1e-9);
        assert!(close(face(&snapped, -1.0), face(&m.pose, -1.0)));
    }

    #[test]
    fn hit_testing_finds_handles() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        let c = m.pose.origin;
        let (x, y) = px(&obs, &vp, c + Vec3::Y * (0.7 * m.length));
        assert_eq!(m.hit_test(&obs, &vp, x, y), Some(Handle::Axis(Axis::Y)));
        let (x, y) = px(&obs, &vp, c);
        assert_eq!(m.hit_test(&obs, &vp, x, y), Some(Handle::Center));
        assert_eq!(m.hit_test(&obs, &vp, x + 300.0, y + 300.0), None);
        // Scale has no center handle (one dimension at a time); its grips sit just outside
        // the middle of each face.
        let scale = Manipulator {
            tool: Tool::Scale,
            ..m
        };
        assert_eq!(scale.hit_test(&obs, &vp, x, y), None);
        for positive in [true, false] {
            let (face, grip) = scale.grip(Axis::Z, positive, &obs, &vp);
            let want = Handle::Face {
                axis: Axis::Z,
                positive,
            };
            assert!(
                (face - (c + scale.face_dir(Axis::Z, positive) * 1.5)).length() < 1e-9,
                "on the face"
            );
            let (gx, gy) = px(&obs, &vp, grip);
            assert_eq!(scale.hit_test(&obs, &vp, gx, gy), Some(want));
            assert_eq!(
                scale.hit_test(&obs, &vp, gx + GRIP_PX + 2.0, gy),
                Some(want),
                "a little outside the square still grabs it"
            );
        }
        assert_eq!(
            scale.drag(
                Handle::Center,
                &obs,
                &vp,
                (x, y),
                (x + 80.0, y + 40.0),
                false
            ),
            m.pose,
            "dragging the center never scales"
        );
        let r = Manipulator {
            tool: Tool::Rotate,
            ..m
        };
        // 45° around the Z ring: away from where the rings cross each other.
        let on_z_ring =
            DQuat::from_rotation_z(std::f64::consts::FRAC_PI_4) * perpendicular(Vec3::Z) * r.length;
        let (x, y) = px(&obs, &vp, c + on_z_ring);
        assert_eq!(r.hit_test(&obs, &vp, x, y), Some(Handle::Axis(Axis::Z)));
    }

    #[test]
    fn every_handle_can_be_grabbed_and_dragged_exactly() {
        let (obs, vp) = camera();
        for tool in Tool::ALL {
            let m = Manipulator::new(tool, pose(), &obs, &vp);
            for h in handles(tool) {
                let grab = m.grab_point(h, &obs, &vp);
                let to = m.drag_point(h, &obs, &vp, 0.4);
                let (Some(grab), Some(to)) = (grab, to) else {
                    panic!("{tool:?} {h:?} can't be grabbed");
                };
                let (from, to) = (px(&obs, &vp, grab), px(&obs, &vp, to));
                let p = m.drag(h, &obs, &vp, from, to, false);
                let moved = p.origin - m.pose.origin;
                let ok = match (tool, h) {
                    (Tool::Move, Handle::Axis(a)) => (moved - a.unit() * 0.4).length() < 1e-6,
                    (Tool::Move, Handle::Center) => (moved - obs.right * 0.4).length() < 1e-6,
                    (Tool::Rotate, Handle::Axis(a)) => (m.rotation_delta(a, &p) - 0.4).abs() < 1e-6,
                    (Tool::Scale, Handle::Face { axis, .. }) => {
                        (p.size[axis.index()] - m.pose.size[axis.index()] - 0.4).abs() < 1e-6
                    }
                    _ => false,
                };
                assert!(ok, "{tool:?} {h:?}: {p:?}");
            }
        }
    }

    #[test]
    fn handles_pointing_at_the_viewer_fade_out_and_cannot_be_grabbed() {
        // Looking (almost) straight down.
        let (obs, vp) = camera_at(Vec3::new(1.0, 2.0, 40.0));
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        assert!(m.facing_alpha(Vec3::Z, &obs) < 1e-3);
        assert!(m.facing_alpha(Vec3::X, &obs) > 0.999);
        assert_eq!(m.grab_point(Handle::Axis(Axis::Z), &obs, &vp), None);
        assert!(m.grab_point(Handle::Axis(Axis::X), &obs, &vp).is_some());
        assert!(
            of(&m.marks(Focus::Idle, INK, &obs, &vp), Axis::Z.color()).is_empty(),
            "nor is it drawn"
        );
        // Nor can a move be locked to it. The plane across it is fine.
        assert_eq!(m.lock(Axis::Z, false, &obs), None);
        assert_eq!(m.lock(Axis::X, false, &obs), Some(Handle::Axis(Axis::X)));
        assert_eq!(m.lock(Axis::Z, true, &obs), Some(Handle::Plane(Axis::Z)));
        let s = Manipulator {
            tool: Tool::Scale,
            ..m
        };
        let top = Handle::Face {
            axis: Axis::Z,
            positive: true,
        };
        assert_eq!(s.grab_point(top, &obs, &vp), None);
        // Partly turned: faded, still drawn.
        let (obs, _) = camera();
        let a = m.facing_alpha(
            (m.toward_viewer(&obs) * 0.96 + Vec3::X * 0.28).normalize(),
            &obs,
        );
        assert!(a > 0.0 && a < 1.0, "{a}");
    }

    #[test]
    fn hover_makes_a_handle_heavier_in_its_own_color() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        let (x, y, z) = (Axis::X.color(), Axis::Y.color(), Axis::Z.color());
        let idle = draw(&m, Focus::Idle);
        let hover = draw(&m, Focus::Hover(Handle::Axis(Axis::X)));
        assert!(
            weight(&of(&hover, x)) > weight(&of(&idle, x)) * 1.3,
            "the X arrow got heavier"
        );
        assert_eq!(of(&hover, y), of(&idle, y), "Y is untouched");
        assert_eq!(
            idle.len(),
            4,
            "three arrows and a center, with nothing around them"
        );
        // While dragging, only the held handle remains.
        let held = draw(&m, Focus::Drag(Handle::Axis(Axis::X)));
        assert_eq!(held, of(&hover, x));
        for tool in [Tool::Rotate, Tool::Scale] {
            let m = Manipulator { tool, ..m };
            let h = handles(tool)[0];
            let held = draw(&m, Focus::Drag(h));
            assert!(!held.is_empty(), "{tool:?}");
            assert_eq!(held, of(&held, x), "{tool:?}");
            let idle = draw(&m, Focus::Idle);
            assert!(!of(&idle, y).is_empty(), "{tool:?}");
            assert!(!of(&idle, z).is_empty(), "{tool:?}");
        }
    }

    #[test]
    fn far_halves_of_rings_are_hairlines() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Rotate, pose(), &obs, &vp);
        let ring = of(&draw(&m, Focus::Idle), Axis::X.color());
        let opacity = |m: &Mark| m.color[3];
        let (first, last) = (ring.first().unwrap(), ring.last().unwrap());
        let lo = ring.iter().map(opacity).fold(1.0, f32::min);
        let hi = ring.iter().map(opacity).fold(0.0, f32::max);
        assert!(hi > 0.99 && lo < 0.4, "near {hi}, far {lo}");
        assert!(
            opacity(first) < opacity(last),
            "far strokes are drawn first, under the near ones"
        );
    }

    #[test]
    fn dragging_shows_where_it_started_and_what_it_swept() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Rotate, pose(), &obs, &vp);
        let h = Handle::Axis(Axis::Z);
        let from = px(&obs, &vp, m.grab_point(h, &obs, &vp).unwrap());
        let to = px(&obs, &vp, m.drag_point(h, &obs, &vp, 0.5).unwrap());
        let now = m.drag(h, &obs, &vp, from, to, false);
        let mut pen = Sketch::new(&obs, &vp);
        m.sketch_drag(h, &now, from, INK, &mut pen);
        let wedge = rgba(Axis::Z.color(), 0.16);
        let tris = pen.tris;
        let swept: Vec<&FlatTri> = tris.iter().filter(|t| t.color == wedge).collect();
        assert!(swept.len() >= 8, "a wedge of {} tris", swept.len());
        // The wedge spans the swept angle about the center.
        let angle = |p: Vec3| m.ring_angle(Axis::Z, &obs, &vp, px(&obs, &vp, p)).unwrap();
        let start = m.ring_angle(Axis::Z, &obs, &vp, from).unwrap();
        let far = swept
            .iter()
            .map(|t| wrap_angle(angle(t.vertices[2]) - start))
            .fold(0.0, f64::max);
        assert!((far - 0.5).abs() < 1e-6, "{far}");
        assert!(
            tris.iter().any(|t| t.color == rgba(INK, 0.45)),
            "a dashed ghost of the start pose"
        );
        // Plain sketches draw nothing extra.
        let mut s = Sketch::new(&obs, &vp);
        s.dashed(
            m.pose.origin,
            m.pose.origin + Vec3::X * 3.0,
            1.0,
            (5.0, 4.0),
            [0.0; 4],
        );
        assert!(s.tris.len() > 4, "dashes");
    }

    #[test]
    fn planes_are_locked_to_not_grabbed() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        for a in Axis::ALL {
            assert_eq!(m.grab_point(Handle::Plane(a), &obs, &vp), None);
            let lock = m.lock(a, true, &obs);
            assert_eq!(lock, Some(Handle::Plane(a)));
            assert_eq!(m.freedom(Handle::Plane(a)), Some(Freedom::Plane(a.unit())));
            // Locked: the two arrows along the plane and the center, without the third.
            let held = draw(&m, Focus::Drag(Handle::Plane(a)));
            assert_eq!(held.len(), 3);
            assert!(of(&held, a.color()).is_empty());
        }
        let rotate = Manipulator {
            tool: Tool::Rotate,
            ..m
        };
        assert_eq!(rotate.lock(Axis::X, false, &obs), None);
        assert_eq!(rotate.lock(Axis::X, true, &obs), None);
    }

    #[test]
    fn a_locked_move_follows_the_pointer_from_any_handle() {
        let (obs, vp) = camera();
        let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
        let c = m.pose.origin;
        for (lock, by) in [
            (Handle::Plane(Axis::X), Vec3::new(0.0, 1.5, 0.75)),
            (Handle::Plane(Axis::Y), Vec3::new(-1.0, 0.0, 0.5)),
            (Handle::Plane(Axis::Z), Vec3::new(1.5, -0.75, 0.0)),
            (Handle::Axis(Axis::X), Vec3::X * 1.25),
            (Handle::Axis(Axis::Z), Vec3::Z * -0.6),
        ] {
            // The center goes exactly as far as the pointer does...
            let (at, to) = (px(&obs, &vp, c), px(&obs, &vp, c + by));
            for h in handles(Tool::Move) {
                // ...wherever the pointer took hold.
                let from = px(&obs, &vp, m.grab_point(h, &obs, &vp).unwrap());
                let to = (from.0 + to.0 - at.0, from.1 + to.1 - at.1);
                let p = m.drag_locked(lock, &obs, &vp, from, to);
                assert!(
                    (p.origin - c - by).length() < 1e-6,
                    "{h:?} locked to {lock:?}: {:?}",
                    p.origin - c
                );
                assert_eq!((p.rotation, p.size), (m.pose.rotation, m.pose.size));
            }
        }
    }

    #[test]
    fn a_locked_plane_never_runs_away() {
        let c = pose().origin;
        let across = |eye: Vec3, dx: f64, dy: f64| {
            let (obs, vp) = camera_at(eye);
            let m = Manipulator::new(Tool::Move, pose(), &obs, &vp);
            let at = px(&obs, &vp, c);
            let p = m.drag_locked(
                Handle::Plane(Axis::Z),
                &obs,
                &vp,
                at,
                (at.0 + dx, at.1 + dy),
            );
            (p.origin - c, m)
        };
        // Level with the ground plane, only sideways can be told: up and down do nothing.
        let level = c + Vec3::new(0.0, -20.0, 0.0);
        let (side, _) = across(level, 120.0, 0.0);
        assert!(
            side.x > 1.0 && side.y.abs() < 1e-6 && side.z == 0.0,
            "{side:?}"
        );
        let (up, _) = across(level, 0.0, -120.0);
        assert!(up.length() < 1e-6, "{up:?}");
        // Seen from a little above, the pointer can pass the plane's horizon: the element goes
        // ever farther toward it, then stays there, always in the plane.
        let low = c + Vec3::new(0.0, -20.0, 5.0);
        let far: Vec<f64> = (0..=20)
            .map(|i| {
                let (d, _) = across(low, 0.0, f64::from(i) * -20.0);
                assert_eq!(d.z, 0.0, "in the plane");
                d.y
            })
            .collect();
        assert!(
            far.windows(2).all(|w| w[1] >= w[0] - 1e-6),
            "never turns back: {far:?}"
        );
        assert!(far[20] > 20.0 && far[20] < 200.0, "{far:?}");
    }
}
