use super::*;
use basil_core::manipulator::Axis;
use basil_core::{EntityPatch, Lifespan, PointerButton};
use glam::DVec3;

const W: f64 = 800.0;
const H: f64 = 600.0;
const DAY: i64 = 86_400;

fn none() -> Modifiers {
    Modifiers::default()
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

/// Two boxes, a camera looking at them, and an empty outbox.
fn session() -> Session {
    let mut s = Session::new();
    s.set_viewport(W, H).unwrap();
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(12.0, -16.0, 10.0),
            target: DVec3::ZERO,
        },
    })
    .unwrap();
    let a = Entity::boxed(
        1,
        "A",
        DVec3::new(0.0, 0.0, 1.0),
        DVec3::splat(2.0),
        [1.0; 3],
    );
    let b = Entity {
        lifespan: Lifespan {
            start: Some(Timestamp(10 * DAY)),
            end: None,
        },
        ..Entity::boxed(
            2,
            "B",
            DVec3::new(6.0, 0.0, 1.0),
            DVec3::splat(2.0),
            [1.0; 3],
        )
    };
    s.dispatch(&Command::UpsertEntities {
        entities: vec![a, b],
    })
    .unwrap();
    s.set_tool(Tool::Move);
    s.take_outbox();
    s
}

fn screen(s: &Session, p: DVec3) -> (f64, f64) {
    s.engine()
        .observe()
        .project_to_screen(p, &s.engine().viewport())
        .expect("point in front of the camera")
}

fn center(s: &Session, id: u32) -> DVec3 {
    s.engine()
        .scene()
        .get(EntityId(id))
        .unwrap()
        .world_bounds()
        .center()
}

fn down(s: &mut Session, (x, y): (f64, f64), modifiers: Modifiers) {
    s.input(&InputEvent::PointerDown {
        x,
        y,
        button: PointerButton::Primary,
        modifiers,
    })
    .unwrap();
}

fn mv(s: &mut Session, (x, y): (f64, f64), modifiers: Modifiers) {
    s.input(&InputEvent::PointerMove { x, y, modifiers })
        .unwrap();
}

fn up(s: &mut Session) {
    s.input(&InputEvent::PointerUp {
        button: PointerButton::Primary,
    })
    .unwrap();
}

fn click(s: &mut Session, at: (f64, f64)) {
    mv(s, at, none());
    down(s, at, none());
    up(s);
}

/// Drag the X-axis move handle by `meters` (projected to screen), returning the drag's end.
fn drag_x_handle(s: &mut Session, meters: f64, modifiers: Modifiers) {
    let g = s.gizmo().expect("gizmo on selection");
    let grab = screen(s, g.axis_point(Axis::X, g.length * 0.75));
    let to = screen(s, g.axis_point(Axis::X, g.length * 0.75 + meters));
    mv(s, grab, none());
    down(s, grab, none());
    assert!(s.is_editing(), "pressing an arrow starts a gizmo drag");
    mv(s, to, modifiers);
    up(s);
}

// ------------------------------------------------------------------ selection

#[test]
fn click_selects_highlights_and_pivots() {
    let mut s = session();
    let at = screen(&s, center(&s, 1));
    click(&mut s, at);
    assert_eq!(s.selection(), Some(EntityId(1)));
    assert_eq!(s.view().highlight, vec![EntityId(1)]);
    assert!((s.engine().observe().pivot - center(&s, 1)).length() < 1e-9);
    let out = s.take_outbox();
    assert!(out.changes.selection);
    assert!(
        out.events
            .iter()
            .any(|e| matches!(e, Event::CameraChanged { .. })),
        "the pivot move is reported"
    );
}

#[test]
fn clicking_empty_space_clears_the_selection() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    click(&mut s, (4.0, 4.0));
    assert_eq!(s.selection(), None);
}

#[test]
fn alt_drags_orbit_and_select_nothing() {
    let mut s = session();
    let at = screen(&s, center(&s, 1));
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    mv(&mut s, at, alt);
    down(&mut s, at, alt);
    mv(&mut s, (at.0 + 30.0, at.1), alt);
    assert!(s.marquee().is_none(), "Alt + drag orbits: no box");
    up(&mut s);
    assert_eq!(s.selection(), None, "an orbit drag is not a click");
}

#[test]
fn shift_clicks_toggle_elements_in_and_out() {
    let mut s = session();
    // Inspect mode (the default) reaches B, a ghost at t = 0.
    let (a, b) = (screen(&s, center(&s, 1)), screen(&s, center(&s, 2)));
    let shift_click = |s: &mut Session, at| {
        mv(s, at, shift());
        down(s, at, shift());
        up(s);
    };
    click(&mut s, a);
    shift_click(&mut s, b);
    assert_eq!(s.selected(), [EntityId(1), EntityId(2)]);
    assert_eq!(s.selection(), None, "several selected: no one element");
    assert_eq!(s.view().highlight, [EntityId(1), EntityId(2)]);
    shift_click(&mut s, a);
    assert_eq!(s.selected(), [EntityId(2)]);
    shift_click(&mut s, (4.0, 4.0));
    assert_eq!(
        s.selected(),
        [EntityId(2)],
        "Shift + a click on nothing keeps it"
    );
    click(&mut s, a);
    assert_eq!(s.selected(), [EntityId(1)], "a plain click replaces");
}

#[test]
fn a_dragged_box_selects_what_it_catches() {
    let mut s = session();
    let (obs, vp) = (s.engine().observe(), s.engine().viewport());
    let hull = crate::select::screen_hull(s.engine().scene().get(EntityId(1)).unwrap(), &obs, &vp);
    let (x0, y0, x1, y1) = hull.iter().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)),
    );
    // Left to right around A: a window, shown while dragged.
    mv(&mut s, (x0 - 2.0, y0 - 2.0), none());
    down(&mut s, (x0 - 2.0, y0 - 2.0), none());
    mv(&mut s, (x1 + 2.0, y1 + 2.0), none());
    let m = s.marquee().expect("a box is being dragged out");
    assert!(!m.crossing());
    up(&mut s);
    assert!(s.marquee().is_none());
    assert!(s.selected().contains(&EntityId(1)), "A is inside the box");
    for id in s.selected() {
        let e = s.engine().scene().get(*id).unwrap();
        assert!(crate::select::inside(
            e,
            &obs,
            &vp,
            [x0 - 2.0, y0 - 2.0, x1 + 2.0, y1 + 2.0]
        ));
    }
    // A small box in A's middle (with nothing selected, so no gizmo is there to grab): a window
    // catches nothing; a crossing (right to left) catches A.
    s.select(None);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let drag = |s: &mut Session, from: (f64, f64), to: (f64, f64)| {
        mv(s, from, none());
        down(s, from, none());
        mv(s, to, none());
        up(s);
    };
    drag(&mut s, (cx - 5.0, cy - 5.0), (cx + 5.0, cy + 5.0));
    assert!(s.selected().is_empty());
    drag(&mut s, (cx + 5.0, cy + 5.0), (cx - 5.0, cy - 5.0));
    assert_eq!(s.selected(), [EntityId(1)]);
}

#[test]
fn inspect_mode_clicks_select_ghosts() {
    let mut s = session();
    // B doesn't exist yet at t=0: a ghost in inspect mode, invisible otherwise.
    let at = screen(&s, center(&s, 2));
    s.set_view_mode(ViewMode::Render);
    click(&mut s, at);
    assert_eq!(s.selection(), None);
    s.set_view_mode(ViewMode::Inspect);
    click(&mut s, at);
    assert_eq!(s.selection(), Some(EntityId(2)));
}

#[test]
fn unknown_and_removed_entities_are_not_selected() {
    let mut s = session();
    s.select(Some(EntityId(99)));
    assert_eq!(s.selection(), None);
    s.select(Some(EntityId(1)));
    s.dispatch(&Command::ClearScene).unwrap();
    assert_eq!(s.selection(), None);
    assert!(s.view().highlight.is_empty());
}

// ------------------------------------------------------------------ gizmo & history

#[test]
fn gizmo_drag_moves_the_selection_not_the_camera() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let before = s.engine().scene().get(EntityId(1)).unwrap().pose();
    let eye = s.engine().observe().eye;
    s.take_outbox();

    drag_x_handle(&mut s, 1.5, none());

    let after = s.engine().scene().get(EntityId(1)).unwrap().pose();
    assert!(
        (after.origin.x - before.origin.x - 1.5).abs() < 1e-6,
        "{after:?}"
    );
    assert_eq!(after.origin.y, before.origin.y);
    assert_eq!(after.origin.z, before.origin.z);
    assert_eq!(s.engine().observe().eye, eye, "the camera did not orbit");
    assert_eq!(
        s.selection(),
        Some(EntityId(1)),
        "releasing a handle is not a click"
    );
    assert!(!s.is_editing());

    let out = s.take_outbox();
    assert_eq!(out.edits.len(), 1);
    assert_eq!(out.edits[0].before, before);
    assert_eq!(out.edits[0].after, after);
    assert!(out.changes.history);
}

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::default()
    }
}

/// Ctrl (or ⌘) held: snapping on while it is off, off while it is on.
fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

/// A [`session`] with snapping turned on.
fn snapping_session() -> Session {
    let mut s = session();
    s.set_snapping(true).unwrap();
    s
}

fn origin(s: &Session, id: u32) -> DVec3 {
    s.engine().scene().get(EntityId(id)).unwrap().origin
}

#[test]
fn moves_are_free_until_snapping_is_turned_on() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let moved = |s: &mut Session, m| {
        let before = origin(s, 1).x;
        drag_x_handle(s, 1.234, m);
        origin(s, 1).x - before
    };
    assert!(!s.snapping(), "off at first");
    let free = moved(&mut s, none());
    assert!((free - 1.234).abs() < 1e-6, "where the pointer is: {free}");
    // Ctrl or ⌘ held: this once.
    let once = moved(&mut s, ctrl());
    assert!((once - 1.2).abs() < 1e-9, "in 0.1 m steps: {once}");
    // The button (or M) turns it on, and tells hosts; then the same key frees a drag.
    assert_eq!(
        s.key_action("KeyM", none(), false),
        Some(Action::ToggleSnapping)
    );
    s.take_outbox();
    s.perform(&Action::ToggleSnapping).unwrap();
    assert!(s.snapping() && s.take_outbox().changes.tool);
    let on = moved(&mut s, none());
    assert!((on - 1.2).abs() < 1e-9, "{on}");
    let free = moved(&mut s, ctrl());
    assert!((free - 1.234).abs() < 1e-6, "{free}");
    // Alt only shows dimensions.
    let measured = moved(&mut s, alt());
    assert!((measured - 1.2).abs() < 1e-9, "{measured}");
    s.perform(&Action::ToggleSnapping).unwrap();
    assert!(!s.snapping());
}

#[test]
fn a_drag_follows_the_snap_key_and_button_at_once() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let start = origin(&s, 1).x;
    let g = s.gizmo().unwrap();
    let hold = g.length * 0.75;
    let grab = screen(&s, g.axis_point(Axis::X, hold));
    let to = screen(&s, g.axis_point(Axis::X, hold + 1.234));
    let key = |code: &str, down: bool| match (code.to_string(), down) {
        (code, true) => InputEvent::KeyDown {
            code,
            modifiers: none(),
        },
        (code, false) => InputEvent::KeyUp { code },
    };
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    s.input(&key("MetaLeft", true)).unwrap();
    s.input(&key("MetaLeft", false)).unwrap();
    assert_eq!(origin(&s, 1).x, start, "nothing moves before the pointer");
    mv(&mut s, to, none());
    let moved = |s: &Session| origin(s, 1).x - start;
    assert!((moved(&s) - 1.234).abs() < 1e-6);
    // The pointer still: down it snaps, up it lets go.
    for code in ["ControlLeft", "MetaRight"] {
        s.input(&key(code, true)).unwrap();
        assert!((moved(&s) - 1.2).abs() < 1e-9, "{code}: {}", moved(&s));
        s.input(&key(code, false)).unwrap();
        assert!((moved(&s) - 1.234).abs() < 1e-6, "{code}: {}", moved(&s));
    }
    s.perform(&Action::ToggleSnapping).unwrap();
    assert!((moved(&s) - 1.2).abs() < 1e-9, "{}", moved(&s));
    up(&mut s);
    assert!((moved(&s) - 1.2).abs() < 1e-9);
    s.undo().unwrap();
    assert_eq!(origin(&s, 1).x, start, "one step");
}

#[test]
fn sizes_and_turns_are_free_until_snapping_is_turned_on() {
    use basil_core::Handle;
    let mut s = session();
    s.select(Some(EntityId(1)));
    let mut read = |tool: Tool, h: Handle, along: f64, m: Modifiers| {
        s.set_tool(tool);
        let g = s.gizmo().unwrap();
        let (obs, vp) = (s.engine().observe(), s.engine().viewport());
        let grab = screen(&s, g.drag_point(h, &obs, &vp, 0.0).unwrap());
        let to = screen(&s, g.drag_point(h, &obs, &vp, along).unwrap());
        mv(&mut s, grab, none());
        down(&mut s, grab, none());
        mv(&mut s, to, m);
        let text = s.gizmo_readout().unwrap().text;
        up(&mut s);
        s.undo().unwrap();
        text
    };
    let z = Handle::Axis(Axis::Z);
    let top = Handle::Face {
        axis: Axis::Z,
        positive: true,
    };
    assert_eq!(read(Tool::Rotate, z, 0.5, none()), "Z +28.6°");
    assert_eq!(read(Tool::Rotate, z, 0.5, ctrl()), "Z +30°");
    assert_eq!(read(Tool::Scale, top, 0.537, none()), "H +537 mm");
    assert_eq!(read(Tool::Scale, top, 0.537, ctrl()), "H +500 mm");
}

#[test]
fn gizmo_moves_snap_flush_to_other_elements() {
    let mut s = snapping_session();
    // B (x 5..7) exists from day 10.
    s.dispatch(&Command::SetTime {
        time: Timestamp(20 * DAY),
    })
    .unwrap();
    s.select(Some(EntityId(1)));
    let g = s.gizmo().unwrap();
    let grab = screen(&s, g.axis_point(Axis::X, g.length * 0.75));
    // A (x -1..1) slid 3.97 m: its right face 3 cm short of B's left face.
    let to = screen(&s, g.axis_point(Axis::X, g.length * 0.75 + 3.97));
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    mv(&mut s, to, none());
    let snap = s.snap_indicator().expect("B's corner is in reach");
    assert_eq!(snap.kind, SnapKind::Corner);
    assert!((snap.point.x - 5.0).abs() < 1e-12);
    assert!(s.take_outbox().changes.snap);
    assert!(
        (origin(&s, 1).x - 4.0).abs() < 1e-9,
        "flush against B: {}",
        origin(&s, 1).x
    );
    let boxes = |s: &mut Session| {
        let red = rgba(super::SNAP_COLOR, 1.0);
        let f = s.frame();
        assert!(f.sketch.iter().all(|v| v.color != red), "nothing under it");
        f.marks.iter().filter(|m| m.color == red).count()
    };
    assert_eq!(boxes(&mut s), 1, "one box on the point");
    up(&mut s);
    assert_eq!(s.snap_indicator(), None, "the marker goes with the drag");
    assert_eq!(boxes(&mut s), 0);
    assert!((origin(&s, 1).x - 4.0).abs() < 1e-9);
    // Hidden elements aren't snapped to.
    s.undo().unwrap();
    s.set_hidden(&[EntityId(2)], true).unwrap();
    s.select(Some(EntityId(1)));
    let g = s.gizmo().unwrap();
    let grab = screen(&s, g.axis_point(Axis::X, g.length * 0.75));
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    mv(&mut s, to, none());
    assert_eq!(s.snap_indicator(), None);
    up(&mut s);
}

#[test]
fn gizmo_drags_read_out_what_they_did() {
    use basil_core::Handle;
    let mut s = snapping_session();
    s.select(Some(EntityId(1)));
    // Hold a handle, drag it `along`, read the readout, let go.
    let readout = |s: &mut Session, tool: Tool, h: Handle, along: f64, m: Modifiers| {
        s.set_tool(tool);
        let g = s.gizmo().unwrap();
        let (obs, vp) = (s.engine().observe(), s.engine().viewport());
        let grab = screen(s, g.drag_point(h, &obs, &vp, 0.0).unwrap());
        let to = screen(s, g.drag_point(h, &obs, &vp, along).unwrap());
        mv(s, grab, none());
        assert_eq!(s.gizmo_readout(), None, "nothing to say before the drag");
        down(s, grab, none());
        mv(s, to, m);
        let r = s.gizmo_readout().expect("a readout while dragging");
        assert_eq!((r.x, r.y), to, "beside the pointer");
        up(s);
        assert_eq!(s.gizmo_readout(), None, "gone with the drag");
        s.undo().unwrap();
        (r.text, r.axis)
    };
    let x = Handle::Axis(Axis::X);
    assert_eq!(
        readout(&mut s, Tool::Move, x, 1.2, ctrl()),
        ("X +1.20 m".into(), Some(0))
    );
    assert_eq!(
        readout(&mut s, Tool::Move, x, -0.45, ctrl()),
        ("X \u{2212}450 mm".into(), Some(0)),
        "a true minus sign, millimeters under a meter"
    );
    let z = Handle::Axis(Axis::Z);
    assert_eq!(
        readout(&mut s, Tool::Rotate, z, 0.5, none()).0,
        "Z +30°",
        "rotations snap to 15°"
    );
    assert_eq!(
        readout(&mut s, Tool::Rotate, z, -0.5, ctrl()).0,
        "Z \u{2212}28.6°"
    );
    let top = Handle::Face {
        axis: Axis::Z,
        positive: true,
    };
    assert_eq!(
        readout(&mut s, Tool::Scale, top, 0.5, ctrl()),
        ("H +500 mm".into(), Some(2))
    );
}

#[test]
fn only_the_select_tool_shows_details() {
    let mut s = Session::new();
    assert_eq!(s.tool(), Tool::Select, "at first");
    s = session();
    let key = |s: &mut Session, code: &str| {
        let action = s.key_action(code, none(), false).unwrap();
        s.perform(&action).unwrap();
    };
    // 1 selects: a click shows what an element is, with no handles on it.
    key(&mut s, "Digit1");
    let at = screen(&s, DVec3::new(0.0, 0.0, 2.0));
    click(&mut s, at);
    assert_eq!(s.selection(), Some(EntityId(1)));
    assert!(s.details_extent().is_some());
    assert!(s.gizmo().is_none() && s.frame().marks.is_empty());
    // 2, 3 and 4 put handles on it, and the details away.
    for (code, tool) in [
        ("Digit2", Tool::Move),
        ("Digit3", Tool::Rotate),
        ("Digit4", Tool::Scale),
    ] {
        key(&mut s, code);
        assert_eq!(s.tool(), tool);
        assert_eq!(s.gizmo().unwrap().tool, tool);
        assert!(!s.frame().marks.is_empty());
        assert_eq!(s.details_extent(), None, "{tool:?}");
        // It still selects.
        s.select(None);
        mv(&mut s, at, none());
        click(&mut s, at);
        assert_eq!(s.selection(), Some(EntityId(1)), "{tool:?}");
    }
    key(&mut s, "Digit1");
    assert!(s.details_extent().is_some());
    // Not while something is being drawn; and picking a tool puts that away.
    s.perform(&Action::Draw).unwrap();
    assert_eq!(s.details_extent(), None);
    key(&mut s, "Digit1");
    assert!(!s.is_drawing());
    assert!(s.details_extent().is_some());
    s.perform(&Action::Insert).unwrap();
    key(&mut s, "Digit2");
    assert!(!s.is_inserting());
    assert_eq!(s.tool(), Tool::Move);
}

/// Press X, Y or Z (with Shift for the plane across it), as a host does.
fn lock(s: &mut Session, code: &str, m: Modifiers) -> bool {
    let action = s.key_action(code, m, false);
    if let Some(a) = &action {
        s.perform(a).unwrap();
    }
    action.is_some()
}

#[test]
fn a_move_locks_to_a_plane_once_it_has_begun() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let start = origin(&s, 1);
    // Nothing to lock before a drag (the keys are the host's), nor while the pointer hasn't
    // moved yet.
    for m in [none(), shift(), alt()] {
        assert!(!lock(&mut s, "KeyZ", m));
    }
    let g = s.gizmo().unwrap();
    let grab = screen(&s, g.axis_point(Axis::X, g.length * 0.6));
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    mv(&mut s, grab, none());
    assert!(!lock(&mut s, "KeyZ", shift()));
    assert!(!lock(&mut s, "KeyX", none()));

    // Along the X arrow first, then across the ground: the element goes there at once.
    let (at, there) = (
        screen(&s, start),
        screen(&s, start + DVec3::new(2.0, -1.0, 0.0)),
    );
    let to = (grab.0 + there.0 - at.0, grab.1 + there.1 - at.1);
    mv(&mut s, to, alt());
    let along = origin(&s, 1) - start;
    assert!(along.x != 0.0 && along.y == 0.0 && along.z == 0.0);
    assert!(lock(&mut s, "KeyZ", shift()));
    let moved = origin(&s, 1) - start;
    assert!(
        (moved - DVec3::new(2.0, -1.0, 0.0)).length() < 1e-6,
        "{moved:?}"
    );
    assert_eq!(
        s.gizmo_readout().unwrap().text,
        "X +2.00 m  Y \u{2212}1.00 m"
    );

    // Another plane or axis replaces it; the same one again goes back to the arrow.
    assert!(lock(&mut s, "KeyX", shift()));
    assert_eq!(origin(&s, 1).x, start.x);
    assert!(lock(&mut s, "KeyY", none()));
    let moved = origin(&s, 1) - start;
    assert!(moved.x == 0.0 && moved.y != 0.0 && moved.z == 0.0);
    assert!(lock(&mut s, "KeyY", none()));
    assert!((origin(&s, 1) - start - along).length() < 1e-9);

    // The whole drag is one step, and the next one starts unlocked.
    assert!(lock(&mut s, "KeyZ", shift()));
    up(&mut s);
    assert!((origin(&s, 1) - start).y != 0.0);
    assert!(!lock(&mut s, "KeyZ", shift()));
    s.undo().unwrap();
    assert_eq!(origin(&s, 1), start);
    down(&mut s, grab, none());
    mv(&mut s, to, alt());
    assert!((origin(&s, 1) - start - along).length() < 1e-9);
    up(&mut s);
}

#[test]
fn a_locked_move_snaps_like_any_other() {
    let mut s = snapping_session();
    s.select(Some(EntityId(1)));
    let start = origin(&s, 1);
    let grab = screen(&s, start);
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    let to = (grab.0 - 63.0, grab.1 + 41.0);
    let on_grid = |v: f64| ((v * 10.0) - (v * 10.0).round()).abs() < 1e-6;
    mv(&mut s, to, none());
    assert!(lock(&mut s, "KeyZ", shift()));
    let moved = origin(&s, 1) - start;
    assert_eq!(s.snap_indicator(), None, "nothing in reach");
    assert!(moved.length() > 0.1 && moved.z == 0.0, "{moved:?}");
    assert!(on_grid(moved.x) && on_grid(moved.y), "{moved:?}");
    // The locks work with Ctrl down too, and leave the element off the grid.
    let free = Modifiers {
        shift: true,
        ..ctrl()
    };
    mv(&mut s, to, free);
    let moved = origin(&s, 1) - start;
    assert!(moved.z == 0.0 && !(on_grid(moved.x) && on_grid(moved.y)));
    assert!(lock(&mut s, "KeyX", free));
    let moved = origin(&s, 1) - start;
    assert!(moved.x == 0.0 && !(on_grid(moved.y) && on_grid(moved.z)));
    up(&mut s);
}

#[test]
fn only_moves_lock() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    for tool in [Tool::Rotate, Tool::Scale] {
        s.set_tool(tool);
        let g = s.gizmo().unwrap();
        let h = match tool {
            Tool::Rotate => Handle::Axis(Axis::Z),
            _ => Handle::Face {
                axis: Axis::Z,
                positive: true,
            },
        };
        let (obs, vp) = (s.engine().observe(), s.engine().viewport());
        let grab = screen(&s, g.grab_point(h, &obs, &vp).unwrap());
        let to = screen(&s, g.drag_point(h, &obs, &vp, 0.5).unwrap());
        mv(&mut s, grab, none());
        down(&mut s, grab, none());
        mv(&mut s, to, none());
        assert!(s.is_editing());
        assert!(!lock(&mut s, "KeyX", none()), "{tool:?}");
        // A script can still ask: it changes nothing.
        let before = s.engine().scene().get(EntityId(1)).unwrap().pose();
        s.perform(&Action::LockMove {
            axis: Axis::X,
            plane: true,
        })
        .unwrap();
        assert_eq!(s.engine().scene().get(EntityId(1)).unwrap().pose(), before);
        up(&mut s);
    }
}

#[test]
fn arrow_keys_nudge_the_selection_in_one_undo_step() {
    let mut s = session();
    let key = |s: &Session, code: &str, shift: bool| {
        s.key_action(
            code,
            Modifiers {
                shift,
                ..Modifiers::default()
            },
            false,
        )
        .unwrap()
    };
    // Nothing selected: nothing moves.
    s.perform(&key(&s, "ArrowRight", false)).unwrap();
    assert!(!s.can_undo());
    s.select(Some(EntityId(1)));
    let start = origin(&s, 1);
    // The camera looks from (12, -16, 10): screen-right is +X, into the screen is +Y.
    assert_eq!(s.nudge_direction(NudgeDirection::Right), DVec3::X);
    assert_eq!(s.nudge_direction(NudgeDirection::Away), DVec3::Y);
    for _ in 0..3 {
        s.perform(&key(&s, "ArrowRight", false)).unwrap();
    }
    s.perform(&key(&s, "ArrowUp", true)).unwrap();
    s.perform(&key(&s, "PageUp", false)).unwrap();
    let moved = origin(&s, 1) - start;
    assert!(
        (moved - DVec3::new(0.3, 1.0, 0.1)).length() < 1e-9,
        "{moved:?}"
    );
    assert_eq!(s.undo_label(), Some("Move A"));
    s.undo().unwrap();
    assert_eq!(origin(&s, 1), start, "held keys are one step");
    assert!(!s.can_undo());
    s.redo().unwrap();
    assert!((origin(&s, 1) - start - moved).length() < 1e-9);
}

#[test]
fn insert_places_a_new_element_on_what_is_under_the_pointer() {
    let mut s = snapping_session();
    // Close enough that the new element's snap points are out of A's reach.
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(3.0, -5.0, 7.0),
            target: DVec3::new(0.3, 0.2, 2.0),
        },
    })
    .unwrap();
    s.perform(&Action::Insert).unwrap();
    assert!(s.is_inserting());
    assert_eq!(s.cursor(), Cursor::Place);
    // Over A's top face (z = 2), away from its snap points.
    let over = screen(&s, DVec3::new(0.27, 0.23, 2.0));
    mv(&mut s, over, none());
    let preview = s.placement().expect("a preview follows the pointer");
    assert!(
        (preview.origin.z - 2.5).abs() < 1e-9,
        "rests on A: {preview:?}"
    );
    assert_eq!(preview.size, DVec3::ONE, "a 1 m block");
    assert_eq!(s.snap_indicator(), None);
    // On the 0.1 m grid.
    assert!(
        (preview.origin.x - 0.3).abs() < 1e-9 && (preview.origin.y - 0.2).abs() < 1e-9,
        "{preview:?}"
    );
    assert!(!s.frame().sketch.is_empty(), "the preview is drawn");
    // Hovering doesn't highlight while placing; a drag still orbits and places nothing.
    assert_eq!(s.hover(), None);
    down(&mut s, over, none());
    mv(&mut s, (over.0 + 40.0, over.1), none());
    up(&mut s);
    assert_eq!(s.engine().scene().len(), 2);
    assert!(s.is_inserting());
    // A click places it.
    let over = screen(&s, DVec3::new(0.27, 0.23, 2.0));
    click(&mut s, over);
    assert_eq!(s.engine().scene().len(), 3);
    assert!(!s.is_inserting());
    let e = s.engine().scene().get(EntityId(3)).unwrap().clone();
    assert_eq!(e.name, "Block 1");
    assert_eq!(s.selection(), Some(EntityId(3)));
    assert_eq!(s.tool(), Tool::Move);
    assert!((e.world_bounds().min.z - 2.0).abs() < 1e-9);
    assert_eq!(e.lifespan.start, Some(Timestamp(0)), "installs today");
    assert_eq!(s.undo_label(), Some("Insert Block 1"));
    s.undo().unwrap();
    assert_eq!(s.engine().scene().len(), 2);
    assert_eq!(s.selection(), None);
    s.redo().unwrap();
    assert_eq!(s.engine().scene().get(EntityId(3)), Some(&e));
    // Esc cancels the tool (and only that).
    s.select(Some(EntityId(3)));
    s.perform(&Action::Insert).unwrap();
    s.perform(&Action::ClearSelection).unwrap();
    assert!(!s.is_inserting());
    assert_eq!(
        s.selection(),
        Some(EntityId(3)),
        "Esc only cancelled the insert"
    );
}

#[test]
fn inserting_snaps_to_corners_and_joins_the_selected_group() {
    let mut s = snapping_session();
    let g = s.create_group("Plant", None).unwrap();
    s.select_group(Some(g));
    s.perform(&Action::Insert).unwrap();
    // Near A's top corner (1, 1, 2): the new element's bottom center is the closest of its
    // points to it on screen, and clicks onto it.
    let near = screen(&s, DVec3::new(0.98, 0.97, 2.0));
    mv(&mut s, near, none());
    let snap = s.snap_indicator().expect("snapped");
    assert_eq!(snap.kind, SnapKind::Corner);
    let p = s.placement().unwrap();
    assert!(
        (p.origin - DVec3::new(1.0, 1.0, 2.5)).length() < 1e-9,
        "{p:?}"
    );
    // Ctrl places it freely: still resting on A, right under the pointer.
    mv(&mut s, near, ctrl());
    assert_eq!(s.snap_indicator(), None);
    let p = s.placement().unwrap();
    assert!(
        (p.origin - DVec3::new(0.98, 0.97, 2.5)).length() < 1e-6,
        "{p:?}"
    );
    mv(&mut s, near, none());
    click(&mut s, near);
    let e = s.engine().scene().get(EntityId(3)).unwrap();
    assert_eq!(e.group, Some(g));
    assert!((e.origin - DVec3::new(1.0, 1.0, 2.5)).length() < 1e-9);
}

// ------------------------------------------------------------------ draw

/// Looking down at open ground around (-4, -3), away from A.
fn draw_view(s: &mut Session) {
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(-4.0, -14.0, 9.0),
            target: DVec3::new(-4.0, -3.0, 0.0),
        },
    })
    .unwrap();
}

fn mv_at(s: &mut Session, p: DVec3, modifiers: Modifiers) {
    let at = screen(s, p);
    mv(s, at, modifiers);
}

fn click_at(s: &mut Session, p: DVec3) {
    let at = screen(s, p);
    click(s, at);
}

fn step(s: &Session) -> Option<DrawStep> {
    s.draw_state().map(|d| d.step)
}

/// The grid point near (-4, -3, 0) for the grid the Draw tool shows there.
fn draw_start(s: &mut Session) -> (DVec3, f64) {
    let near = DVec3::new(-4.0, -3.0, 0.0);
    mv_at(s, near, none());
    let g = s.draw_state().unwrap().grid;
    ((near / g).round() * g, g)
}

#[test]
fn draw_shapes_an_element_in_three_clicks() {
    let mut s = snapping_session();
    draw_view(&mut s);
    assert_eq!(s.key_action("KeyB", none(), false), Some(Action::Draw));
    s.perform(&Action::Draw).unwrap();
    assert!(s.is_drawing());
    assert_eq!(s.cursor(), Cursor::Place);
    assert_eq!(
        s.draw_state().unwrap().asset().map(|a| a.id),
        Some("slab"),
        "floors first"
    );
    assert_eq!(step(&s), Some(DrawStep::Corner));
    // 1. The corner snaps onto the grid shown around the pointer.
    let (start, g) = draw_start(&mut s);
    assert!(draw::GRID_STEPS.contains(&g), "{g}");
    let off = |p: DVec3, dx: f64, dy: f64, dz: f64| p + DVec3::new(dx, dy, dz) * g;
    mv_at(&mut s, off(start, 0.3, -0.2, 0.0), none());
    let d = s.draw_state().unwrap();
    assert!(
        (d.point.unwrap() - start).length() < 1e-9,
        "{d:?} vs {start}"
    );
    assert_eq!(d.bounds, None);
    assert!(
        !s.frame().sketch.is_empty(),
        "the grid and marker are drawn"
    );
    assert_eq!(s.hover(), None, "nothing is hovered while drawing");
    assert_eq!(
        s.gizmo_readout().unwrap().text,
        format!("{} grid", annotate::format_length(g))
    );
    click_at(&mut s, off(start, 0.3, -0.2, 0.0));
    assert_eq!(step(&s), Some(DrawStep::Footprint));
    // 2. The opposite corner, on the same level and grid.
    let corner = off(start, -6.0, 4.0, 0.0);
    mv_at(&mut s, off(corner, 0.2, 0.3, 0.0), none());
    let b = s
        .draw_state()
        .unwrap()
        .bounds
        .expect("the footprint so far");
    assert!(
        (b.min - DVec3::new(corner.x, start.y, 0.0)).length() < 1e-9,
        "{b:?}"
    );
    assert!(
        (b.max - DVec3::new(start.x, corner.y, 0.0)).length() < 1e-9,
        "{b:?}"
    );
    assert!(s.gizmo_readout().unwrap().text.contains('\u{d7}'));
    click_at(&mut s, off(corner, 0.2, 0.3, 0.0));
    assert_eq!(step(&s), Some(DrawStep::Height));
    // 3. The height, up the vertical through that corner, on a finer grid.
    let h = s.draw_state().unwrap().grid;
    assert!(h <= g);
    let up = |k: f64| corner + DVec3::Z * (k * h);
    mv_at(&mut s, up(4.2), none());
    let b = s.draw_state().unwrap().bounds.unwrap();
    assert!(
        (b.max.z - 4.0 * h).abs() < 1e-9 && b.min.z.abs() < 1e-9,
        "{b:?}"
    );
    assert!(s.gizmo_readout().unwrap().text.starts_with("H +"));
    assert_eq!(s.engine().scene().len(), 2, "nothing made yet");
    click_at(&mut s, up(4.2));
    assert_eq!(s.engine().scene().len(), 3);
    let e = s.engine().scene().get(EntityId(3)).unwrap().clone();
    assert_eq!(e.name, "Slab panel 1");
    assert_eq!(Kind::of(&e), Kind::Slab);
    assert!((e.world_bounds().min - b.min).length() < 1e-9);
    assert!((e.world_bounds().max - b.max).length() < 1e-9);
    assert_eq!(e.lifespan.start, Some(Timestamp(0)), "installs today");
    assert_eq!(s.selection(), Some(EntityId(3)));
    // The tool starts over for the next one; one undo step takes it away.
    assert!(s.is_drawing());
    assert_eq!(step(&s), Some(DrawStep::Corner));
    assert_eq!(s.undo_label(), Some("Draw Slab panel 1"));
    s.undo().unwrap();
    assert_eq!(s.engine().scene().len(), 2);
    // B again stops drawing.
    s.perform(&Action::Draw).unwrap();
    assert!(!s.is_drawing());
    assert_eq!(s.cursor(), Cursor::Default);
}

#[test]
fn esc_cancels_the_draw_at_any_step() {
    for clicks in 0..3 {
        let mut s = session();
        draw_view(&mut s);
        s.select(Some(EntityId(1)));
        s.perform(&Action::DrawAsset {
            asset: "wall".into(),
        })
        .unwrap();
        let (start, g) = draw_start(&mut s);
        let at = [
            start,
            start + DVec3::X * 4.0 * g,
            start + DVec3::X * 4.0 * g,
        ];
        for p in &at[..clicks] {
            click_at(&mut s, *p);
        }
        let kind = s.draw_state().unwrap().kind;
        assert_eq!(step(&s), Some(kind.steps()[clicks]));
        s.take_outbox();
        let esc = s.key_action("Escape", none(), false).unwrap();
        s.perform(&esc).unwrap();
        assert!(!s.is_drawing(), "after {clicks} clicks");
        assert!(s.take_outbox().changes.tool);
        assert_eq!(s.engine().scene().len(), 2, "nothing made");
        assert!(!s.can_undo());
        assert_eq!(
            s.selection(),
            Some(EntityId(1)),
            "Esc only cancelled the draw"
        );
        assert_eq!(s.snap_indicator(), None);
        assert_eq!(s.gizmo_readout(), None);
        // The next click selects again.
        click_at(&mut s, start);
        assert_eq!(s.selection(), None);
        assert_eq!(s.engine().scene().len(), 2);
    }
}

#[test]
fn lines_and_points_draw_standard_walls_and_columns() {
    let mut s = session();
    draw_view(&mut s);
    s.perform(&Action::DrawAsset {
        asset: "wall".into(),
    })
    .unwrap();
    let (start, g) = draw_start(&mut s);
    let end = start + DVec3::X * 8.0 * g;
    // A line, then a third click without moving: 200 mm thick about it, 3 m tall.
    click_at(&mut s, start);
    click_at(&mut s, end);
    let b = s.draw_state().unwrap().bounds.unwrap();
    assert!(
        (b.size() - DVec3::new(8.0 * g, 0.2, 3.0)).length() < 1e-9,
        "{b:?}"
    );
    click_at(&mut s, end);
    let wall = s.engine().scene().get(EntityId(3)).unwrap().world_bounds();
    assert!((wall.center() - (start + end) * 0.5 - DVec3::Z * 1.5).length() < 1e-9);
    assert_eq!(
        Kind::of(s.engine().scene().get(EntityId(3)).unwrap()),
        Kind::Wall
    );
    // Switching to Insert stops drawing, and back.
    s.perform(&Action::Insert).unwrap();
    assert!(s.is_inserting() && !s.is_drawing());
    s.perform(&Action::DrawAsset {
        asset: "column".into(),
    })
    .unwrap();
    assert!(s.is_drawing() && !s.is_inserting());
    // A point: a 400 × 400 column on it.
    // In front of the wall (between it and the camera).
    let p = start - DVec3::Y * 4.0 * g;
    for _ in 0..3 {
        click_at(&mut s, p);
    }
    let col = s.engine().scene().get(EntityId(4)).unwrap().world_bounds();
    assert!(
        (col.size() - DVec3::new(0.4, 0.4, 3.0)).length() < 1e-9,
        "{col:?}"
    );
    assert!((col.min - DVec3::new(p.x - 0.2, p.y - 0.2, 0.0)).length() < 1e-9);
    // Unknown assets are refused.
    assert!(
        s.perform(&Action::DrawAsset {
            asset: "nope".into()
        })
        .is_err()
    );
}

#[test]
fn drawing_is_free_until_snapping_is_turned_on() {
    let mut s = session();
    draw_view(&mut s);
    assert!(s.begin_draw_asset("wall"));
    // Where the pointer is, with no grid shown or read out.
    let start = DVec3::new(-4.03, -3.07, 0.0);
    mv_at(&mut s, start, none());
    assert!((s.draw_state().unwrap().point.unwrap() - start).length() < 1e-6);
    assert_eq!(s.gizmo_readout(), None);
    let shapes = |s: &mut Session| s.frame().sketch.len();
    let free = shapes(&mut s);
    mv_at(&mut s, start, ctrl());
    assert!(shapes(&mut s) > free, "the grid shows while it snaps");
    assert!(s.gizmo_readout().unwrap().text.ends_with("grid"));
    click_at(&mut s, start);
    // A line as straight as a hand draws it is a wall of the standard thickness, and hardly
    // raised it takes the standard height.
    let end = start + DVec3::new(4.321, 0.0, 0.0);
    let at = screen(&s, end);
    click(&mut s, (at.0, at.1 - 3.0));
    let b = s.draw_state().unwrap().bounds.unwrap();
    assert!((b.size().y - 0.2).abs() < 1e-9, "{b:?}");
    assert!((b.size().x - 4.321).abs() < 0.05, "{b:?}");
    let corner = s.draw_state().unwrap().point.unwrap();
    let standard = corner.z;
    let base = screen(&s, DVec3::new(corner.x, corner.y, 0.0));
    mv(&mut s, (base.0, base.1 - 3.0), none());
    assert_eq!(s.draw_state().unwrap().point.unwrap().z, standard);
    // Any other height is just that.
    let up = DVec3::new(corner.x, corner.y, 2.345);
    mv_at(&mut s, up, none());
    let h = s.draw_state().unwrap().bounds.unwrap().size().z;
    assert!((h - 2.345).abs() < 1e-6, "{h}");
}

#[test]
fn draw_corners_snap_to_elements_while_snapping() {
    let mut s = snapping_session();
    s.perform(&Action::Draw).unwrap();
    // Near A's top corner (1, 1, 2): the draw starts on it, at its level.
    let near = screen(&s, DVec3::new(0.97, 0.98, 2.0));
    mv(&mut s, near, none());
    assert_eq!(s.snap_indicator().map(|i| i.kind), Some(SnapKind::Corner));
    assert_eq!(
        s.draw_state().unwrap().point,
        Some(DVec3::new(1.0, 1.0, 2.0))
    );
    // The snap's box marks it, and not the Draw tool's ring as well.
    let marks = |s: &mut Session| {
        s.frame();
        let square = |m: &&Mark| matches!(m.shape, MarkShape::Square { .. });
        let boxes = s.view.marks.iter().filter(square).count();
        (boxes, s.view.marks.len() - boxes)
    };
    assert_eq!(marks(&mut s), (1, 0));
    // Ctrl: no snapping, and a click with it held still counts.
    mv(&mut s, near, ctrl());
    assert_eq!(marks(&mut s), (0, 2), "a dot in a ring");
    assert_eq!(s.snap_indicator(), None);
    let free = s.draw_state().unwrap().point.unwrap();
    assert!((free - DVec3::new(1.0, 1.0, 2.0)).length() > 1e-3, "{free}");
    down(&mut s, near, ctrl());
    up(&mut s);
    assert_eq!(step(&s), Some(DrawStep::Footprint));
    s.perform(&Action::ClearSelection).unwrap();
    // Without it, the corner on A it is.
    s.perform(&Action::Draw).unwrap();
    click(&mut s, near);
    let far = screen(&s, DVec3::new(4.0, 3.0, 2.0));
    mv(&mut s, far, none());
    let b = s.draw_state().unwrap().bounds.unwrap();
    assert_eq!(b.min, DVec3::new(1.0, 1.0, 2.0), "drawn on A's level");
    // A's group is the new element's.
    let g = s.create_group("Roof", None).unwrap();
    s.move_to_group(&[EntityId(1)], Some(g)).unwrap();
    s.select_group(None);
    click(&mut s, far);
    click(&mut s, far);
    let e = s.engine().scene().get(EntityId(3)).unwrap();
    assert_eq!(e.group, Some(g));
    assert!((e.world_bounds().min.z - 2.0).abs() < 1e-9);
}

#[test]
fn draw_terrain_in_a_curved_outline_then_its_level() {
    let mut s = snapping_session();
    draw_view(&mut s);
    s.perform(&Action::DrawTerrain {
        color: Some("water".into()),
    })
    .unwrap();
    let d = s.draw_state().unwrap();
    assert_eq!(d.kind.steps(), &[DrawStep::Outline, DrawStep::Level]);
    assert_eq!(d.step, DrawStep::Outline);
    let (start, g) = draw_start(&mut s);
    // Four points round a square on the ground, the second clicked with Shift (a corner).
    let pts = [
        start,
        start + DVec3::new(8.0, 0.0, 0.0) * g,
        start + DVec3::new(8.0, 6.0, 0.0) * g,
        start + DVec3::new(0.0, 6.0, 0.0) * g,
    ];
    for (i, p) in pts.iter().enumerate() {
        let at = screen(&s, *p);
        mv(&mut s, at, none());
        down(&mut s, at, if i == 1 { shift() } else { none() });
        up(&mut s);
    }
    let d = s.draw_state().unwrap();
    assert_eq!((d.step, d.points), (DrawStep::Outline, 4));
    // Backspace takes the last point back; it goes in again.
    s.perform(&s.key_action("Backspace", none(), false).unwrap())
        .unwrap();
    assert_eq!(s.draw_state().unwrap().points, 3);
    assert_eq!(s.engine().scene().len(), 2, "and deletes nothing");
    click_at(&mut s, pts[3]);
    // A curve: smooth points round off, the corner stays; it reads out its area.
    let d = s.draw_state().unwrap();
    assert!(d.outline.len() > 12, "{}", d.outline.len());
    assert!(d.outline.iter().any(|p| (*p - pts[1]).length() < 1e-9));
    assert!(s.gizmo_readout().unwrap().text.ends_with("m\u{b2}"));
    // Back over the first point, a click closes it; on to the level, flush with the ground at
    // first (a flat patch of color).
    click_at(&mut s, pts[0]);
    let d = s.draw_state().unwrap();
    assert_eq!(d.step, DrawStep::Level);
    assert!(d.point.unwrap().z.abs() < 1e-9, "{:?}", d.point);
    assert_eq!(s.gizmo_readout().unwrap().text, "H +0 mm");
    // Up the screen: steps of 0.1 m, or anywhere without snapping. On card, always whole sheets.
    let up_at = |k: f64| pts[0] + DVec3::Z * k;
    let card = basil_render::GroundStyle::Card { step: 500 };
    s.perform(&Action::SetGroundStyle { style: card }).unwrap();
    for m in [none(), ctrl()] {
        mv_at(&mut s, up_at(1.63), m);
        let top = s.draw_state().unwrap().point.unwrap().z;
        assert!((top - 1.5).abs() < 1e-9, "{top}");
    }
    let smooth = basil_render::GroundStyle::Smooth;
    s.perform(&Action::SetGroundStyle { style: smooth })
        .unwrap();
    mv_at(&mut s, up_at(1.52), ctrl());
    let top = s.draw_state().unwrap().point.unwrap().z;
    assert!((top - 1.52).abs() < 1e-6, "{top}");
    mv_at(&mut s, up_at(1.52), none());
    let top = s.draw_state().unwrap().point.unwrap().z;
    assert!((top - 1.5).abs() < 1e-9, "{top}");
    assert_eq!(s.gizmo_readout().unwrap().text, "H +1.50 m");
    s.perform(&Action::PadSides {
        sides: PadSides::OneToOne,
    })
    .unwrap();
    click_at(&mut s, up_at(1.52));
    // A site appears (there was none), level at the pad's height inside the outline and in the
    // color chosen, as one undo step.
    let t = s.engine().scene().terrain().expect("a site").clone();
    let v = t.voxels.as_ref().expect("the ground is columns");
    let middle = (pts[0] + pts[2]) * 0.5;
    assert_eq!(t.ground_at(middle.x, middle.y), Some(1.5));
    let (i, j) = v.cell_at(middle.x, middle.y).unwrap();
    let top = v.column(i, j).last().unwrap();
    assert_eq!(
        v.materials[usize::from(top.material)].color,
        draw::terrain::parse_color("water").unwrap()
    );
    let outside = start - DVec3::new(4.0, 4.0, 0.0);
    assert_eq!(
        t.ground_at(outside.x, outside.y),
        Some(0.0),
        "level ground beyond its sides"
    );
    assert_eq!(s.undo_label(), Some("Draw terrain"));
    assert_eq!(
        s.draw_state().unwrap().step,
        DrawStep::Outline,
        "ready for the next"
    );
    // An element inserted on it stands on its top.
    s.perform(&Action::Insert).unwrap();
    click_at(&mut s, DVec3::new(middle.x, middle.y, 1.5));
    let block = s.engine().scene().get(EntityId(3)).expect("placed").clone();
    assert!((block.world_bounds().min.z - 1.5).abs() < 1e-9, "{block:?}");
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(
        s.engine().scene().terrain(),
        None,
        "undo takes the site away again"
    );
    s.redo().unwrap();
    assert_eq!(s.engine().scene().terrain(), Some(&t));
    // Colors by name or hex; anything else is refused.
    s.perform(&Action::DrawTerrain {
        color: Some("#336699".into()),
    })
    .unwrap();
    assert_eq!(s.terrain_color(), [0.2, 0.4, 0.6]);
    assert!(
        s.perform(&Action::DrawTerrain {
            color: Some("plaid".into())
        })
        .is_err()
    );
}

/// A session over `height` as a site 40 m square around the origin, looking down at `at`.
fn on_site(at: DVec3, height: impl Fn(f64, f64) -> f64) -> Session {
    let mut s = session();
    for c in [
        Command::SetTerrain {
            terrain: Some(basil_core::Terrain::from_fn(
                [-20.0, -20.0],
                0.5,
                81,
                81,
                height,
            )),
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: at + DVec3::new(0.0, -10.0, 12.0),
                target: at,
            },
        },
    ] {
        s.dispatch(&c).unwrap();
    }
    s
}

fn ground(s: &Session, p: DVec3) -> f64 {
    let t = s.engine().scene().terrain().unwrap();
    t.ground_at(p.x, p.y).unwrap()
}

/// Press on the ground at `path[0]`, drag over the rest and let go.
/// Where the ground at `p` is seen: on card, on its sheet.
fn seen(s: &Session, p: DVec3) -> (f64, f64) {
    screen(s, p.with_z(s.ground_style().drawn_at(ground(s, p))))
}

/// A stroke of the brush along `path`, over the ground as it is before it.
fn stroke(s: &mut Session, path: &[DVec3]) {
    let path: Vec<_> = path.iter().map(|p| seen(s, *p)).collect();
    for (k, at) in path.into_iter().enumerate() {
        mv(s, at, none());
        if k == 0 {
            down(s, at, none());
        }
    }
    up(s);
}

fn drawn(s: &mut Session, style: basil_render::GroundStyle) {
    s.perform(&Action::SetGroundStyle { style }).unwrap();
}

fn brush(s: &mut Session, brush: BrushKind) {
    s.perform(&Action::Brush { brush }).unwrap();
    assert_eq!(s.brush_state().map(|b| b.kind), Some(brush));
}

#[test]
fn paint_recolors_the_ground_under_a_stroke_and_leaves_its_shape() {
    let c = DVec3::new(-6.1, -6.1, 0.0);
    let mut s = on_site(c, |_, _| 0.0);
    let site = s.engine().scene().terrain().cloned();
    s.perform(&Action::TerrainColor {
        color: "sand".into(),
    })
    .unwrap();
    brush(&mut s, BrushKind::Paint);
    assert_eq!(s.cursor(), Cursor::Place);
    mv_at(&mut s, c, none());
    let b = s.brush_state().unwrap();
    assert_eq!(b.radius, brush::DEFAULT_BRUSH_RADIUS);
    assert_eq!(b.strength_label(), None, "paint is paint");
    assert!(
        b.at.is_some_and(|p| (p - c).truncate().length() < 0.05),
        "{b:?}"
    );
    assert!(!s.frame().marks.is_empty(), "its ring is drawn");
    assert_eq!(s.gizmo_readout().unwrap().text, "Paint 2.00 m");
    stroke(&mut s, &[c, c + DVec3::X * 3.0]);
    let v = s.engine().scene().terrain().unwrap().voxels.clone();
    let v = v.unwrap();
    let sand = draw::terrain::parse_color("sand").unwrap();
    let material = |p: DVec3| {
        let (i, j) = v.cell_at(p.x, p.y).unwrap();
        v.materials[usize::from(v.column(i, j).last().unwrap().material)].color
    };
    assert_eq!(material(c), sand);
    assert_eq!(material(c + DVec3::X * 3.0), sand, "along the stroke");
    assert_ne!(material(c + DVec3::Y * 6.0), sand, "not beyond it");
    assert_eq!(ground(&s, c), 0.0, "painting keeps the heights");
    assert_eq!(s.earthwork(), None, "and moves no ground");
    assert_eq!(s.undo_label(), Some("Paint terrain"));
    s.undo().unwrap();
    assert_eq!(s.engine().scene().terrain().cloned(), site);
    // Esc stops the brush.
    s.perform(&Action::ClearSelection).unwrap();
    assert!(s.brush_state().is_none());
}

#[test]
fn raise_and_lower_sculpt_softly_and_say_what_they_moved() {
    // On a node (the middle of a column), so its height is the dab's.
    let c = DVec3::new(-6.25, -6.25, 0.0);
    let mut s = on_site(c, |_, _| 0.0);
    drawn(&mut s, basil_render::GroundStyle::Smooth);
    let site = s.engine().scene().terrain().cloned();
    brush(&mut s, BrushKind::Raise);
    assert_eq!(s.brush_state().unwrap().strength_label().unwrap(), "50 mm");
    // A click: 50 mm at its middle, half that halfway out, nothing at its ring.
    stroke(&mut s, &[c]);
    for (out, h) in [(0.0, 0.05), (1.0, 0.025), (2.0, 0.0), (4.0, 0.0)] {
        let z = ground(&s, c + DVec3::X * out);
        assert!((z - h).abs() < 0.002, "{z} m, {out} m out");
    }
    // The volume under the bell it leaves: strength × radius² × (π/2 − 2/π).
    let bell = 0.05 * 4.0 * (std::f64::consts::FRAC_PI_2 - std::f64::consts::FRAC_2_PI);
    let e = s.earthwork().unwrap();
    assert_eq!(e.cut, 0.0);
    assert!((e.fill / bell - 1.0).abs() < 0.03, "{} for {bell}", e.fill);
    // Lower takes it off again, to the millimetre.
    brush(&mut s, BrushKind::Lower);
    stroke(&mut s, &[c]);
    assert!(ground(&s, c).abs() < 1e-9, "{}", ground(&s, c));
    assert!(s.earthwork().unwrap().label().starts_with("cut 0.2 m"));
    // A drag leaves an even ridge, whatever the pace of the moves that made it.
    brush(&mut s, BrushKind::Raise);
    let path = [0.0, 0.3, 0.5, 3.1, 3.2, 7.9, 8.0].map(|x| c + DVec3::X * (x - 4.0));
    stroke(&mut s, &path);
    let along: Vec<f64> = (0..=16)
        .map(|k| ground(&s, c + DVec3::X * (f64::from(k) * 0.25 - 2.0)))
        .collect();
    let (lo, hi) = along
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), h| (lo.min(*h), hi.max(*h)));
    assert!(lo > 0.14 && hi - lo < 0.012, "a ridge from {lo} to {hi}");
    // Stronger and gentler, on Shift with the size keys, as far as they go.
    for (key, label) in [("BracketRight", "500 mm"), ("BracketLeft", "5 mm")] {
        for _ in 0..8 {
            let radius = s.brush_state().unwrap().radius;
            s.perform(&s.key_action(key, shift(), false).unwrap())
                .unwrap();
            assert_eq!(s.brush_state().unwrap().radius, radius, "not its size");
        }
        assert_eq!(s.brush_state().unwrap().strength_label().unwrap(), label);
    }
    // At 5 mm, forty dabs still add up exactly.
    let there = DVec3::new(6.25, 6.25, 0.0);
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: there + DVec3::new(0.0, -10.0, 12.0),
            target: there,
        },
    })
    .unwrap();
    for _ in 0..40 {
        stroke(&mut s, &[there]);
    }
    assert!((ground(&s, there) - 0.2).abs() < 1e-3);
    // Every stroke is one step (edits made by commands clear the ones before); undoing them all
    // puts the ground back.
    let mut steps = 0;
    while s.undo().unwrap() {
        steps += 1;
    }
    assert_eq!(steps, 43);
    assert_eq!(s.engine().scene().terrain().cloned(), site);
    assert_eq!(s.earthwork(), None, "nothing moved any more");
    while s.redo().unwrap() {}
    assert!((ground(&s, there) - 0.2).abs() < 1e-3);
}

#[test]
fn smooth_relaxes_bumps_and_flatten_reaches_its_level() {
    let c = DVec3::new(0.0, 0.0, 0.0);
    // A bump 1.2 m high and about 1 m across, on a slope of 1 in 10.
    let bump = |x: f64, y: f64| 0.1 * x + 1.2 * (-(x * x + y * y) / 0.6).exp();
    let mut s = on_site(c, bump);
    drawn(&mut s, basil_render::GroundStyle::Smooth);
    let rough = |s: &Session| {
        // The most the ground turns between neighboring half meters, around the bump.
        let at = |k: i32| ground(s, c + DVec3::X * (f64::from(k) * 0.5));
        (-4..=4)
            .map(|k| (at(k - 1) - 2.0 * at(k) + at(k + 1)).abs())
            .fold(0.0, f64::max)
    };
    let before = rough(&s);
    brush(&mut s, BrushKind::Smooth);
    assert_eq!(s.brush_state().unwrap().strength_label().unwrap(), "50%");
    let over = [c, c + DVec3::X, c - DVec3::X, c + DVec3::Y, c - DVec3::Y, c];
    stroke(&mut s, &over);
    let after = rough(&s);
    assert!(after < before / 4.0, "{before} -> {after}");
    assert_eq!(s.undo_label(), Some("Smooth terrain"));
    s.undo().unwrap();

    // The slope reads out under the pointer, as rise over run.
    brush(&mut s, BrushKind::Flatten);
    let start = DVec3::new(5.0, 0.0, 0.5);
    mv_at(&mut s, start, none());
    assert_eq!(
        s.gizmo_readout().unwrap().text,
        "Flatten 2.00 m \u{b7} slope 10%"
    );
    // Flatten: back and forth from a place at 0.5 m, the ground around it comes to that level.
    let path: Vec<DVec3> = (0..8)
        .flat_map(|_| [start, start + DVec3::X * 3.0, start - DVec3::X])
        .collect();
    stroke(&mut s, &path);
    for x in [4.5, 5.0, 6.0, 7.0] {
        let h = ground(&s, DVec3::new(x, 0.0, 0.0));
        assert!((h - 0.5).abs() < 0.005, "{h} m at {x}");
    }
    assert!((ground(&s, DVec3::new(12.0, 0.0, 0.0)) - 1.2).abs() < 1e-3);
    let e = s.earthwork().unwrap();
    assert!(e.cut > 0.5 && e.fill > 0.0, "{e:?}");
    assert_eq!(s.undo_label(), Some("Flatten terrain"));
}

/// The terrain tools go where the pointer is on what is drawn: on card, the sheet, which lies up to
/// its thickness under the ground's surface.
#[test]
fn terrain_tools_go_on_the_sheet_under_the_pointer() {
    let slope = |x: f64, y: f64| 0.04 * x - 0.07 * y + 0.21;
    let mut s = on_site(DVec3::ZERO, slope);
    let look = |s: &mut Session, height: f64| {
        s.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(3.0, -16.0, height),
                target: DVec3::ZERO,
            },
        })
        .unwrap();
    };
    for style in [
        basil_render::GroundStyle::Card { step: 500 },
        basil_render::GroundStyle::Card { step: 2000 },
        basil_render::GroundStyle::Smooth,
    ] {
        drawn(&mut s, style);
        brush(&mut s, BrushKind::Raise);
        for height in [5.0, 14.0, 40.0] {
            look(&mut s, height);
            for (x, y) in [(0.0, 0.0), (2.3, 1.1), (-3.7, 2.9), (4.4, -4.1)] {
                let p = DVec3::new(x, y, style.drawn_at(slope(x, y)));
                mv_at(&mut s, p, none());
                let at = s.brush_state().unwrap().at.unwrap();
                // (Unless the edge of a sheet in front hides it: then it is on that one.)
                if at.z <= p.z + 1e-6 {
                    assert!((at - p).length() < 0.02, "{at}, not {p}, {style:?}");
                }
                assert_eq!(at.z, style.drawn_at(at.z), "on a sheet");
            }
        }
        s.perform(&Action::ClearSelection).unwrap();
    }
    // So does a pad's outline: its first point is on the sheet it was clicked on.
    drawn(&mut s, basil_render::GroundStyle::default());
    look(&mut s, 14.0);
    s.perform(&Action::DrawTerrain { color: None }).unwrap();
    let p = DVec3::new(-3.7, 2.9, 0.0);
    mv_at(&mut s, p.with_z(-0.5), none());
    let at = s.draw_state().unwrap().point.unwrap();
    assert!((at - p.with_z(-0.5)).length() < 0.02, "{at}");
}

/// However low the view, a stroke straight across the screen is straight on the ground: the sheet it
/// lays doesn't push it toward the viewer. And its ring is a whole one over any edge.
#[test]
fn a_stroke_goes_straight_and_its_ring_stays_whole() {
    let radius = brush::DEFAULT_BRUSH_RADIUS;
    for kind in [BrushKind::Raise, BrushKind::Lower, BrushKind::Flatten] {
        let mut s = on_site(DVec3::ZERO, |_, _| 0.0);
        s.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(0.0, -20.0, 7.0),
                target: DVec3::ZERO,
            },
        })
        .unwrap();
        brush(&mut s, kind);
        let path: Vec<DVec3> = (0..=20)
            .map(|k| DVec3::new(-5.0 + f64::from(k) * 0.5, 1.0, 0.0))
            .collect();
        stroke(&mut s, &path);
        for p in &path {
            for (out, moved) in [(radius - 0.05, true), (radius + 0.05, false)] {
                for side in [-out, out] {
                    let h = ground(&s, *p + DVec3::Y * side);
                    let sheet = match kind {
                        BrushKind::Raise => 0.5,
                        BrushKind::Lower => -0.5,
                        _ => 0.0,
                    };
                    let expect = if moved { sheet } else { 0.0 };
                    assert!((h - expect).abs() < 1e-9, "{kind:?}: {h} at {side}");
                }
            }
        }
        // Over the edge it left, the ring is still a flat circle.
        mv_at(&mut s, DVec3::new(0.0, 1.0 + radius, 0.0), none());
        let c = s.brush_state().unwrap().at.unwrap();
        s.frame();
        let mut points = 0;
        for m in &s.view.marks {
            if let MarkShape::Line { a, .. } = m.shape {
                points += 1;
                assert!((a.z - c.z).abs() < 1e-9 && (a.distance(c) - radius).abs() < 1e-9);
            }
        }
        assert_eq!(points, 64);
    }
}

#[test]
fn on_card_a_stroke_lays_cuts_or_levels_whole_sheets() {
    let radius = brush::DEFAULT_BRUSH_RADIUS;
    let mut s = on_site(DVec3::ZERO, |_, _| 0.0);
    let site = s.engine().scene().terrain().cloned();
    let (from, to) = (DVec3::new(-3.1, -0.4, 0.0), DVec3::new(2.9, 0.7, 0.0));
    let way = (to - from).normalize();
    let across = DVec3::new(-way.y, way.x, 0.0);
    brush(&mut s, BrushKind::Raise);
    let b = s.brush_state().unwrap();
    assert!(b.sheets);
    assert_eq!(b.strength_label(), None, "a sheet is a sheet");
    // One stroke is one sheet, however often it passes over a place, flat up to the ring and not
    // a hair beyond it.
    let path = [from, to, from.lerp(to, 0.3), to];
    stroke(&mut s, &path);
    let expect = |s: &Session, inside: f64, outside: f64| {
        for k in 0..=20 {
            let middle = from.lerp(to, f64::from(k) / 20.0);
            for side in [-1.0, 1.0] {
                for (out, h) in [
                    (0.0, inside),
                    (radius - 0.02, inside),
                    (radius + 0.02, outside),
                    (radius + 0.9, outside),
                ] {
                    let z = ground(s, middle + across * side * out);
                    assert!((z - h).abs() < 1e-9, "{z}, not {h}, {out} m out at {k}");
                }
            }
        }
    };
    expect(&s, 0.5, 0.0);
    // Its volume: a sheet of the stroke's outline.
    let area = std::f64::consts::PI * radius * radius + 2.0 * radius * (to - from).length();
    let fill = s.earthwork().unwrap().fill;
    assert!((fill / (area * 0.5) - 1.0).abs() < 0.03, "{fill}");
    // Another lays one more, and Lower takes one off.
    stroke(&mut s, &path);
    expect(&s, 1.0, 0.0);
    brush(&mut s, BrushKind::Lower);
    stroke(&mut s, &path);
    stroke(&mut s, &path);
    stroke(&mut s, &path);
    expect(&s, -0.5, 0.0);
    while s.undo().unwrap() {}
    assert_eq!(s.engine().scene().terrain().cloned(), site);

    // Flatten: the sheet the stroke starts on, through a slope.
    let mut s = on_site(DVec3::ZERO, |x, _| 0.2 * x);
    brush(&mut s, BrushKind::Flatten);
    stroke(
        &mut s,
        &[DVec3::new(-1.0, 0.0, 0.0), DVec3::new(4.0, 0.0, 0.0)],
    );
    for x in [-2.9, 0.0, 3.0, 5.9] {
        let z = ground(&s, DVec3::new(x, 0.0, 0.0));
        assert!((z + 0.5).abs() < 1e-9, "{z} at {x}");
    }
    assert!((ground(&s, DVec3::new(6.4, 0.0, 0.0)) - 1.28).abs() < 0.03);
    // Smooth takes the edge off a cut.
    let step = |s: &Session| {
        let at = |x: f64| ground(s, DVec3::new(x, 0.0, 0.0));
        at(6.05) - at(5.95)
    };
    assert!(step(&s) > 1.6, "{}", step(&s));
    brush(&mut s, BrushKind::Smooth);
    let over = DVec3::new(6.0, 0.0, 0.0);
    stroke(&mut s, &[over, over + DVec3::X]);
    // (A slope now: as steep as this over a tenth of a meter, not all at once.)
    assert!(step(&s) < 0.3, "{}", step(&s));
}

#[test]
fn paint_ends_along_the_stroke_and_leaves_cuts_as_they_are() {
    use basil_core::voxels::Rim;
    let mut s = on_site(DVec3::ZERO, |_, _| 0.0);
    draw_pad(&mut s, DVec3::ZERO, 4.0, 1.0, PadSides::Vertical);
    let outlines = |s: &Session| {
        let v = s.engine().scene().terrain().unwrap().voxels.clone();
        v.unwrap().edges
    };
    let before = outlines(&s);
    assert!(before.values().all(|o| o.paint.is_none()));
    brush(&mut s, BrushKind::Paint);
    let (from, to) = (DVec3::new(-5.0, -1.0, 0.0), DVec3::new(5.0, 1.3, 0.0));
    stroke(&mut s, &[from, to]);
    let after = outlines(&s);
    for (k, o) in &before {
        assert_eq!(after[k].shape, o.shape, "the cut is where it was");
    }
    let v = s
        .engine()
        .scene()
        .terrain()
        .unwrap()
        .voxels
        .clone()
        .unwrap();
    let mut painted = 0;
    let way = (to - from).normalize();
    for (k, o) in &after {
        let Some(e) = o.paint else { continue };
        assert_eq!(e.rim, Rim::Paint);
        let [x, y] = v.center(k % v.columns, k / v.columns);
        let p = DVec3::new(x, y, 0.0) - from;
        let along = p.dot(way).clamp(0.0, (to - from).length());
        let inside = brush::DEFAULT_BRUSH_RADIUS - (p - way * along).length();
        assert!(
            (inside - f64::from(e.distance) / 1000.0).abs() < 0.02,
            "{x}, {y}: {inside} m, kept as {} mm",
            e.distance
        );
        painted += 1;
    }
    assert!(painted > 100, "{painted}");
    // Painted over all of it, no line is left inside.
    s.set_brush_radius(20.0);
    stroke(&mut s, &[DVec3::ZERO]);
    let left = outlines(&s);
    assert!(before.keys().all(|k| left[k].paint.is_none()));
}

/// Draw a square pad `half` meters each way around `c`, `up` from the ground at its first corner.
fn draw_pad(s: &mut Session, c: DVec3, half: f64, up_by: f64, sides: PadSides) -> f64 {
    s.perform(&Action::PadSides { sides }).unwrap();
    s.perform(&Action::DrawTerrain {
        color: Some("paving".into()),
    })
    .unwrap();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let first = c + DVec3::new(-half, -half, 0.0);
    let z = ground(s, first);
    for (x, y) in corners {
        // (On the first one's level, as the outline is; Shift: sharp corners.)
        let p = screen(s, DVec3::new(c.x + x * half, c.y + y * half, z));
        let held = shift();
        mv(s, p, held);
        down(s, p, held);
        up(s);
    }
    s.perform(&Action::CloseOutline).unwrap();
    let top = screen(s, DVec3::new(first.x, first.y, z + up_by));
    mv(s, top, none());
    assert!(
        !s.frame().sketch.is_empty(),
        "the pad and its sides are drawn"
    );
    let level = s.draw_state().unwrap().point.unwrap().z;
    down(s, top, none());
    up(s);
    s.perform(&Action::ClearSelection).unwrap();
    level
}

#[test]
fn a_pad_is_level_and_its_sides_meet_the_ground_at_the_slope_chosen() {
    use std::f64::consts::PI;
    let c = DVec3::ZERO;
    let half = 4.0;
    for (sides, up_by) in [
        (PadSides::OneToOne, 1.5),
        (PadSides::OneToTwo, 1.5),
        (PadSides::OneToFour, -1.0),
        (PadSides::Vertical, 1.5),
    ] {
        let mut s = on_site(c, |_, _| 0.0);
        let site = s.engine().scene().terrain().cloned();
        s.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(0.0, -18.0, 16.0),
                target: c,
            },
        })
        .unwrap();
        let level = draw_pad(&mut s, c, half, up_by, sides);
        assert!((level - up_by).abs() < 1e-9, "{sides:?}: {level}");
        // Level inside, the ground itself beyond the sides, and halfway between at the outline's
        // distance the slope gives.
        for (x, y) in [(0.0, 0.0), (3.4, -3.4), (-3.7, 0.0)] {
            assert_eq!(
                ground(&s, DVec3::new(x, y, 0.0)),
                level,
                "{sides:?} {x}, {y}"
            );
        }
        let run = sides.run();
        let reach = up_by.abs() * run;
        let beyond = DVec3::new(half + reach + 0.75, 0.0, 0.0);
        assert_eq!(ground(&s, beyond), 0.0, "{sides:?}");
        if run > 0.0 {
            let midway = ground(&s, DVec3::new(half + reach * 0.5, 0.0, 0.0));
            assert!((midway - level * 0.5).abs() < 0.03, "{sides:?}: {midway}");
        } else {
            // Cut straight down on the outline (clicked on a screen, so to a pixel).
            for (x, h) in [(half - 0.05, level), (half + 0.05, 0.0)] {
                assert_eq!(ground(&s, DVec3::new(x, 0.0, 0.0)), h, "{x}");
            }
        }
        // Nowhere steeper than chosen.
        let t = s.engine().scene().terrain().unwrap();
        let v = t.voxels.as_ref().unwrap();
        let steepest = (0..v.rows)
            .flat_map(|j| (1..v.columns).map(move |i| (i, j)))
            .map(|(i, j)| (v.top(i, j).unwrap() - v.top(i - 1, j).unwrap()).abs())
            .max()
            .unwrap();
        let allowed = if run > 0.0 {
            500.0 / run
        } else {
            up_by.abs() * 1000.0
        };
        assert!(
            f64::from(steepest) <= allowed + 1.0,
            "{sides:?}: {steepest} mm in 500, {allowed} allowed"
        );
        // Its volume, against the exact one: the block, a wedge along each side, and a quarter
        // of a cone at each corner.
        let h = up_by.abs();
        let exact = (2.0 * half).powi(2) * h
            + 8.0 * half * run * h * h / 2.0
            + PI * (run * h).powi(2) * h / 3.0;
        let e = s.earthwork().unwrap();
        let (moved, other) = if up_by > 0.0 {
            (e.fill, e.cut)
        } else {
            (e.cut, e.fill)
        };
        assert!(
            (moved / exact - 1.0).abs() < 0.01,
            "{sides:?}: {moved} m³, exactly {exact}"
        );
        assert_eq!(other, 0.0);
        assert!((e.net() - moved * up_by.signum()).abs() < 1e-9);
        // One step back, and forth again.
        let made = s.engine().scene().terrain().cloned();
        assert_eq!(s.undo_label(), Some("Draw terrain"));
        s.undo().unwrap();
        assert_eq!(s.engine().scene().terrain().cloned(), site);
        s.redo().unwrap();
        assert_eq!(s.engine().scene().terrain().cloned(), made);
    }
}

#[test]
fn a_pads_edge_follows_its_outline_not_the_grid() {
    // A round pad with vertical sides: they stand on the circle, to within a centimeter all the
    // way round, not on the half-meter columns.
    let mut s = on_site(DVec3::ZERO, |_, _| 0.0);
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(0.0, -18.0, 16.0),
            target: DVec3::ZERO,
        },
    })
    .unwrap();
    s.perform(&Action::PadSides {
        sides: PadSides::Vertical,
    })
    .unwrap();
    s.perform(&Action::DrawTerrain { color: None }).unwrap();
    let ring: Vec<DVec3> = (0..12)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::TAU / 12.0;
            DVec3::new(5.0 * a.cos(), 5.0 * a.sin(), 0.0)
        })
        .collect();
    for p in &ring {
        let at = screen(&s, *p);
        mv(&mut s, at, alt());
        down(&mut s, at, alt());
        up(&mut s);
    }
    s.perform(&Action::CloseOutline).unwrap();
    let outline = s.draw_state().unwrap().outline;
    click_at(&mut s, ring[0] + DVec3::Z * 2.0);
    let mut worst = 0.0f64;
    for p in outline {
        // Out from the middle, where the side is halfway up.
        let away = p.truncate().normalize();
        let half_up = (0..200)
            .map(|k| 4.5 + 0.005 * f64::from(k))
            .find(|r| ground(&s, (away * *r).extend(0.0)) < 1.0)
            .unwrap();
        worst = worst.max((half_up - p.truncate().length()).abs());
    }
    assert!(worst < 0.015, "the edge strays {worst} m from its outline");
}

#[test]
fn the_ground_is_drawn_smooth_or_as_card() {
    use basil_render::GroundStyle;
    let mut s = on_site(DVec3::ZERO, |x, _| 0.1 * x);
    let style = |s: &mut Session| s.frame().terrain.unwrap().mesh.style;
    assert_eq!(style(&mut s), GroundStyle::Card { step: 500 }, "at first");
    let card = GroundStyle::Card { step: 1000 };
    for next in [GroundStyle::Smooth, card] {
        s.perform(&Action::SetGroundStyle { style: next }).unwrap();
        assert_eq!((s.ground_style(), style(&mut s)), (next, next));
    }
    assert!(!s.can_undo(), "how it is drawn is no edit");
    // An edit is drawn the same way.
    brush(&mut s, BrushKind::Raise);
    stroke(&mut s, &[DVec3::ZERO]);
    assert_eq!(style(&mut s), card);
    // Sheets thinner than paper or thicker than a house are refused.
    for step in [0, 49, 20_001] {
        let style = GroundStyle::Card { step };
        assert!(s.perform(&Action::SetGroundStyle { style }).is_err());
    }
    assert_eq!(s.ground_style(), card);
}

#[test]
fn enter_closes_an_outline_and_esc_cancels_terrain_at_any_step() {
    let mut s = session();
    draw_view(&mut s);
    let (start, g) = {
        s.perform(&Action::DrawTerrain { color: None }).unwrap();
        draw_start(&mut s)
    };
    // Enter does nothing with fewer than three points.
    click_at(&mut s, start);
    click_at(&mut s, start + DVec3::X * 6.0 * g);
    s.perform(&s.key_action("Enter", none(), false).unwrap())
        .unwrap();
    assert_eq!(s.draw_state().unwrap().step, DrawStep::Outline);
    click_at(&mut s, start + DVec3::Y * 6.0 * g);
    s.perform(&Action::CloseOutline).unwrap();
    assert_eq!(s.draw_state().unwrap().step, DrawStep::Level);
    // Backspace reopens it.
    s.perform(&Action::DeleteSelection).unwrap();
    assert_eq!(s.draw_state().unwrap().step, DrawStep::Outline);
    assert_eq!(s.draw_state().unwrap().points, 3);
    s.perform(&Action::CloseOutline).unwrap();
    // Esc: nothing made.
    s.perform(&s.key_action("Escape", none(), false).unwrap())
        .unwrap();
    assert!(!s.is_drawing());
    assert_eq!(s.engine().scene().terrain(), None);
    assert!(!s.can_undo());
    // B draws terrain again (the last kind drawn).
    s.perform(&Action::Draw).unwrap();
    assert!(matches!(
        s.draw_state().unwrap().kind,
        DrawKind::Terrain { .. }
    ));
}

#[test]
fn deleting_removes_links_and_undo_restores_them() {
    let mut s = session();
    s.link(EntityId(1), EntityId(2)).unwrap();
    s.select(Some(EntityId(1)));
    s.perform(&s.key_action("Delete", none(), false).unwrap())
        .unwrap();
    assert_eq!(s.engine().scene().len(), 1);
    assert_eq!(s.selection(), None);
    assert!(
        s.engine()
            .scene()
            .get(EntityId(2))
            .unwrap()
            .predecessors
            .is_empty(),
        "no dangling link"
    );
    assert_eq!(s.undo_label(), Some("Delete A"));
    s.undo().unwrap();
    let b = s.engine().scene().get(EntityId(2)).unwrap();
    assert_eq!(b.predecessors.len(), 1, "the link is back");
    assert!(s.engine().scene().get(EntityId(1)).is_some());
}

#[test]
fn resizing_keeps_the_element_resting_where_it_was() {
    let mut s = session();
    s.set_size(EntityId(1), DVec3::new(3.0, 2.0, 5.0)).unwrap();
    let e = s.engine().scene().get(EntityId(1)).unwrap();
    assert_eq!(e.size(), DVec3::new(3.0, 2.0, 5.0));
    assert!((e.world_bounds().min.z).abs() < 1e-9, "still on the ground");
    assert_eq!((e.origin.x, e.origin.y), (0.0, 0.0));
    assert!(s.set_size(EntityId(1), DVec3::new(0.0, 1.0, 1.0)).is_err());
    assert_eq!(s.undo_label(), Some("Resize A"));
}

#[test]
fn undo_and_redo_whole_drags() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let start = s.engine().scene().get(EntityId(1)).unwrap().pose();
    drag_x_handle(&mut s, 1.0, none());
    let moved = s.engine().scene().get(EntityId(1)).unwrap().pose();
    assert!(s.can_undo() && !s.can_redo());

    assert!(s.undo().unwrap());
    assert_eq!(s.engine().scene().get(EntityId(1)).unwrap().pose(), start);
    assert!(!s.can_undo() && s.can_redo());
    assert!(!s.undo().unwrap(), "nothing left to undo");

    assert!(s.redo().unwrap());
    assert_eq!(s.engine().scene().get(EntityId(1)).unwrap().pose(), moved);

    // A new edit clears the redo stack.
    s.undo().unwrap();
    drag_x_handle(&mut s, -1.0, none());
    assert!(!s.can_redo());
}

#[test]
fn deselecting_mid_drag_keeps_the_edit() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let g = s.gizmo().unwrap();
    let grab = screen(&s, g.axis_point(Axis::X, g.length * 0.75));
    let to = screen(&s, g.axis_point(Axis::X, g.length * 0.75 + 1.0));
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    mv(&mut s, to, none());
    s.perform(&Action::ClearSelection).unwrap();
    assert!(!s.is_editing());
    assert!(s.can_undo(), "the partial drag is undoable");
}

#[test]
fn outside_edits_clear_history() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    drag_x_handle(&mut s, 1.0, none());
    // Re-sending identical entities changes nothing, so history stays.
    let same = s.engine().scene().entities().to_vec();
    s.dispatch(&Command::UpsertEntities { entities: same })
        .unwrap();
    assert!(s.can_undo());
    // Moving everything (say, to survey coordinates) outside the history invalidates it.
    s.take_outbox();
    s.dispatch(&Command::MoveEntities {
        ids: vec![EntityId(1), EntityId(2)],
        delta: DVec3::new(1000.0, 0.0, 0.0),
    })
    .unwrap();
    assert!(!s.can_undo());
    assert!(s.take_outbox().changes.history);
    assert_eq!(s.selection(), Some(EntityId(1)), "the entity still exists");
}

// ------------------------------------------------------------------ editing

fn material(s: &Session, id: u32) -> Option<String> {
    s.engine()
        .scene()
        .get(EntityId(id))
        .and_then(|e| e.text(basil_core::props::MATERIAL))
        .map(str::to_string)
}

#[test]
fn details_edit_with_undo() {
    let mut s = session();
    let set = |v: &str| EntityPatch {
        properties: [(
            basil_core::props::MATERIAL.to_string(),
            Some(basil_core::PropertyValue::text(v)),
        )]
        .into(),
        ..EntityPatch::default()
    };
    s.update_entity(EntityId(1), set("Oak")).unwrap();
    assert_eq!(material(&s, 1).as_deref(), Some("Oak"));
    assert_eq!(s.undo_label(), Some("Edit material"));
    s.update_entity(EntityId(1), set("Ash")).unwrap();
    s.undo().unwrap();
    assert_eq!(material(&s, 1).as_deref(), Some("Oak"));
    s.undo().unwrap();
    assert_eq!(material(&s, 1), None);
    s.redo().unwrap();
    assert_eq!(material(&s, 1).as_deref(), Some("Oak"));
    // Removing a property.
    s.update_entity(
        EntityId(1),
        EntityPatch {
            properties: [(basil_core::props::MATERIAL.to_string(), None)].into(),
            ..EntityPatch::default()
        },
    )
    .unwrap();
    assert_eq!(material(&s, 1), None);
}

#[test]
fn links_ripple_and_undo_restores_dates() {
    let mut s = session();
    // B (day 10) installs after A; give A a date after B's: B is pushed.
    s.link(EntityId(1), EntityId(2)).unwrap();
    s.set_install_date(EntityId(1), Timestamp(20 * DAY))
        .unwrap();
    let b = s.engine().scene().get(EntityId(2)).unwrap();
    assert_eq!(
        b.lifespan.start,
        Some(Timestamp(21 * DAY)),
        "pushed to the next day"
    );
    s.undo().unwrap();
    assert_eq!(
        s.engine().scene().get(EntityId(2)).unwrap().lifespan.start,
        Some(Timestamp(10 * DAY)),
        "undo puts the pushed successor back"
    );
    // A loop is rejected and leaves no history.
    let before = s.undo_label().map(str::to_string);
    assert!(s.link(EntityId(2), EntityId(1)).is_err());
    assert_eq!(s.undo_label().map(str::to_string), before);
    s.unlink(EntityId(1), EntityId(2)).unwrap();
    assert!(
        s.engine()
            .scene()
            .get(EntityId(2))
            .unwrap()
            .predecessors
            .is_empty()
    );
}

#[test]
fn groups_with_undo() {
    let mut s = session();
    let level = s.create_group("Level 1", None).unwrap();
    let services = s.create_group("Services", Some(level)).unwrap();
    s.move_to_group(&[EntityId(2)], Some(services)).unwrap();
    let scene = s.engine().scene();
    assert_eq!(scene.group_label(services).unwrap(), "Level 1 › Services");
    assert_eq!(scene.members(level).count(), 1);
    // A group can't move inside itself.
    assert!(s.move_group(level, Some(services)).is_err());
    s.rename_group(services, "MEP").unwrap();
    s.delete_group(services).unwrap();
    assert_eq!(
        s.engine().scene().get(EntityId(2)).unwrap().group,
        Some(level),
        "members move up when their group is deleted"
    );
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.engine().scene().group(services).unwrap().name, "Services");
    assert_eq!(
        s.engine().scene().get(EntityId(2)).unwrap().group,
        Some(services)
    );
}

#[test]
fn a_failed_edit_rolls_back() {
    let mut s = session();
    let r = s.edit(
        "Two things",
        &[
            Command::UpdateEntity {
                id: EntityId(1),
                patch: EntityPatch {
                    name: Some("Renamed".into()),
                    ..EntityPatch::default()
                },
            },
            Command::Link {
                from: EntityId(1),
                to: EntityId(99),
                lag: None,
            },
        ],
    );
    assert!(r.is_err());
    assert_eq!(s.engine().scene().get(EntityId(1)).unwrap().name, "A");
    assert!(!s.can_undo());
}

#[test]
fn cursor_follows_the_gizmo() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    let g = s.gizmo().unwrap();
    let grab = screen(&s, g.axis_point(Axis::X, g.length * 0.75));
    assert_eq!(s.cursor(), Cursor::Default);
    mv(&mut s, grab, none());
    assert_eq!(s.cursor(), Cursor::Handle);
    down(&mut s, grab, none());
    assert_eq!(s.cursor(), Cursor::Dragging);
    up(&mut s);
    s.pointer_left();
    assert_eq!(s.cursor(), Cursor::Default);
}

// ------------------------------------------------------------------ hover

#[test]
fn hover_tracks_the_pointer_in_every_mode() {
    let mut s = session();
    let at = screen(&s, center(&s, 1));
    mv(&mut s, at, none());
    assert_eq!(s.hover(), Some(EntityId(1)));
    assert_eq!(s.hover_point(), Some(at));
    assert!(s.take_outbox().changes.hover);

    // Moving within the entity still reports (the tooltip follows the pointer).
    mv(&mut s, (at.0 + 1.0, at.1), none());
    assert!(s.take_outbox().changes.hover);

    down(&mut s, at, none());
    assert_eq!(s.hover(), None, "pressing clears hover");
    mv(&mut s, (at.0 + 20.0, at.1), none());
    assert_eq!(s.hover(), None, "no hover while dragging");
    up(&mut s);

    mv(&mut s, at, none());
    s.pointer_left();
    assert_eq!(s.hover(), None);

    for mode in [ViewMode::Wireframe, ViewMode::Render] {
        s.set_view_mode(mode);
        mv(&mut s, at, none());
        assert_eq!(s.hover(), Some(EntityId(1)), "{mode:?}");
    }
}

#[test]
fn only_inspect_mode_hovers_ghosts() {
    let mut s = session();
    // B doesn't exist yet at t = 0: a ghost in inspect mode, not drawn otherwise.
    let at = screen(&s, center(&s, 2));
    mv(&mut s, at, none());
    assert_eq!(s.hover(), Some(EntityId(2)));
    s.set_view_mode(ViewMode::Render);
    assert_eq!(s.hover(), None, "leaving inspect mode drops a ghost hover");
    mv(&mut s, (at.0 + 1.0, at.1), none());
    assert_eq!(s.hover(), None);
}

// ------------------------------------------------------------------ playback

#[test]
fn playback_advances_and_stops_at_the_end() {
    let mut s = session();
    s.set_schedule_range(Some((Timestamp(0), Timestamp(100 * DAY))));
    s.perform(&Action::TogglePlayback).unwrap();
    assert!(s.is_playing() && s.wants_ticks());
    s.take_outbox();

    s.tick(1.0).unwrap();
    assert_eq!(s.engine().time(), Timestamp(20 * DAY), "20 days per second");
    assert!(
        s.take_outbox()
            .events
            .iter()
            .any(|e| matches!(e, Event::TimeChanged { .. }))
    );

    for _ in 0..10 {
        s.tick(1.0).unwrap();
    }
    assert_eq!(
        s.engine().time(),
        Timestamp(100 * DAY),
        "clamped to the end"
    );
    assert!(!s.is_playing());
    assert!(s.take_outbox().changes.playback);

    // Playing again from the end rewinds.
    s.perform(&Action::TogglePlayback).unwrap();
    assert_eq!(s.engine().time(), Timestamp(0));
}

#[test]
fn playback_is_frame_rate_independent() {
    let mut a = session();
    let mut b = session();
    for s in [&mut a, &mut b] {
        s.set_schedule_range(Some((Timestamp(0), Timestamp(1000 * DAY))));
        s.set_playback_rate(3.0);
        s.set_playing(true).unwrap();
    }
    a.tick(1.0).unwrap();
    for _ in 0..60 {
        b.tick(1.0 / 60.0).unwrap();
    }
    assert_eq!(a.engine().time(), Timestamp(3));
    assert_eq!(b.engine().time(), a.engine().time());
}

#[test]
fn schedule_range_defaults_to_the_scene() {
    let s = session();
    // A has no start; B starts at day 10: a single boundary is not a range.
    assert_eq!(s.schedule_range(), None);
    let mut s = Session::new();
    let e = |id, start, end| Entity {
        lifespan: Lifespan {
            start: Some(Timestamp(start)),
            end,
        },
        ..Entity::boxed(id, "e", DVec3::ZERO, DVec3::ONE, [1.0; 3])
    };
    s.dispatch(&Command::UpsertEntities {
        entities: vec![e(1, 5, None), e(2, 50, Some(Timestamp(80)))],
    })
    .unwrap();
    assert_eq!(s.schedule_range(), Some((Timestamp(5), Timestamp(80))));
}

// ------------------------------------------------------------------ actions & view

#[test]
fn actions() {
    let mut s = session();
    for next in [Tool::Rotate, Tool::Scale, Tool::Select, Tool::Move] {
        s.perform(&Action::NextTool).unwrap();
        assert_eq!(s.tool(), next);
    }
    // Several elements only move together, or are just selected.
    s.set_tool(Tool::Scale);
    s.select_many(&[EntityId(1), EntityId(2)], SelectMode::Replace);
    assert_eq!(s.tool(), Tool::Move);
    for next in [Tool::Select, Tool::Move] {
        s.perform(&Action::NextTool).unwrap();
        assert_eq!(s.tool(), next);
    }
    s.select(Some(EntityId(1)));

    s.perform(&Action::ToggleSystemColors).unwrap();
    assert!(s.color_by().is_some());
    assert_eq!(s.coloring(), Some(Coloring::Systems));
    assert_eq!(
        s.view_mode(),
        ViewMode::Inspect,
        "coloring doesn't change the mode"
    );
    s.perform(&Action::ToggleSystemColors).unwrap();
    assert!(s.color_by().is_none());
    assert_eq!(s.coloring(), Some(Coloring::Element));

    assert!(!s.show_grid(), "no drafting grid by default");
    s.perform(&Action::ToggleGrid).unwrap();
    assert!(s.show_grid());

    s.perform(&Action::SetViewMode {
        mode: ViewMode::Render,
    })
    .unwrap();
    s.perform(&Action::NextViewMode).unwrap();
    assert_eq!(s.view_mode(), ViewMode::Render.next());

    s.perform(&Action::FrameSelection).unwrap();
    let obs = s.engine().observe();
    assert!((obs.pivot - center(&s, 1)).length() < 1e-9);
    let out = s.take_outbox();
    assert!(out.changes.tool && out.changes.view && out.changes.selection);
}

#[test]
fn keys_map_to_actions() {
    let s = session();
    assert_eq!(
        s.key_action("Space", none(), false),
        Some(Action::TogglePlayback)
    );
    assert_eq!(
        s.key_action("KeyW", none(), false),
        None,
        "navigation keys are not actions"
    );
}

#[test]
fn themes_switch_every_color_the_session_draws() {
    use basil_render::Theme;
    let mut s = session();
    assert_eq!(s.theme(), Theme::Light, "pure white first");
    assert_eq!(s.frame().palette.paper, [1.0, 1.0, 1.0]);
    s.perform(&Action::SetTheme { theme: Theme::Dark }).unwrap();
    assert_eq!(s.theme(), Theme::Dark);
    assert!(s.take_outbox().changes.view);
    let dark = Theme::Dark.palette();
    assert_eq!(s.frame().palette, dark);
    // Dimensions (⌥ over A) are drawn in the theme's annotation ink.
    let a = center(&s, 1);
    mv_at(&mut s, a, alt());
    s.frame();
    assert!(!s.view().annotations.is_empty());
    assert!(
        s.view()
            .annotations
            .iter()
            .all(|l| l.color == dark.annotation)
    );
    // Setting the same theme again changes nothing; a custom paper keeps the rest.
    s.take_outbox();
    s.set_theme(Theme::Dark);
    assert!(!s.take_outbox().changes.view);
    s.set_background([0.2, 0.0, 0.0]);
    assert_eq!(s.frame().palette.paper, [0.2, 0.0, 0.0]);
    assert_eq!(s.frame().palette.ink, dark.ink);
    s.set_theme(Theme::Dark);
    assert_eq!(
        s.frame().palette,
        dark,
        "choosing the theme again restores its paper"
    );
    // Actions are data.
    assert_eq!(
        serde_json::to_string(&Action::SetTheme {
            theme: Theme::Paper
        })
        .unwrap(),
        r#"{"type":"setTheme","theme":"paper"}"#
    );
}

#[test]
fn changes_that_change_nothing_are_not_reported() {
    let mut s = session();
    s.set_view_mode(ViewMode::Inspect);
    s.set_tool(Tool::Move);
    s.select(None);
    s.set_show_grid(false);
    s.set_playing(false).unwrap();
    assert!(s.take_outbox().is_empty());
    assert!(!s.needs_redraw() || s.engine().needs_redraw());
}

#[test]
fn frames_include_the_gizmo() {
    let mut s = session();
    assert!(s.frame().marks.is_empty());
    s.select(Some(EntityId(1)));
    let f = s.frame();
    assert_eq!(f.marks.len(), 4, "three arrows and the center");
    assert!(f.sketch.is_empty(), "nothing else, and no outlines");
}

#[test]
fn the_sample_project_plays_through() {
    let mut s = Session::new();
    s.dispatch(&Command::UpsertEntities {
        entities: basil_sample::reference_scene(DVec3::ZERO),
    })
    .unwrap();
    let start = Timestamp(basil_sample::PROJECT_START);
    let end = Timestamp(basil_sample::PROJECT_END);
    s.set_schedule_range(Some((start, end)));
    s.dispatch(&Command::SetTime { time: start }).unwrap();
    s.set_playing(true).unwrap();
    let mut frames = 0;
    while s.is_playing() {
        s.tick(1.0 / 60.0).unwrap();
        frames += 1;
    }
    // 200 days at 20 days/s = 10 s.
    assert!((599..=601).contains(&frames), "{frames} frames");
    assert_eq!(s.engine().time(), end);
    let summary = describe::Summary::of(s.engine());
    assert_eq!(
        summary.text(),
        "71 of 73 in place · $707k of $707k installed"
    );
}

// ------------------------------------------------------------------ visibility

#[test]
fn hiding_deselects_and_keeps_history() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    drag_x_handle(&mut s, 1.0, none());
    assert!(s.can_undo());
    s.perform(&Action::HideSelection).unwrap();
    assert!(s.engine().is_hidden(EntityId(1)));
    assert_eq!(s.selection(), None, "a hidden element can't stay selected");
    assert!(s.can_undo(), "hiding is a view change, not an edit");
    assert!(s.take_outbox().changes.visibility);
    // Clicking where it was no longer finds it.
    let at = screen(&s, center(&s, 1));
    click(&mut s, at);
    assert_ne!(s.selection(), Some(EntityId(1)));
    s.perform(&Action::ShowAll).unwrap();
    assert!(s.engine().hidden().is_empty());
}

#[test]
fn groups_hide_and_show_together() {
    let mut s = session();
    let g = s.create_group("Pair", None).unwrap();
    s.move_to_group(&[EntityId(1), EntityId(2)], Some(g))
        .unwrap();
    assert_eq!(s.group_visibility(g), Visibility::Shown);
    s.toggle_hidden(EntityId(2)).unwrap();
    assert_eq!(s.group_visibility(g), Visibility::Mixed);
    s.toggle_group_hidden(g).unwrap();
    assert_eq!(
        s.group_visibility(g),
        Visibility::Shown,
        "a mixed group shows all first"
    );
    s.toggle_group_hidden(g).unwrap();
    assert_eq!(s.group_visibility(g), Visibility::Hidden);
    let rows = describe::outline(s.engine());
    assert!(rows.iter().all(|r| match r {
        describe::OutlineRow::Entity { row, .. } => row.hidden,
        describe::OutlineRow::Group { visibility, .. } => *visibility == Visibility::Hidden,
    }));
    assert_eq!(
        s.key_action(
            "KeyH",
            Modifiers {
                shift: true,
                ..none()
            },
            false
        ),
        Some(Action::ShowAll)
    );
}

// ------------------------------------------------------------------ catalog, systems, scale

fn close_up(s: &mut Session) {
    s.dispatch(&Command::Camera {
        command: CameraCommand::LookAt {
            eye: DVec3::new(3.0, -5.0, 7.0),
            target: DVec3::new(0.3, 0.2, 2.0),
        },
    })
    .unwrap();
}

#[test]
fn axonometric_views_switch_and_snap_to_their_presets() {
    use crate::AxonometricPreset;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};
    let mut s = session();
    let vp = s.engine().viewport();
    let pivot_on_screen = |s: &Session| {
        let o = s.engine().observe();
        o.project_to_screen(o.pivot, &vp).unwrap()
    };
    let start = pivot_on_screen(&s);
    assert_eq!(
        s.key_action("KeyO", none(), false),
        Some(Action::ToggleAxonometric)
    );
    s.perform(&Action::ToggleAxonometric).unwrap();
    assert!(s.engine().observe().is_parallel());
    let at = pivot_on_screen(&s);
    assert!((at.0 - start.0).abs() < 1e-6 && (at.1 - start.1).abs() < 1e-6);
    for preset in AxonometricPreset::ALL {
        s.perform(&Action::Axonometric { preset }).unwrap();
        let o = s.engine().observe();
        assert!(o.is_parallel());
        let (heading, down) = match preset {
            AxonometricPreset::Isometric => ([FRAC_PI_4].as_slice(), (0.5f64).sqrt().atan()),
            AxonometricPreset::ThirtySixty => {
                ([FRAC_PI_6, FRAC_PI_2 - FRAC_PI_6].as_slice(), FRAC_PI_6)
            }
            AxonometricPreset::FortyFive => ([FRAC_PI_4].as_slice(), FRAC_PI_4),
        };
        // On one of the preset's headings (in any quadrant), looking down at its angle.
        let quadrant = o.yaw().rem_euclid(FRAC_PI_2);
        assert!(
            heading.iter().any(|h| (quadrant - h).abs() < 1e-9),
            "{preset:?}: heading {}",
            o.yaw().to_degrees()
        );
        assert!(
            (o.pitch() + down).abs() < 1e-9,
            "{preset:?}: pitch {}",
            o.pitch().to_degrees()
        );
        let at = pivot_on_screen(&s);
        assert!(
            (at.0 - start.0).abs() < 1e-6 && (at.1 - start.1).abs() < 1e-6,
            "{preset:?}: turned about the pivot"
        );
    }
    s.perform(&Action::ToggleAxonometric).unwrap();
    assert!(!s.engine().observe().is_parallel());
}

#[test]
fn the_terrain_is_picked_and_built_on() {
    let mut s = session();
    // A slope rising 1 m in 4 to the east, under and around A.
    let slope = basil_core::Terrain::from_fn([-20.0, -20.0], 1.0, 41, 41, |x, _| 0.25 * x);
    s.dispatch(&Command::SetTerrain {
        terrain: Some(slope.clone()),
    })
    .unwrap();
    assert!(
        s.take_outbox()
            .events
            .iter()
            .any(|e| matches!(e, Event::TerrainChanged { present: true }))
    );
    // A double-click on the slope pivots on its surface, not on the plane z = 0 under it.
    let spot = DVec3::new(6.0, 8.0, 0.25 * 6.0);
    let at = screen(&s, spot);
    s.input(&InputEvent::DoubleClick { x: at.0, y: at.1 })
        .unwrap();
    let pivot = s.engine().observe().pivot;
    assert!((pivot - spot).length() < 1e-6, "pivot {pivot:?}");
    // An element inserted on the slope stands upright with its base at the highest ground
    // under it: nothing sinks into the slope.
    s.perform(&Action::InsertAsset {
        asset: "hoarding".into(),
    })
    .unwrap();
    click(&mut s, at);
    let hoarding = s
        .engine()
        .scene()
        .entities()
        .iter()
        .find(|e| e.name.starts_with("Site hoarding"))
        .expect("placed")
        .clone();
    let b = hoarding.world_bounds();
    let ground: Vec<f64> = hoarding
        .world_corners()
        .iter()
        .filter_map(|c| slope.height_at(c.x, c.y))
        .collect();
    let highest = ground.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (b.min.z - highest).abs() < 1e-9,
        "base {} on {highest}",
        b.min.z
    );
    for c in hoarding.world_corners() {
        let g = slope.height_at(c.x, c.y).unwrap();
        assert!(c.z >= g - 1e-9, "corner {c:?} below ground {g}");
    }
}

#[test]
fn catalog_assets_arrive_described_and_resting_on_the_surface() {
    let mut s = session();
    close_up(&mut s);
    s.perform(&Action::InsertAsset {
        asset: "doorway".into(),
    })
    .unwrap();
    assert_eq!(s.inserting_asset().map(|a| a.id), Some("doorway"));
    let over = screen(&s, DVec3::new(0.27, 0.23, 2.0));
    click(&mut s, over);
    let door = s.engine().scene().get(EntityId(3)).unwrap().clone();
    assert_eq!(door.name, "Doorway 1");
    assert_eq!(door.size(), DVec3::new(1.0, 0.15, 2.2));
    assert_eq!(door.text(props::SYSTEM), Some("Architectural"));
    assert!(door.text(props::MATERIAL).unwrap().contains("door"));
    assert_eq!(
        door.properties.get(props::COST),
        Some(&PropertyValue::money(1450.0, "USD"))
    );
    assert!(door.appearance.is_some());
    assert!((door.world_bounds().min.z - 2.0).abs() < 1e-9, "on A's top");

    // A strut leans, and still rests on the surface by its lowest corner.
    s.perform(&Action::InsertAsset {
        asset: "strut".into(),
    })
    .unwrap();
    let over = screen(&s, DVec3::new(-0.3, -0.35, 2.0));
    click(&mut s, over);
    let strut = s.engine().scene().get(EntityId(4)).unwrap().clone();
    assert_eq!(strut.name, "Steel strut 1");
    assert!(
        strut.rotation.angle_between(glam::DQuat::IDENTITY) > 0.7,
        "leans 45°"
    );
    assert!((strut.world_bounds().min.z - 2.0).abs() < 1e-9);
    // The Insert key repeats the last asset; unknown assets are refused.
    s.perform(&Action::Insert).unwrap();
    assert_eq!(s.inserting_asset().map(|a| a.id), Some("strut"));
    assert!(
        s.perform(&Action::InsertAsset {
            asset: "warp-core".into()
        })
        .is_err()
    );
}

#[test]
fn systems_can_be_added_recolored_and_assigned() {
    let mut s = session();
    assert_eq!(s.systems().len(), 8, "the conventional systems");
    s.toggle_system_colors();
    let name = s.add_system("Fire protection", [0.9, 0.1, 0.1]).unwrap();
    assert_eq!(name, "Fire protection");
    assert_eq!(s.systems().len(), 9);
    assert_eq!(
        s.color_by().unwrap().colors.get("Fire protection"),
        Some(&[0.9, 0.1, 0.1]),
        "coloring by system picks it up"
    );
    // Same name, other case: recolors, keeps the spelling.
    assert_eq!(
        s.add_system("fire PROTECTION", [0.2, 0.2, 0.9]).unwrap(),
        "Fire protection"
    );
    assert_eq!(s.systems().len(), 9);
    assert_eq!(s.systems()[8].color, [0.2, 0.2, 0.9]);
    assert!(s.add_system("  ", [0.5; 3]).is_err());
    assert!(s.add_system("Data", [2.0, 0.0, 0.0]).is_err());

    // Add-and-assign is one step.
    let color = s.suggest_system_color();
    assert!(color.iter().all(|c| (0.0..=1.0).contains(c)));
    s.add_system_for(EntityId(1), "Sprinklers", color).unwrap();
    assert_eq!(
        s.engine()
            .scene()
            .get(EntityId(1))
            .unwrap()
            .text(props::SYSTEM),
        Some("Sprinklers")
    );
    assert_eq!(s.undo_label(), Some("Add system Sprinklers"));
    s.undo().unwrap();
    assert!(s.engine().scene().system("Sprinklers").is_none());
    assert_eq!(
        s.engine()
            .scene()
            .get(EntityId(1))
            .unwrap()
            .text(props::SYSTEM),
        None
    );
    s.set_system_color("hvac", [0.0, 0.0, 0.0]).unwrap();
    assert_eq!(s.engine().scene().system("HVAC").unwrap().color, [0.0; 3]);
    s.set_system(EntityId(2), Some("HVAC")).unwrap();
    s.set_system(EntityId(2), None).unwrap();
    assert_eq!(
        s.engine()
            .scene()
            .get(EntityId(2))
            .unwrap()
            .text(props::SYSTEM),
        None
    );
}

#[test]
fn scaling_changes_one_dimension_only() {
    let mut s = session();
    s.select(Some(EntityId(1)));
    s.set_tool(Tool::Scale);
    let g = s.gizmo().unwrap();
    let start = s.engine().scene().get(EntityId(1)).unwrap().pose();
    // The center is not a handle: dragging it orbits instead.
    let c = screen(&s, g.pose.origin);
    mv(&mut s, c, none());
    assert_eq!(s.cursor(), Cursor::Default);
    down(&mut s, c, none());
    assert!(!s.is_editing());
    mv(&mut s, (c.0 + 60.0, c.1 + 30.0), none());
    up(&mut s);
    assert_eq!(s.engine().scene().get(EntityId(1)).unwrap().pose(), start);
    // An arm stretches its own dimension and nothing else.
    s.select(None);
    s.select(Some(EntityId(1)));
    let g = s.gizmo().unwrap();
    let top = basil_core::Handle::Face {
        axis: Axis::Z,
        positive: true,
    };
    let (obs, vp) = (s.engine().observe(), s.engine().viewport());
    let grab = screen(&s, g.drag_point(top, &obs, &vp, 0.0).unwrap());
    let to = screen(&s, g.drag_point(top, &obs, &vp, 0.3 * g.length).unwrap());
    mv(&mut s, grab, none());
    down(&mut s, grab, none());
    mv(&mut s, to, none());
    up(&mut s);
    let after = s.engine().scene().get(EntityId(1)).unwrap().clone();
    assert!(after.size().z > start.size.z);
    assert_eq!(
        (after.size().x, after.size().y),
        (start.size.x, start.size.y)
    );
    assert!(
        after.world_bounds().min.z.abs() < 1e-9,
        "stretching the top keeps the bottom on the ground"
    );
}

#[test]
fn colorings_apply_in_every_mode() {
    let mut s = session();
    s.set_view_mode(ViewMode::Render);
    s.take_outbox();
    s.perform(&Action::SetColoring {
        coloring: Coloring::Status,
    })
    .unwrap();
    assert_eq!(s.coloring(), Some(Coloring::Status));
    assert_eq!(s.view_mode(), ViewMode::Render);
    assert!(s.take_outbox().changes.view);
    // B starts on day 10: two days in it's the work front, a month in it's simply in place.
    let palette = ColorBy::status();
    let color = |s: &mut Session, id: u32| {
        let f = s.frame();
        let i = s
            .engine()
            .scene()
            .entities()
            .iter()
            .position(|e| e.id == EntityId(id))
            .unwrap();
        f.boxes[i].color
    };
    s.dispatch(&Command::SetTime {
        time: Timestamp(12 * DAY),
    })
    .unwrap();
    assert_eq!(color(&mut s, 2), palette.colors[ColorBy::NEW]);
    s.dispatch(&Command::SetTime {
        time: Timestamp(40 * DAY),
    })
    .unwrap();
    assert_eq!(color(&mut s, 2), palette.colors[ColorBy::INSTALLED]);
    s.perform(&Action::SetColoring {
        coloring: Coloring::Systems,
    })
    .unwrap();
    assert_eq!(s.color_by().unwrap().key, props::SYSTEM);
    s.set_color_by(Some(ColorBy {
        key: "material".into(),
        ..ColorBy::status()
    }));
    assert_eq!(s.coloring(), None, "a custom palette is none of the three");
}

#[test]
fn command_d_duplicates_beside_the_original() {
    let mut s = session();
    s.link(EntityId(2), EntityId(1)).ok();
    s.select(Some(EntityId(1)));
    let cmd = Modifiers {
        meta: true,
        ..Modifiers::default()
    };
    let action = s.key_action("KeyD", cmd, false);
    assert_eq!(action, Some(Action::DuplicateSelection));
    assert_eq!(
        s.key_action(
            "KeyD",
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
            false
        ),
        Some(Action::DuplicateSelection),
        "Ctrl+D elsewhere"
    );
    assert_eq!(
        s.key_action("KeyD", cmd, true),
        None,
        "holding it doesn't repeat"
    );
    s.perform(&action.unwrap()).unwrap();
    let a = s.engine().scene().get(EntityId(1)).unwrap().clone();
    let copy = s.engine().scene().get(EntityId(3)).unwrap().clone();
    assert_eq!(copy.name, "A 2");
    assert_eq!(s.selection(), Some(EntityId(3)), "the copy is selected");
    assert_eq!(
        (copy.size(), copy.properties.clone()),
        (a.size(), a.properties.clone())
    );
    assert_eq!(copy.predecessors, a.predecessors, "same install logic");
    // Flush beside it: screen-right is +X from this camera, A is 2 m wide.
    assert!((copy.origin - (a.origin + DVec3::X * 2.0)).length() < 1e-9);
    // Again: a row ("A 3"), from the copy.
    s.perform(&Action::DuplicateSelection).unwrap();
    assert_eq!(s.engine().scene().get(EntityId(4)).unwrap().name, "A 3");
    assert_eq!(s.undo_label(), Some("Duplicate A 2"));
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.engine().scene().len(), 2);
}

#[test]
fn every_sample_element_has_a_type_and_types_are_editable() {
    let project = basil_sample::reference_project(DVec3::ZERO);
    for e in &project.entities {
        assert_ne!(Kind::of(e), Kind::Generic, "{} has no type", e.name);
    }
    let kind_of = |name: &str| {
        Kind::of(
            project
                .entities
                .iter()
                .find(|e| e.name == name)
                .expect(name),
        )
    };
    assert_eq!(kind_of("Column A1"), Kind::Column);
    assert_eq!(kind_of("Supply air main"), Kind::Duct);
    assert_eq!(kind_of("Tower crane jib"), Kind::Crane);

    let mut s = session();
    let kind = |s: &Session| Kind::of(s.engine().scene().get(EntityId(1)).unwrap());
    assert_eq!(kind(&s), Kind::Generic);
    s.set_kind(EntityId(1), Kind::Beam).unwrap();
    assert_eq!(kind(&s), Kind::Beam);
    let rows = describe::entity_list(s.engine());
    assert_eq!(
        rows.iter().find(|r| r.id == EntityId(1)).unwrap().kind,
        Kind::Beam
    );
    s.set_kind(EntityId(1), Kind::Generic).unwrap();
    assert!(
        !s.engine()
            .scene()
            .get(EntityId(1))
            .unwrap()
            .properties
            .contains_key(props::TYPE),
        "Generic clears the property"
    );
    s.undo().unwrap();
    assert_eq!(kind(&s), Kind::Beam, "each change is one undo step");
    s.undo().unwrap();
    assert_eq!(kind(&s), Kind::Generic);
}
