//! Exercise the same café paths through serialized commands and session history.
#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a failed observation fails the test")]

use basil_core::{Command, Engine, EntityId, Event, Route};
use basil_sample::{SURVEY_OFFSET, cafe_project};
use basil_session::Session;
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
