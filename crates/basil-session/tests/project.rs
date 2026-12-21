#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "invalid snapshots fail the test")]

use basil_core::{Command, EntityId, RouteSide};
use basil_sample::{SURVEY_OFFSET, cafe_project, reference_project};
use basil_session::{
    Action, Session,
    project::{load, save},
};
use glam::DVec3;
use serde_json::Value;

fn session(project: basil_sample::Project) -> Session {
    let mut s = Session::new();
    for cmd in [
        Command::SetGroups {
            groups: project.groups,
        },
        Command::UpsertEntities {
            entities: project.entities,
        },
        Command::SetTerrain {
            terrain: Some(project.terrain),
        },
    ] {
        s.dispatch(&cmd).unwrap();
    }
    s
}

fn round_trip(s: &Session) {
    let bytes = save(s).unwrap();
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc.as_object().unwrap().len(), 2);
    assert_eq!(doc["version"], 1);
    let scene = serde_json::to_vec(s.engine().scene()).unwrap();
    assert_eq!(
        doc["scene"],
        serde_json::from_slice::<Value>(&scene).unwrap()
    );
    let restored = load(&bytes).unwrap();
    assert_eq!(restored.engine().scene(), s.engine().scene());
    assert_eq!(restored.broken_connections(), s.broken_connections());
    assert!(!restored.can_undo());
    assert!(restored.route_tool().is_none());
    assert_eq!(restored.selection(), None);
}

#[test]
fn cafe_reopens_intact_then_with_one_repair_and_one_outstanding_warning() {
    for offset in [DVec3::ZERO, SURVEY_OFFSET] {
        let mut s = session(cafe_project(offset));
        s.dispatch(&Command::SetConnectionTolerance { metres: 0.005 })
            .unwrap();
        assert!(s.broken_connections().is_empty());
        round_trip(&s);
        s.edit(
            "Move counter",
            &[Command::MoveEntities {
                ids: vec![EntityId(7), EntityId(8), EntityId(9)],
                delta: DVec3::X,
            }],
        )
        .unwrap();
        let mut route = *s
            .engine()
            .scene()
            .get(EntityId(5))
            .unwrap()
            .route
            .clone()
            .unwrap();
        route.bends.push(DVec3::X * 0.8);
        s.edit(
            "Add bend",
            &[Command::SetRoute {
                id: EntityId(5),
                route: Some(route),
            }],
        )
        .unwrap();
        assert_eq!(s.broken_connections().len(), 2);
        let preview = |run| Action::PreviewRouteRepair {
            run: EntityId(run),
            side: RouteSide::End,
        };
        s.perform(&preview(5)).unwrap();
        s.perform(&Action::ReconnectRoute).unwrap();
        s.perform(&preview(6)).unwrap();
        assert_eq!(s.broken_connections().len(), 1);
        assert_eq!(s.broken_connections()[0].run, EntityId(6));
        round_trip(&s);
        s.dispatch(&Command::RemoveEntities {
            ids: vec![EntityId(9)],
        })
        .unwrap();
        assert_eq!(s.broken_connections()[0].gap, None);
        round_trip(&s);
    }
}

#[test]
fn route_free_sample_and_unsupported_or_inconsistent_files() {
    let s = session(reference_project(DVec3::ZERO));
    round_trip(&s);
    assert!(
        load(br#"{"version":2,"scene":false}"#)
            .err()
            .unwrap()
            .contains("version 2")
    );
    assert!(load(br#"{"scene":{}}"#).is_err());
    let mut doc: Value = serde_json::from_slice(&save(&s).unwrap()).unwrap();
    assert!(doc["scene"].get("connection_tolerance").is_none());
    let entities = doc["scene"]["entities"].as_array_mut().unwrap();
    assert!(entities.iter().all(|e| e.get("route").is_none()));
    entities.push(entities[0].clone());
    assert!(load(&serde_json::to_vec(&doc).unwrap()).is_err());
}
