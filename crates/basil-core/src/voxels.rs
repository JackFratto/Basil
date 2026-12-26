//! The site's ground as columns of solid material: a grid of 0.5 m squares in plan, each with its
//! solid runs from the bottom up, measured to the millimetre. Every terrain tool edits it, and
//! the renderer draws it smooth or as a model in card.
//!
//! Plain ground is one run per column; overhangs and caves are more than one. Positions are world
//! meters, Z-up (ADR 0004): column `(i, j)` covers `origin + [i, j] × size` to
//! `origin + [i + 1, j + 1] × size`, and a run's heights are millimetres above `origin`'s.
//!
//! **The surface.** Heights are exact at the middle of every column (a *node*). Each square of
//! four nodes is two triangles, split along the diagonal whose ends are closer in height, and
//! outside the outermost nodes the ground runs level to the grid's border. Drawing, picking
//! and [`Voxels::surface_at`] all use these triangles, so what is seen is what is picked.
//! They join each column's lowest solid span; a span hanging over it (an overhang) is a block of
//! its own, flat on top and as wide as its column.
//!
//! **Outlines.** A column whose middle is near the outline of something drawn on the ground keeps
//! how far it is from it ([`Outlines`]), so the outline is known far finer than the columns are wide.
//! Where one passes between two nodes the triangles are split along it: at a [`Rim::Cut`] the
//! ground on each side runs level up to it and a vertical face joins them, as in a model cut from
//! card. Heights and distances are linear between nodes, so a straight outline is exact.

use crate::coords::Vec3;
use crate::geom::Ray;
use crate::terrain::Terrain;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// The edge of a column in plan (meters), unless a grid says otherwise.
pub const VOXEL_SIZE: f64 = 0.5;
/// How deep a site goes below its lowest ground at first (meters): the thickness of the model's
/// base at its edges.
pub const BASE_DEPTH: f64 = 4.0;
/// How deep a surface's material goes when it is painted or cut (mm).
pub const SKIN: i32 = 200;
/// The least ground left under a surface dug below its column's base (mm).
const LEAST: i32 = 1000;
/// Columns keep their distance to an outline up to this far from it (meters): farther than any
/// two neighboring nodes are apart (0.71 m, across a square), so both sides of it are known.
pub const EDGE_REACH: f64 = 0.75;
/// Where a cut's outline isn't known on both sides (two of them meet there), ground falling this
/// steeply (rise over run) is still cut.
const SHEER: f64 = 2.0;

/// Solid ground in one column, all of one material: from `bottom` up by `height`, in
/// millimetres above the grid's origin. Serialized as `[bottom, height, material]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "[i64; 3]", into = "[i64; 3]")]
#[ts(type = "[number, number, number]")]
pub struct Run {
    pub bottom: i32,
    pub height: u32,
    pub material: u8,
}

impl Run {
    /// Where it ends (mm).
    #[inline]
    pub fn top(&self) -> i32 {
        self.bottom.saturating_add_unsigned(self.height)
    }
}

impl TryFrom<[i64; 3]> for Run {
    type Error = String;
    fn try_from([bottom, height, material]: [i64; 3]) -> Result<Self, Self::Error> {
        Ok(Run {
            bottom: i32::try_from(bottom).map_err(|e| e.to_string())?,
            height: u32::try_from(height).map_err(|e| e.to_string())?,
            material: u8::try_from(material).map_err(|e| e.to_string())?,
        })
    }
}

impl From<Run> for [i64; 3] {
    fn from(r: Run) -> Self {
        [
            i64::from(r.bottom),
            i64::from(r.height),
            i64::from(r.material),
        ]
    }
}

/// What the ground is made of, as drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub name: String,
    /// sRGB, 0..1.
    pub color: [f32; 3],
}

impl Material {
    pub fn new(name: &str, color: [f32; 3]) -> Self {
        Material {
            name: name.into(),
            color,
        }
    }
}

/// The materials new ground starts with: the site's board first, then the ground a person draws
/// with.
pub fn default_materials() -> Vec<Material> {
    vec![
        Material::new("Card", [0.90, 0.89, 0.86]),
        Material::new("Grass", [0.47, 0.64, 0.36]),
        Material::new("Earth", [0.66, 0.52, 0.38]),
        Material::new("Sand", [0.88, 0.81, 0.62]),
        Material::new("Water", [0.50, 0.70, 0.88]),
        Material::new("Paving", [0.66, 0.66, 0.64]),
    ]
}

/// How the ground changes across an outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Rim {
    /// Only its material does.
    Paint,
    /// It carries on inside as it is up to the outline, and slopes away from it.
    Slope,
    /// It is cut straight up and down.
    Cut,
}

/// The outline passing near a column's middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// How far it is (mm): above zero inside the outline, below zero outside it.
    pub distance: i16,
    pub rim: Rim,
}

impl Edge {
    /// For a column `distance` meters inside the outline (below zero, outside it); none if that
    /// is farther than [`EDGE_REACH`].
    pub fn new(distance: f64, rim: Rim) -> Option<Edge> {
        if distance.is_nan() || distance.abs() > EDGE_REACH {
            return None;
        }
        // (Never zero: a column is on one side or the other.)
        let mm = ((distance.abs() * 1000.0).round() as i16).max(1);
        Some(Edge {
            distance: if distance >= 0.0 { mm } else { -mm },
            rim,
        })
    }

    /// The nearer of two, for a column near both outlines.
    pub fn nearer(a: Option<Edge>, b: Option<Edge>) -> Option<Edge> {
        [a, b]
            .into_iter()
            .flatten()
            .min_by_key(|e| e.distance.unsigned_abs())
    }
}

/// The outlines passing near a column's middle: one where the ground's shape changes and one where
/// only its material does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Outlines {
    /// Of a [`Rim::Slope`] or a [`Rim::Cut`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shape: Option<Edge>,
    /// Of a [`Rim::Paint`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paint: Option<Edge>,
}

impl Outlines {
    pub fn is_empty(&self) -> bool {
        self.shape.is_none() && self.paint.is_none()
    }

    /// These with `edge` in the place of the one of its kind.
    #[must_use]
    pub fn with(self, edge: Edge) -> Outlines {
        if edge.rim == Rim::Paint {
            Outlines {
                paint: Some(edge),
                ..self
            }
        } else {
            Outlines {
                shape: Some(edge),
                ..self
            }
        }
    }

    /// Each in its place, not on the outline itself, and within reach of it.
    fn is_valid(self) -> bool {
        self.shape.is_none_or(|e| e.rim != Rim::Paint)
            && self.paint.is_none_or(|e| e.rim == Rim::Paint)
            && [self.shape, self.paint]
                .iter()
                .flatten()
                .all(|e| e.distance != 0 && f64::from(e.distance).abs() <= EDGE_REACH * 1000.0)
    }
}

/// One column's new runs and outlines: what [`Voxels::edit`] and `Command::EditVoxels` apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ColumnEdit {
    /// The column, `row * columns + column`.
    pub index: u32,
    pub runs: Vec<Run>,
    /// The outlines it is near, if any.
    #[serde(default, skip_serializing_if = "Outlines::is_empty")]
    #[ts(as = "Option<Outlines>", optional)]
    pub edges: Outlines,
}

/// [`Voxels::edges`] as `[column, distance, rim]` for each outline.
mod edges {
    use super::{BTreeMap, Deserialize, Edge, Outlines, Rim, Serialize};
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        map: &BTreeMap<u32, Outlines>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let list: Vec<(u32, i16, Rim)> = map
            .iter()
            .flat_map(|(k, o)| [o.shape, o.paint].into_iter().flatten().map(|e| (*k, e)))
            .map(|(k, e)| (k, e.distance, e.rim))
            .collect();
        list.serialize(s)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<u32, Outlines>, D::Error> {
        let mut map: BTreeMap<u32, Outlines> = BTreeMap::new();
        for (k, distance, rim) in Vec::<(u32, i16, Rim)>::deserialize(d)? {
            let slot = map.entry(k).or_default();
            *slot = slot.with(Edge { distance, rim });
        }
        Ok(map)
    }
}

/// Where a ray met the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundHit {
    /// Distance along the ray.
    pub t: f64,
    /// The unit normal of the face hit: upward on the surface, outward on a side.
    pub normal: Vec3,
}

/// The ground as columns. See the [module docs](self).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Voxels {
    /// The world position of column `(0, 0)`'s south-west corner, and the height runs are
    /// measured from, `[x, y, z]` (meters).
    pub origin: [f64; 3],
    /// The edge of every column in plan (meters).
    pub size: f64,
    pub columns: u32,
    pub rows: u32,
    /// Each column's runs (mm), bottom up, apart and not touching when they share a material:
    /// `runs[row * columns + column]`.
    pub runs: Vec<Vec<Run>>,
    /// Indexed by [`Run::material`].
    pub materials: Vec<Material>,
    /// The outlines near columns, `[column, distance, rim]` each.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "edges")]
    #[ts(as = "Option<Vec<(u32, i16, Rim)>>", optional)]
    pub edges: BTreeMap<u32, Outlines>,
}

/// Where an outline passes between two neighboring nodes: how far from the first to the second
/// (0..1), and how the ground changes there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crossing {
    /// Only its material does.
    Paint(f64),
    /// The ground carries on up to it from the node inside the outline, the first (`true`) or the
    /// second, and slopes away from there to the other.
    Slope(f64, bool),
    /// Cut straight up and down.
    Cut(f64),
}

/// A place where a triangle of the surface is split between two of its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    /// In plan, from the origin (meters).
    at: [f64; 2],
    /// The ground's height on the first corner's side of it, and on the second's.
    z: [f64; 2],
    /// How far it is from the first corner to the second.
    t: f64,
    /// The shape changes there, not just the material.
    sharp: bool,
    /// Which side the ground carries on up to it from, if it slopes away from it on the other: the
    /// first corner's (0) or the second's (1).
    inside: Option<usize>,
}

impl Split {
    /// `crossing` between corners `a` and `b`. Two triangles share those corners, one of them the
    /// other way round: both make it from the same end and [`Split::turned`] it, so that they
    /// agree to the last bit.
    ///
    /// Up to an outline the ground goes on as it comes to each corner: rising by `rise` a step, from
    /// `a` toward `b` and from `b` toward `a`.
    fn new(crossing: Crossing, a: Vec3, b: Vec3, rise: [f64; 2]) -> Split {
        let up_to = |t: f64| [a.z + rise[0] * t, b.z + rise[1] * (1.0 - t)];
        let (t, z, sharp, inside) = match crossing {
            Crossing::Paint(t) => (t, [a.z + (b.z - a.z) * t; 2], false, None),
            Crossing::Slope(t, first) => {
                let side = usize::from(!first);
                (t, [up_to(t)[side]; 2], true, Some(side))
            }
            Crossing::Cut(t) => (t, in_step(up_to(t), rise), true, None),
        };
        Split {
            at: [a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t],
            z,
            t,
            sharp,
            inside,
        }
    }

    #[must_use]
    pub fn turned(self) -> Split {
        Split {
            z: [self.z[1], self.z[0]],
            t: 1.0 - self.t,
            inside: self.inside.map(|side| 1 - side),
            ..self
        }
    }

    /// Where it is, on the first corner's side (0) or the second's (1).
    pub fn point(&self, side: usize) -> Vec3 {
        Vec3::new(self.at[0], self.at[1], self.z[side])
    }

    fn is_cut(&self) -> bool {
        self.z[0] != self.z[1]
    }
}

/// The heights `z` of the ground either side of a cut, coming to it by `rise` a step, without what
/// their rounding to whole millimetres has added. Ground moved up or down in one piece slopes the
/// same on both sides, and stands apart by as much all along the cut: by whole centimetres, as the
/// tools move it. So its contours cross the cut without a gap.
fn in_step(z: [f64; 2], rise: [f64; 2]) -> [f64; 2] {
    /// What rounding can add to each (meters).
    const ROUNDING: f64 = 2.5e-3;
    const STEP: f64 = 0.01;
    let apart = z[0] - z[1];
    let whole = (apart / STEP).round() * STEP;
    // (Ground cut to a level that it meets there has no step at all.)
    let one_piece = (rise[0] + rise[1]).abs() <= ROUNDING || whole == 0.0;
    if one_piece && (apart - whole).abs() <= ROUNDING {
        let middle = (z[0] + z[1]) * 0.5;
        if whole == 0.0 {
            return [middle; 2];
        }
        return [middle + whole * 0.5, middle - whole * 0.5];
    }
    z
}

/// What the ground does just past a corner of a [`Region`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beyond {
    /// It carries on, or ends in another material.
    Same,
    /// It slopes down from here, more than up to here.
    Falls,
    /// A vertical face joins it to ground at this height.
    Step(f64),
}

/// A corner of a [`Region`].
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub at: Vec3,
    /// How much of each corner of the triangle it is, for what varies over the surface.
    pub share: [f64; 3],
    pub beyond: Beyond,
}

/// A convex part of a triangle of the surface, counter-clockwise from above: the fan of triangles
/// around its first corner.
#[derive(Clone, Debug)]
pub struct Region {
    /// The triangle's corner it is around, whose material it is in.
    pub corner: usize,
    pub corners: Vec<Corner>,
}

/// A vertical face between two regions of a triangle. The ground it falls to is on the right,
/// going from its first end to its second.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    /// The triangle's corners on the higher side and on the lower.
    pub upper: usize,
    pub lower: usize,
    /// In plan, from the origin (meters).
    pub ends: [[f64; 2]; 2],
    /// Its top at each end, and its foot.
    pub top: [f64; 2],
    pub foot: [f64; 2],
}

/// Where the three regions of a triangle split between every two of its corners meet: in plan,
/// and the height each corner's region has there, the same where no face is between them.
fn middle_of(s: &[Split; 3]) -> ([f64; 2], [f64; 3]) {
    // Two of the splits are on an outline that shapes the ground, and the third is only where the
    // material changes on one side of it: on that outline, so that it stays straight.
    if let Some(k) = (0..3).find(|&k| !s[k].sharp && s[(k + 1) % 3].sharp && s[(k + 2) % 3].sharp) {
        let (p, q) = (&s[(k + 1) % 3], &s[(k + 2) % 3]);
        let mut z = [(p.z[0] + q.z[1]) * 0.5; 3];
        z[(k + 2) % 3] = (p.z[1] + q.z[0]) * 0.5;
        return ([0, 1].map(|i| (p.at[i] + q.at[i]) * 0.5), z);
    }
    let plan = [0, 1].map(|i| (s[0].at[i] + s[1].at[i] + s[2].at[i]) / 3.0);
    let own = [0, 1, 2].map(|k: usize| (s[k].z[0] + s[(k + 2) % 3].z[1]) * 0.5);
    let joined = [0, 1, 2].map(|k: usize| !s[k].is_cut());
    let z = std::array::from_fn(|k| {
        let (mut sum, mut n) = (own[k], 1.0);
        for other in [(k + 1) % 3, (k + 2) % 3] {
            // (The split between `k` and `other` comes after whichever is first.)
            let between = if other == (k + 1) % 3 { k } else { other };
            let around = joined[(between + 1) % 3] && joined[(between + 2) % 3];
            if joined[between] || around {
                sum += own[other];
                n += 1.0;
            }
        }
        sum / n
    });
    (plan, z)
}

/// The triangle with `corners` (counter-clockwise from above), split between each and the next
/// where `splits` says, as regions and the vertical faces between them. A split's own side of a
/// triangle depends on its two corners only, so triangles next to each other always fit.
pub fn regions(corners: [Vec3; 3], splits: [Option<Split>; 3]) -> (Vec<Region>, Vec<Wall>) {
    let unit = |k: usize| std::array::from_fn(|i| f64::from(u8::from(i == k % 3)));
    let node = |k: usize| Corner {
        at: corners[k % 3],
        share: unit(k),
        beyond: Beyond::Same,
    };
    // The split after corner `k` seen from it (`side` 0), or from the corner after.
    let at = |k: usize, side: usize, split: &Split| {
        let own = (k + side) % 3;
        let mut share = unit(own);
        if !split.sharp {
            share = [0.0; 3];
            share[k % 3] = 1.0 - split.t;
            share[(k + 1) % 3] = split.t;
        }
        let (here, there) = (split.z[side], split.z[1 - side]);
        Corner {
            at: split.point(side),
            share,
            beyond: if split.is_cut() {
                Beyond::Step(there)
            } else if split.inside == Some(side) && corners[(k + 1 - side) % 3].z < here {
                Beyond::Falls
            } else {
                Beyond::Same
            },
        }
    };
    let mut walls = Vec::new();
    // The face along `p` to `q`, with the region around corner `left` on its left.
    let mut wall = |left: usize, right: usize, p: (Vec3, Vec3), q: (Vec3, Vec3)| {
        let (left, right) = (left % 3, right % 3);
        let mut face = |p: (Vec3, Vec3), q: (Vec3, Vec3)| {
            let rise = (p.0.z - p.1.z) + (q.0.z - q.1.z);
            if rise == 0.0 {
                return;
            }
            let ends = |a: Vec3, b: Vec3| [[a.x, a.y], [b.x, b.y]];
            walls.push(if rise > 0.0 {
                Wall {
                    upper: left,
                    lower: right,
                    ends: ends(p.0, q.0),
                    top: [p.0.z, q.0.z],
                    foot: [p.1.z, q.1.z],
                }
            } else {
                Wall {
                    upper: right,
                    lower: left,
                    ends: ends(q.0, p.0),
                    top: [q.1.z, p.1.z],
                    foot: [q.0.z, p.0.z],
                }
            });
        };
        let (a, b) = (p.0.z - p.1.z, q.0.z - q.1.z);
        if a * b < 0.0 {
            // Up at one end and down at the other: a face each side of where they are level.
            let t = a / (a - b);
            let (l, r) = (p.0.lerp(q.0, t), p.1.lerp(q.1, t));
            let level = (l, r.with_z(l.z));
            face(p, level);
            face(level, q);
        } else {
            face(p, q);
        }
    };
    let mut out: Vec<Region> = Vec::with_capacity(3);
    let mut region = |corner: usize, corners: &[Corner]| {
        out.push(Region {
            corner: corner % 3,
            corners: corners.to_vec(),
        });
    };
    match splits {
        [None, None, None] => region(0, &[node(0), node(1), node(2)]),
        _ if splits.iter().flatten().filter(|s| s.sharp).count() == 1 => {
            // An outline that shapes the ground, from between two corners to the one across, where
            // it runs out. What is on either side of it may still end in another material.
            for (k, split) in splits.iter().enumerate() {
                let Some(a) = split.as_ref().filter(|s| s.sharp) else {
                    continue;
                };
                let back = (k + 2) % 3;
                let (near, far) = (at(k, 0, a), at(k, 1, a));
                let tip = |beyond| Corner {
                    beyond,
                    ..node(back)
                };
                if let Some(paint) = &splits[back] {
                    region(k, &[node(k), near, at(back, 1, paint)]);
                    region(back, &[at(back, 0, paint), near, tip(near.beyond)]);
                } else {
                    region(k, &[node(k), near, tip(near.beyond)]);
                }
                if let Some(paint) = &splits[(k + 1) % 3] {
                    region(k + 1, &[far, node(k + 1), at(k + 1, 0, paint)]);
                    region(back, &[far, at(k + 1, 1, paint), tip(far.beyond)]);
                } else {
                    region(k + 1, &[far, node(k + 1), tip(far.beyond)]);
                }
                let tip = corners[back];
                wall(k, k + 1, (a.point(0), a.point(1)), (tip, tip));
            }
        }
        [Some(a), Some(b), Some(c)] => {
            // Three regions around a middle.
            let s = [a, b, c];
            let (plan, z) = middle_of(&s);
            let middle = |k: usize| Vec3::new(plan[0], plan[1], z[k % 3]);
            for k in 0..3 {
                let back = (k + 2) % 3;
                // Past the middle are both of the others: the lower one, if it is lower.
                let own = middle(k).z;
                let beside = [middle(k + 1).z, middle(k + 2).z];
                let past = if beside[0].min(beside[1]) < own {
                    beside[0].min(beside[1])
                } else {
                    beside[0].max(beside[1])
                };
                let centre = Corner {
                    at: middle(k),
                    share: unit(k),
                    beyond: if past == own {
                        Beyond::Same
                    } else {
                        Beyond::Step(past)
                    },
                };
                region(
                    k,
                    &[node(k), at(k, 0, &s[k]), centre, at(back, 1, &s[back])],
                );
                // Out from the middle, the region around `k + 1` is on the left.
                let (near, far) = (s[k].point(0), s[k].point(1));
                wall(k + 1, k, (middle(k + 1), middle(k)), (far, near));
            }
        }
        _ => {
            for (k, split) in splits.iter().enumerate() {
                let (after, back) = (splits[(k + 1) % 3], (k + 2) % 3);
                match (split, after, splits[back]) {
                    // Paint between corner `k` and the next only: from there to the one across.
                    (Some(a), None, None) => {
                        region(k, &[node(k), at(k, 0, a), node(back)]);
                        region(k + 1, &[at(k, 1, a), node(k + 1), node(back)]);
                    }
                    // Corner `k` cut off from the other two.
                    (Some(a), None, Some(b)) => {
                        region(k, &[node(k), at(k, 0, a), at(back, 1, &b)]);
                        region(
                            k + 1,
                            &[at(k, 1, a), node(k + 1), node(back), at(back, 0, &b)],
                        );
                        wall(k, k + 1, (a.point(0), a.point(1)), (b.point(1), b.point(0)));
                    }
                    _ => {}
                }
            }
        }
    }
    (out, walls)
}

/// How far from the first of two neighboring nodes to the second the outline is that they are on
/// either side of, if they are. (Not quite at a node, where a region would have no width.)
fn between([p, q]: [Edge; 2]) -> Option<f64> {
    let (dp, dq) = (f64::from(p.distance).abs(), f64::from(q.distance).abs());
    ((p.distance > 0) != (q.distance > 0)).then(|| (dp / (dp + dq)).clamp(0.01, 0.99))
}

/// Where an outline shapes the ground between two neighboring nodes `at` these places, each
/// knowing these edges.
pub fn shape_between(edges: [Option<Edge>; 2], at: [Vec3; 2]) -> Option<Crossing> {
    if let [Some(p), Some(q)] = edges
        && let Some(t) = between([p, q])
    {
        return Some(if p.rim == Rim::Cut && q.rim == Rim::Cut {
            Crossing::Cut(t)
        } else {
            Crossing::Slope(t, p.distance > 0)
        });
    }
    // Where a cut meets another outline, each side may know only its own.
    if edges.iter().flatten().any(|e| e.rim == Rim::Cut) {
        let way = at[1] - at[0];
        if way.z.abs() > SHEER * way.truncate().length() {
            return Some(Crossing::Cut(0.5));
        }
    }
    None
}

/// Where the outline of what is painted on the ground passes between two neighboring nodes.
pub fn paint_between(edges: [Option<Edge>; 2]) -> Option<Crossing> {
    let [Some(p), Some(q)] = edges else {
        return None;
    };
    between([p, q]).map(Crossing::Paint)
}

/// The corners of a triangle (meters, from the origin).
type Triangle = [Vec3; 3];

/// Where a point in plan is in the triangle `t`: how much of each corner it is, all of them at
/// least zero inside it.
fn shares(t: &Triangle, x: f64, y: f64) -> Option<[f64; 3]> {
    let cross = |a: Vec3, b: Vec3| (a.x - x) * (b.y - y) - (a.y - y) * (b.x - x);
    let w = [cross(t[1], t[2]), cross(t[2], t[0]), cross(t[0], t[1])];
    let sum = w[0] + w[1] + w[2];
    (sum > 1e-12).then(|| w.map(|w| w / sum))
}

/// Where the ray from `o` along `d` meets the triangle `t`, from either side.
fn meet(o: Vec3, d: Vec3, t: Triangle) -> Option<GroundHit> {
    const EPS: f64 = 1e-9;
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let n = e1.cross(e2);
    let (toward, size2) = (n.dot(d), n.dot(n));
    if size2 < 1e-24 || toward * toward < 1e-24 * size2 {
        return None;
    }
    let at = n.dot(t[0] - o) / toward;
    let q = o + d * at - t[0];
    let (u, v) = (q.cross(e2).dot(n) / size2, e1.cross(q).dot(n) / size2);
    (u >= -EPS && v >= -EPS && u + v <= 1.0 + EPS).then(|| GroundHit {
        t: at,
        normal: n.normalize(),
    })
}

/// `runs` in order, without empty ones, with touching runs of one material merged.
pub fn normalize(runs: &[Run]) -> Vec<Run> {
    let mut sorted: Vec<Run> = runs.iter().copied().filter(|r| r.height > 0).collect();
    sorted.sort_by_key(|r| r.bottom);
    let mut out: Vec<Run> = Vec::with_capacity(sorted.len());
    for r in sorted {
        match out.last_mut() {
            Some(last) if last.top() > r.bottom => {
                // Overlapping: the later one wins where they overlap.
                let keep = Run {
                    height: (r.bottom - last.bottom).max(0) as u32,
                    ..*last
                };
                let above = (last.top() > r.top()).then(|| Run {
                    bottom: r.top(),
                    height: (last.top() - r.top()) as u32,
                    material: last.material,
                });
                out.pop();
                if keep.height > 0 {
                    out.push(keep);
                }
                out.push(r);
                if let Some(a) = above {
                    out.push(a);
                }
            }
            Some(last) if last.top() == r.bottom && last.material == r.material => {
                last.height += r.height;
            }
            _ => out.push(r),
        }
    }
    out
}

/// The solid spans of a column, bottom up: touching runs joined, in the top one's material.
/// The first is the ground; any more hang over it.
#[inline]
pub fn spans(runs: &[Run]) -> impl Iterator<Item = Run> + '_ {
    let mut rest = runs.iter().copied().peekable();
    std::iter::from_fn(move || {
        let mut span = rest.next()?;
        while let Some(r) = rest.next_if(|r| r.bottom == span.top()) {
            span.height += r.height;
            span.material = r.material;
        }
        Some(span)
    })
}

/// How much of a column is solid (mm).
pub fn solid(runs: &[Run]) -> i64 {
    runs.iter().map(|r| i64::from(r.height)).sum()
}

/// `runs` below `z` (mm).
fn below(runs: &[Run], z: i32) -> Vec<Run> {
    runs.iter()
        .filter(|r| r.bottom < z)
        .map(|r| Run {
            height: r.height.min((z - r.bottom) as u32),
            ..*r
        })
        .collect()
}

/// The column with its surface at `top` (mm): everything above is cut away, and if the ground
/// was lower, it is filled up to `top` with `material`. The new surface takes `material` either
/// way, [`SKIN`] deep (caves below stay). Dug below its base, the column goes deeper.
pub fn with_top(runs: &[Run], top: i32, material: u8) -> Vec<Run> {
    let mut out = below(runs, top);
    let ground = out.last().map_or(top.saturating_sub(LEAST), Run::top);
    if ground < top {
        out.push(Run {
            bottom: ground,
            height: (top - ground) as u32,
            material,
        });
    }
    painted(&normalize(&out), material)
}

/// The column with its surface in `material`, [`SKIN`] deep.
pub fn painted(runs: &[Run], material: u8) -> Vec<Run> {
    let Some(span) = spans(runs).last() else {
        return Vec::new();
    };
    let from = span.bottom.max(span.top() - SKIN);
    let mut out = below(runs, from);
    out.push(Run {
        bottom: from,
        height: (span.top() - from) as u32,
        material,
    });
    normalize(&out)
}

/// The column's surface moved to `top` (mm), keeping its surface material.
pub fn moved_to(runs: &[Run], top: i32) -> Vec<Run> {
    with_top(runs, top, runs.last().map_or(0, |r| r.material))
}

/// Four nodes and the surface between them.
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Heights (meters above the origin): south-west, south-east, north-east, north-west.
    z: [f64; 4],
    /// Split from the south-west to the north-east node (else from the south-east to the
    /// north-west one).
    rising: bool,
}

impl Cell {
    /// The height `u` of the way east and `v` north (0..=1): exact at the nodes, and on level
    /// ground everywhere.
    fn at(&self, u: f64, v: f64) -> f64 {
        let [sw, _, ne, _] = self.z;
        let (east, north) = self.gradient(u, v);
        if !self.rising && u + v > 1.0 {
            ne - (1.0 - u) * east - (1.0 - v) * north
        } else {
            sw + u * east + v * north
        }
    }

    /// How fast the height changes east and north at (`u`, `v`), per cell.
    fn gradient(&self, u: f64, v: f64) -> (f64, f64) {
        let [sw, se, ne, nw] = self.z;
        match (self.rising, u >= v, u + v <= 1.0) {
            (true, true, _) => (se - sw, ne - se),
            (true, false, _) => (ne - nw, nw - sw),
            (false, _, true) => (se - sw, nw - sw),
            (false, _, false) => (ne - nw, ne - se),
        }
    }

    /// Something that is zero on the diagonal and linear across the cell.
    fn split(&self, u: f64, v: f64) -> f64 {
        if self.rising { u - v } else { u + v - 1.0 }
    }
}

impl Voxels {
    /// The height field `t` as columns `size` meters wide, all of `material`: each one solid from
    /// [`BASE_DEPTH`] below the lowest ground up to the height at its middle, to the nearest
    /// millimetre.
    pub fn from_height_field(
        t: &Terrain,
        size: f64,
        materials: Vec<Material>,
        material: u8,
    ) -> Voxels {
        let [x0, y0, x1, y1] = t.extent();
        let lowest = t.heights.iter().copied().fold(f64::INFINITY, f64::min);
        let oz = ((lowest / size + 1e-9).floor() - (BASE_DEPTH / size).ceil().max(1.0)) * size;
        let columns = (((x1 - x0) / size).round() as u32).max(1);
        let rows = (((y1 - y0) / size).round() as u32).max(1);
        let runs = (0..rows)
            .flat_map(|j| (0..columns).map(move |i| (i, j)))
            .map(|(i, j)| {
                let x = (x0 + (f64::from(i) + 0.5) * size).min(x1);
                let y = (y0 + (f64::from(j) + 0.5) * size).min(y1);
                let h = t.height_at(x, y).unwrap_or(lowest);
                vec![Run {
                    bottom: 0,
                    height: ((h - oz) * 1000.0).round().max(1.0) as u32,
                    material,
                }]
            })
            .collect();
        Voxels {
            origin: [x0, y0, oz],
            size,
            columns,
            rows,
            runs,
            materials,
            edges: BTreeMap::new(),
        }
    }

    /// A finite origin, a positive size, at least one column, runs for each column, every column
    /// normalized and every material known and in range.
    pub fn is_valid(&self) -> bool {
        self.origin.iter().all(|v| v.is_finite())
            && self.size.is_finite()
            && self.size > 0.0
            && self.columns >= 1
            && self.rows >= 1
            && self.runs.len() == self.columns as usize * self.rows as usize
            && !self.materials.is_empty()
            && self.materials.len() <= 256
            && self
                .materials
                .iter()
                .all(|m| m.color.iter().all(|c| (0.0..=1.0).contains(c)))
            && self.runs.iter().all(|c| self.column_is_valid(c))
            && self
                .edges
                .iter()
                .all(|(i, o)| (*i as usize) < self.runs.len() && !o.is_empty() && o.is_valid())
    }

    /// Runs in order, apart (or touching only when their materials differ), with known
    /// materials.
    pub fn column_is_valid(&self, runs: &[Run]) -> bool {
        column_ok(runs, self.materials.len())
    }

    #[inline]
    pub fn index(&self, column: u32, row: u32) -> usize {
        row as usize * self.columns as usize + column as usize
    }

    /// The runs of column (`column`, `row`).
    #[inline]
    pub fn column(&self, column: u32, row: u32) -> &[Run] {
        &self.runs[self.index(column, row)]
    }

    /// `[west, south, east, north]` (meters).
    pub fn extent(&self) -> [f64; 4] {
        let [x, y, _] = self.origin;
        let [w, d] = self.span();
        [x, y, x + w, y + d]
    }

    /// Meters across, east and north.
    #[inline]
    fn span(&self) -> [f64; 2] {
        [
            f64::from(self.columns) * self.size,
            f64::from(self.rows) * self.size,
        ]
    }

    /// The column holding (`x`, `y`); on the east and north borders, the last one.
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let on = |p: f64, o: f64, n: u32| {
            let f = (p - o) / self.size;
            (0.0..=f64::from(n))
                .contains(&f)
                .then(|| (f.floor() as u32).min(n - 1))
        };
        Some((
            on(x, self.origin[0], self.columns)?,
            on(y, self.origin[1], self.rows)?,
        ))
    }

    /// The middle of column (`column`, `row`) in plan.
    pub fn center(&self, column: u32, row: u32) -> [f64; 2] {
        [
            self.origin[0] + (f64::from(column) + 0.5) * self.size,
            self.origin[1] + (f64::from(row) + 0.5) * self.size,
        ]
    }

    /// The world height of `mm`.
    pub fn height(&self, mm: i32) -> f64 {
        self.origin[2] + f64::from(mm) / 1000.0
    }

    /// World height `z` in millimetres above the origin, to the nearest one.
    pub fn mm(&self, z: f64) -> i32 {
        ((z - self.origin[2]) * 1000.0).round() as i32
    }

    /// Where column (`column`, `row`)'s highest run ends (mm).
    pub fn top(&self, column: u32, row: u32) -> Option<i32> {
        self.column(column, row).last().map(Run::top)
    }

    // ------------------------------------------------------------------ the surface

    /// The column of node (`i`, `j`): one ring of nodes lies beyond the outermost columns, on the
    /// grid's border, and takes its ground from them.
    #[inline]
    pub fn node_column(&self, i: i64, j: i64) -> (u32, u32) {
        (
            i.clamp(0, i64::from(self.columns) - 1) as u32,
            j.clamp(0, i64::from(self.rows) - 1) as u32,
        )
    }

    /// The outlines near node (`i`, `j`).
    #[inline]
    pub fn outlines(&self, i: i64, j: i64) -> Outlines {
        if self.edges.is_empty() {
            return Outlines::default();
        }
        let (i, j) = self.node_column(i, j);
        self.edges
            .get(&(self.index(i, j) as u32))
            .copied()
            .unwrap_or_default()
    }

    /// Where an outline shapes the ground between node `a` and its neighbor `b`, if one does and
    /// both know it. Always asked from the node that comes first (by row, then by column).
    fn crossing(&self, a: (i64, i64), b: (i64, i64)) -> Option<Crossing> {
        let ends = [self.outlines(a.0, a.1).shape, self.outlines(b.0, b.1).shape];
        shape_between(ends, [self.node(a.0, a.1), self.node(b.0, b.1)])
    }

    /// The splits between `nodes`, the corners of a triangle at `corners`, where `crossing` (asked
    /// from the node that comes first) says there is one.
    pub fn splits(
        &self,
        nodes: [(i64, i64); 3],
        corners: [Vec3; 3],
        crossing: impl Fn((i64, i64), (i64, i64)) -> Option<Crossing>,
    ) -> [Option<Split>; 3] {
        std::array::from_fn(|k| {
            let n = (k + 1) % 3;
            let first = |p: (i64, i64)| (p.1, p.0);
            if first(nodes[k]) < first(nodes[n]) {
                crossing(nodes[k], nodes[n])
                    .map(|c| self.split(c, [nodes[k], nodes[n]], [corners[k], corners[n]]))
            } else {
                crossing(nodes[n], nodes[k])
                    .map(|c| self.split(c, [nodes[n], nodes[k]], [corners[n], corners[k]]))
                    .map(Split::turned)
            }
        })
    }

    /// The split where `crossing` is between neighboring `nodes`, `at` these places (the one that
    /// comes first, first).
    pub fn split(&self, crossing: Crossing, nodes: [(i64, i64); 2], at: [Vec3; 2]) -> Split {
        let [a, b] = nodes;
        let rise = match crossing {
            Crossing::Paint(_) => [0.0; 2],
            _ => [self.rise(a, b), self.rise(b, a)],
        };
        Split::new(crossing, at[0], at[1], rise)
    }

    /// How much the ground rises (meters) in the step that comes to node `a` on the way to its
    /// neighbor `b`: none known if another outline is in that step.
    fn rise(&self, a: (i64, i64), b: (i64, i64)) -> f64 {
        /// A rise of a millimetre may be no more than the heights' rounding, and counts for nothing;
        /// from a few on, one counts for nearly all it is (mm).
        const ROUNDING: f64 = 1.5;
        let before = (2 * a.0 - b.0, 2 * a.1 - b.1);
        if self.crossing(before, a).is_some() {
            return 0.0;
        }
        let mm = f64::from(self.ground(a.0, a.1) - self.ground(before.0, before.1));
        let sure = 1.0 - (ROUNDING / mm).powi(2);
        if sure > 0.0 { mm * sure / 1000.0 } else { 0.0 }
    }

    /// The surface over the square north-east of node (`i`, `j`) where an outline shapes it: its
    /// regions as triangles, then the vertical faces between them.
    fn shaped(&self, i: i64, j: i64) -> Option<(Vec<Triangle>, Vec<Triangle>)> {
        let known = |(a, b): (i64, i64)| self.outlines(a, b).shape.is_some();
        if ![(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)]
            .into_iter()
            .any(known)
        {
            return None;
        }
        let (mut ground, mut faces) = (Vec::new(), Vec::new());
        let mut any = false;
        for nodes in self.triangles(i, j) {
            let corners = nodes.map(|(a, b)| self.node(a, b));
            let splits = self.splits(nodes, corners, |a, b| self.crossing(a, b));
            any |= splits.iter().any(Option::is_some);
            let (regions, walls) = regions(corners, splits);
            for r in regions {
                let c: Vec<Vec3> = r.corners.iter().map(|c| c.at).collect();
                ground.extend((1..c.len() - 1).map(|k| [c[0], c[k], c[k + 1]]));
            }
            for w in walls {
                let [p, q] = w.ends;
                let at = |e: [f64; 2], z: f64| Vec3::new(e[0], e[1], z);
                let (a, b) = (at(p, w.foot[0]), at(q, w.foot[1]));
                let (c, d) = (at(q, w.top[1]), at(p, w.top[0]));
                faces.extend([[a, b, c], [a, c, d]]);
            }
        }
        any.then_some((ground, faces))
    }

    /// The height of the ground at node (`i`, `j`) (mm): the top of its column's lowest span (an
    /// empty column has none: its base).
    #[inline]
    pub fn ground(&self, i: i64, j: i64) -> i32 {
        let (i, j) = self.node_column(i, j);
        match self.column(i, j) {
            [] => 0,
            [only] => only.top(),
            runs => spans(runs).next().map_or(0, |s| s.top()),
        }
    }

    /// Node (`i`, `j`) in meters from the origin (so it is exact at any coordinates).
    #[inline]
    pub fn node(&self, i: i64, j: i64) -> Vec3 {
        let [w, d] = self.span();
        Vec3::new(
            ((i as f64 + 0.5) * self.size).clamp(0.0, w),
            ((j as f64 + 0.5) * self.size).clamp(0.0, d),
            f64::from(self.ground(i, j)) / 1000.0,
        )
    }

    /// The nodes of the two triangles of the square north-east of node (`i`, `j`),
    /// counter-clockwise seen from above.
    #[inline]
    pub fn triangles(&self, i: i64, j: i64) -> [[(i64, i64); 3]; 2] {
        let (sw, se, ne, nw) = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1));
        if self.cell(i, j).rising {
            [[sw, se, ne], [sw, ne, nw]]
        } else {
            [[sw, se, nw], [se, ne, nw]]
        }
    }

    #[inline]
    fn cell(&self, i: i64, j: i64) -> Cell {
        let mm = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(a, b)| self.ground(a, b));
        let [sw, se, ne, nw] = mm.map(i64::from);
        Cell {
            z: mm.map(|h| f64::from(h) / 1000.0),
            rising: (sw - ne).abs() <= (se - nw).abs(),
        }
    }

    /// The ground's surface at (`x`, `y`): the highest there is (an overhang's top, over one).
    pub fn surface_at(&self, x: f64, y: f64) -> Option<f64> {
        let (i, j) = self.cell_at(x, y)?;
        let runs = self.column(i, j);
        if runs.len() > 1
            && let Some(over) = spans(runs).skip(1).last()
        {
            return Some(self.height(over.top()));
        }
        let along = |p: f64, o: f64| {
            let f = (p - o) / self.size - 0.5;
            (f.floor() as i64, f - f.floor())
        };
        let ((a, u), (b, v)) = (along(x, self.origin[0]), along(y, self.origin[1]));
        if let Some((ground, _)) = self.shaped(a, b) {
            return Some(
                self.origin[2] + height_on(&ground, x - self.origin[0], y - self.origin[1])?,
            );
        }
        Some(self.origin[2] + self.cell(a, b).at(u, v))
    }

    // ------------------------------------------------------------------ edits

    /// Replace the runs (normalized) and the outlines of each column `edits` names. False, changing nothing, if
    /// an index is out of range or a column isn't valid.
    pub fn edit(&mut self, edits: &[ColumnEdit]) -> bool {
        self.apply(edits, None)
    }

    /// [`Voxels::edit`], and if given, the materials replaced too. All or nothing: false,
    /// changing nothing, if the materials aren't valid, an edited column isn't, or a column
    /// left as it is uses a material that would be gone.
    pub fn apply(&mut self, edits: &[ColumnEdit], materials: Option<&[Material]>) -> bool {
        let count = materials.map_or(self.materials.len(), <[Material]>::len);
        let fixed: Vec<(usize, Vec<Run>)> = edits
            .iter()
            .map(|e| (e.index as usize, normalize(&e.runs)))
            .collect();
        if fixed
            .iter()
            .any(|(i, runs)| *i >= self.runs.len() || !column_ok(runs, count))
            || !edits.iter().all(|e| e.edges.is_valid())
        {
            return false;
        }
        if let Some(m) = materials {
            let edited: std::collections::HashSet<usize> = fixed.iter().map(|(i, _)| *i).collect();
            let palette_ok = !m.is_empty()
                && m.len() <= 256
                && m.iter()
                    .all(|m| m.color.iter().all(|c| (0.0..=1.0).contains(c)));
            let kept_ok = count >= self.materials.len()
                || self.runs.iter().enumerate().all(|(i, runs)| {
                    edited.contains(&i) || runs.iter().all(|r| usize::from(r.material) < count)
                });
            if !palette_ok || !kept_ok {
                return false;
            }
            self.materials = m.to_vec();
        }
        for (i, runs) in fixed {
            self.runs[i] = runs;
        }
        for e in edits {
            if e.edges.is_empty() {
                self.edges.remove(&e.index);
            } else {
                self.edges.insert(e.index, e.edges);
            }
        }
        true
    }

    /// The columns' `[west, south, east, north]` indices that `edits` touch (inclusive).
    pub fn region(&self, edits: &[ColumnEdit]) -> Option<[u32; 4]> {
        edits.iter().fold(None, |r, e| {
            let (i, j) = (e.index % self.columns, e.index / self.columns);
            Some(match r {
                None => [i, j, i, j],
                Some([a, b, c, d]) => [a.min(i), b.min(j), c.max(i), d.max(j)],
            })
        })
    }

    /// This grid moved by `offset`.
    #[must_use]
    pub fn translated(&self, offset: Vec3) -> Voxels {
        Voxels {
            origin: [
                self.origin[0] + offset.x,
                self.origin[1] + offset.y,
                self.origin[2] + offset.z,
            ],
            ..self.clone()
        }
    }

    // ------------------------------------------------------------------ picking

    /// Where `ray` first meets the ground: its surface, an overhang, or the side of the model at
    /// the grid's border. Walks the squares between nodes under its path in order; within each,
    /// the surface is linear on either side of the diagonal, so where the ray crosses it is
    /// exact, and a crossing right on an edge can't slip through.
    pub fn raycast(&self, ray: &Ray) -> Option<GroundHit> {
        /// Farther than any site reaches (meters), so the walk ends for a vertical ray too.
        const FAR: f64 = 1.0e7;
        let s = self.size;
        let (o, d) = (ray.origin - Vec3::from(self.origin), ray.dir);
        let at = |t: f64| o + d * t;
        // Where the ray is over the grid (in plan), and the side it came in by.
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        let mut side = Vec3::ZERO;
        for (axis, width) in self.span().into_iter().enumerate() {
            if d[axis].abs() < 1e-15 {
                if o[axis] < 0.0 || o[axis] > width {
                    return None;
                }
                continue;
            }
            let (a, b) = (-o[axis] / d[axis], (width - o[axis]) / d[axis]);
            if a.min(b) > lo {
                lo = a.min(b);
                side = Vec3::ZERO;
                side[axis] = -d[axis].signum();
            }
            hi = hi.min(a.max(b));
        }
        if lo > hi {
            return None;
        }
        hi = hi.min(lo + FAR);

        // Squares between nodes: the one north-east of node `i` covers `i + 0.5` to `i + 1.5`
        // columns.
        let start = at(lo);
        let square = |p: f64, n: u32| ((p / s - 0.5).floor() as i64).clamp(-1, i64::from(n) - 1);
        let (mut i, mut j) = (square(start.x, self.columns), square(start.y, self.rows));
        let step = |v: f64| if v > 0.0 { 1i64 } else { -1 };
        let (sx, sy) = (step(d.x), step(d.y));
        let edge = |c: i64, st: i64| (c as f64 + 0.5 + f64::from(u8::from(st > 0))) * s;
        let reach = |to: f64, from: f64, dv: f64| {
            if dv.abs() < 1e-15 {
                f64::INFINITY
            } else {
                (to - from) / dv
            }
        };

        // The ray's height over the surface at `t`, in square `c` at (`i`, `j`).
        let over = |c: &Cell, i: i64, j: i64, t: f64| {
            let p = at(t);
            let u = (p.x / s - 0.5 - i as f64).clamp(0.0, 1.0);
            let v = (p.y / s - 0.5 - j as f64).clamp(0.0, 1.0);
            (p.z - c.at(u, v), c.split(u, v), u, v)
        };
        let mut cell = self.cell(i, j);
        let mut shaped = self.shaped(i, j);
        let (mut t0, (mut f0, ..)) = (lo, over(&cell, i, j, lo));
        if let Some((ground, _)) = &shaped
            && let Some(z) = height_on(ground, start.x, start.y)
        {
            f0 = start.z - z;
        }
        // Into the side of the model.
        if lo > 0.0 && f0 < 0.0 && start.z >= 0.0 {
            return Some(GroundHit {
                t: lo,
                normal: side,
            });
        }
        let above = f0 >= 0.0;
        for _ in 0..self.columns as usize + self.rows as usize + 4 {
            let t_x = reach(edge(i, sx), o.x, d.x);
            let t_y = reach(edge(j, sy), o.y, d.y);
            let t_out = t_x.min(t_y).min(hi).max(t0);
            // The surface: linear up to the diagonal, and past it.
            let (_, s0, ..) = over(&cell, i, j, t0);
            let (_, s1, ..) = over(&cell, i, j, t_out);
            let diagonal = (s0 * s1 < 0.0).then(|| t0 + (t_out - t0) * s0 / (s0 - s1));
            let mut hit: Option<GroundHit> = None;
            if let Some((ground, faces)) = &shaped {
                // Split by an outline: the nearest of its triangles.
                hit = ground
                    .iter()
                    .chain(faces)
                    .filter_map(|t| meet(o, d, *t))
                    .filter(|h| h.t >= t0 - 1e-9 && h.t <= t_out + 1e-9)
                    .min_by(|a, b| a.t.total_cmp(&b.t));
                t0 = t_out;
            }
            for t1 in diagonal
                .into_iter()
                .chain([t_out])
                .filter(|_| shaped.is_none())
            {
                let (f1, ..) = over(&cell, i, j, t1);
                if hit.is_none() && (if above { f1 <= 0.0 } else { f1 >= 0.0 }) {
                    let k = if f0 == f1 { 0.0 } else { f0 / (f0 - f1) };
                    let t = t0 + (t1 - t0) * k.clamp(0.0, 1.0);
                    let (_, _, u, v) = over(&cell, i, j, (t0 + t1) * 0.5);
                    let (gx, gy) = cell.gradient(u, v);
                    hit = Some(GroundHit {
                        t,
                        normal: Vec3::new(-gx, -gy, s).normalize(),
                    });
                }
                (t0, f0) = (t1, f1);
            }
            // Overhangs over the columns it is within.
            let nearest = hit.map_or(t_out, |h| h.t);
            let hanging = self.overhang(i, j, o, d, lo);
            if let Some(h) = hanging.filter(|h| h.t <= nearest + 1e-9) {
                hit = Some(h);
            }
            if hit.is_some() || t_out >= hi {
                return hit;
            }
            if t_x < t_y {
                i += sx;
            } else {
                j += sy;
            }
            if !(-1..i64::from(self.columns)).contains(&i)
                || !(-1..i64::from(self.rows)).contains(&j)
            {
                return None;
            }
            // (Two squares meet along a side with no outline across it, unless both are split.)
            cell = self.cell(i, j);
            if shaped.is_some() {
                f0 = over(&cell, i, j, t0).0;
            }
            shaped = self.shaped(i, j);
        }
        None
    }

    /// Where the ray from `o` along `d` (from the grid's origin) first enters an overhang over
    /// one of the four columns around the square at (`i`, `j`), after `lo`.
    fn overhang(&self, i: i64, j: i64, o: Vec3, d: Vec3, lo: f64) -> Option<GroundHit> {
        let mut best: Option<GroundHit> = None;
        for (a, b) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)] {
            let (Ok(a), Ok(b)) = (u32::try_from(a), u32::try_from(b)) else {
                continue;
            };
            if a >= self.columns || b >= self.rows || self.column(a, b).len() < 2 {
                continue;
            }
            for span in spans(self.column(a, b)).skip(1) {
                let min = Vec3::new(
                    f64::from(a) * self.size,
                    f64::from(b) * self.size,
                    f64::from(span.bottom) / 1000.0,
                );
                let max = Vec3::new(
                    min.x + self.size,
                    min.y + self.size,
                    f64::from(span.top()) / 1000.0,
                );
                if let Some(h) = enter_box(o, d, min, max)
                    && h.t >= lo
                    && best.is_none_or(|b| h.t < b.t)
                {
                    best = Some(h);
                }
            }
        }
        best
    }
}

/// The height at (`x`, `y`) of the `ground` triangles around it (all from the origin).
fn height_on(ground: &[Triangle], x: f64, y: f64) -> Option<f64> {
    let least = |w: &[f64; 3]| w[0].min(w[1]).min(w[2]);
    ground
        .iter()
        .filter_map(|t| Some((t, shares(t, x, y)?)))
        .max_by(|(_, a), (_, b)| least(a).total_cmp(&least(b)))
        .map(|(t, w)| t[0].z * w[0] + t[1].z * w[1] + t[2].z * w[2])
}

/// Runs in order, apart (or touching only when their materials differ), of the first `count`
/// materials, and within range.
fn column_ok(runs: &[Run], count: usize) -> bool {
    runs.iter().all(|r| {
        r.height > 0
            && usize::from(r.material) < count
            && r.bottom.checked_add_unsigned(r.height).is_some()
    }) && runs.windows(2).all(|w| {
        w[0].top() < w[1].bottom || (w[0].top() == w[1].bottom && w[0].material != w[1].material)
    })
}

/// Where the ray from `o` along `d` enters the box from `min` to `max`, from outside it.
fn enter_box(o: Vec3, d: Vec3, min: Vec3, max: Vec3) -> Option<GroundHit> {
    let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
    let mut normal = Vec3::ZERO;
    for k in 0..3 {
        if d[k].abs() < 1e-15 {
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[k] - o[k]) / d[k], (max[k] - o[k]) / d[k]);
        if a.min(b) > lo {
            lo = a.min(b);
            normal = Vec3::ZERO;
            normal[k] = -d[k].signum();
        }
        hi = hi.min(a.max(b));
    }
    (lo <= hi && normal != Vec3::ZERO).then_some(GroundHit { t: lo, normal })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope() -> Terrain {
        Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |x, y| 0.1 * x + 0.05 * y)
    }

    fn grid() -> Voxels {
        Voxels::from_height_field(&slope(), VOXEL_SIZE, default_materials(), 0)
    }

    /// Uneven ground, some of it steep.
    fn hills() -> Voxels {
        let t = Terrain::from_fn([-20.0, -10.0], 2.0, 21, 16, |x, y| {
            0.2 * x + (x * 0.4).sin() * (y * 0.5).cos() * 2.0
        });
        Voxels::from_height_field(&t, VOXEL_SIZE, default_materials(), 0)
    }

    fn run(bottom: i32, height: u32, material: u8) -> Run {
        Run {
            bottom,
            height,
            material,
        }
    }

    #[test]
    fn a_height_field_becomes_columns_at_its_heights() {
        let t = slope();
        let v = grid();
        assert!(v.is_valid());
        assert_eq!((v.columns, v.rows), (40, 40), "0.5 m over 20 m");
        for j in 0..v.rows {
            for i in 0..v.columns {
                let [x, y] = v.center(i, j);
                let (h, top) = (t.height_at(x, y).unwrap(), v.surface_at(x, y).unwrap());
                assert!((top - h).abs() <= 0.0005 + 1e-9, "{i},{j}: {top} for {h}");
                assert_eq!(v.column(i, j).len(), 1, "one run");
            }
        }
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains("[0,"), "runs are compact triples");
        assert_eq!(serde_json::from_str::<Voxels>(&json).unwrap(), v);
    }

    #[test]
    fn the_surface_is_continuous_and_runs_level_to_the_border() {
        let v = hills();
        let [x0, y0, x1, y1] = v.extent();
        // Either side of every kind of edge (between squares, across diagonals), it agrees.
        let mut y = y0 + 0.01;
        while y < y1 {
            let mut x = x0 + 0.01;
            while x < x1 - 0.02 {
                let (a, b) = (
                    v.surface_at(x, y).unwrap(),
                    v.surface_at(x + 1e-7, y).unwrap(),
                );
                assert!((a - b).abs() < 1e-6, "at {x}, {y}: {a} and {b}");
                x += 0.12;
            }
            y += 0.37;
        }
        // Outside the outermost nodes, the height of the nearest one, up to the border and on it.
        let [x, y] = v.center(0, 7);
        for x in [x, x0 + 0.1, x0] {
            let h = v.surface_at(x, y).unwrap();
            assert!((h - v.height(v.ground(0, 7))).abs() < 1e-12, "{h}");
        }
        let [_, y] = v.center(0, 7);
        assert!(
            v.surface_at(x1, y).is_some(),
            "the far border is ground too"
        );
        assert_eq!(v.surface_at(x1 + 0.01, y), None);
        assert_eq!(v.surface_at(x0, y1 + 0.01), None);
    }

    #[test]
    fn rays_land_on_the_surface_where_they_first_cross_it() {
        let near = hills();
        let offset = Vec3::new(5.0e6, -5.0e6, 1000.0);
        for (v, o, eps) in [
            (near.clone(), Vec3::ZERO, 1e-9),
            (near.translated(offset), offset, 1e-6),
        ] {
            let mut hits = 0;
            for k in 0..600 {
                // From around and above, at points across the site, some rays nearly level.
                let a = f64::from(k) * 0.7;
                let aim = Vec3::new(
                    -20.0 + f64::from(k % 25) * 1.6,
                    -10.0 + f64::from(k % 19) * 1.5,
                    0.0,
                );
                let from = Vec3::new(30.0 * a.cos(), 25.0 * a.sin(), 3.0 + f64::from(k % 7) * 4.0);
                let ray = Ray::new(o + from, aim - from);
                let over = |t: f64| {
                    let p = ray.at(t);
                    v.surface_at(p.x, p.y).map(|s| p.z - s)
                };
                // The first place it goes under, stepping along it.
                let step = 0.01;
                let first = (0..12_000)
                    .map(|n| f64::from(n) * step)
                    .find(|t| over(*t).is_some_and(|h| h < 0.0));
                match (v.raycast(&ray), first) {
                    (Some(h), Some(t)) => {
                        assert!(
                            h.t <= t + 1e-9 && h.t > t - step - 1e-6,
                            "{k}: {} vs {t}",
                            h.t
                        );
                        if h.normal.z > 0.0 {
                            assert!(over(h.t).unwrap().abs() < eps, "{k}: on the surface");
                            hits += 1;
                        } else {
                            // In through the side of the model.
                            assert!(over(h.t + 1e-6).unwrap() < 0.0, "{k}");
                        }
                    }
                    (hit, None) => {
                        // (Stepping can pass over a crest it only just clips.)
                        assert!(
                            hit.is_none_or(|h| over(h.t + step).is_none_or(|d| d < 0.02)),
                            "{k}"
                        );
                    }
                    (None, t) => panic!("{k}: missed the ground at {t:?}"),
                }
            }
            assert!(hits > 300, "{hits} on the surface");
        }
    }

    #[test]
    fn rays_meet_nodes_edges_sides_and_nothing_else() {
        let v = grid();
        // Straight down onto a node, and onto the border.
        let [x, y] = v.center(10, 12);
        for (x, y) in [(x, y), (0.0, y), (20.0, 20.0)] {
            let top = v.surface_at(x, y).unwrap();
            let hit = v
                .raycast(&Ray::new(Vec3::new(x, y, 50.0), -Vec3::Z))
                .unwrap();
            assert!((hit.t - (50.0 - top)).abs() < 1e-9, "{x}, {y}: {hit:?}");
            assert!(hit.normal.z > 0.9);
        }
        // Along the ground from the low side: into the edge of the model.
        let level = v.surface_at(0.0, y).unwrap() - 0.1;
        let hit = v
            .raycast(&Ray::new(Vec3::new(-5.0, y, level), Vec3::X))
            .unwrap();
        assert!(
            (hit.t - 5.0).abs() < 1e-9 && hit.normal == -Vec3::X,
            "{hit:?}"
        );
        // A little higher it clears the edge and meets the slope.
        let hit = v
            .raycast(&Ray::new(Vec3::new(-5.0, y, level + 0.4), Vec3::X))
            .unwrap();
        let p = Vec3::new(-5.0 + hit.t, y, level + 0.4);
        assert!(
            (v.surface_at(p.x, p.y).unwrap() - p.z).abs() < 1e-9 && p.x > 1.0,
            "{p:?}"
        );
        // The slope rises 1 in 10 east and 1 in 20 north.
        assert!((hit.normal.x / hit.normal.z + 0.1).abs() < 0.01, "{hit:?}");
        // Up, past and over it: nothing.
        for (from, dir) in [
            (Vec3::new(-5.0, -5.0, 50.0), Vec3::Z),
            (Vec3::new(5.0, 5.0, 50.0), Vec3::Z),
            (Vec3::new(-5.0, y, 40.0), Vec3::X),
            (Vec3::new(-5.0, -1.0, 0.0), Vec3::X),
        ] {
            assert_eq!(v.raycast(&Ray::new(from, dir)), None, "{from:?} {dir:?}");
        }
    }

    #[test]
    fn overhangs_are_columns_of_several_spans() {
        let mut v = grid();
        let index = v.index(5, 5) as u32;
        let base = v.column(5, 5)[0];
        // A slab 0.5 m thick, a meter above the ground.
        let runs = vec![base, run(base.top() + 1000, 500, 5)];
        assert!(v.edit(&[ColumnEdit {
            index,
            runs,
            edges: Outlines::default(),
        }]));
        assert_eq!(spans(v.column(5, 5)).count(), 2);
        let [x, y] = v.center(5, 5);
        let ground = v.height(base.top());
        assert_eq!(
            v.surface_at(x, y),
            Some(v.height(base.top() + 1500)),
            "its top"
        );
        assert_eq!(v.ground(5, 5), base.top(), "over the ground");
        // From below it, looking up: its underside. From above: its top. From beside it: its
        // side; under it, a ray goes through.
        let up = v
            .raycast(&Ray::new(Vec3::new(x, y, ground + 0.25), Vec3::Z))
            .unwrap();
        assert!(
            up.normal == -Vec3::Z && (up.t - 0.75).abs() < 1e-9,
            "{up:?}"
        );
        let down = v
            .raycast(&Ray::new(Vec3::new(x, y, ground + 10.0), -Vec3::Z))
            .unwrap();
        assert!(
            down.normal == Vec3::Z && (down.t - 8.5).abs() < 1e-9,
            "{down:?}"
        );
        let across = |z: f64| v.raycast(&Ray::new(Vec3::new(x - 2.0, y, ground + z), Vec3::X));
        let side = across(1.25).unwrap();
        assert!(
            side.normal == -Vec3::X && (side.t - 1.75).abs() < 1e-9,
            "{side:?}"
        );
        assert!(
            across(0.6).unwrap().t > 3.0,
            "under it, to the slope beyond"
        );
        // An invalid edit changes nothing.
        let before = v.clone();
        for bad in [vec![run(0, 1, 99)], vec![run(i32::MAX, 5, 0)]] {
            assert!(!v.edit(&[ColumnEdit {
                index,
                runs: bad,
                edges: Outlines::default(),
            }]));
        }
        assert_eq!(v, before);
    }

    #[test]
    fn a_hole_goes_down_to_the_base() {
        let mut v = grid();
        let index = v.index(8, 8) as u32;
        assert!(v.edit(&[ColumnEdit {
            index,
            runs: Vec::new(),
            edges: Outlines::default(),
        }]));
        assert!(v.is_valid());
        let [x, y] = v.center(8, 8);
        assert_eq!(v.surface_at(x, y), Some(v.height(0)));
        let hit = v
            .raycast(&Ray::new(Vec3::new(x, y, 50.0), -Vec3::Z))
            .unwrap();
        assert!((50.0 - hit.t - v.height(0)).abs() < 1e-9);
    }

    #[test]
    fn column_operations() {
        let col = vec![run(0, 4000, 0)];
        // Fill up to 4.123 m in grass, cut down to 1.5 m in water: that surface, 200 mm deep.
        assert_eq!(
            with_top(&col, 4123, 1),
            vec![run(0, 3923, 0), run(3923, 200, 1)]
        );
        assert_eq!(
            with_top(&col, 5000, 1),
            vec![run(0, 4000, 0), run(4000, 1000, 1)]
        );
        assert_eq!(
            with_top(&col, 1500, 4),
            vec![run(0, 1300, 0), run(1300, 200, 4)]
        );
        let lawn = painted(&col, 1);
        assert_eq!(lawn, vec![run(0, 3800, 0), run(3800, 200, 1)]);
        assert_eq!(painted(&lawn, 0), col, "painted back");
        // Moved by a millimetre or by meters, a lawn stays a lawn.
        for top in [4001, 6000, 3999, 2500] {
            let moved = moved_to(&lawn, top);
            let last = moved.last().unwrap();
            assert_eq!((last.top(), last.material), (top, 1));
            assert_eq!(moved[0].material, 0, "on the same board");
        }
        // Below its base, the column goes deeper rather than away.
        let deep = moved_to(&col, -2500);
        assert_eq!(deep, vec![run(-3500, 1000, 0)]);
        assert_eq!(solid(&with_top(&col, 4123, 1)), 4123);
        // Under an overhang, the ground stays as it was.
        let cave = vec![run(0, 1000, 0), run(3000, 500, 2)];
        assert_eq!(
            moved_to(&cave, 3600),
            vec![run(0, 1000, 0), run(3000, 600, 2)]
        );
        assert_eq!(painted(&cave, 1)[0], run(0, 1000, 0));
        // Normalizing merges touching runs of one material and drops empty ones.
        let messy = [run(200, 200, 1), run(0, 200, 1), run(900, 0, 1)];
        assert_eq!(normalize(&messy), vec![run(0, 400, 1)]);
    }

    #[test]
    fn the_engine_edits_voxels_all_or_nothing_and_picks_them() {
        use crate::camera::CameraCommand;
        use crate::engine::{Command, Engine, Event};
        let mut e = Engine::new();
        let mut t = slope();
        e.dispatch(&Command::SetViewport {
            width: 400.0,
            height: 300.0,
        })
        .unwrap();
        e.dispatch(&Command::SetTerrain {
            terrain: Some(t.clone()),
        })
        .unwrap();
        let raise = |v: &Voxels, i: u32, j: u32| ColumnEdit {
            index: v.index(i, j) as u32,
            runs: moved_to(v.column(i, j), v.top(i, j).unwrap() + 37),
            edges: Outlines::default(),
        };
        // No voxels yet: refused.
        let v = grid();
        assert!(
            e.dispatch(&Command::EditVoxels {
                columns: vec![raise(&v, 3, 4)],
                materials: None
            })
            .is_err()
        );
        t.voxels = Some(v.clone());
        e.dispatch(&Command::SetTerrain { terrain: Some(t) })
            .unwrap();
        // One event, for the region edited.
        let events = e
            .dispatch(&Command::EditVoxels {
                columns: vec![raise(&v, 3, 4), raise(&v, 7, 2)],
                materials: None,
            })
            .unwrap();
        assert_eq!(
            events,
            vec![Event::VoxelsChanged {
                region: [3, 2, 7, 4]
            }]
        );
        let now = e.scene().terrain().unwrap().voxels.clone().unwrap();
        assert_eq!(now.top(3, 4), v.top(3, 4).map(|k| k + 37), "by 37 mm");
        // Invalid: nothing changes.
        let bad = ColumnEdit {
            index: 10_000,
            runs: vec![],
            edges: Outlines::default(),
        };
        assert!(
            e.dispatch(&Command::EditVoxels {
                columns: vec![raise(&now, 1, 1), bad],
                materials: None
            })
            .is_err()
        );
        assert_eq!(e.scene().terrain().unwrap().voxels.as_ref(), Some(&now));
        // A material it doesn't know yet, with the palette grown in the same edit.
        let mut palette = now.materials.clone();
        palette.push(Material::new("Clay", [0.7, 0.4, 0.3]));
        let clay = (palette.len() - 1) as u8;
        e.dispatch(&Command::EditVoxels {
            columns: vec![ColumnEdit {
                index: now.index(5, 5) as u32,
                runs: painted(now.column(5, 5), clay),
                edges: Outlines::default(),
            }],
            materials: Some(palette),
        })
        .unwrap();
        let v = e.scene().terrain().unwrap().voxels.clone().unwrap();
        assert_eq!(v.column(5, 5).last().unwrap().material, clay);
        // Picking lands on the surface.
        let [x, y] = v.center(3, 4);
        let top = v.surface_at(x, y).unwrap();
        e.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: Vec3::new(x, y - 0.01, top + 30.0),
                target: Vec3::new(x, y, top),
            },
        })
        .unwrap();
        let p = e.pick(200.0, 150.0).expect("a pick");
        assert!((p - Vec3::new(x, y, top)).length() < 0.5, "{p:?}");
        assert!(
            (v.surface_at(p.x, p.y).unwrap() - p.z).abs() < 1e-9,
            "{p:?}"
        );
    }

    /// Level ground at 5 m with everything on one side of a slanting line cut or sloped to
    /// `inside` (mm).
    fn across(rim: Rim, inside: i32) -> (Voxels, impl Fn(f64, f64) -> f64) {
        let flat = Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |_, _| 5.0);
        let mut v = Voxels::from_height_field(&flat, VOXEL_SIZE, default_materials(), 0);
        let (nx, ny) = (0.4f64.cos(), 0.4f64.sin());
        let distance = move |x: f64, y: f64| (x - 9.3) * nx + (y - 10.1) * ny;
        let level = v.mm(5.0) + inside;
        let mut edits = Vec::new();
        for j in 0..v.rows {
            for i in 0..v.columns {
                let [x, y] = v.center(i, j);
                let d = distance(x, y);
                let edges = Outlines {
                    shape: Edge::new(d, rim),
                    paint: None,
                };
                if d < 0.0 && edges.is_empty() {
                    continue;
                }
                let runs = v.column(i, j);
                edits.push(ColumnEdit {
                    index: v.index(i, j) as u32,
                    runs: if d >= 0.0 {
                        moved_to(runs, level)
                    } else {
                        runs.to_vec()
                    },
                    edges,
                });
            }
        }
        assert!(v.edit(&edits));
        assert!(v.is_valid());
        (v, distance)
    }

    #[test]
    fn a_cut_is_level_on_both_sides_right_up_to_its_outline() {
        for inside in [1500, -1500] {
            let (v, distance) = across(Rim::Cut, inside);
            let z = 5.0 + f64::from(inside) / 1000.0;
            let mut near = 0;
            for k in 0..40_000 {
                let (x, y) = (
                    1.0 + f64::from(k % 200) * 0.09,
                    1.0 + f64::from(k / 200) * 0.09,
                );
                let d = distance(x, y);
                // Distances are kept to the millimetre: the outline is that good.
                if d.abs() < 2e-3 {
                    continue;
                }
                near += u32::from(d.abs() < 0.05);
                let want = if d > 0.0 { z } else { 5.0 };
                let got = v.surface_at(x, y).unwrap();
                assert!(
                    (got - want).abs() < 1e-9,
                    "{x}, {y} ({d}): {got}, not {want}"
                );
            }
            assert!(near > 100, "{near} next to the outline");
        }
    }

    #[test]
    fn rays_meet_cut_ground_where_it_is() {
        for inside in [1500, -1500] {
            let (v, distance) = across(Rim::Cut, inside);
            let level = 5.0 + f64::from(inside) / 1000.0;
            let (low, high) = (level.min(5.0), level.max(5.0));
            let mut faces = 0;
            for k in 0..4000 {
                let a = f64::from(k) * 2.399;
                let to = Vec3::new(
                    9.3 + f64::from(k % 61) * 0.05 - 1.5,
                    10.1 + f64::from(k % 97) * 0.05 - 2.4,
                    low + (high - low) * f64::from(k % 11) / 10.0,
                );
                let from = to + Vec3::new(9.0 * a.cos(), 9.0 * a.sin(), 2.0 + f64::from(k % 7));
                let ray = Ray {
                    origin: from,
                    dir: (to - from).normalize(),
                };
                let hit = v.raycast(&ray).expect("the ground");
                let p = ray.origin + ray.dir * hit.t;
                if hit.normal.z.abs() < 1e-6 {
                    // The vertical face: on the outline, between the two levels.
                    faces += 1;
                    assert!(distance(p.x, p.y).abs() < 2e-3, "{p:?}");
                    assert!(p.z > low - 1e-6 && p.z < high + 1e-6, "{p:?}");
                } else {
                    let d = distance(p.x, p.y);
                    if d.abs() > 2e-3 {
                        assert!(
                            (v.surface_at(p.x, p.y).unwrap() - p.z).abs() < 1e-6,
                            "{p:?}"
                        );
                    }
                }
                // Nothing in front of it was passed through.
                for n in 1..60 {
                    let q = ray.origin + ray.dir * (hit.t * f64::from(n) / 60.0);
                    if let Some(z) = v.surface_at(q.x, q.y)
                        && distance(q.x, q.y).abs() > 2e-3
                    {
                        assert!(q.z > z - 1e-6, "through the ground at {q:?}");
                    }
                }
            }
            assert!(faces > 200, "{faces} on the face");
        }
    }

    #[test]
    fn edges_are_kept_with_the_ground() {
        let (v, _) = across(Rim::Cut, 1500);
        assert!(!v.edges.is_empty());
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<Voxels>(&json).unwrap(), v);
        // Ground without any reads and writes as it always has.
        let plain = serde_json::to_string(&grid()).unwrap();
        assert!(!plain.contains("edges"));
        assert_eq!(serde_json::from_str::<Voxels>(&plain).unwrap(), grid());
        // What is painted there has an outline of its own.
        let (&index, &was) = v.edges.first_key_value().unwrap();
        let paint = Edge::new(0.2, Rim::Paint).unwrap();
        let edit = |edges| ColumnEdit {
            index,
            runs: v.runs[index as usize].clone(),
            edges,
        };
        let mut now = v.clone();
        assert!(now.edit(&[edit(was.with(paint))]));
        assert_eq!(now.edges[&index].shape, was.shape);
        assert_eq!(now.edges[&index].paint, Some(paint));
        let json = serde_json::to_string(&now).unwrap();
        assert_eq!(serde_json::from_str::<Voxels>(&json).unwrap(), now);
        // An edit without any takes the column's away; one out of reach or of the wrong kind is
        // refused.
        assert!(now.edit(&[edit(Outlines::default())]));
        assert_eq!(now.edges.len(), v.edges.len() - 1);
        let far = Edge {
            distance: 2000,
            rim: Rim::Cut,
        };
        for bad in [Some(far), Some(paint)] {
            assert!(!now.edit(&[edit(Outlines {
                shape: bad,
                paint: None
            })]));
        }
        assert_eq!(Edge::new(2.0, Rim::Cut), None);
    }
}
