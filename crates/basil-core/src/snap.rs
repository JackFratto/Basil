//! Object snaps: the corners, edge midpoints and face centers of elements. While an element is
//! moved (or a new one placed), whenever one of its own snap points comes within [`SNAP_PX`] of
//! another element's on screen, the move is corrected so the two meet: exactly for a free move,
//! lined up along the handle's axis or plane for a constrained one. With nothing in reach, the
//! move rounds to the [`MOVE_SNAP`](crate::manipulator::MOVE_SNAP) grid instead.
//!
//! Pure functions of poses and the camera observation, so snapping is testable without a host.

use crate::camera::{CameraObservation, Viewport};
use crate::coords::Vec3;
use crate::manipulator::{Axis, Handle, MIN_SIZE, MOVE_SNAP, Manipulator, SIZE_SNAP, stretch};
use crate::scene::{EntityId, Pose};
use glam::DVec2;

/// Screen distance (logical px) within which two snap points attract.
pub const SNAP_PX: f64 = 10.0;
/// A snap may move the element at most this far on screen (px) from where the pointer put it,
/// so a constrained move never jumps.
pub const MAX_JUMP_PX: f64 = 2.0 * SNAP_PX;

/// What kind of point a snap found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SnapKind {
    Corner,
    Midpoint,
    FaceCenter,
}

impl SnapKind {
    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Corner => "Corner",
            SnapKind::Midpoint => "Midpoint",
            SnapKind::FaceCenter => "Face center",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapPoint {
    pub point: Vec3,
    pub kind: SnapKind,
}

/// The 26 snap points of a box: 8 corners, 12 edge midpoints, 6 face centers.
pub fn snap_points(pose: &Pose) -> Vec<SnapPoint> {
    points_where(pose, |_| true)
}

/// The 9 snap points on one face of a box (4 corners, 4 edge midpoints, its center): the face on
/// the `positive` (or negative) side of local `axis`.
pub fn face_points(pose: &Pose, axis: Axis, positive: bool) -> Vec<SnapPoint> {
    let side = if positive { 1.0 } else { -1.0 };
    points_where(pose, |l| l[axis.index()] == side)
}

fn points_where(pose: &Pose, keep: impl Fn(Vec3) -> bool) -> Vec<SnapPoint> {
    let h = pose.size * 0.5;
    let at = |l: Vec3| pose.origin + pose.rotation * (l * h);
    let mut out = Vec::with_capacity(26);
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0f64, 0.0, 1.0] {
                if !keep(Vec3::new(x, y, z)) {
                    continue;
                }
                let kind = match [x, y, z].iter().filter(|c| **c != 0.0).count() {
                    3 => SnapKind::Corner,
                    2 => SnapKind::Midpoint,
                    1 => SnapKind::FaceCenter,
                    _ => continue,
                };
                out.push(SnapPoint {
                    point: at(Vec3::new(x, y, z)),
                    kind,
                });
            }
        }
    }
    out
}

/// Which directions a move may take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Freedom {
    /// Along a unit direction (an axis handle).
    Line(Vec3),
    /// Within the plane with this unit normal (a plane handle, or resting on a surface).
    Plane(Vec3),
    /// Anywhere.
    Free,
}

impl Freedom {
    /// The part of `v` the move allows.
    pub fn constrain(self, v: Vec3) -> Vec3 {
        match self {
            Freedom::Line(u) => u * u.dot(v),
            Freedom::Plane(n) => v - n * n.dot(v),
            Freedom::Free => v,
        }
    }

    /// `v` rounded to the move grid in the allowed directions.
    pub fn round(self, v: Vec3) -> Vec3 {
        let r = |c: f64| (c / MOVE_SNAP).round() * MOVE_SNAP;
        match self {
            Freedom::Line(u) => u * r(u.dot(v)),
            // Exact for axis-aligned planes (the move handles); close elsewhere.
            Freedom::Plane(_) => self.constrain(Vec3::new(r(v.x), r(v.y), r(v.z))),
            Freedom::Free => Vec3::new(r(v.x), r(v.y), r(v.z)),
        }
    }
}

/// A found snap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    /// Correction to add to the moving element's position.
    pub offset: Vec3,
    /// The other element's point it snapped to.
    pub target: SnapPoint,
    /// That element.
    pub entity: EntityId,
    /// The moving element's point that meets (or lines up with) the target, before `offset`.
    pub source: SnapPoint,
}

/// The best object snap between the moving element's `sources` and the `targets` (snap points
/// of other elements): the pair closest together on screen within [`SNAP_PX`] whose correction,
/// limited to `freedom`, moves the element no more than [`MAX_JUMP_PX`]. Ties go to corners,
/// then midpoints, then face centers, then the lowest entity id, so the result is
/// deterministic.
pub fn find(
    sources: &[SnapPoint],
    targets: &[(EntityId, SnapPoint)],
    freedom: Freedom,
    obs: &CameraObservation,
    vp: &Viewport,
) -> Option<Snap> {
    let screen = |p: Vec3| obs.project_to_screen(p, vp).map(|(x, y)| DVec2::new(x, y));
    let src: Vec<(SnapPoint, DVec2)> = sources
        .iter()
        .filter_map(|s| Some((*s, screen(s.point)?)))
        .collect();
    let mut best: Option<((f64, SnapKind, SnapKind, EntityId), Snap)> = None;
    for (entity, t) in targets {
        let Some(ts) = screen(t.point) else { continue };
        for (s, ss) in &src {
            let d = (ts - *ss).length();
            if d > SNAP_PX {
                continue;
            }
            // Quantize so float noise can't reorder equally close pairs.
            let key = ((d * 64.0).round() / 64.0, t.kind, s.kind, *entity);
            if best.as_ref().is_some_and(|(k, _)| {
                (k.0, k.1, k.2, k.3)
                    .partial_cmp(&key)
                    .is_some_and(|o| o.is_le())
            }) {
                continue;
            }
            let offset = freedom.constrain(t.point - s.point);
            let Some(moved) = screen(s.point + offset) else {
                continue;
            };
            if (moved - *ss).length() > MAX_JUMP_PX {
                continue;
            }
            best = Some((
                key,
                Snap {
                    offset,
                    target: *t,
                    entity: *entity,
                    source: *s,
                },
            ));
        }
    }
    best.map(|(_, s)| s)
}

/// A scale (stretch) drag with snapping. `raw` is the unsnapped drag result. The dragged face's
/// snap points click onto a target in reach, flush along the face's axis; otherwise the
/// dimension rounds to the [`SIZE_SNAP`] grid. The opposite face never moves.
pub fn snap_stretch(
    gizmo: &Manipulator,
    handle: Handle,
    raw: Pose,
    targets: &[(EntityId, SnapPoint)],
    obs: &CameraObservation,
    vp: &Viewport,
) -> (Pose, Option<Snap>) {
    let (axis, positive) = match handle {
        Handle::Face { axis, positive } => (axis, positive),
        Handle::Axis(axis) => (axis, true),
        _ => return (raw, None),
    };
    let start = gizmo.pose;
    let (u, i) = (gizmo.face_dir(axis, positive), axis.index());
    let sources = face_points(&raw, axis, positive);
    if let Some(snap) = find(&sources, targets, Freedom::Line(u), obs, vp) {
        let size = raw.size[i] + u.dot(snap.offset);
        if size >= MIN_SIZE {
            return (stretch(start, axis, positive, size), Some(snap));
        }
    }
    let size = ((raw.size[i] / SIZE_SNAP).round() * SIZE_SNAP).max(MIN_SIZE);
    (stretch(start, axis, positive, size), None)
}

/// A gizmo move with snapping. `raw` is the unsnapped drag result
/// ([`Manipulator::drag`] with snapping off). Returns the snapped pose and the object snap used,
/// if any; without one the move rounds to the grid along the handle's directions.
pub fn snap_move(
    gizmo: &Manipulator,
    handle: Handle,
    raw: Pose,
    targets: &[(EntityId, SnapPoint)],
    obs: &CameraObservation,
    vp: &Viewport,
) -> (Pose, Option<Snap>) {
    let Some(freedom) = gizmo.freedom(handle) else {
        return (raw, None);
    };
    if let Some(snap) = find(&snap_points(&raw), targets, freedom, obs, vp) {
        let pose = Pose {
            origin: raw.origin + snap.offset,
            ..raw
        };
        return (pose, Some(snap));
    }
    let delta = freedom.round(raw.origin - gizmo.pose.origin);
    (
        Pose {
            origin: gizmo.pose.origin + delta,
            ..raw
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraCommand, CameraModel, TurntableCamera};
    use crate::manipulator::{Axis, Tool};
    use glam::DQuat;

    fn camera() -> (CameraObservation, Viewport) {
        let m = TurntableCamera::default();
        let vp = Viewport::new(1200.0, 800.0);
        let s = m
            .apply(
                &m.initial(),
                &CameraCommand::LookAt {
                    eye: Vec3::new(6.0, -9.0, 6.0),
                    target: Vec3::new(1.0, 0.0, 0.5),
                },
                &vp,
            )
            .unwrap();
        (m.observe(&s, &vp), vp)
    }

    fn cube(x: f64) -> Pose {
        Pose {
            origin: Vec3::new(x, 0.0, 0.5),
            rotation: DQuat::IDENTITY,
            size: Vec3::ONE,
        }
    }

    fn targets(p: &Pose) -> Vec<(EntityId, SnapPoint)> {
        snap_points(p)
            .into_iter()
            .map(|s| (EntityId(9), s))
            .collect()
    }

    #[test]
    fn stretching_snaps_the_dragged_face_flush() {
        let (obs, vp) = camera();
        let gizmo = Manipulator::new(Tool::Scale, cube(0.0), &obs, &vp);
        let pos = Handle::Face {
            axis: Axis::X,
            positive: true,
        };
        // The +X face dragged to 1.48 m: 2 cm short of the fixed cube's left face at 1.5.
        let raw = stretch(cube(0.0), Axis::X, true, 1.98);
        let fixed = Pose {
            origin: Vec3::new(2.0, 0.0, 0.5),
            ..cube(0.0)
        };
        let (pose, snap) = snap_stretch(&gizmo, pos, raw, &targets(&fixed), &obs, &vp);
        assert!(snap.is_some());
        assert!((pose.size.x - 2.0).abs() < 1e-12, "{:?}", pose.size);
        assert!(
            (pose.origin.x - pose.size.x / 2.0 + 0.5).abs() < 1e-12,
            "the -X face stays at -0.5"
        );
        // Out of reach: the size rounds, the -X face still fixed.
        let (pose, snap) = snap_stretch(&gizmo, pos, raw, &[], &obs, &vp);
        assert_eq!(snap, None);
        assert!((pose.size.x - 2.0).abs() < 1e-12);
        let raw = stretch(cube(0.0), Axis::X, true, 1.73);
        let (pose, _) = snap_stretch(&gizmo, pos, raw, &[], &obs, &vp);
        assert!((pose.size.x - 1.7).abs() < 1e-12);
        assert!((pose.origin.x - pose.size.x / 2.0 + 0.5).abs() < 1e-12);
        assert_eq!(face_points(&cube(0.0), Axis::X, true).len(), 9);
    }

    #[test]
    fn a_box_has_26_snap_points() {
        let pts = snap_points(&cube(0.0));
        let count = |k| pts.iter().filter(|p| p.kind == k).count();
        assert_eq!(
            (
                count(SnapKind::Corner),
                count(SnapKind::Midpoint),
                count(SnapKind::FaceCenter)
            ),
            (8, 12, 6)
        );
        assert!(pts.contains(&SnapPoint {
            point: Vec3::new(0.5, 0.5, 1.0),
            kind: SnapKind::Corner
        }));
    }

    #[test]
    fn sliding_along_an_axis_snaps_flush() {
        let (obs, vp) = camera();
        let fixed = cube(2.0);
        let gizmo = Manipulator::new(Tool::Move, cube(0.0), &obs, &vp);
        // Dragged to 0.98 m: 2 cm short of touching the fixed cube.
        let raw = cube(0.98);
        let (pose, snap) = snap_move(
            &gizmo,
            Handle::Axis(Axis::X),
            raw,
            &targets(&fixed),
            &obs,
            &vp,
        );
        let snap = snap.expect("in reach");
        assert!((pose.origin.x - 1.0).abs() < 1e-12, "{:?}", pose.origin);
        assert_eq!(snap.target.kind, SnapKind::Corner);
        assert_eq!((pose.origin.y, pose.origin.z), (0.0, 0.5));
    }

    #[test]
    fn out_of_reach_rounds_to_the_grid() {
        let (obs, vp) = camera();
        let gizmo = Manipulator::new(Tool::Move, cube(0.0), &obs, &vp);
        let (pose, snap) = snap_move(
            &gizmo,
            Handle::Axis(Axis::Y),
            Pose {
                origin: Vec3::new(0.0, 0.437, 0.5),
                ..cube(0.0)
            },
            &targets(&cube(30.0)),
            &obs,
            &vp,
        );
        assert_eq!(snap, None);
        assert!((pose.origin.y - 0.4).abs() < 1e-12);
    }

    #[test]
    fn free_moves_meet_exactly_and_lines_never_jump() {
        let (obs, vp) = camera();
        let gizmo = Manipulator::new(Tool::Move, cube(0.0), &obs, &vp);
        let fixed = cube(2.0);
        let raw = Pose {
            origin: Vec3::new(0.985, 0.01, 0.505),
            ..cube(0.0)
        };
        let (pose, snap) = snap_move(&gizmo, Handle::Center, raw, &targets(&fixed), &obs, &vp);
        let snap = snap.expect("in reach");
        // Some point of the moved box is exactly the target.
        let moved = snap_points(&pose);
        assert!(
            moved
                .iter()
                .any(|p| (p.point - snap.target.point).length() < 1e-12)
        );
        // A target right behind a corner on screen, but 20 m deeper, would drag a line move far
        // across the screen: no snap.
        let corner = snap_points(&cube(0.0))[0];
        let behind = SnapPoint {
            point: corner.point + (corner.point - obs.eye).normalize() * 20.0,
            ..corner
        };
        let (_, snap) = snap_move(
            &gizmo,
            Handle::Axis(Axis::X),
            cube(0.0),
            &[(EntityId(9), behind)],
            &obs,
            &vp,
        );
        assert_eq!(snap, None);
    }
}
