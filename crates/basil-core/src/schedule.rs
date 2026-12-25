//! Install logic drives the dates. Every entity installs no earlier than each of its
//! [`Predecessor`]s plus the link's lag (SCH-001). After every change the engine enforces this by
//! pushing starts later, never earlier, in dependency order, so a later predecessor ripples
//! downstream. A pushed entity keeps its duration (a removal date moves with it).

use crate::scene::{Entity, EntityId, topological_order};
use crate::time::Timestamp;
use std::collections::{HashMap, HashSet};

pub const DAY: i64 = 86_400;
/// Lag of a new link when none is given: the next day.
pub const DEFAULT_LAG: i64 = DAY;

/// The earliest start `e`'s predecessors allow, or `None` if none constrain it (no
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

/// Whether `a` installs after `b`, directly or through other links.
pub fn depends_on(entities: &[Entity], a: EntityId, b: EntityId) -> bool {
    let index: HashMap<EntityId, &Entity> = entities.iter().map(|e| (e.id, e)).collect();
    let mut stack = vec![a];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(e) = index.get(&id) {
            for p in &e.predecessors {
                if p.id == b {
                    return true;
                }
                stack.push(p.id);
            }
        }
    }
    false
}

/// Everything that installs after `id`, directly or through other links. For one pair,
/// [`depends_on`] is enough; for many, this looks at the links only once.
pub fn dependents(entities: &[Entity], id: EntityId) -> HashSet<EntityId> {
    let mut after: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
    for e in entities {
        for p in &e.predecessors {
            after.entry(p.id).or_default().push(e.id);
        }
    }
    let mut found = HashSet::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        let next = after.get(&id).into_iter().flatten();
        stack.extend(next.filter(|next| found.insert(**next)));
    }
    found
}

/// Whether linking "`to` installs after `from`" would close a cycle.
pub fn creates_cycle(entities: &[Entity], from: EntityId, to: EntityId) -> bool {
    from == to || depends_on(entities, from, to)
}

/// Push starts later where predecessors require it. Returns the ids that moved, in dependency
/// order. Entities whose dates already satisfy their predecessors are untouched. Does nothing
/// if the links contain a cycle (the engine never lets one in).
pub fn reschedule(entities: &mut [Entity]) -> Vec<EntityId> {
    let Some(order) = topological_order(entities) else {
        return vec![];
    };
    let mut starts: HashMap<EntityId, Option<Timestamp>> =
        entities.iter().map(|e| (e.id, e.lifespan.start)).collect();
    let mut moved = Vec::new();
    for i in order {
        let e = &mut entities[i];
        let Some(required) = earliest_start(e, |id| starts.get(&id).copied().flatten()) else {
            continue;
        };
        let old = e.lifespan.start;
        if old.is_some_and(|s| s >= required) {
            continue;
        }
        e.lifespan.start = Some(required);
        if let Some(end) = e.lifespan.end {
            e.lifespan.end = Some(match old {
                Some(s) => Timestamp(end.0.saturating_add(required.0 - s.0)),
                None if end > required => end,
                None => Timestamp(required.0.saturating_add(DAY)),
            });
        }
        starts.insert(e.id, Some(required));
        moved.push(e.id);
    }
    moved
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
        assert_eq!(reschedule(&mut v), [EntityId(2), EntityId(3)]);
        assert_eq!(starts(&v), [Some(100), Some(110), Some(115)]);
        assert!(reschedule(&mut v).is_empty(), "consistent dates stay put");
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
        assert_eq!(dependents(&v, EntityId(2)), [4, 5].map(EntityId).into());
        for id in (1..=9).map(EntityId) {
            let after = v.iter().map(|e| e.id);
            let after = after.filter(|other| depends_on(&v, *other, id)).collect();
            assert_eq!(dependents(&v, id), after, "{id:?}");
        }
    }

    #[test]
    fn never_pulls_earlier() {
        let mut v = vec![task(1, Some(0), &[]), task(2, Some(500), &[(1, 10)])];
        assert!(reschedule(&mut v).is_empty());
        assert_eq!(starts(&v), [Some(0), Some(500)]);
    }

    #[test]
    fn keeps_durations_and_handles_undated() {
        let mut v = vec![task(1, Some(100), &[]), task(2, Some(0), &[(1, 0)])];
        v[1].lifespan.end = Some(Timestamp(40));
        reschedule(&mut v);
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
        reschedule(&mut v);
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
            creates_cycle(&v, EntityId(3), EntityId(1)),
            "1 after 3 would loop"
        );
        assert!(
            !creates_cycle(&v, EntityId(1), EntityId(3)),
            "3 after 1 is already implied"
        );
        assert!(creates_cycle(&v, EntityId(2), EntityId(2)));
    }
}
