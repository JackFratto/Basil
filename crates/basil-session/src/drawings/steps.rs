//! What happens in each phase: when it runs, and what each element is to it. All of it follows from
//! the dates elements go in and come out.

use crate::Kind;
use crate::describe::{civil, days_from_civil};
use basil_core::props::systems;
use basil_core::schedule::DAY;
use basil_core::{Entity, EntityId, GroupId, Scene, Timestamp, props};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// What each sheet covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Split {
    /// Each of the project's phases ([`Scene::phases`]).
    #[default]
    Phases,
    Months,
    Weeks,
}

/// What an element is to a phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// There before it and after.
    Existing,
    /// Goes in meanwhile, for another phase.
    Other,
    /// Goes in.
    New,
    /// There only while the work goes on.
    Temporary,
    /// Temporary, and comes down in this phase.
    TakenDown,
    /// Comes out.
    Removed,
}

impl Part {
    /// Whether it is gone when the phase is over.
    pub fn comes_out(self) -> bool {
        matches!(self, Part::Removed | Part::TakenDown)
    }

    pub fn label(self) -> &'static str {
        match self {
            Part::Existing => "Existing",
            Part::Other => "Also under way",
            Part::New => "New",
            Part::Temporary => "Temporary",
            Part::TakenDown => "Taken down",
            Part::Removed => "Removed",
        }
    }
}

/// A phase, or a month or week of the program.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub name: String,
    /// The group that is the phase.
    pub group: Option<GroupId>,
    /// The first and last day something goes in or comes out.
    pub from: Timestamp,
    pub to: Timestamp,
    /// The names of the phases it is linked to follow.
    pub after: Vec<String>,
    /// What to say about it on its sheet.
    pub note: String,
    goes_in: HashSet<EntityId>,
    comes_out: HashSet<EntityId>,
}

impl Step {
    /// What `e` is to it, or `None` if it isn't there meanwhile.
    pub fn part(&self, e: &Entity) -> Option<Part> {
        if self.goes_in.contains(&e.id) {
            return Some(if is_temporary(e) {
                Part::Temporary
            } else {
                Part::New
            });
        }
        if self.comes_out.contains(&e.id) {
            return Some(if is_temporary(e) {
                Part::TakenDown
            } else {
                Part::Removed
            });
        }
        let life = e.lifespan;
        if life.start.is_some_and(|s| s > self.to) || life.end.is_some_and(|t| t <= self.from) {
            return None;
        }
        Some(if is_temporary(e) {
            Part::Temporary
        } else if life.start.is_some_and(|s| s >= self.from) {
            Part::Other
        } else {
            Part::Existing
        })
    }

    /// Whether `e` goes in or comes out during it, as part of it.
    pub fn changes(&self, e: &Entity) -> bool {
        self.goes_in.contains(&e.id) || self.comes_out.contains(&e.id)
    }

    /// Whether `e` goes in during the step, for good or for a while.
    pub fn goes_in(&self, e: &Entity) -> bool {
        self.changes(e) && !self.part(e).is_some_and(Part::comes_out)
    }

    /// Days from the first change to the last, both counted.
    pub fn days(&self) -> i64 {
        (self.to.0.div_euclid(DAY) - self.from.0.div_euclid(DAY)) + 1
    }
}

/// Seconds from `a` to `b`, however far apart.
pub fn between(a: Timestamp, b: Timestamp) -> f64 {
    b.0 as f64 - a.0 as f64
}

/// Whether an element is only there for the work: temporary works, and what is due to come out
/// again after it goes in.
pub fn is_temporary(e: &Entity) -> bool {
    matches!(
        Kind::of(e),
        Kind::Crane | Kind::Scaffold | Kind::Shoring | Kind::Hoarding
    ) || e.text(props::SYSTEM) == Some(systems::TEMPORARY)
        || (e.lifespan.start.is_some() && e.lifespan.end.is_some())
}

/// The program in order. Everything with a date goes in during one step and comes out during one.
pub fn steps(scene: &Scene, split: Split) -> Vec<Step> {
    let real = |e: &&Entity| Kind::of(e) != Kind::Space;
    let entities: Vec<&Entity> = scene.entities().iter().filter(real).collect();
    let mut steps = match split {
        Split::Phases => by_phase(scene, &entities),
        Split::Months | Split::Weeks => by_period(&entities, split),
    };
    // What comes out does so in the phase it belongs to, if that is still going on, or else in
    // the last one to have started, which then lasts until it is out.
    let mut last_day: Vec<Timestamp> = steps.iter().map(|s| s.to).collect();
    for e in &entities {
        let Some(t) = e.lifespan.end else { continue };
        let own = steps.iter().position(|s| {
            let member = s.comes_out.contains(&e.id) || s.goes_in.contains(&e.id);
            member && (s.from..=s.to).contains(&t)
        });
        let last = steps.iter().rposition(|s| s.from <= t);
        for s in &mut steps {
            s.comes_out.remove(&e.id);
        }
        let i = own.or(last).unwrap_or(0);
        if let Some(s) = steps.get_mut(i) {
            s.comes_out.insert(e.id);
            last_day[i] = last_day[i].max(t);
        }
    }
    for (s, to) in steps.iter_mut().zip(last_day) {
        s.to = to;
    }
    steps
}

fn by_phase(scene: &Scene, entities: &[&Entity]) -> Vec<Step> {
    let phases = scene.phases();
    let mut found: HashMap<Option<GroupId>, Step> = HashMap::new();
    for e in entities {
        // The day it changes. What goes in and comes out again belongs to when it goes in.
        let Some(day) = e.lifespan.start.or(e.lifespan.end) else {
            continue;
        };
        let phase = e.group.and_then(|g| phases.get(&g)).copied();
        let step = found.entry(phase).or_insert_with(|| {
            let group = phase.and_then(|id| scene.group(id));
            let after = group.iter().flat_map(|g| &g.predecessors);
            let after = after.filter_map(|p| Some(scene.group(p.id)?.name.clone()));
            Step {
                name: match group {
                    Some(g) => g.name.clone(),
                    None if phases.is_empty() => "All work".into(),
                    None => "Work in no phase".into(),
                },
                group: phase,
                from: day,
                to: day,
                after: after.collect(),
                note: group.map_or(String::new(), |g| g.note.clone()),
                goes_in: HashSet::new(),
                comes_out: HashSet::new(),
            }
        });
        step.from = step.from.min(day);
        step.to = step.to.max(day);
        if e.lifespan.start.is_some() {
            step.goes_in.insert(e.id);
        } else {
            step.comes_out.insert(e.id);
        }
    }
    let order = |s: &Step| scene.groups().iter().position(|g| Some(g.id) == s.group);
    let mut steps: Vec<Step> = found.into_values().collect();
    steps.sort_by_key(|s| (s.from, s.to, order(s).unwrap_or(usize::MAX)));
    steps
}

/// A step for each month or week in which something changes.
fn by_period(entities: &[&Entity], split: Split) -> Vec<Step> {
    let mut found: HashMap<i64, Step> = HashMap::new();
    for e in entities {
        let life = e.lifespan;
        for (day, goes_in) in [(life.start, true), (life.end, false)] {
            let Some(day) = day else { continue };
            let first = first_day(day, split);
            let step = found.entry(first).or_insert_with(|| Step {
                name: period_name(first, split),
                group: None,
                from: day,
                to: day,
                after: Vec::new(),
                note: String::new(),
                goes_in: HashSet::new(),
                comes_out: HashSet::new(),
            });
            step.from = step.from.min(day);
            step.to = step.to.max(day);
            let part = if goes_in {
                &mut step.goes_in
            } else {
                &mut step.comes_out
            };
            part.insert(e.id);
        }
    }
    let mut steps: Vec<Step> = found.into_values().collect();
    steps.sort_by_key(|s| s.from);
    steps
}

/// The first day of the month or week `t` is in, as days since 1970.
fn first_day(t: Timestamp, split: Split) -> i64 {
    let day = t.0.div_euclid(DAY);
    if split == Split::Weeks {
        // 1970-01-01 was a Thursday. Weeks start on Monday.
        return day - (day + 3).rem_euclid(7);
    }
    let (y, m, _) = civil(t);
    days_from_civil(y, m, 1)
}

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn period_name(first: i64, split: Split) -> String {
    let (y, m, d) = civil(Timestamp(first.saturating_mul(DAY)));
    let month = MONTHS[m as usize - 1];
    if split == Split::Weeks {
        format!("Week of {} {d}, {y}", month.get(..3).unwrap_or(month))
    } else {
        format!("{month} {y}")
    }
}

/// Which half of a step's work a sheet is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Half {
    Both,
    Out,
    In,
}

impl Half {
    /// Whether the sheet's plans show a part. Temporary work is there for both halves.
    pub(super) fn shows(self, part: Part) -> bool {
        match self {
            Half::Both => true,
            Half::Out => !matches!(part, Part::New | Part::Other),
            Half::In => part != Part::Removed,
        }
    }

    /// Whether the sheet counts a change, so no other sheet does.
    pub(super) fn counts(self, part: Part) -> bool {
        match self {
            Half::Both => true,
            Half::Out => part == Part::Removed,
            Half::In => part != Part::Removed,
        }
    }

    /// `"West wing: removal"`.
    pub(super) fn title(self, name: &str) -> String {
        match self {
            Half::Both => name.into(),
            Half::Out => format!("{name}: removal"),
            Half::In => format!("{name}: new work"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::{Command, Engine, Group, Lifespan, PropertyValue, Vec3};

    fn day(n: i64) -> Timestamp {
        Timestamp(1_803_859_200 + n * DAY)
    }

    fn element(id: u32, group: u32, start: Option<i64>, end: Option<i64>) -> Entity {
        Entity {
            lifespan: Lifespan {
                start: start.map(day),
                end: end.map(day),
            },
            group: Some(GroupId(group)),
            ..Entity::boxed(id, format!("e{id}"), Vec3::ZERO, Vec3::ONE, [0.5; 3])
        }
    }

    fn scene(entities: Vec<Entity>) -> Engine {
        let mut engine = Engine::default();
        let group = |id: u32| Group {
            id: GroupId(id),
            name: format!("g{id}"),
            parent: None,
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        };
        engine
            .dispatch(&Command::SetGroups {
                groups: (1..=3).map(group).collect(),
            })
            .unwrap();
        engine
            .dispatch(&Command::UpsertEntities { entities })
            .unwrap();
        engine
    }

    fn parts(steps: &[Step], e: &Entity) -> Vec<Option<Part>> {
        steps.iter().map(|s| s.part(e)).collect()
    }

    #[test]
    fn a_renovation_reads_as_architects_draw_it() {
        let stays = element(1, 1, None, None);
        let demolished = element(2, 2, None, Some(3));
        let new = element(3, 3, Some(10), None);
        let hoarding = element(4, 2, Some(1), Some(20));
        let all = vec![
            stays.clone(),
            demolished.clone(),
            new.clone(),
            hoarding.clone(),
        ];
        let engine = scene(all);
        let steps = steps(engine.scene(), Split::Phases);
        assert_eq!(steps.len(), 2, "what only exists is no phase");
        assert_eq!((steps[0].from, steps[0].to), (day(1), day(3)));
        use Part::{Existing, New, Removed, TakenDown, Temporary};
        assert_eq!(parts(&steps, &stays), [Some(Existing), Some(Existing)]);
        assert_eq!(parts(&steps, &demolished), [Some(Removed), None]);
        assert_eq!(parts(&steps, &new), [None, Some(New)]);
        // It comes down after the last phase, so the last phase takes it down.
        assert_eq!(parts(&steps, &hoarding), [Some(Temporary), Some(TakenDown)]);
        assert_eq!(steps[1].to, day(20), "and lasts until it is down");
    }

    #[test]
    fn work_for_another_phase_shows_while_it_goes_on() {
        let floor = element(1, 1, Some(0), None);
        let finish = element(2, 1, Some(30), None);
        let above = element(3, 2, Some(10), None);
        let engine = scene(vec![floor.clone(), finish, above.clone()]);
        let steps = steps(engine.scene(), Split::Phases);
        assert_eq!(parts(&steps, &above), [Some(Part::Other), Some(Part::New)]);
        assert_eq!(
            parts(&steps, &floor),
            [Some(Part::New), Some(Part::Existing)]
        );
    }

    #[test]
    fn months_and_weeks_hold_every_change_once() {
        // 2027-03-01 is a Monday.
        let mut crane = element(3, 1, Some(5), Some(40));
        crane
            .properties
            .insert(props::TYPE.into(), PropertyValue::text("Crane"));
        let engine = scene(vec![
            element(1, 1, Some(0), None),
            element(2, 1, Some(6), None),
            crane.clone(),
        ]);
        let months = steps(engine.scene(), Split::Months);
        let names: Vec<_> = months.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["March 2027", "April 2027"]);
        assert_eq!(
            parts(&months, &crane),
            [Some(Part::Temporary), Some(Part::TakenDown)]
        );
        let weeks = steps(engine.scene(), Split::Weeks);
        let names: Vec<_> = weeks.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Week of Mar 1, 2027", "Week of Apr 5, 2027"]);
        assert_eq!(weeks[0].days(), 7);
    }
}
