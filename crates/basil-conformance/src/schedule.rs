//! Install logic (SCH) and group (GRP) conformance: random scenes, random link/date/group edits.

#![expect(
    clippy::unwrap_used,
    reason = "conformance checks run inside tests: a panic is a failed check, like assert!"
)]

use crate::fail;
use crate::strategies::check;
use basil_core::schedule::{dependents, earliest_start, groups_after, topological_order};
use basil_core::{
    CameraModel, Command, Engine, Entity, EntityId, EntityPatch, Group, GroupId, GroupLink,
    Lifespan, Predecessor, Scene, Timestamp,
};
use glam::DVec3;
use proptest::prelude::*;
use std::collections::HashMap;

type R = Result<(), TestCaseError>;

const N: u32 = 9;
const GROUPS: u32 = 5;

fn elements() -> impl Strategy<Value = Vec<Entity>> {
    proptest::collection::vec(
        (
            proptest::option::of(0i64..50_000),
            proptest::option::of(1i64..20_000),
        ),
        2..N as usize,
    )
    .prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(|(i, (start, len))| Entity {
                lifespan: Lifespan {
                    start: start.map(Timestamp),
                    end: len.map(|l| Timestamp(start.unwrap_or(0) + l)),
                },
                ..Entity::boxed(i as u32, format!("e{i}"), DVec3::ZERO, DVec3::ONE, [0.5; 3])
            })
            .collect()
    })
}

/// Groups, each at the top or in an earlier one, and elements in some of them.
fn project() -> impl Strategy<Value = (Vec<Group>, Vec<Entity>)> {
    let parents = proptest::collection::vec(0..2 * GROUPS, GROUPS as usize);
    let homes = proptest::collection::vec(0..GROUPS + 2, N as usize);
    (elements(), parents, homes).prop_map(|(mut elements, parents, homes)| {
        for (e, home) in elements.iter_mut().zip(homes) {
            e.group = (home < GROUPS).then_some(GroupId(home));
        }
        let group = |(id, parent)| Group {
            id: GroupId(id),
            name: format!("g{id}"),
            parent: (parent < id).then_some(GroupId(parent)),
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        };
        ((0..).zip(parents).map(group).collect(), elements)
    })
}

/// A random edit: link, unlink, reschedule, move or remove an entity or a group.
#[derive(Clone, Debug)]
enum Op {
    LinkGroups(u32, u32, i64),
    UnlinkGroups(u32, u32),
    Move(u32, Option<u32>),
    RemoveGroup(u32),
    Link(u32, u32, i64),
    Unlink(u32, u32),
    Start(u32, Option<i64>),
    Remove(u32),
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let op = prop_oneof![
        4 => (0..N, 0..N, 0i64..10_000).prop_map(|(a, b, l)| Op::Link(a, b, l)),
        1 => (0..N, 0..N).prop_map(|(a, b)| Op::Unlink(a, b)),
        2 => (0..N, proptest::option::of(0i64..60_000)).prop_map(|(a, s)| Op::Start(a, s)),
        1 => (0..N).prop_map(Op::Remove),
        4 => (0..GROUPS, 0..GROUPS, 0i64..10_000).prop_map(|(a, b, l)| Op::LinkGroups(a, b, l)),
        1 => (0..GROUPS, 0..GROUPS).prop_map(|(a, b)| Op::UnlinkGroups(a, b)),
        2 => (0..N, proptest::option::of(0..GROUPS)).prop_map(|(a, g)| Op::Move(a, g)),
        1 => (0..GROUPS).prop_map(Op::RemoveGroup),
    ];
    proptest::collection::vec(op, 1..30)
}

fn command(scene: &Scene, op: &Op) -> Command {
    match *op {
        Op::Link(a, b, lag) => Command::Link {
            from: EntityId(a),
            to: EntityId(b),
            lag: Some(lag),
        },
        Op::Unlink(a, b) => Command::Unlink {
            from: EntityId(a),
            to: EntityId(b),
        },
        Op::LinkGroups(a, b, lag) => Command::LinkGroups {
            from: GroupId(a),
            to: GroupId(b),
            lag: Some(lag),
        },
        Op::UnlinkGroups(a, b) => Command::UnlinkGroups {
            from: GroupId(a),
            to: GroupId(b),
        },
        Op::Move(a, group) => Command::SetGroup {
            ids: vec![EntityId(a)],
            group: group.map(GroupId),
        },
        Op::RemoveGroup(a) => Command::RemoveGroups {
            ids: vec![GroupId(a)],
        },
        Op::Remove(a) => Command::RemoveEntities {
            ids: vec![EntityId(a)],
        },
        Op::Start(a, start) => {
            let end = scene
                .get(EntityId(a))
                .and_then(|e| e.lifespan.end)
                .filter(|end| start.is_none_or(|s| end.0 > s));
            Command::UpdateEntity {
                id: EntityId(a),
                patch: EntityPatch {
                    lifespan: Some(Lifespan {
                        start: start.map(Timestamp),
                        end,
                    }),
                    ..EntityPatch::default()
                },
            }
        }
    }
}

/// The entities the op asks for, before the engine pushes any dates.
fn requested(scene: &Scene, op: &Op) -> HashMap<EntityId, Entity> {
    let mut next: HashMap<EntityId, Entity> =
        scene.entities().iter().map(|e| (e.id, e.clone())).collect();
    match *op {
        Op::Link(a, b, lag) => {
            if let Some(e) = next.get_mut(&EntityId(b)) {
                e.predecessors.retain(|p| p.id != EntityId(a));
                e.predecessors.push(basil_core::Predecessor {
                    id: EntityId(a),
                    lag,
                });
            }
        }
        // These change no entity's own dates. What they require shows in the scene after.
        Op::LinkGroups(..) | Op::UnlinkGroups(..) | Op::Move(..) | Op::RemoveGroup(..) => {}
        Op::Unlink(a, b) => {
            if let Some(e) = next.get_mut(&EntityId(b)) {
                e.predecessors.retain(|p| p.id != EntityId(a));
            }
        }
        Op::Remove(a) => {
            next.remove(&EntityId(a));
            for e in next.values_mut() {
                e.predecessors.retain(|p| p.id != EntityId(a));
            }
        }
        Op::Start(..) => {
            if let Command::UpdateEntity { id, patch } = command(scene, op)
                && let Some(e) = next.get_mut(&id)
            {
                patch.apply(e);
            }
        }
    }
    next
}

fn start(scene: &Scene, id: EntityId) -> Option<Timestamp> {
    scene.get(id).and_then(|e| e.lifespan.start)
}

/// The latest that the groups `group` installs after, and those its parents do, hold it back to:
/// worked out from the words of SCH-001, one group at a time.
fn wait(scene: &Scene, group: GroupId) -> Option<Timestamp> {
    let g = scene.group(group)?;
    let own = g.predecessors.iter().filter_map(|p| {
        let last = finish(scene, p.id)?;
        Some(Timestamp(last.0 + p.lag))
    });
    own.chain(g.parent.and_then(|p| wait(scene, p))).max()
}

/// The last install date of everything in `group`. An empty one passes its wait on.
fn finish(scene: &Scene, group: GroupId) -> Option<Timestamp> {
    let members = scene.members(group).filter_map(|e| e.lifespan.start);
    let inside = scene.groups().iter().map(|g| g.id);
    let inside = inside.filter(|g| scene.is_within(*g, group));
    members.chain(inside.filter_map(|g| wait(scene, g))).max()
}

/// The earliest start `e`'s links and its groups' allow, if it was to start at `wanted`. Without
/// that or a link of its own to something dated it is already there, and waits for no group.
fn required(scene: &Scene, e: &Entity, wanted: Option<Timestamp>) -> Option<Timestamp> {
    let own = earliest_start(e, |id| start(scene, id));
    own.or(wanted)?;
    own.max(e.group.and_then(|g| wait(scene, g)))
}

/// SCH-001: every entity starts no earlier than each dated predecessor plus the lag, and no
/// earlier than the last of each group its own groups install after.
fn logic_holds(scene: &Scene) -> R {
    for e in scene.entities() {
        let required = required(scene, e, e.lifespan.start);
        prop_assert!(e.lifespan.start >= required, "{e:?} before {required:?}");
    }
    for e in scene.entities() {
        for p in &e.predecessors {
            if let Some(ps) = start(scene, p.id) {
                let ok = e.lifespan.start.is_some_and(|s| s.0 >= ps.0 + p.lag);
                prop_assert!(
                    ok,
                    "{:?} starts {:?}, before predecessor {:?} ({:?}) + lag {}",
                    e.id,
                    e.lifespan.start,
                    p.id,
                    ps,
                    p.lag
                );
            }
        }
    }
    Ok(())
}

fn run<M: CameraModel + Clone>(
    m: &M,
    (groups, elements): &(Vec<Group>, Vec<Entity>),
    ops: &[Op],
    mut each: impl FnMut(&Scene, &Op, Result<(), String>, &Scene) -> R,
) -> R {
    let mut e = Engine::with_model(m.clone());
    let load = [
        Command::UpsertGroups {
            groups: groups.clone(),
        },
        Command::UpsertEntities {
            entities: elements.clone(),
        },
    ];
    for command in &load {
        e.dispatch(command).map_err(|x| fail(x.to_string()))?;
    }
    for op in ops {
        let before = e.scene().clone();
        let r = e
            .dispatch(&command(&before, op))
            .map(drop)
            .map_err(|x| x.to_string());
        each(&before, op, r, e.scene())?;
    }
    Ok(())
}

pub fn sch_001<M: CameraModel + Clone>(m: &M) {
    check((project(), ops()), |(project, ops)| {
        run(m, &project, &ops, |_, op, r, after| {
            if let (Op::Link(a, b, lag), Ok(())) = (op, &r) {
                let p = after
                    .get(EntityId(*b))
                    .and_then(|e| e.predecessor(EntityId(*a)));
                prop_assert_eq!(p.map(|p| p.lag), Some(*lag), "the link was recorded");
            }
            if let (Op::LinkGroups(a, b, lag), Ok(())) = (op, &r) {
                let link = GroupLink {
                    id: GroupId(*a),
                    lag: *lag,
                };
                let links = &after.group(GroupId(*b)).unwrap().predecessors;
                prop_assert!(links.contains(&link), "the link was recorded");
            }
            logic_holds(after)
        })
    });
    every_pair(m);
}

/// A link between two groups does what linking every element of one to every element of the other
/// would.
fn every_pair<M: CameraModel + Clone>(m: &M) {
    let links = proptest::collection::vec((0..GROUPS, 0..GROUPS, 0i64..10_000), 1..6);
    check((project(), links), |((groups, elements), links)| {
        let load = |groups: Vec<Group>, elements: Vec<Entity>| {
            let mut e = Engine::with_model(m.clone());
            e.dispatch(&Command::UpsertGroups { groups }).unwrap();
            e.dispatch(&Command::UpsertEntities { entities: elements })
                .map(|_| e.scene().clone())
        };
        let plain = load(groups.clone(), elements.clone()).unwrap();
        // A group with nothing to install passes its wait on, and has no element to link.
        let installed = |g: GroupId| plain.members(g).any(|e| e.lifespan.start.is_some());
        let links: Vec<_> = links
            .into_iter()
            .map(|(a, b, lag)| (GroupId(a), GroupId(b), lag))
            .filter(|(a, b, _)| !plain.is_within(*a, *b) && !plain.is_within(*b, *a))
            .filter(|(a, b, _)| installed(*a) && installed(*b))
            .collect();
        let mut pairs = elements.clone();
        let mut linked = groups;
        for &(a, b, lag) in &links {
            for e in pairs.iter_mut().filter(|e| {
                e.lifespan.start.is_some() && e.group.is_some_and(|g| plain.is_within(g, b))
            }) {
                for from in plain.members(a) {
                    match e.predecessors.iter_mut().find(|p| p.id == from.id) {
                        Some(p) => p.lag = p.lag.max(lag),
                        None => e.predecessors.push(Predecessor { id: from.id, lag }),
                    }
                }
            }
            let to = linked.iter_mut().find(|g| g.id == b).unwrap();
            match to.predecessors.iter_mut().find(|p| p.id == a) {
                Some(p) => p.lag = p.lag.max(lag),
                None => to.predecessors.push(GroupLink { id: a, lag }),
            }
        }
        // Groups alone can loop where there is no element to: an empty group's wait.
        if topological_order(&[], &linked).is_none() {
            return Ok(());
        }
        let (by_group, by_pair) = (load(linked, elements), load(plain.groups().to_vec(), pairs));
        prop_assert_eq!(by_group.is_ok(), by_pair.is_ok(), "both loop, or neither");
        if let (Ok(by_group), Ok(by_pair)) = (by_group, by_pair) {
            for (a, b) in by_group.entities().iter().zip(by_pair.entities()) {
                prop_assert_eq!(a.lifespan, b.lifespan, "{:?}", a.id);
            }
        }
        Ok(())
    });
}

pub fn sch_002<M: CameraModel + Clone>(m: &M) {
    check((project(), ops()), |(project, ops)| {
        run(m, &project, &ops, |before, op, r, after| {
            if r.is_err() {
                prop_assert_eq!(before, after, "a rejected edit changes nothing");
            }
            if let (Op::Link(a, b, _), Err(_)) = (op, &r) {
                let (a, b) = (EntityId(*a), EntityId(*b));
                if a != b && before.get(a).is_some() && before.get(b).is_some() {
                    // The link can also give `b` its first date, so that it waits for groups.
                    let asked: Vec<Entity> = requested(before, op).into_values().collect();
                    prop_assert!(
                        dependents(before.entities(), before.groups(), b).contains(&a)
                            || topological_order(&asked, before.groups()).is_none(),
                        "{b:?} → {a:?} was rejected but closes no cycle"
                    );
                }
            }
            if let Op::LinkGroups(a, b, _) = op {
                let (a, b) = (GroupId(*a), GroupId(*b));
                if before.group(a).is_some() && before.group(b).is_some() {
                    let after_b = groups_after(before.entities(), before.groups(), b);
                    prop_assert_eq!(r.is_err(), after_b.contains(&a), "{:?} → {:?}", a, b);
                }
            }
            prop_assert!(
                topological_order(after.entities(), after.groups()).is_some(),
                "the links contain a cycle"
            );
            Ok(())
        })
    });
}

pub fn sch_003<M: CameraModel + Clone>(m: &M) {
    check((project(), ops()), |(project, ops)| {
        run(m, &project, &ops, |before, op, r, after| {
            if r.is_err() {
                return Ok(());
            }
            // The result is the least fixpoint: each start is the later of what was asked for
            // and what its predecessors (as finally dated) require. Nothing moves further than
            // needed, and nothing moves earlier.
            let asked = requested(before, op);
            for e in after.entities() {
                let wanted = asked[&e.id].lifespan.start;
                let required = required(after, e, wanted);
                let expected = match (wanted, required) {
                    (w, None) => w,
                    (None, r) => r,
                    (Some(w), Some(r)) => Some(w.max(r)),
                };
                prop_assert_eq!(e.lifespan.start, expected, "start of {:?}", e.id);
                let a = &asked[&e.id].lifespan;
                if let (Some(s0), Some(e0), Some(s1), Some(e1)) =
                    (a.start, a.end, e.lifespan.start, e.lifespan.end)
                {
                    prop_assert_eq!(e1.0 - s1.0, e0.0 - s0.0, "duration of {:?}", e.id);
                }
            }
            Ok(())
        })
    });
}

/// SCH-005: removing an element or a group removes it and every link to it, and moves no date.
pub fn sch_005<M: CameraModel + Clone>(m: &M) {
    check((project(), ops()), |(project, ops)| {
        run(m, &project, &ops, |before, op, r, after| {
            if let Op::RemoveGroup(a) = op {
                for e in after.entities() {
                    let was = before.get(e.id).unwrap();
                    prop_assert_eq!(e.lifespan, was.lifespan, "no date moves");
                    prop_assert_eq!(&e.predecessors, &was.predecessors);
                }
                for g in after.groups() {
                    let mut was = before.group(g.id).unwrap().predecessors.clone();
                    was.retain(|p| p.id != GroupId(*a) || r.is_err());
                    prop_assert_eq!(&g.predecessors, &was, "only links to the removed group go");
                }
            }
            let Op::Remove(a) = op else { return Ok(()) };
            prop_assert!(r.is_ok(), "removal never fails: {r:?}");
            let gone = EntityId(*a);
            prop_assert!(after.get(gone).is_none());
            prop_assert_eq!(
                after.len(),
                before.len() - usize::from(before.get(gone).is_some())
            );
            for e in after.entities() {
                let mut was = before.get(e.id).cloned().unwrap();
                was.predecessors.retain(|p| p.id != gone);
                prop_assert_eq!(e, &was, "only links to the removed element go");
            }
            logic_holds(after)
        })
    });
}

pub fn sch_004<M: CameraModel + Clone>(m: &M) {
    check((project(), ops()), |(project, ops)| {
        run(m, &project, &ops, |_, _, _, after| {
            let order: HashMap<EntityId, usize> = after
                .installation_order()
                .iter()
                .enumerate()
                .map(|(i, e)| (e.id, i))
                .collect();
            prop_assert_eq!(order.len(), after.len());
            for e in after.entities() {
                for p in &e.predecessors {
                    prop_assert!(
                        order[&p.id] < order[&e.id],
                        "{:?} listed before {:?}",
                        e.id,
                        p.id
                    );
                }
            }
            for g in after.groups() {
                for (p, e) in g.predecessors.iter().filter_map(|p| {
                    let last = after.members(p.id).map(|e| order[&e.id]).max();
                    let dated = after.members(g.id).filter(|e| e.lifespan.start.is_some());
                    let first = dated.map(|e| order[&e.id]).min();
                    last.zip(first)
                }) {
                    prop_assert!(p < e, "all of {:?} after the groups before it", g.id);
                }
            }
            Ok(())
        })
    });
}

/// GRP-001: random group edits (some nesting a group in itself or under a missing parent).
pub fn grp_001<M: CameraModel + Clone>(m: &M) {
    let edits = proptest::collection::vec(
        (0u32..6, proptest::option::of(0u32..7), any::<bool>()),
        1..25,
    );
    check(
        (edits, proptest::collection::vec(0u32..6, 6)),
        |(edits, homes)| {
            let mut e = Engine::with_model(m.clone());
            let ents: Vec<Entity> = homes
                .iter()
                .enumerate()
                .map(|(i, _)| Entity::boxed(i as u32, "e", DVec3::ZERO, DVec3::ONE, [0.5; 3]))
                .collect();
            e.dispatch(&Command::UpsertEntities { entities: ents })
                .map_err(|x| fail(x.to_string()))?;
            for (id, parent, remove) in edits {
                let before = e.scene().clone();
                if remove && before.group(GroupId(id)).is_some() {
                    e.dispatch(&Command::RemoveGroups {
                        ids: vec![GroupId(id)],
                    })
                    .map_err(|x| fail(x.to_string()))?;
                    let after = e.scene();
                    prop_assert_eq!(
                        after.len(),
                        before.len(),
                        "removing a group keeps its entities"
                    );
                    let removed = before.group(GroupId(id)).unwrap();
                    for x in after.entities() {
                        let old = before.get(x.id).unwrap().group;
                        let want = if old == Some(GroupId(id)) {
                            removed.parent
                        } else {
                            old
                        };
                        prop_assert_eq!(x.group, want, "members move up one level");
                    }
                    for g in after.groups() {
                        let old = before.group(g.id).unwrap().parent;
                        let want = if old == Some(GroupId(id)) {
                            removed.parent
                        } else {
                            old
                        };
                        prop_assert_eq!(g.parent, want, "child groups move up one level");
                    }
                } else {
                    let g = Group {
                        id: GroupId(id),
                        name: format!("g{id}"),
                        parent: parent.map(GroupId),
                        elevation: None,
                        predecessors: vec![],
                        note: String::new(),
                    };
                    let r = e.dispatch(&Command::UpsertGroups { groups: vec![g] });
                    if r.is_err() {
                        prop_assert_eq!(&before, e.scene(), "a rejected edit changes nothing");
                    }
                    // Put an entity in the group when it exists.
                    if e.scene().group(GroupId(id)).is_some() {
                        e.dispatch(&Command::SetGroup {
                            ids: vec![EntityId(homes[id as usize % homes.len()])],
                            group: Some(GroupId(id)),
                        })
                        .map_err(|x| fail(x.to_string()))?;
                    }
                }
                prop_assert!(
                    basil_core::scene::groups_form_forest(e.scene().groups()),
                    "groups must form a forest"
                );
            }
            Ok(())
        },
    );
}
