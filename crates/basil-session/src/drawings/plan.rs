//! Floor plans, in meters: what a cut above each floor goes through, what shows below it and what
//! is overhead. Sheets draw them to scale and DXF files keep them as they are.

use super::outline::{P2, cut, seen, triangles};
use super::steps::{Part, Step};
use crate::Kind;
use basil_core::{Aabb, Entity, EntityId, Scene, Vec3, props};
use std::collections::HashMap;

/// Plans are cut this far above the floor (m): over a counter and through a window.
const CUT: f64 = 1.2;
/// Walls that start within this of each other stand on one floor (m).
const ONE_FLOOR: f64 = 1.5;
/// What is lower than a person doesn't make a floor (m).
const PERSON: f64 = 1.8;
/// How deep a floor's own slab can be (m).
const SLAB: f64 = 1.0;
/// The work area reaches this far past the work (m).
pub const AROUND: f64 = 1.5;

/// A level people stand on.
#[derive(Clone, Debug, PartialEq)]
pub struct Floor {
    pub name: String,
    pub z: f64,
}

/// One element in a plan. Each outline is empty if that part of it doesn't show.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub id: EntityId,
    pub part: Part,
    pub kind: Kind,
    /// Where the cut goes through it.
    pub cut: Vec<Vec<P2>>,
    /// What shows below the cut.
    pub seen: Vec<Vec<P2>>,
    /// What is above the cut.
    pub over: Vec<Vec<P2>>,
    /// The highest point below the cut: what is higher covers what is lower.
    pub top: f64,
    pub center: P2,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub floor: usize,
    /// In drawing order: the lowest first.
    pub drawn: Vec<Drawn>,
    /// Around each place there is work, unless hoarding is.
    pub work_areas: Vec<Vec<P2>>,
    /// Where each crane stands and how far it reaches (m).
    pub cranes: Vec<(P2, f64)>,
    /// Each room's name and corners.
    pub rooms: Vec<(String, [P2; 2])>,
}

impl Plan {
    /// The corners of what is there to stay, or was before this phase.
    pub fn building(&self) -> Option<[P2; 2]> {
        let lasting = self.drawn.iter().filter(|d| {
            !matches!(d.part, Part::Temporary | Part::TakenDown) && d.kind != Kind::Crane
        });
        let points = lasting.flat_map(|d| d.cut.iter().chain(&d.seen).flatten());
        points.fold(None, |corners, p| {
            let [min, max] = corners.unwrap_or([*p, *p]);
            Some([
                [min[0].min(p[0]), min[1].min(p[1])],
                [max[0].max(p[0]), max[1].max(p[1])],
            ])
        })
    }
}

/// An element with its place in the drawing: bounds in meters from the drawing's origin.
pub struct Placed<'a> {
    pub entity: &'a Entity,
    pub kind: Kind,
    pub bounds: Aabb,
}

/// The floors of a building, lowest first: where its walls and columns stand. There is always one.
pub fn floors(scene: &Scene, all: &[Placed<'_>]) -> Vec<Floor> {
    // The part of a wall over a door doesn't stand on a floor.
    let stands = |p: &&Placed<'_>| {
        p.bounds.max.z - p.bounds.min.z > PERSON
            && matches!(
                p.kind,
                Kind::Wall | Kind::Column | Kind::Partition | Kind::CurtainWall | Kind::Door
            )
    };
    let mut feet: Vec<&Placed<'_>> = all.iter().filter(stands).collect();
    feet.sort_by(|a, b| a.bounds.min.z.total_cmp(&b.bounds.min.z));
    let mut levels: Vec<Vec<&Placed<'_>>> = Vec::new();
    for p in &feet {
        match levels.last_mut() {
            Some(level) if p.bounds.min.z - level[0].bounds.min.z < ONE_FLOOR => level.push(p),
            _ => levels.push(vec![p]),
        }
    }
    // A parapet or a stray wall isn't a floor.
    let few = feet.len() / 50;
    levels.retain(|level| level.len() > few);
    if levels.is_empty() {
        let lowest = all.iter().map(|p| p.bounds.min.z).reduce(f64::min);
        return vec![Floor {
            name: "Plan".into(),
            z: lowest.unwrap_or(0.0),
        }];
    }
    let mut floors: Vec<Floor> = Vec::new();
    for (i, level) in levels.iter().enumerate() {
        // The height most of them stand at, to the centimeter, and the storey most of them are on.
        let z = most(
            level
                .iter()
                .map(|p| (p.bounds.min.z * 100.0).round() as i64),
        );
        let name = most(level.iter().filter_map(|p| storey(scene, p.entity)));
        floors.push(Floor {
            name: name.unwrap_or_else(|| format!("Level {}", i + 1)),
            z: z.map_or(level[0].bounds.min.z, |cm| cm as f64 / 100.0),
        });
    }
    floors
}

/// The storey an element is on, if the model it came from says.
fn storey(scene: &Scene, e: &Entity) -> Option<String> {
    let named = e.text(props::STOREY).map(String::from);
    named.or_else(|| {
        let path = scene.group_path(e.group?);
        let storey = path.iter().rev().find(|g| g.elevation.is_some());
        storey.map(|g| g.name.clone())
    })
}

/// The value that comes up most, and the smaller of two that come up as often.
fn most<T: Ord + std::hash::Hash + Clone>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: HashMap<T, usize> = HashMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    let mut counts: Vec<(T, usize)> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts.into_iter().next().map(|(v, _)| v)
}

/// Which of `floors` something is on. A slab is on the floor it makes, and what hangs under a slab
/// is on the floor below.
pub fn floor_at(floors: &[Floor], bounds: &Aabb) -> usize {
    let reaches = |f: &Floor| bounds.max.z > f.z - 0.05 && bounds.min.z > f.z - SLAB;
    floors.iter().rposition(reaches).unwrap_or_else(|| {
        let below = floors.iter().take_while(|f| f.z <= bounds.min.z).count();
        below.saturating_sub(1)
    })
}

/// Whether something lies under everything else on a floor.
pub fn flat(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Slab | Kind::Roof | Kind::Footing | Kind::Covering
    )
}

/// The floors a step has work on, with how many elements change on each. A slab shows on the plan
/// of the floor below it too, so it calls for a plan of its own only if that one isn't drawn.
pub fn floors_with_work(floors: &[Floor], all: &[Placed<'_>], step: &Step) -> Vec<(usize, usize)> {
    let mut standing = vec![0; floors.len()];
    let mut lying = vec![0; floors.len()];
    let mut foot = None;
    for p in all.iter().filter(|p| step.changes(p.entity)) {
        let floor = floor_at(floors, &p.bounds);
        if p.kind == Kind::Crane {
            // A jib is over every floor, but the crane stands on one.
            foot = Some(foot.map_or(floor, |f: usize| f.min(floor)));
        } else if flat(p.kind) && p.bounds.min.z < floors[floor].z - 0.05 {
            lying[floor] += 1;
        } else {
            standing[floor] += 1;
        }
    }
    if let Some(floor) = foot {
        standing[floor] += 1;
    }
    let mut work: Vec<(usize, usize)> = Vec::new();
    for (floor, (standing, lying)) in standing.into_iter().zip(lying).enumerate() {
        let below = work.last().is_some_and(|(f, _)| f + 1 == floor);
        if standing > 0 || (lying > 0 && !below) {
            work.push((floor, standing + lying));
        }
    }
    work
}

/// The plan of `floor` during `step`, with the names of `rooms`.
pub fn plan(
    floors: &[Floor],
    floor: usize,
    all: &[Placed<'_>],
    rooms: &[Placed<'_>],
    step: &Step,
    origin: Vec3,
) -> Plan {
    let z = floors[floor].z;
    let at = z + CUT;
    let ceiling = floors.get(floor + 1).map_or(f64::INFINITY, |f| f.z);
    let mut drawn = Vec::new();
    for p in all {
        let Some(part) = step.part(p.entity) else {
            continue;
        };
        let (low, high) = (p.bounds.min.z, p.bounds.max.z);
        if floor > 0 && high < z - SLAB {
            continue;
        }
        let matters = !matches!(part, Part::Existing | Part::Other);
        let overhead = low >= at;
        if overhead && !(matters && (low < ceiling - 0.05 || p.kind == Kind::Crane)) {
            continue;
        }
        let shape = triangles(p.entity, origin);
        let center = p.bounds.center();
        drawn.push(Drawn {
            id: p.entity.id,
            part,
            kind: p.kind,
            cut: cut(&shape, at),
            seen: if overhead {
                Vec::new()
            } else {
                seen(&shape, at)
            },
            over: if overhead {
                seen(&shape, f64::INFINITY)
            } else {
                Vec::new()
            },
            top: high.min(at),
            center: [center.x, center.y],
        });
    }
    drawn.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.id.cmp(&b.id)));

    let hoarded = drawn.iter().any(|d| d.kind == Kind::Hoarding);
    let work = all.iter().filter(|p| {
        step.changes(p.entity) && p.kind != Kind::Crane && floor_at(floors, &p.bounds) == floor
    });
    let work_areas = if hoarded {
        Vec::new()
    } else {
        areas(work.map(|p| {
            p.entity
                .world_corners()
                .map(|c| [c.x - origin.x, c.y - origin.y])
        }))
    };

    let here = |p: &&Placed<'_>| floor_at(floors, &p.bounds) == floor;
    let rooms = rooms.iter().filter(here).map(|p| {
        let (min, max) = (p.bounds.min, p.bounds.max);
        (p.entity.name.clone(), [[min.x, min.y], [max.x, max.y]])
    });
    Plan {
        floor,
        drawn,
        work_areas,
        cranes: cranes(all, step, origin),
        rooms: rooms.collect(),
    }
}

/// The outlines around work, given the corners of each element. Work within reach of other work
/// shares one.
fn areas(work: impl Iterator<Item = [P2; 8]>) -> Vec<Vec<P2>> {
    let apart = |a: &[P2; 2], b: &[P2; 2]| {
        (0..2).any(|i| a[0][i] > b[1][i] + AROUND * 2.0 || b[0][i] > a[1][i] + AROUND * 2.0)
    };
    let mut places: Vec<([P2; 2], Vec<P2>)> = Vec::new();
    for corners in work {
        let mut points = corners.to_vec();
        let mut bounds = [corners[0], corners[0]];
        for p in &corners {
            for i in 0..2 {
                bounds[0][i] = bounds[0][i].min(p[i]);
                bounds[1][i] = bounds[1][i].max(p[i]);
            }
        }
        // Taking in one place can bring the next within reach.
        while let Some(near) = places.iter().position(|(b, _)| !apart(b, &bounds)) {
            let (b, more) = places.swap_remove(near);
            for i in 0..2 {
                bounds[0][i] = bounds[0][i].min(b[0][i]);
                bounds[1][i] = bounds[1][i].max(b[1][i]);
            }
            points.extend(more);
        }
        // Only the outside of each matters, which keeps this quick with many elements.
        places.push((bounds, hull(points)));
    }
    let around = |points: Vec<P2>| {
        let round = |p: P2| super::page::circle(p, AROUND).into_iter().step_by(4);
        hull(points.into_iter().flat_map(round).collect())
    };
    places
        .into_iter()
        .map(|(_, points)| around(points))
        .collect()
}

/// Each crane there during a step: its mast is the tallest part, and it reaches as far as the
/// farthest corner of what touches it.
fn cranes(all: &[Placed<'_>], step: &Step, origin: Vec3) -> Vec<(P2, f64)> {
    let there = |p: &&Placed<'_>| p.kind == Kind::Crane && step.part(p.entity).is_some();
    let mut parts: Vec<&Placed<'_>> = all.iter().filter(there).collect();
    let height = |p: &Placed<'_>| p.bounds.max.z - p.bounds.min.z;
    parts.sort_by(|a, b| height(b).total_cmp(&height(a)));
    let mut found = Vec::new();
    while !parts.is_empty() {
        let mast = parts.remove(0);
        let near = mast.bounds.max + Vec3::splat(0.5);
        let (low, high) = (mast.bounds.min - Vec3::splat(0.5), near);
        let touches = |b: &Aabb| b.min.cmple(high).all() && b.max.cmpge(low).all();
        let mut own = vec![mast];
        parts.retain(|p| {
            let touching = touches(&p.bounds);
            if touching {
                own.push(p);
            }
            !touching
        });
        let c = mast.bounds.center();
        let corners = own.iter().flat_map(|p| p.entity.world_corners());
        let reach = corners
            .map(|k| (k.x - origin.x - c.x).hypot(k.y - origin.y - c.y))
            .fold(0.0, f64::max);
        if reach > 3.0 {
            found.push(([c.x, c.y], reach));
        }
    }
    found
}

/// The convex outline around points.
pub fn hull(mut points: Vec<P2>) -> Vec<P2> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let half = |points: &mut dyn Iterator<Item = P2>| {
        let mut side: Vec<P2> = Vec::new();
        for p in points {
            while side.len() > 1 && turn(side[side.len() - 2], side[side.len() - 1], p) <= 0.0 {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut outline = half(&mut points.iter().copied());
    outline.extend(half(&mut points.iter().rev().copied()));
    outline
}
