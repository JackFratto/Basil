#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "invalid snapshots fail the test")]

use basil_core::{Command, EntityId, RouteSide, Timestamp};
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
    assert_eq!(doc.as_object().unwrap().len(), 3);
    assert_eq!(doc["version"], 4);
    assert_eq!(doc["shapes"], serde_json::json!([]));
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
        load(br#"{"version":5,"scene":false}"#)
            .err()
            .unwrap()
            .contains("version 5")
    );
    assert!(load(br#"{"scene":{}}"#).is_err());
    // A file from before there was a title block or a note opens with neither.
    let mut old: Value = serde_json::from_slice(&save(&s).unwrap()).unwrap();
    old["version"] = 3.into();
    old["scene"].as_object_mut().unwrap().remove("info");
    let old = load(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(
        old.engine().scene().info(),
        &basil_core::ProjectInfo::default()
    );
    assert_eq!(old.engine().scene().groups(), s.engine().scene().groups());
    let mut doc: Value = serde_json::from_slice(&save(&s).unwrap()).unwrap();
    assert!(doc["scene"].get("connection_tolerance").is_none());
    let entities = doc["scene"]["entities"].as_array_mut().unwrap();
    assert!(entities.iter().all(|e| e.get("route").is_none()));
    entities.push(entities[0].clone());
    assert!(load(&serde_json::to_vec(&doc).unwrap()).is_err());
}

#[test]
fn opening_replaces_the_project_and_keeps_the_view_settings() {
    let mut s = session(reference_project(DVec3::ZERO));
    s.set_viewport(900., 600.).unwrap();
    s.set_show_grid(true);
    s.set_schedule_range(Some((Timestamp(0), Timestamp(10))));
    let first = s.engine().scene().entities()[0].id;
    s.edit(
        "Move",
        &[Command::MoveEntities {
            ids: vec![first],
            delta: DVec3::X,
        }],
    )
    .unwrap();
    s.dispatch(&Command::SetHidden {
        ids: vec![first],
        hidden: true,
    })
    .unwrap();
    s.select(Some(s.engine().scene().entities()[1].id));
    s.set_playing(true).unwrap();
    assert!(s.can_undo());

    let mut cafe = session(cafe_project(DVec3::ZERO));
    cafe.dispatch(&Command::SetConnectionTolerance { metres: 0.005 })
        .unwrap();
    let opened = load(&save(&cafe).unwrap()).unwrap();
    s.open(&opened).unwrap();
    assert_eq!(s.engine().scene(), cafe.engine().scene());
    assert!(!s.can_undo() && !s.can_redo() && !s.is_playing());
    assert!(s.selected().is_empty() && s.engine().hidden().is_empty());
    assert_eq!(s.schedule_range(), cafe.schedule_range());
    assert_eq!(s.engine().time(), cafe.schedule_range().unwrap().1);
    assert_eq!(s.engine().viewport().width, 900.);
    assert!(s.show_grid());
    assert!(!s.has_unsaved_changes());
}

#[test]
fn unsaved_changes_follow_edits_undo_and_saving() {
    let mut s = Session::new();
    assert!(!s.has_unsaved_changes());
    s.open(&session(cafe_project(DVec3::ZERO))).unwrap();
    assert!(!s.has_unsaved_changes());
    s.edit(
        "Move",
        &[Command::MoveEntities {
            ids: vec![EntityId(8)],
            delta: DVec3::X,
        }],
    )
    .unwrap();
    assert!(s.has_unsaved_changes());
    s.undo().unwrap();
    assert!(!s.has_unsaved_changes());
    s.redo().unwrap();
    s.mark_saved();
    assert!(!s.has_unsaved_changes());
    s.undo().unwrap();
    assert!(s.has_unsaved_changes());
    // Looking around is not a change to the project.
    s.redo().unwrap();
    s.dispatch(&Command::FrameAll).unwrap();
    s.select(Some(EntityId(8)));
    assert!(!s.has_unsaved_changes());
}

#[test]
fn opening_an_empty_project_over_an_emptied_one_clears_history() {
    let mut s = Session::new();
    let part = session(cafe_project(DVec3::ZERO))
        .engine()
        .scene()
        .entities()[0]
        .clone();
    let part = basil_core::Entity {
        group: None,
        ..part
    };
    s.dispatch(&Command::UpsertEntities {
        entities: vec![part.clone()],
    })
    .unwrap();
    s.edit("Delete", &[Command::RemoveEntities { ids: vec![part.id] }])
        .unwrap();
    assert!(s.can_undo() && s.engine().scene().is_empty());
    s.open(&Session::new()).unwrap();
    assert!(!s.can_undo());
}
