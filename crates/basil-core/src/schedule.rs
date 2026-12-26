//! Install logic drives the dates. Every entity installs no earlier than each of its
//! [`Predecessor`]s plus the link's lag (SCH-001). After every change the engine enforces this by
//! pushing starts later, never earlier, in dependency order, so a later predecessor ripples
//! downstream. A pushed entity keeps its duration (a removal date moves with it).
//!
//! A group can install after another group too: everything in it then installs after everything in
//! the other ([`GroupLink`]). What has no start date is already there, so it waits for no group.

use crate::scene::{Entity, EntityId, Group, GroupId, GroupLink, install_key};
use crate::time::Timestamp;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub const DAY: i64 = 86_400;
/// Lag of a new link when none is given: the next day.
pub const DEFAULT_LAG: i64 = DAY;

/// The earliest start `e`'s own predecessors allow, or `None` if none constrain it (no
/// predecessors, or only ones without a start date).
pub fn earliest_start(
    e: &Entity,
    find: impl Fn(EntityId) -> Option<Timestamp>,
) -> Option<Timestamp> {
    e.predecessors
        .iter()
        .filter_map(|p| find(p.id).map(|s| Timestamp(s.0.saturating_add(p.lag))))
        .max()
}

/// What must come before what: a node per entity and, if any group has a link, two per group.
/// A group's start comes before everything installed in it and its finish after, so one link from
/// finish to start holds back a whole group (ADR 0015). Built from the scene when needed, never
/// saved.
struct Network {
    entities: usize,
    /// For each node, what comes after it, and how many seconds later at least.
    after: Vec<Vec<(usize, i64)>>,
}

impl Network {
    fn new(entities: &[Entity], groups: &[Group]) -> Network {
        let n = entities.len();
        let places: HashMap<EntityId, usize> =
            entities.iter().zip(0..).map(|(e, i)| (e.id, i)).collect();
        let mut after = vec![Vec::new(); n];
        for (i, e) in entities.iter().enumerate() {
            for p in &e.predecessors {
                if let Some(&from) = places.get(&p.id) {
                    after[from].push((i, p.lag));
                }
            }
        }
        if groups.iter().any(|g| !g.predecessors.is_empty()) {
            after.resize(n + 2 * groups.len(), Vec::new());
            let ends: HashMap<GroupId, (usize, usize)> = groups
                .iter()
                .zip(0..)
                .map(|(g, i)| (g.id, (n + 2 * i, n + 2 * i + 1)))
                .collect();
            let installed = installed(entities, &after);
            for (i, e) in entities.iter().enumerate() {
                if let Some(&(start, finish)) = e.group.and_then(|g| ends.get(&g)) {
                    if installed[i] {
                        after[start].push((i, 0));
                    }
                    after[i].push((finish, 0));
                }
            }
            for g in groups {
                let (start, finish) = ends[&g.id];
                // An empty group passes its own wait on.
                after[start].push((finish, 0));
                if let Some(&(outer_start, outer_finish)) = g.parent.and_then(|p| ends.get(&p)) {
                    after[outer_start].push((start, 0));
                    after[finish].push((outer_finish, 0));
                }
                for p in &g.predecessors {
                    if let Some(&(_, before)) = ends.get(&p.id) {
                        after[before].push((start, p.lag));
                    }
                }
            }
        }
        Network { entities: n, after }
    }

    /// Every node after all that come before it, otherwise earliest entity first. `None` if
    /// something comes before itself.
    fn order(&self, entities: &[Entity]) -> Option<Vec<usize>> {
        let mut waiting = vec![0usize; self.after.len()];
        for &(to, _) in self.after.iter().flatten() {
            waiting[to] += 1;
        }
        // Groups go first: they take no place of their own in the order.
        let key = |i: usize| Reverse((entities.get(i).map(install_key), i));
        let mut ready: BinaryHeap<_> = (0..self.after.len())
            .filter(|&i| waiting[i] == 0)
            .map(key)
            .collect();
        let mut order = Vec::with_capacity(self.after.len());
        while let Some(Reverse((_, i))) = ready.pop() {
            order.push(i);
            for &(to, _) in &self.after[i] {
                waiting[to] -= 1;
                if waiting[to] == 0 {
                    ready.push(key(to));
                }
            }
        }
        (order.len() == self.after.len()).then_some(order)
    }

    /// Which nodes come after `from`, directly or through others.
    fn reach(&self, from: usize) -> Vec<bool> {
        let mut found = vec![false; self.after.len()];
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            for &(to, _) in &self.after[i] {
                if !found[to] {
                    found[to] = true;
                    stack.push(to);
                }
            }
        }
        found
    }
}

/// Which `entities` have a start date, or get one from a link of their own to one that has. The
/// rest are already there. `after` holds the links between them.
fn installed(entities: &[Entity], after: &[Vec<(usize, i64)>]) -> Vec<bool> {
    let mut installed: Vec<bool> = entities
        .iter()
        .map(|e| e.lifespan.start.is_some())
        .collect();
    let mut stack: Vec<usize> = (0..entities.len()).filter(|&i| installed[i]).collect();
    while let Some(i) = stack.pop() {
        for &(to, _) in &after[i] {
            if !installed[to] {
                installed[to] = true;
                stack.push(to);
            }
        }
    }
    installed
}

/// Indices of `entities` with every entity after what its links and its groups' links put before
/// it, otherwise earliest start first (no start = existing), ties broken by id. `None` if the
/// links form a cycle.
pub fn topological_order(entities: &[Entity], groups: &[Group]) -> Option<Vec<usize>> {
    let mut order = Network::new(entities, groups).order(entities)?;
    order.retain(|&i| i < entities.len());
    Some(order)
}

/// Everything that installs after `id`, directly or through other links, its groups' included.
pub fn dependents(entities: &[Entity], groups: &[Group], id: EntityId) -> HashSet<EntityId> {
    let Some(from) = entities.iter().position(|e| e.id == id) else {
        return HashSet::new();
    };
    let found = Network::new(entities, groups).reach(from);
    let found = entities.iter().zip(found).filter(|(_, found)| *found);
    found.map(|(e, _)| e.id).collect()
}

/// The groups that can't come before `id` without a loop: itself, those it is in or that are in
/// it, and all with something that installs after it.
pub fn groups_after(entities: &[Entity], groups: &[Group], id: GroupId) -> HashSet<GroupId> {
    let mut groups = groups.to_vec();
    let Some(place) = groups.iter().position(|g| g.id == id) else {
        return HashSet::new();
    };
    let own = GroupLink { id, lag: 0 };
    let linked = groups.iter().any(|g| !g.predecessors.is_empty());
    if !linked {
        // Groups have nodes only once one has a link. This one adds nothing to what is found.
        groups[place].predecessors.push(own);
    }
    let network = Network::new(entities, &groups);
    let found = network.reach(network.entities + 2 * place);
    let finishes = (0..groups.len()).filter(|i| found[network.entities + 2 * i + 1]);
    finishes.map(|i| groups[i].id).collect()
}

/// Whether linking "`to` installs after `from`" would close a cycle.
pub fn creates_cycle(entities: &[Entity], groups: &[Group], from: EntityId, to: EntityId) -> bool {
    from == to || dependents(entities, groups, to).contains(&from)
}

/// Push starts later where predecessors require it, an entity's own or its groups'. Returns the
/// ids that moved, in dependency order. Entities whose dates already satisfy their predecessors
/// are untouched, and one without a date gets one only from its own. `None`, with nothing changed,
/// if the links contain a cycle.
pub fn reschedule(entities: &mut [Entity], groups: &[Group]) -> Option<Vec<EntityId>> {
    let network = Network::new(entities, groups);
    let order = network.order(entities)?;
    let mut required: Vec<Option<Timestamp>> = vec![None; network.after.len()];
    let mut moved = Vec::new();
    for i in order {
        // When this node is reached: for an entity its start, for a group what it waits for.
        let mut at = required[i];
        if let Some(e) = entities.get_mut(i) {
            if let Some(required) = at
                && e.lifespan.start.is_none_or(|s| s < required)
            {
                push(e, required);
                moved.push(e.id);
            }
            at = e.lifespan.start;
        }
        let Some(at) = at else { continue };
        for &(to, lag) in &network.after[i] {
            let next = Timestamp(at.0.saturating_add(lag));
            required[to] = required[to].max(Some(next));
        }
    }
    Some(moved)
}

/// Install `e` at `start`, later than it was. It keeps its duration.
fn push(e: &mut Entity, start: Timestamp) {
    let old = e.lifespan.start.replace(start);
    if let Some(end) = e.lifespan.end {
        e.lifespan.end = Some(match old {
            Some(s) => Timestamp(end.0.saturating_add(start.0 - s.0)),
            None if end > start => end,
            None => Timestamp(start.0.saturating_add(DAY)),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Predecessor;
    use crate::time::Lifespan;
    use glam::DVec3;

    fn task(id: u32, start: Option<i64>, after: &[(u32, i64)]) -> Entity {
        Entity {
            lifespan: Lifespan {
                start: start.map(Timestamp),
                end: None,
            },
            predecessors: after
                .iter()
                .map(|&(p, lag)| Predecessor {
                    id: EntityId(p),
                    lag,
                })
                .collect(),
            ..Entity::boxed(id, format!("t{id}"), DVec3::ZERO, DVec3::ONE, [1.0; 3])
        }
    }

    fn starts(v: &[Entity]) -> Vec<Option<i64>> {
        v.iter().map(|e| e.lifespan.start.map(|t| t.0)).collect()
    }

    #[test]
    fn pushes_later_and_ripples() {
        // 1 → 2 → 3, and 1 → 3: 3 waits for the later of its two predecessors.
        let mut v = vec![
            task(1, Some(100), &[]),
            task(2, Some(50), &[(1, 10)]),
            task(3, Some(0), &[(2, 5), (1, 0)]),
        ];
        assert_eq!(reschedule(&mut v, &[]).unwrap(), [EntityId(2), EntityId(3)]);
        assert_eq!(starts(&v), [Some(100), Some(110), Some(115)]);
        assert!(
            reschedule(&mut v, &[]).unwrap().is_empty(),
            "consistent dates stay put"
        );
    }

    #[test]
    fn dependents_are_all_that_install_after_directly_or_not() {
        // 1 → 2 → 4 and 1 → 3 → 4 → 5, 6 on its own, and 7 after one that is gone.
        let v = [
            task(5, None, &[(4, 0)]),
            task(1, None, &[]),
            task(2, None, &[(1, 0)]),
            task(3, None, &[(1, 0)]),
            task(4, None, &[(2, 0), (3, 0)]),
            task(6, None, &[]),
            task(7, None, &[(9, 0)]),
        ];
        let after = |id| dependents(&v, &[], EntityId(id));
        assert_eq!(after(2), [4, 5].map(EntityId).into());
        assert_eq!(after(1), [2, 3, 4, 5].map(EntityId).into());
        assert!(after(5).is_empty() && after(6).is_empty() && after(9).is_empty());
    }

    #[test]
    fn never_pulls_earlier() {
        let mut v = vec![task(1, Some(0), &[]), task(2, Some(500), &[(1, 10)])];
        assert!(reschedule(&mut v, &[]).unwrap().is_empty());
        assert_eq!(starts(&v), [Some(0), Some(500)]);
    }

    #[test]
    fn keeps_durations_and_handles_undated() {
        let mut v = vec![task(1, Some(100), &[]), task(2, Some(0), &[(1, 0)])];
        v[1].lifespan.end = Some(Timestamp(40));
        reschedule(&mut v, &[]).unwrap();
        assert_eq!(
            v[1].lifespan.end,
            Some(Timestamp(140)),
            "a pushed entity keeps its duration"
        );
        // An undated predecessor (already existing) doesn't constrain; an undated successor
        // gets a date.
        let mut v = vec![
            task(1, None, &[]),
            task(2, None, &[(1, 0)]),
            task(3, None, &[(4, 7)]),
            task(4, Some(10), &[]),
        ];
        reschedule(&mut v, &[]).unwrap();
        assert_eq!(starts(&v), [None, None, Some(17), Some(10)]);
    }

    #[test]
    fn cycles_are_detected() {
        let v = vec![
            task(1, None, &[]),
            task(2, None, &[(1, 0)]),
            task(3, None, &[(2, 0)]),
        ];
        assert!(
            creates_cycle(&v, &[], EntityId(3), EntityId(1)),
            "1 after 3 would loop"
        );
        assert!(
            !creates_cycle(&v, &[], EntityId(1), EntityId(3)),
            "3 after 1 is already implied"
        );
        assert!(creates_cycle(&v, &[], EntityId(2), EntityId(2)));
    }

    fn group(id: u32, parent: Option<u32>, after: &[(u32, i64)]) -> Group {
        Group {
            id: GroupId(id),
            name: format!("g{id}"),
            parent: parent.map(GroupId),
            elevation: None,
            predecessors: after
                .iter()
                .map(|&(p, lag)| GroupLink {
                    id: GroupId(p),
                    lag,
                })
                .collect(),
            note: String::new(),
        }
    }

    fn within(group: u32, e: Entity) -> Entity {
        Entity {
            group: Some(GroupId(group)),
            ..e
        }
    }

    /// The worked example in ADR 0015, in days.
    #[test]
    fn a_group_waits_for_the_last_of_another() {
        let groups = [group(1, None, &[]), group(2, None, &[(1, 1)])];
        let mut v = vec![
            within(1, task(1, Some(0), &[])),
            within(1, task(2, Some(0), &[])),
            within(2, task(3, Some(4), &[(1, 3)])),
            within(2, task(4, Some(1), &[])),
        ];
        assert_eq!(reschedule(&mut v, &groups), Some(vec![]));
        v[1].lifespan.start = Some(Timestamp(5));
        reschedule(&mut v, &groups).unwrap();
        assert_eq!(starts(&v), [Some(0), Some(5), Some(6), Some(6)]);
    }

    #[test]
    fn an_empty_group_passes_its_wait_on_and_nesting_counts() {
        // 2 is empty. 4 is in 3, and 5 in 4.
        let groups = [
            group(1, None, &[]),
            group(2, None, &[(1, 10)]),
            group(3, None, &[(2, 1)]),
            group(4, Some(3), &[]),
            group(5, Some(4), &[]),
        ];
        let mut v = vec![
            within(5, task(1, Some(0), &[])),
            within(1, task(2, Some(100), &[])),
        ];
        reschedule(&mut v, &groups).unwrap();
        assert_eq!(starts(&v), [Some(111), Some(100)]);
        assert_eq!(topological_order(&v, &groups), Some(vec![1, 0]));
        let after = groups_after(&v, &groups, GroupId(2));
        assert_eq!(after, [2, 3, 4, 5].map(GroupId).into());
        let after = groups_after(&v, &groups[..1], GroupId(1));
        assert_eq!(after, [1].map(GroupId).into(), "with no links yet");
    }

    #[test]
    fn what_is_already_there_waits_for_no_group() {
        // In the second group: 2 is there, 3 follows it, and 4 follows new work.
        let groups = [group(1, None, &[]), group(2, None, &[(1, 10)])];
        let mut v = vec![
            within(1, task(1, Some(100), &[(2, 0)])),
            within(2, task(2, None, &[])),
            within(2, task(3, None, &[(2, 5)])),
            within(2, task(4, None, &[(1, 5)])),
        ];
        assert_eq!(reschedule(&mut v, &groups), Some(vec![EntityId(4)]));
        assert_eq!(starts(&v), [Some(100), None, None, Some(110)]);
        assert_eq!(reschedule(&mut v, &groups), Some(vec![]), "settled");
        let order = topological_order(&v, &groups).unwrap();
        assert_eq!(order, [1, 2, 0, 3], "what is there first");
        // Installing it after all would have it wait for what stands on it.
        v[1].lifespan.start = Some(Timestamp(0));
        assert_eq!(reschedule(&mut v, &groups), None);
    }

    #[test]
    fn loops_through_groups_are_found() {
        // 1 is in the first group and waits for 2, in the group that waits for the first.
        let groups = [group(1, None, &[]), group(2, None, &[(1, 0)])];
        let mut v = vec![
            within(1, task(1, Some(0), &[])),
            within(2, task(2, Some(0), &[])),
        ];
        assert!(creates_cycle(&v, &groups, EntityId(2), EntityId(1)));
        assert!(!creates_cycle(&v, &groups, EntityId(1), EntityId(2)));
        v[0].predecessors.push(Predecessor {
            id: EntityId(2),
            lag: 5,
        });
        let before = v.clone();
        assert_eq!(reschedule(&mut v, &groups), None);
        assert_eq!(v, before);
        // A group can't wait for one it is in, or that is in it.
        for (outer, inner) in [(&[][..], &[(1, 0)][..]), (&[(2, 0)], &[])] {
            let nested = [group(1, None, outer), group(2, Some(1), inner)];
            assert_eq!(topological_order(&[], &nested), None);
        }
    }
}
