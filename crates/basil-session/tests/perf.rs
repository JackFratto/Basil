//! Group moves cost the move itself (`docs/plans/active/fast-group-moves.md`): during a gizmo
//! drag, each pointer move writes the selection's poses in one command and reports one event,
//! and takes little more than writing those poses on their own (the floor). For the numbers:
//! `cargo test --release -p basil-session --test perf -- --nocapture`.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "test helpers: a panic is a failed test")]

use basil_core::manipulator::Axis;
use basil_core::schedule::DAY;
use basil_core::{
    CameraCommand, Command, Engine, Entity, EntityId, EntityPose, Event, Group, GroupId,
    InputEvent, Lifespan, Modifiers, PointerButton, Timestamp, Tool,
};
use basil_session::phase::SequenceOrder;
use basil_session::{SelectMode, Session};
use glam::DVec3;
use std::fmt::Write as _;
use std::time::Instant;

const MOVES: u32 = 400;

fn sample() -> Session {
    let p = basil_sample::reference_project(DVec3::ZERO);
    let mut s = Session::new();
    for c in [
        Command::SetViewport {
            width: 1280.0,
            height: 720.0,
        },
        Command::UpsertGroups { groups: p.groups },
        Command::UpsertEntities {
            entities: p.entities,
        },
        Command::SetTerrain {
            terrain: Some(p.terrain),
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(38.0, -46.0, 30.0),
                target: DVec3::new(0.0, 0.0, 6.0),
            },
        },
    ] {
        s.dispatch(&c).unwrap();
    }
    s
}

fn mv(x: f64, y: f64) -> InputEvent {
    InputEvent::PointerMove {
        x,
        y,
        modifiers: Modifiers::default(),
    }
}

/// Drag `n` selected elements along X by `MOVES` pointer moves: ms per move, and every
/// event the moves reported.
fn drag(n: usize) -> (f64, Vec<Event>) {
    let mut s = sample();
    let ids: Vec<EntityId> = s
        .engine()
        .scene()
        .entities()
        .iter()
        .take(n)
        .map(|e| e.id)
        .collect();
    s.select_many(&ids, SelectMode::Replace);
    // The most a move costs: it looks for snap points too.
    s.set_snapping(true).unwrap();
    s.set_tool(Tool::Move);
    let g = s.gizmo().unwrap();
    let (obs, vp) = (s.engine().observe(), s.engine().viewport());
    let at = obs
        .project_to_screen(g.axis_point(Axis::X, g.length * 0.4), &vp)
        .unwrap();
    s.input(&mv(at.0, at.1)).unwrap();
    s.input(&InputEvent::PointerDown {
        x: at.0,
        y: at.1,
        button: PointerButton::Primary,
        modifiers: Modifiers::default(),
    })
    .unwrap();
    assert!(s.is_editing(), "the drag started on the arrow");
    s.take_outbox();
    let mut events = Vec::new();
    let t = Instant::now();
    for i in 1..=MOVES {
        s.input(&mv(at.0 + f64::from(i) * 0.25, at.1)).unwrap();
        events.extend(s.take_outbox().events);
    }
    let per = t.elapsed().as_secs_f64() * 1e3 / f64::from(MOVES);
    (per, events)
}

/// The floor: writing `n` poses (each a different one, as a drag does) in one command, with
/// nothing else, on the same scene.
fn floor(n: usize) -> f64 {
    let p = basil_sample::reference_project(DVec3::ZERO);
    let mut e = Engine::new();
    e.dispatch(&Command::UpsertGroups { groups: p.groups })
        .unwrap();
    e.dispatch(&Command::UpsertEntities {
        entities: p.entities,
    })
    .unwrap();
    let poses: Vec<EntityPose> = e
        .scene()
        .entities()
        .iter()
        .take(n)
        .map(|x| EntityPose {
            id: x.id,
            pose: x.pose(),
        })
        .collect();
    let t = Instant::now();
    for i in 1..=MOVES {
        let step = DVec3::X * f64::from(i) * 0.01;
        let moved = poses
            .iter()
            .map(|p| EntityPose {
                pose: basil_core::Pose {
                    origin: p.pose.origin + step,
                    ..p.pose
                },
                ..*p
            })
            .collect();
        e.dispatch(&Command::SetPoses { poses: moved }).unwrap();
    }
    t.elapsed().as_secs_f64() * 1e3 / f64::from(MOVES)
}

#[test]
fn group_moves_cost_the_floor() {
    let mut report = String::from("\ngroup moves (per pointer move, ms):\n");
    for n in [1, 10, 73] {
        let (per, events) = drag(n);
        let floor = floor(n);
        let _ = writeln!(
            report,
            "  {n:>2} selected: {per:.4} (floor: writing {n} poses {floor:.4}); {} events over {MOVES} moves",
            events.len()
        );
        // One command per move: at most one event each, and only ever a move.
        assert!(
            events.len() <= MOVES as usize,
            "{n}: {} events",
            events.len()
        );
        assert!(
            events
                .iter()
                .all(|e| matches!(e, Event::EntitiesMoved { ids } if ids.len() <= n)),
            "{n}: a move reported something other than EntitiesMoved"
        );
        assert!(!events.is_empty(), "{n}: the drag moved nothing");
        // What a move adds to the floor is the gizmo's own work (a ray, a few dozen snap
        // points): a small constant, not a cost per element or per element in the model.
        assert!(
            per < floor * 3.0 + 0.25,
            "{n} selected: {per:.4} ms per move against a floor of {floor:.4} ms"
        );
    }
    eprintln!("{report}");
}

/// Ten storeys take nine links however much is in them. The times are only printed.
#[test]
fn sequencing_a_building_takes_a_link_per_storey() {
    for n in [5_000u32, 20_000] {
        let storey = |i: u32| Group {
            id: GroupId(i + 1),
            name: format!("Level {i}"),
            parent: None,
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        };
        let wall = |i| Entity {
            group: Some(GroupId(i % 10 + 1)),
            lifespan: Lifespan::from(Timestamp(0)),
            ..Entity::boxed(
                i,
                "Wall",
                DVec3::Z * f64::from(i % 10),
                DVec3::ONE,
                [0.5; 3],
            )
        };
        let mut s = Session::new();
        for c in [
            Command::UpsertGroups {
                groups: (0..10).map(storey).collect(),
            },
            Command::UpsertEntities {
                entities: (0..n).map(wall).collect(),
            },
        ] {
            s.dispatch(&c).unwrap();
        }
        let t = Instant::now();
        s.sequence(None, DAY, SequenceOrder::Height).unwrap();
        let sequence = t.elapsed();
        let groups = s.engine().scene().groups().iter();
        assert_eq!(groups.map(|g| g.predecessors.len()).sum::<usize>(), 9);
        let t = Instant::now();
        s.set_install_date(EntityId(0), Timestamp(5 * DAY)).unwrap();
        let delay = t.elapsed();
        let top = s.engine().scene().get(EntityId(9)).unwrap();
        assert_eq!(top.lifespan.start, Some(Timestamp(14 * DAY)));
        let t = Instant::now();
        s.undo().unwrap();
        let undo = t.elapsed();
        println!("{n} elements: sequence {sequence:.1?}, delay one {delay:.1?}, undo {undo:.1?}");
    }
}
