//! Exercise the same café paths through serialized commands and session history.
#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a failed observation fails the test")]

use basil_core::{Command, Engine, EntityId, EntityPose, Event, Route, RouteSide};
use basil_sample::{SURVEY_OFFSET, cafe_project};
use basil_session::{Action, Session};
use glam::DVec3;

const WASTE: EntityId = EntityId(5);
const TRAY: EntityId = EntityId(6);
const SINK: EntityId = EntityId(8);
const OUTLET: EntityId = EntityId(9);

fn cafe(offset: DVec3) -> Session {
    let mut s = Session::new();
    let project = cafe_project(offset);
    s.dispatch(&Command::UpsertGroups {
        groups: project.groups,
    })
    .unwrap();
    s.dispatch(&Command::UpsertEntities {
        entities: project.entities,
    })
    .unwrap();
    s
}

fn path(engine: &Engine, id: EntityId) -> &Route {
    engine.scene().get(id).unwrap().route.as_deref().unwrap()
}

#[test]
fn serialized_bend_edit_is_one_undoable_change_at_both_offsets() {
    for offset in [DVec3::ZERO, SURVEY_OFFSET] {
        let mut s = cafe(offset);
        let before = s.engine().scene().clone();
        for (id, source, target) in [(WASTE, 3, SINK), (TRAY, 4, OUTLET)] {
            let route = path(s.engine(), id);
            assert_eq!(route.start.attach.unwrap().entity, EntityId(source));
            assert_eq!(route.end.attach.unwrap().entity, target);
            assert_eq!(route.bends, [DVec3::ZERO]);
            assert!((route.start.point.distance(route.end.point) - 1.2).abs() < 1e-12);
        }
        let mut route = path(s.engine(), WASTE).clone();
        route.bends[0].x = 0.25;
        let cmd = Command::SetRoute {
            id: WASTE,
            route: Some(route.clone()),
        };
        let wire = serde_json::to_string(&cmd).unwrap();
        let replay = serde_json::from_str::<Command>(&wire).unwrap();
        assert_eq!(cmd, replay);
        s.edit("Move bend", &[replay]).unwrap();
        let mut expected = before.clone();
        expected.get_mut(WASTE).unwrap().route = Some(Box::new(route));
        assert_eq!(s.engine().scene(), &expected);
        assert!(s.undo().unwrap());
        assert_eq!(s.engine().scene(), &before);
        assert!(!s.can_undo());
        assert!(s.redo().unwrap());
        assert_eq!(s.engine().scene(), &expected);
        assert!(s.dispatch(&cmd).unwrap().is_empty());
        let clear = Command::SetRoute {
            id: WASTE,
            route: None,
        };
        assert_eq!(
            s.dispatch(&clear).unwrap(),
            [Event::EntitiesChanged { ids: vec![WASTE] }]
        );
        let run = s.engine().scene().get(WASTE).unwrap();
        let legacy = serde_json::to_value(run).unwrap();
        assert!(legacy.get("route").is_none());
        assert_eq!(
            serde_json::from_value::<basil_core::Entity>(legacy).unwrap(),
            *run
        );
        assert!(s.dispatch(&clear).unwrap().is_empty());
    }
}

fn perform(s: &mut Session, action: &Action) {
    let wire = serde_json::to_string(action).unwrap();
    s.perform(&serde_json::from_str(&wire).unwrap()).unwrap();
}

#[test]
fn bend_tool_changes_bounds_and_picking_with_one_history_step() {
    use basil_core::{CameraCommand, Ray};
    for offset in [DVec3::ZERO, SURVEY_OFFSET] {
        let mut s = cafe(offset);
        s.set_viewport(1200., 800.).unwrap();
        s.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: offset + DVec3::new(2.3, -5.5, 6.7),
                target: offset + DVec3::new(0., 0., 1.1),
            },
        })
        .unwrap();
        let before = s.engine().scene().clone();
        s.select(Some(WASTE));
        let dest = offset + DVec3::new(-0.7, 0.8, 1.2);
        let (x, y) = s
            .engine()
            .observe()
            .project_to_screen(dest, &s.engine().viewport())
            .unwrap();
        let click = Action::RouteClick {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        perform(&mut s, &Action::MoveRouteBend { index: 0 });
        perform(&mut s, &click);
        let run = s.engine().scene().get(WASTE).unwrap();
        assert_eq!(run.solids().count(), 2);
        assert!(run.world_bounds().max.x > dest.x);
        let above = |x| Ray::new(offset + DVec3::new(x, 1.1, 4.), -DVec3::Z);
        assert!(run.intersect_ray(&above(-0.95)).is_some());
        assert!(run.intersect_ray(&above(-1.2)).is_none());
        let after = s.engine().scene().clone();
        assert!(s.undo().unwrap());
        assert_eq!(s.engine().scene(), &before);
        assert!(!s.can_undo());
        assert!(s.redo().unwrap());
        assert_eq!(s.engine().scene(), &after);
        perform(&mut s, &Action::SketchRoute);
        perform(&mut s, &Action::ClearSelection);
        assert!(s.route_tool().is_none());
        assert_eq!(s.engine().scene(), &after);
        perform(&mut s, &Action::MoveRouteBend { index: 0 });
        assert!(s.undo().unwrap());
        assert!(s.perform(&click).is_err());
        assert_eq!(s.engine().scene(), &before);
    }
}

#[test]
fn invalid_routes_reject_the_whole_edit() {
    let mut s = cafe(DVec3::ZERO);
    let before = s.engine().scene().clone();
    let base = path(s.engine(), WASTE).clone();
    assert!(
        s.dispatch(&Command::SetRoute {
            id: EntityId(99),
            route: Some(base.clone())
        })
        .is_err()
    );
    for i in 0..5 {
        let mut bad = base.clone();
        match i {
            0 => bad.start.point.x = f64::NAN,
            1 => bad.bends[0].y = f64::INFINITY,
            2 => bad.end.attach.as_mut().unwrap().at.z = f64::NEG_INFINITY,
            3 => bad.end.attach.as_mut().unwrap().entity = WASTE,
            _ => bad.end.attach.as_mut().unwrap().entity = EntityId(99),
        }
        let mut run = before.get(WASTE).unwrap().clone();
        run.route = Some(Box::new(bad.clone()));
        let mut other = before.get(TRAY).unwrap().clone();
        other.name = "Must not change".into();
        for cmd in [
            Command::SetRoute {
                id: WASTE,
                route: Some(bad),
            },
            Command::UpsertEntities {
                entities: vec![other, run],
            },
        ] {
            assert!(s.dispatch(&cmd).is_err());
            assert_eq!(s.engine().scene(), &before);
        }
    }
}

#[test]
fn deletion_keeps_intent_and_new_parts_do_not_take_the_missing_id() {
    let mut s = cafe(DVec3::ZERO);
    let mut route = path(s.engine(), TRAY).clone();
    s.edit(
        "Remove outlet",
        &[Command::RemoveEntities { ids: vec![OUTLET] }],
    )
    .unwrap();
    assert_eq!(path(s.engine(), TRAY), &route);
    s.select(Some(SINK));
    assert_ne!(s.duplicate_selection().unwrap().unwrap(), OUTLET);
    assert!(s.undo().unwrap());
    route.bends.push(DVec3::new(0.1, -0.3, 0.0));
    s.edit(
        "Edit tray",
        &[Command::SetRoute {
            id: TRAY,
            route: Some(route.clone()),
        }],
    )
    .unwrap();
    assert_eq!(path(s.engine(), TRAY), &route);
    assert!(s.undo().unwrap());
    assert!(s.undo().unwrap());
    assert_eq!(s.engine().scene().get(OUTLET).unwrap().name, "Power outlet");
    assert_eq!(path(s.engine(), TRAY).end.attach.unwrap().entity, OUTLET);
    s.edit("Remove run", &[Command::RemoveEntities { ids: vec![TRAY] }])
        .unwrap();
    assert!(s.engine().scene().get(TRAY).is_none());
    assert!(s.undo().unwrap());
    assert_eq!(path(s.engine(), TRAY).end, route.end);
}

#[test]
fn undo_restores_a_route_even_when_its_component_is_still_missing() {
    for remove in [
        Command::RemoveEntities { ids: vec![TRAY] },
        Command::SetRoute {
            id: TRAY,
            route: None,
        },
    ] {
        let mut s = cafe(DVec3::ZERO);
        s.edit(
            "Delete outlet",
            &[Command::RemoveEntities { ids: vec![OUTLET] }],
        )
        .unwrap();
        let missing = s.engine().scene().broken_connections();
        assert_eq!(missing.len(), 1);
        let tray = s.engine().scene().get(TRAY).unwrap().clone();
        s.edit("Remove route", &[remove]).unwrap();
        assert!(s.engine().scene().broken_connections().is_empty());
        // A regular insertion or an inaccurate restore cannot create the missing reference.
        for command in [
            Command::UpsertEntities {
                entities: vec![tray.clone()],
            },
            Command::RestoreEntities {
                entities: vec![tray],
                missing: vec![SINK],
                groups: None,
            },
        ] {
            assert!(s.dispatch(&command).is_err());
            assert!(s.engine().scene().broken_connections().is_empty());
        }
        assert!(s.undo().unwrap());
        assert_eq!(s.engine().scene().broken_connections(), missing);
        assert!(s.undo().unwrap());
        assert!(s.engine().scene().broken_connections().is_empty());
        assert!(s.redo().unwrap());
        assert_eq!(s.engine().scene().broken_connections(), missing);
    }
}

#[test]
fn project_tolerance_is_serializable_undoable_and_independent() {
    let mut s = cafe(SURVEY_OFFSET);
    let baseline = s.engine().scene().clone();
    let other = cafe(DVec3::ZERO);
    let legacy = serde_json::to_value(&baseline).unwrap();
    assert!(legacy.get("connection_tolerance").is_none());
    let restored: basil_core::Scene = serde_json::from_value(legacy).unwrap();
    assert_eq!(restored.connection_tolerance(), 0.0);
    for metres in [-0.1, f64::NAN, f64::INFINITY] {
        assert!(
            s.dispatch(&Command::SetConnectionTolerance { metres })
                .is_err()
        );
        assert_eq!(s.engine().scene(), &baseline);
    }
    let change = Command::SetConnectionTolerance { metres: 0.005 };
    s.edit("Change gap limit", std::slice::from_ref(&change))
        .unwrap();
    assert!(s.dispatch(&change).unwrap().is_empty());
    assert_eq!(s.engine().scene().connection_tolerance(), 0.005);
    assert_eq!(other.engine().scene().connection_tolerance(), 0.0);
    let mut saved = serde_json::to_value(s.engine().scene()).unwrap();
    let restored: basil_core::Scene = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(restored.connection_tolerance(), 0.005);
    saved["connection_tolerance"] = serde_json::json!(-1.0);
    assert!(serde_json::from_value::<basil_core::Scene>(saved).is_err());
    assert!(s.undo().unwrap());
    assert_eq!(s.engine().scene(), &baseline);
    assert!(s.redo().unwrap());
    assert_eq!(s.engine().scene().connection_tolerance(), 0.005);
    assert_eq!(s.engine().scene().entities(), baseline.entities());
}

#[test]
fn repair_preserves_the_rest_of_the_scene_and_handles_rotated_contacts() {
    for offset in [DVec3::ZERO, SURVEY_OFFSET] {
        let mut s = cafe(offset);
        s.set_viewport(1200., 800.).unwrap();
        let mut pose = s.engine().scene().get(WASTE).unwrap().pose();
        pose.rotation = glam::DQuat::from_rotation_z(0.7);
        let mut drain = s.engine().scene().get(EntityId(3)).unwrap().pose();
        drain.rotation = glam::DQuat::from_rotation_z(-0.4);
        s.edit(
            "Rotate services",
            &[Command::SetPoses {
                poses: vec![
                    EntityPose { id: WASTE, pose },
                    EntityPose {
                        id: EntityId(3),
                        pose: drain,
                    },
                ],
            }],
        )
        .unwrap();
        let before = s.engine().scene().clone();
        let warnings = s.broken_connections().to_vec();
        assert_eq!(warnings.len(), 2);
        let preview = Action::PreviewRouteRepair {
            run: WASTE,
            side: RouteSide::Start,
        };
        perform(&mut s, &preview);
        assert_eq!(s.selection(), Some(WASTE));
        assert_eq!(s.engine().scene(), &before);
        perform(&mut s, &Action::CancelRoute);
        assert!(s.perform(&Action::ReconnectRoute).is_err());
        assert_eq!(s.broken_connections(), warnings);
        perform(&mut s, &preview);
        perform(&mut s, &Action::ReconnectRoute);
        let after = s.engine().scene().clone();
        let mut expected = before.clone();
        expected
            .get_mut(WASTE)
            .unwrap()
            .route
            .as_mut()
            .unwrap()
            .start
            .point = path(s.engine(), WASTE).start.point;
        assert_eq!(after, expected);
        assert_eq!(s.broken_connections(), &warnings[1..]);
        assert!(s.perform(&preview).is_err());
        assert!(s.undo().unwrap());
        assert_eq!(s.engine().scene(), &before);
        assert_eq!(s.broken_connections(), warnings);
        assert!(s.redo().unwrap());
        assert_eq!(s.engine().scene(), &after);
        assert_eq!(s.broken_connections(), &warnings[1..]);
    }
}

#[test]
fn missing_or_stale_targets_cannot_be_reconnected() {
    let mut s = cafe(DVec3::ZERO);
    s.set_viewport(1200., 800.).unwrap();
    let preview = Action::PreviewRouteRepair {
        run: TRAY,
        side: RouteSide::End,
    };
    s.dispatch(&Command::MoveEntities {
        ids: vec![OUTLET],
        delta: DVec3::X,
    })
    .unwrap();
    perform(&mut s, &preview);
    s.dispatch(&Command::SetConnectionTolerance { metres: 1. })
        .unwrap();
    assert!(s.broken_connections().is_empty());
    assert!(s.perform(&Action::ReconnectRoute).is_err());
    s.dispatch(&Command::RemoveEntities { ids: vec![OUTLET] })
        .unwrap();
    let before = s.engine().scene().clone();
    perform(&mut s, &preview);
    assert!(s.perform(&Action::ReconnectRoute).is_err());
    assert_eq!(s.broken_connections()[0].gap, None);
    assert_eq!(s.engine().scene(), &before);
    assert!(!s.can_undo());
}

#[test]
fn reading_breaks_leaves_repair_undo_and_redo_intact() {
    let mut s = cafe(DVec3::ZERO);
    s.edit(
        "Move sink",
        &[Command::MoveEntities {
            ids: vec![SINK],
            delta: DVec3::X,
        }],
    )
    .unwrap();
    let breaks = s.engine().scene().broken_connections();
    assert_eq!(breaks.len(), 1);
    let mut route = path(s.engine(), WASTE).clone();
    route.end.point += DVec3::X;
    s.edit(
        "Repair waste",
        &[Command::SetRoute {
            id: WASTE,
            route: Some(route),
        }],
    )
    .unwrap();
    assert!(s.engine().scene().broken_connections().is_empty());
    assert!(s.undo().unwrap());
    assert_eq!(s.engine().scene().broken_connections(), breaks);
    assert_eq!(s.undo_label(), Some("Move sink"));
    assert_eq!(s.redo_label(), Some("Repair waste"));
    assert!(s.redo().unwrap());
    assert!(s.engine().scene().broken_connections().is_empty());
}
