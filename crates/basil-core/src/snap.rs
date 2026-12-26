//! Object snaps: the corners, edge midpoints and face centers of elements. While an element is
//! moved (or a new one placed) with snapping on, whenever one of its own snap points comes near
//! another element's, the move is corrected so the two meet: exactly for a free move, lined up
//! along the handle's axis or plane for a constrained one. Near means near in the model
//! ([`NEAR_PX`]), not only on screen ([`SNAP_PX`]): a point far behind the element may look close
//! to it, but nobody is aiming at it. With nothing in reach, the move rounds to the
//! [`MOVE_SNAP`](crate::manipulator::MOVE_SNAP) grid instead.
//!
//! Pure functions of poses and the camera observation, so snapping is testable without a host.

use crate::camera::{CameraObservation, Viewport};
use crate::coords::Vec3;
use crate::manipulator::{Axis, Handle, MIN_SIZE, MOVE_SNAP, Manipulator, SIZE_SNAP, stretch};
use crate::scene::{EntityId, Pose};
use glam::DVec2;
use std::collections::HashMap;

/// Screen distance (logical px) within which two snap points attract.
pub const SNAP_PX: f64 = 6.0;
/// They must also be this close in space: a length that would look this many pixels long at the
/// moving point. So a snap never carries an element farther than this either.
pub const NEAR_PX: f64 = 2.0 * SNAP_PX;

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

/// How good a pair is, best first: how close on screen, then corners before midpoints before face
/// centers (the target's kind, then the source's), then the lowest entity id.
type Rank = (f64, SnapKind, SnapKind, EntityId);

/// One of the moving element's snap points, seen by the camera.
struct Source {
    snap: SnapPoint,
    screen: DVec2,
    /// How far from it (meters) a target may be: [`NEAR_PX`] at its distance.
    near: f64,
}

impl Source {
    /// `None` behind the camera.
    fn new(snap: SnapPoint, obs: &CameraObservation, vp: &Viewport) -> Option<Self> {
        Some(Source {
            snap,
            screen: obs.project_to_screen(snap.point, vp)?.into(),
            near: NEAR_PX * obs.pixel_size(snap.point, vp),
        })
    }

    /// Its rank with the target `t` of `entity`, seen at `at`, if that is in reach.
    fn reaches(&self, entity: EntityId, t: &SnapPoint, at: DVec2) -> Option<Rank> {
        let d = (at - self.screen).length();
        let near = d <= SNAP_PX && (t.point - self.snap.point).length() <= self.near;
        near.then(|| rank(d, t, &self.snap, entity))
    }

    fn snap(&self, entity: EntityId, t: &SnapPoint, freedom: Freedom) -> Snap {
        Snap {
            offset: freedom.constrain(t.point - self.snap.point),
            target: *t,
            entity,
            source: self.snap,
        }
    }
}

/// Quantized, so float noise can't reorder equally close pairs.
fn rank(px: f64, target: &SnapPoint, source: &SnapPoint, entity: EntityId) -> Rank {
    ((px * 64.0).round() / 64.0, target.kind, source.kind, entity)
}

/// The best object snap between the moving element's `sources` and the `targets` (snap points
/// of other elements): of the pairs within [`SNAP_PX`] on screen and [`NEAR_PX`] in space, the
/// closest on screen, its correction limited to `freedom`. Ties go to corners, then midpoints,
/// then face centers, then the lowest entity id, so the result is deterministic.
pub fn find(
    sources: &[SnapPoint],
    targets: &[(EntityId, SnapPoint)],
    freedom: Freedom,
    obs: &CameraObservation,
    vp: &Viewport,
) -> Option<Snap> {
    let sources: Vec<Source> = sources
        .iter()
        .filter_map(|s| Source::new(*s, obs, vp))
        .collect();
    let mut best: Option<(Rank, Snap)> = None;
    for (entity, t) in targets {
        let Some(at) = obs.project_to_screen(t.point, vp) else {
            continue;
        };
        for s in &sources {
            let Some(rank) = s.reaches(*entity, t, at.into()) else {
                continue;
            };
            if best.as_ref().is_none_or(|(b, _)| rank < *b) {
                best = Some((rank, s.snap(*entity, t, freedom)));
            }
        }
    }
    best.map(|(_, s)| s)
}

/// The snap point a pointer means when it is over `point` on a surface whose `normal` faces the
/// viewer: the closest one on screen within [`SNAP_PX`], however far in front of the surface it
/// is (just off an element's corner, the pointer is over whatever lies beyond), but none hidden
/// behind the surface.
pub fn find_at_pointer(
    point: Vec3,
    normal: Vec3,
    targets: &[(EntityId, SnapPoint)],
    obs: &CameraObservation,
    vp: &Viewport,
) -> Option<Snap> {
    let pointer = SnapPoint {
        point,
        kind: SnapKind::Corner,
    };
    let source = Source::new(pointer, obs, vp)?;
    let mut best: Option<(Rank, Snap)> = None;
    for (entity, t) in targets {
        let Some(at) = obs.project_to_screen(t.point, vp) else {
            continue;
        };
        let px = (DVec2::from(at) - source.screen).length();
        if px > SNAP_PX || normal.dot(t.point - point) < -source.near {
            continue;
        }
        let rank = rank(px, t, &pointer, *entity);
        if best.as_ref().is_none_or(|(b, _)| rank < *b) {
            best = Some((rank, source.snap(*entity, t, Freedom::Free)));
        }
    }
    best.map(|(_, s)| s)
}

/// Where a snap search looks: a list of targets, searched whole ([`find`]), or a [`SnapIndex`]
/// built from one. Both give the same answer.
pub trait SnapTargets {
    fn find(
        &self,
        sources: &[SnapPoint],
        freedom: Freedom,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Snap>;
}

impl SnapTargets for [(EntityId, SnapPoint)] {
    fn find(
        &self,
        sources: &[SnapPoint],
        freedom: Freedom,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Snap> {
        find(sources, self, freedom, obs, vp)
    }
}

impl<const N: usize> SnapTargets for [(EntityId, SnapPoint); N] {
    fn find(
        &self,
        sources: &[SnapPoint],
        freedom: Freedom,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Snap> {
        find(sources, self, freedom, obs, vp)
    }
}

impl SnapTargets for Vec<(EntityId, SnapPoint)> {
    fn find(
        &self,
        sources: &[SnapPoint],
        freedom: Freedom,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Snap> {
        find(sources, self, freedom, obs, vp)
    }
}

/// Snap targets projected to the screen once and bucketed into a grid of [`SNAP_PX`] cells.
/// While the camera holds still (as through a drag), a search then looks only at the targets in
/// the cells around each of its sources, instead of projecting and measuring every target: a
/// pointer move costs its own few points, not the model's thousands. Same answer as [`find`],
/// ties included.
#[derive(Clone, Debug)]
pub struct SnapIndex {
    targets: Vec<(EntityId, SnapPoint)>,
    /// Each target's screen point (`None` behind the camera).
    screen: Vec<Option<DVec2>>,
    /// Target indices by grid cell, ascending.
    cells: HashMap<(i64, i64), Vec<usize>>,
    /// The camera and viewport it was projected for.
    obs: CameraObservation,
    vp: Viewport,
}

fn cell(p: DVec2) -> (i64, i64) {
    (
        (p.x / SNAP_PX).floor() as i64,
        (p.y / SNAP_PX).floor() as i64,
    )
}

impl SnapIndex {
    pub fn new(
        targets: Vec<(EntityId, SnapPoint)>,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Self {
        let screen: Vec<Option<DVec2>> = targets
            .iter()
            .map(|(_, t)| {
                obs.project_to_screen(t.point, vp)
                    .map(|(x, y)| DVec2::new(x, y))
            })
            .collect();
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in screen.iter().enumerate() {
            if let Some(p) = p {
                cells.entry(cell(*p)).or_default().push(i);
            }
        }
        SnapIndex {
            targets,
            screen,
            cells,
            obs: *obs,
            vp: *vp,
        }
    }

    /// Whether it was projected for this camera and viewport (if not, build it again).
    pub fn fits(&self, obs: &CameraObservation, vp: &Viewport) -> bool {
        self.obs == *obs && self.vp == *vp
    }

    pub fn targets(&self) -> &[(EntityId, SnapPoint)] {
        &self.targets
    }
}

impl SnapTargets for SnapIndex {
    fn find(
        &self,
        sources: &[SnapPoint],
        freedom: Freedom,
        obs: &CameraObservation,
        vp: &Viewport,
    ) -> Option<Snap> {
        if !self.fits(obs, vp) {
            return find(sources, &self.targets, freedom, obs, vp);
        }
        // [`find`] keeps the first of equally good pairs, scanning targets then sources: the
        // smallest (rank, target, source). The same order here.
        let mut best: Option<((Rank, usize, usize), Snap)> = None;
        for (si, s) in sources.iter().enumerate() {
            let Some(s) = Source::new(*s, obs, vp) else {
                continue;
            };
            let (cx, cy) = cell(s.screen);
            let cells = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
            for &ti in cells.filter_map(|c| self.cells.get(&c)).flatten() {
                let (entity, t) = &self.targets[ti];
                let Some(rank) = self.screen[ti].and_then(|at| s.reaches(*entity, t, at)) else {
                    continue;
                };
                let key = (rank, ti, si);
                if best.as_ref().is_none_or(|(b, _)| key < *b) {
                    best = Some((key, s.snap(*entity, t, freedom)));
                }
            }
        }
        best.map(|(_, s)| s)
    }
}

/// A scale (stretch) drag with snapping. `raw` is the unsnapped drag result. The dragged face's
/// snap points click onto a target in reach, flush along the face's axis; otherwise the
/// dimension rounds to the [`SIZE_SNAP`] grid. The opposite face never moves.
pub fn snap_stretch(
    gizmo: &Manipulator,
    handle: Handle,
    raw: Pose,
    targets: &(impl SnapTargets + ?Sized),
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
    if let Some(snap) = targets.find(&sources, Freedom::Line(u), obs, vp) {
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
    targets: &(impl SnapTargets + ?Sized),
    obs: &CameraObservation,
    vp: &Viewport,
) -> (Pose, Option<Snap>) {
    let Some(freedom) = gizmo.freedom(handle) else {
        return (raw, None);
    };
    if let Some(snap) = targets.find(&snap_points(&raw), freedom, obs, vp) {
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
    fn the_index_finds_what_the_full_search_finds() {
        // Many random scenes, cameras and moving boxes (a fixed-seed generator: the same cases
        // every run), packed close so near-ties and exact ties are common.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut rand = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let m = TurntableCamera::default();
        let vp = Viewport::new(1200.0, 800.0);
        let mut found = 0;
        for case in 0..400 {
            let eye = Vec3::new(
                rand() * 30.0 - 15.0,
                rand() * 30.0 - 15.0,
                rand() * 12.0 + 1.0,
            );
            let s = m
                .apply(
                    &m.initial(),
                    &CameraCommand::LookAt {
                        eye,
                        target: Vec3::new(0.0, 0.0, 1.0),
                    },
                    &vp,
                )
                .unwrap();
            let obs = m.observe(&s, &vp);
            let mut targets = Vec::new();
            for id in 0..20u32 {
                let pose = Pose {
                    origin: Vec3::new(
                        (rand() * 8.0).round() / 2.0 - 2.0,
                        (rand() * 8.0).round() / 2.0 - 2.0,
                        (rand() * 4.0).round() / 2.0,
                    ),
                    rotation: DQuat::from_rotation_z((rand() * 4.0).round() * 0.4),
                    size: Vec3::splat(0.5 + (rand() * 3.0).round() / 2.0),
                };
                targets.extend(snap_points(&pose).into_iter().map(|p| (EntityId(id), p)));
            }
            let index = SnapIndex::new(targets.clone(), &obs, &vp);
            let moving = cube(rand() * 4.0 - 2.0);
            let sources = snap_points(&moving);
            for freedom in [
                Freedom::Free,
                Freedom::Line(Vec3::X),
                Freedom::Plane(Vec3::Z),
            ] {
                let full = find(&sources, &targets, freedom, &obs, &vp);
                let fast = index.find(&sources, freedom, &obs, &vp);
                assert_eq!(fast, full, "case {case}, {freedom:?}");
                found += usize::from(full.is_some());
            }
        }
        assert!(found > 200, "only {found} searches found a snap");
    }

    #[test]
    fn points_that_only_line_up_on_screen_do_not_snap() {
        let (obs, vp) = camera();
        let moving = snap_points(&cube(0.0));
        let corner = moving
            .iter()
            .find(|p| p.kind == SnapKind::Corner)
            .unwrap()
            .point;
        let px = obs.pixel_size(corner, &vp);
        let away = (corner - obs.eye).normalize();
        let at = |point| {
            [(
                EntityId(9),
                SnapPoint {
                    point,
                    kind: SnapKind::Corner,
                },
            )]
        };
        let found = |t: Vec3, f| find(&moving, &at(t), f, &obs, &vp);
        // Right behind the corner on screen, but metres deeper into the model.
        for f in [
            Freedom::Free,
            Freedom::Line(Vec3::Y),
            Freedom::Plane(Vec3::Z),
        ] {
            assert_eq!(found(corner + away * 3.0, f), None);
            assert!(found(corner + away * (8.0 * px), f).is_some(), "{f:?}");
        }
        // Beside it on screen: a few pixels away is in reach, a little more isn't.
        assert!(found(corner + obs.right * (5.0 * px), Freedom::Free).is_some());
        assert_eq!(found(corner + obs.right * (-7.0 * px), Freedom::Free), None);
    }

    #[test]
    fn the_pointer_finds_corners_it_can_see() {
        let (obs, vp) = camera();
        let targets = targets(&cube(0.0));
        let near_top = Vec3::new(0.5, -0.5, 1.0);
        let (x, y) = obs.project_to_screen(near_top, &vp).unwrap();
        // Just off the corner, the pointer is over the ground well behind the cube.
        let ray = obs.screen_ray(x, y - 3.0, &vp);
        let ground = ray.at(ray.intersect_plane_z(0.0).unwrap());
        assert!((ground - near_top).length() > 1.0);
        let s = find_at_pointer(ground, Vec3::Z, &targets, &obs, &vp).unwrap();
        assert_eq!(s.target.point, near_top);
        assert!((ground + s.offset - near_top).length() < 1e-9);
        // Through the top of a slab in front of it, the same corner is hidden.
        let slab = ray.at(ray.intersect_plane_z(2.0).unwrap());
        assert_eq!(find_at_pointer(slab, Vec3::Z, &targets, &obs, &vp), None);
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
