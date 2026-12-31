//! Phasing a building: sequencing groups one after another (ADR 0015), and regrouping it by a
//! property.

use crate::Session;
use basil_core::schedule::{DAY, reschedule};
use basil_core::{
    Command, EngineError, Entity, Group, GroupId, GroupLink, Lifespan, Scene, Timestamp,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

/// Which group a sequence starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SequenceOrder {
    /// The lowest first, by the elevations the model gives its storeys. If any group has none, by
    /// the middle height of the undersides of what is in each, so one deep pile doesn't put its
    /// storey below the rest.
    #[default]
    Height,
    /// As the panel lists them: by what installs first now.
    Listed,
}

/// The name of the group for elements without the property a model is grouped by.
pub const OTHER: &str = "Other";

/// What sequencing would do.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequenced {
    /// The groups in order.
    pub groups: Vec<GroupId>,
    /// When the first element in them installs, and the last.
    pub dates: Option<(Timestamp, Timestamp)>,
    pub(crate) commands: Vec<Command>,
}

fn invalid(reason: &str) -> EngineError {
    EngineError::InvalidEdit {
        reason: reason.into(),
    }
}

/// For each entity, which of `groups` it is in at any depth.
fn homes(scene: &Scene, groups: &[GroupId]) -> Vec<Option<usize>> {
    let places: HashMap<GroupId, usize> = groups.iter().copied().zip(0..).collect();
    let homes: HashMap<GroupId, usize> = scene
        .groups()
        .iter()
        .filter_map(|g| {
            let path = scene.group_path(g.id);
            let home = path.iter().find_map(|g| places.get(&g.id))?;
            Some((g.id, *home))
        })
        .collect();
    let home = |e: &Entity| e.group.and_then(|g| homes.get(&g).copied());
    scene.entities().iter().map(home).collect()
}

/// The groups to sequence in `parent` (or at the top): its own that hold something to install, or,
/// while there is only one, such as a site's one building, the ones in that. With each entity's.
fn stages(
    scene: &Scene,
    mut parent: Option<GroupId>,
) -> Option<(Vec<GroupId>, Vec<Option<usize>>)> {
    loop {
        let own = scene.groups().iter().filter(|g| g.parent == parent);
        let mut own: Vec<GroupId> = own.map(|g| g.id).collect();
        let mut used = vec![false; own.len()];
        // What has no date is already there.
        for (e, home) in scene.entities().iter().zip(homes(scene, &own)) {
            if let Some(home) = home.filter(|_| e.lifespan.start.is_some()) {
                used[home] = true;
            }
        }
        let mut used = used.into_iter();
        own.retain(|_| used.next() == Some(true));
        match own[..] {
            [] => return None,
            [only] => parent = Some(only),
            _ => {
                let homes = homes(scene, &own);
                return Some((own, homes));
            }
        }
    }
}

/// How high each of `groups` is, to compare: its elevation, if all have one, then the middle height
/// of the undersides of its elements. Both in whole centimeters: any closer is level.
fn heights(scene: &Scene, groups: &[GroupId], homes: &[Option<usize>]) -> Vec<(i64, i64)> {
    let centimeters = |z: f64| (z * 100.0).round() as i64;
    let elevation = |id: &GroupId| scene.group(*id)?.elevation.map(centimeters);
    let elevations: Option<Vec<i64>> = groups.iter().map(elevation).collect();
    let elevations = elevations.unwrap_or_else(|| vec![0; groups.len()]);
    let mut undersides = vec![Vec::new(); groups.len()];
    for (e, home) in scene.entities().iter().zip(homes) {
        if let Some(home) = home {
            undersides[*home].push(e.world_bounds().min.z);
        }
    }
    let middle = |mut z: Vec<f64>| {
        let middle = z.len() / 2;
        let (_, z, _) = z.select_nth_unstable_by(middle, f64::total_cmp);
        centimeters(*z)
    };
    let undersides = undersides.into_iter().map(middle);
    elevations.into_iter().zip(undersides).collect()
}

/// `lifespan` moved by `seconds`, with its duration. What was already there still is, and comes out
/// with the work around it.
fn moved(lifespan: Lifespan, seconds: i64) -> Lifespan {
    let by = |t: Timestamp| Timestamp(t.0.saturating_add(seconds));
    Lifespan {
        start: lifespan.start.map(by),
        end: lifespan.end.map(by),
    }
}

/// The groups in `parent` (or the project's own), one after another: each moves as a block to
/// start `lag` seconds after the last install of the one before. Links between elements stay, and
/// still push what they must.
///
/// # Errors
///
/// When there are no two groups to put in order, or the links between elements say otherwise.
pub fn sequenced(
    scene: &Scene,
    parent: Option<GroupId>,
    lag: i64,
    order: SequenceOrder,
) -> Result<Sequenced, EngineError> {
    if lag < 0 {
        return Err(invalid("the days between can't be negative"));
    }
    let (stages, homes) = stages(scene, parent)
        .ok_or_else(|| invalid("a sequence needs two groups or more with elements to install"))?;
    let mut places: Vec<usize> = (0..stages.len()).collect();
    match order {
        SequenceOrder::Height => {
            let heights = heights(scene, &stages, &homes);
            places.sort_by_key(|&i| heights[i]);
        }
        SequenceOrder::Listed => {
            let homes: HashMap<_, _> = scene.entities().iter().map(|e| e.id).zip(&homes).collect();
            let mut first = vec![usize::MAX; stages.len()];
            for (at, e) in scene.installation_order().into_iter().enumerate() {
                if let Some(home) = homes[&e.id] {
                    first[*home] = first[*home].min(at);
                }
            }
            places.sort_by_key(|&i| first[i]);
        }
    }

    let mut groups = scene.groups().to_vec();
    let links: HashMap<GroupId, Option<GroupLink>> = places
        .iter()
        .enumerate()
        .map(|(at, &i)| {
            let before = at.checked_sub(1).map(|at| stages[places[at]]);
            (stages[i], before.map(|id| GroupLink { id, lag }))
        })
        .collect();
    for g in &mut groups {
        if let Some(link) = links.get(&g.id) {
            g.predecessors.retain(|p| !links.contains_key(&p.id));
            g.predecessors.extend(*link);
        }
    }
    let ordered: Vec<GroupId> = places.iter().map(|&i| stages[i]).collect();
    if groups == scene.groups() {
        let dates = span(scene.entities(), &homes);
        return Ok(Sequenced {
            groups: ordered,
            dates,
            commands: vec![],
        });
    }

    // One stage at a time, so what a stage is pushed to by its elements' own links counts for the
    // next. Without such links there is nothing to push.
    let linked = scene.entities().iter().any(|e| !e.predecessors.is_empty());
    let mut entities = scene.entities().to_vec();
    let looped = || invalid("the links between elements already put these groups in another order");
    let mut last: Option<Timestamp> = None;
    for stage in places {
        let own = |(e, home): (&Entity, &Option<usize>)| {
            (*home == Some(stage)).then_some(e.lifespan.start).flatten()
        };
        let first = scene.entities().iter().zip(&homes).filter_map(own).min();
        if let Some((first, last)) = first.zip(last) {
            let by = last.0.saturating_add(lag).saturating_sub(first.0);
            let was = scene.entities().iter().zip(&homes);
            for (e, (was, home)) in entities.iter_mut().zip(was) {
                if *home == Some(stage) {
                    e.lifespan = moved(was.lifespan, by);
                }
            }
            if linked {
                reschedule(&mut entities, &[]).ok_or_else(looped)?;
            }
        }
        last = entities.iter().zip(&homes).filter_map(own).max();
    }
    reschedule(&mut entities, &groups).ok_or_else(looped)?;
    let dates = span(&entities, &homes);
    let was = scene.entities().iter();
    let changed: Vec<Entity> = entities
        .into_iter()
        .zip(was)
        .filter_map(|(e, was)| (e.lifespan != was.lifespan).then_some(e))
        .collect();
    Ok(Sequenced {
        groups: ordered,
        dates,
        commands: vec![Command::RestoreEntities {
            missing: scene.missing_route_targets(&changed),
            entities: changed,
            groups: Some(groups),
        }],
    })
}

/// The first and last install in any of the groups.
fn span(entities: &[Entity], homes: &[Option<usize>]) -> Option<(Timestamp, Timestamp)> {
    let own = entities
        .iter()
        .zip(homes)
        .filter(|(_, home)| home.is_some());
    let starts = || own.clone().filter_map(|(e, _)| e.lifespan.start);
    starts().min().zip(starts().max())
}

impl Session {
    /// See [`sequenced`]. Undoable. The same sequence again changes nothing.
    pub fn sequence(
        &mut self,
        parent: Option<GroupId>,
        lag: i64,
        order: SequenceOrder,
    ) -> Result<(), EngineError> {
        let plan = sequenced(self.engine().scene(), parent, lag, order)?;
        self.edit("Sequence", &plan.commands)
    }

    /// Replace the groups with one for each value of a text property, named after it, and
    /// [`OTHER`] for elements without one. Spellings that differ only in case are one value. No
    /// date, pose or link between elements changes, but links between the old groups go with
    /// them. A group with elements of only one storey keeps its elevation. Undoable. Grouping the
    /// same way again changes nothing.
    pub fn group_by(&mut self, property: &str) -> Result<(), EngineError> {
        let scene = self.engine().scene();
        let mut names: Vec<&str> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        let homes: Vec<Option<usize>> = scene
            .entities()
            .iter()
            .map(|e| {
                let name = e.text(property).map(str::trim).filter(|n| !n.is_empty())?;
                Some(*places.entry(name.to_lowercase()).or_insert_with(|| {
                    names.push(name);
                    names.len() - 1
                }))
            })
            .collect();
        if names.is_empty() {
            return Err(invalid(&format!("no element has a {property}")));
        }
        if homes.contains(&None) && !places.contains_key(&OTHER.to_lowercase()) {
            places.insert(OTHER.to_lowercase(), names.len());
            names.push(OTHER);
        }
        let other = places.get(&OTHER.to_lowercase()).copied().unwrap_or(0);
        let homes: Vec<usize> = homes.into_iter().map(|h| h.unwrap_or(other)).collect();

        let old = scene.groups();
        let same = old.len() == names.len()
            && old
                .iter()
                .zip(&names)
                .all(|(g, name)| g.name == *name && g.parent.is_none())
            && scene
                .entities()
                .iter()
                .zip(&homes)
                .all(|(e, home)| e.group == Some(old[*home].id));
        if same {
            return Ok(());
        }
        let last = old.iter().map(|g| g.id.0).max().unwrap_or(0);
        let ids: Vec<GroupId> = (0..names.len() as u32)
            .map(|i| last.checked_add(i + 1).map(GroupId))
            .collect::<Option<_>>()
            .ok_or_else(|| invalid("the project has no room for that many groups"))?;
        // The storey each element is in now, and what those in each new group agree on.
        let mut elevations: Vec<Option<Option<f64>>> = vec![None; names.len()];
        for (e, home) in scene.entities().iter().zip(&homes) {
            let path = e.group.map_or(vec![], |g| scene.group_path(g));
            let own = path.iter().rev().find_map(|g| g.elevation);
            let agreed = elevations[*home].get_or_insert(own);
            *agreed = agreed.filter(|z| own == Some(*z));
        }
        let groups = ids.iter().zip(&names).zip(elevations);
        let groups = groups.map(|((id, name), elevation)| Group {
            id: *id,
            name: (*name).into(),
            parent: None,
            elevation: elevation.flatten(),
            predecessors: vec![],
            note: String::new(),
        });
        let entities: Vec<Entity> = scene
            .entities()
            .iter()
            .zip(homes)
            .map(|(e, home)| Entity {
                group: Some(ids[home]),
                ..e.clone()
            })
            .collect();
        let command = Command::RestoreEntities {
            missing: scene.missing_route_targets(&entities),
            entities,
            groups: Some(groups.collect()),
        };
        self.edit(&format!("Group by {property}"), &[command])
    }

    /// Install logic: everything in group `to` installs after everything in `from`, at least
    /// `lag` seconds later. Undoable; rejected if it would close a loop.
    pub fn link_groups(&mut self, from: GroupId, to: GroupId, lag: i64) -> Result<(), EngineError> {
        let lag = Some(lag);
        self.edit("Link groups", &[Command::LinkGroups { from, to, lag }])
    }

    pub fn unlink_groups(&mut self, from: GroupId, to: GroupId) -> Result<(), EngineError> {
        self.edit("Unlink groups", &[Command::UnlinkGroups { from, to }])
    }
}

/// A lag in whole days, or hours when it isn't: `"1 day"`, `"36 hours"`.
pub fn lag_text(lag: i64) -> String {
    let (n, unit) = if lag % DAY == 0 {
        (lag / DAY, "day")
    } else {
        (lag / 3600, "hour")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}
