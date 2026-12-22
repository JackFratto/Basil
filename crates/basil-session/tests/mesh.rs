//! A mesh in the hands of a person: tools, snapping, dimensions, undo and files.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::manipulator::{Axis, Handle};
use basil_core::{
    CameraCommand, Command, Entity, EntityId, Geometry, InputEvent, Mesh, Modifiers, PointerButton,
    Route, RouteEnd, Tool,
};
use basil_session::project::{load, save};
use basil_session::{Action, SelectMode, Session};
use glam::DVec3;

const MESH: EntityId = EntityId(1);
const BOX: EntityId = EntityId(2);

/// A ramp 4 m long, 2 m wide and 1 m high, rising along X. Its bounds are centered on `origin`.
fn ramp(origin: DVec3) -> Entity {
    let mesh = Mesh::new(
        vec![
            [-2.0, -1.0, -0.5],
            [2.0, -1.0, -0.5],
            [2.0, 1.0, -0.5],
            [-2.0, 1.0, -0.5],
            [2.0, -1.0, 0.5],
            [2.0, 1.0, 0.5],
        ],
        vec![
            [0, 2, 1],
            [0, 3, 2],
            [0, 1, 4],
            [3, 5, 2],
            [1, 2, 5],
            [1, 5, 4],
            [0, 4, 5],
            [0, 5, 3],
        ],
    )
    .unwrap();
    Entity {
        geometry: Geometry::Mesh(mesh),
        ..Entity::boxed(MESH.0, "Ramp", origin, DVec3::ONE, [0.6; 3])
    }
}

/// A ramp at the origin and a 1 m cube 6 m along X, seen from the front and above.
fn session() -> Session {
    let mut s = Session::new();
    for c in [
        Command::SetViewport {
            width: 900.0,
            height: 600.0,
        },
        Command::UpsertEntities {
            entities: vec![
                ramp(DVec3::ZERO),
                Entity::boxed(
                    BOX.0,
                    "Cube",
                    DVec3::new(6.0, 0.0, 0.0),
                    DVec3::ONE,
                    [0.5; 3],
                ),
            ],
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(3.0, -14.0, 6.0),
                target: DVec3::new(3.0, 0.0, 0.0),
            },
        },
    ] {
        s.dispatch(&c).unwrap();
    }
    s
}

fn select(s: &mut Session, id: EntityId) {
    s.perform(&Action::Select {
        ids: vec![id],
        mode: SelectMode::Replace,
    })
    .unwrap();
}

fn screen(s: &Session, p: DVec3) -> (f64, f64) {
    let e = s.engine();
    e.observe().project_to_screen(p, &e.viewport()).unwrap()
}

fn point_at(s: &mut Session, p: DVec3, modifiers: Modifiers) {
    let (x, y) = screen(s, p);
    s.input(&InputEvent::PointerMove { x, y, modifiers })
        .unwrap();
}

fn origin(s: &Session, id: EntityId) -> DVec3 {
    s.engine().scene().get(id).unwrap().origin
}

#[test]
fn the_scale_tool_steps_aside_for_a_mesh() {
    let mut s = session();
    select(&mut s, BOX);
    s.set_tool(Tool::Scale);
    assert_eq!(s.tool(), Tool::Scale);
    // Selecting the ramp falls back to Move; going back to the cube finds Scale again.
    select(&mut s, MESH);
    assert!(!s.can_use(Tool::Scale));
    assert_eq!(s.tool(), Tool::Move);
    assert_eq!(s.gizmo().unwrap().tool, Tool::Move);
    select(&mut s, BOX);
    assert_eq!(s.tool(), Tool::Scale);
    // G goes from Move to Rotate and back, and asking for Scale does nothing.
    select(&mut s, MESH);
    for expected in [Tool::Rotate, Tool::Move, Tool::Rotate] {
        s.perform(&Action::NextTool).unwrap();
        assert_eq!(s.tool(), expected);
    }
    s.perform(&Action::SetTool { tool: Tool::Scale }).unwrap();
    assert_eq!(s.tool(), Tool::Rotate);
    let before = s.engine().scene().clone();
    assert!(s.set_size(MESH, DVec3::splat(3.0)).is_err());
    assert_eq!(*s.engine().scene(), before);
    assert!(!s.can_undo());
}

#[test]
fn a_dragged_mesh_snaps_by_its_bounds_and_undoes() {
    let mut s = session();
    select(&mut s, MESH);
    let shape = s.engine().scene().get(MESH).unwrap().geometry.clone();
    let gizmo = s.gizmo().unwrap();
    let (obs, vp) = (s.engine().observe(), s.engine().viewport());
    let handle = Handle::Axis(Axis::X);
    let (x, y) = screen(&s, gizmo.grab_point(handle, &obs, &vp).unwrap());
    // The ramp's end is 3.5 m short of the cube's near face. Stop a little early.
    let (to_x, to_y) = screen(&s, gizmo.drag_point(handle, &obs, &vp, 3.45).unwrap());
    let modifiers = Modifiers::default();
    for event in [
        InputEvent::PointerMove { x, y, modifiers },
        InputEvent::PointerDown {
            x,
            y,
            button: PointerButton::Primary,
            modifiers,
        },
        InputEvent::PointerMove {
            x: to_x,
            y: to_y,
            modifiers,
        },
        InputEvent::PointerUp {
            button: PointerButton::Primary,
        },
    ] {
        s.input(&event).unwrap();
    }
    let moved = origin(&s, MESH);
    assert!(
        (moved - DVec3::new(3.5, 0.0, 0.0)).length() < 1e-9,
        "the end of the ramp meets the cube, not {moved:?}"
    );
    assert_eq!(s.engine().scene().get(MESH).unwrap().geometry, shape);
    s.perform(&Action::Undo).unwrap();
    assert_eq!(origin(&s, MESH), DVec3::ZERO);
    s.perform(&Action::Redo).unwrap();
    assert_eq!(origin(&s, MESH), moved);
}

#[test]
fn the_empty_half_of_a_ramps_bounds_is_not_the_ramp() {
    let mut s = session();
    // Look along the ramp's width, so the empty half of its bounds shows sky.
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(0.0, -14.0, 0.0),
            target: DVec3::ZERO,
        },
    })
    .unwrap();
    let mut at = |p: DVec3| {
        point_at(&mut s, p, Modifiers::default());
        s.hover()
    };
    assert_eq!(at(DVec3::new(-1.5, -1.0, 0.4)), None, "above the slope");
    assert_eq!(at(DVec3::new(1.5, -1.0, -0.2)), Some(MESH), "the side");
}

#[test]
fn alt_dimensions_a_mesh_by_its_bounds() {
    let mut s = session();
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    point_at(&mut s, DVec3::new(1.5, -1.0, -0.2), alt);
    let mut lengths: Vec<f64> = s
        .dimensions()
        .iter()
        .map(|d| (d.to - d.from).length())
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths, [1.0, 2.0, 4.0]);
}

#[test]
fn a_mesh_reopens_exactly_and_survives_deleting() {
    let mut s = session();
    let bytes = save(&s).unwrap();
    let opened = load(&bytes).unwrap();
    assert_eq!(opened.engine().scene(), s.engine().scene());
    // A broken mesh in a file is refused with the reason.
    let text = String::from_utf8(bytes).unwrap();
    let broken = text.replace("[0,2,1]", "[0,2,99]");
    assert_ne!(broken, text);
    let refused = load(broken.as_bytes()).err().unwrap();
    assert!(refused.contains("doesn't have"), "{refused}");
    // Deleting it and undoing brings back the same triangles.
    let shape = s.engine().scene().get(MESH).unwrap().geometry.clone();
    select(&mut s, MESH);
    s.perform(&Action::DeleteSelection).unwrap();
    assert!(s.engine().scene().get(MESH).is_none());
    s.perform(&Action::Undo).unwrap();
    assert_eq!(s.engine().scene().get(MESH).unwrap().geometry, shape);
}

#[test]
fn an_element_placed_on_a_slope_rests_on_the_slope() {
    let mut s = session();
    let on_slope = DVec3::new(0.4, 0.0, 0.1);
    let (x, y) = screen(&s, on_slope);
    // Alt places it exactly here, without snapping.
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    s.perform(&Action::InsertAsset {
        asset: "column".into(),
    })
    .unwrap();
    s.input(&InputEvent::PointerMove {
        x,
        y,
        modifiers: alt,
    })
    .unwrap();
    let id = s.insert_at(x, y).unwrap().unwrap();
    let column = s.engine().scene().get(id).unwrap();
    // The ramp rises 1 m in 4 m, so its surface faces (-1, 0, 4), not straight up.
    let normal = DVec3::new(-1.0, 0.0, 4.0).normalize();
    let lowest = column
        .world_corners()
        .iter()
        .map(|c| normal.dot(*c - on_slope))
        .reduce(f64::min)
        .unwrap();
    assert!(lowest.abs() < 1e-9, "it touches the slope: {lowest}");
}

#[test]
fn a_mesh_refuses_a_path() {
    let end = |x| RouteEnd {
        point: DVec3::new(x, 0.0, 0.0),
        attach: None,
    };
    let route = Route {
        start: end(-1.0),
        bends: vec![],
        end: end(1.0),
    };
    let mut s = session();
    let before = s.engine().scene().clone();
    let set = |id| Command::SetRoute {
        id,
        route: Some(route.clone()),
    };
    assert!(s.dispatch(&set(MESH)).is_err());
    let with_route = Entity {
        route: Some(Box::new(route.clone())),
        ..ramp(DVec3::ZERO)
    };
    let upsert = Command::UpsertEntities {
        entities: vec![with_route],
    };
    assert!(s.dispatch(&upsert).is_err());
    assert_eq!(*s.engine().scene(), before);
    s.dispatch(&set(BOX)).unwrap();
}
