//! Files from other tools become a project of their own, or join the one that is open.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::{
    Command, Entity, EntityId, Group, GroupId, ImportIssue, ImportReport, ImportedModel, Lifespan,
    PropertyValue, Timestamp, props,
};
use basil_session::{Session, import, project};
use glam::DVec3;

const TODAY: Timestamp = Timestamp(1_790_000_000);

/// A building with a storey, two walls on it and the air in its room, far from the origin.
fn model() -> ImportedModel {
    let group = |id, name: &str, parent| Group {
        id: GroupId(id),
        name: name.into(),
        parent,
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    };
    let part = |id, name: &str, x| Entity {
        group: Some(GroupId(2)),
        lifespan: Lifespan::from(TODAY),
        ..Entity::boxed(
            id,
            name,
            DVec3::new(500.0 + x, 0.0, 1.5),
            DVec3::new(0.2, 4.0, 3.0),
            [0.8; 3],
        )
    };
    let mut room = part(3, "Room", 50.0);
    room.group = None;
    ImportedModel {
        groups: vec![
            group(1, "House", None),
            group(2, "Ground", Some(GroupId(1))),
        ],
        entities: vec![part(1, "East wall", 2.0), part(2, "West wall", -2.0), room],
        hidden: vec![EntityId(3)],
        report: ImportReport::default(),
    }
}

/// A slab from March to June, in a group.
fn slab_project() -> Session {
    let mut session = Session::new();
    let mut slab = Entity::boxed(7, "Slab", DVec3::ZERO, DVec3::splat(4.0), [0.5; 3]);
    slab.group = Some(GroupId(4));
    slab.lifespan = Lifespan {
        start: Some(Timestamp(1_780_000_000)),
        end: Some(Timestamp(1_785_000_000)),
    };
    for command in [
        Command::UpsertGroups {
            groups: vec![Group {
                id: GroupId(4),
                name: "Ground".into(),
                parent: None,
                elevation: None,
                predecessors: vec![],
                note: String::new(),
            }],
        },
        Command::UpsertEntities {
            entities: vec![slab],
        },
    ] {
        session.dispatch(&command).unwrap();
    }
    session.mark_saved();
    session
}

/// Each group's name, after those it is in.
fn path(session: &Session, group: Option<GroupId>) -> Vec<String> {
    let scene = session.engine().scene();
    let mut path = Vec::new();
    let mut next = group;
    while let Some(group) = next.and_then(|id| scene.groups().iter().find(|g| g.id == id)) {
        path.insert(0, group.name.clone());
        next = group.parent;
    }
    path
}

#[test]
fn an_opened_model_replaces_the_project_and_shows_the_day_it_is_installed() {
    let mut session = slab_project();
    session.edit("Clear", &[Command::ClearScene]).unwrap();
    session.open(&import::project(model()).unwrap()).unwrap();

    let expected = model();
    let scene = session.engine().scene();
    assert_eq!(scene.entities(), expected.entities);
    assert_eq!(scene.groups(), expected.groups);
    assert_eq!(
        session
            .engine()
            .hidden()
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        expected.hidden
    );
    assert_eq!(session.engine().time(), TODAY);
    assert!(!session.can_undo());
    assert!(!session.has_unsaved_changes());
    // The hidden room is far to the east, and isn't in the frame.
    let middle = session.engine().observe().pivot;
    assert!((middle.x - 500.0).abs() < 1.0, "{middle}");
}

#[test]
fn an_imported_model_joins_the_project_as_one_step() {
    let mut session = slab_project();
    let before = session.engine().scene().clone();
    session.import("House.ifc", model()).unwrap();

    let scene = session.engine().scene();
    assert_eq!(scene.get(EntityId(7)), before.get(EntityId(7)));
    let parts: Vec<_> = scene
        .entities()
        .iter()
        .filter(|e| e.id != EntityId(7))
        .map(|e| {
            (
                e.name.as_str(),
                path(&session, e.group),
                session.engine().is_hidden(e.id),
            )
        })
        .collect();
    let house = ["House.ifc", "House", "Ground"].map(String::from);
    assert_eq!(
        parts,
        [
            ("East wall", house.to_vec(), false),
            ("West wall", house.to_vec(), false),
            ("Room", vec!["House.ifc".to_string()], true),
        ]
    );
    let after = scene.clone();
    assert!(session.has_unsaved_changes());
    assert_eq!(session.undo_label(), Some("Import House.ifc"));
    // It is in view, without its hidden room.
    let middle = session.engine().observe().pivot;
    assert!((middle.x - 500.0).abs() < 1.0, "{middle}");

    assert!(session.undo().unwrap());
    assert_eq!(*session.engine().scene(), before);
    assert!(!session.can_undo());
    assert!(session.redo().unwrap());
    assert_eq!(*session.engine().scene(), after);
    // The room is still hidden.
    assert_eq!(session.engine().hidden().len(), 1);
}

#[test]
fn a_file_can_be_imported_twice() {
    let mut session = slab_project();
    session.import("House.ifc", model()).unwrap();
    session.import("House.ifc", model()).unwrap();
    let scene = session.engine().scene();
    assert_eq!(scene.len(), 7);
    let mut ids: Vec<_> = scene.entities().iter().map(|e| e.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 7);
}

#[test]
fn a_model_that_does_not_fit_leaves_the_project_as_it_was() {
    let mut session = slab_project();
    let last = Entity::boxed(u32::MAX - 1, "Last", DVec3::ZERO, DVec3::ONE, [0.5; 3]);
    let entities = vec![last];
    session
        .dispatch(&Command::UpsertEntities { entities })
        .unwrap();
    let before = session.engine().scene().clone();
    assert!(session.import("House.ifc", model()).is_err());
    assert_eq!(*session.engine().scene(), before);
    assert!(!session.can_undo());
}

#[test]
fn imported_elements_are_there_from_the_first_day() {
    assert_eq!(slab_project().first_day(), Timestamp(1_780_000_000));
    let mut empty = Session::new();
    empty.dispatch(&Command::SetTime { time: TODAY }).unwrap();
    assert_eq!(empty.first_day(), TODAY);
}

#[test]
fn a_summary_says_what_became_of_every_product() {
    let issue = |name: &str, reason: &str| ImportIssue {
        global_id: "0Turned000000000000000".into(),
        name: name.into(),
        reason: reason.into(),
    };
    let mut model = model();
    assert_eq!(import::summary(&model), "3 elements");
    assert!(import::details(&model.report).is_empty());
    model.entities.truncate(1);
    model.report = ImportReport {
        products: 9,
        not_parts: 2,
        without_shape: 3,
        failed: vec![
            issue("Beam", "its shape couldn't be read"),
            issue("Beam", "its shape couldn't be read"),
        ],
        incomplete: vec![issue("Door", "a piece of its shape couldn't be read")],
        skipped_properties: 1626,
    };
    assert_eq!(
        import::summary(&model),
        "1 element · 3 without a shape · 2 couldn't be read · 1 incomplete"
    );
    assert_eq!(
        import::details(&model.report),
        [
            "Beam (2 of them): its shape couldn't be read",
            "Door: a piece of its shape couldn't be read",
            "1626 properties or materials are of a kind Basil can't read yet",
        ]
    );
}

#[test]
fn rooms_start_hidden_again_when_a_saved_project_opens() {
    let mut model = model();
    let room = &mut model.entities[2];
    let space = PropertyValue::text(props::types::SPACE);
    room.properties.insert(props::TYPE.into(), space);
    let saved = project::save(&import::project(model).unwrap()).unwrap();

    let mut session = Session::new();
    session.open(&project::load(&saved).unwrap()).unwrap();
    let hidden: Vec<_> = session.engine().hidden().iter().copied().collect();
    assert_eq!(hidden, [EntityId(3)]);
    assert!(!session.has_unsaved_changes());
}
