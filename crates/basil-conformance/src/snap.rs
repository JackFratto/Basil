//! Object snap (SNP) conformance: random boxes, cameras, move handles and drags.

use crate::fail;
use crate::strategies::check;
use basil_core::manipulator::{Axis, Handle, MOVE_SNAP, Manipulator, Tool};
use basil_core::snap::{self, Freedom, NEAR_PX, SNAP_PX, Snap, SnapPoint};
use basil_core::{
    CameraCommand, CameraModel, CameraObservation, Command, Engine, EntityId, Pose, Viewport,
};
use glam::{DQuat, DVec2, DVec3};
use proptest::prelude::*;

type R = Result<(), TestCaseError>;

fn pose() -> impl Strategy<Value = Pose> {
    (
        (-6.0..6.0f64, -6.0..6.0f64, 0.0..4.0f64),
        (0.2..3.0f64, 0.2..3.0f64, 0.2..3.0f64),
        prop_oneof![Just(0.0), -3.2..3.2f64],
    )
        .prop_map(|((x, y, z), (sx, sy, sz), yaw)| Pose {
            origin: DVec3::new(x, y, z),
            rotation: DQuat::from_rotation_z(yaw),
            size: DVec3::new(sx, sy, sz),
        })
}

fn handle() -> impl Strategy<Value = Handle> {
    let axis = prop_oneof![Just(Axis::X), Just(Axis::Y), Just(Axis::Z)];
    prop_oneof![
        axis.clone().prop_map(Handle::Axis),
        axis.prop_map(Handle::Plane),
        Just(Handle::Center),
    ]
}

/// One random move: the element as it was, where the pointer dragged it, and what snapping
/// made of that.
struct Case {
    start: Pose,
    raw: Pose,
    freedom: Freedom,
    targets: Vec<(EntityId, SnapPoint)>,
    obs: CameraObservation,
    vp: Viewport,
    pose: Pose,
    snap: Option<Snap>,
}

impl Case {
    fn screen(&self, p: DVec3) -> Option<DVec2> {
        self.obs
            .project_to_screen(p, &self.vp)
            .map(|(x, y)| DVec2::new(x, y))
    }

    /// The distance in space within which a target attracts the moving point `p`.
    fn near(&self, p: DVec3) -> f64 {
        NEAR_PX * self.obs.pixel_size(p, &self.vp)
    }

    /// Whether some (source, target) pair is in reach: on screen and in space.
    fn reachable(&self) -> bool {
        snap::snap_points(&self.raw).iter().any(|s| {
            self.targets.iter().any(|(_, t)| {
                let (Some(a), Some(b)) = (self.screen(s.point), self.screen(t.point)) else {
                    return false;
                };
                (a - b).length() <= SNAP_PX - 1e-6
                    && (t.point - s.point).length() <= self.near(s.point) - 1e-9
            })
        })
    }
}

fn cases<M: CameraModel + Clone>(m: &M, each: impl Fn(&Case) -> R) {
    let strategy = (
        pose(),
        proptest::collection::vec(pose(), 1..5),
        (-30.0..30.0f64, -30.0..30.0f64, 4.0..25.0f64),
        handle(),
        (-4.0..4.0f64, -4.0..4.0f64, -4.0..4.0f64),
    );
    check(
        strategy,
        |(start, others, (ex, ey, ez), h, (dx, dy, dz))| {
            let mut e = Engine::with_model(m.clone());
            for c in [
                Command::SetViewport {
                    width: 900.0,
                    height: 600.0,
                },
                Command::Camera {
                    command: CameraCommand::LookAt {
                        eye: DVec3::new(ex, ey, ez),
                        target: DVec3::new(0.0, 0.0, 1.0),
                    },
                },
            ] {
                e.dispatch(&c).map_err(|x| fail(x.to_string()))?;
            }
            let (obs, vp) = (e.observe(), e.viewport());
            let gizmo = Manipulator::new(Tool::Move, start, &obs, &vp);
            let freedom = gizmo
                .freedom(h)
                .ok_or_else(|| fail("move handles have a freedom"))?;
            let raw = Pose {
                origin: start.origin + freedom.constrain(DVec3::new(dx, dy, dz)),
                ..start
            };
            let targets: Vec<(EntityId, SnapPoint)> = others
                .iter()
                .enumerate()
                .flat_map(|(i, o)| {
                    snap::snap_points(o)
                        .into_iter()
                        .map(move |s| (EntityId(i as u32 + 1), s))
                })
                .collect();
            let (pose, snap) = snap::snap_move(&gizmo, h, raw, &targets, &obs, &vp);
            prop_assert_eq!(
                (pose.rotation, pose.size),
                (start.rotation, start.size),
                "moves only move"
            );
            each(&Case {
                start,
                raw,
                freedom,
                targets,
                obs,
                vp,
                pose,
                snap,
            })
        },
    );
}

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).length() <= 1e-9 * (1.0 + a.length().max(b.length()))
}

/// SNP-001: whenever another element's snap point is in reach, on screen and in space, the move
/// snaps, and otherwise it doesn't; a snap brings one of the element's own snap points onto the
/// target along every direction the handle allows (and moves in no other), and never carries the
/// element farther than that reach.
pub fn snp_001<M: CameraModel + Clone>(m: &M) {
    cases(m, |c| {
        let Some(s) = c.snap else {
            prop_assert!(!c.reachable(), "a target was in reach but nothing snapped");
            return Ok(());
        };
        prop_assert!(close(c.pose.origin, c.raw.origin + s.offset));
        prop_assert!(
            snap::snap_points(&c.raw).contains(&s.source),
            "the source is one of the moving element's snap points"
        );
        prop_assert!(
            c.targets
                .iter()
                .any(|(id, t)| *id == s.entity && *t == s.target),
            "the target is another element's snap point"
        );
        let (Some(src), Some(tgt)) = (c.screen(s.source.point), c.screen(s.target.point)) else {
            return Err(fail("snapped to a point behind the camera"));
        };
        prop_assert!(
            (src - tgt).length() <= SNAP_PX + 1e-9,
            "only points in reach on screen snap"
        );
        let reach = c.near(s.source.point) + 1e-9;
        prop_assert!(
            (s.target.point - s.source.point).length() <= reach,
            "only points close in space snap"
        );
        prop_assert!(s.offset.length() <= reach, "never jumps");
        let met = s.source.point + s.offset;
        let gap = c.freedom.constrain(s.target.point - met);
        prop_assert!(
            close(gap + met, met),
            "meets the target along every free direction (gap {gap:?})"
        );
        prop_assert!(
            close(c.freedom.constrain(s.offset), s.offset),
            "moves only along free directions"
        );
        Ok(())
    });
}

/// SNP-002: with nothing in reach, a move rounds to the 0.1 m grid along the handle's
/// directions, by less than a grid step, and moves nowhere else.
pub fn snp_002<M: CameraModel + Clone>(m: &M) {
    cases(m, |c| {
        if c.snap.is_some() {
            return Ok(());
        }
        let d = c.pose.origin - c.start.origin;
        let on_grid = |v: f64| ((v / MOVE_SNAP) - (v / MOVE_SNAP).round()).abs() < 1e-6;
        match c.freedom {
            Freedom::Line(u) => {
                prop_assert!(on_grid(u.dot(d)), "{d:?}");
                prop_assert!((d - u * u.dot(d)).length() < 1e-9, "off the axis: {d:?}");
            }
            Freedom::Plane(n) => {
                prop_assert!(n.dot(d).abs() < 1e-9, "off the plane: {d:?}");
                prop_assert!(on_grid(d.x) && on_grid(d.y) && on_grid(d.z), "{d:?}");
            }
            Freedom::Free => prop_assert!(on_grid(d.x) && on_grid(d.y) && on_grid(d.z), "{d:?}"),
        }
        let asked = c.raw.origin - c.start.origin;
        for i in 0..3 {
            prop_assert!(
                (d[i] - asked[i]).abs() <= MOVE_SNAP * 0.5 + 1e-9,
                "rounded by more than half a step: {d:?} for {asked:?}"
            );
        }
        Ok(())
    });
}

/// SCL-001: scaling moves one face. Dragging a face handle changes only that dimension (never
/// below 1 cm); the opposite face, the rotation and the other two dimensions stay exactly as
/// they were. With snapping, the face lands flush with the plane of a target in reach, or the
/// dimension is a whole number of 0.1 m steps.
pub fn scl_001<M: CameraModel + Clone>(m: &M) {
    let axis = prop_oneof![Just(Axis::X), Just(Axis::Y), Just(Axis::Z)];
    let strategy = (
        pose(),
        proptest::collection::vec(pose(), 0..4),
        (-30.0..30.0f64, -30.0..30.0f64, 4.0..25.0f64),
        (axis, any::<bool>()),
        -3.0..5.0f64,
    );
    check(
        strategy,
        |(start, others, (ex, ey, ez), (axis, positive), k)| {
            let mut e = Engine::with_model(m.clone());
            for c in [
                Command::SetViewport {
                    width: 900.0,
                    height: 600.0,
                },
                Command::Camera {
                    command: CameraCommand::LookAt {
                        eye: DVec3::new(ex, ey, ez),
                        target: DVec3::new(0.0, 0.0, 1.0),
                    },
                },
            ] {
                e.dispatch(&c).map_err(|x| fail(x.to_string()))?;
            }
            let (obs, vp) = (e.observe(), e.viewport());
            let gizmo = Manipulator::new(Tool::Scale, start, &obs, &vp);
            let handle = Handle::Face { axis, positive };
            let u = gizmo.face_dir(axis, positive);
            let i = axis.index();
            let screen = |p: DVec3| obs.project_to_screen(p, &vp);
            let c = start.origin;
            let (Some(from), Some(to)) = (
                screen(c + u * (0.7 * gizmo.length)),
                screen(c + u * (0.7 * gizmo.length + k)),
            ) else {
                return Ok(());
            };
            let far_face = |p: &Pose| {
                p.origin
                    - (p.rotation * axis.unit()).normalize()
                        * (if positive { 1.0 } else { -1.0 } * p.size[i] * 0.5)
            };
            let one_face = |p: &Pose, what: &str| -> R {
                let (a, b) = (far_face(p), far_face(&start));
                prop_assert!(
                    (a - b).length() <= 1e-9 * (1.0 + b.length()),
                    "{what}: the opposite face moved from {b:?} to {a:?}"
                );
                prop_assert_eq!(p.rotation, start.rotation);
                for j in (0..3).filter(|j| *j != i) {
                    prop_assert_eq!(
                        p.size[j],
                        start.size[j],
                        "{}: another dimension changed",
                        what
                    );
                }
                prop_assert!(p.size[i] >= basil_core::manipulator::MIN_SIZE);
                Ok(())
            };
            let raw = gizmo.drag(handle, &obs, &vp, from, to, false);
            one_face(&raw, "free drag")?;
            let targets: Vec<(EntityId, SnapPoint)> = others
                .iter()
                .enumerate()
                .flat_map(|(n, o)| {
                    snap::snap_points(o)
                        .into_iter()
                        .map(move |s| (EntityId(n as u32 + 1), s))
                })
                .collect();
            let (snapped, found) = snap::snap_stretch(&gizmo, handle, raw, &targets, &obs, &vp);
            one_face(&snapped, "snapped drag")?;
            match found {
                Some(s) => {
                    let face = snapped.origin + u * (snapped.size[i] * 0.5);
                    let gap = u.dot(s.target.point - face);
                    prop_assert!(
                        gap.abs() <= 1e-9 * (1.0 + face.length()),
                        "the face isn't flush with the target: {gap}"
                    );
                }
                None => {
                    let steps = snapped.size[i] / basil_core::manipulator::SIZE_SNAP;
                    prop_assert!(
                        (steps - steps.round()).abs() < 1e-6
                            || snapped.size[i] == basil_core::manipulator::MIN_SIZE,
                        "size {} is not on the 0.1 m grid",
                        snapped.size[i]
                    );
                }
            }
            Ok(())
        },
    );
}
