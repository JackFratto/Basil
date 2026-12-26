//! SEL invariants: selecting with a box and with Shift (registered in `basil-conformance`).
//!
//! Every check goes through [`Session::input`], as a host's pointer events would.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "test helpers: a panic is a failed test")]

use basil_core::{
    CameraCommand, CameraObservation, Command, Entity, EntityId, InputEvent, Lifespan, Modifiers,
    PointerButton, Timestamp, Tool, Viewport,
};
use basil_render::ViewMode;
use basil_session::{Action, SelectMode, Session, select};
use glam::{DQuat, DVec3};
use proptest::prelude::*;

const W: f64 = 900.0;
const H: f64 = 600.0;

/// A box: center, size, yaw, whether it exists at t = 0, whether it is hidden.
type Spec = ((f64, f64, f64), (f64, f64, f64), f64, bool, bool);

fn specs() -> impl Strategy<Value = Vec<Spec>> {
    proptest::collection::vec(
        (
            (-10.0..10.0f64, -10.0..10.0f64, 0.0..8.0f64),
            (0.3..5.0f64, 0.3..5.0f64, 0.3..5.0f64),
            -3.2..3.2f64,
            prop::bool::weighted(0.8),
            prop::bool::weighted(0.15),
        ),
        1..7,
    )
}

/// A camera: direction from the scene (azimuth, elevation), distance, and projection.
fn cameras() -> impl Strategy<Value = (f64, f64, f64, bool)> {
    (-3.2..3.2f64, 0.15..1.3f64, 18.0..60.0f64, any::<bool>())
}

/// Two corners of a box dragged out, as fractions of the view.
fn boxes() -> impl Strategy<Value = ((f64, f64), (f64, f64))> {
    ((0.0..1.0f64, 0.0..1.0f64), (0.0..1.0f64, 0.0..1.0f64))
}

fn session(specs: &[Spec], camera: (f64, f64, f64, bool), inspect: bool) -> Session {
    let mut s = Session::new();
    s.set_viewport(W, H).unwrap();
    // With handles in the way, as well as elements.
    s.set_tool(Tool::Move);
    let entities: Vec<Entity> = specs
        .iter()
        .enumerate()
        .map(|(i, &((x, y, z), (sx, sy, sz), yaw, exists, _))| Entity {
            rotation: DQuat::from_rotation_z(yaw),
            lifespan: if exists {
                Lifespan::ALWAYS
            } else {
                Lifespan::between(Timestamp(100), Timestamp(200))
            },
            ..Entity::boxed(
                i as u32 + 1,
                format!("e{i}"),
                DVec3::new(x, y, z),
                DVec3::new(sx, sy, sz),
                [0.6; 3],
            )
        })
        .collect();
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    let hidden: Vec<EntityId> = specs
        .iter()
        .enumerate()
        .filter(|(_, s)| s.4)
        .map(|(i, _)| EntityId(i as u32 + 1))
        .collect();
    s.set_hidden(&hidden, true).unwrap();
    let (az, el, dist, parallel) = camera;
    let target = DVec3::new(0.0, 0.0, 3.0);
    let eye = target + DVec3::new(az.cos() * el.cos(), az.sin() * el.cos(), el.sin()) * dist;
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt { eye, target },
    })
    .unwrap();
    if parallel {
        s.dispatch(&Command::Camera {
            command: CameraCommand::SetProjection { parallel: true },
        })
        .unwrap();
    }
    s.set_view_mode(if inspect {
        ViewMode::Inspect
    } else {
        ViewMode::Render
    });
    s
}

fn modifiers(shift: bool) -> Modifiers {
    Modifiers {
        shift,
        ..Modifiers::default()
    }
}

/// A primary-button drag from `a` to `b` (Shift held with `shift`).
fn drag(s: &mut Session, a: (f64, f64), b: (f64, f64), shift: bool) {
    let m = modifiers(shift);
    for e in [
        InputEvent::PointerMove {
            x: a.0,
            y: a.1,
            modifiers: m,
        },
        InputEvent::PointerDown {
            x: a.0,
            y: a.1,
            button: PointerButton::Primary,
            modifiers: m,
        },
        InputEvent::PointerMove {
            x: b.0,
            y: b.1,
            modifiers: m,
        },
        InputEvent::PointerUp {
            button: PointerButton::Primary,
        },
    ] {
        s.input(&e).unwrap();
    }
}

fn click(s: &mut Session, at: (f64, f64), shift: bool) {
    drag(s, at, at, shift);
}

/// Shown: not hidden, and existing now (or a ghost, in Inspect mode).
fn shown(s: &Session, e: &Entity) -> bool {
    let inspect = s.view().mode == ViewMode::Inspect;
    !s.engine().is_hidden(e.id) && (inspect || e.lifespan.contains(s.engine().time()))
}

/// Seen by the camera: past the near plane of a perspective view (anywhere in a parallel one).
fn seen(p: DVec3, obs: &CameraObservation) -> bool {
    obs.is_parallel() || (p - obs.eye).dot(obs.forward) > obs.near.abs()
}

/// Points spread over the element's six faces.
fn surface(e: &Entity) -> Vec<DVec3> {
    let h = e.size() * 0.5;
    let mut out = Vec::new();
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for sign in [-1.0, 1.0] {
            for i in 0..=8 {
                for j in 0..=8 {
                    let mut p = DVec3::ZERO;
                    p[axis] = sign * h[axis];
                    p[u] = (f64::from(i) / 4.0 - 1.0) * h[u];
                    p[v] = (f64::from(j) / 4.0 - 1.0) * h[v];
                    out.push(e.origin + e.rotation * p);
                }
            }
        }
    }
    out
}

fn in_rect((x, y): (f64, f64), r: [f64; 4], margin: f64) -> bool {
    x >= r[0] - margin && x <= r[2] + margin && y >= r[1] - margin && y <= r[3] + margin
}

proptest! {
    // Like the conformance suite: no regression files (cases are drawn fresh every run).
    #![proptest_config(ProptestConfig {
        cases: 160,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn sel_001_a_box_selects_what_it_catches(
        specs in specs(),
        camera in cameras(),
        (a, b) in boxes(),
        inspect in any::<bool>(),
    ) {
        let (a, b) = ((a.0 * W, a.1 * H), (b.0 * W, b.1 * H));
        prop_assume!((a.0 - b.0).abs() > 6.0 && (a.1 - b.1).abs() > 6.0);
        let mut s = session(&specs, camera, inspect);
        let (obs, vp): (CameraObservation, Viewport) = (s.engine().observe(), s.engine().viewport());
        let rect = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        drag(&mut s, a, b, false);
        let selected = s.selected().to_vec();
        let scene = s.engine().scene().entities().to_vec();
        // Wholly inside on screen.
        let within = |e: &Entity| {
            e.world_corners().iter().all(|c| {
                seen(*c, &obs)
                    && obs.project_to_screen(*c, &vp).is_some_and(|p| in_rect(p, rect, 0.0))
            })
        };
        let window: Vec<EntityId> = scene
            .iter()
            .filter(|e| shown(&s, e) && within(e))
            .map(|e| e.id)
            .collect();
        for e in &scene {
            if !shown(&s, e) {
                prop_assert!(!selected.contains(&e.id), "{:?} is not shown, but was caught", e.id);
            }
        }
        if b.0 > a.0 {
            // A window: exactly what is wholly inside.
            prop_assert_eq!(&selected, &window);
        } else {
            // A crossing: everything wholly inside, and everything any of whose surface is
            // inside the box; nothing whose outline is nowhere near it.
            for id in &window {
                prop_assert!(selected.contains(id), "{id:?} is inside, but not caught");
            }
            for e in scene.iter().filter(|e| shown(&s, e)) {
                let touched = surface(e).iter().any(|p| {
                    seen(*p, &obs)
                        && obs.project_to_screen(*p, &vp).is_some_and(|q| in_rect(q, rect, -0.5))
                });
                if touched {
                    prop_assert!(selected.contains(&e.id), "{:?} is touched, but not caught", e.id);
                }
                if selected.contains(&e.id) {
                    let hull = select::screen_hull(e, &obs, &vp);
                    let near = hull.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| {
                        [r[0].min(p.0), r[1].min(p.1), r[2].max(p.0), r[3].max(p.1)]
                    });
                    let overlaps = near[0] <= rect[2] + 0.5
                        && rect[0] <= near[2] + 0.5
                        && near[1] <= rect[3] + 0.5
                        && rect[1] <= near[3] + 0.5;
                    prop_assert!(overlaps, "{:?} is caught, but its outline is away from the box", e.id);
                }
            }
        }
    }

    #[test]
    fn sel_002_shift_adds_and_a_click_replaces(
        specs in specs(),
        camera in cameras(),
        (a, b) in boxes(),
        first in proptest::collection::vec(any::<bool>(), 7),
        at in (0.0..1.0f64, 0.0..1.0f64),
    ) {
        let (a, b) = ((a.0 * W, a.1 * H), (b.0 * W, b.1 * H));
        prop_assume!((a.0 - b.0).abs() > 6.0 && (a.1 - b.1).abs() > 6.0);
        let mut s = session(&specs, camera, true);
        let initial: Vec<EntityId> = (0..specs.len())
            .filter(|i| first[*i])
            .map(|i| EntityId(i as u32 + 1))
            .filter(|id| !s.engine().is_hidden(*id))
            .collect();
        s.perform(&Action::Select { ids: initial.clone(), mode: SelectMode::Replace }).unwrap();
        prop_assert_eq!(s.selected(), initial.as_slice());
        // Shift + a box adds what it catches, after what was already selected. (Not pressed on
        // the selection's gizmo, which would move it instead.)
        let (obs, vp) = (s.engine().observe(), s.engine().viewport());
        let on_gizmo = |s: &Session, p: (f64, f64)| {
            s.gizmo().is_some_and(|g| g.hit_test(&obs, &vp, p.0, p.1).is_some())
        };
        prop_assume!(!on_gizmo(&s, a));
        let rect = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        let caught = select::caught(s.engine(), rect, b.0 < a.0, true);
        drag(&mut s, a, b, true);
        let mut expected = initial.clone();
        expected.extend(caught.iter().filter(|id| !initial.contains(id)));
        prop_assert_eq!(s.selected(), expected.as_slice());
        // Shift + a click toggles the element under the pointer (and keeps the rest).
        let p = (at.0 * W, at.1 * H);
        prop_assume!(!on_gizmo(&s, p));
        let hit = s.engine().pick_entity(p.0, p.1, true);
        let before = s.selected().to_vec();
        click(&mut s, p, true);
        match hit {
            Some(id) if before.contains(&id) => {
                let left: Vec<EntityId> = before.iter().copied().filter(|x| *x != id).collect();
                prop_assert_eq!(s.selected(), left.as_slice());
            }
            Some(id) => {
                let mut more = before.clone();
                more.push(id);
                prop_assert_eq!(s.selected(), more.as_slice());
            }
            None => prop_assert_eq!(s.selected(), before.as_slice()),
        }
        // A plain click selects just what is under it, or clears.
        prop_assume!(!on_gizmo(&s, p));
        click(&mut s, p, false);
        let just: Vec<EntityId> = hit.into_iter().collect();
        prop_assert_eq!(s.selected(), just.as_slice());
    }
}
