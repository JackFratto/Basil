//! What a project file keeps, and that files from older versions still open.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a panic is a failed test"
)]

use basil_core::{
    Appearance, Attachment, Command, Edge, Entity, EntityId, Geometry, Group, GroupId, Lifespan,
    Mesh, Outlines, Predecessor, PropertyValue, Rim, Route, RouteEnd, System, Terrain, Timestamp,
    props,
};
use basil_session::Session;
use basil_session::project::{load, save};
use glam::{DQuat, DVec3};
use proptest::prelude::*;
use serde_json::{Value, json};

/// Written by the last build that wrote version 1, from [`everything`].
const VERSION_1: &[u8] = include_bytes!("data/version-1.json");
/// The same, for version 2.
const VERSION_2: &[u8] = include_bytes!("data/version-2.json");

fn wedge(length: f32) -> Mesh {
    let x = length * 0.5;
    Mesh::new(
        vec![[-x, -0.1, -1.5], [x, -0.1, -1.5], [x, 0.1, 1.5]],
        vec![[0, 1, 2]],
    )
    .unwrap()
}

fn session(commands: &[Command]) -> Session {
    let mut session = Session::new();
    for command in commands {
        session.dispatch(command).unwrap();
    }
    session
}

/// One of each thing a project can hold: two walls of one shape and one of another, a counter
/// with a pipe attached to it, dates, links, groups, systems, terrain and a tolerance.
fn everything() -> Session {
    let at = |x: f64| DVec3::new(500_000.25 + x, 4_200_000.5, 12.1);
    let wall = |id, x, length| Entity {
        geometry: Geometry::Mesh(wedge(length)),
        rotation: DQuat::from_rotation_z(0.3),
        group: Some(GroupId(2)),
        lifespan: Lifespan::from(Timestamp(1_750_000_000)),
        ..Entity::boxed(id, format!("Wall {id}"), at(x), DVec3::ONE, [0.8, 0.7, 0.1])
    };
    let mut glazed = wall(3, 9.0, 2.0);
    glazed.appearance = Some(Appearance::glass([0.5, 0.7, 0.8], 0.25));
    glazed.predecessors = vec![Predecessor {
        id: EntityId(1),
        lag: 86_400,
    }];
    glazed.lifespan = Lifespan::from(Timestamp(1_750_086_400));
    let mut counter = Entity::boxed(4, "Counter", at(3.0), DVec3::new(2.0, 0.6, 0.9), [0.4; 3]);
    counter.properties.extend([
        (props::MATERIAL.into(), PropertyValue::text("Élm \"A\"")),
        (
            props::COST.into(),
            PropertyValue::Money {
                amount: 1234.56,
                currency: "EUR".into(),
            },
        ),
        (
            props::QUANTITY.into(),
            PropertyValue::Number {
                value: 0.1 + 0.2,
                unit: Some("m³".into()),
            },
        ),
    ]);
    counter.lifespan = Lifespan::between(Timestamp(-5), Timestamp(1_800_000_000));
    let mut pipe = Entity::boxed(5, "Pipe", at(4.0), DVec3::new(2.0, 0.1, 0.1), [0.1; 3]);
    pipe.route = Some(Box::new(Route {
        start: RouteEnd {
            point: DVec3::X * -1.0,
            attach: Some(Attachment {
                entity: EntityId(4),
                at: DVec3::ZERO,
            }),
        },
        bends: vec![DVec3::Y * 0.3],
        end: RouteEnd {
            point: DVec3::X,
            attach: None,
        },
    }));
    let group = |id, name: &str, parent| Group {
        id: GroupId(id),
        name: name.into(),
        parent,
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    };
    session(&[
        Command::SetGroups {
            groups: vec![
                group(1, "Studio", None),
                group(2, "Ground", Some(GroupId(1))),
            ],
        },
        Command::SetSystems {
            systems: vec![System::new("Rainwater", [0.2, 0.4, 0.9])],
        },
        Command::SetTerrain {
            terrain: Some(Terrain::from_fn([-3.0, 2.5], 0.7, 3, 2, |x, y| x * 0.1 + y)),
        },
        Command::SetConnectionTolerance { metres: 0.005 },
        Command::UpsertEntities {
            entities: vec![wall(1, 0.0, 4.0), wall(2, 5.0, 4.0), glazed, counter, pipe],
        },
    ])
}

fn document(session: &Session) -> Value {
    serde_json::from_slice(&save(session).unwrap()).unwrap()
}

fn open(document: &Value) -> Result<Session, String> {
    load(document.to_string().as_bytes())
}

fn mesh(session: &Session, id: u32) -> &Mesh {
    let entity = session.engine().scene().get(EntityId(id)).unwrap();
    match &entity.geometry {
        Geometry::Mesh(mesh) => mesh,
        Geometry::Box { .. } => panic!("element {id} is a box"),
    }
}

#[test]
fn files_of_older_versions_still_open() {
    for file in [VERSION_1, VERSION_2] {
        let opened = load(file).unwrap();
        assert_eq!(opened.engine().scene(), everything().engine().scene());
    }
}

#[test]
fn a_file_with_a_loop_between_groups_is_refused() {
    let mut bad = document(&everything());
    let groups = bad["scene"]["groups"].as_array_mut().unwrap();
    let mut other = groups[0].clone();
    other["id"] = json!(3);
    other["predecessors"] = json!([{ "id": 1, "lag": 0 }]);
    groups.push(other);
    assert!(open(&bad).is_ok());
    bad["scene"]["groups"][0]["predecessors"] = json!([{ "id": 3, "lag": 0 }]);
    assert!(open(&bad).err().unwrap().contains("loop"));
}

#[test]
fn each_shape_is_written_once() {
    // Opened from version 1, the two walls of one shape each have their own copy of it.
    for session in [everything(), load(VERSION_1).unwrap()] {
        let document = document(&session);
        assert_eq!(document["version"], 4);
        let shapes = document["shapes"].as_array().unwrap();
        let elements: Vec<_> = shapes.iter().map(|s| s["elements"].clone()).collect();
        assert_eq!(elements, [json!([1, 2]), json!([3])]);
        let opened = open(&document).unwrap();
        assert_eq!(opened.engine().scene(), session.engine().scene());
        assert!(mesh(&opened, 1).shares_data_with(mesh(&opened, 2)));
        assert!(!mesh(&opened, 1).shares_data_with(mesh(&opened, 3)));
    }
}

#[test]
fn a_file_whose_shapes_do_not_fit_its_elements_is_refused() {
    let good = document(&everything());
    assert!(open(&good).is_ok());
    for (what, elements) in [
        ("an element that isn't there", json!([1, 2, 9])),
        ("one element twice", json!([1, 1, 2])),
        ("an element that has another shape", json!([1, 2, 3])),
        ("a run, which must be a box", json!([1, 2, 5])),
    ] {
        let mut bad = good.clone();
        bad["shapes"][0]["elements"] = elements;
        assert!(open(&bad).is_err(), "it opened with {what}");
    }
    let mut newer = good;
    newer["version"] = json!(5);
    assert!(open(&newer).err().unwrap().contains("version 5"));
}

fn numbers(range: f64) -> impl Strategy<Value = DVec3> {
    (-range..range, -range..range, -range..range).prop_map(DVec3::from)
}

fn channels() -> impl Strategy<Value = [f32; 3]> {
    proptest::array::uniform3(0f32..=1.0)
}

fn value() -> impl Strategy<Value = PropertyValue> {
    prop_oneof![
        any::<String>().prop_map(PropertyValue::text),
        (-1e12..1e12, proptest::option::of(".{0,3}"))
            .prop_map(|(value, unit)| PropertyValue::Number { value, unit }),
        (-1e12..1e12, "[A-Z]{3}")
            .prop_map(|(amount, currency)| PropertyValue::Money { amount, currency }),
    ]
}

/// A shape of up to 7 triangles.
fn shape() -> impl Strategy<Value = Mesh> {
    let points = proptest::collection::vec(proptest::array::uniform3(-1e3f32..1e3), 3..12);
    points.prop_flat_map(|points| {
        let triangle = proptest::array::uniform3(0..points.len() as u32);
        proptest::collection::vec(triangle, 1..8)
            .prop_map(move |triangles| Mesh::new(points.clone(), triangles).unwrap())
    })
}

/// An element, except for its ID, with numbers to pick its shape and what it installs after.
fn element() -> impl Strategy<Value = (Entity, usize, usize)> {
    let looks = (
        any::<String>(),
        channels(),
        proptest::option::of((channels(), 0f32..=1.0)),
    );
    let place = (
        numbers(100.0),
        numbers(1.0),
        -3.0..3.0,
        numbers(10.0).prop_map(DVec3::abs),
    );
    let dates = (
        proptest::option::of(-2_000_000_000i64..4_000_000_000),
        proptest::option::of(1i64..1_000_000),
    );
    let properties = proptest::collection::btree_map(any::<String>(), value(), 0..4);
    let group = proptest::option::of((1..5u32).prop_map(GroupId));
    let entity = (looks, place, dates, properties, group).prop_map(
        |((name, color, glass), (origin, axis, angle, size), dates, properties, group)| {
            let start = dates.0.map(Timestamp);
            let end = start
                .zip(dates.1)
                .map(|(start, long)| Timestamp(start.0 + long));
            Entity {
                rotation: DQuat::from_axis_angle(axis.normalize_or(DVec3::Z), angle),
                lifespan: Lifespan { start, end },
                appearance: glass.map(|(color, opacity)| Appearance::glass(color, opacity)),
                properties: properties.into(),
                group,
                ..Entity::boxed(0, name, origin, size, color)
            }
        },
    );
    (entity, 0..8usize, 0..20usize)
}

/// What builds a project of up to 11 elements, about half of them boxes and the rest sharing four
/// shapes.
fn project() -> impl Strategy<Value = Vec<Command>> {
    let offset = prop_oneof![Just(DVec3::ZERO), numbers(5e6)];
    (
        proptest::collection::vec(shape(), 4),
        proptest::collection::vec(element(), 0..12),
        offset,
        0.0..1.0,
        proptest::collection::vec(-100.0..100.0, 4),
        any::<bool>(),
    )
        .prop_map(|(shapes, elements, offset, tolerance, heights, edited)| {
            let mut entities: Vec<Entity> = Vec::new();
            for (i, (mut entity, shape, after)) in elements.into_iter().enumerate() {
                entity.id = EntityId(i as u32 * 3 + 1);
                entity.origin += offset;
                if let Some(mesh) = shapes.get(shape) {
                    // Some have a copy of their own.
                    entity.geometry = Geometry::Mesh(if after % 2 == 0 {
                        mesh.clone()
                    } else {
                        Mesh::new(mesh.positions().to_vec(), mesh.triangles().to_vec()).unwrap()
                    });
                }
                if let Some(before) = entities.get(after) {
                    entity.predecessors = vec![Predecessor {
                        id: before.id,
                        lag: after as i64 * 3600,
                    }];
                }
                entities.push(entity);
            }
            let mut terrain = Terrain {
                origin: [offset.x, offset.y],
                cell: 0.3,
                columns: 2,
                rows: 2,
                heights,
                voxels: None,
            };
            if edited {
                // As once it has been cut and painted along outlines.
                let mut voxels = terrain.voxelized();
                let outlines = Outlines::default()
                    .with(Edge::new(0.2, Rim::Cut).unwrap())
                    .with(Edge::new(-0.35, Rim::Paint).unwrap());
                voxels.edges.insert(0, outlines);
                terrain.voxels = Some(voxels);
            }
            let group = |id, parent| Group {
                id: GroupId(id),
                name: format!("Group {id}"),
                parent,
                elevation: None,
                predecessors: vec![],
                note: String::new(),
            };
            vec![
                Command::SetGroups {
                    groups: vec![
                        group(1, None),
                        group(2, Some(GroupId(1))),
                        group(3, Some(GroupId(2))),
                        group(4, None),
                    ],
                },
                Command::SetSystems {
                    systems: vec![System::new("Air", [0.1, 0.2, 0.3])],
                },
                Command::SetTerrain {
                    terrain: Some(terrain),
                },
                Command::SetConnectionTolerance { metres: tolerance },
                Command::UpsertEntities { entities },
            ]
        })
}

#[test]
fn save_001_a_saved_project_opens_exactly_as_it_was() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    runner
        .run(&project(), |commands| {
            let mut session = session(&commands);
            // Refused when elements are already linked the other way.
            let _ = session.dispatch(&Command::LinkGroups {
                from: GroupId(3),
                to: GroupId(4),
                lag: Some(90_000),
            });
            let opened = load(&save(&session).unwrap()).map_err(TestCaseError::fail)?;
            prop_assert_eq!(opened.engine().scene(), session.engine().scene());
            Ok(())
        })
        .unwrap();
}
