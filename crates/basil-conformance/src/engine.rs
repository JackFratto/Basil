//! Engine, 4D, and input conformance checks.

#![expect(
    clippy::unwrap_used,
    reason = "conformance checks run inside tests: a panic is a failed check, like assert!"
)]

use crate::camera::{any_button, setup_engine};
use crate::strategies::{Setup, check, setup, vec3};
use crate::{close, close_f, fail, tol};
use basil_core::input::Modifiers;
use basil_core::{
    CameraCommand, CameraModel, Command, Engine, EngineError, Entity, EntityId, EntityPose, Event,
    InputEvent, Lifespan, MoveFrame, Pose, Scene, Timestamp,
};
use glam::{DQuat, DVec3};
use proptest::prelude::*;
use std::collections::BTreeSet;

type R = Result<(), TestCaseError>;

fn lifespan() -> impl Strategy<Value = Lifespan> {
    (
        proptest::option::of(-1000i64..1000),
        proptest::option::of(1i64..1000),
    )
        .prop_map(|(start, len)| Lifespan {
            start: start.map(Timestamp),
            end: len.map(|l| Timestamp(start.unwrap_or(0) + l)),
        })
}

pub fn entities() -> impl Strategy<Value = Vec<Entity>> {
    proptest::collection::vec(
        (vec3(500.0), (0.1..20.0, 0.1..20.0, 0.1..20.0), lifespan()),
        0..20,
    )
    .prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(|(i, (origin, (sx, sy, sz), lifespan))| Entity {
                lifespan,
                ..Entity::boxed(
                    i as u32,
                    format!("e{i}"),
                    origin,
                    DVec3::new(sx, sy, sz),
                    [0.6; 3],
                )
            })
            .collect()
    })
}

fn ok<T>(r: Result<T, basil_core::EngineError>) -> Result<T, TestCaseError> {
    r.map_err(|e| fail(e.to_string()))
}

fn visible_ids<M: CameraModel>(e: &Engine<M>) -> BTreeSet<EntityId> {
    e.visible_entities().map(|e| e.id).collect()
}

pub fn time_001<M: CameraModel + Clone>(m: &M) {
    check((entities(), -2000i64..2000), |(ents, t)| {
        let mut e = Engine::with_model(m.clone());
        ok(e.dispatch(&Command::UpsertEntities {
            entities: ents.clone(),
        }))?;
        ok(e.dispatch(&Command::SetTime { time: Timestamp(t) }))?;
        // Independent restatement of the half-open rule.
        let expected: BTreeSet<_> = ents
            .iter()
            .filter(|x| {
                x.lifespan.start.is_none_or(|s| t >= s.0)
                    && x.lifespan.end.is_none_or(|end| t < end.0)
            })
            .map(|x| x.id)
            .collect();
        prop_assert_eq!(visible_ids(&e), expected);
        Ok(())
    });
}

pub fn time_002<M: CameraModel + Clone>(m: &M) {
    let times = proptest::collection::vec(-2000i64..2000, 1..12);
    check(
        (setup(0.0, m.limits()), entities(), times),
        |(s, ents, times)| {
            let mut e = Engine::with_model(m.clone());
            setup_engine(&mut e, &s)?;
            ok(e.dispatch(&Command::UpsertEntities {
                entities: ents.clone(),
            }))?;
            let cam0 = e.observe();
            let scene0 = e.scene().clone();
            for t in &times {
                ok(e.dispatch(&Command::SetTime {
                    time: Timestamp(*t),
                }))?;
                prop_assert_eq!(e.observe(), cam0, "camera changed by SetTime({})", t);
                prop_assert!(*e.scene() == scene0, "geometry changed by SetTime({t})");
            }
            let mut fresh = Engine::with_model(m.clone());
            ok(fresh.dispatch(&Command::UpsertEntities { entities: ents }))?;
            ok(fresh.dispatch(&Command::SetTime {
                time: Timestamp(*times.last().unwrap()),
            }))?;
            prop_assert_eq!(
                visible_ids(&e),
                visible_ids(&fresh),
                "visible set depends on time path"
            );
            Ok(())
        },
    );
}

pub fn eng_001<M: CameraModel + Clone>(m: &M) {
    check(setup(0.0, m.limits()), |s| {
        let mut e = Engine::with_model(m.clone());
        setup_engine(&mut e, &s)?;
        e.mark_drawn();
        let o = e.observe();
        let vp = e.viewport();
        let cam = |command| Command::Camera { command };
        let noops = [
            cam(CameraCommand::Orbit {
                yaw: 0.0,
                pitch: 0.0,
            }),
            cam(CameraCommand::Pan { dx: 0.0, dy: 0.0 }),
            cam(CameraCommand::Dolly { factor: 1.0 }),
            cam(CameraCommand::Translate {
                delta: DVec3::ZERO,
                frame: MoveFrame::World,
            }),
            cam(CameraCommand::Translate {
                delta: DVec3::ZERO,
                frame: MoveFrame::Camera,
            }),
            cam(CameraCommand::Translate {
                delta: DVec3::ZERO,
                frame: MoveFrame::Horizontal,
            }),
            cam(CameraCommand::SetPivot { point: o.pivot }),
            cam(CameraCommand::SetFov { fov: o.fov_y }),
            Command::SetTime { time: e.time() },
            Command::SetViewport {
                width: vp.width,
                height: vp.height,
            },
            Command::UpsertEntities { entities: vec![] },
            Command::ClearScene,
            Command::MoveEntities {
                ids: vec![],
                delta: DVec3::ZERO,
            },
            Command::RotateEntities {
                ids: vec![],
                axis: DVec3::Z,
                angle: 0.0,
                pivot: DVec3::ZERO,
            },
            Command::ScaleEntities {
                ids: vec![],
                factors: DVec3::ONE,
            },
        ];
        for c in &noops {
            let events = ok(e.dispatch(c))?;
            prop_assert!(events.is_empty(), "no-op {c:?} emitted {events:?}");
            prop_assert!(!e.needs_redraw(), "no-op {c:?} requested a redraw");
        }
        Ok(())
    });
}

pub fn inp_001<M: CameraModel + Clone>(m: &M) {
    check(
        (
            setup(0.0, m.limits()),
            0.0..2000.0,
            0.0..1500.0,
            any_button(),
            any::<bool>(),
        ),
        |(s, x, y, button, shift)| -> R {
            let mut e = Engine::with_model(m.clone());
            setup_engine(&mut e, &s)?;
            let before = e.observe();
            let mods = Modifiers {
                shift,
                ..Modifiers::default()
            };
            ok(e.handle_input(&InputEvent::PointerDown {
                x,
                y,
                button,
                modifiers: mods,
            }))?;
            let moved = ok(e.handle_input(&InputEvent::PointerMove {
                x,
                y,
                modifiers: Modifiers::default(),
            }))?;
            prop_assert!(moved.is_empty(), "zero-delta drag emitted {moved:?}");
            ok(e.handle_input(&InputEvent::PointerUp { button }))?;
            let wheel = ok(e.handle_input(&InputEvent::Wheel { x, y, delta: 0.0 }))?;
            prop_assert!(wheel.is_empty(), "zero wheel emitted {wheel:?}");
            prop_assert_eq!(e.observe(), before);
            Ok(())
        },
    );
}

pub fn inp_002<M: CameraModel + Clone>(m: &M) {
    check(
        (
            setup(0.0, m.limits()),
            (0.5..6.0f64, 0.5..6.0f64, 0.5..6.0f64),
            (-0.4..0.4f64, -0.4..0.4f64),
            (-240.0..240.0f64, -240.0..240.0f64),
            any::<bool>(),
        ),
        |(s, (sx, sy, sz), (u, v), (dx, dy), with_rotate_button)| -> R {
            // A drag that goes nowhere is no drag (INP-001).
            prop_assume!(dx.abs().max(dy.abs()) >= 1.0);
            let mut e = Engine::with_model(m.clone());
            setup_engine(&mut e, &s)?;
            // A box where the camera looks, pressed somewhere on it.
            let center = s.offset + s.target;
            ok(e.dispatch(&Command::UpsertEntities {
                entities: vec![Entity::boxed(
                    1,
                    "box",
                    center,
                    DVec3::new(sx, sy, sz),
                    [0.6; 3],
                )],
            }))?;
            let o = e.observe();
            let vp = e.viewport();
            let aim = center + (o.right * u * sx + o.up * v * sz) * 0.9;
            let Some(at) = o.project_to_screen(aim, &vp) else {
                return Ok(());
            };
            let Some(grabbed) = e.pick(at.0, at.1) else {
                return Ok(());
            };
            prop_assume!(e.pick_entity(at.0, at.1, false).is_some());
            let pivot = o.pivot;
            // Alt + the rotate button orbits (plain, it turns in place: INP-003), and so does Alt +
            // the primary button.
            let bindings = basil_core::input::InputBindings::default();
            let button = if with_rotate_button {
                bindings.orbit_button
            } else {
                bindings
                    .orbit_with_alt
                    .ok_or_else(|| fail("no Alt orbit button"))?
            };
            let down = InputEvent::PointerDown {
                x: at.0,
                y: at.1,
                button,
                modifiers: Modifiers {
                    alt: true,
                    ..Modifiers::default()
                },
            };
            // A click that doesn't drag leaves the pivot alone.
            ok(e.handle_input(&down))?;
            ok(e.handle_input(&InputEvent::PointerUp { button }))?;
            prop_assert_eq!(e.observe().pivot, pivot);
            // A drag turns about the point taken hold of, which stays where it was pressed.
            ok(e.handle_input(&down))?;
            ok(e.handle_input(&InputEvent::PointerMove {
                x: at.0 + dx,
                y: at.1 + dy,
                modifiers: Modifiers::default(),
            }))?;
            ok(e.handle_input(&InputEvent::PointerUp { button }))?;
            let after = e.observe();
            let scale = 1.0 + grabbed.length();
            prop_assert!(
                (after.pivot - grabbed).length() <= 1e-9 * scale,
                "pivot {:?}, grabbed {:?}",
                after.pivot,
                grabbed
            );
            let (x, y) = after
                .project_to_screen(grabbed, &vp)
                .ok_or_else(|| fail("the grabbed point went behind the camera"))?;
            prop_assert!(
                (x - at.0).abs() < 1e-4 && (y - at.1).abs() < 1e-4,
                "grabbed point moved on screen from {:?} to ({x}, {y})",
                at
            );
            Ok(())
        },
    );
}

pub fn inp_003<M: CameraModel + Clone>(m: &M) {
    check(
        (
            setup(0.0, m.limits()),
            (0.05..0.95f64, 0.05..0.95f64),
            (-260.0..260.0f64, -260.0..260.0f64),
        ),
        |(s, (fx, fy), (dx, dy))| -> R {
            // Looking around is a perspective thing: in a parallel view the rotate button
            // orbits (PRJ-002).
            prop_assume!(!s.parallel);
            let mut e = Engine::with_model(m.clone());
            setup_engine(&mut e, &s)?;
            let vp = e.viewport();
            let at = (fx * vp.width, fy * vp.height);
            let before = e.observe();
            let grab = before.screen_ray(at.0, at.1, &vp).dir;
            // The rotate button (the secondary one by default).
            let button = basil_core::input::InputBindings::default().orbit_button;
            ok(e.handle_input(&InputEvent::PointerDown {
                x: at.0,
                y: at.1,
                button,
                modifiers: Modifiers::default(),
            }))?;
            let to = (at.0 + dx, at.1 + dy);
            ok(e.handle_input(&InputEvent::PointerMove {
                x: to.0,
                y: to.1,
                modifiers: Modifiers::default(),
            }))?;
            let after = e.observe();
            prop_assert_eq!(after.eye, before.eye, "the camera moved");
            prop_assert!(after.right.z.abs() < 1e-12, "roll: {:?}", after.right);
            // Wherever a level-horizon view within the pitch limits can put the grabbed
            // direction under the pointer, it is there. (Some it can't: a pixel off to the side
            // never looks straight down.) The pixel's camera-space ray is (a, b, 1); its
            // height at pitch p is (sin p + b·cos p)/n, at most √(1 + b²)/n.
            let limit = m.limits().pitch_limit;
            let tan_half = (after.fov_y * 0.5).tan();
            let a = (2.0 * to.0 / vp.width - 1.0) * tan_half * vp.aspect();
            let b = (1.0 - 2.0 * to.1 / vp.height) * tan_half;
            let n = (1.0 + a * a + b * b).sqrt();
            let reachable = (n * grab.z).abs() < (1.0 + b * b).sqrt() - 1e-9;
            if reachable && after.forward.z.clamp(-1.0, 1.0).asin().abs() < limit - 1e-6 {
                let (x, y) = after
                    .project_to_screen(after.eye + grab * 10.0, &vp)
                    .ok_or_else(|| fail("the grabbed direction went behind the camera"))?;
                prop_assert!(
                    (x - to.0).abs() < 1e-5 && (y - to.1).abs() < 1e-5,
                    "grabbed direction at ({x}, {y}), pointer at {:?}",
                    to
                );
            }
            // Back to the press, the grabbed direction is back under it (drags are absolute
            // from the press: no drift). The view it gives is the same one, except where two
            // orientations put that direction under the press (extreme wide views, steep
            // pitches), where the nearest to the last is kept.
            ok(e.handle_input(&InputEvent::PointerMove {
                x: at.0,
                y: at.1,
                modifiers: Modifiers::default(),
            }))?;
            ok(e.handle_input(&InputEvent::PointerUp { button }))?;
            let back = e.observe();
            prop_assert_eq!(back.eye, before.eye);
            let within = |o: &basil_core::CameraObservation| {
                o.forward.z.clamp(-1.0, 1.0).asin().abs() < limit - 1e-6
            };
            if reachable && within(&before) && within(&after) && within(&back) {
                let (x, y) = back
                    .project_to_screen(back.eye + grab * 10.0, &vp)
                    .ok_or_else(|| fail("the grabbed direction went behind the camera"))?;
                prop_assert!(
                    (x - at.0).abs() < 1e-5 && (y - at.1).abs() < 1e-5,
                    "back at the press, the grabbed direction is at ({x}, {y}), not {:?}",
                    at
                );
            }
            Ok(())
        },
    );
}

/// PRJ-002: a parallel (axonometric) view draws equal lengths along any one direction as the
/// same screen vector wherever they are (so parallel lines stay parallel); switching to it and
/// back keeps the pivot's place and scale on screen; and the rotate drag orbits there.
pub fn prj_002<M: CameraModel + Clone>(m: &M) {
    check(
        (
            setup(0.0, m.limits()),
            (vec3(1.0), 0.5..30.0f64),
            (vec3(40.0), vec3(40.0)),
        ),
        |(s, (dir, len), (a, b))| -> R {
            prop_assume!(dir.length() > 0.1);
            let perspective = Setup {
                parallel: false,
                ..s.clone()
            };
            let mut e = Engine::with_model(m.clone());
            setup_engine(&mut e, &perspective)?;
            let vp = e.viewport();
            let o = e.observe();
            let scale = |o: &basil_core::CameraObservation| o.pixel_size(o.pivot, &vp);
            let (pivot_px, pivot_scale) = (o.project_to_screen(o.pivot, &vp), scale(&o));
            // To parallel: the pivot keeps its place and scale.
            ok(e.dispatch(&Command::Camera {
                command: CameraCommand::SetProjection { parallel: true },
            }))?;
            let p = e.observe();
            prop_assert!(p.is_parallel());
            let near = |a: Option<(f64, f64)>, b: Option<(f64, f64)>| match (a, b) {
                (Some(a), Some(b)) => (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
                _ => false,
            };
            prop_assert!(
                near(pivot_px, p.project_to_screen(p.pivot, &vp)),
                "the pivot moved on screen"
            );
            prop_assert!(
                (scale(&p) - pivot_scale).abs() <= pivot_scale * 1e-9,
                "the pivot's scale changed"
            );
            // Equal lengths along one direction draw as the same screen vector anywhere.
            let d = dir.normalize() * len;
            let screen = |q: DVec3| p.project_to_screen(p.pivot + q, &vp);
            let span = |q: DVec3| -> Option<(f64, f64)> {
                let (s0, s1) = (screen(q)?, screen(q + d)?);
                Some((s1.0 - s0.0, s1.1 - s0.1))
            };
            let (sa, sb) = (
                span(a).ok_or_else(|| fail("not projected"))?,
                span(b).ok_or_else(|| fail("not projected"))?,
            );
            let tol = 1e-6 * (1.0 + sa.0.abs() + sa.1.abs());
            prop_assert!(
                (sa.0 - sb.0).abs() < tol && (sa.1 - sb.1).abs() < tol,
                "the same length draws as {sa:?} here and {sb:?} there"
            );
            // The rotate button orbits.
            let rotate = basil_core::input::InputBindings::default().orbit_button;
            ok(e.handle_input(&InputEvent::PointerDown {
                x: vp.width * 0.5,
                y: vp.height * 0.5,
                button: rotate,
                modifiers: Modifiers::default(),
            }))?;
            prop_assert_eq!(e.drag_mode(), Some(basil_core::input::DragMode::Orbit));
            ok(e.handle_input(&InputEvent::PointerUp { button: rotate }))?;
            // And back: the pivot keeps its place and scale again.
            let (px, sc) = (p.project_to_screen(p.pivot, &vp), scale(&p));
            ok(e.dispatch(&Command::Camera {
                command: CameraCommand::SetProjection { parallel: false },
            }))?;
            let back = e.observe();
            prop_assert!(!back.is_parallel());
            prop_assert!(
                near(px, back.project_to_screen(back.pivot, &vp)),
                "switching back moved the pivot on screen"
            );
            prop_assert!(
                (scale(&back) - sc).abs() <= sc * 1e-6,
                "switching back changed the pivot's scale: {} vs {sc}",
                scale(&back)
            );
            Ok(())
        },
    );
}

// ---------------------------------------------------------------- editing (ENT)

pub fn rotation() -> impl Strategy<Value = DQuat> + Clone {
    (vec3(1.0), -std::f64::consts::TAU..std::f64::consts::TAU).prop_map(|(axis, angle)| {
        let axis = if axis.length() < 1e-3 {
            DVec3::Z
        } else {
            axis.normalize()
        };
        DQuat::from_axis_angle(axis, angle)
    })
}

/// Entities with arbitrary orientations.
pub fn posed_entities() -> impl Strategy<Value = Vec<Entity>> {
    proptest::collection::vec(
        (vec3(200.0), (0.1..20.0, 0.1..20.0, 0.1..20.0), rotation()),
        1..12,
    )
    .prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(|(i, (origin, (sx, sy, sz), rotation))| Entity {
                rotation,
                ..Entity::boxed(
                    i as u32 + 1,
                    format!("e{i}"),
                    origin,
                    DVec3::new(sx, sy, sz),
                    [0.6; 3],
                )
            })
            .collect()
    })
}

/// [`posed_entities`], the first of them a mesh.
fn posed_with_a_mesh() -> impl Strategy<Value = Vec<Entity>> {
    (posed_entities(), crate::mesh::mesh()).prop_map(|(mut entities, mesh)| {
        entities[0].geometry = basil_core::Geometry::Mesh(mesh);
        entities
    })
}

fn editing_engine<M: CameraModel + Clone>(
    m: &M,
    ents: &[Entity],
) -> Result<Engine<M>, TestCaseError> {
    let mut e = Engine::with_model(m.clone());
    ok(e.dispatch(&Command::UpsertEntities {
        entities: ents.to_vec(),
    }))?;
    Ok(e)
}

fn selected(ents: &[Entity], mask: &[bool]) -> Vec<EntityId> {
    ents.iter()
        .zip(mask.iter().cycle())
        .filter(|(_, m)| **m)
        .map(|(e, _)| e.id)
        .collect()
}

fn get(s: &Scene, id: EntityId) -> &Entity {
    s.get(id).expect("entity exists")
}

fn untouched(before: &Scene, after: &Scene, ids: &[EntityId]) -> R {
    for e in before.entities().iter().filter(|e| !ids.contains(&e.id)) {
        prop_assert_eq!(get(after, e.id), e, "unselected entity {:?} changed", e.id);
    }
    Ok(())
}

fn rejected<M: CameraModel>(e: &mut Engine<M>, c: &Command) -> R {
    let before = e.scene().clone();
    prop_assert!(e.dispatch(c).is_err(), "accepted invalid edit {c:?}");
    prop_assert!(*e.scene() == before, "rejected edit changed the scene");
    Ok(())
}

pub fn ent_001<M: CameraModel + Clone>(m: &M) {
    let mask = proptest::collection::vec(any::<bool>(), 1..12);
    check(
        (posed_with_a_mesh(), vec3(100.0), mask),
        |(ents, delta, mask)| {
            let mut e = editing_engine(m, &ents)?;
            let ids = selected(&ents, &mask);
            let before = e.scene().clone();
            let events = ok(e.dispatch(&Command::MoveEntities {
                ids: ids.clone(),
                delta,
            }))?;
            for id in &ids {
                let (a, b) = (get(&before, *id), get(e.scene(), *id));
                prop_assert_eq!(b.origin, a.origin + delta, "origin of {:?}", id);
                prop_assert_eq!((b.rotation, b.size()), (a.rotation, a.size()));
            }
            untouched(&before, e.scene(), &ids)?;
            let expected = if ids.is_empty() {
                vec![]
            } else {
                vec![Event::EntitiesMoved { ids: ids.clone() }]
            };
            prop_assert_eq!(events, expected);
            rejected(
                &mut e,
                &Command::MoveEntities {
                    ids: vec![EntityId(9999)],
                    delta,
                },
            )?;
            rejected(
                &mut e,
                &Command::MoveEntities {
                    ids,
                    delta: DVec3::new(f64::NAN, 0.0, 0.0),
                },
            )
        },
    );
}

pub fn ent_002<M: CameraModel + Clone>(m: &M) {
    let mask = proptest::collection::vec(any::<bool>(), 1..12);
    check(
        (
            posed_with_a_mesh(),
            vec3(1.0),
            -std::f64::consts::TAU..std::f64::consts::TAU,
            vec3(200.0),
            mask,
        ),
        |(ents, axis, angle, pivot, mask)| {
            prop_assume!(axis.length() > 1e-3);
            let mut e = editing_engine(m, &ents)?;
            let ids = selected(&ents, &mask);
            let before = e.scene().clone();
            ok(e.dispatch(&Command::RotateEntities {
                ids: ids.clone(),
                axis,
                angle,
                pivot,
            }))?;
            let q = DQuat::from_axis_angle(axis.normalize(), angle);
            for id in &ids {
                let (a, b) = (get(&before, *id), get(e.scene(), *id));
                let t = tol(a.origin.abs().max_element()
                    + pivot.abs().max_element()
                    + a.size().length());
                prop_assert_eq!(b.size(), a.size(), "rotation changed the size");
                close_f(
                    b.rotation.length(),
                    1.0,
                    1e-12,
                    "rotation stays a unit quaternion",
                )?;
                close_f(
                    (b.origin - pivot).length(),
                    (a.origin - pivot).length(),
                    t,
                    "distance to pivot",
                )?;
                // A rigid motion: every corner moves exactly as the rotation says.
                for (ca, cb) in a.world_corners().iter().zip(b.world_corners()) {
                    close(cb, pivot + q * (*ca - pivot), t, "rotated corner")?;
                }
            }
            untouched(&before, e.scene(), &ids)?;
            // And it is reversible.
            ok(e.dispatch(&Command::RotateEntities {
                ids: ids.clone(),
                axis,
                angle: -angle,
                pivot,
            }))?;
            for id in &ids {
                let (a, b) = (get(&before, *id), get(e.scene(), *id));
                let t = tol(a.origin.abs().max_element()
                    + pivot.abs().max_element()
                    + a.size().length());
                for (ca, cb) in a.world_corners().iter().zip(b.world_corners()) {
                    close(cb, *ca, t, "corner after rotate + inverse")?;
                }
            }
            rejected(
                &mut e,
                &Command::RotateEntities {
                    ids,
                    axis: DVec3::ZERO,
                    angle,
                    pivot,
                },
            )
        },
    );
}

pub fn ent_003<M: CameraModel + Clone>(m: &M) {
    let mask = proptest::collection::vec(any::<bool>(), 1..12);
    let factor = || 0.05..20.0;
    check(
        (posed_entities(), (factor(), factor(), factor()), mask),
        |(ents, (fx, fy, fz), mask)| {
            let mut e = editing_engine(m, &ents)?;
            let ids = selected(&ents, &mask);
            let factors = DVec3::new(fx, fy, fz);
            let before = e.scene().clone();
            ok(e.dispatch(&Command::ScaleEntities {
                ids: ids.clone(),
                factors,
            }))?;
            for id in &ids {
                let (a, b) = (get(&before, *id), get(e.scene(), *id));
                prop_assert_eq!(b.size(), a.size() * factors, "size scales along local axes");
                prop_assert_eq!(
                    (b.origin, b.rotation),
                    (a.origin, a.rotation),
                    "scaling moved or turned the entity"
                );
            }
            untouched(&before, e.scene(), &ids)?;
            for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
                rejected(
                    &mut e,
                    &Command::ScaleEntities {
                        ids: ids.clone(),
                        factors: DVec3::new(1.0, bad, 1.0),
                    },
                )?;
            }
            Ok(())
        },
    );
}

pub fn ent_004<M: CameraModel + Clone>(m: &M) {
    let pose = (vec3(500.0), (0.0..30.0, 0.0..30.0, 0.0..30.0), rotation()).prop_map(
        |(origin, (x, y, z), rotation)| Pose {
            origin,
            rotation,
            size: DVec3::new(x, y, z),
        },
    );
    check(
        (posed_entities(), pose, any::<prop::sample::Index>()),
        |(ents, pose, pick)| {
            let mut e = editing_engine(m, &ents)?;
            let id = ents[pick.index(ents.len())].id;
            let before = e.scene().clone();
            let events = ok(e.dispatch(&Command::SetPose { id, pose }))?;
            prop_assert_eq!(events, vec![Event::EntitiesMoved { ids: vec![id] }]);
            let got = get(e.scene(), id).pose();
            prop_assert_eq!((got.origin, got.size), (pose.origin, pose.size));
            prop_assert!(
                same_rotation(got.rotation, pose.rotation),
                "rotation {:?} != {:?}",
                got.rotation,
                pose.rotation
            );
            untouched(&before, e.scene(), &[id])?;
            // Setting the same pose again changes nothing.
            let again = ok(e.dispatch(&Command::SetPose { id, pose: got }))?;
            prop_assert!(again.is_empty(), "repeating SetPose emitted {again:?}");
            let bad = [
                Pose {
                    origin: DVec3::new(f64::NAN, 0.0, 0.0),
                    ..pose
                },
                Pose {
                    rotation: DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                    ..pose
                },
                Pose {
                    size: DVec3::new(-1.0, 1.0, 1.0),
                    ..pose
                },
            ];
            for p in bad {
                rejected(&mut e, &Command::SetPose { id, pose: p })?;
            }
            let err = e
                .dispatch(&Command::SetPose {
                    id: EntityId(9999),
                    pose,
                })
                .unwrap_err();
            prop_assert_eq!(err, EngineError::UnknownEntity { id: EntityId(9999) });
            Ok(())
        },
    );
}

/// Same orientation (q and -q are the same rotation). Robust where `acos` of a dot product
/// that rounds above 1 would give NaN.
fn same_rotation(a: DQuat, b: DQuat) -> bool {
    a.dot(b).abs() >= 1.0 - 1e-12
}

fn single(ent: &Entity) -> Scene {
    let mut s = Scene::new();
    s.upsert(ent.clone());
    s
}

pub fn ent_005<M: CameraModel + Clone>(_m: &M) {
    let unit = || -0.45..0.45;
    check(
        (posed_entities(), (unit(), unit(), unit()), vec3(1.0)),
        |(ents, (u, v, w), dir)| {
            prop_assume!(dir.length() > 1e-3);
            let ent = &ents[0];
            let s = single(ent);
            let dir = dir.normalize();
            // A ray aimed at any interior point of the oriented box hits it.
            let inside = ent.origin + ent.rotation * (DVec3::new(u, v, w) * ent.size());
            let ray = basil_core::Ray::new(inside - dir * 1000.0, dir);
            let hit = s.raycast_any(&ray);
            prop_assert!(
                hit.is_some_and(|(id, d)| id == ent.id && d <= 1000.0 + 1e-6),
                "missed interior point: {hit:?}"
            );
            // A ray passing farther from the center than the bounding sphere misses it.
            let side = dir.any_orthonormal_vector();
            let radius = ent.size().length() * 0.5;
            let ray = basil_core::Ray::new(ent.origin + side * (radius + 0.5) - dir * 1000.0, dir);
            prop_assert_eq!(s.raycast_any(&ray), None, "hit outside the bounding sphere");
            Ok(())
        },
    );
}

pub fn ent_006<M: CameraModel + Clone>(_m: &M) {
    check(posed_with_a_mesh(), |ents| {
        for ent in &ents {
            let b = ent.world_bounds();
            let corners = ent.world_corners();
            let t = tol(ent.origin.abs().max_element() + ent.size().length());
            for c in corners {
                prop_assert!(
                    c.cmpge(b.min - DVec3::splat(t)).all()
                        && c.cmple(b.max + DVec3::splat(t)).all(),
                    "corner {c:?} outside bounds {b:?}"
                );
            }
            // Tight: every face of the bounds touches a corner.
            for axis in 0..3 {
                let lo = corners
                    .iter()
                    .map(|c| c[axis])
                    .fold(f64::INFINITY, f64::min);
                let hi = corners
                    .iter()
                    .map(|c| c[axis])
                    .fold(f64::NEG_INFINITY, f64::max);
                close_f(lo, b.min[axis], t, "bounds min")?;
                close_f(hi, b.max[axis], t, "bounds max")?;
            }
        }
        Ok(())
    });
}

/// ENG-002: an edit that only moves, turns or resizes entities reports `EntitiesMoved` with
/// exactly the entities whose pose changed (in scene order), never `EntitiesChanged`; any other
/// entity edit reports `EntitiesChanged`. `SetPoses` sets every pose exactly, or (one pose
/// invalid, one entity unknown) changes nothing.
pub fn eng_002<M: CameraModel + Clone>(m: &M) {
    let pose = (vec3(500.0), (0.1..30.0, 0.1..30.0, 0.1..30.0), rotation()).prop_map(
        |(origin, (x, y, z), rotation)| Pose {
            origin,
            rotation,
            size: DVec3::new(x, y, z),
        },
    );
    let mask = proptest::collection::vec(any::<bool>(), 1..12);
    check(
        (posed_entities(), proptest::collection::vec(pose, 12), mask),
        |(ents, poses, mask)| {
            let mut e = editing_engine(m, &ents)?;
            let ids = selected(&ents, &mask);
            // Some poses new, some (where the mask is off in the second half) repeated as they
            // are: those aren't moves.
            let wanted: Vec<EntityPose> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| EntityPose {
                    id: *id,
                    pose: if i % 3 == 2 {
                        get(e.scene(), *id).pose()
                    } else {
                        poses[i % poses.len()]
                    },
                })
                .collect();
            let before = e.scene().clone();
            let events = ok(e.dispatch(&Command::SetPoses {
                poses: wanted.clone(),
            }))?;
            for w in &wanted {
                let got = get(e.scene(), w.id).pose();
                prop_assert_eq!((got.origin, got.size), (w.pose.origin, w.pose.size));
                prop_assert!(same_rotation(got.rotation, w.pose.rotation));
            }
            untouched(&before, e.scene(), &ids)?;
            let changed: Vec<EntityId> = before
                .entities()
                .iter()
                .filter(|b| get(e.scene(), b.id) != *b)
                .map(|b| b.id)
                .collect();
            let expected = if changed.is_empty() {
                vec![]
            } else {
                vec![Event::EntitiesMoved { ids: changed }]
            };
            prop_assert_eq!(&events, &expected);
            // Atomic: one bad pose or one unknown entity, and nothing changes.
            if let Some(first) = wanted.first() {
                let mut bad = wanted.clone();
                bad.push(EntityPose {
                    pose: Pose {
                        size: DVec3::new(-1.0, 1.0, 1.0),
                        ..first.pose
                    },
                    ..*first
                });
                rejected(&mut e, &Command::SetPoses { poses: bad })?;
                let mut unknown = wanted.clone();
                unknown.push(EntityPose {
                    id: EntityId(99_999),
                    ..*first
                });
                rejected(&mut e, &Command::SetPoses { poses: unknown })?;
            }
            // Moving, turning and resizing report moves; renaming reports a change.
            if let Some(id) = ids.first().copied() {
                let moves = [
                    Command::MoveEntities {
                        ids: vec![id],
                        delta: DVec3::X,
                    },
                    Command::RotateEntities {
                        ids: vec![id],
                        axis: DVec3::Z,
                        angle: 0.5,
                        pivot: DVec3::ZERO,
                    },
                    Command::ScaleEntities {
                        ids: vec![id],
                        factors: DVec3::splat(1.5),
                    },
                ];
                for c in moves {
                    let events = ok(e.dispatch(&c))?;
                    prop_assert_eq!(events, vec![Event::EntitiesMoved { ids: vec![id] }]);
                }
                let renamed = ok(e.dispatch(&Command::UpdateEntity {
                    id,
                    patch: basil_core::EntityPatch {
                        name: Some("renamed".into()),
                        ..basil_core::EntityPatch::default()
                    },
                }))?;
                prop_assert!(
                    matches!(renamed.as_slice(), [Event::EntitiesChanged { .. }]),
                    "a rename reports a change, not a move: {renamed:?}"
                );
            }
            Ok(())
        },
    );
}
