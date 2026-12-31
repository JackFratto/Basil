//! Sequencing groups and grouping by a property: dates, links and undo.

#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::schedule::DAY;
use basil_core::{
    Command, Entity, EntityId, Group, GroupId, GroupLink, Lifespan, Predecessor, PropertyValue,
    Timestamp, props,
};
use basil_session::phase::{SequenceOrder, sequenced};
use basil_session::project::{load, save};
use basil_session::{Action, Coloring, Session};
use glam::DVec3;

fn group(id: u32, name: &str, parent: Option<u32>) -> Group {
    Group {
        id: GroupId(id),
        name: name.into(),
        parent: parent.map(GroupId),
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    }
}

/// An element 1 m high standing at `z`, installed on `day`.
fn element(id: u32, group: u32, z: f64, day: i64) -> Entity {
    Entity {
        group: Some(GroupId(group)),
        lifespan: Lifespan::from(Timestamp(day * DAY)),
        ..Entity::boxed(
            id,
            format!("e{id}"),
            DVec3::new(0.0, 0.0, z + 0.5),
            DVec3::ONE,
            [0.5; 3],
        )
    }
}

fn session(groups: Vec<Group>, entities: Vec<Entity>) -> Session {
    let mut s = Session::new();
    s.dispatch(&Command::UpsertGroups { groups }).unwrap();
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    s
}

/// A site with one building. Its storeys are listed top first, the lower one has a deep pile, and
/// one is empty.
fn building() -> Session {
    session(
        vec![
            group(1, "Site", None),
            group(2, "Building", Some(1)),
            group(3, "Upper", Some(2)),
            group(4, "Empty", Some(2)),
            group(5, "Lower", Some(2)),
            group(6, "Walls", Some(3)),
        ],
        vec![
            element(1, 6, 3.0, 0),
            element(2, 3, 3.0, 2),
            element(3, 5, 0.0, 0),
            element(4, 5, 0.0, 1),
            element(5, 5, -20.0, 0),
        ],
    )
}

fn days(s: &Session) -> Vec<i64> {
    let starts = s.engine().scene().entities().iter();
    starts.map(|e| e.lifespan.start.unwrap().0 / DAY).collect()
}

/// Renovating it: work in the lower storey, on what stands there and in the upper one.
fn renovation() -> Session {
    let existing = |id, group, z| Entity {
        lifespan: Lifespan::default(),
        ..element(id, group, z, 0)
    };
    session(
        vec![
            group(1, "Building", None),
            group(2, "Lower", Some(1)),
            group(3, "Middle", Some(1)),
            group(4, "Upper", Some(1)),
        ],
        vec![
            existing(1, 2, 0.0),
            element(2, 2, 0.0, 0),
            existing(3, 3, 3.0),
            existing(4, 4, 6.0),
            element(5, 4, 6.0, 0),
        ],
    )
}

fn sequence(s: &mut Session, days: i64) -> Result<(), String> {
    s.perform(&Action::Sequence {
        group: Some(GroupId(1)),
        lag: days * DAY,
        order: SequenceOrder::Height,
    })
    .map_err(|e| e.to_string())
}

fn links(s: &Session, id: u32) -> Vec<GroupLink> {
    s.engine()
        .scene()
        .group(GroupId(id))
        .unwrap()
        .predecessors
        .clone()
}

#[test]
fn storeys_go_up_one_after_another_and_one_undo_puts_it_back() {
    let mut s = building();
    let before = s.engine().scene().clone();
    sequence(&mut s, 1).unwrap();
    // The upper storey starts a day after the lower one's last, and keeps its own two days.
    assert_eq!(days(&s), [2, 4, 0, 1, 0]);
    let lag = DAY;
    assert_eq!(
        links(&s, 3),
        [GroupLink {
            id: GroupId(5),
            lag
        }]
    );
    assert!(links(&s, 5).is_empty() && links(&s, 4).is_empty());
    let after = s.engine().scene().clone();

    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
    s.redo().unwrap();
    assert_eq!(s.engine().scene(), &after);

    // The same again is no step of its own.
    sequence(&mut s, 1).unwrap();
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
}

/// What comes out does so with the new work of its storey, not all of it on the first day.
#[test]
fn removals_move_with_their_storey() {
    let mut s = renovation();
    let out = |id, group, z, day: i64| Entity {
        lifespan: Lifespan {
            start: None,
            end: Some(Timestamp(day * DAY)),
        },
        ..element(id, group, z, 0)
    };
    let entities = vec![out(6, 2, 0.0, 0), out(7, 4, 6.0, 0), out(8, 3, 3.0, 0)];
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    // The day before the first comes out, to see it.
    assert_eq!(s.schedule_range().unwrap().0, Timestamp(-DAY));
    sequence(&mut s, 3).unwrap();
    let ends = |s: &Session| -> Vec<Option<i64>> {
        let entities = s.engine().scene().entities().iter();
        let end = |e: &Entity| e.lifespan.end.map(|t| t.0 / DAY);
        entities.skip(5).map(end).collect()
    };
    // Nothing goes in on the middle storey, so it has no turn.
    assert_eq!(ends(&s), [Some(0), Some(3), Some(0)]);
    s.undo().unwrap();
    assert_eq!(ends(&s), [Some(0); 3]);
}

/// What has no install date is already there. It stays, and a storey of nothing else has no turn.
#[test]
fn existing_work_gets_no_date() {
    let starts = |s: &Session| -> Vec<Option<i64>> {
        let entities = s.engine().scene().entities().iter();
        let start = |e: &Entity| e.lifespan.start.map(|t| t.0 / DAY);
        entities.map(start).collect()
    };
    let mut s = renovation();
    sequence(&mut s, 1).unwrap();
    assert_eq!(starts(&s), [None, Some(0), None, None, Some(1)]);
    assert!(links(&s, 3).is_empty());
    assert_eq!(links(&s, 4)[0].id, GroupId(2));
    // Nor does moving it to another storey date it.
    s.move_to_group(&[EntityId(3)], Some(GroupId(4))).unwrap();
    assert_eq!(starts(&s)[2], None);

    // New work below can hang from what is there above.
    let mut s = renovation();
    let (from, to) = (EntityId(4), EntityId(2));
    let lag = Some(DAY);
    s.dispatch(&Command::Link { from, to, lag }).unwrap();
    sequence(&mut s, 1).unwrap();
    assert_eq!(starts(&s), [None, Some(0), None, None, Some(1)]);

    // Only one storey has work in it.
    let mut s = renovation();
    let ids = vec![EntityId(5)];
    s.dispatch(&Command::RemoveEntities { ids }).unwrap();
    let refused = sequence(&mut s, 1).unwrap_err();
    assert!(refused.contains("two groups"), "{refused}");
}

#[test]
fn a_shorter_wait_brings_work_forward() {
    let mut s = building();
    sequence(&mut s, 7).unwrap();
    assert_eq!(days(&s), [8, 10, 0, 1, 0]);
    sequence(&mut s, 1).unwrap();
    assert_eq!(days(&s), [2, 4, 0, 1, 0]);
    assert_eq!(links(&s, 3).len(), 1, "the new link replaces the old");
}

#[test]
fn a_delay_below_moves_the_storey_above() {
    let mut s = building();
    sequence(&mut s, 1).unwrap();
    s.set_install_date(EntityId(5), Timestamp(10 * DAY))
        .unwrap();
    assert_eq!(days(&s), [11, 11, 0, 1, 10]);
    s.undo().unwrap();
    assert_eq!(days(&s), [2, 4, 0, 1, 0]);
}

#[test]
fn links_between_elements_stay_and_a_loop_changes_nothing() {
    let after = |s: &mut Session, from, to, lag| {
        s.dispatch(&Command::Link {
            from: EntityId(from),
            to: EntityId(to),
            lag: Some(lag * DAY),
        })
        .unwrap();
    };
    let mut s = building();
    after(&mut s, 3, 1, 6);
    sequence(&mut s, 1).unwrap();
    assert_eq!(days(&s), [6, 2, 0, 1, 0]);
    let wall = s.engine().scene().get(EntityId(1)).unwrap();
    let (id, lag) = (EntityId(3), 6 * DAY);
    assert_eq!(wall.predecessors, [Predecessor { id, lag }]);

    let mut s = building();
    after(&mut s, 1, 3, 1);
    let before = s.engine().scene().clone();
    let can_undo = s.can_undo();
    assert!(sequence(&mut s, 1).unwrap_err().contains("another order"));
    assert_eq!(s.engine().scene(), &before);
    assert_eq!(s.can_undo(), can_undo);
}

#[test]
fn level_groups_keep_their_order_and_a_single_group_has_none() {
    let groups = vec![group(1, "First", None), group(2, "Second", None)];
    let entities = vec![element(1, 2, 0.0, 5), element(2, 1, 0.004, 6)];
    let s = session(groups, entities);
    let plan = |order| {
        sequenced(s.engine().scene(), None, DAY, order)
            .unwrap()
            .groups
    };
    assert_eq!(plan(SequenceOrder::Height), [1, 2].map(GroupId));
    assert_eq!(plan(SequenceOrder::Listed), [2, 1].map(GroupId));
    let mut s = building();
    assert!(
        s.sequence(Some(GroupId(6)), DAY, SequenceOrder::Height)
            .is_err()
    );
    assert!(
        s.sequence(Some(GroupId(1)), -1, SequenceOrder::Height)
            .is_err()
    );
    assert!(!s.can_undo());
}

/// In a real house, railings for its whole height are filed under the basement, so most of what is
/// in that is above the ground floor.
#[test]
fn storeys_go_by_the_elevations_the_model_gives() {
    let storey = |id, name: &str, elevation| Group {
        elevation,
        ..group(id, name, None)
    };
    let house = |ground: Option<f64>| {
        let groups = vec![
            storey(1, "Ground", ground),
            storey(2, "Basement", Some(-3.5)),
        ];
        let mut entities = vec![
            element(1, 1, 0.0, 0),
            element(2, 2, -3.5, 0),
            element(3, 2, 3.0, 0),
            element(4, 2, 6.0, 0),
        ];
        for e in &mut entities {
            let storey = if e.group == Some(GroupId(1)) {
                "Ground"
            } else {
                "Basement"
            };
            let storey = PropertyValue::text(storey);
            e.properties.insert(props::STOREY.into(), storey);
        }
        session(groups, entities)
    };
    let order = |s: &Session| -> Vec<String> {
        let scene = s.engine().scene();
        let plan = sequenced(scene, None, DAY, SequenceOrder::Height).unwrap();
        let name = |g: &GroupId| scene.group(*g).unwrap().name.clone();
        plan.groups.iter().map(name).collect()
    };
    let mut s = house(Some(0.0));
    assert_eq!(order(&s), ["Basement", "Ground"]);
    // Grouping by storey keeps them, and so does a file.
    s.group_by(props::STOREY).unwrap();
    s = load(&save(&s).unwrap()).unwrap();
    assert_eq!(s.engine().scene().groups()[1].elevation, Some(-3.5));
    assert_eq!(order(&s), ["Basement", "Ground"]);
    // Storeys that agree fall back on what is in them, and so do all when one has none.
    assert_eq!(order(&house(Some(-3.5))), ["Ground", "Basement"]);
    assert_eq!(order(&house(None)), ["Ground", "Basement"]);

    let groups = vec![storey(1, "Ground", Some(f64::NAN))];
    let refused = s.dispatch(&Command::SetGroups { groups });
    assert!(refused.unwrap_err().to_string().contains("finite"));
}

/// The sample's own dates and links, with a level's trades in the order they are listed.
#[test]
fn the_sample_sequences_a_level() {
    let p = basil_sample::reference_project(DVec3::ZERO);
    let mut s = session(p.groups, p.entities);
    let level = s.engine().scene().groups().iter();
    let level = level.clone().find(|g| g.name == "Level 1").unwrap().id;
    let before = s.engine().scene().clone();
    s.sequence(Some(level), DAY, SequenceOrder::Listed).unwrap();
    let scene = s.engine().scene();
    let trades: Vec<_> = scene
        .groups()
        .iter()
        .filter(|g| g.parent == Some(level))
        .collect();
    assert_eq!(
        trades.iter().map(|g| g.predecessors.len()).sum::<usize>(),
        2
    );
    for g in &trades {
        for p in &g.predecessors {
            let last = scene.members(p.id).filter_map(|e| e.lifespan.start).max();
            let first = scene.members(g.id).filter_map(|e| e.lifespan.start).min();
            assert!(first.unwrap().0 >= last.unwrap().0 + DAY);
        }
    }
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
}

/// The storeys of a building on a site differ, and what is in one shares its color.
#[test]
fn phase_colors_follow_the_groups() {
    let mut s = building();
    s.perform(&Action::SetColoring {
        coloring: Coloring::Phase,
    })
    .unwrap();
    assert_eq!(s.coloring(), Some(Coloring::Phase));
    let colors = |s: &Session| {
        let by = s.color_by().unwrap();
        let entities = s.engine().scene().entities().iter();
        let colors: Vec<_> = entities.map(|e| by.color_of(e, Timestamp(0))).collect();
        (colors, by.fallback)
    };
    let (before, unphased) = colors(&s);
    assert_eq!(before[0], before[1], "a group in the upper storey");
    assert_ne!(before[0], before[2]);
    assert!(!before.contains(&unphased));
    s.rename_group(GroupId(3), "Attic").unwrap();
    assert_eq!(colors(&s).0, before);
    s.move_to_group(&[EntityId(1)], None).unwrap();
    assert_eq!(colors(&s).0[0], unphased);
    // Links decide what the phases are.
    s.link_groups(GroupId(5), GroupId(6), DAY).unwrap();
    assert_eq!(colors(&s).0[1], unphased);
}

#[test]
fn undoing_group_edits_restores_the_dates_they_pushed() {
    let mut s = building();
    sequence(&mut s, 1).unwrap();
    let before = s.engine().scene().clone();
    // Down a storey: what is above has to wait for it.
    s.move_to_group(&[EntityId(2)], Some(GroupId(5))).unwrap();
    assert_eq!(days(&s), [5, 4, 0, 1, 0]);
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
    s.delete_group(GroupId(5)).unwrap();
    assert!(links(&s, 3).is_empty());
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
}

#[test]
fn grouping_by_a_property_moves_no_date() {
    let mut s = building();
    for (id, kind) in [(1, "Wall"), (2, "Slab"), (3, "wall ")] {
        let mut e = s.engine().scene().get(EntityId(id)).unwrap().clone();
        e.properties
            .insert(props::TYPE.into(), PropertyValue::text(kind));
        s.dispatch(&Command::UpsertEntities { entities: vec![e] })
            .unwrap();
    }
    sequence(&mut s, 1).unwrap();
    let before = s.engine().scene().clone();
    let by_type = Action::GroupBy {
        property: props::TYPE.into(),
    };
    s.perform(&by_type).unwrap();
    let scene = s.engine().scene();
    let names: Vec<_> = scene.groups().iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Wall", "Slab", "Other"]);
    let of = |e: &Entity| scene.group_of(e).unwrap().name.clone();
    let homes: Vec<_> = scene.entities().iter().map(of).collect();
    assert_eq!(homes, ["Wall", "Slab", "Wall", "Other", "Other"]);
    for (e, was) in scene.entities().iter().zip(before.entities()) {
        assert_eq!((e.lifespan, e.pose()), (was.lifespan, was.pose()));
    }
    s.perform(&by_type).unwrap();
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before, "the second time added no step");
    assert!(s.group_by("color").is_err());
}
